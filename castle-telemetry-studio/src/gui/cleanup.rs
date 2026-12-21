//! Destructive actions are local to the Recordings tab. A press can only
//! complete on the same visible button, with no intervening release or exit.
use super::{artwork, egui, recording_folder};
use crate::gui::dialogs::Operation;
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

const LOGS: &str = "telemetry-logs";
const HOLD_SECONDS: f64 = 2.0;

#[derive(Default)]
struct Hold {
    start: Option<f64>,
    last: f64,
}

impl Hold {
    // A missed release must not turn into a second action, even if the
    // pointer moves back over the control with the button still down.
    fn advance(&mut self, now: f64, pressed: bool, held: bool) -> f64 {
        if !held || now < self.last || now - self.last > 0.5 {
            self.start = None;
        }
        self.last = now;
        if pressed && held {
            self.start = Some(now);
        }
        let Some(start) = self.start else { return 0.0 };
        let fraction = (now - start) / HOLD_SECONDS;
        if fraction >= 1.0 {
            self.start = None;
            return 1.0;
        }
        fraction
    }

    fn button(&mut self, ui: &mut egui::Ui, enabled: bool, title: &str) -> bool {
        let response = ui.add_enabled(
            enabled,
            egui::Button::new(title).min_size(egui::vec2(0.0, 30.0)),
        );
        let rect = response.rect.intersect(ui.clip_rect());
        let (now, pressed, held) = ui.input(|i| {
            let primary = egui::PointerButton::Primary;
            let interrupted = i.events.iter().any(|event| match event {
                egui::Event::PointerGone | egui::Event::WindowFocused(false) => true,
                egui::Event::PointerMoved(pos) => !rect.contains(*pos),
                egui::Event::PointerButton { button, pressed, .. } => *button == primary && !*pressed,
                _ => false,
            });
            (
                i.time,
                i.pointer.button_pressed(primary),
                i.focused && i.pointer.button_down(primary) && !interrupted
                    && i.pointer.latest_pos().is_some_and(|p| rect.contains(p)),
            )
        });
        let progress = self.advance(
            now,
            pressed,
            held && enabled && response.enabled() && response.contains_pointer()
                && response.is_pointer_button_down_on(),
        );
        if self.start.is_some() || progress >= 1.0 {
            ui.ctx().request_repaint();
            let mut bar = response.rect.shrink(3.0);
            bar.min.y = bar.max.y - 3.0;
            ui.painter().rect_filled(bar, 1.0, ui.visuals().extreme_bg_color);
            bar.max.x = bar.min.x + bar.width() * progress as f32;
            ui.painter().rect_filled(bar, 1.0, ui.visuals().error_fg_color);
        }
        progress >= 1.0
    }
}

#[derive(Default)]
pub(super) struct Cleanup {
    cache: Hold,
    logs: Hold,
    review: Option<Review>,
    picked: bool,
    closed: bool,
    frame: Option<u64>,
    notice: Option<Result<String, String>>,
}

impl Cleanup {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn review_folder(&mut self, path: PathBuf) {
        self.reset();
        match Review::inspect(&path) {
            Ok(review) => self.review = Some(review),
            Err(e) => self.notice = Some(Err(format!("Cannot clear {}. {e:#}", path.display()))),
        }
    }

