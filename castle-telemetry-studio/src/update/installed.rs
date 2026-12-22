//! Setup owns the installation paths. A renamed executable or a preference
//! alone cannot select another installation's update destinations.
#[cfg(not(windows))]
use super::*;

#[cfg(not(windows))]
pub fn binary_version(_: &Path) -> Result<Version> {
    bail!("Installed binary versions require Windows")
}

#[cfg(not(windows))]
pub(super) fn layout(_: &Path, _: Option<&Path>) -> Result<PathBuf> {
    bail!("Installed updates require Windows")
}

#[cfg(not(windows))]
pub(super) fn record_version(_: &Path, _: &str) -> Result<()> {
    bail!("Installed updates require Windows")
}

#[cfg(windows)]
pub use win::{binary_version, forget_loader_ownership, previous_default};
#[cfg(windows)]
pub(super) use win::{layout, record_version};

#[cfg(windows)]
mod win {
    use super::super::{
        FIRST_PATCH, HELPER_EXE, PRODUCT, RECORDER_DLL, STUDIO_EXE, Version,
        real, stable_name, version,
    };
    use crate::artwork::cache::check_local_folder;
    use anyhow::{Context, Result, ensure};
    use std::{
        mem::{size_of, size_of_val},
        os::windows::ffi::OsStrExt,
        path::{Path, PathBuf},
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey,
            RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
    };

