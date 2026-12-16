//! Check a selected data folder before asking the user to generate artwork.
use super::{
    actors::Index,
    locate::{self, Library},
};
use crate::container::Container;
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderCheck {
    pub details: Vec<String>,
    pub summary: String,
    pub allowed: bool,
    pub input: PathBuf,
    pub modified: Option<SystemTime>,
    pub lengths: [u64; 3],
    pub root: PathBuf,
    // Keep all 64 digits, even for files that could only be matched by name.
    pub digests: BTreeMap<String, String>,
}

pub fn check_folder(input: &Path, root: &Path) -> Result<FolderCheck> {
    let modified = input.metadata()?.modified().ok();
    let mut capture = Container::open(input)?;
    let mut actors = Index::default();
    let mut targets = locate::scan_with_actors(&mut capture, false, &mut actors)?;
    // An actor can be defined by a level movie. Do not let either source
    // overwrite a conflicting digest or the scene's path hints.
    for (stem, source) in actors.sources {
        let target = targets.entry(stem).or_default();
        target.names.extend(source.names);
        target.hashes.extend(source.hashes);
        target.folders.extend(source.folders);
        target.direct_level |= source.direct_level;
        target.ambiguous |= source.ambiguous;
        target.unavailable |= source.unavailable;
    }
    for stem in actors.recorded_movies {
        targets.entry(stem).or_default();
    }
    let files = Library::open(root, &targets)?;
    // Older recordings can lack fingerprints for MAIN and the screen movies.
    // Include potential inputs in the recheck, even when there is no digest.
    for stem in files.screens() {
        let stage = if stem.starts_with("sky") {
            !actors.sky_lengths.is_empty()
        } else {
            actors.screens
        };
        if stem == "main" || stage {
            targets.entry(stem.to_owned()).or_default();
        }
    }
    let mut check = FolderCheck {
        input: input.canonicalize()?,
        modified,
        lengths: capture.lengths,
        root: root.canonicalize()?,
        ..Default::default()
    };
    let (mut matched, mut unverified, mut missing, mut blocked) = (0, 0, 0, 0);
    for (stem, target) in targets {
        let name = format!("{stem}.pak");
        let expected = target.hashes.first();
        if target.hashes.len() > 1 {
            blocked += 1;
            check.details.push(format!("{name} — conflicting SHA-256 fingerprints in the recording"));
        } else if !files.has(&stem) {
            if let Some(hash) = expected {
                blocked += 1;
                check.details.push(format!("{name} — missing, expected {}…", &hash[..12]));
            } else {
                // The recorder probes alternative movie names, e.g. player_new.
                missing += 1;
                check.details.push(format!("{name} — missing, no recorded SHA-256"));
            }
        } else {
            match files.read(&stem, &target, false) {
                Ok(_) if expected.is_some() => {
                    matched += 1;
                    check.details.push(format!("{name} — SHA-256 matches"));
                }
                Ok((_, hash)) => {
                    unverified += 1;
                    let reason = if target.ambiguous {
                        "ambiguous at capture"
                    } else if target.unavailable {
                        "unavailable at capture"
                    } else {
                        "no recorded SHA-256"
                    };
                    check.details.push(format!("{name} — {reason}, name only ({}…)", &hash[..12]));
                }
                Err(error) => {
                    blocked += 1;
                    // A second lookup can explain a mismatch, never authorise it.
                    let reason = if let Some(hash) = expected {
                        let mut local = target.clone();
                        local.hashes.clear();
                        match files.read(&stem, &local, false) {
                            Ok((_, found)) => format!(
                                "SHA-256 mismatch, expected {}…, found {}…", &hash[..12], &found[..12]
                            ),
                            Err(e) => format!("no match for {}… ({e:#})", &hash[..12]),
                        }
                    } else {
                        format!("ambiguous or unreadable ({error:#})")
                    };
                    check.details.push(format!("{name} — {reason}"));
                }
            }
        }
    }
    check.digests = files.inputs()?;
    check.allowed = blocked == 0 && matched + unverified > 0;
    check.summary = if blocked != 0 {
        format!("{blocked} failed checks. Choose the data folder used for this recording.")
    } else if !check.allowed {
        "No matching game files found. Choose another data folder.".into()
    } else if unverified != 0 || missing != 0 {
        format!("{matched} verified, {unverified} matched by name only, {missing} missing. Artwork may differ or be incomplete.")
    } else {
        format!("Verified {matched} of {matched} files by SHA-256.")
    };
    Ok(check)
}

