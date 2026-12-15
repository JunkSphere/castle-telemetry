//! Optional companion launched after the plugin closes its log.
#![cfg_attr(windows, windows_subsystem = "windows")]
use castle_telemetry_studio::artwork;
use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let (Some(mode), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return ExitCode::FAILURE;
    };
    if mode != "--finish" {
        return ExitCode::FAILURE;
    }
    match artwork::finish(&PathBuf::from(path)) {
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
