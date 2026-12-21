// No HTTP requests, installed files or game data required by the default tests.
use super::*;
use flate2::{Compression, write::DeflateEncoder};
use std::cell::Cell;

struct Memory {
    zip: Vec<u8>,
    full: bool,
    truncate: bool,
    calls: Cell<usize>,
}
impl Source for Memory {
    fn fetch(
        &self,
        host: &str,
        path: &str,
        range: Option<(u64, u64)>,
        limit: u64,
        write: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<u32> {
        assert_eq!(host, "github.com");
        assert_eq!(path, asset("v9.1.0", ZIP));
        let (a, b) = range.unwrap();
        let buf = if self.full {
            &self.zip[..]
        } else {
            &self.zip[a as usize..=b as usize]
        };
        assert!(buf.len() as u64 <= limit);
        self.calls.set(self.calls.get() + 1);
        for part in buf[..buf.len() - usize::from(self.truncate)].chunks(7) {
            write(part)?;
        }
        Ok(if self.full { 200 } else { 206 })
    }
}
fn pack(key: &str, data: &[u8]) -> (Meta, Vec<u8>) {
    let mut raw = b"CCTVAN01".to_vec();
    raw.extend(1u32.to_le_bytes());
    raw.extend(Sha256::digest(data));
    raw.extend((data.len() as u32).to_le_bytes());
    let meta = Meta {
        key: key.into(),
        name: key.into(),
        version: "3.3".into(),
        index: sha(&raw),
    };
    raw.extend(data);
    meta.write(&mut raw).unwrap();
    (meta, raw)
}
fn fixture() -> (Release, Memory) {
    let mut zip = vec![];
    let mut files = vec![];
    let mut add = |name: &str, kind: Kind, data: &[u8], pack: Option<Meta>| {
        let mut e = DeflateEncoder::new(Vec::new(), Compression::fast());
        e.write_all(data).unwrap();
        let bytes = e.finish().unwrap();
        files.push(Entry {
            name: name.to_owned(),
            kind,
            offset: zip.len() as u64,
            compressed: bytes.len() as u64,
            size: data.len() as u64,
            sha256: sha(data),
            pack,
        });
        zip.extend(bytes);
    };
    add(
        "castle-telemetry-studio-v9.1.0.exe",
        Kind::Studio,
        b"updated studio",
        None,
    );
    add(
        "castle-telemetry-v9.1.0.dll",
        Kind::Dll,
        b"updated plugin",
        None,
    );
    add(
        "castle-telemetry-art-v9.1.0.exe",
        Kind::Helper,
        b"updated helper",
        None,
    );
    add("NOTICES.txt", Kind::Notices, b"updated notices", None);
    for key in ["vanilla", "mod", "extra"] {
        let (meta, data) = pack(key, key.as_bytes());
        add(
            &format!("castle-{key}-3.3.cctpack"),
            Kind::Pack,
            &data,
            Some(meta),
        );
    }
    (
        Release {
            schema: 1,
            version: "9.1.0".into(),
            zip_sha256: sha(&zip),
            zip_size: zip.len() as u64,
            files,
        },
        Memory {
            zip,
            full: false,
            truncate: false,
            calls: Cell::new(0),
        },
    )
}
fn install(dir: &Path) -> Install {
    let root = dir.join("viewer");
    let p = root.join("plugins");
    let game = dir.join("game/plugins");
    let art = root.join("resource_packs");
    for path in [&p, &game, &art] {
        fs::create_dir_all(path).unwrap();
    }
    let studio = root.join(format!("castle-telemetry-studio-v{PRODUCT}.exe"));
    fs::write(&studio, "old studio").unwrap();
    fs::write(root.join("NOTICES.txt"), "notices").unwrap();
    fs::write(game.parent().unwrap().join("castle.exe"), "game").unwrap();
    for dir in [&p, &game] {
        fs::write(
            dir.join(format!("castle-telemetry-v{PRODUCT}.dll")),
            "original plugin",
        )
        .unwrap();
        fs::write(
            dir.join(format!("castle-telemetry-art-v{PRODUCT}.exe")),
            "original helper",
        )
        .unwrap();
    }
    for name in ["ping.dll", "castle-telemetry.ini"] {
        fs::write(game.join(name), "leave alone").unwrap();
    }
    for (file, key, data) in [
        ("castle-vanilla-3.3", "vanilla", "vanilla"),
        ("castle-mod-2.0", "mod", "old mod"),
        ("castle-personal", "custom-other", "mine"),
    ] {
        fs::write(
            art.join(format!("{file}.cctpack")),
            pack(key, data.as_bytes()).1,
        )
        .unwrap();
    }
    Install {
        studio,
        plugins: Some(game),
    }
}
#[test]
fn current_clients_fetch_the_index_without_downloading_or_launching_setup() -> Result<()> {
    struct Index(Vec<u8>, String, u64);
    impl Source for Index {
        fn fetch(&self, host: &str, path: &str, range: Option<(u64, u64)>, _: u64,
                 write: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<u32> {
            assert!(range.is_none());
            if host == "api.github.com" {
                assert_eq!(path, format!("/repos/{OWNER}/releases/latest"));
                write(&serde_json::to_vec(&serde_json::json!({
                    "tag_name":"v9.1.0","draft":false,"prerelease":false,
                    "assets":[
                        {"name":INSTALLED_MANIFEST,"state":"uploaded","size":self.0.len(),
                         "digest":format!("sha256:{}",sha(&self.0))},
                        {"name":ZIP,"state":"uploaded","size":self.2,"digest":format!("sha256:{}",self.1)}
                    ]
                }))?)?;
            } else {
                assert_eq!(host, "github.com");
                assert_eq!(path, asset("v9.1.0", INSTALLED_MANIFEST));
                write(&self.0)?;
            }
            Ok(200)
        }
    }
    let (release, _) = fixture();
    let net = Index(serde_json::to_vec(&release)?, release.zip_sha256, release.zip_size);
    assert!(matches!(available(&net)?, InstalledUpdate::Patch(_)));
    Ok(())
}

#[test]
fn installed_viewer_updates_in_place_and_uses_the_setup_pack_folder() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut local = install(tmp.path());
    let root = local.studio.parent().unwrap().to_owned();
    let packs = tmp.path().join("My packs");
    fs::rename(root.join("resource_packs"), &packs)?;
    let stable = root.join(STUDIO_EXE);
    fs::rename(&local.studio, &stable)?;
    local.studio = stable.clone();
    local.plugins = None;
    let (r, net) = fixture();
    let plan = Plan::plan(r, local, Some(packs.clone()))?;
    assert!(plan.changes.iter().all(|c| match c.entry.kind {
        Kind::Studio => c.new == stable && c.old.as_ref() == Some(&stable),
        Kind::Pack => c.new.parent() == Some(&packs) && c.backup_root == packs
            && !c.entry.name.contains("vanilla"),
        Kind::Notices => c.new == root.join("NOTICES.txt"),
        _ => false,
    }));
    assert!(plan.download_bytes() < plan.release.zip_size);
    if cfg!(windows) {
        // This fixture is deliberately outside the registered installation.
        // The real Windows layout is exercised by installed_windows_layout.
        assert!(plan.apply(&net, &AtomicBool::new(false), |_| {}).is_err());
        assert_eq!(fs::read(stable)?, b"old studio");
        return Ok(());
    }
    let result = plan.apply(&net, &AtomicBool::new(false), |_| {})?;
    assert_eq!(result.restart.as_ref(), Some(&stable));
    assert_eq!(net.calls.get(), 4);
    assert_eq!(fs::read(stable)?, b"updated studio");
    assert!(!root.join("resource_packs").exists());
    assert!(packs.join("castle-personal.cctpack").exists());
    assert!(packs.join("castle-extra-3.3.cctpack").exists());
    assert!(!root.join("plugins/castle-telemetry-v9.1.0.dll").exists());
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Read-only check of the disposable Setup smoke-test installation"]
fn installed_windows_layout() -> Result<()> {
    let base = PathBuf::from(std::env::var_os("CT_TEST_INSTALL").unwrap());
    let root = base.join("Studio");
    let game = base.join("CastleCrashers");
    let studio = root.join(STUDIO_EXE);
    let plugins = game.join("plugins");
    let (r, _) = fixture();
    let install = Install { studio: studio.clone(), plugins: Some(plugins.clone()) };
    let plan = Plan::make(r.clone(), install)?;
    let path = |kind| plan.changes.iter().find(|c| c.entry.kind == kind).unwrap().new.clone();
    assert_eq!(path(Kind::Studio), studio);
    assert_eq!(path(Kind::Dll), plugins.join(RECORDER_DLL));
    assert_eq!(path(Kind::Helper), game.join("CastleTelemetry").join(HELPER_EXE));
    assert!(path(Kind::Pack).starts_with(base.join("Custom packs")));
    let viewer = Plan::make(r, Install { studio, plugins: None })?;
    assert!(viewer.changes.iter().all(|c| !matches!(c.entry.kind, Kind::Dll | Kind::Helper)));
    installed::record_version(&root, PRODUCT)?;
    Ok(())
}

#[test]
fn both_download_modes_update_only_selected_files() {
    for full in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let local = install(tmp.path());
        let game = local.plugins.clone().unwrap();
        let (release, mut net) = fixture();
        net.full = full;
        let plan = Plan::make(release.clone(), local.clone()).unwrap();
        assert_eq!(plan.changes.len(), 8);
        assert!(
            !plan
                .changes
                .iter()
                .any(|c| c.entry.name.contains("vanilla"))
        );
        assert_eq!(
            plan.download_bytes(),
            release.zip_size - release.files[4].compressed
        );
        let done = plan
            .apply_with_backups(&net, &AtomicBool::new(false), true, |_| {})
            .unwrap();
        assert_eq!(net.calls.get(), if full { 1 } else { 6 });
        assert_eq!(done.backups.len(), 2);
        let mut saved = 0;
        for root in done.backups {
            for item in fs::read_dir(root).unwrap() {
                assert_eq!(item.unwrap().path().extension().unwrap(), "bak");
                saved += 1;
            }
        }
        assert_eq!(saved, 7);
        assert_eq!(fs::read(done.restart.unwrap()).unwrap(), b"updated studio");
        assert!(!local.studio.exists());
        for c in &plan.changes {
            assert_eq!(file_hash(&c.new).unwrap(), c.entry.sha256);
        }
        assert!(
            !plan
                .root
                .join("resource_packs/castle-mod-2.0.cctpack")
                .exists()
        );
        assert_eq!(
            fs::read(plan.root.join("resource_packs/castle-personal.cctpack")).unwrap(),
            pack("custom-other", b"mine").1
        );
        for name in ["ping.dll", "castle-telemetry.ini"] {
            assert_eq!(fs::read(game.join(name)).unwrap(), b"leave alone");
        }
        assert_eq!(
            fs::read(plugin_pair(&game).unwrap().0).unwrap(),
            b"updated plugin"
        );
    }
}
#[test]
fn never_update_a_game_folder_by_default() {
    let tmp = tempfile::tempdir().unwrap();
    let mut local = install(tmp.path());
    local.plugins = None;
    fs::write(local.studio.parent().unwrap().join("castle.exe"), b"game").unwrap();
    let (release, _) = fixture();
    let plan = Plan::make(release, local).unwrap();
    assert!(
        !plan
            .changes
            .iter()
            .any(|c| matches!(c.entry.kind, Kind::Dll | Kind::Helper))
    );
}
#[test]
fn decline_truncation_corruption_cancel_and_wrong_pack() {
    for case in 0..5 {
        let tmp = tempfile::tempdir().unwrap();
        let local = install(tmp.path());
        let (mut release, mut net) = fixture();
        match case {
            0 => net.truncate = true,
            1 => net.zip[0] ^= 0x4f,
            2 => {
                net.full = true;
                net.zip[0] ^= 0x3a
            }
            3 => {
                release
                    .files
                    .last_mut()
                    .unwrap()
                    .pack
                    .as_mut()
                    .unwrap()
                    .name = "wrong".into()
            }
            _ => {}
        }
        let plan = Plan::make(release, local.clone()).unwrap();
        let cancel = AtomicBool::new(false);
        assert!(
            plan.apply(&net, &cancel, |_| if case == 4 {
                cancel.store(true, Ordering::Relaxed);
            })
            .is_err()
        );
        assert_eq!(fs::read(local.studio).unwrap(), b"old studio");
        assert!(!plan.root.join("telemetry-update-backups").exists());
        for c in &plan.changes {
            assert!(!c.new.exists() || c.old.as_ref() == Some(&c.new));
        }
        let d = plugin_pair(&local.plugins.unwrap()).unwrap().0;
        assert_eq!(fs::read(d).unwrap(), b"original plugin");
    }
}
#[test]
fn late_conflict_rolls_back_earlier_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let local = install(tmp.path());
    let (release, net) = fixture();
    let plan = Plan::make(release, local.clone()).unwrap();
    let late = plan.changes.last().unwrap().new.clone();
    let err = plan
        .apply(&net, &AtomicBool::new(false), |s| {
            if s.starts_with("Installing") {
                fs::write(&late, "someone else").unwrap();
            }
        })
        .unwrap_err();
    assert!(err.to_string().contains("restored"));
    assert_no_temporary_files(&plan.root);
    assert_no_temporary_files(local.plugins.as_ref().unwrap().parent().unwrap());
    assert_eq!(fs::read(&late).unwrap(), b"someone else");
    assert_eq!(fs::read(local.studio).unwrap(), b"old studio");
    assert_eq!(fs::read(plan.root.join("NOTICES.txt")).unwrap(), b"notices");
    assert_eq!(
        fs::read(plugin_pair(&local.plugins.unwrap()).unwrap().1).unwrap(),
        b"original helper"
    );
    assert!(
        plan.root
            .join("resource_packs/castle-mod-2.0.cctpack")
            .exists()
    );
    assert!(
        !plan
            .root
            .join("resource_packs/castle-mod-3.3.cctpack")
            .exists()
    );
}
#[test]
fn reject_untrusted_filenames_ambiguous_game_installations_and_ranges() {
    let (release, _) = fixture();
    for wrong in [
        "../game.dll",
        "C:control",
        "other.dll",
        "castle-telemetry-v9.1.0.exe",
        "..\\file.dll",
    ] {
        let mut r = release.clone();
        r.files[1].name = wrong.into();
        assert!(r.check().is_err());
    }
    for bad in ["0.7.1-beta", "01.2.3", "0.7", "0.7.1.0", "+1.1.2"] {
        assert!(version(bad).is_err());
    }
    let mut r = release.clone();
    r.files[1].offset = 0;
    assert!(r.check().is_err());
    r.files[1].offset = u64::MAX;
    assert!(r.check().is_err());
    let tmp = tempfile::tempdir().unwrap();
    let local = install(tmp.path());
    let game = local.plugins.unwrap();
    let (dll, _) = plugin_pair(&game).unwrap();
    fs::write(game.join("castle-telemetry-v0.0.1.dll"), "other").unwrap();
    assert!(plugin_pair(&game).is_err());
    fs::remove_file(dll).unwrap();
    assert!(plugin_pair(&game).is_err());
    fs::remove_file(game.parent().unwrap().join("castle.exe")).unwrap();
    assert!(plugin_pair(&game).is_err());
}
#[test]
fn metadata_requires_matching_github_tag_and_digests() {
    let (r, _) = fixture();
    let mut buf = serde_json::to_vec(&r).unwrap();
    let mut g = Github {
        tag_name: "v9.1.0".into(),
        draft: false,
        prerelease: false,
        assets: vec![
            Asset {
                name: INSTALLED_MANIFEST.into(),
                digest: Some(format!("sha256:{}", sha(&buf))),
                size: buf.len() as u64,
                state: "uploaded".into(),
            },
            Asset {
                name: ZIP.into(),
                digest: Some(format!("sha256:{}", r.zip_sha256)),
                size: r.zip_size,
                state: "uploaded".into(),
            },
        ],
    };
    decode(&g, &buf).unwrap();
    g.tag_name = "v9.1.1".into();
    assert!(decode(&g, &buf).is_err());
    g.tag_name = "v9.1.0".into();
    g.prerelease = true;
    assert!(decode(&g, &buf).is_err());
    g.prerelease = false;
    g.assets[1].size += 1;
    assert!(decode(&g, &buf).is_err());
    g.assets[1].size -= 1;
    buf[0] ^= 1;
    assert!(decode(&g, &buf).is_err());
    g.assets[0].digest = None;
    assert!(decode(&g, &buf).is_err());
}

