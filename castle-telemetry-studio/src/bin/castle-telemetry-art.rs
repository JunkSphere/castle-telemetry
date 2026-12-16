//! Companion for manual artwork generation and optional game startup updates.
//! Startup never accepts paths or process IDs from command-line arguments.
#![cfg_attr(windows, windows_subsystem = "windows")]
use castle_telemetry_studio::{artwork, update};
use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

#[cfg(windows)]
mod startup;

#[derive(Debug, PartialEq)]
enum Command {
    Check,
    Finish(PathBuf),
}

fn command(mut args: impl Iterator<Item = OsString>) -> Option<Command> {
    match (args.next(), args.next(), args.next()) {
        (Some(mode), None, None) if mode == "--check-updates" => Some(Command::Check),
        (Some(mode), Some(path), None) if mode == "--finish" && !path.is_empty() => {
            Some(Command::Finish(path.into()))
        }
        _ => None,
    }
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
