//! Manual artwork copies, optional exit caching and game startup updates.
//! Startup never accepts paths or process IDs from command-line arguments.
#![cfg_attr(windows, windows_subsystem = "windows")]
use castle_telemetry_studio::{artwork, update};
use std::{env, ffi::OsString, fs::File, path::{Path, PathBuf}, process::ExitCode};

#[cfg(windows)]
mod startup;

#[derive(Debug, PartialEq)]
enum Command {
    Check,
    Finish(PathBuf),
    CacheOnExit(PathBuf),
}

fn command(mut args: impl Iterator<Item = OsString>) -> Option<Command> {
    match (args.next(), args.next(), args.next()) {
        (Some(mode), None, None) if mode == "--check-updates" => Some(Command::Check),
        (Some(mode), Some(path), None) if mode == "--finish" && !path.is_empty() => {
            Some(Command::Finish(path.into()))
        }
        (Some(mode), Some(path), None) if mode == "--cache-on-exit" => {
            let path = PathBuf::from(path);
            (path.is_absolute() && recording_name(path.file_name()?.to_str()?))
                .then_some(Command::CacheOnExit(path))
        }
        _ => None,
    }
}

const HELPER: &str = concat!("castle-telemetry-art-v", env!("CARGO_PKG_VERSION"), ".exe");

// Only the recorder's original filename. Do not accept art copies, split
// parts, user-supplied extensions, alternate streams or renamed files.
fn recording_name(name: &str) -> bool {
    let Some(stem) = name.strip_prefix("telemetry-").and_then(|s| s.strip_suffix(".cctlog")) else {
        return false;
    };
    let mut fields = stem.split('-');
    let (Some(time), Some(pid), Some(counter), None) =
        (fields.next(), fields.next(), fields.next(), fields.next()) else { return false };
    let decimal = |s: &str| !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit());
    let valid = |s: &str, low: u8, high: u8| s.parse::<u8>().is_ok_and(|n| (low..=high).contains(&n));
    time.len() == 15
        && time.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'T' } else { b.is_ascii_digit() })
        && valid(&time[4..6], 1, 12)
        && valid(&time[6..8], 1, 31)
        && valid(&time[9..11], 0, 23)
        && valid(&time[11..13], 0, 59)
        && valid(&time[13..], 0, 59)
        && decimal(pid) && pid.parse::<u32>().is_ok()
        && decimal(counter) && counter.parse::<u64>().is_ok()
}

fn plain(path: &Path, directory: bool) -> bool {
    let Ok(meta) = path.symlink_metadata() else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; }
    }
    if directory { meta.is_dir() } else { meta.is_file() }
}

fn exit_log(helper: &Path, log: &Path) -> Option<File> {
    let plugins = helper.parent()?;
    let game = plugins.parent()?;
    let logs = game.join("telemetry-logs");
    let name = log.file_name()?.to_str()?;
    // Reject nonlocal roots and require the exact path *before* any filesystem
    // lookup. Path equality by itself normalises /./ and trailing separators.
    if !helper.is_absolute()
        || !helper.file_name()?.eq_ignore_ascii_case(HELPER)
        || !plugins.file_name()?.eq_ignore_ascii_case("plugins")
        || !recording_name(name)
        || log.as_os_str() != logs.join(name).as_os_str()
        || helper.components().any(|part| matches!(part, std::path::Component::ParentDir))
        || helper.components().collect::<PathBuf>().as_os_str() != helper.as_os_str()
    {
        return None;
    }
    #[cfg(windows)]
    if !startup::local_drive(helper) { return None; }
    // Check from the root down so a junction is rejected before following it.
    let parents: Vec<_> = game.ancestors().collect();
    if !parents.iter().rev().all(|p| plain(p, true))
        || !plain(plugins, true) || !plain(helper, false)
        || !plain(&game.join("castle.exe"), false)
        || !plain(&logs, true) || !plain(log, false)
    {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Inspect the log itself, and hold it against rename or writes during caching.
        options.custom_flags(0x0020_0000).share_mode(1);
    }
    let file = options.open(log).ok()?;
    #[cfg(windows)]
    if !startup::single_file(&file) { return None; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata().ok()?.nlink() != 1 { return None; }
    }
    Some(file)
}