#[test]
#[ignore = "needs final portable ZIP and update manifest"]
fn release_zip_ranges() {
    let dir = PathBuf::from(std::env::var_os("CT_RELEASE_DIR").unwrap());
    let r: Release = serde_json::from_slice(&fs::read(dir.join(MANIFEST)).unwrap()).unwrap();
    r.check().unwrap();
    assert_eq!(r.version, PRODUCT);
    let path = dir.join(ZIP);
    assert_eq!(r.zip_sha256, file_hash(&path).unwrap());
    let mut zip = File::open(&path).unwrap();
    assert_eq!(r.zip_size, zip.metadata().unwrap().len());
    for e in &r.files {
        let mut temp = tempfile::NamedTempFile::new().unwrap();
        unpack(&mut zip, e.offset, e, &mut temp, &AtomicBool::new(false)).unwrap();
        println!("Verified {} ({} bytes)", e.name, e.size);
    }
}

/// Exercise an installed game and a missing add-on using only a throwaway
/// folder and the same ZIP ranges that the Windows client would request.
#[test]
#[ignore = "needs the release ZIP and its exact packs"]
fn release_repair_and_install_existing_pair() {
    struct Archive(PathBuf);
    impl Source for Archive {
        fn fetch(
            &self,
            host: &str,
            path: &str,
            range: Option<(u64, u64)>,
            _: u64,
            writer: &mut dyn FnMut(&[u8]) -> Result<()>,
        ) -> Result<u32> {
            assert_eq!(host, "github.com");
            assert_eq!(path, asset(&format!("v{PRODUCT}"), ZIP));
            let (start, end) = range.unwrap();
            let mut f = File::open(&self.0)?;
            f.seek(SeekFrom::Start(start))?;
            let mut span = f.take(end - start + 1);
            let mut buf = [0; 65536];
            loop {
                let n = span.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                writer(&buf[..n])?;
            }
            Ok(206)
        }
    }
    let dir = PathBuf::from(std::env::var_os("CT_RELEASE_DIR").unwrap());
    let packs = PathBuf::from(std::env::var_os("CT_PACK_DIR").unwrap());
    let archive = Archive(dir.join(ZIP));
    let release: Release = serde_json::from_slice(&fs::read(dir.join(MANIFEST)).unwrap()).unwrap();
    let sandbox = tempfile::tempdir().unwrap();
    let local = install(sandbox.path());
    let root = local.studio.parent().unwrap();
    let game = local.plugins.as_ref().unwrap();
    let (dll, helper) = plugin_pair(game).unwrap();
    fs::rename(&dll, game.join("castle-telemetry-v0.7.0.dll")).unwrap();
    fs::rename(&helper, game.join("castle-telemetry-art-v0.7.0.exe")).unwrap();
    let mut zip = File::open(&archive.0).unwrap();
    let cancel = AtomicBool::new(false);
    for e in &release.files {
        let dest = match e.kind {
            Kind::Dll | Kind::Helper => root.join("plugins").join(&e.name),
            Kind::Pack => {
                if e.pack.as_ref().unwrap().key == "troll-mod" {
                    continue;
                }
                let output = root.join("resource_packs").join(&e.name);
                if output.exists() {
                    fs::remove_file(&output).unwrap();
                }
                let source = packs.join(&e.name);
                if fs::hard_link(&source, &output).is_err() {
                    fs::copy(&source, &output).unwrap();
                }
                continue;
            }
            _ => root.join(&e.name),
        };
        let mut output = temp(dest.parent().unwrap()).unwrap();
        unpack(&mut zip, e.offset, e, &mut output, &cancel).unwrap();
        output.persist(dest).unwrap();
    }
    let plan = Plan::make(release.clone(), local.clone()).unwrap();
    assert_eq!(plan.changes.len(), 3);
    assert!(
        plan.changes
            .iter()
            .all(|c| c.new.parent() == Some(game.as_path())
                || c.entry.pack.as_ref().unwrap().key == "troll-mod")
    );
    println!(
        "Planned {} compressed bytes for a missing add-on and the old game pair",
        plan.download_bytes()
    );
    let result = plan.apply(&archive, &cancel, |_| {}).unwrap();
    assert!(result.backups.is_empty() && result.leftovers.is_empty());
    assert_eq!(fs::read(game.join("ping.dll")).unwrap(), b"leave alone");
    assert_eq!(
        fs::read(game.join("castle-telemetry.ini")).unwrap(),
        b"leave alone"
    );
    assert!(Plan::make(release, local).unwrap().changes.is_empty());
}

