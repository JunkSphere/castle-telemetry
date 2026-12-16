//! Windows gets one fresh event loop on a different graphics backend when
//! the OpenGL driver cannot initialise. Never retry a running session.
#[cfg(windows)]
pub(super) fn configure(mut options: eframe::NativeOptions, direct3d: bool) -> eframe::NativeOptions {
    if direct3d {
        options.renderer = eframe::Renderer::Wgpu;
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
            // Use the Windows compiler, without requiring a separate DXC install.
            setup.instance_descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
        }
    }
    options
}

fn gl_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    ["opengl", "egui_glow", "glutin", "wgl", "gl config"]
        .iter().any(|needle| lower.contains(needle))
}

fn retry_args(
    direct3d: bool, graphics_error: bool, args: impl Iterator<Item = std::ffi::OsString>,
) -> Option<Vec<std::ffi::OsString>> {
    if direct3d || !graphics_error { return None; }
    Some(std::iter::once("--direct3d".into()).chain(args).collect())
}

#[cfg(windows)]
fn adapters() -> Vec<String> {
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
    };
    let mut names = vec![];
    for i in 0..32 {
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // No device ID, registry path or hardware serial is needed.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut device, 0) } == 0 { break; }
        if device.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 { continue; }
        let text = &device.DeviceString;
        let len = text.iter().position(|n| *n == 0).unwrap_or(text.len());
        let name = String::from_utf16_lossy(&text[..len]).trim().to_owned();
        if !name.is_empty() && !names.contains(&name) { names.push(name); }
    }
    names
}

#[cfg(windows)]
pub(super) fn failed(error: &eframe::Error, direct3d: bool) -> anyhow::Result<()> {
    let text = error.to_string();
    let graphics_error = matches!(error, eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..))
        || gl_error(&text);
    if let Some(args) = retry_args(direct3d, graphics_error, std::env::args_os().skip(1)) {
        // winit only allows one event loop per process. Reuse the executable,
        // original working directory, file path and any updater arguments.
        let launch = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe).args(args)
                .env("CASTLE_TELEMETRY_GL_FAILURE", text.chars().take(500).collect::<String>())
                .spawn()
        });
        return match launch {
            Ok(_) => Ok(()),
            Err(e) => anyhow::bail!("Studio could not start OpenGL or launch the Direct3D 12 retry.\n\n{text}\n{e}"),
        };
    }
    if !direct3d { anyhow::bail!("{text}"); }
    let mut message = "Studio could not start Direct3D 12.".to_owned();
    if let Ok(gl) = std::env::var("CASTLE_TELEMETRY_GL_FAILURE") {
        message.push_str(&format!("\n\nOpenGL failed first.\n{}", gl.chars().take(500).collect::<String>()));
    }
    message.push_str(&format!("\n\nDirect3D 12\n{text}"));
    let displays = adapters();
    if !displays.is_empty() {
        message.push_str(&format!("\n\nWindows desktop adapters\n{}", displays.join("\n")));
    }
    message.push_str("\n\nCheck Display adapters in Device Manager and install the graphics driver from the GPU manufacturer. If you are using a remote desktop, try opening Studio locally.");
    anyhow::bail!("{message}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn unsupported_opengl_retries_once_and_keeps_the_original_arguments() {
        assert!(gl_error("egui_glow: OpenGL: egui_glow requires opengl 2.0+."));
        assert!(!gl_error("Cannot open recording"));
        for original in [
            vec![OsString::from(r"C:\Mis grabaciones\Sesión 1.cctlog")],
            vec!["--update-game-plugins".into(), r"C:\Steam games\CastleCrashers\plugins".into()],
            vec![],
        ] {
            let args = retry_args(false, true, original.clone().into_iter()).unwrap();
            assert_eq!(args[0], "--direct3d");
            assert_eq!(args[1..], original);
            assert!(retry_args(true, true, args.into_iter()).is_none());
            assert!(retry_args(false, false, original.into_iter()).is_none());
        }
    }
}
