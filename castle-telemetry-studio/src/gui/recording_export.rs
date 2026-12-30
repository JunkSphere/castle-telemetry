//! Exports from Manage recordings never depend on the current tab.
use super::{DemoExport, Info, Reply, dialogs::Operation, egui, i18n::tr, mods};
use anyhow::{Context, Result, ensure};
use castle_telemetry_studio::{
    compact, compression, container::{Container, LoadControl, MAX_FRAME}, demo, session::Session,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionFormat {
    Original,
    Linked,
    Demo(DemoExport),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TickRange {
    context: u32,
    first: u64,
    last: u64,
}

impl TickRange {
    fn parse(values: &[String; 3]) -> Option<Self> {
        // Keep typed tick IDs exact, including values above f64's integer precision.
        let [context, first, last] = values.each_ref().map(|s| s.trim());
        let range = Self {
            context: context.parse().ok()?,
            first: first.parse().ok()?,
            last: last.parse().ok()?,
        };
        (range.first <= range.last).then_some(range)
    }

    fn save(
        self, target: SelectionFormat, input: &Path, file: &Path, output: &Path,
        load: &LoadControl, mut progress: impl FnMut(&str),
    ) -> Result<String> {
        let Self { context, first, last } = self;
        let mut source = Session::open_for_selection(input, context, first, last, load, &mut progress)?;
        if let SelectionFormat::Demo(mode) = target {
            ensure!(mode.available(&source.info), "This Demo format is unavailable for the selected recording.");
            return Ok(demo::selection_with_options(
                &mut source, context, first, last, file, &[], mode.options(), progress,
            )?.message(output));
        }
        if source.info.demo() {
            ensure!(demo::extension(output) == demo::EXTENSION, "Choose a new filename ending in .cctdemo.");
        } else {
            ensure!(output.extension().is_some_and(|e| e.eq_ignore_ascii_case("cctlog")),
                "Choose a new filename ending in .cctlog.");
        }
        let (bytes, links) = if target == SelectionFormat::Linked {
            ensure!(!source.info.demo(), "Only Logs can be saved with linked code.");
            let choice = mods::remember::recall(&source.info);
            let (bytes, links) = source.export_linked_selection_report(context, first, last, file, choice, progress)?;
            (bytes, Some(links))
        } else {
            (source.export_selection(context, first, last, file, progress)?, None)
        };
        let mut summary = format!("Saved ticks {first}–{last} · {:.2} MB", bytes as f64 / 1_000_000.);
        match links {
            Some(0) => summary.push_str(" · No new script links"),
            Some(n) => summary.push_str(&format!(" · Linked scripts {n} · Matching playback packs required to read code")),
            None => {}
        }
        Ok(format!("{summary} · {}", output.display()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Streams,
    Demo(DemoExport),
    Compressed,
    Maximum,
    Linked,
    Compact,
    Selection(TickRange, SelectionFormat),
}

impl Format {
    fn properties(self) -> (Operation, &'static str, &'static str) {
        match self {
            Self::Streams => (Operation::Extract, "Export original streams…", ""),
            Self::Demo(mode) => (Operation::Demo, mode.title(), if mode == DemoExport::Reduced { "reduced" } else { "demo" }),
            Self::Compressed => (Operation::Compress, "Save compressed copy…", "compressed"),
            Self::Maximum => (Operation::Compress, "Save with maximum compression…", "max"),
            Self::Linked => (Operation::Compress, "Save with linked code…", "linked"),
            Self::Compact => (Operation::Compact, "Compact copy…", "compact"),
            Self::Selection(_, SelectionFormat::Original) => (Operation::Selection, "Save selection…", "selection"),
            Self::Selection(_, SelectionFormat::Linked) => (Operation::Selection, "Save with linked code…", "linked-selection"),
            Self::Selection(_, SelectionFormat::Demo(mode)) => (Operation::SelectionDemo, mode.title(),
                if mode == DemoExport::Reduced { "reduced-demo" } else { "demo" }),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Streams => "Write the original telemetry streams to a new folder.",
            Self::Demo(mode) | Self::Selection(_, SelectionFormat::Demo(mode)) => mode.hint(),
            Self::Compressed => "Keep all recorded data, including RNG data and embedded artwork. New compressed copies of Logs and Demos require Studio 0.9.2 or newer.",
            Self::Maximum => "Try slower lossless compression. Keep all gameplay, RNG and embedded artwork. Opening a maximum-compression Log may require Studio 0.9.9 or newer.",
            Self::Linked | Self::Selection(_, SelectionFormat::Linked) => "Store only verified script differences when smaller. Reading linked code requires the matching mod or Vanilla playback packs.",
            Self::Compact => "Reduce redundant timing records in auxiliary contexts.",
            Self::Selection(_, SelectionFormat::Original) => "Save an inclusive range. The copy keeps recorded events and available verified artwork.",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Job {
    pub(super) input: PathBuf,
    output: PathBuf,
    format: Format,
}

pub(super) struct Options {
    input: PathBuf,
    demo: bool,
    reduced: bool,
    compact: bool,
    closed: bool,
    select: bool,
    endpoints: [String; 3],
}

impl Options {
    pub(super) fn read(input: PathBuf, load: &LoadControl) -> Result<Self> {
        // Read the edges, not a playback index. In particular a .cctpart can
        // represent either a Demo or a Log, whatever the part's filename.
        let mut source = Container::open_with_load(&input, load)?;
        let len = source.lengths[0];
        let n = len.min(MAX_FRAME as u64) as usize;
        let head = source.read_stream(0, 0, n)?;
        let header: serde_json::Value = serde_json::from_slice(head.split(|&b| b == b'\n').next().unwrap_or_default())?;
        ensure!(header["event"] == "session" && header["schema"] == 1, "Unsupported recording header");
        let tail = source.read_stream(0, len - n as u64, n)?;
        let closed = source.clean && tail.rsplit(|&b| b == b'\n')
            .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
            .take(3)
            .any(|line| serde_json::from_slice::<serde_json::Value>(line)
                .is_ok_and(|row| row["event"] == "stopped"));
        let info = Info { metadata: vec![header], artwork_bytes: source.lengths[2], closed, ..Info::default() };
        Ok(Self {
            input, closed, demo: info.demo(), reduced: info.reduced_demo(), compact: info.can_compact(),
            select: false, endpoints: Default::default(),
        })
    }

    fn available(&self, format: Format) -> bool {
        match format {
            Format::Streams => true,
            Format::Demo(DemoExport::Standard) | Format::Linked => self.closed && !self.demo,
            Format::Demo(DemoExport::Reduced) => self.closed && !self.reduced,
            Format::Compact => self.compact,
            Format::Compressed | Format::Maximum | Format::Selection(_, SelectionFormat::Original) => self.closed,
            Format::Selection(_, SelectionFormat::Demo(mode)) => self.available(Format::Demo(mode)),
            Format::Selection(_, SelectionFormat::Linked) => self.available(Format::Linked),
        }
    }

    fn choose(&self, format: Format) -> Option<Job> {
        let (operation, title, suffix) = format.properties();
        let dialog = operation.dialog(self.input.parent());
        let output = if format == Format::Streams {
            dialog.set_title(tr("Choose a destination for the original streams")).pick_folder()?
        } else {
            let stem = self.input.file_stem().unwrap_or_default().to_string_lossy();
            let ext = if self.demo || matches!(format, Format::Demo(_) | Format::Selection(_, SelectionFormat::Demo(_))) {
                demo::EXTENSION
            } else { "cctlog" };
            let name = match format {
                Format::Selection(TickRange { context, first, last }, _) => format!("{stem}-{suffix}-c{context}-{first}-{last}.{ext}"),
                _ => format!("{stem}-{suffix}.{ext}"),
            };
            let mut path = dialog.set_title(tr(title)).set_file_name(name)
                .add_filter(tr("Telemetry"), &[ext]).save_file()?;
            if path.extension().is_none() { path.set_extension(ext); }
            path
        };
        Some(Job { input: self.input.clone(), output, format })
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) -> (bool, Option<Job>) {
        let mut close = false;
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("recording_exports")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(190., 440.));
            ui.heading(tr("Export"));
            ui.add(egui::Label::new(self.input.file_name().unwrap_or_default()
                .to_string_lossy().into_owned()).truncate()).on_hover_text(self.input.display().to_string());
            ui.separator();
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 190.).max(80.)).show(ui, |ui| {
                if self.closed {
                    ui.checkbox(&mut self.select, tr("Export selection"));
                    ui.separator();
                } else {
                    ui.label(tr("Wait for the recording to close or recover the unfinished file first."));
                }
                let mut enabled = true;
                let selected;
                let formats: &[Format] = if self.select {
                    ui.label(tr("Save an inclusive range. The copy keeps recorded events and available verified artwork."));
                    for (name, text) in ["Context", "First tick", "Last tick"].into_iter().zip(&mut self.endpoints) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr(name));
                            ui.add(egui::TextEdit::singleline(text).desired_width(190.));
                        });
                    }
                    let range = TickRange::parse(&self.endpoints);
                    enabled = range.is_some();
                    if !enabled {
                        ui.weak(tr("Choose a range with recorded ticks."));
                    }
                    let range = range.unwrap_or_default();
                    selected = [
                        Format::Selection(range, SelectionFormat::Original),
                        Format::Selection(range, SelectionFormat::Linked),
                        Format::Selection(range, SelectionFormat::Demo(DemoExport::Standard)),
                        Format::Selection(range, SelectionFormat::Demo(DemoExport::Reduced)),
                    ];
                    &selected
                } else {
                    &[Format::Compressed, Format::Maximum, Format::Linked, Format::Compact,
                      Format::Demo(DemoExport::Standard), Format::Demo(DemoExport::Reduced), Format::Streams]
                };
                for &format in formats {
                    if !self.available(format) { continue; }
                    let hint = if self.demo && format == Format::Compact {
                        "Replace embedded artwork with verified pack references in a new copy. Recipients need the same packs."
                    } else { format.hint() };
                    if ui.add_enabled(enabled, egui::Button::new(tr(format.properties().1))).on_hover_text(tr(hint)).clicked() {
                        choice = Some(format);
                    }
                }
            });
            ui.separator();
            close = ui.button(tr("Cancel")).clicked();
        });
        (close || modal.should_close(), choice.and_then(|format| self.choose(format)))
    }
}

