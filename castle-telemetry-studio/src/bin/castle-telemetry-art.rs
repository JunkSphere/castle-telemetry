//! Script capture, manual artwork copies, optional exit caching and game startup updates.
//! Startup never accepts paths or process IDs from command-line arguments.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
use castle_telemetry_studio::{artwork, demo, update};
use std::{
    env, ffi::OsString, fs::File, io::Read,
    path::{Component, Path, PathBuf}, process::ExitCode,
};

#[cfg(any(windows, test))]
#[path = "../../windows/prompt_icon.rs"]
mod prompt_icon;
#[cfg(windows)]
mod startup;

#[derive(Debug, PartialEq)]
enum Command {
    Check,
    CaptureScripts { main: bool },
    Finish(PathBuf),
    CacheOnExit(PathBuf),
}

fn command(mut args: impl Iterator<Item = OsString>) -> Option<Command> {
    match (args.next(), args.next(), args.next()) {
        (Some(mode), None, None) if mode == "--check-updates" => Some(Command::Check),
        (Some(mode), None, None) if mode == "--capture-main" => Some(Command::CaptureScripts { main: true }),
        (Some(mode), None, None) if mode == "--capture-scripts" => Some(Command::CaptureScripts { main: false }),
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
const INSTALLED_HELPER: &str = "castle-telemetry-art.exe";

// Only the recorder's original filename. Do not accept art copies, split
// parts, user-supplied extensions, alternate streams or renamed files.
fn recording_name(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    // The recorder always writes these exact lowercase suffixes. Keep the
    // exit helper stricter than the manual Studio file picker.
    if !matches!(extension, "cctlog" | demo::EXTENSION) {
        return false;
    }
    if castle_telemetry_studio::recording_name::is_capture_stem(stem) { return true; }
    let Some(legacy) = stem.strip_prefix("telemetry-") else { return false };
    let mut fields = legacy.split('-');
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

fn expected_helper(home: &Path) -> Option<&'static str> {
    let folder = home.file_name()?;
    if folder.eq_ignore_ascii_case("CastleTelemetry") {
        Some(INSTALLED_HELPER)
    } else if folder.eq_ignore_ascii_case("plugins") {
        Some(HELPER)
    } else {
        None
    }
}

fn local_folder(path: &Path) -> bool {
    if !path.is_absolute() || path.file_name().is_none()
        || path.components().collect::<PathBuf>().as_os_str() != path.as_os_str()
        || path.components().any(|part| matches!(part, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        if !startup::local_drive(path) { return false; }
        for part in path.components() {
            if let Component::Normal(name) = part {
                let bytes = name.as_encoded_bytes();
                if bytes.contains(&b':') || bytes.ends_with(b" ") || bytes.ends_with(b".") {
                    return false;
                }
            }
        }
    }
    true
}

fn plain_tree(dir: &Path) -> bool {
    local_folder(dir) && dir.ancestors().collect::<Vec<_>>().iter().rev().all(|p| plain(p, true))
}

// Read the same bounded UTF-8 setting as the recorder, independently of the
// log argument. A second copy of the game does not inherit this destination.
fn recording_folder(game: &Path, marker: Option<&Path>) -> Option<PathBuf> {
    let default = game.join("telemetry-logs");
    let Some(path) = marker else { return Some(default) };
    if !local_folder(path.parent()?) { return None; }
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(default),
        Ok(meta) if meta.len() <= 2048 && plain_tree(path.parent()?) && plain(path, false) => (),
        _ => return None,
    }
    let mut text = String::new();
    File::open(path).ok()?.take(2049).read_to_string(&mut text).ok()?;
    if text.len() > 2048 || text.contains('\0') { return None; }
    let mut lines = text.lines();
    let owner = lines.next()?;
    let plugins = game.join("plugins");
    if !plugins.as_os_str().eq_ignore_ascii_case(owner) { return Some(default); }
    let dir = lines.next()?;
    if lines.next().is_some() || dir.contains(['\r', '"']) || dir.encode_utf16().count() > 190 {
        return None;
    }
    local_folder(Path::new(dir)).then(|| PathBuf::from(dir))
}

fn exit_log(helper: &Path, log: &Path) -> Option<File> {
    let marker = update::game_check_path().map(|p| p.with_file_name("recorder-folders.txt"));
    exit_log_at(helper, log, marker.as_deref())
}

fn exit_log_at(helper: &Path, log: &Path, marker: Option<&Path>) -> Option<File> {
    let home = helper.parent()?;
    let game = home.parent()?;
    let name = log.file_name()?.to_str()?;
    if !helper.file_name()?.eq_ignore_ascii_case(expected_helper(home)?)
        || !recording_name(name)
        || !plain_tree(home) || !plain(helper, false)
        || !plain(&game.join("castle.exe"), false)
    {
        return None;
    }
    // Require the exact approved path before touching the recording. Path
    // equality by itself normalises /./ and trailing separators.
    let logs = recording_folder(game, marker)?;
    if log.as_os_str() != logs.join(name).as_os_str()
        || !plain_tree(&logs) || !plain(log, false)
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
    let Some(home) = helper.parent() else {
        return false;
    };
    let Some(root) = home.parent() else {
        return false;
    };
    helper.is_absolute()
        && image.is_absolute()
        && helper.file_name().zip(expected_helper(home))
            .is_some_and(|(name, expected)| name.eq_ignore_ascii_case(expected))
        && image.file_name().is_some_and(|n| n.eq_ignore_ascii_case("castle.exe"))
        && root.join("castle.exe").canonicalize().is_ok_and(|expected| {
            image.canonicalize().is_ok_and(|actual| actual == expected)
        })
}

// Offer an update outside Studio only after the same game window has been
// visible and enabled for two seconds. The helper waits in 250 ms steps
// for at most 30 seconds. The game never waits on this loop.
#[cfg(any(windows, test))]
fn standalone_window<W: Copy + Eq>(
    mut notify_studio: impl FnMut() -> bool,
    mut window: impl FnMut() -> Option<W>,
    mut wait: impl FnMut() -> bool,
) -> Option<W> {
    let mut previous = None;
    let mut stable = 0;
    for _ in 0..120 {
        if notify_studio() {
            return None;
        }
        let current = window();
        if current.is_some() && current == previous {
            stable += 1;
            if stable == 8 {
                return current;
            }
        } else {
            previous = current;
            stable = 0;
        }
        if !wait() {
            return None;
        }
    }
    None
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
        Some(Command::CaptureScripts { main }) => {
            // The recorder supplies an open PAK and a private output pipe.
            // Keep diagnostics, paths and dialogs out of this protocol.
            const NO_GAMEPLAY_BLOCK: u8 = 20; // ScriptNoGameplayBlock in script_capture.inc
            return match artwork::capture_scripts(std::io::stdin().lock(), std::io::stdout().lock(), main) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(NO_GAMEPLAY_BLOCK),
                Err(_) => ExitCode::FAILURE,
            };
        }
        Some(Command::Check) => {
            #[cfg(windows)]
            let Ok(stop) = update::automatic_helper_stop() else { return ExitCode::FAILURE };
            // Only a verified, newer stable release can offer an update.
            if let Ok(release) = update::latest(&update::Online)
                && let Some(text) = notice(update::PRODUCT, &release.version)
            {
                #[cfg(windows)]
                {
                    use std::os::windows::io::AsRawHandle;
                    startup::offer(&release, &text, stop.as_raw_handle());
                }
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
    fn capture_only_accepts_the_inherited_handles() {
        let parse = |args: &[&str]| command(args.iter().map(OsString::from));
        for (mode, main) in [("--capture-main", true), ("--capture-scripts", false)] {
            assert_eq!(parse(&[mode]), Some(Command::CaptureScripts { main }));
            for extra in ["", "main.pak", "--capture-main", "--capture-scripts",
                          "--check-updates", "--finish", "--cache-on-exit"] {
                assert_eq!(parse(&[mode, extra]), None);
            }
        }
    }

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
    const DEMO: &str = "telemetry-20261216T094813-18160-861542207556.cctdemo";

    #[test]
    fn exit_command_only_accepts_one_absolute_original_recording() {
        let path = env::temp_dir().join("telemetry-logs").join(LOG);
        let parse = |args: &[&str]| command(args.iter().map(OsString::from));
        let p = path.to_str().unwrap();
        assert_eq!(parse(&["--cache-on-exit", p]), Some(Command::CacheOnExit(path.clone())));
        let demo = path.with_file_name(DEMO);
        assert_eq!(parse(&["--cache-on-exit", demo.to_str().unwrap()]),
            Some(Command::CacheOnExit(demo.clone())));
        for name in ["19-18-55_29-12-2026.cctlog", "00-00-01_29-02-2028-2.cctdemo", "23-59-59_31-12-2026-999.cctlog"] {
            let log = path.with_file_name(name);
            assert_eq!(parse(&["--cache-on-exit", log.to_str().unwrap()]), Some(Command::CacheOnExit(log)));
        }
        for args in [
            &["--cache-on-exit"][..],
            &["--cache-on-exit", DEMO],
            &["--cache-on-exit", ""],
            &["--cache-on-exit", LOG],
            &["--cache-on-exit", p, "--finish"],
            &["--cache-on-exit", p, p],
        ] {
            assert_eq!(parse(args), None);
        }
        for bad in [
            "19-18-55_29-12-2026-max.cctlog",
            "19-18-55_29-12-2026-2-art.cctdemo",
            "19-18-55_29-12-2026-1.cctlog",
            "19-18-55_29-12-2026-02.cctlog",
            "19-18-55_29-12-2026-1000.cctlog",
            "19-18-55_29-12-2026.cctlog:alt",
            "19-18-55_29-12-2026.CCTLOG",
            "19-18-55_29-02-2026.cctlog",
            "24-00-00_29-12-2026.cctlog",
            "telemetry-20261216T094813-18160-861542207556-art.cctlog",
            "telemetry-20261216T094813-18160-861542207556-art.cctdemo",
            "telemetry-20261216T094813-18160-861542207556.cctdemo:alt",
            "telemetry-20261216T094813-18160-861542207556.cctlog.cctdemo",
            "telemetry-20261216T094813-18160-861542207556.cctdemo.cctlog",
            "telemetry-20261216T094813-0-99.cctdemo",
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
    fn installed_helper_uses_only_the_configured_games_recording_folder() {
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("My Game");
        let plugins = game.join("plugins");
        let home = game.join("CastleTelemetry");
        let normal = game.join("telemetry-logs");
        let custom = temp.path().join("Sessões 录像");
        for dir in [&home, &plugins, &normal, &custom] {
            fs::create_dir_all(dir).unwrap();
        }
        let marker = temp.path().join("recorder-folders.txt");
        let helper = home.join(INSTALLED_HELPER);
        fs::write(&helper, b"helper").unwrap();
        fs::write(game.join("castle.exe"), b"game").unwrap();
        for dir in [&normal, &custom] {
            for name in [LOG, DEMO] {
                fs::write(dir.join(name), b"recording").unwrap();
            }
        }
        let accepts = |dir: &Path| {
            let accepted = |name: &str| exit_log_at(&helper, &dir.join(name), Some(&marker)).is_some();
            let log = accepted(LOG);
            assert_eq!(log, accepted(DEMO));
            log
        };
        assert!(accepts(&normal) && !accepts(&custom));
        for wrong in [home.join(HELPER), plugins.join(INSTALLED_HELPER)] {
            fs::write(&wrong, b"misplaced helper").unwrap();
            assert!(exit_log_at(&wrong, &normal.join(LOG), Some(&marker)).is_none());
        }
        let setting = format!("{}\r\n{}\r\n", plugins.display(), custom.display());
        fs::write(&marker, &setting).unwrap();
        assert!(!accepts(&normal) && accepts(&custom));
        assert!(matches_game(&helper, &game.join("castle.exe")));
        fs::write(&marker, format!("{}\n{}", temp.path().join("plugins").display(), custom.display())).unwrap();
        assert!(accepts(&normal) && !accepts(&custom));
        for bad in [
            format!("{setting}extra"),
            format!("{}\nrelative", plugins.display()),
            format!("{}\n{}", plugins.display(), game.join("..").join("Sessões 录像").display()),
            format!("{}\n{}\0", plugins.display(), custom.display()),
            "x".repeat(2049),
        ] {
            fs::write(&marker, bad).unwrap();
            assert!(!accepts(&normal) && !accepts(&custom));
        }
        #[cfg(unix)]
        {
            let link = temp.path().join("redirect");
            std::os::unix::fs::symlink(&custom, &link).unwrap();
            fs::write(&marker, format!("{}\n{}", plugins.display(), link.display())).unwrap();
            assert!(!accepts(&link));
            fs::remove_file(&marker).unwrap();
            fs::write(temp.path().join("config"), setting).unwrap();
            std::os::unix::fs::symlink(temp.path().join("config"), &marker).unwrap();
            assert!(!accepts(&custom));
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
        let helper = root.path().join("plugins").join(HELPER);
        let game = root.path().join("castle.exe");
        let another = other.path().join("castle.exe");
        assert!(!matches_game(&helper, &game));
        std::fs::write(&game, b"").unwrap();
        std::fs::write(&another, b"").unwrap();
        assert!(matches_game(&helper, &game));
        assert!(!matches_game(&root.path().join("plugins").join(INSTALLED_HELPER), &game));
        assert!(!matches_game(&helper, &another));
        assert!(!matches_game(&root.path().join("other/helper.exe"), &game));
    }

    #[test]
    fn running_studio_skips_the_game_window_and_standalone_prompt() {
        let never = || -> Option<u32> { panic!("unexpected window lookup") };
        assert_eq!(standalone_window(|| true, never, || panic!("unexpected wait")), None);
        let mut checks = 0;
        let result = standalone_window(|| { checks += 1; checks == 3 }, || Some(1), || true);
        assert_eq!(result, None);
        assert_eq!(checks, 3);
    }

    #[test]
    fn standalone_prompt_requires_a_stable_game_window_and_honours_cancellation() {
        // A transient startup window must not count towards the real window's wait.
        let mut windows = [None, Some(1), Some(1), None, Some(2), Some(3)].into_iter();
        let mut waits = 0;
        let result = standalone_window(
            || false, || windows.next().unwrap_or(Some(3)), || { waits += 1; true },
        );
        assert_eq!(result, Some(3));
        assert_eq!(waits, 5 + 8);
        assert_eq!(standalone_window(|| false, || Some(1), || false), None);
        let mut waits = 0;
        assert_eq!(standalone_window(|| false, || None::<u32>, || { waits += 1; true }), None);
        assert_eq!(waits, 120);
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
