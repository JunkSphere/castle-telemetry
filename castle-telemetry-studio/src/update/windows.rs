use super::*;
use std::{
    ffi::c_void,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::{Duration, Instant},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, OpenProcess,
        PROCESS_SYNCHRONIZE, SetEvent, WaitForSingleObject},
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

// Studio owns this session-local, auto-reset event. It carries no commands,
// paths or release data. A signal can only mark the update button in Studio.
const GAME_UPDATE: &str = r"Local\CastleTelemetryStudio.GameUpdate.1";

#[derive(Default)]
pub struct GameUpdateNotice(Option<OwnedHandle>);

impl GameUpdateNotice {
    pub fn listen() -> Self {
        Self::named(GAME_UPDATE)
    }

    fn named(name: &str) -> Self {
        let event = unsafe { CreateEventW(null(), 0, 0, wide(name).as_ptr()) };
        Self((!event.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(event) }))
    }

    pub fn take(&self) -> bool {
        self.0.as_ref().is_some_and(|event| unsafe {
            WaitForSingleObject(event.as_raw_handle(), 0) == WAIT_OBJECT_0
        })
    }
}

fn signal_notice(name: &str) -> bool {
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr()) };
    if handle.is_null() { return false; }
    let event = unsafe { OwnedHandle::from_raw_handle(handle) };
    unsafe { SetEvent(event.as_raw_handle()) != 0 }
}

/// Skip the helper dialog when an existing Studio can handle updates. Older
/// builds have only the file-opening endpoint in windows/open.cpp. Never send
/// that endpoint a path, bring a window forward or wait for a UI response.
pub fn notify_running_studio() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
    signal_notice(GAME_UPDATE) || unsafe {
        !FindWindowExW(HWND_MESSAGE, null_mut(), wide("CastleTelemetryStudio.OpenRecording.1").as_ptr(), null()).is_null()
    }
}

// Only automatic cache jobs and update notices opt into cancellation. The
// signal grants no access to a process, a recording, or an installation.
fn stop_name(pid: u32) -> Vec<u16> {
    wide(&format!(r"Local\CastleTelemetry.AutomaticHelper.{pid}.Stop"))
}

pub fn automatic_helper_stop() -> io::Result<OwnedHandle> {
    // Manual reset, initially clear. The helper owns the event for this job.
    let event = unsafe { CreateEventW(null(), 1, 0, stop_name(std::process::id()).as_ptr()) };
    if event.is_null() { return Err(io::Error::last_os_error()); }
    Ok(unsafe { OwnedHandle::from_raw_handle(event) })
}

fn request_stop(pid: u32) -> bool {
    // Never create an event on behalf of an older or manual helper.
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, stop_name(pid).as_ptr()) };
    if event.is_null() { return false; }
    let event = unsafe { OwnedHandle::from_raw_handle(event) };
    unsafe { SetEvent(event.as_raw_handle()) != 0 }
}

fn exited(pid: u32) -> bool {
    // A process can exit after the snapshot, including while its old handles
    // are still held. Access denied is not evidence that it exited.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() { return unsafe { GetLastError() == ERROR_INVALID_PARAMETER }; }
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_OBJECT_0 }
}

fn helpers_without_game() -> Result<Vec<(String, u32)>> {
    let mut helpers = Vec::new();
    // Finish the entire game check before asking any helper to stop.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(list != INVALID_HANDLE_VALUE, "Unable to check for a running game");
        let list = OwnedHandle::from_raw_handle(list);
        let mut entry = std::mem::zeroed::<PROCESSENTRY32W>();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        ok(Process32FirstW(list.as_raw_handle(), &mut entry))?;
        loop {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let pid = entry.th32ProcessID;
            if name.eq_ignore_ascii_case("castle.exe") && !exited(pid) {
                bail!("{name} (PID {pid}) is running. Close Castle Crashers and retry the update.");
            }
            if (name.eq_ignore_ascii_case(HELPER_EXE)
                || component(Path::new(&name), "castle-telemetry-art-v", ".exe").is_some())
                && !exited(pid)
            {
                helpers.push((name, pid));
            }
            if Process32NextW(list.as_raw_handle(), &mut entry) == 0 {
                ensure!(GetLastError() == ERROR_NO_MORE_FILES, "Unable to finish checking running programs");
                break;
            }
        }
    }
    Ok(helpers)
}

