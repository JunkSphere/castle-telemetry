//! Setup handles the original migration. From 0.9.4 Studio uses verified
//! file ranges again, with the installed or portable layout selected locally.
use super::*;
use std::{ffi::OsString, process::Command};

const SETUP: &str = "castle-telemetry-setup.exe";
const MAX_SETUP: u64 = 2 * 1024 * 1024 * 1024;

pub enum InstalledUpdate {
    Current,
    Patch(Release),
    Installer(Setup),
}

#[derive(Clone, Debug)]
pub struct Setup {
    version: String,
    size: u64,
    digest: String,
}

pub fn available(net: &impl Source) -> Result<InstalledUpdate> {
    available_for(net, version(PRODUCT)?)
}

fn available_for(net: &impl Source, current: Version) -> Result<InstalledUpdate> {
    let (g, v) = latest_info(net)?;
    ensure!(v >= current, "Refusing a downgrade");
    if v < FIRST_SETUP || current >= FIRST_PATCH {
        // Checking the same release can restore missing packs and catch up
        // a recorder that was previously left on an older version.
        return Ok(InstalledUpdate::Patch(archive(net, &g)?));
    }
    if v == current {
        return Ok(InstalledUpdate::Current);
    }
    Ok(InstalledUpdate::Installer(Setup::from_release(&g)?))
}

impl Setup {
    pub(super) fn from_release(g: &Github) -> Result<Self> {
        let tag = g.tag_name.strip_prefix('v').context("Invalid setup release")?;
        ensure!(!g.draft && !g.prerelease && version(tag)? >= FIRST_SETUP, "Unexpected setup version");
        let (size, digest) = g.item(SETUP)?;
        ensure!((1..=MAX_SETUP).contains(&size), "Unexpected installer size");
        Ok(Self { version: tag.to_owned(), size, digest: digest.to_owned() })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn resets_preferences(&self) -> bool {
        version(PRODUCT).is_ok_and(|v| v < FIRST_SETUP)
    }

    pub fn location() -> Result<PathBuf> {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing Windows local data folder")?);
        ensure!(startup::local_path(&local), "Expected an absolute local data folder");
        real(&local, true)?;
        Ok(local.join("CastleTelemetrySetup").join(SETUP))
    }

    /// Called by the background worker only after the user chooses to run Setup.
    pub fn download(
        &self,
        net: &impl Source,
        cancel: &AtomicBool,
        mut progress: impl FnMut(String),
    ) -> Result<VerifiedSetup> {
        game_closed(Some((cancel, &mut progress)))?;
        self.stage(net, &Self::location()?, cancel, progress)
    }

    fn stage(
        &self,
        net: &impl Source,
        target: &Path,
        cancel: &AtomicBool,
        mut progress: impl FnMut(String),
    ) -> Result<VerifiedSetup> {
        ensure!(version(&self.version)? > version(PRODUCT)?, "Setup is not newer than Studio");
        canceled(cancel)?;
        let folder = target.parent().context("Missing setup folder")?;
        let mut file = temp(folder)?;
        if present(target)? {
            real(target, false)?;
            if target.metadata()?.len() == self.size {
                progress("Checking the saved installer…".into());
                if let Ok(ready) = self.verify(target, cancel) {
                    return Ok(ready);
                }
            }
        }
        canceled(cancel)?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let mut next = 0;
        let status = net.fetch(
            "github.com",
            &asset(&format!("v{}", self.version), SETUP),
            None,
            self.size,
            &mut |chunk| {
                canceled(cancel)?;
                received = received.checked_add(chunk.len() as u64).context("Installer length overflow")?;
                ensure!(received <= self.size, "Unexpected installer data");
                file.write_all(chunk)?;
                hasher.update(chunk);
                if received >= next {
                    progress(format!("Downloading Setup · {} / {} MB", received / 1_000_000, self.size.div_ceil(1_000_000)));
                    next = received + 1_000_000;
                }
                Ok(())
            },
        )?;
        canceled(cancel)?;
        ensure!(
            status == 200 && received == self.size && hex(&hasher.finalize()) == self.digest,
            "Setup download failed size or SHA-256 verification. Nothing was installed."
        );
        progress("Verifying the saved installer…".into());
        file.as_file().sync_all()?;
        real(folder, true)?;
        if present(target)? {
            real(target, false)?;
        }
        canceled(cancel)?;
        // Keep exactly one verified installer for reuse or repair. An interrupted
        // download must not overwrite the last complete copy.
        drop(file.persist(target)?);
        self.verify(target, cancel)
    }

    fn verify(&self, path: &Path, cancel: &AtomicBool) -> Result<VerifiedSetup> {
        real(path, false)?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ only until CreateProcess returns.
        }
        let mut file = options.open(path)?;
        ensure!(file.metadata()?.len() == self.size, "Unexpected setup size");
        let mut buf = vec![0; 128 * 1024];
        let mut hash = Sha256::new();
        loop {
            canceled(cancel)?;
            let n = file.read(&mut buf)?;
            if n == 0 { break; }
            hash.update(&buf[..n]);
        }
        ensure!(hex(&hash.finalize()) == self.digest, "Setup checksum did not match");
        Ok(VerifiedSetup { path: path.to_owned(), _guard: file })
    }
}

pub struct VerifiedSetup {
    path: PathBuf,
    _guard: File,
}