fn assert_no_temporary_files(root: &Path) {
    for entry in fs::read_dir(root).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(!name.to_string_lossy().starts_with(TEMP_PREFIX), "{name:?}");
        assert!(
            !name.to_string_lossy().starts_with(".ct-stage-"),
            "{name:?}"
        );
    }
}

#[test]
fn successful_update_without_backups_preserves_older_backups_and_unrelated_files() {
    let tmp = tempfile::tempdir().unwrap();
    let local = install(tmp.path());
    let root = local.studio.parent().unwrap();
    let game = local.plugins.as_ref().unwrap();
    let old = root.join("telemetry-update-backups/older");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("saved.bak"), "keep").unwrap();
    let (release, net) = fixture();
    let plan = Plan::make(release, local.clone()).unwrap();
    let done = plan.apply(&net, &AtomicBool::new(false), |_| {}).unwrap();
    assert!(done.backups.is_empty() && done.leftovers.is_empty());
    assert_no_temporary_files(root);
    assert_no_temporary_files(game.parent().unwrap());
    assert!(
        !game
            .parent()
            .unwrap()
            .join("telemetry-update-backups")
            .exists()
    );
    assert_eq!(fs::read(old.join("saved.bak")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(old.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(fs::read(game.join("ping.dll")).unwrap(), b"leave alone");
    assert_eq!(
        fs::read(game.join("castle-telemetry.ini")).unwrap(),
        b"leave alone"
    );
    for change in &plan.changes {
        assert_eq!(file_hash(&change.new).unwrap(), change.entry.sha256);
    }
}

#[test]
fn startup_only_removes_the_old_studio_of_a_completed_matching_install() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".ct-rollback-test");
    fs::create_dir(&dir).unwrap();
    let old = dir.join(STUDIO_BACKUP);
    fs::write(&old, b"locked studio").unwrap();
    let current = "9.1.0";
    assert!(cleanup_completed(&dir, current).is_err());
    assert!(old.exists());
    let exe = tmp.path().join("castle-telemetry-studio-v9.1.0.exe");
    defer_studio_cleanup(&dir, &exe).unwrap();
    assert!(cleanup_completed(&dir, "9.1.1").is_err());
    assert!(old.exists());
    fs::write(&old, b"replaced by another file").unwrap();
    assert!(cleanup_completed(&dir, current).is_err());
    assert_eq!(fs::read(&old).unwrap(), b"replaced by another file");
    fs::write(&old, b"locked studio").unwrap();
    fs::write(dir.join("unexpected"), b"keep").unwrap();
    assert!(cleanup_completed(&dir, current).is_err());
    assert!(old.exists());
    fs::remove_file(dir.join("unexpected")).unwrap();
    cleanup_completed(&dir, current).unwrap();
    assert!(!dir.exists());
}