pub(super) fn game_closed(mut worker: Option<(&AtomicBool, &mut dyn FnMut(String))>) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last = None;
    loop {
        if let Some((cancel, _)) = &worker { canceled(cancel)?; }
        let helpers = helpers_without_game()?;
        let Some((name, pid)) = helpers.first() else { return Ok(()) };
        if let Some((_, progress)) = worker.as_mut()
            && Instant::now() < deadline
        {
            // A helper may still be starting. Keep checking for its event, and
            // require actual process exit before proceeding with installation.
            let mut stopping = false;
            for (_, id) in &helpers {
                let sent = request_stop(*id);
                if id == pid { stopping = sent; }
            }
            if last != Some((*pid, stopping)) {
                let action = if stopping { "Stopping background helper" } else { "Waiting for helper" };
                progress(format!("{action} · {name} (PID {pid})"));
                last = Some((*pid, stopping));
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        bail!("{name} (PID {pid}) is still running. Check for a Castle Telemetry updates window or let artwork processing finish, then retry. You can find this PID in Task Manager → Details.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::LoadControl;
    use std::process::{Command, Stdio};

    #[test]
    fn game_update_notice_is_quiet_coalesced_and_expires_with_studio() {
        let name = format!(r"Local\CastleTelemetryStudio.TestGameUpdate.{}", std::process::id());
        assert!(!GameUpdateNotice::default().take());
        assert!(!signal_notice(&name));
        let listener = GameUpdateNotice::named(&name);
        assert!(!listener.take());
        assert!(signal_notice(&name) && signal_notice(&name));
        assert!(listener.take() && !listener.take());
        assert!(signal_notice(&name) && listener.take());
        drop(listener);
        assert!(!signal_notice(&name));
    }

    // A disposable copy of this test binary stands in for a helper or game.
    // It exits voluntarily on a stop request or when the test releases stdin.
    #[test]
    #[ignore = "Child of the Windows update test"]
    fn helper_fixture() -> Result<()> {
        let mode = std::env::var("CT_HELPER_FIXTURE")?;
        if mode == "automatic" {
            let load = LoadControl::with_stop_event(automatic_helper_stop()?);
            let reader = load.clone();
            reader.check()?;
            fs::write("ready", [])?;
            let end = Instant::now() + Duration::from_secs(15);
            while !reader.cancelled() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            ensure!(load.check().is_err(), "Automatic cache did not receive the stop request");
        } else {
            fs::write("ready", [])?;
            io::stdin().read_line(&mut String::new())?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "Runs in isolation on a Windows runner"]
    fn update_waits_for_automatic_helpers_only() -> Result<()> {
        for (name, mode) in [
            ("castle.exe", "game"),
            ("castle-telemetry-art-test.exe", "unrelated"),
            (HELPER_EXE, "manual"),
            (HELPER_EXE, "automatic"),
            ("castle-telemetry-art-v0.9.7.exe", "automatic"),
        ] {
            let dir = tempfile::tempdir()?;
            let exe = dir.path().join(name);
            fs::copy(std::env::current_exe()?, &exe)?;
            let mut child = Command::new(&exe)
                .args(["--ignored", "--exact", "update::windows::tests::helper_fixture"])
                .current_dir(dir.path())
                .env("CT_HELPER_FIXTURE", mode)
                .stdin(Stdio::piped())
                .spawn()?;
            let end = Instant::now() + Duration::from_secs(10);
            while !dir.path().join("ready").try_exists()? {
                ensure!(child.try_wait()?.is_none() && Instant::now() < end, "Fixture did not start");
                std::thread::sleep(Duration::from_millis(20));
            }
            let pid = child.id();
            let check = game_closed(None);
            if mode == "unrelated" {
                check?;
            } else {
                let error = check.unwrap_err().to_string();
                assert!(error.contains(name) && error.contains(&format!("PID {pid}")), "{error}");
            }
            if mode == "automatic" {
                let mut notes = Vec::new();
                game_closed(Some((&AtomicBool::new(false), &mut |note| notes.push(note))))?;
                assert!(notes.iter().any(|s| s.contains("Stopping background helper")));
            } else {
                assert!(!request_stop(pid));
                assert!(child.try_wait()?.is_none());
            }
            drop(child.stdin.take());
            ensure!(child.wait()?.success(), "Helper fixture failed");
            game_closed(None)?;
            println!("Verified {mode} · {name} (PID {pid})");
        }
        Ok(())
    }
}
