//! 012. Only update the per-user ProgIDs that Setup already registered for
//! this executable. Never create associations or change a user's Open With choice.
use std::path::Path;

const TYPES: [&str; 3] = ["Log", "Demo", "Part"];

pub(super) fn managed_name(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("studio-"))
        .and_then(|n| n.strip_suffix(".ico"))
        .is_some_and(|n| n.len() == 12 && n.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
}

fn replacement(exe: &str, command: &str, old: &str, icon: &Path) -> Option<String> {
    if !command.eq_ignore_ascii_case(&format!("\"{exe}\" \"%1\"")) {
        return None;
    }
    let old_path = old.strip_prefix('"')?.strip_suffix("\",0")?;
    let previous = Path::new(old_path);
    if !old_path.eq_ignore_ascii_case(exe)
        && !(previous.parent() == icon.parent() && managed_name(previous))
    {
        return None;
    }
    let new = format!("\"{}\",0", icon.to_str()?);
    (new != old).then_some(new)
}

#[cfg(windows)]
pub(super) fn refresh(icon: &Path) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // Each successful open below transfers one handle to this wrapper.
            unsafe { RegCloseKey(self.0); }
        }
    }
    impl Key {
        fn open(kind: &str, subkey: &str, writable: bool) -> Option<Self> {
            let key = format!("Software\\Classes\\CastleTelemetryStudio.{kind}\\{subkey}");
            let name: Vec<_> = key.encode_utf16().chain([0]).collect();
            let access = KEY_QUERY_VALUE | if writable { KEY_SET_VALUE } else { 0 };
            let mut handle = null_mut();
            // No creation, escalation or fallback to HKLM on failure.
            let status = unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, access, &mut handle)
            };
            if status == 0 { Some(Self(handle)) } else { None }
        }

        fn read(&self) -> Option<String> {
            // Setup uses short, quoted REG_SZ values. Reject truncated,
            // unterminated or embedded-NUL strings instead of guessing ownership.
            let mut data = [0u16; 1024];
            let mut size = std::mem::size_of_val(&data) as u32;
            let mut kind = 0;
            let status = unsafe {
                RegQueryValueExW(self.0, null(), null(), &mut kind, data.as_mut_ptr().cast(), &mut size)
            };
            if status != 0 || kind != REG_SZ || size < 2 || size % 2 != 0 { return None; }
            let value = data.get(..size as usize / 2)?.strip_suffix(&[0])?;
            if value.contains(&0) { return None; }
            String::from_utf16(value).ok()
        }

        fn write(&self, value: &str) -> bool {
            let data: Vec<_> = value.encode_utf16().chain([0]).collect();
            // The count includes the UTF-16 terminator and is measured in bytes.
            unsafe {
                RegSetValueExW(self.0, null(), 0, REG_SZ, data.as_ptr().cast(),
                    std::mem::size_of_val(data.as_slice()) as u32) == 0
            }
        }
    }

    let Ok(path) = std::env::current_exe() else { return false };
    let Some(exe) = path.to_str() else { return false };
    let exe = exe.strip_prefix("\\\\?\\").unwrap_or(exe);
    let mut changed = false;
    for kind in TYPES {
        let Some(command) = Key::open(kind, "shell\\open\\command", false).and_then(|k| k.read()) else { continue };
        let Some(key) = Key::open(kind, "DefaultIcon", true) else { continue };
        let Some(old) = key.read() else { continue };
        if let Some(new) = replacement(exe, &command, &old, icon) {
            changed |= key.write(&new);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_012_update_only_the_installers_existing_recording_icons() {
        let exe = "C:\\Program Files\\Studio\\castle-telemetry-studio-v0.9.1.exe";
        let command = format!("\"{exe}\" \"%1\"");
        let original = format!("\"{exe}\",0");
        let dir = Path::new("profile").join("studio-icons");
        let a = dir.join("studio-0123456789ab.ico");
        let b = dir.join("studio-abcdef012345.ico");
        let first = replacement(exe, &command, &original, &a).unwrap();
        let second = replacement(exe, &command, &first, &b).unwrap();
        assert_eq!(first, format!("\"{}\",0", a.display()));
        assert_ne!(first, second);
        assert_eq!(replacement(exe, &command, &second, &a), Some(first.clone()));
        assert_eq!(replacement(exe, &command, &first, &a), None);
        assert_eq!(replacement(exe, &command, "\"custom.ico\",0", &b), None);
        assert_eq!(replacement(exe, &command, "\"studio-0123456789ab.ico\",0", &b), None);
        assert_eq!(replacement("another.exe", &command, &first, &b), None);
        assert_eq!(replacement(exe, "", &original, &a), None);
        assert_eq!(replacement(exe, &format!("{command} /custom"), &original, &a), None);
        let setup = include_str!("../../../../installer/setup.iss");
        for kind in TYPES {
            for key in ["DefaultIcon", "shell\\open\\command"] {
                assert!(setup.contains(&format!("Software\\Classes\\CastleTelemetryStudio.{kind}\\{key}")));
            }
        }
    }
}