const MANUAL: &str = "To update manually, close Castle Crashers, open Castle Telemetry Studio and select Check for updates.";

fn notice(current: &str, available: &str) -> Option<String> {
    (update::version(available).ok()? > update::version(current).ok()?).then(|| {
        format!(
            "Castle Telemetry {available} is available. Your game plugins are version {current}.\n\n\
             You can keep playing. {MANUAL}\n\n\
             No update has been installed."
        )
    })
}

#[cfg(any(windows, test))]
fn matches_game(helper: &std::path::Path, image: &std::path::Path) -> bool {
    let Some(plugins) = helper.parent() else {
        return false;
    };
    let Some(root) = plugins.parent() else {
        return false;
    };
    helper.is_absolute()
        && image.is_absolute()
        && plugins.file_name().is_some_and(|n| n.eq_ignore_ascii_case("plugins"))
        && image.file_name().is_some_and(|n| n.eq_ignore_ascii_case("castle.exe"))
        && root.join("castle.exe").canonicalize().is_ok_and(|expected| {
            image.canonicalize().is_ok_and(|actual| actual == expected)
        })
}

#[cfg(any(windows, test))]
fn handoff(
    consent: bool,
    request_close: impl FnOnce() -> bool,
    wait_for_exit: impl FnOnce() -> bool,
    launch_studio: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if !consent {
        return Ok(());
    }
    if !request_close() {
        return Err("Unable to send a close request to the game window.");
    }
    if !wait_for_exit() {
        return Err("The game did not finish closing in time. Studio was not started.");
    }
    if !launch_studio() {
        return Err("Castle Crashers closed, but Studio could not start.");
    }
    Ok(())
}