pub fn embed_checked(
    input: &Path,
    root: &Path,
    output: &Path,
    expected: &FolderCheck,
    mut progress: impl FnMut(&str),
) -> Result<super::Report> {
    ensure!(expected.allowed, "Choose a matching data folder before generating artwork.");
    progress("Rechecking the selected game files…");
    let current = check_folder(input, root)?;
    ensure!(
        current.allowed && &current == expected,
        "The recording or game files changed. Check the folder again before generating artwork."
    );
    super::embed(input, root, output, false, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{Writer, hex};
    use sha2::{Digest, Sha256};
    use std::fs;

    fn capture(dir: &Path, rows: &str) -> Result<PathBuf> {
        let path = dir.join("session.cctlog");
        let mut writer = Writer::new(fs::File::create(&path)?)?;
        let json = format!("{rows}\n{{\"event\":\"tick_end\",\"scene\":\"Level18\"}}\n");
        writer.frame(1, json.as_bytes())?;
        writer.finish()?;
        Ok(path)
    }

    #[test]
    fn scene_and_actor_digests_must_agree_even_when_both_files_exist() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let good = hex(&Sha256::digest(b"original"));
        let other = hex(&Sha256::digest(b"modded"));
        fs::write(root.join("LEVEL18.pak"), b"original")?;
        fs::create_dir(root.join("backup"))?;
        fs::write(root.join("backup/Level18.PAK"), b"modded")?;
        let session = |actor: &str| capture(root, &format!(
            "{{\"event\":\"art_source\",\"scene\":\"level18\",\"sha256\":\"{good}\"}}\n\
             {{\"event\":\"actor_source\",\"pak\":\"LEVEL18\",\"sha256\":\"{actor}\"}}"
        ));
        let check = check_folder(&session(&good)?, root)?;
        assert!(check.allowed);
        assert_eq!(check.details, ["level18.pak — SHA-256 matches"]);
        let conflict = check_folder(&session(&other)?, root)?;
        assert!(!conflict.allowed && conflict.details[0].contains("conflicting"));
        Ok(())
    }

    #[test]
    fn a_matching_level_cannot_override_wrong_or_missing_actor_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("level18.pak"), b"level")?;
        fs::write(root.join("MAIN.pak"), b"wrong")?;
        let expected = hex(&Sha256::digest(b"original"));
        let level = hex(&Sha256::digest(b"level"));
        let input = capture(root, &format!(
            "{{\"event\":\"art_source\",\"scene\":\"level18\",\"sha256\":\"{level}\"}}\n\
             {{\"event\":\"actor_source\",\"pak\":\"main\",\"sha256\":\"{expected}\"}}\n\
             {{\"event\":\"actor_source\",\"pak\":\"fx\",\"sha256\":\"{expected}\"}}"
        ))?;
        let check = check_folder(&input, root)?;
        assert!(!check.allowed);
        assert!(check.details.iter().any(|s| s.starts_with("main.pak") && s.contains("mismatch")));
        assert!(check.details.iter().any(|s| s.starts_with("fx.pak") && s.contains("missing")));
        let output = root.join("art.cctlog");
        assert!(embed_checked(&input, root, &output, &check, |_| {}).is_err());
        assert!(!output.exists());
        Ok(())
    }

    #[test]
    fn name_only_matching_needs_one_local_version_and_a_fresh_confirmation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let input = capture(root, r#"{"event":"actor_source","pak":"player_new","status":"missing"}"#)?;
        assert!(!check_folder(&input, root)?.allowed);
        let file = root.join("level18.pak");
        fs::write(&file, b"first")?;
        let check = check_folder(&input, root)?;
        assert!(check.allowed && check.summary.contains("name only"));
        assert_eq!(check.digests["level18"], hex(&Sha256::digest(b"first")));
        fs::write(&file, b"other")?;
        let output = root.join("art.cctlog");
        let err = embed_checked(&input, root, &output, &check, |_| {}).unwrap_err();
        assert!(err.to_string().contains("changed") && !output.exists());
        fs::create_dir(root.join("second"))?;
        fs::write(root.join("second/level18.pak"), b"first")?;
        let ambiguous = check_folder(&input, root)?;
        assert!(!ambiguous.allowed && ambiguous.details.iter().any(|s| s.contains("ambiguous")));
        Ok(())
    }
}
