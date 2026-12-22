//! Public GitHub Releases only. User preferences, logs and local paths are
//! never request parameters. Hashes and offsets come from a second release
//! asset whose digest is checked against GitHub's HTTPS API response.
use crate::{
    container::hex,
    pack_info::{Meta, digest},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{GameUpdateNotice, automatic_helper_stop, notify_running_studio};
mod startup;
mod setup;
mod installed;
pub use installed::binary_version;
#[cfg(windows)]
pub use installed::{forget_loader_ownership, previous_default};
pub use setup::{InstalledUpdate, Setup, VerifiedSetup, available};
pub use startup::{game_check_path, remember_studio, startup_studio, StartupStudio};
pub const OWNER: &str = "JunkSphere/castle-telemetry";
pub const PRODUCT: &str = env!("CARGO_PKG_VERSION");
pub const ZIP: &str = "castle-telemetry-windows.zip";
pub const MANIFEST: &str = "castle-telemetry-update.json";
// The game helper still needs hashes for the previously installed Studio.
// An installer release never advertises a legacy in-place patch index.
const INSTALLED_MANIFEST: &str = "castle-telemetry-installed.json";
const FIRST_SETUP: Version = [0, 9, 0];
pub const FIRST_PATCH: Version = [0, 9, 4];
pub const STUDIO_EXE: &str = "castle-telemetry-studio.exe";
const RECORDER_DLL: &str = "castle-telemetry.dll";
const HELPER_EXE: &str = "castle-telemetry-art.exe";

fn stable_name(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name))
}
fn index_name(tag: &str) -> Result<&'static str> {
    let v = version(tag.strip_prefix('v').context("Invalid release tag")?)?;
    Ok(if v >= FIRST_SETUP { INSTALLED_MANIFEST } else { MANIFEST })
}
const DOC_MAX: u64 = 4 * 1024 * 1024;
type Version = [u32; 3];
pub fn version(s: &str) -> Result<Version> {
    let mut parts = s.split('.');
    let mut nums = [0u32; 3];
    for n in &mut nums {
        let p = parts.next().context("Use a version like 0.7.1")?;
        ensure!(
            p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0')),
            "Invalid version"
        );
        *n = p.parse()?
    }
    ensure!(parts.next().is_none(), "Expected a stable version");
    Ok(nums)
}
fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}
pub fn file_hash(p: &Path) -> Result<String> {
    let mut f = File::open(p)?;
    let mut digest = Sha256::new();
    io::copy(&mut f, &mut digest)?;
    Ok(hex(&digest.finalize()))
}
#[derive(Deserialize)]
struct Github {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: u64,
    state: String,
}
impl Github {
    fn item(&self, n: &str) -> Result<(u64, &str)> {
        let mut assets = self.assets.iter().filter(|a| a.name == n && a.state == "uploaded");
        let a = assets.next().with_context(|| format!("The GitHub release needs {n}."))?;
        ensure!(assets.next().is_none(), "Ambiguous release asset {n}");
        let h = a
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| digest(s).is_some())
            .context("GitHub did not supply a SHA-256 for this asset. No files changed.")?;
        Ok((a.size, h))
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Studio,
    Dll,
    Helper,
    Pack,
    Notices,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub offset: u64,
    pub compressed: u64,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub pack: Option<Meta>,
}
impl Entry {
    pub fn title(&self) -> String {
        match self.kind {
            Kind::Studio => "Studio".into(),
            Kind::Dll => "Recording plugin".into(),
            Kind::Helper => "Artwork helper".into(),
            Kind::Notices => "License notices".into(),
            Kind::Pack => self.pack.as_ref().unwrap().label(),
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Release {
    pub schema: u32,
    pub version: String,
    pub zip_sha256: String,
    pub zip_size: u64,
    pub files: Vec<Entry>,
}
impl Release {
    fn check(&self) -> Result<()> {
        version(&self.version)?;
        ensure!(
            self.schema == 1 && digest(&self.zip_sha256).is_some(),
            "Unsupported release description"
        );
        let mut names = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut ends = Vec::new();
        for f in &self.files {
            let n = &f.name;
            ensure!(
                n.len() <= 200
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                    && !n.contains("..")
                    && names.insert(n.to_ascii_lowercase()),
                "Invalid or duplicate release filename"
            );
            ensure!(
                digest(&f.sha256).is_some() && f.size > 0 && f.compressed > 0,
                "Invalid file metadata"
            );
            let end = f
                .offset
                .checked_add(f.compressed)
                .context("Invalid byte range")?;
            ensure!(end <= self.zip_size, "Invalid byte range");
            ends.push((f.offset, end));
            let v = &self.version;
            let expected = match f.kind {
                Kind::Studio => format!("castle-telemetry-studio-v{v}.exe"),
                Kind::Dll => format!("castle-telemetry-v{v}.dll"),
                Kind::Helper => format!("castle-telemetry-art-v{v}.exe"),
                Kind::Notices => "NOTICES.txt".to_owned(),
                Kind::Pack => {
                    let p = f.pack.as_ref().context("Missing pack description")?;
                    p.validate()?;
                    ensure!(
                        !p.key.starts_with("custom-")
                            && keys.insert(&p.key)
                            && n.starts_with("castle-")
                            && n.ends_with(".cctpack"),
                        "Duplicate or invalid pack"
                    );
                    continue;
                }
            };
            ensure!(
                n == &expected && f.pack.is_none(),
                "Unexpected release file"
            );
        }
        ends.sort();
        ensure!(
            ends.windows(2).all(|a| a[0].1 <= a[1].0),
            "Overlapping release entries"
        );
        ensure!(
            self.files.len() == 4 + keys.len() && keys.iter().any(|s| s.as_str() == "vanilla"),
            "Incomplete release"
        );
        Ok(())
    }
}
fn decode(g: &Github, buf: &[u8]) -> Result<Release> {
    let (len, digest) = g.item(index_name(&g.tag_name)?)?;
    ensure!(
        !g.draft && !g.prerelease && buf.len() as u64 == len && sha(buf) == digest,
        "Release metadata verification failed"
    );
    let r: Release = serde_json::from_slice(buf)?;
    r.check()?;
    ensure!(
        g.tag_name == format!("v{}", r.version)
            && g.item(ZIP)? == (r.zip_size, r.zip_sha256.as_str()),
        "Release tag, ZIP or checksum mismatch. No files changed."
    );
    Ok(r)
}
pub trait Source {
    fn fetch(
        &self,
        host: &str,
        path: &str,
        range: Option<(u64, u64)>,
        limit: u64,
        writer: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<u32>;
}
pub struct Online;
#[cfg(not(windows))]
impl Source for Online {
    fn fetch(
        &self,
        _: &str,
        _: &str,
        _: Option<(u64, u64)>,
        _: u64,
        _: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<u32> {
        bail!("Online updates are available in the Windows build.")
    }
}
fn asset(tag: &str, name: &str) -> String {
    format!("/{OWNER}/releases/download/{tag}/{name}")
}
fn document(net: &impl Source, host: &str, path: &str) -> Result<Vec<u8>> {
    let mut b = vec![];
    let code = net.fetch(host, path, None, DOC_MAX, &mut |v| {
        ensure!(
            b.len() + v.len() <= DOC_MAX as usize,
            "Unexpected metadata response size"
        );
        b.extend_from_slice(v);
        Ok(())
    })?;
    ensure!(code == 200, "GitHub returned HTTP {code}");
    Ok(b)
}
fn latest_info(net: &impl Source) -> Result<(Github, Version)> {
    let g: Github = serde_json::from_slice(&document(
        net,
        "api.github.com",
        &format!("/repos/{OWNER}/releases/latest"),
    )?)?;
    let v = version(
        g.tag_name
            .strip_prefix('v')
            .context("Expected a release tag starting with v")?,
    )?;
    ensure!(
        !g.prerelease && !g.draft && v >= version(PRODUCT)?,
        "No upgrade. This copy is newer than the latest stable GitHub release."
    );
    Ok((g, v))
}
fn archive(net: &impl Source, g: &Github) -> Result<Release> {
    let name = index_name(&g.tag_name)?;
    ensure!(g.item(name)?.0 <= DOC_MAX, "Invalid release metadata size");
    decode(g, &document(net, "github.com", &asset(&g.tag_name, name))?)
}

/// The game helper uses release hashes to authenticate Studio before handing
/// the user over to it. Only Studio decides whether to offer Setup or a patch.
pub fn latest(net: &impl Source) -> Result<Release> {
    let (g, v) = latest_info(net)?;
    if v >= FIRST_SETUP {
        Setup::from_release(&g)?;
    }
    archive(net, &g)
}
#[derive(Clone, Debug)]
pub struct Install {
    pub studio: PathBuf,
    pub plugins: Option<PathBuf>,
}
#[derive(Clone, Debug)]
pub struct Change {
    pub entry: Entry,
    pub new: PathBuf,
    pub old: Option<PathBuf>,
    pub backup_root: PathBuf,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub release: Release,
    pub changes: Vec<Change>,
    pub obsolete_helpers: Vec<(PathBuf, String)>,
    pub plugins: Option<PathBuf>,
    pub root: PathBuf,
}
fn real(p: &Path, dir: bool) -> Result<()> {
    let m = p
        .symlink_metadata()
        .with_context(|| format!("Check {}", p.display()))?;
    ensure!(
        !m.is_symlink() && if dir { m.is_dir() } else { m.is_file() },
        "Unexpected file or link at {}",
        p.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "Cannot update a Windows junction or reparse point: {}",
            p.display()
        );
    }
    Ok(())
}
fn present(p: &Path) -> Result<bool> {
    match p.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn component(p: &Path, pre: &str, ext: &str) -> Option<Version> {
    let name = p.file_name()?.to_str()?.to_ascii_lowercase();
    version(name.strip_prefix(pre)?.strip_suffix(ext)?).ok()
}
pub fn plugin_pair(path: &Path) -> Result<(PathBuf, PathBuf)> {
    ensure!(
        path.is_absolute()
            && path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("plugins")),
        "Select CastleCrashers\\plugins."
    );
    real(path, true)?;
    let parent = path.parent().context("Missing game folder")?;
    real(parent.join("castle.exe").as_path(), false)?;
    let mut dll = vec![];
    let mut helper = vec![];
    for item in fs::read_dir(path)? {
        let p = item?.path();
        if let Some(v) = component(&p, "castle-telemetry-v", ".dll") {
            real(&p, false)?;
            dll.push((v, p))
        } else if let Some(v) = component(&p, "castle-telemetry-art-v", ".exe") {
            real(&p, false)?;
            helper.push((v, p))
        }
    }
    let fixed = path.join(RECORDER_DLL);
    if present(&fixed)? {
        ensure!(dll.is_empty(), "Multiple Castle Telemetry recorders in plugins.");
        let home = parent.join("CastleTelemetry");
        real(&home, true)?;
        let art = home.join(HELPER_EXE);
        real(&fixed, false)?;
        real(&art, false)?;
        let v = binary_version(&fixed)?;
        ensure!(v >= FIRST_PATCH && binary_version(&art)? == v,
            "The installed recorder and artwork helper must match. Run Setup to repair them.");
        return Ok((fixed, art));
    }
    ensure!(dll.len() == 1, "Expected one Castle Telemetry recorder DLL in plugins.");
    let (active, recorder) = dll.remove(0);
    // Older copies do not take part in the handoff. Installing 0.9 places
    // the helper outside plugins, while portable installations keep it there.
    helper.retain(|(v, _)| *v >= active);
    if active >= FIRST_SETUP {
        let folder = parent.join("CastleTelemetry");
        if present(&folder)? {
            real(&folder, true)?;
            let [major, minor, patch] = active;
            let installed = folder.join(format!("castle-telemetry-art-v{major}.{minor}.{patch}.exe"));
            if present(&installed)? {
                real(&installed, false)?;
                return Ok((recorder, installed));
            }
        }
    }
    ensure!(helper.len() == 1 && helper[0].0 == active,
        "The recorder needs its matching helper. Run Setup to repair the installation or restore the portable pair.");
    Ok((recorder, helper.remove(0).1))
}
impl Plan {
    pub fn make(release: Release, install: Install) -> Result<Self> {
        let managed = if stable_name(&install.studio, STUDIO_EXE) {
            let root = install.studio.parent().context("Missing Studio folder")?;
            ensure!(binary_version(&install.studio)? == version(PRODUCT)?,
                    "The installed Studio changed. Restart and check again.");
            Some(installed::layout(root, install.plugins.as_deref())?)
        } else {
            None
        };
        Self::plan(release, install, managed)
    }
    fn plan(release: Release, install: Install, managed_packs: Option<PathBuf>) -> Result<Self> {
        release.check()?;
        let v = version(&release.version)?;
        ensure!(v >= version(PRODUCT)?, "Refusing a downgrade");
        let exe = install.studio;
        real(&exe, false)?;
        let root = exe.parent().context("No Studio directory")?.to_owned();
        real(&root, true)?;
        let managed = managed_packs.is_some();
        ensure!(
            if managed { stable_name(&exe, STUDIO_EXE) && v >= FIRST_PATCH }
            else { component(&exe, "castle-telemetry-studio-v", ".exe") == Some(version(PRODUCT)?) },
            "Use Studio's original versioned filename in an extracted, writable folder."
        );
        let plugins = root.join("plugins");
        let packs = managed_packs.unwrap_or_else(|| root.join("resource_packs"));
        if present(&packs)? { real(&packs, true)?; }
        let mut installed = Vec::new();
        // Never treat a real game directory as a portable plugin bundle.
        // A game installation is touched only when selected explicitly.
        if !managed && !present(&root.join("castle.exe"))? {
            if present(&plugins)? { real(&plugins, true)?; }
            let dll = plugins.join(format!("castle-telemetry-v{PRODUCT}.dll"));
            let helper = plugins.join(format!("castle-telemetry-art-v{PRODUCT}.exe"));
            installed.push((plugins.clone(), dll, helper, root.clone()));
        }
        if let Some(game) = &install.plugins {
            let (a, b) = plugin_pair(game)?;
            let active = if stable_name(&a, RECORDER_DLL) {
                binary_version(&a)?
            } else {
                // Before 0.9.4 Setup separated a versioned pair across two
                // folders. A portable DLL looks only beside itself, so a
                // portable Studio must not patch that older install either.
                ensure!(!managed && b.parent() == Some(game.as_path()),
                    "Run Setup to migrate the older recorder, or untick Update game plugins.");
                component(&a, "castle-telemetry-v", ".dll").context("Unexpected recorder name")?
            };
            ensure!(active <= v, "A newer game plugin is installed");
            if installed.is_empty()
                || !plugins.is_dir()
                || game.canonicalize()? != plugins.canonicalize()?
            {
                installed.push((game.clone(), a, b, game.parent().unwrap().to_owned()))
            }
        }
        let mut changes = vec![];
        let mut localpack = std::collections::BTreeMap::new();
        if packs.is_dir() {
            for e in fs::read_dir(&packs)? {
                let e = e?;
                let path = e.path();
                if e.file_type()?.is_file()
                    && path
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("cctpack"))
                    && let Ok(Some(m)) = Meta::open(&path)
                    && !m.key.starts_with("custom-")
                    && path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.starts_with("castle-"))
                {
                    localpack.entry(m.key).or_insert_with(Vec::new).push(path);
                }
            }
        }
        for f in &release.files {
            let mut add = |folder: &Path, before: PathBuf, backup: &Path| -> Result<()> {
                // ZIP entries stay versioned for portable users. Setup owns
                // fixed paths so shell links and uninstall entries survive.
                let new = match f.kind {
                    Kind::Studio if managed => before.clone(),
                    Kind::Dll if stable_name(&before, RECORDER_DLL) => before.clone(),
                    Kind::Helper if stable_name(&before, HELPER_EXE) => before.clone(),
                    _ => folder.join(&f.name),
                };
                let before = present(&before)?.then_some(before);
                if let Some(old) = &before {
                    real(old, false)?
                }
                if present(&new)? {
                    real(&new, false)?;
                    ensure!(
                        before.as_ref() == Some(&new),
                        "Destination already exists: {}. No changes made.",
                        new.display()
                    );
                    if new.metadata()?.len() == f.size && file_hash(&new)? == f.sha256 {
                        return Ok(());
                    }
                    if f.kind == Kind::Studio && !managed {
                        bail!(
                            "Existing Studio build has the same version. Use the next release or a fresh folder."
                        )
                    }
                }
                changes.push(Change {
                    entry: f.clone(),
                    new,
                    old: before,
                    backup_root: backup.to_owned(),
                });
                Ok(())
            };
            match f.kind {
                Kind::Studio => {
                    if v > version(PRODUCT)? {
                        add(&root, exe.clone(), &root)?
                    }
                }
                Kind::Notices => add(&root, root.join(&f.name), &root)?,
                Kind::Dll | Kind::Helper => {
                    for (dir, dll, helper, base) in &installed {
                        let old = if f.kind == Kind::Dll { dll } else { helper };
                        // The installed helper lives outside plugins.
                        add(old.parent().unwrap_or(dir), old.clone(), base)?
                    }
                }
                Kind::Pack => {
                    let m = f.pack.as_ref().unwrap();
                    let entries = localpack.get(&m.key);
                    ensure!(
                        entries.is_none_or(|v| v.len() == 1),
                        "Multiple copies of {}. Keep only one official copy.",
                        m.label()
                    );
                    let dest = packs.join(&f.name);
                    let old = entries.map(|v| v[0].clone()).unwrap_or(dest.clone());
                    if present(&dest)? {
                        real(&dest, false)?;
                        if let Some(existing) = Meta::open(&dest)? {
                            ensure!(
                                existing.key == m.key,
                                "A different pack occupies {}",
                                dest.display()
                            )
                        } else {
                            ensure!(
                                legacy_matches(&dest, &m.index)?,
                                "An unrecognised pack occupies {}. Move it first.",
                                dest.display()
                            )
                        }
                    }
                    add(&packs, old, if managed { &packs } else { &root })?
                }
            }
        }
        let mut obsolete_helpers = Vec::new();
        for (dir, _, current, _) in &installed {
            if managed { continue; }
            let entries = obsolete(dir, current, v, include_str!("update/legacy-helpers.txt"))?;
            obsolete_helpers.extend(entries);
        }
        Ok(Self {
            release,
            changes,
            obsolete_helpers,
            root,
            plugins: install.plugins,
        })
    }
    pub fn download_bytes(&self) -> u64 {
        let mut seen = BTreeSet::new();
        self.changes
            .iter()
            .filter(|c| seen.insert(&c.entry.name))
            .map(|c| c.entry.compressed)
            .sum()
    }
}
fn legacy_matches(p: &Path, expected: &str) -> Result<bool> {
    let mut f = File::open(p)?;
    let mut h = [0u8; 12];
    f.read_exact(&mut h)?;
    if &h[..8] != b"CCTVAN01" {
        return Ok(false);
    }
    let len = u64::from(u32::from_le_bytes(h[8..].try_into()?)) * 36;
    let mut d = Sha256::new();
    d.update(h);
    ensure!(
        io::copy(&mut f.take(len), &mut d)? == len,
        "Incomplete pack index"
    );
    Ok(hex(&d.finalize()) == expected)
}
#[derive(Debug)]
pub struct Applied {
    pub restart: Option<PathBuf>,
    pub backups: Vec<PathBuf>,
    pub leftovers: Vec<PathBuf>,
}
type Stage = (Change, tempfile::NamedTempFile);
// Download workers can wait for the optional helper. The final Setup launch
// runs on the UI thread and must only take a fresh snapshot.
fn game_closed(_worker: Option<(&AtomicBool, &mut dyn FnMut(String))>) -> Result<()> {
    #[cfg(windows)]
    windows::game_closed(_worker)?;
    Ok(())
}
fn canceled(cancel: &AtomicBool) -> Result<()> {
    ensure!(
        !cancel.load(Ordering::Relaxed),
        "Update cancelled before installation."
    );
    Ok(())
}

fn unpack(
    input: &mut File,
    offset: u64,
    e: &Entry,
    dest: &mut tempfile::NamedTempFile,
    cancel: &AtomicBool,
) -> Result<()> {
    input.seek(SeekFrom::Start(offset))?;
    let mut decoder = flate2::read::DeflateDecoder::new(input.take(e.compressed));
    let mut h = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0; 128 * 1024];
    loop {
        canceled(cancel)?;
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size = size.checked_add(n as u64).context("Entry size overflow")?;
        ensure!(size <= e.size, "Invalid decompressed length");
        h.update(&buf[..n]);
        dest.write_all(&buf[..n])?
    }
    dest.as_file().sync_all()?;
    ensure!(
        decoder.total_in() == e.compressed && size == e.size && hex(&h.finalize()) == e.sha256,
        "Verification failed for {}",
        e.name
    );
    if let Some(m) = &e.pack {
        ensure!(
            Meta::open(dest.path())?.as_ref() == Some(m),
            "Pack label or version differs from release"
        );
        crate::vanilla::Pack::open(dest.path(), &m.index)?;
    }
    Ok(())
}
fn temp(folder: &Path) -> Result<tempfile::NamedTempFile> {
    if !present(folder)? {
        fs::create_dir(folder)?
    }
    real(folder, true)?;
    tempfile::Builder::new()
        .prefix(".ct-stage-")
        .suffix(".tmp")
        .tempfile_in(folder)
        .with_context(|| {
            format!(
                "Cannot write to {}. Choose a writable installation or update manually.",
                folder.display()
            )
        })
}
impl Plan {
    pub fn apply(
        &self,
        net: &impl Source,
        cancel: &AtomicBool,
        progress: impl FnMut(String),
    ) -> Result<Applied> {
        self.apply_with_backups(net, cancel, false, progress)
    }

