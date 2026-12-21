//! Optional handoff from the game helper to the most recently opened Studio.
//! The remembered path is a hint. Verify the installed binary independently
//! against its own official release before offering to close the game.
use super::*;

pub fn game_check_path() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    local_path(&base).then(|| base.join("CastleTelemetryStudio/game-update-check.enabled"))
}

pub(super) fn local_path(path: &Path) -> bool {
    if !path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir) {
        return false;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_))) {
        return false;
    }
    true
}

fn studio_path(marker: &Path) -> PathBuf {
    marker.with_file_name("update-studio.json")
}

fn installed_name(exe: &Path) -> bool {
    exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case(STUDIO_EXE))
}

// Setup keeps one filename across patches. Use the file version only to
// select an index. prepare() still requires the exact published bytes.
fn studio_version(exe: &Path) -> Result<Version> {
    if installed_name(exe) {
        let v = binary_version(exe)?;
        ensure!(v >= FIRST_PATCH, "Unexpected installed Studio version");
        Ok(v)
    } else {
        component(exe, "castle-telemetry-studio-v", ".exe").context("Invalid Studio name")
    }
}

/// Only Studio writes this machine-specific setting. It is never exported.
pub fn remember_studio(marker: &Path, exe: Option<&Path>) -> Result<()> {
    let file = studio_path(marker);
    let Some(exe) = exe else {
        if present(&file)? {
            real(&file, false)?;
            fs::remove_file(file)?;
        }
        return Ok(());
    };
    real(marker, false)?;
    ensure!(local_path(exe), "Expected an absolute local Studio path");
    real(exe, false)?;
    ensure!(studio_version(exe)? >= version(PRODUCT)?,
        "Open the current Studio executable to enable the update shortcut.");
    let parent = file.parent().context("Missing settings folder")?;
    real(parent, true)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut tmp, exe)?;
    tmp.persist(file)?;
    Ok(())
}

fn recorded_exe(marker: &Path) -> Result<PathBuf> {
    real(marker, false)?;
    let file = studio_path(marker);
    real(&file, false)?;
    let exe: PathBuf = serde_json::from_reader(File::open(file)?.take(65536))?;
    ensure!(local_path(&exe), "Expected an absolute local Studio path");
    real(exe.parent().context("Missing Studio folder")?, true)?;
    real(&exe, false)?;
    Ok(exe)
}

pub struct StartupStudio {
    exe: PathBuf,
    plugins: PathBuf,
    digest: String,
    size: u64,
}

impl StartupStudio {
    // Deny writes and replacement between checking the executable and spawning it.
    pub(super) fn verified_file(&self) -> Result<File> {
        real(&self.exe, false)?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ
        }
        let mut file = options.open(&self.exe)?;
        ensure!(file.metadata()?.len() == self.size, "Unexpected Studio size");
        let mut h = Sha256::new();
        io::copy(&mut file, &mut h)?;
        ensure!(hex(&h.finalize()) == self.digest, "Studio checksum did not match");
        Ok(file)
    }

    /// Only the helper links the Explorer integration. Keep the executable
    /// locked until the desktop has handled the request.
    pub fn open_update(
        &self,
        desktop: impl FnOnce(&Path, &std::ffi::OsStr, &Path) -> bool,
    ) -> Result<()> {
        let _guard = self.verified_file()?;
        let folder = self.exe.parent().context("Missing Studio folder")?;
        // plugin_pair verified the last path component is "plugins", so the
        // closing quote can never follow a trailing backslash.
        let mut args = std::ffi::OsString::from("--no-reopen --update-game-plugins \"");
        args.push(&self.plugins);
        args.push("\"");
        ensure!(desktop(&self.exe, &args, folder), "Explorer could not open Studio");
        Ok(())
    }
}