    const SETUP: &str = r"Software\CastleTelemetryStudio\Setup";
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7D904902-E2E8-43F3-A2B9-F7FFEA056B58}_is1";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    // The file version identifies a component. The release digest authenticates it.
    pub fn binary_version(path: &Path) -> Result<Version> {
        let stable = [STUDIO_EXE, RECORDER_DLL, HELPER_EXE].into_iter()
            .find(|&name| stable_name(path, name))
            .context("Unrecognised installation component")?;
        ensure!(path.is_absolute(), "Expected an absolute component path");
        real(path, false)?;
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut ignored = 0;
        // SAFETY: path is a live NUL-terminated name and the output buffer
        // is allocated to the exact byte count reported by the version API.
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), &mut ignored) };
        ensure!((1..=1_048_576).contains(&size), "Missing or oversized version resource");
        let mut data = vec![0u8; size as usize];
        ensure!(unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } != 0,
            "Cannot read component version");
        let query = |key: &str, unit: usize| -> Result<&[u8]> {
            let mut value = null_mut();
            let mut len = 0;
            // SAFETY: the API returns a pointer into data. Check the offset and
            // length before interpreting any bytes from the version resource.
            ensure!(unsafe {
                VerQueryValueW(data.as_ptr().cast(), wide(key).as_ptr(), &mut value, &mut len)
            } != 0, "Missing version field {key}");
            let start = value.addr().checked_sub(data.as_ptr().addr()).context("Bad version offset")?;
            let bytes = (len as usize).checked_mul(unit).context("Invalid version length")?;
            data.get(start..).and_then(|tail| tail.get(..bytes)).context("Truncated version field")
        };
        let fixed = query(r"\", 1)?;
        ensure!(fixed.len() == size_of::<VS_FIXEDFILEINFO>(), "Invalid file version");
        // SAFETY: a fixed file info structure contains only integer fields.
        let info = unsafe { fixed.as_ptr().cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        let (ms, ls) = (info.dwFileVersionMS, info.dwFileVersionLS);
        let v = [ms >> 16, ms & 0xffff, ls >> 16];
        ensure!(info.dwSignature == 0xfeef04bd && ls & 0xffff == 0 && v >= FIRST_PATCH
            && (ms, ls) == (info.dwProductVersionMS, info.dwProductVersionLS),
            "Unexpected component version");
        let [major, minor, patch] = v;
        let (stem, ext) = stable.rsplit_once('.').context("Invalid component name")?;
        let name = format!("{stem}-v{major}.{minor}.{patch}.{ext}");
        let original = query(r"\StringFileInfo\040904B0\OriginalFilename", 2)?;
        let expected: Vec<_> = wide(&name).into_iter().flat_map(u16::to_le_bytes).collect();
        ensure!(original.strip_prefix(expected.as_slice()).is_some_and(|tail| tail.iter().all(|b| *b == 0)),
            "Installed file does not identify itself as {name}");
        Ok(v)
    }

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: each successful open transfers exactly one handle here.
            unsafe { RegCloseKey(self.0); }
        }
    }
    impl Key {
        fn open(name: &str, write: bool) -> Result<Self> {
            let mut handle = null_mut();
            let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
            // SAFETY: the key name and output storage are valid for this call.
            let status = unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, wide(name).as_ptr(), 0, access, &mut handle)
            };
            ensure!(status == 0, "Cannot open the current user's Setup registration ({status})");
            Ok(Self(handle))
        }

        fn read(&self, name: &str) -> Result<String> {
            let mut data = [0u16; 1024];
            let mut size = size_of_val(&data) as u32;
            let mut kind = 0;
            // SAFETY: size is the writable buffer length in bytes.
            let status = unsafe {
                RegQueryValueExW(self.0, wide(name).as_ptr(), null(), &mut kind,
                    data.as_mut_ptr().cast(), &mut size)
            };
            ensure!(status == 0 && kind == REG_SZ && size % 2 == 0, "Cannot read Setup value {name}");
            let text = data.get(..size as usize / 2).and_then(|s| s.strip_suffix(&[0]))
                .filter(|s| !s.contains(&0)).context("Malformed Setup value")?;
            Ok(String::from_utf16(text)?)
        }
    }

    fn checked(path: &Path) -> Result<PathBuf> {
        ensure!(path.file_name().is_some() && check_local_folder(path, false)?,
            "Missing or unsafe installation folder: {}", path.display());
        Ok(path.canonicalize()?)
    }

    fn registration(root: &Path) -> Result<(Key, PathBuf)> {
        let setup = Key::open(SETUP, false)?;
        let studio = checked(root)?;
        ensure!(studio == checked(Path::new(&setup.read("Studio")?))?,
            "This Studio is outside the registered installation");
        Ok((setup, studio))
    }

    // The old updater cannot change the install root. Only finish its
    // migration from the active registered default, never a portable copy.
    pub fn previous_default(exe: &Path, local: &Path) -> Result<bool> {
        let programs = local.join("Programs");
        let old = programs.join("Castle Telemetry Studio");
        let new = programs.join("Castle-Telemetry-Studio");
        if exe != old.join(STUDIO_EXE) || new.symlink_metadata().is_ok() {
            return Ok(false);
        }
        let (setup, studio) = registration(&old)?;
        let apps = Key::open(UNINSTALL, false)?;
        Ok(Path::new(&setup.read("Studio")?) == old
            && checked(Path::new(&apps.read("InstallLocation")?))? == studio
            && apps.read("DisplayVersion")? == PRODUCT
            && binary_version(exe)? == version(PRODUCT)?
            && old.join("unins000.exe").is_file())
    }

    // A direct Studio patch leaves the previous Inno uninstaller installed.
    // Revoke only its loader marker. Never follow the path stored in it.
    pub fn forget_loader_ownership() -> Result<bool> {
        let exe = std::env::current_exe()?;
        if !stable_name(&exe, STUDIO_EXE) { return Ok(false); }
        let Ok(setup) = Key::open(SETUP, false) else { return Ok(false) };
        if setup.read("OwnedLoader").is_err() { return Ok(false); }
        let root = exe.parent().context("Missing Studio folder")?;
        if checked(root)? != checked(Path::new(&setup.read("Studio")?))? {
            return Ok(false);
        }
        let writable = Key::open(SETUP, true)?;
        // SAFETY: the open key and NUL-terminated value name outlive this call.
        let status = unsafe { RegDeleteValueW(writable.0, wide("OwnedLoader").as_ptr()) };
        ensure!(status == 0 || status == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND,
            "Cannot clear the old loader registration ({status})");
        Ok(true)
    }

    pub fn layout(root: &Path, plugins: Option<&Path>) -> Result<PathBuf> {
        let (setup, studio) = registration(root)?;
        let packs = PathBuf::from(setup.read("Packs")?);
        let pack_dir = checked(&packs)?;
        ensure!(pack_dir != studio, "Unexpected resource pack folder");
        if let Some(plugins) = plugins {
            let game = PathBuf::from(setup.read("Game")?);
            let folder = checked(plugins)?;
            ensure!(folder == checked(&game.join("plugins"))? && folder != pack_dir && folder != studio,
                "The selected plugins do not belong to this installation");
            checked(&game.join("CastleTelemetry"))?;
        }
        Ok(packs)
    }

    pub fn record_version(root: &Path, next: &str) -> Result<()> {
        let (_, studio) = registration(root)?;
        let key = Key::open(UNINSTALL, true)?;
        let current = key.read("DisplayVersion")?;
        ensure!(checked(Path::new(&key.read("InstallLocation")?))? == studio
            && (current == PRODUCT || current == next) && version(next)? >= version(PRODUCT)?
            && binary_version(&root.join(STUDIO_EXE))? == version(next)?,
            "Windows Apps registration does not match the updated Studio");
        if current == next { return Ok(()); }
        let data = wide(next);
        // SAFETY: the handle is open only for this user's registered installation
        // and the byte count includes the UTF-16 terminator.
        let status = unsafe {
            RegSetValueExW(key.0, wide("DisplayVersion").as_ptr(), 0, REG_SZ,
                data.as_ptr().cast(), size_of_val(data.as_slice()) as u32)
        };
        ensure!(status == 0, "Cannot update Windows Apps version ({status})");
        Ok(())
    }
}
