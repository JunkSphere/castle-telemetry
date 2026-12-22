//! Embed the release version in both Windows programs. Cargo's target names
//! remain stable for local development. Distribution names are set at packaging.
use std::{env, fs, path::PathBuf, process::Command};

#[path = "windows/ico.rs"]
mod ico;
#[path = "windows/icon.rs"]
mod studio_icon;

fn main() {
    println!("cargo:rerun-if-changed=windows/icon.rs");
    println!("cargo:rerun-if-changed=windows/ico.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=CT_DEFAULT_MOVE");
    println!("cargo:rustc-check-cfg=cfg(ct_default_move)");
    if let Some(path) = env::var_os("CT_DEFAULT_MOVE") {
        println!("cargo:rerun-if-changed={}", PathBuf::from(&path).display());
        fs::copy(path, out.join("move-default.exe")).unwrap();
        println!("cargo:rustc-cfg=ct_default_move");
    }
    if env::var_os("CARGO_FEATURE_GUI").is_some() {
        // Rasterise each shell size directly from the helmet contour.
        let masks: Vec<u8> = ico::SHELL_SIZES.iter().copied().flat_map(studio_icon::mask).collect();
        fs::write(out.join("studio-shell.mask"), masks).unwrap();
        // The native window needs an icon before the first theme is applied.
        for (stem, side) in [("studio", 64), ("studio-home", 112)] {
            fs::write(out.join(format!("{stem}.rgba")), studio_icon::rgba(side)).unwrap();
            fs::write(out.join(format!("{stem}.mask")), studio_icon::mask(side)).unwrap();
        }
    }
    println!("cargo:rerun-if-changed=windows/version.rc.in");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = out.join("studio.ico");
    let mut sizes = ico::SHELL_SIZES.to_vec();
    sizes.extend([96, 128, 256]);
    fs::write(&icon, ico::encode(&sizes, studio_icon::rgba)).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let fields: Vec<u16> = version
        .split('.')
        .map(|v| v.parse().expect("Expected a numeric release version"))
        .collect();
    assert_eq!(fields.len(), 3);
    let numbers = format!("{},{},{},0", fields[0], fields[1], fields[2]);
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    println!("cargo:rerun-if-env-changed=CXX");
    let compiler = env::var_os("CXX").unwrap_or_else(|| {
        if msvc {
            "cl".into()
        } else {
            "x86_64-w64-mingw32-clang++".into()
        }
    });
    let gui = env::var_os("CARGO_FEATURE_GUI").is_some();
    for (binary, stem) in [
        ("castle-telemetry-art", "launch"),
        ("castle-telemetry-studio", "audio"),
        ("castle-telemetry-studio", "shortcut"),
        ("castle-telemetry-studio", "open"),
        ("castle-telemetry-studio", "recycle"),
    ] {
        if binary == "castle-telemetry-studio" && !gui {
            continue;
        }
        let source = format!("windows/{stem}.cpp");
        println!("cargo:rerun-if-changed={source}");
        let obj = out.join(format!("win_{stem}.obj"));
        let mut cpp = Command::new(&compiler);
        if msvc {
            cpp.args(["/nologo", "/O2", "/MD", "/c", &source])
                .arg(format!("/Fo{}", obj.display()));
        } else {
            cpp.args([
                "-O2",
                "-std=c++17",
                "-fno-exceptions",
                "-fno-rtti",
                "-c",
                &source,
                "-o",
            ])
            .arg(&obj);
        }
        assert!(
            cpp.status()
                .expect("Cannot run the target C++ compiler")
                .success(),
            "Failed to compile {source}"
        );
        println!(
            "cargo:rustc-link-arg-bin={binary}={}",
            obj.display()
        );
    }
    println!("cargo:rustc-link-lib=ole32");
    println!("cargo:rustc-link-lib=oleaut32");
    println!("cargo:rustc-link-lib=shell32");
    println!("cargo:rustc-link-lib=uuid");
    let template = include_str!("windows/version.rc.in");
    let icon_path = icon.to_str().expect("UTF-8 build path").replace('\\', "/");
    for (name, component) in [
        ("castle-telemetry-studio", "Studio"),
        ("castle-telemetry-art", "Artwork Helper"),
    ] {
        let mut script = template
            .replace("@NUMBERS@", &numbers)
            .replace("@VERSION@", version)
            .replace("@STEM@", name)
            .replace("@COMPONENT@", component)
            .replace("@TYPE@", "0x1L")
            .replace("@EXT@", "exe");
        // Give Studio and the helper the same icon in Explorer.
        script.push_str(&format!("\n1 ICON \"{icon_path}\"\n"));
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