    fn choose(&mut self, initial: Option<&Path>) {
        self.reset();
        if let Some(path) = Operation::Cleanup.dialog(initial)
            .set_title(crate::gui::i18n::tr("Select the telemetry-logs folder"))
            .pick_folder()
        {
            self.review_folder(path);
            self.picked = self.review.is_some();
        } else {
            self.notice = Some(Ok("Cancelled. No files were removed.".into()));
        }
    }

    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        plugins: Option<&Path>,
        current: Option<&Path>,
        busy: bool,
    ) {
        let frame = ui.ctx().cumulative_frame_nr();
        if self.frame.is_some_and(|last| frame > last.saturating_add(1))
            || busy || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.reset();
        }
        self.frame = Some(frame);
        ui.small(crate::gui::i18n::tr("Hold for 2 seconds to clear files. Release or move away to stop."));
        if self.cache.button(ui, !busy && self.review.is_none(), "Clear artwork cache") {
            self.notice = Some(artwork::cache::clear()
                .map(|n| format!("Removed {n} cached artwork files."))
                .map_err(|e| format!("Could not finish clearing the artwork cache. {e:#}")));
        }
        if busy {
            ui.weak(crate::gui::i18n::tr("Pause playback and wait for Studio to finish before clearing files."));
        }
        ui.horizontal_wrapped(|ui| {
            if self.review.is_none()
                && ui.add_enabled(!busy, egui::Button::new(crate::gui::i18n::tr("Clear telemetry logs…"))).clicked()
            {
                if let Some(path) = hint(plugins, current) {
                    self.review_folder(path);
                } else {
                    self.choose(None);
                }
            }
            if ui.add_enabled(!busy, egui::Button::new(crate::gui::i18n::tr("Choose telemetry-logs…"))).clicked() {
                self.choose(hint(plugins, current).as_deref());
            }
        });
        if let Some(review) = &self.review {
            ui.colored_label(ui.visuals().error_fg_color, crate::gui::i18n::tr("Permanently delete everything in this folder?"));
            ui.label(review.path.display().to_string());
            ui.strong(review.counts.describe());
            ui.label(crate::gui::i18n::tr("All files and subfolders will be deleted, including artwork copies and unrelated files. The telemetry-logs folder itself will remain. This cannot be undone."));
            if current.is_some_and(|p| p.starts_with(&review.path)) {
                ui.colored_label(ui.visuals().error_fg_color, crate::gui::i18n::tr("This includes the recording open in Studio."));
            }
            ui.checkbox(&mut self.closed, crate::gui::i18n::tr("I confirm Castle Crashers is closed"));
            ui.small(crate::gui::i18n::tr("Hold for 2 seconds to delete. Release or move away to stop."));
            let enabled = !busy && self.closed && !review.tree.children.is_empty();
            if self.logs.button(ui, enabled, "Permanently clear telemetry logs") {
                let mut removed = Counts::default();
                let result = review.clear(&mut removed);
                // 008. Automatic reviews should not replace the picker history.
                if self.picked && result.is_ok() {
                    Operation::Cleanup.folder(&review.path);
                }
                self.reset();
                self.notice = Some(match result {
                    Ok(()) => Ok(format!("Deleted {}.", removed.describe())),
                    Err(e) => Err(format!("Stopped after deleting {}. {e:#}", removed.describe())),
                });
            } else if ui.button(crate::gui::i18n::tr("Cancel")).clicked() {
                self.reset();
                self.notice = Some(Ok("Cancelled. No files were removed.".into()));
            }
        }
        match &self.notice {
            Some(Ok(text)) => { ui.label(text.as_str()); }
            Some(Err(text)) => { ui.colored_label(ui.visuals().error_fg_color, text.as_str()); }
            None => {}
        }
    }
}

fn is_logs(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        if cfg!(windows) { name.eq_ignore_ascii_case(LOGS) } else { name == LOGS }
    })
}

fn hint(plugins: Option<&Path>, current: Option<&Path>) -> Option<PathBuf> {
    let from_plugins = |p: &Path| {
        p.file_name()?.eq_ignore_ascii_case("plugins").then_some(())?;
        Some(p.parent()?.join(LOGS))
    };
    plugins.and_then(from_plugins).filter(|p| p.is_dir())
        .or_else(|| recording_folder::game_plugins().as_deref().and_then(from_plugins)
            .filter(|p| p.is_dir()))
        .or_else(|| current?.parent()?.ancestors().find(|p| is_logs(p) && p.is_dir()).map(Path::to_owned))
}

#[derive(Default)]
struct Counts {
    files: usize,
    folders: usize,
    bytes: u64,
}

impl Counts {
    fn add(&mut self, entry: &Stamp) {
        if entry.dir {
            self.folders += 1;
        } else {
            self.files += 1;
            self.bytes = self.bytes.saturating_add(entry.bytes);
        }
    }

    fn describe(&self) -> String {
        format!("{} files · {} subfolders · {} bytes", self.files, self.folders, self.bytes)
    }
}

#[derive(PartialEq)]
struct Stamp {
    dir: bool,
    bytes: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(windows)]
    created: SystemTime,
}