impl VerifiedSetup {
    fn command(&self, previous: &Path, update_plugins: bool) -> Result<Command> {
        let folder = self.path.parent().context("Missing setup folder")?;
        let mut hint = OsString::from("/CTPreviousStudio=");
        hint.push(previous);
        let mut command = Command::new(&self.path);
        command.current_dir(folder).arg(hint);
        if !update_plugins {
            command.arg("/CTSkipPlugins=1");
        }
        Ok(command)
    }

    pub fn launch(self, update_plugins: bool) -> Result<()> {
        game_closed(None)?;
        self.command(&std::env::current_exe()?, update_plugins)?.spawn()
            .with_context(|| format!("Could not start {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    const DATA: &[u8] = b"synthetic setup bytes";
    struct GithubFixture {
        metadata: serde_json::Value,
        payload: Vec<u8>,
        status: u32,
        downloads: Cell<u32>,
    }

    impl Default for GithubFixture {
        fn default() -> Self {
            Self {
                metadata: json!({
                    "tag_name":"v9.1.0","draft":false,"prerelease":false,
                    "assets":[{"name":SETUP, "size":DATA.len(), "state":"uploaded",
                        "digest": format!("sha256:{}", sha(DATA))}]
                }),
                payload: DATA.to_vec(),
                status: 200,
                downloads: Cell::new(0),
            }
        }
    }

    impl Source for GithubFixture {
        fn fetch(
            &self, host: &str, path: &str, range: Option<(u64, u64)>, limit: u64,
            writer: &mut dyn FnMut(&[u8]) -> Result<()>,
        ) -> Result<u32> {
            assert_eq!(range, None);
            if host == "api.github.com" {
                assert_eq!(path, format!("/repos/{OWNER}/releases/latest"));
                writer(&serde_json::to_vec(&self.metadata)?)?;
                return Ok(200);
            }
            assert_eq!(host, "github.com");
            assert_eq!(path, asset("v9.1.0", SETUP));
            assert_eq!(limit, DATA.len() as u64);
            self.downloads.set(self.downloads.get() + 1);
            for part in self.payload.chunks(5) {
                writer(part)?;
            }
            Ok(self.status)
        }
    }

    #[test]
    fn release_checks_never_download_setup_or_fall_back_to_the_portable_zip() {
        assert_eq!(index_name("v0.8.99").unwrap(), MANIFEST);
        assert_eq!(index_name("v0.9.0").unwrap(), INSTALLED_MANIFEST);
        let mut net = GithubFixture::default();
        let InstalledUpdate::Installer(setup) = available_for(&net, [0,9,3]).unwrap() else { panic!() };
        assert_eq!(setup.version(), "9.1.0");
        assert_eq!(setup.resets_preferences(), version(PRODUCT).unwrap() < FIRST_SETUP);
        let valid = net.metadata.clone();
        for (field, bad) in [
            ("tag_name", json!("v9.1.0-beta")), ("tag_name", json!("v0.1.0")),
            ("draft", json!(true)), ("prerelease", json!(true)),
        ] {
            net.metadata = valid.clone();
            net.metadata[field] = bad;
            assert!(available_for(&net, [0,9,3]).is_err());
        }
        for (field, bad) in [
            ("name", json!(ZIP)), ("name", json!("../../run.exe")), ("digest", json!("sha256:no")),
            ("size", json!(0)), ("size", json!(MAX_SETUP + 1)), ("state", json!("new")),
        ] {
            net.metadata = valid.clone();
            net.metadata["assets"][0][field] = bad;
            assert!(available_for(&net, [0,9,3]).is_err());
        }
        assert_eq!(net.downloads.get(), 0);
    }

    #[test]
    fn setup_is_verified_before_replacement_and_rechecked_when_reused() {
        let mut net = GithubFixture::default();
        let InstalledUpdate::Installer(setup) = available_for(&net, [0,9,3]).unwrap() else { panic!() };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("CastleTelemetrySetup").join(SETUP);
        let previous = dir.path().join("Studio & recordings").join("old version.exe");
        let cancel = AtomicBool::new(false);
        let stage = |net: &GithubFixture| setup.stage(net, &path, &cancel, |_| {});
        {
            let ready = stage(&net).unwrap();
            let skip = ready.command(&previous, false).unwrap();
            assert_eq!(skip.get_args().last(), Some(std::ffi::OsStr::new("/CTSkipPlugins=1")));
            let cmd = ready.command(&previous, true).unwrap();
            assert_eq!(cmd.get_program(), path.as_os_str());
            let hint = format!("/CTPreviousStudio={}", previous.display());
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new(&hint)]);
        }
        assert!(stage(&net).is_ok());
        assert_eq!(net.downloads.get(), 1);
        let old = vec![b'?'; DATA.len()];
        fs::write(&path, &old).unwrap();
        net.payload[0] ^= 1;
        assert!(stage(&net).is_err());
        net.payload = DATA[..DATA.len() - 1].to_vec();
        assert!(stage(&net).is_err());
        net.payload = DATA.to_vec();
        net.status = 206;
        assert!(stage(&net).is_err());
        net.status = 200;
        cancel.store(true, Ordering::Relaxed);
        assert!(stage(&net).is_err());
        assert_eq!(fs::read(&path).unwrap(), old);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        cancel.store(false, Ordering::Relaxed);
        assert!(stage(&net).is_ok());
        assert_eq!(fs::read(&path).unwrap(), DATA);
    }
}