fn main() -> ExitCode {
    let path = match command(env::args_os().skip(1)) {
        Some(Command::Check) => {
            // Only a verified, newer stable release can offer an update.
            if let Ok(release) = update::latest(&update::Online)
                && let Some(text) = notice(update::PRODUCT, &release.version)
            {
                #[cfg(windows)]
                startup::offer(&release, &text);
                #[cfg(not(windows))]
                println!("{text}");
            }
            return ExitCode::SUCCESS;
        }
        Some(Command::CacheOnExit(path)) => {
            let Ok(helper) = env::current_exe() else { return ExitCode::FAILURE };
            let Some(_guard) = exit_log(&helper, &path) else { return ExitCode::FAILURE };
            return match artwork::cache::after_exit(&path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e:#}");
                    ExitCode::FAILURE
                }
            };
        }
        Some(Command::Finish(path)) => path,
        None => return ExitCode::FAILURE,
    };
    match artwork::finish(&path) {
        Ok(report) => {
            println!("{}", report.summary());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_check_never_accepts_a_recording_or_extra_options() {
        let parse = |args: &[&str]| command(args.iter().map(OsString::from));
        assert_eq!(parse(&["--check-updates"]), Some(Command::Check));
        assert_eq!(
            parse(&["--finish", "My Run.cctlog"]),
            Some(Command::Finish("My Run.cctlog".into()))
        );
        for args in [
            &[][..],
            &["--check-updates", "My Run.cctlog"],
            &["--check-updates", "--finish", "My Run.cctlog"],
            &["--finish", "My Run.cctlog", "--check-updates"],
            &["--finish"],
            &["--finish", ""],
            &["--unknown"],
        ] {
            assert_eq!(parse(args), None);
        }
    }

    const LOG: &str = "telemetry-20261216T094813-18160-861542207556.cctlog";

    #[test]
    fn exit_command_only_accepts_one_absolute_original_recording() {
        let path = env::temp_dir().join("telemetry-logs").join(LOG);
        let parse = |args: &[&str]| command(args.iter().map(OsString::from));
        let p = path.to_str().unwrap();
        assert_eq!(parse(&["--cache-on-exit", p]), Some(Command::CacheOnExit(path.clone())));
        for args in [
            &["--cache-on-exit"][..],
            &["--cache-on-exit", ""],
            &["--cache-on-exit", LOG],
            &["--cache-on-exit", p, "--finish"],
            &["--cache-on-exit", p, p],
        ] {
            assert_eq!(parse(args), None);
        }
        for bad in [
            "telemetry-20261216T094813-18160-861542207556-art.cctlog",
            "telemetry-20261216T094813-18160-861542207556.cctpart",
            "telemetry-20261216T094813-18160-861542207556.cctlog:alt",
            "telemetry-20261216T094813-0-99.cctlog",
            "telemetry-20261216T294813-10-99.cctlog",
            "telemetry-20261216T094813-10-+99.cctlog",
            "telemetry-20261216T094813-10-18446744073709551616.cctlog",
        ] {
            assert!(!recording_name(bad), "{bad}");
        }
    }

    #[test]
    fn exit_cache_is_confined_to_the_game_and_rejects_redirects() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("My Game");
        let plugins = root.join("plugins");
        let logs = root.join("telemetry-logs");
        fs::create_dir_all(&plugins).unwrap();
        fs::create_dir(&logs).unwrap();
        let helper = plugins.join(HELPER);
        let log = logs.join(LOG);
        fs::write(&helper, b"helper").unwrap();
        fs::write(&log, b"recording").unwrap();
        assert!(exit_log(&helper, &log).is_none());
        fs::write(root.join("castle.exe"), b"game").unwrap();
        assert!(exit_log(&helper, &log).is_some());
        let old = plugins.join("castle-telemetry-art-v0.0.1.exe");
        fs::write(&old, b"old").unwrap();
        assert!(exit_log(&old, &log).is_none());
        assert!(exit_log(&helper, &plugins.join("..").join("telemetry-logs").join(LOG)).is_none());
        let elsewhere = tmp.path().join(LOG);
        fs::write(&elsewhere, b"other").unwrap();
        assert!(exit_log(&helper, &elsewhere).is_none());
        fs::remove_file(&log).unwrap();
        fs::hard_link(&elsewhere, &log).unwrap();
        assert!(exit_log(&helper, &log).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::remove_file(&log).unwrap();
            symlink(&elsewhere, &log).unwrap();
            assert!(exit_log(&helper, &log).is_none());
            fs::remove_file(&log).unwrap();
            fs::remove_dir(&logs).unwrap();
            symlink(tmp.path(), &logs).unwrap();
            assert!(exit_log(&helper, &log).is_none());
        }
    }

    #[test]
    fn only_strictly_newer_stable_versions_show_a_notice() {
        for v in ["0.7.5", "0.7.6", "0.7.7-beta", "v0.7.7", "bad"] {
            assert!(notice("0.7.6", v).is_none());
        }
        let text = notice("0.7.6", "0.7.10").unwrap();
        assert!(text.contains("0.7.10") && text.contains("0.7.6"));
        assert!(text.contains("Check for updates"));
        assert!(!text.contains("artwork"));
    }

    #[test]
    fn startup_only_recognises_the_game_beside_its_own_plugins_folder() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let helper = root.path().join("plugins/helper.exe");
        let game = root.path().join("castle.exe");
        let another = other.path().join("castle.exe");
        assert!(!matches_game(&helper, &game));
        std::fs::write(&game, b"").unwrap();
        std::fs::write(&another, b"").unwrap();
        assert!(matches_game(&helper, &game));
        assert!(!matches_game(&helper, &another));
        assert!(!matches_game(&root.path().join("other/helper.exe"), &game));
    }

    #[test]
    fn only_consent_and_confirmed_exit_allow_studio_to_start() {
        let never = || -> bool { panic!("unexpected handoff step") };
        assert!(handoff(false, never, never, never).is_ok());
        assert!(handoff(true, || false, never, never).is_err());
        assert!(handoff(true, || true, || false, never).is_err());
        assert!(handoff(true, || true, || true, || false).is_err());
        let step = std::cell::Cell::new(0);
        let advance = |expected| step.replace(expected + 1) == expected;
        handoff(true, || advance(0), || advance(1), || advance(2)).unwrap();
        assert_eq!(step.get(), 3);
    }
}