#[test]
fn rollback_restores_originals_in_reverse_when_a_name_is_reused() {
    let tmp = tempfile::tempdir().unwrap();
    let local = install(tmp.path());
    let (release, _) = fixture();
    let plan = Plan::make(release, local.clone()).unwrap();
    let first = plan.changes[0].clone();
    let mut second = plan.changes[1].clone();
    assert_eq!(first.entry.kind, Kind::Studio);
    // The second file occupies the first filename. On a late conflict
    // rollback has to remove that file before restoring the original.
    second.new = local.studio.clone();
    second.old = None;
    let mut conflict = plan.changes[2].clone();
    conflict.new = plan.root.join("NOTICES.txt");
    conflict.old = None;
    let a = temp(&plan.root).unwrap();
    let b = temp(&plan.root).unwrap();
    let c = temp(&plan.root).unwrap();
    assert!(commit(vec![(first, a), (second, b), (conflict, c)], false).is_err());
    assert_eq!(fs::read(&local.studio).unwrap(), b"old studio");
    assert_no_temporary_files(&plan.root);
}

#[test]
fn startup_handoff_checks_file_and_game_pair_and_only_opens_the_update_dialog() {
    use super::startup::prepare;
    let temp = tempfile::tempdir().unwrap();
    let install = install(&temp.path().join("Local games & tools \u{2605}"));
    let plugins = install.plugins.unwrap();
    let (_, helper) = plugin_pair(&plugins).unwrap();
    let (release, _) = fixture();
    let path = install.studio.with_file_name("castle-telemetry-studio-v9.1.0.exe");
    fs::write(&path, b"updated studio").unwrap();
    let studio = prepare(path.clone(), &helper, &release).unwrap();
    let mut dispatched = false;
    studio.open_update(|exe, args, folder| {
        dispatched = true;
        assert_eq!(exe, path);
        assert_eq!(folder, path.parent().unwrap());
        let expected = format!("--no-reopen --update-game-plugins \"{}\"", plugins.display());
        assert_eq!(args, std::ffi::OsStr::new(&expected));
        true
    }).unwrap();
    assert!(dispatched);
    assert!(studio.open_update(|_, _, _| false).is_err());
    assert!(prepare(install.studio, &helper, &release).is_err());
    assert!(prepare(path.clone(), &plugins.join("unrelated.exe"), &release).is_err());
    fs::write(&path, b"changed studio").unwrap();
    assert!(studio.verified_file().is_err());
    assert!(studio.open_update(|_, _, _| panic!("unverified launch")).is_err());
    assert!(prepare(path, &helper, &release).is_err());
}

