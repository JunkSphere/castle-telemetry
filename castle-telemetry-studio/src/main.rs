#![cfg_attr(all(windows, feature = "gui", not(test)), windows_subsystem = "windows")]

use anyhow::{Context, Result};
use castle_telemetry_studio::{container, parts, session::Session};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
#[cfg(feature = "gui")]
mod gui;
#[cfg(feature = "gui")]
const APP_TITLE: &str = concat!("Castle Telemetry Studio v", env!("CARGO_PKG_VERSION"));

#[derive(Parser)]
#[command(
    version,
    about = "Offline Castle Crashers telemetry viewer and lossless sharing tool"
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    #[arg(value_name = "FILE")]
    file: Option<PathBuf>,
    #[cfg(feature = "gui")]
    #[arg(long, hide = true)]
    no_reopen: bool,
    /// Start Studio with Direct3D 12 instead of trying OpenGL first.
    #[cfg(all(windows, feature = "gui"))]
    #[arg(long = "direct3d")]
    direct3d: bool,
    #[cfg(all(windows, feature = "gui"))]
    #[arg(long, hide = true, conflicts_with = "file")]
    update_game_plugins: Option<PathBuf>,
}
#[derive(Subcommand)]
enum Command {
    // Exercise a native window with the packaged synthetic example in CI.
    #[cfg(all(feature = "gui", not(windows)))]
    #[command(hide = true)]
    CheckDesktop { file: PathBuf },
    // Windows Setup invokes this explicitly after writing the payload.
    // Ordinary launches must never reset a user's preferences.
    #[cfg(all(windows, feature = "gui"))]
    #[command(hide = true)]
    ConfigureInstall(gui::setup::Options),
    /// Audit the actual Studio scene and actor resolution paths without opening a window.
    #[cfg(feature = "gui")]
    AuditRender {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 2)]
        jobs: usize,
        /// Audit only these tick numbers, in the given order (including repeated seeks).
        #[arg(long, value_delimiter = ',')]
        ticks: Vec<u64>,
        /// Explicitly preview an otherwise matching pack with exactly these differing PAK stems.
        /// Example: --preview-differences main,map. No substitute scripts are used.
        #[arg(long, value_delimiter = ',')]
        preview_differences: Vec<String>,
        /// Restrict the audit to a single simulation context.
        #[arg(long)]
        context: Option<u32>,
    },
    /// Embed level symbols, placement definitions and character artwork from matching local PAKs.
    AutoArt {
        file: PathBuf,
        #[arg(long)]
        data: Option<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Bundle static PNG art and collision geometry into a new shareable session.
    Bundle {
        file: PathBuf,
        #[arg(long,required=true,num_args=1..)]
        manifest: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Convert decrypted PDAG collision data to an asset manifest.
    ImportBsp {
        file: PathBuf,
        #[arg(long)]
        scene: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Losslessly combine old JSONL and optional RNG into one compressed capture.
    Convert {
        json: PathBuf,
        #[arg(long)]
        rng: Option<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Save an inclusive tick range as a new recording.
    ExportSelection {
        file: PathBuf,
        context: u32,
        first: u64,
        last: u64,
        /// Store recorded code as verified differences where smaller. Reading linked code requires the matching mod or Vanilla playback packs.
        #[arg(long)]
        link_code: bool,
        /// Use one installed mod by its full display name instead of auto-detecting it.
        #[arg(long = "mod", requires = "link_code", value_name = "NAME")]
        code_mod: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Save the unbroken, verified prefix of a damaged local recording.
    Recover {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Save a playback Demo for Studio 0.9.2 or newer without modifying the original recording.
    SaveDemo {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Select one timeline and an inclusive tick range.
        #[arg(long, requires_all = ["first", "last"])]
        context: Option<u32>,
        #[arg(long, requires = "context")]
        first: Option<u64>,
        #[arg(long, requires = "context")]
        last: Option<u64>,
        /// Up to seven additional recorded actor properties.
        #[arg(long, value_delimiter = ',')]
        fields: Vec<String>,
        /// Omit redundant event timestamps on drawing, camera, name and call rows.
        /// Keep tick clocks, actor data, input and sound timing. Affects event inspection.
        #[arg(long)]
        compact_timing: bool,
        /// Try slower lossless compression on grouped columns.
        #[arg(long)]
        max_compression: bool,
    },
    /// Save a lossless copy of a Log or Demo, including RNG data and embedded artwork.
    /// Maximum compression can produce Logs requiring a Studio build with dense Log support.
    Compress {
        /// Recording or any part of a complete set.
        file: PathBuf,
        /// Apply maximum lossless compression. New Log codecs require a compatible reader.
        #[arg(long)]
        max_compression: bool,
        /// For Logs, store smaller verified script differences against installed packs.
        /// Reading linked code requires the matching mod or Vanilla playback packs.
        #[arg(long)]
        link_code: bool,
        /// Use one installed mod by its full display name instead of auto-detecting it.
        #[arg(long = "mod", requires = "link_code", value_name = "NAME")]
        code_mod: Option<String>,
        /// New filename ending in .cctlog for logs or .cctdemo for Demos.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Extract a lossless, independently seekable Log or Demo for local playback.
    ExtractPlayback {
        /// Recording or any part of a complete set.
        file: PathBuf,
        /// New .cctlog or .cctdemo file matching the original recording type.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Create a smaller copy, sampling redundant non-gameplay markers.
    Compact {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Split a combined capture. Limit includes each 128-byte part header.
    Split {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long,default_value_t=parts::DEFAULT_LIMIT)]
        limit: u64,
    },
    /// Verify every part and recreate the exact original capture.
    Join {
        part: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Summarise combat and slot handoffs in the chosen inclusive range.
    Analyze {
        file: PathBuf,
        context: Option<u32>,
        first: Option<u64>,
        last: Option<u64>,
        /// Limit slot replacements and item drops to first observations inside the selected ticks.
        #[arg(long)]
        spawned_only: bool,
    },
    /// Validate/index a capture and print a machine-readable summary.
    Inspect { file: PathBuf },
    /// Print all gameplay/RNG fields and reconstructed state for one recorded tick.
    Tick {
        file: PathBuf,
        #[arg(long)]
        context: u32,
        #[arg(long)]
        tick: u64,
    },
    /// Create a single add-on pack containing a mod's extra shapes and sounds.
    PackMod {
        data: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Save a new recording using a supplied resource pack, or re-embed all art.
    Vanilla {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        restore: bool,
        /// Use the Troll Mod 5.1.2 pack instead of vanilla
        #[arg(long, conflicts_with = "restore")]
        troll: bool,
    },
    /// Export captured SWF tag payloads and their movie index to a new directory.
    ExportCode {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Extract the original JSONL and RNG streams to a new directory.
    Extract {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
}
// The CLI never reads or updates the GUI's per-recording preferences.
fn code_choice(name: Option<&str>) -> Result<castle_telemetry_studio::reference::Select> {
    use castle_telemetry_studio::{mod_pack, reference::Select};
    let Some(name) = name else { return Ok(Select::Auto); };
    let packs = mod_pack::regular_packs();
    let mut matched = packs.iter().filter(|p| p.present && p.label.eq_ignore_ascii_case(name.trim()));
    let first = matched.next().with_context(|| format!("No installed mod named {name}. Use the full name shown under Mod."))?;
    anyhow::ensure!(matched.next().is_none(), "Several installed mods are named {name}. Select one in Studio.");
    Ok(Select::Installed(first.id))
}

fn run() -> Result<()> {
    #[cfg(all(windows, feature = "gui"))]
    let old_loader = castle_telemetry_studio::update::forget_loader_ownership();
    let args = Args::parse();
    match args.command {
        #[cfg(all(feature = "gui", not(windows)))]
        Some(Command::CheckDesktop { file }) => gui::desktop_check::run(file)?,
        #[cfg(all(windows, feature = "gui"))]
        Some(Command::ConfigureInstall(options)) => {
            // A legacy uninstaller may be the first thing to launch a patched
            // Studio. It already cached the marker, so stop before any cleanup.
            if options.uninstall {
                anyhow::ensure!(!old_loader?,
                    "The shared loader has been protected. Run uninstall again.");
            }
            options.run()?;
        }
        #[cfg(feature = "gui")]
        Some(Command::AuditRender { file, output, jobs, ticks, context, preview_differences }) =>
            gui::audit(&file, &output, jobs, context, &ticks, &preview_differences)?,
        Some(Command::PackMod { data, name, output }) => {
            let folder = if let Some(dir) = output {
                dir
            } else {
                castle_telemetry_studio::mod_pack::folder()?
            };
            println!(
                "{}",
                castle_telemetry_studio::mod_pack::build(&data, &name, &folder, |s| eprintln!(
                    "{s}"
                ))?
            );
        }
        Some(Command::Vanilla {
            file,
            output,
            restore,
            troll,
        }) => {
            println!(
                "{}",
                castle_telemetry_studio::vanilla::copy(
                    &file,
                    &output,
                    (!restore).then_some(if troll {
                        castle_telemetry_studio::vanilla::Edition::Troll512v0614
                    } else {
                        castle_telemetry_studio::vanilla::Edition::Vanilla0614
                    }),
                    |s| eprintln!("{s}")
                )?
            );
        }
        Some(Command::ExportCode { file, output }) => {
            let count = castle_telemetry_studio::artwork::scripts::export(&file, &output)?;
            println!("Exported {count} movie archives to {}", output.display());
        }
        Some(Command::AutoArt { file, data, output }) => {
            use castle_telemetry_studio::artwork;
            let data = data
                .or_else(|| artwork::default_data(&file))
                .context("Pass --data with the active CastleCrashers data folder")?;
            let report = artwork::embed(&file, &data, &output, false, |s| eprintln!("{s}"))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Some(Command::Bundle {
            file,
            manifest,
            output,
        }) => castle_telemetry_studio::assets::bundle_many(
            &file,
            &manifest.iter().map(|p| p.as_path()).collect::<Vec<_>>(),
            &output,
        )?,
        Some(Command::ImportBsp {
            file,
            scene,
            output,
        }) => castle_telemetry_studio::assets::import_pdag(&file, scene, &output)?,
        Some(Command::Convert { json, rng, output }) => {
            let companion = json.with_extension("rng");
            let rng = rng.or_else(|| companion.is_file().then_some(companion));
            container::convert(&json, rng.as_deref(), &output)?;
            println!("{}", output.display());
        }
        Some(Command::ExportSelection {
            file,
            context,
            first,
            last,
            link_code,
            code_mod,
            output,
        }) => {
            let mut s = Session::open(&file, |_| {})?;
            let report = |s: &str| eprintln!("{s}");
            let bytes = if link_code {
                s.export_linked_selection_report(context, first, last, &output, code_choice(code_mod.as_deref())?, report)?.0
            } else {
                s.export_selection(context, first, last, &output, report)?
            };
            println!(
                "Saved ticks {first}–{last} to {} ({bytes} bytes)",
                output.display()
            );
        }
        Some(Command::Recover { file, output }) => {
            let report =
                castle_telemetry_studio::recovery::recover(&file, &output, |s| eprintln!("{s}"))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Some(Command::SaveDemo { file, mut output, context, first, last, fields, compact_timing, max_compression }) => {
            let options = castle_telemetry_studio::demo::Options { compact_timing, max_compression };
            if output.extension().is_none() { output.set_extension(castle_telemetry_studio::demo::EXTENSION); }
            let progress = |s: &str| eprintln!("{s}");
            let result = if let (Some(ctx), Some(lo), Some(hi)) = (context, first, last) {
                let mut session = Session::open(&file, progress)?;
                castle_telemetry_studio::demo::selection_with_options(&mut session, ctx, lo, hi, &output, &fields, options, progress)?
            } else {
                castle_telemetry_studio::demo::copy_with_options(&file, &output, &fields, options, progress)?
            };
            println!("{}", result.message(&output));
        }
        Some(Command::Compress { file, output, max_compression, link_code, code_mod }) => {
            use castle_telemetry_studio::compression;
            let progress = |s: &str| eprintln!("{s}");
            let report = if link_code {
                compression::copy_with_code_choice(&file, &output, max_compression, code_choice(code_mod.as_deref())?, progress)?
            } else {
                compression::copy_with_level(&file, &output, max_compression, progress)?
            };
            println!("{}", report.message(&output));
        }
        Some(Command::ExtractPlayback { file, output }) => {
            let report = castle_telemetry_studio::compression::playback_copy(
                &file, &output, |s| eprintln!("{s}"),
            )?;
            println!("Playback copy saved · {:.2} MiB → {:.2} MiB · {}",
                report.before as f64 / 1048576., report.after as f64 / 1048576., output.display());
        }
        Some(Command::Compact { file, output }) => {
            let result =
                castle_telemetry_studio::compact::copy(&file, &output, |s| eprintln!("{s}"))?;
            println!("{}", result.message(&output));
        }
        Some(Command::Split {
            file,
            output,
            limit,
        }) => {
            let paths = parts::split(&file, &output, limit)?;
            println!(
                "{} parts; maximum {} bytes including headers",
                paths.len(),
                limit
            );
        }
        Some(Command::Join { part, output }) => parts::join(&part, &output)?,
        Some(Command::Analyze {
            file,
            context,
            first,
            last,
            spawned_only,
        }) => {
            let s = Session::open(&file, |_| {})?;
            let ctx = context.unwrap_or_else(|| s.preferred_context());
            let mut ticks = s.info.ticks.iter().filter(|t| t.context == ctx);
            let start = ticks.next().context("No ticks for this context")?.tick;
            let end = ticks.next_back().map_or(start, |t| t.tick);
            let (lo, hi) = (first.unwrap_or(start), last.unwrap_or(end));
            anyhow::ensure!(
                start <= lo && lo <= hi && hi <= end,
                "Range outside {start}–{end}"
            );
            let a = &s.info.analysis;
            let model = s
                .info
                .references
                .resolve(castle_telemetry_studio::reference::Select::Auto);
            let rng = s.info.coherence.report(Some((ctx, lo, hi)));
            let table = model.critical().filter(|_| rng.status == "Coherent");
            let rows: Vec<_> = a
                .matches(ctx, lo, hi)
                .filter(|e| !spawned_only || e.start >= lo)
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"context":ctx,"analysis_reference":model.label(),"reference_reason":s.info.references.reason,"rng":rng,"crit_reference_available":table.is_some(),"equipment":a.equipment.report(ctx,lo,hi,model),"report":a.checked_report(ctx,lo,hi,table),"limited":a.limited,"role_evidence":a.role_evidence,"call_measurements":a.combat,"kill cactus finger grope":rows,"item_drops":a.drops.with_reference(ctx,lo,hi,spawned_only,model.vanilla())})
                )?
            );
        }
        Some(Command::Inspect { file }) => {
            let s = Session::open(&file, |_| {})?;
            println!("{}", serde_json::to_string_pretty(&s.info.summary())?);
        }
        Some(Command::Tick {
            file,
            context,
            tick,
        }) => {
            let mut s = Session::open(&file, |_| {})?;
            let i = s
                .info
                .ticks
                .binary_search_by_key(&(context, tick), |t| (t.context, t.tick))
                .ok()
                .context("Context/tick not found")?;
            let d = s.detail(i)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"context":context,"tick":tick,"player_inputs":castle_telemetry_studio::session::input_summary(&d),"records":d.records,"rng":d.rng,"rng_state":d.state,"state_phase":d.state_phase})
                )?
            );
        }
        Some(Command::Extract { file, output }) => {
            let mut c = container::Container::open(&file)?;
            std::fs::create_dir(&output)?;
            c.extract(0, &output.join("session.jsonl"))?;
            if c.lengths[1] > 0 {
                c.extract(1, &output.join("session.rng"))?;
            }
            if c.lengths[2] > 0 {
                c.extract(2, &output.join("session.assets"))?;
            }
        }
        None => {
            #[cfg(feature = "gui")]
            let result = gui::run(
                args.file,
                args.no_reopen,
                #[cfg(windows)]
                args.update_game_plugins,
                #[cfg(not(windows))]
                None,
                #[cfg(windows)]
                args.direct3d,
            );
            #[cfg(all(windows, feature = "gui", ct_default_move))]
            if result.is_ok() {
                if let Err(e) = gui::setup::finish_patch() {
                    eprintln!("Default folder migration deferred: {e:#}");
                }
            }
            #[cfg(feature = "gui")]
            return result;
            #[cfg(not(feature = "gui"))]
            anyhow::bail!("This build has CLI tools only. Use --help.");
        }
    }
    Ok(())
}
// Explorer, file associations and the updater launch a desktop application.
// For explicit CLI commands only, reuse the invoking terminal when present.
// Never allocate a console or take over a redirected pipe.
#[cfg(all(windows, feature = "gui"))]
fn cli_console() {
    use clap::CommandFactory;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    let Some(first) = std::env::args_os().nth(1) else {
        return;
    };
    let Some(arg) = first.to_str() else {
        return;
    };
    if arg == "--no-reopen" { return; }
    if !arg.starts_with('-')
        && !Args::command()
            .get_subcommands()
            .any(|c| c.get_name() == arg)
    {
        return;
    }
    // SAFETY: these APIs take only predefined identifiers. No owned handles
    // are closed or replaced, and a missing parent console is harmless.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() && GetStdHandle(STD_ERROR_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() {
    #[cfg(all(windows, feature = "gui"))]
    cli_console();
    if let Err(e) = run() {
        eprintln!("{e:#}");
        #[cfg(feature = "gui")]
        if std::env::args_os().len() <= 2
            || std::env::args_os().skip(1).any(|arg| arg == "--direct3d" || arg == "--update-game-plugins")
        {
            rfd::MessageDialog::new()
                .set_title(APP_TITLE)
                .set_description(format!("{e:#}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        std::process::exit(1);
    }
}