impl Job {
    pub(super) fn run(self, load: &LoadControl, mut progress: impl FnMut(&str)) -> Result<Option<Reply>> {
        let Self { input, output, format } = self;
        let (operation, title, _) = format.properties();
        load.check()?;
        progress(title);
        if format == Format::Streams {
            let mut source = Container::open_with_load(&input, load)?;
            let dir = tempfile::Builder::new().prefix("telemetry-export-").tempdir_in(&output)?;
            for (stream, name) in ["session.jsonl", "session.rng", "session.assets"].into_iter().enumerate() {
                if stream == 0 || source.lengths[stream] > 0 {
                    progress(&format!("Exporting {name}…"));
                    source.extract(stream, &dir.path().join(name))?;
                }
            }
            if !load.finish() { return Ok(None); }
            let folder = dir.keep();
            operation.folder(&output);
            return Ok(Some(Reply::Done(format!("Lossless streams exported to {}", folder.display()))));
        }
        ensure!(!output.try_exists()?, "Choose a new filename. Existing files are never replaced.");
        let parent = output.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let work = tempfile::Builder::new().prefix(".cct-export-").tempdir_in(parent)?;
        let file = work.path().join(output.file_name().context("Choose a filename")?);
        let reply = match format {
            Format::Streams => unreachable!(),
            Format::Selection(range, target) => Reply::Done(range.save(target, &input, &file, &output, load, &mut progress)?),
            Format::Demo(mode) => Reply::Done(demo::copy_for_load(&input, &file, mode.options(), load, &mut progress)?.message(&output)),
            Format::Compact => Reply::Done(compact::copy_for_load(&input, &file, load, &mut progress)?.message(&output)),
            Format::Compressed | Format::Maximum | Format::Linked => {
                let link = (format == Format::Linked).then_some(compression::LinkChoice::Recording(mods::remember::recall));
                let report = compression::compress_for_load(&input, &file, format != Format::Compressed,
                    link, load, &mut progress)?;
                Reply::Compressed(report, output.clone())
            }
        };
        // A cancellation accepted even on the last progress update discards
        // the entire staged result. Never replace an existing destination.
        if !load.finish() { return Ok(None); }
        tempfile::TempPath::try_from_path(file)?.persist_noclobber(&output)
            .context("Could not save exported recording")?;
        operation.file(&output);
        Ok(Some(reply))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::{App, Work};
    use castle_telemetry_studio::{container::Writer, parts};
    use std::{fs, sync::Arc, time::Duration};

    const LOG: &[u8] = concat!(
        r#"{"event":"session","schema":1,"qpc_frequency":1000}"#, "\n",
        r#"{"event":"tick_begin","seq":1,"context":1,"tick":1,"qpc":10}"#, "\n",
        r#"{"event":"tick_end","seq":2,"context":1,"tick":1,"qpc":13}"#, "\n",
        r#"{"event":"stopped"}"#, "\n",
    ).as_bytes();

    fn source(path: &Path) -> Result<()> {
        let mut writer = Writer::new(Vec::new())?;
        writer.frame(1, LOG)?;
        fs::write(path, writer.finish()?)?;
        Ok(())
    }

    #[test]
    fn manage_recordings_reveals_the_compressed_copy_from_either_export_menu() -> Result<()> {
        use crate::gui::log_browser::{Action, Source};
        let dir = tempfile::tempdir()?;
        let logs = dir.path().join("telemetry-logs");
        fs::create_dir(&logs)?;
        let input = logs.join("telemetry-20260201T000000-1.cctlog");
        source(&input)?;
        // Newer sessions fill the viewport. The compressed copy keeps the old date.
        for day in 2..=16 {
            source(&logs.join(format!("telemetry-202602{day:02}T000000-1.cctlog")))?;
        }
        let ctx = egui::Context::default();
        let mut app = App::create(ctx.clone(), None, false);
        for maximum in [false, true] {
            let suffix = if maximum { "max" } else { "compressed" };
            let name = format!("telemetry-20260201T000000-1-{suffix}.cctlog");
            let output = logs.join(&name);
            app.work(if maximum {
                Work::ExportFile(Job { input: input.clone(), output: output.clone(), format: Format::Maximum })
            } else {
                Work::Compress {
                    input: input.clone(), output: output.clone(), maximum, link_code: None,
                    progress: "Compressing recording",
                }
            });
            let start = std::time::Instant::now();
            while app.busy {
                app.poll();
                ensure!(start.elapsed() < Duration::from_secs(30), "Export timed out");
                std::thread::sleep(Duration::from_millis(1));
            }
            ensure!(!app.error && output.is_file(), "{}", app.status);
            // Also cover the case where the normal start folder differs
            // from the successful export's destination.
            app.log_browser.launch(Some(if maximum { dir.path().to_owned() } else { logs.clone() }));
            let listed = std::time::Instant::now();
            let mut frame = |events| {
                let mut action = None;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100., 800.))),
                    events, ..Default::default()
                }, |ui| {
                    if let Some(a) = app.log_browser.show(ui.ctx(), true) { action = Some(a); }
                });
                out.textures_delta.clear();
                let visible = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.text() == name && s.clip_rect.contains(t.visual_bounding_rect().center())));
                (visible, action)
            };
            while !frame(vec![]).0 {
                ensure!(listed.elapsed() < Duration::from_secs(5), "{name} was not visible");
                std::thread::sleep(Duration::from_millis(5));
            }
            let enter = [true, false].map(|pressed| egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE,
            });
            assert_eq!(frame(enter.into()).1, Some(Action::Open { path: output, original: false, source: Source::List }));
        }
        Ok(())
    }

    #[test]
    fn manage_recordings_exports_keep_the_active_tab() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("chosen.cctlog");
        source(&log)?;
        let input = fs::read(&log)?;
        let pieces = parts::split(&log, &dir.path().join("set"), 128 + (input.len() as u64).div_ceil(3))?;
        let part = pieces[1].clone();
        let mut app = App::create(egui::Context::default(), None, false);
        let active = dir.path().join("active.cctlog");
        app.info = Some(Arc::new(Info { path: active.clone(), ..Default::default() }));
        app.cursor = 42;
        let mut run = |job| -> Result<()> {
            app.work(job);
            assert!(app.busy && app.file_progress.is_some());
            let start = std::time::Instant::now();
            while app.busy {
                app.poll();
                ensure!(start.elapsed() < Duration::from_secs(30), "Export timed out");
                std::thread::sleep(Duration::from_millis(1));
            }
            ensure!(!app.error, "{}", app.status);
            assert!(app.file_progress.is_none() && !app.load.active());
            assert_eq!(app.info.as_ref().unwrap().path, active);
            assert_eq!(app.cursor, 42);
            Ok(())
        };
        run(Work::InspectExport(part.clone()))?;
        let range = TickRange { context: 1, first: 1, last: 1 };
        for (target, name) in [
            (SelectionFormat::Original, "selection.cctlog"),
            (SelectionFormat::Linked, "linked.cctlog"),
            (SelectionFormat::Demo(DemoExport::Standard), "selection.cctdemo"),
            (SelectionFormat::Demo(DemoExport::Reduced), "reduced-selection.cctdemo"),
        ] {
            let output = dir.path().join(name);
            run(Work::ExportFile(Job {
                input: part.clone(), output: output.clone(), format: Format::Selection(range, target),
            }))?;
            let clip = Session::open(&output, |_| {})?;
            assert_eq!(clip.info.ticks.len(), 1);
            assert_eq!(clip.info.metadata[0]["selection"]["context"], 1);
            assert_eq!(clip.info.demo(), matches!(target, SelectionFormat::Demo(_)));
            assert_eq!(clip.info.reduced_demo(), target == SelectionFormat::Demo(DemoExport::Reduced));
            let options = Options::read(output, &LoadControl::default())?;
            assert!(options.available(Format::Selection(range, SelectionFormat::Original)));
            assert_eq!(options.available(Format::Selection(range, SelectionFormat::Linked)), !clip.info.demo());
            assert_eq!(options.available(Format::Selection(range, SelectionFormat::Demo(DemoExport::Reduced))),
                !clip.info.reduced_demo());
        }
        for (format, name) in [
            (Format::Compressed, "normal.cctlog"),
            (Format::Maximum, "max.cctlog"),
            (Format::Demo(DemoExport::Standard), "demo.cctdemo"),
            (Format::Demo(DemoExport::Reduced), "reduced.cctdemo"),
        ] {
            let output = dir.path().join(name);
            run(Work::ExportFile(Job { input: part.clone(), output: output.clone(), format }))?;
            let info = Options::read(output, &LoadControl::default())?;
            assert!(info.closed);
            assert_eq!(info.demo, matches!(format, Format::Demo(_)));
            assert_eq!(info.reduced, format == Format::Demo(DemoExport::Reduced));
            assert_eq!(info.available(Format::Linked), !info.demo);
            assert_eq!(info.available(Format::Demo(DemoExport::Reduced)), !info.reduced);
        }
        run(Work::ExportFile(Job { input: part, output: dir.path().into(), format: Format::Streams }))?;
        let folder = fs::read_dir(dir.path())?.flatten().find(|e| e.file_name().to_string_lossy()
            .starts_with("telemetry-export-")).unwrap();
        assert_eq!(fs::read(folder.path().join("session.jsonl"))?, LOG);
        assert_eq!(fs::read(log)?, input);
        assert!(!active.exists());
        Ok(())
    }

    #[test]
    fn range_inputs_reject_overflow_and_preserve_exact_ticks() {
        let parse = |values: [&str; 3]| TickRange::parse(&values.map(str::to_owned));
        assert_eq!(parse(["4294967295", "9007199254740993", "18446744073709551615"]),
            Some(TickRange { context: u32::MAX, first: 9_007_199_254_740_993, last: u64::MAX }));
        for values in [
            ["", "1", "2"], ["4294967296", "1", "2"], ["1", "2", "1"],
            ["1", "-1", "2"], ["1", "1", "18446744073709551616"], ["1", "1.5", "2"],
        ] {
            assert!(parse(values).is_none());
        }
    }

    #[test]
    fn selections_reject_missing_ticks_and_cancel_before_publication() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("chosen.cctlog");
        source(&input)?;
        let original = fs::read(&input)?;
        let job = |context, last| Job {
            input: input.clone(), output: dir.path().join("clip.cctlog"),
            format: Format::Selection(TickRange { context, first: 1, last }, SelectionFormat::Original),
        };
        let load = LoadControl::default();
        assert!(job(2, 1).run(&load, |_| {}).is_err());
        assert!(job(1, 2).run(&load, |_| {}).is_err());
        assert!(load.begin());
        let result = job(1, 1).run(&load, |s| {
            if s.starts_with("Saving selected RNG") { assert!(load.cancel()); }
        });
        assert!(!matches!(result, Ok(Some(_))));
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        let duplicate = Job { output: input.clone(), ..job(1, 1) };
        assert!(duplicate.run(&LoadControl::default(), |_| {}).is_err());
        assert_eq!(fs::read(input)?, original);
        Ok(())
    }

    #[test]
    fn streams_cancel_cleanly_and_exports_do_not_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("source.cctlog");
        source(&log)?;
        let before = fs::read(&log)?;
        let load = LoadControl::default();
        assert!(load.begin());
        let job = Job { input: log.clone(), output: dir.path().into(), format: Format::Streams };
        let result = job.run(&load, |s| {
            if s.contains("session.jsonl") { assert!(load.cancel()); }
        });
        assert!(!matches!(result, Ok(Some(_))));
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        let duplicate = Job { input: log.clone(), output: log.clone(), format: Format::Maximum };
        assert!(duplicate.run(&LoadControl::default(), |_| {}).is_err());
        assert_eq!(fs::read(log)?, before);
        Ok(())
    }
}