#[test]
fn startup_rejects_expandable_paths_before_the_desktop_handoff() {
    let temp = tempfile::tempdir().unwrap();
    let install = install(&temp.path().join("%TEMP%"));
    let (_, helper) = plugin_pair(&install.plugins.unwrap()).unwrap();
    let path = install.studio.with_file_name("castle-telemetry-studio-v9.1.0.exe");
    fs::write(&path, b"updated studio").unwrap();
    assert!(super::startup::prepare(path, &helper, &fixture().0).is_err());
}

#[test]
fn portable_studio_leaves_the_old_two_folder_installation_intact() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut local = install(tmp.path());
    let plugins = local.plugins.as_ref().unwrap();
    let (dll, art) = plugin_pair(plugins)?;
    let old = plugins.join("castle-telemetry-v0.9.3.dll");
    let helper = plugins.parent().unwrap().join("CastleTelemetry/castle-telemetry-art-v0.9.3.exe");
    fs::create_dir(helper.parent().unwrap())?;
    fs::rename(dll, &old)?;
    fs::rename(art, &helper)?;
    let (release, _) = fixture();
    assert!(Plan::make(release.clone(), local.clone()).unwrap_err().to_string().contains("Setup"));
    local.plugins = None;
    let plan = Plan::make(release, local)?;
    assert!(plan.changes.iter().all(|c| c.new.starts_with(&plan.root)));
    assert_eq!(fs::read(old)?, b"original plugin");
    assert_eq!(fs::read(helper)?, b"original helper");
    Ok(())
}

