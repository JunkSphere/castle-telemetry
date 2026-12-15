//! Embed the release version in both Windows programs. Cargo's target names
//! remain stable for local development. Distribution names are set at packaging.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=windows/version.rc.in");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let fields: Vec<u16> = version
        .split('.')
        .map(|v| v.parse().expect("Expected a numeric release version"))
        .collect();
    assert_eq!(fields.len(), 3);
    let numbers = format!("{},{},{},0", fields[0], fields[1], fields[2]);
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    if env::var_os("CARGO_FEATURE_GUI").is_some() {
        println!("cargo:rerun-if-changed=windows/audio.cpp");
        println!("cargo:rerun-if-env-changed=CXX");
        let obj = out.join("win_audio.obj");
        let compiler = env::var_os("CXX").unwrap_or_else(|| {
            if msvc {
                "cl".into()
            } else {
                "x86_64-w64-mingw32-clang++".into()
            }
        });
        let mut cpp = Command::new(compiler);
        if msvc {
            cpp.args(["/nologo", "/O2", "/MD", "/c", "windows/audio.cpp"])
                .arg(format!("/Fo{}", obj.display()));
        } else {
            cpp.args([
                "-O2",
                "-std=c++17",
                "-fno-exceptions",
                "-fno-rtti",
                "-c",
                "windows/audio.cpp",
                "-o",
            ])
            .arg(&obj);
        }
        assert!(
            cpp.status()
                .expect("Cannot run the target C++ compiler")
                .success()
        );
        println!(
            "cargo:rustc-link-arg-bin=castle-telemetry-studio={}",
            obj.display()
        );
        println!("cargo:rustc-link-lib=ole32");
    }
    let template = include_str!("windows/version.rc.in");
    for (name, component) in [
        ("castle-telemetry-studio", "Studio"),
        ("castle-telemetry-art", "Artwork Helper"),
    ] {
        let script = template
            .replace("@NUMBERS@", &numbers)
            .replace("@VERSION@", version)
            .replace("@STEM@", name)
            .replace("@COMPONENT@", component)
            .replace("@TYPE@", "0x1L")
            .replace("@EXT@", "exe");
        let rc = out.join(format!("{name}.rc"));
        fs::write(&rc, script).unwrap();
        let object = rc.with_extension(if msvc { "res" } else { "o" });
        let mut cmd = if msvc {
            let mut c = Command::new(env::var_os("RC").unwrap_or_else(|| "rc.exe".into()));
            c.args(["/nologo", "/fo"]).arg(&object).arg(&rc);
            c
        } else {
            let mut c = Command::new(
                env::var_os("WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into()),
            );
            c.args(["-O", "coff", "-i"]).arg(&rc).arg("-o").arg(&object);
            c
        };
        let status = cmd
            .status()
            .unwrap_or_else(|e| panic!("Cannot run Windows resource compiler {cmd:?}: {e}"));
        assert!(status.success(), "Resource compilation failed for {name}");
        println!("cargo:rustc-link-arg-bin={name}={}", object.display());
    }
}
