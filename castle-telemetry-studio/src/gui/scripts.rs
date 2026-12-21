//! Session summaries use only the archive index, never decoding or running a movie.
use super::{Info, dialogs::Operation, egui, i18n::tr};
use std::path::{Path, PathBuf};

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn movie_name(key: &str, pak: &str) -> String {
    // Multiple recorded revisions of a movie use keys qualified by the PAK hash.
    // Keep their rows distinct and show the complete digest when expanded.
    let (stem, suffix) = match key.rsplit_once('@') {
        Some((stem, hash)) if hash == pak && hash.len() == 64 && hash.is_ascii() => {
            (stem, format!(" @{}", &hash[..12]))
        }
        _ => (key, String::new()),
    };
    let name = if stem.eq_ignore_ascii_case("main") { "MAIN" } else { stem };
    format!("{name}{suffix}")
}

fn source(recorded: bool, frame: Option<u32>) -> String {
    match (recorded, frame) {
        (true, Some(n)) => format!("{} · Frame {n} · DoAction", tr("Recording")),
        (true, None) => tr("Recording").to_owned(),
        (false, _) => tr("Artwork").to_owned(),
    }
}

pub(super) fn destination(parent: &Path) -> std::io::Result<PathBuf> {
    let mut out = parent.join("SWF-code");
    for n in 2..=1000 {
        if !out.try_exists()? { return Ok(out); }
        out = parent.join(format!("SWF-code-{n}"));
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

pub(super) fn show(ui: &mut egui::Ui, info: &Info, busy: bool) -> Option<PathBuf> {
    let mut export = None;
    let manifest = info.assets.as_deref().map(|c| &c.manifest);
    let scripts = info.recorded_scripts.combined(manifest);
    let issues = info.recorded_scripts.issues(manifest);
    if scripts.is_empty() && issues.is_empty() {
        ui.label(tr("No script archive embedded. Use Auto artwork on the full recording with the matching data folder."));
        return None;
    }
    let heading = format!("SWF code · {} · {}", count(scripts.len(), "movie"), count(issues.len(), "gap"));
    ui.collapsing(heading, |ui| {
        if !scripts.is_empty() {
            if ui.add_enabled(!busy, egui::Button::new(format!("{} SWF code…", tr("Export")))).clicked() {
                export = Operation::ScriptExport.dialog(info.path.parent())
                    .set_title(format!("{} SWF code · {}", tr("Export"), tr("Choose folder…")))
                    .pick_folder();
            }
            ui.weak(tr("Standard logs include matching MAIN and scene DoAction blocks. Use export-code to save the unexecuted bytecode and index. Check mod permissions before sharing."));
        }
        let mut movies: Vec<_> = scripts.into_iter().collect();
        movies.sort_by_key(|(key, _)| !key.eq_ignore_ascii_case("main") && !key.starts_with("main@"));
        for (key, archive) in movies {
            let caption = format!("{} · {} · {} · {}",
                movie_name(key, &archive.pak_sha256),
                source(info.recorded_scripts.scripts.contains_key(key), info.recorded_scripts.gameplay_frame(key)),
                count(archive.tags as usize, "tag"), count(archive.bytes, "byte"));
            egui::CollapsingHeader::new(caption).id_salt(("swf-code", key)).show(ui, |ui| {
                ui.label(format!("{} · {}", archive.scope.as_deref().unwrap_or("all action tags"), archive.evidence));
                for (kind, hash) in [("PAK", &archive.pak_sha256), ("SWF", &archive.swf_sha256),
                                     ("Actions", &archive.action_sha256)] {
                    ui.add(egui::Label::new(egui::RichText::new(format!("{kind} SHA-256  {hash}"))
                        .monospace()).selectable(true).wrap());
                }
            });
        }
        for gap in issues {
            ui.colored_label(ui.visuals().warn_fg_color, gap);
        }
    });
    export
}

#[test]
fn repeated_script_exports_leave_existing_folders_alone() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let first = destination(root.path())?;
    assert_eq!(first, root.path().join("SWF-code"));
    std::fs::create_dir(&first)?;
    std::fs::write(first.join("index.json"), b"existing")?;
    assert_eq!(destination(root.path())?, root.path().join("SWF-code-2"));
    assert_eq!(std::fs::read(first.join("index.json"))?, b"existing");
    Ok(())
}

#[test]
fn archive_labels_distinguish_recording_revisions_and_gameplay_frames() {
    let hash = "0123456789abcdef".repeat(4);
    assert_eq!(movie_name("main", &hash), "MAIN");
    assert_eq!(movie_name(&format!("main@{hash}"), &hash), "MAIN @0123456789ab");
    assert_eq!(movie_name("level53", &hash), "level53");
    assert_eq!(movie_name("mod@west", &hash), "mod@west");
    assert_eq!(source(true, Some(1)), "Recording · Frame 1 · DoAction");
    assert_eq!(source(true, Some(2)), "Recording · Frame 2 · DoAction");
    assert_eq!(source(true, None), "Recording");
    assert_eq!(source(false, None), "Artwork");
    assert_eq!(count(1, "gap"), "1 gap");
    assert_eq!(count(2, "movie"), "2 movies");
}