#[test]
fn setup_helper_lives_outside_plugins_and_can_offer_verified_studio() {
    let tmp = tempfile::tempdir().unwrap();
    let local = install(tmp.path());
    let folder = local.plugins.unwrap();
    let (old_dll, old_helper) = plugin_pair(&folder).unwrap();
    let dll = folder.join("castle-telemetry-v9.1.0.dll");
    fs::rename(old_dll, &dll).unwrap();
    assert!(plugin_pair(&folder).is_err());
    let helper = folder.parent().unwrap().join("CastleTelemetry/castle-telemetry-art-v9.1.0.exe");
    fs::create_dir(helper.parent().unwrap()).unwrap();
    fs::write(&helper, b"updated helper").unwrap();
    assert_eq!(plugin_pair(&folder).unwrap(), (dll, helper.clone()));
    let (release, _) = fixture();
    let path = local.studio.with_file_name("castle-telemetry-studio-v9.1.0.exe");
    fs::write(&path, b"updated studio").unwrap();
    assert!(startup::prepare(path.clone(), &old_helper, &release).is_err());
    let handoff = startup::prepare(path, &helper, &release).unwrap();
    handoff.open_update(|_, args, _| {
        assert!(args.to_string_lossy().contains(folder.to_str().unwrap()));
        true
    }).unwrap();
}