    pub fn apply_with_backups(
        &self,
        net: &impl Source,
        cancel: &AtomicBool,
        keep_backups: bool,
        mut progress: impl FnMut(String),
    ) -> Result<Applied> {
        game_closed(Some((cancel, &mut progress)))?;
        let mut staged: Vec<Stage> = vec![];
        let mut full = None;
        for c in &self.changes {
            canceled(cancel)?;
            let f = &c.entry;
            let mut dest = temp(c.new.parent().context("No installation directory")?)?;
            if let Some((_, earlier)) = staged.iter().find(|(p, _)| p.entry.name == f.name) {
                io::copy(&mut earlier.reopen()?, &mut dest)?;
                dest.as_file().sync_all()?;
                ensure!(
                    file_hash(dest.path())? == f.sha256,
                    "Copy verification failed"
                );
            } else {
                let mut local = None;
                if full.is_none() {
                    let mut file = temp(&self.root)?;
                    let mut received = 0;
                    let mut mark = 0;
                    let status = net.fetch(
                        "github.com",
                        &asset(&format!("v{}", self.release.version), ZIP),
                        Some((f.offset, f.offset + f.compressed - 1)),
                        self.release.zip_size,
                        &mut |b| {
                            canceled(cancel)?;
                            received += b.len() as u64;
                            ensure!(received <= self.release.zip_size, "Archive too large");
                            file.write_all(b)?;
                            if received >= mark {
                                progress(format!(
                                    "Downloading {} · {:.1} MB",
                                    if received > f.compressed {
                                        "full archive"
                                    } else {
                                        &f.name
                                    },
                                    received as f32 / 1e6
                                ));
                                mark = received + 1_000_000
                            }
                            Ok(())
                        },
                    )?;
                    match status {
                        200 => {
                            ensure!(
                                received == self.release.zip_size
                                    && file_hash(file.path())? == self.release.zip_sha256,
                                "Full ZIP verification failed"
                            );
                            full = Some(file)
                        }
                        206 => {
                            ensure!(
                                received == f.compressed,
                                "Incomplete download of {}",
                                f.name
                            );
                            local = Some(file)
                        }
                        _ => bail!("The release archive could not be downloaded (HTTP {status})"),
                    }
                }
                progress(format!("Verifying {}", f.name));
                if let Some(tmp) = &mut full {
                    unpack(tmp.as_file_mut(), f.offset, f, &mut dest, cancel)?
                } else {
                    unpack(
                        local
                            .as_mut()
                            .context("Missing release stream")?
                            .as_file_mut(),
                        0,
                        f,
                        &mut dest,
                        cancel,
                    )?
                }
            }
            staged.push((c.clone(), dest));
        }
        drop(full);
        canceled(cancel)?;
        game_closed(Some((cancel, &mut progress)))?;
        canceled(cancel)?;
        // An in-place patch keeps the same name. A second Studio or Setup
        // could have installed a later release while we were downloading.
        #[cfg(windows)]
        if let Some(studio) = self.changes.iter().find(|c| c.entry.kind == Kind::Studio
            && stable_name(&c.new, STUDIO_EXE)) {
            let packs = installed::layout(&self.root, self.plugins.as_deref())?;
            ensure!(binary_version(&studio.new)? == version(PRODUCT)?
                && self.changes.iter().filter(|c| c.entry.kind == Kind::Pack)
                    .all(|c| c.new.parent() == Some(packs.as_path())),
                "The installation changed during download. Restart Studio and check again.");
        }
        if let Some(dir) = &self.plugins {
            let (d, h) = plugin_pair(dir)?;
            if stable_name(&d, RECORDER_DLL) {
                ensure!(binary_version(&d)? <= version(&self.release.version)?,
                    "A newer recorder was installed during download. Check again.");
            }
            for c in &self.changes {
                if (c.new.parent() == Some(dir) || c.new.parent() == h.parent())
                    && c.old.as_ref() != Some(&d)
                    && c.old.as_ref() != Some(&h)
                {
                    bail!("The selected game plugins changed. Check again.")
                }
            }
        }
        progress("Installing verified files. Please keep Studio open.".to_string());
        let mut done = commit(staged, keep_backups)?;
        if let Some(exe) = &done.restart && stable_name(exe, STUDIO_EXE) {
            // The executable's own version is authoritative. Windows Apps is
            // only a display hint and must never invalidate a completed patch.
            let _ = installed::record_version(&self.root, &self.release.version);
        }
        // No obsolete helper is touched if an update failed or rolled back.
        for (path, hash) in &self.obsolete_helpers {
            match retire_helper(path, hash, keep_backups) {
                Ok(Some(folder)) => done.backups.push(folder),
                Ok(None) => (),
                Err(_) => done.leftovers.push(path.clone()),
            }
        }
        Ok(done)
    }
}

// Only exact filenames with a known published SHA-256 are eligible. Never
// remove the active helper through this path, even during a version upgrade.
fn obsolete(
    plugins: &Path,
    current: &Path,
    target: Version,
    catalogue: &str,
) -> Result<Vec<(PathBuf, String)>> {
    let mut out = Vec::new();
    if !present(plugins)? {
        return Ok(out);
    }
    real(plugins, true)?;
    let current_version = component(current, "castle-telemetry-art-v", ".exe");
    for line in catalogue.lines() {
        let Some((name, hash)) = line.split_once(' ') else { continue };
        let Some(v) = component(Path::new(name), "castle-telemetry-art-v", ".exe") else { continue };
        if v >= target || Some(v) == current_version || digest(hash).is_none()
            || Path::new(name).file_name() != Some(std::ffi::OsStr::new(name)) {
            continue;
        }
        let path = plugins.join(name);
        if real(&path, false).is_ok() && file_hash(&path).is_ok_and(|actual| actual == hash) {
            out.push((path, hash.to_owned()));
        }
    }
    Ok(out)
}

fn retire_helper(path: &Path, hash: &str, keep: bool) -> Result<Option<PathBuf>> {
    let plugins = path.parent().context("Missing plugin folder")?;
    real(plugins, true)?;
    real(path, false)?;
    ensure!(file_hash(path)? == hash, "The obsolete helper changed");
    let base = plugins.parent().context("Missing installation root")?;
    real(base, true)?;
    let parent = if keep {
        let folder = base.join("telemetry-update-backups");
        if !present(&folder)? { fs::create_dir(&folder)?; }
        real(&folder, true)?;
        folder
    } else {
        plugins.to_owned()
    };
    let dir = tempfile::Builder::new().prefix("retired-helper-").tempdir_in(parent)?;
    let moved = dir.path().join(path.file_name().context("Missing helper name")?);
    fs::rename(path, &moved)?;
    let dir = dir.keep();
    if real(&moved, false).is_err() || !file_hash(&moved).is_ok_and(|v| v == hash) {
        if !present(path)? { fs::rename(&moved, path)?; }
        let _ = fs::remove_dir(&dir);
        bail!("Obsolete helper changed during cleanup");
    }
    if keep { return Ok(Some(dir)); }
    if let Err(err) = fs::remove_file(&moved) {
        if !present(path)? { fs::rename(&moved, path)?; }
        let _ = fs::remove_dir(&dir);
        return Err(err.into());
    }
    fs::remove_dir(dir)?;
    Ok(None)
}

const TEMP_PREFIX: &str = ".ct-rollback-";
const STUDIO_BACKUP: &str = "previous-studio.bak";
const COMPLETED: &str = "installed.json";

/// A running Windows executable can be renamed but still deny deletion.
/// Only a successful installation may leave this receipt for the new Studio.
/// No paths are supplied by the receipt.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    previous: String,
    installed: String,
    sha256: String,
}

