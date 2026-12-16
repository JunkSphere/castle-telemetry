use super::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Networking::WinHttp::*,
    System::Diagnostics::ToolHelp::*,
};
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self> {
        if p.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Self(p))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn ok(v: i32) -> Result<()> {
    if v == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
fn wide(v: &str) -> Vec<u16> {
    v.encode_utf16().chain([0]).collect()
}
impl Source for Online {
    fn fetch(
        &self,
        host: &str,
        path: &str,
        range: Option<(u64, u64)>,
        limit: u64,
        writer: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<u32> {
        ensure!(
            matches!(host, "github.com" | "api.github.com")
                && path.starts_with('/')
                && !path.contains(['\r', '\n', '\0']),
            "Invalid update address"
        );
        // Every operation is synchronous on a background thread. Handles outlive
        // the request and all buffers are owned until each WinHTTP call returns.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                wide("CastleTelemetryStudio").as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            ok(WinHttpSetTimeouts(session.0, 12000, 12000, 15000, 45000))?;
            let conn = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
            let req = Handle::new(WinHttpOpenRequest(
                conn.0,
                wide("GET").as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
            ))?;
            let disable = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
            ok(WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disable as *const u32).cast(),
                4,
            ))?;
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            ok(WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                4,
            ))?;
            let mut headers = "Accept-Encoding: identity\r\n".to_string();
            if let Some((start, end)) = range {
                headers.push_str(&format!("Range: bytes={start}-{end}\r\n"));
            }
            let h = wide(&headers);
            ok(WinHttpSendRequest(
                req.0,
                h.as_ptr(),
                (h.len() - 1) as u32,
                null(),
                0,
                0,
                0,
            ))?;
            ok(WinHttpReceiveResponse(req.0, null_mut()))?;
            let (mut status, mut len) = (0u32, 4u32);
            ok(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            ))?;
            match status {
                200 | 206 => {}
                404 => bail!(
                    "No public release was found for {OWNER}. Check the release tag and assets."
                ),
                403 | 429 => bail!("GitHub declined the check. Try again later."),
                _ => bail!("GitHub returned HTTP {status}."),
            }
            let mut buf = vec![0u8; 128 * 1024];
            let mut total = 0u64;
            loop {
                let mut read = 0;
                ok(WinHttpReadData(
                    req.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                ))?;
                if read == 0 {
                    break;
                }
                total = total.checked_add(read as u64).context("Invalid response")?;
                ensure!(total <= limit, "Unexpected download size");
                writer(&buf[..read as usize])?
            }
            Ok(status)
        }
    }
}
pub(super) fn game_closed() -> Result<()> {
    // Query process names only. Never terminate a process or modify its memory.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(
            list != INVALID_HANDLE_VALUE,
            "Unable to check for a running game"
        );
        struct Guard(*mut c_void);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
        let _guard = Guard(list);
        let mut entry = std::mem::zeroed::<PROCESSENTRY32W>();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        ok(Process32FirstW(list, &mut entry))?;
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            ensure!(
                name != "castle.exe"
                    && !(name.starts_with("castle-telemetry-art") && name.ends_with(".exe")),
                "Close Castle Crashers and wait for the game helper to exit before installing."
            );
            if Process32NextW(list, &mut entry) == 0 {
                ensure!(
                    windows_sys::Win32::Foundation::GetLastError()
                        == windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES,
                    "Unable to finish checking running programs"
                );
                break;
            }
        }
        Ok(())
    }
}