#[test]
fn retire_only_pinned_orphans_after_success_and_honour_backups() {
    for keep in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let local = install(tmp.path());
        let plugins = local.plugins.as_ref().unwrap();
        let known = plugins.join("castle-telemetry-art-v0.7.9.exe");
        let unknown = plugins.join("castle-telemetry-art-v0.7.8.exe");
        fs::write(&known, b"known helper").unwrap();
        fs::write(&unknown, b"unrecognised").unwrap();
        let (_, active) = plugin_pair(plugins).unwrap();
        let h = sha(b"known helper");
        let hashes = format!("castle-telemetry-art-v0.7.9.exe {h}\ncastle-telemetry-art-v0.7.8.exe {h}");
        let (release, net) = fixture();
        let mut plan = Plan::make(release, local.clone()).unwrap();
        plan.obsolete_helpers = obsolete(plugins, &active, [9,1,0], &hashes).unwrap();
        assert_eq!(plan.obsolete_helpers, vec![(known.clone(), h)]);
        assert!(plan.apply_with_backups(&net, &AtomicBool::new(true), keep, |_| {}).is_err());
        assert!(known.exists());
        let done = plan.apply_with_backups(&net, &AtomicBool::new(false), keep, |_| {}).unwrap();
        assert!(!known.exists());
        assert_eq!(fs::read(unknown).unwrap(), b"unrecognised");
        assert!(plugin_pair(plugins).is_ok());
        assert_eq!(done.backups.iter().any(|dir| dir.join(known.file_name().unwrap()).exists()), keep);
        assert!(done.leftovers.is_empty());
    }
}