impl Stamp {
    #[cfg(target_os = "macos")]
    fn recheck_ancestor(self, path: &Path, opened: &Self, ancestor: bool) -> Result<Self> {
        // A sibling in the shared temporary directory can change its size or
        // mtime between stat and open. macOS uses paths for traversal, so
        // check the name again and still require a full match to the handle.
        // Never refresh a selected directory, a descendant or a new inode.
        if ancestor && self.dir && opened.dir && self.identity == opened.identity && &self != opened {
            return Self::read(&path.symlink_metadata()?);
        }
        Ok(self)
    }

    fn matches_opened(&self, opened: &Self, ancestor: bool) -> bool {
        // On Linux, we walk through pinned directory descriptors. A sibling
        // created in a shared parent (e.g. /tmp) can change its size or mtime
        // between stat and open without changing the directory we pinned.
        #[cfg(target_os = "linux")]
        if ancestor && self.dir && opened.dir {
            return self.identity == opened.identity;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = ancestor;
        self == opened
    }

    fn read(meta: &fs::Metadata) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(meta.file_attributes() & 0x400 == 0, "Junctions and reparse points are not supported.");
        }
        ensure!(meta.is_dir() || meta.is_file(), "Links and special files are not supported.");
        Ok(Self {
            dir: meta.is_dir(),
            bytes: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
            #[cfg(windows)]
            created: meta.created()?,
        })
    }
}

// Pin each directory throughout traversal. Windows guards exclude rename
// and replacement, and refuse a file already open for writing. On Linux walk
// relative to the open descriptor, even if an ancestor is renamed.
struct Guard {
    handle: File,
    path: PathBuf,
    stamp: Stamp,
}

impl Guard {
    fn open(path: &Path, ancestor: bool) -> Result<Self> {
        let stamp = Stamp::read(&path.symlink_metadata()?)?;
        let mut opts = File::options();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const BACKUP_SEMANTICS: u32 = 0x02000000;
            const OPEN_REPARSE_POINT: u32 = 0x00200000;
            const SHARE_READ: u32 = 1;
            const SHARE_DELETE: u32 = 4;
            opts.custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .share_mode(if stamp.dir { SHARE_READ } else { SHARE_READ | SHARE_DELETE });
        }
        let handle = opts.open(path).with_context(|| format!("Cannot open {}. Close any active recording.", path.display()))?;
        let opened = Stamp::read(&handle.metadata()?)?;
        #[cfg(target_os = "macos")]
        let stamp = stamp.recheck_ancestor(path, &opened, ancestor)?;
        ensure!(stamp.matches_opened(&opened, ancestor), "The selection changed. Review it again.");
        #[cfg(target_os = "linux")]
        let path = if stamp.dir {
            use std::os::fd::AsRawFd;
            PathBuf::from(format!("/proc/self/fd/{}", handle.as_raw_fd()))
        } else {
            path.to_owned()
        };
        #[cfg(not(target_os = "linux"))]
        let path = path.to_owned();
        Ok(Self { handle, path, stamp: opened })
    }
}

#[derive(PartialEq)]
struct Tree {
    stamp: Stamp,
    children: BTreeMap<OsString, Tree>,
}

impl Tree {
    fn scan(entry: &Guard, counts: &mut Counts, depth: usize) -> Result<Self> {
        ensure!(depth <= 128, "Too many nested folders to check safely.");
        let mut children = BTreeMap::new();
        if entry.stamp.dir {
            for item in fs::read_dir(&entry.path)? {
                let item = item?;
                let child = Guard::open(&item.path(), false)
                    .with_context(|| format!("Cannot safely check {}", item.file_name().to_string_lossy()))?;
                #[cfg(unix)]
                ensure!(child.stamp.identity.0 == entry.stamp.identity.0, "Cannot cross a mounted filesystem.");
                counts.add(&child.stamp);
                children.insert(item.file_name(), Tree::scan(&child, counts, depth + 1)?);
            }
        }
        Ok(Self { stamp: Stamp::read(&entry.handle.metadata()?)?, children })
    }