fn defer_studio_cleanup(dir: &Path, new: &Path) -> Result<()> {
    let [a, b, c] = if stable_name(new, STUDIO_EXE) {
        binary_version(new)?
    } else {
        component(new, "castle-telemetry-studio-v", ".exe").context("Unexpected Studio filename")?
    };
    real(dir, true)?;
    let old = dir.join(STUDIO_BACKUP);
    real(&old, false)?;
    let receipt = Receipt {
        previous: PRODUCT.to_string(),
        installed: format!("{a}.{b}.{c}"),
        sha256: file_hash(&old)?,
    };
    let mut marker = File::create_new(dir.join(COMPLETED))?;
    marker.write_all(&serde_json::to_vec(&receipt)?)?;
    marker.sync_all()?;
    Ok(())
}

fn cleanup_completed(dir: &Path, current: &str) -> Result<()> {
    ensure!(
        dir.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with(TEMP_PREFIX)),
        "Unknown temporary directory"
    );
    real(dir, true)?;
    let marker = dir.join(COMPLETED);
    let old = dir.join(STUDIO_BACKUP);
    real(&marker, false)?;
    real(&old, false)?;
    ensure!(
        fs::read_dir(dir)?.count() == 2,
        "Unexpected files in temporary directory"
    );
    let receipt: Receipt = serde_json::from_reader(File::open(&marker)?.take(1024))?;
    ensure!(
        receipt.installed == current
            && version(&receipt.previous)? < version(current)?
            && file_hash(&old)? == receipt.sha256,
        "Unrecognised temporary copy"
    );
    fs::remove_file(&old)?;
    fs::remove_file(&marker)?;
    fs::remove_dir(dir)?;
    Ok(())
}

