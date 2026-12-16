//! Companion for post-session artwork and an optional game startup notice.
//! The two modes share no input. The startup check reads release metadata only.
#![cfg_attr(windows, windows_subsystem = "windows")]
use castle_telemetry_studio::{artwork, update};
use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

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

fn notice(current: &str, available: &str) -> Option<String> {
    (update::version(available).ok()? > update::version(current).ok()?).then(|| {
        format!(
            "Castle Telemetry {available} is available. Your game plugins are version {current}.\n\n\
             You can keep playing. To update later, close Castle Crashers, wait for artwork processing to finish, then open Studio and select Check for updates.\n\n\
             No update has been installed."
        )
    })
}

#[cfg(windows)]
fn notify(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let title: Vec<u16> = "Castle Telemetry updates"
        .encode_utf16()
        .chain([0])
        .collect();
    let body: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // Both strings are terminated and owned for the lifetime of the dialog.
    // This is the helper's process. The game never waits for the dialog.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

#[cfg(not(windows))]
fn notify(text: &str) {
    println!("{text}");
}

fn main() -> ExitCode {
    let path = match command(env::args_os().skip(1)) {
        Some(Command::Check) => {
            // Studio's metadata reader verifies the tag, manifest digest and
            // ZIP metadata. It never fetches the ZIP or examines local files.
            // Offline and malformed responses must not interrupt a game.
            if let Ok(release) = update::latest(&update::Online)
                && let Some(text) = notice(update::PRODUCT, &release.version)
            {
                notify(&text);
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
            &["-cct-check-updates"],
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
    }
}