pub(super) fn prepare(exe: PathBuf, helper: &Path, installed: &Release) -> Result<StartupStudio> {
    let parent = helper.parent().context("Missing helper directory")?;
    let plugins = if parent.file_name().is_some_and(|n| n.eq_ignore_ascii_case("CastleTelemetry")) {
        parent.parent().context("Missing game folder")?.join("plugins")
    } else {
        parent.to_owned()
    };
    let (_, expected) = plugin_pair(&plugins)?;
    ensure!(expected == helper, "Unexpected game helper");
    // Explorer receives literal paths. Fall back to the manual instructions
    // before offering to close the game if shell expansion could change one.
    for path in [exe.as_path(), plugins.as_path()] {
        ensure!(
            !path.as_os_str().as_encoded_bytes().iter().any(|&b| matches!(b, b'%' | b'"' | 0)),
            "Unsupported path for a desktop update"
        );
    }
    let entry = installed.files.iter().find(|f| f.kind == Kind::Studio)
        .context("No Studio in the release")?;
    ensure!(exe.file_name() == Some(std::ffi::OsStr::new(&entry.name))
        || (installed_name(&exe) && version(&installed.version)? >= FIRST_PATCH),
        "Unexpected Studio filename");
    let studio = StartupStudio {
        exe, plugins, digest: entry.sha256.clone(), size: entry.size,
    };
    studio.verified_file()?;
    Ok(studio)
}

pub fn startup_studio(net: &impl Source, latest: &Release) -> Result<StartupStudio> {
    let marker = game_check_path().context("Missing local settings")?;
    let exe = recorded_exe(&marker)?;
    let helper = std::env::current_exe()?;
    let v = studio_version(&exe)?;
    ensure!(v >= version(PRODUCT)? && v <= version(&latest.version)?, "Incompatible Studio");
    if v == version(&latest.version)? {
        return prepare(exe, &helper, latest);
    }
    let [major, minor, patch] = v;
    let tag = format!("v{major}.{minor}.{patch}");
    let g: Github = serde_json::from_slice(&document(
        net, "api.github.com", &format!("/repos/{OWNER}/releases/tags/{tag}"),
    )?)?;
    ensure!(g.tag_name == tag, "Unexpected installed version");
    let release = archive(net, &g)?;
    prepare(exe, &helper, &release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_name_requires_the_published_studio_and_rechecks_after_a_patch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let game = dir.path().join("game");
        fs::create_dir_all(game.join("plugins"))?;
        fs::create_dir(game.join("CastleTelemetry"))?;
        fs::write(game.join("castle.exe"), [])?;
        fs::write(game.join("plugins/castle-telemetry-v0.9.3.dll"), [])?;
        let helper = game.join("CastleTelemetry/castle-telemetry-art-v0.9.3.exe");
        fs::write(&helper, [])?;
        let exe = dir.path().join(STUDIO_EXE);
        let data = b"Studio A";
        fs::write(&exe, data)?;
        let mut release = Release {
            schema: 1, version: "1.0.0".into(), zip_sha256: sha(data), zip_size: data.len() as u64,
            files: vec![Entry {
                name: "castle-telemetry-studio-v1.0.0.exe".into(), kind: Kind::Studio,
                offset: 0, compressed: 1, size: data.len() as u64, sha256: sha(data), pack: None,
            }],
        };
        let handoff = prepare(exe.clone(), &helper, &release)?;
        handoff.open_update(|target, _, _| target == exe.as_path())?;
        let other = dir.path().join("renamed.exe");
        fs::write(&other, data)?;
        assert!(prepare(other, &helper, &release).is_err());
        release.version = "0.9.3".into();
        release.files[0].name = "castle-telemetry-studio-v0.9.3.exe".into();
        assert!(prepare(exe.clone(), &helper, &release).is_err());
        fs::write(&exe, b"Studio B")?;
        assert!(handoff.open_update(|_, _, _| panic!("stale handoff")).is_err());
        Ok(())
    }

    #[test]
    fn opt_out_removes_the_shortcut_and_untrusted_paths_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let marker = folder.path().join("game-update-check.enabled");
        let exe = folder.path().join(format!("castle-telemetry-studio-v{PRODUCT}.exe"));
        fs::write(&exe, b"studio").unwrap();
        assert!(remember_studio(&marker, Some(&exe)).is_err());
        fs::write(&marker, b"").unwrap();
        remember_studio(&marker, Some(&exe)).unwrap();
        assert_eq!(recorded_exe(&marker).unwrap(), exe);
        remember_studio(&marker, None).unwrap();
        assert!(recorded_exe(&marker).is_err());
        fs::write(studio_path(&marker), br#""../studio.exe""#).unwrap();
        assert!(recorded_exe(&marker).is_err());
    }
}