/// Never recursively remove an update directory. An interrupted update may
/// still hold the only copy of a previous installation.
pub fn cleanup_after_restart() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if !stable_name(&exe, STUDIO_EXE)
        && component(&exe, "castle-telemetry-studio-v", ".exe") != version(PRODUCT).ok() {
        return;
    }
    let Some(root) = exe.parent() else { return };
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
            continue;
        }
        // The launching Studio may still be releasing the old image.
        let path = entry.path();
        for delay in [0, 300, 1500] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            let Err(e) = cleanup_completed(&path, PRODUCT) else {
                break;
            };
            if !e.downcast_ref::<io::Error>().is_some_and(|e| {
                e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(32 | 33))
            }) {
                break;
            }
        }
    }
}

fn commit(staged: Vec<Stage>, keep_backups: bool) -> Result<Applied> {
    use std::collections::BTreeMap;
    let mut backups = BTreeMap::<PathBuf, PathBuf>::new();
    let mut journal = Vec::<(PathBuf, Option<(PathBuf, PathBuf)>, bool)>::new();
    let mut restart = None;
    let apply = (|| -> Result<()> {
        for (c, file) in staged {
            let path = c.new;
            real(path.parent().unwrap(), true)?;
            if c.old.as_ref() != Some(&path) {
                ensure!(
                    !present(&path)?,
                    "A new file appeared at {}. Check again.",
                    path.display()
                )
            }
            let saved = if let Some(old) = c.old {
                real(&old, false)?;
                if !backups.contains_key(&c.backup_root) {
                    real(&c.backup_root, true)?;
                    let tmp = if keep_backups {
                        let dir = c.backup_root.join("telemetry-update-backups");
                        if !present(&dir)? {
                            fs::create_dir(&dir)?
                        }
                        real(&dir, true)?;
                        tempfile::Builder::new()
                            .prefix(&format!("v{PRODUCT}-"))
                            .tempdir_in(dir)?
                    } else {
                        tempfile::Builder::new()
                            .prefix(TEMP_PREFIX)
                            .tempdir_in(&c.backup_root)?
                    };
                    // Take ownership now, before moving originals. A failed
                    // restoration must leave recoverable files on disk.
                    backups.insert(c.backup_root.clone(), tmp.keep());
                }
                let backup = if c.entry.kind == Kind::Studio && !keep_backups {
                    backups[&c.backup_root].join(STUDIO_BACKUP)
                } else {
                    backups[&c.backup_root].join(format!(
                        "{}-{}.bak",
                        journal.len(),
                        old.file_name().unwrap().to_string_lossy()
                    ))
                };
                fs::rename(&old, &backup).with_context(|| {
                    format!(
                        "Cannot move {} to backup. Close other copies or update manually.",
                        old.display()
                    )
                })?;
                Some((old, backup))
            } else {
                None
            };
            if c.entry.kind == Kind::Studio {
                restart = Some(path.clone())
            }
            journal.push((path.clone(), saved, false));
            file.persist_noclobber(&path)
                .map_err(|err| err.error)
                .with_context(|| format!("Cannot install {}", path.display()))?;
            journal.last_mut().unwrap().2 = true;
        }
        Ok(())
    })();
    if let Err(e) = apply {
        let mut trouble = vec![];
        for (path, saved, persisted) in journal.into_iter().rev() {
            if persisted && fs::remove_file(&path).is_err() {
                trouble.push(path)
            }
            if let Some((old, backup)) = saved
                && (old.exists() || fs::rename(&backup, &old).is_err())
            {
                trouble.push(backup)
            }
        }
        for dir in backups.values() {
            // Only succeeds for an empty directory.
            let _ = fs::remove_dir(dir);
        }
        if !trouble.is_empty() {
            bail!("{e:#}. Rollback needs attention. Check {trouble:?}")
        }
        return Err(e.context("Installation stopped. Earlier files restored"));
    }
    let mut leftovers = vec![];
    if !keep_backups {
        let mut deferred = None;
        for (path, saved, _) in journal {
            let Some((_, old)) = saved else { continue };
            if fs::remove_file(&old).is_err() {
                if restart.as_ref() == Some(&path)
                    && let Some(dir) = old.parent()
                    && defer_studio_cleanup(dir, &path).is_ok()
                {
                    deferred = Some(dir.to_path_buf());
                } else {
                    leftovers.push(old);
                }
            }
        }
        for dir in backups.values() {
            if Some(dir) != deferred.as_ref()
                && fs::remove_dir(dir).is_err()
                && !leftovers.iter().any(|p| p.parent() == Some(dir))
            {
                leftovers.push(dir.clone());
            }
        }
        backups.clear();
    }
    Ok(Applied {
        restart,
        backups: backups.into_values().collect(),
        leftovers,
    })
}

#[cfg(test)]
mod tests;