    fn remove_children(&self, dir: &Guard, removed: &mut Counts) -> Result<()> {
        // Process only names in the confirmed snapshot. A newly created file
        // is never swept up by a recursive pathname-based deletion.
        for (name, expected) in &self.children {
            let path = dir.path.join(name);
            let child = Guard::open(&path, false)?;
            ensure!(child.stamp == expected.stamp, "A recording changed. Review the folder again.");
            if child.stamp.dir {
                expected.remove_children(&child, removed)?;
                drop(child);
                fs::remove_dir(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
            removed.add(&expected.stamp);
        }
        Ok(())
    }
}

struct Review {
    path: PathBuf,
    tree: Tree,
    counts: Counts,
    // Keep the selected directory and its ancestors pinned until the user
    // cancels or confirms. The selected directory itself is never removed.
    parents: Vec<Guard>,
}

impl Review {
    fn inspect(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute() && is_logs(path)
            && !path.components().any(|c| c == Component::ParentDir),
            "Select the telemetry-logs folder itself.");
        let mut parents: Vec<Guard> = Vec::new();
        for part in path.ancestors().filter(|p| p.file_name().is_some())
            .collect::<Vec<_>>().into_iter().rev()
        {
            let target = match parents.last() {
                Some(parent) => parent.path.join(part.file_name().context("Missing folder name.")?),
                None => part.to_owned(),
            };
            let entry = Guard::open(&target, part != path)?;
            ensure!(entry.stamp.dir, "Select a directory.");
            #[cfg(unix)]
            if part == path && let Some(parent) = parents.last() {
                ensure!(entry.stamp.identity.0 == parent.stamp.identity.0,
                    "The selected directory is a mounted filesystem.");
            }
            parents.push(entry);
        }
        let root = parents.last().context("Missing telemetry-logs directory.")?;
        let mut counts = Counts::default();
        let tree = Tree::scan(root, &mut counts, 0)?;
        Ok(Self { path: path.to_owned(), tree, counts, parents })
    }

    fn clear(&self, removed: &mut Counts) -> Result<()> {
        let fresh = Self::inspect(&self.path)?;
        ensure!(fresh.tree == self.tree, "The folder changed. Review it again before deleting.");
        let root = self.parents.last().context("Missing telemetry-logs directory.")?;
        self.tree.remove_children(root, removed)?;
        ensure!(fs::read_dir(&root.path)?.next().is_none(), "New files were left untouched.");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_progress_requires_two_uninterrupted_seconds_and_a_new_press() {
        let mut hold = Hold::default();
        assert_eq!(hold.advance(1.0, true, true), 0.0);
        for step in 1..=8 {
            assert_eq!(hold.advance(1.0 + f64::from(step) / 4.0, false, true), f64::from(step) / 8.0);
        }
        assert_eq!(hold.advance(3.25, false, true), 0.0);
        assert_eq!(hold.advance(3.5, true, true), 0.0);
        assert_eq!(hold.advance(4.0, false, true), 0.25);
        assert_eq!(hold.advance(4.1, false, false), 0.0);
        assert_eq!(hold.advance(4.2, false, true), 0.0);
        assert_eq!(hold.advance(4.3, true, true), 0.0);
        assert_eq!(hold.advance(8.0, false, true), 0.0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_pinned_ancestors_tolerate_unrelated_directory_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let before = Stamp::read(&dir.path().metadata()?)?;
        let mut after = Stamp::read(&dir.path().metadata()?)?;
        after.bytes += 1;
        assert!(before.matches_opened(&after, true));
        assert!(!before.matches_opened(&after, false));
        after.identity.1 ^= 1;
        assert!(!before.matches_opened(&after, true));
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn recheck_only_the_same_unselected_ancestor() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        let handle = File::open(path)?;
        let opened = Stamp::read(&handle.metadata()?)?;
        let stale = || -> Result<Stamp> {
            let mut stamp = Stamp::read(&handle.metadata()?)?;
            stamp.bytes += 1;
            Ok(stamp)
        };
        assert!(stale()?.recheck_ancestor(path, &opened, true)? == opened);
        assert!(stale()?.recheck_ancestor(path, &opened, false)? != opened);
        let mut replaced = stale()?;
        replaced.identity.1 ^= 1;
        assert!(replaced.recheck_ancestor(path, &opened, true)? != opened);
        let other = tempfile::tempdir()?;
        assert!(stale()?.recheck_ancestor(other.path(), &opened, true)? != opened);
        Ok(())
    }

    #[test]
    fn reviewing_then_cancelling_does_not_delete_or_keep_a_hold() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?.join(LOGS);
        fs::create_dir(&root)?;
        let original = root.join("active.cctlog");
        fs::write(&original, b"raw")?;
        let mut ui = Cleanup::default();
        ui.review_folder(root);
        assert!(ui.review.is_some() && !ui.closed, "{:?}", ui.notice);
        ui.closed = true;
        ui.logs.advance(0.0, true, true);
        ui.reset();
        assert!(ui.review.is_none() && !ui.closed);
        assert_eq!(ui.logs.advance(0.25, false, true), 0.0);
        assert_eq!(fs::read(original)?, b"raw");
        Ok(())
    }

    #[test]
    fn removes_every_reviewed_file_and_subfolder_but_keeps_root_and_siblings() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let root = base.join(LOGS);
        let nested = root.join("with-artwork/old");
        fs::create_dir_all(&nested)?;
        fs::create_dir(root.join("empty"))?;
        fs::write(root.join("raw.cctlog"), b"data")?;
        fs::write(nested.join("copy.cctlog"), b"copy")?;
        fs::write(nested.join("notes.txt"), b"notes")?;
        fs::write(base.join("outside.txt"), b"keep")?;
        let review = Review::inspect(&root)?;
        let mut removed = Counts::default();
        assert_eq!(review.counts.files, 3);
        assert_eq!(review.counts.folders, 3);
        assert_eq!(review.counts.bytes, 13);
        review.clear(&mut removed)?;
        assert_eq!(removed.describe(), review.counts.describe());
        assert!(fs::read_dir(&root)?.next().is_none());
        assert_eq!(fs::read(base.join("outside.txt"))?, b"keep");
        Ok(())
    }

    #[test]
    fn reject_wrong_paths_and_stop_before_deleting_a_changed_recording() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let root = base.join(LOGS);
        fs::create_dir_all(root.join("with-artwork"))?;
        fs::create_dir(base.join("other-telemetry-logs"))?;
        assert!(Review::inspect(&base).is_err());
        assert!(Review::inspect(&base.join("other-telemetry-logs")).is_err());
        assert!(Review::inspect(&root.join("with-artwork")).is_err());
        assert!(Review::inspect(&root.join("..").join(LOGS)).is_err());
        assert!(Review::inspect(Path::new(LOGS)).is_err());
        fs::write(root.join("first"), b"keep")?;
        let recording = root.join("session.cctlog");
        fs::write(&recording, b"raw")?;
        let review = Review::inspect(&root)?;
        fs::write(&recording, b"more data")?;
        let mut removed = Counts::default();
        assert!(review.clear(&mut removed).is_err());
        assert_eq!(removed.files + removed.folders, 0);
        assert_eq!(fs::read(root.join("first"))?, b"keep");
        assert_eq!(fs::read(recording)?, b"more data");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_replacement_roots_are_blocked_without_touching_either_tree() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let root = base.join(LOGS);
        let outside = base.join("outside");
        fs::create_dir(&outside)?;
        fs::write(outside.join("private"), b"keep")?;
        symlink(&outside, &root)?;
        assert!(Review::inspect(&root).is_err());
        fs::remove_file(&root)?;
        fs::create_dir(&root)?;
        symlink(&outside, root.join("subfolder"))?;
        assert!(Review::inspect(&root).is_err());
        fs::remove_file(root.join("subfolder"))?;
        fs::write(root.join("raw"), b"keep")?;
        let review = Review::inspect(&root)?;
        let moved = base.join("moved");
        fs::rename(&root, &moved)?;
        symlink(&outside, &root)?;
        assert!(review.clear(&mut Counts::default()).is_err());
        assert_eq!(fs::read(outside.join("private"))?, b"keep");
        assert_eq!(fs::read(moved.join("raw"))?, b"keep");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn an_open_writer_blocks_the_whole_preview() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?.join(LOGS);
        fs::create_dir(&root)?;
        let writer = File::create(root.join("active.cctlog"))?;
        assert!(Review::inspect(&root).is_err());
        drop(writer);
        assert!(Review::inspect(&root).is_ok());
        Ok(())
    }
}
