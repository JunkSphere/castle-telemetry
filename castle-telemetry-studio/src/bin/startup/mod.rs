//! Runs entirely in the helper. The game never waits on the dialog or network.
use super::{MANUAL, handoff, matches_game, update};
use std::{
    env,
    ffi::OsString,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{Diagnostics::ToolHelp::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let title: Vec<u16> = "Castle Telemetry updates".encode_utf16().chain([0]).collect();
    let body: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // The strings outlive the dialog. Never make the game its modal owner.
    unsafe { MessageBoxW(null_mut(), body.as_ptr(), title.as_ptr(), style | MB_ICONINFORMATION) }
}

fn parent_pid() -> Option<u32> {
    // The snapshot is owned locally, and the entry buffer includes its size.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry = std::mem::zeroed::<PROCESSENTRY32W>();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut ok = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while ok != 0 {
            if entry.th32ProcessID == std::process::id() {
                return Some(entry.th32ParentProcessID);
            }
            ok = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
    }
    None
}

fn started(process: HANDLE) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // All four time outputs are distinct and live for the duration of the call.
    (unsafe { GetProcessTimes(process, creation, exit, kernel, user) } != 0)
        .then(|| (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

struct Game {
    pid: u32,
    process: OwnedHandle,
}

impl Game {
    fn parent() -> Option<Self> {
        let helper = env::current_exe().ok()?;
        let pid = parent_pid()?;
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // Keep a query/wait handle to this instance across the user's decision.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        // If the original parent already exited, its PID may have been reused.
        if started(handle)? >= started(unsafe { GetCurrentProcess() })? {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        let image = PathBuf::from(OsString::from_wide(path.get(..len as usize)?));
        matches_game(&helper, &image).then_some(Self { pid, process })
    }

    fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    fn request_close(&self) -> bool {
        struct Search {
            pid: u32,
            window: HWND,
        }
        unsafe extern "system" fn find(window: HWND, data: LPARAM) -> i32 {
            // EnumWindows synchronously borrows the caller's Search.
            let search = unsafe { &mut *(data as *mut Search) };
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(window, &mut pid);
                if pid == search.pid
                    && IsWindowVisible(window) != 0
                    && GetWindow(window, GW_OWNER).is_null()
                {
                    if !search.window.is_null() {
                        return 0; // Multiple candidates. Never close an arbitrary window.
                    }
                    search.window = window;
                }
            }
            1
        }
        let mut search = Search {
            pid: self.pid,
            window: null_mut(),
        };
        let mut pid = 0;
        // Recheck ownership and liveness immediately before one normal close request.
        unsafe {
            EnumWindows(Some(find), (&mut search as *mut Search) as LPARAM) != 0
                && !search.window.is_null()
                && GetWindowThreadProcessId(search.window, &mut pid) != 0
                && pid == self.pid
                && GetWindowLongW(search.window, GWL_STYLE) as u32 & WS_DISABLED == 0
                && self.running()
                && PostMessageW(search.window, WM_CLOSE, 0, 0) != 0
        }
    }
}

pub(super) fn offer(release: &update::Release, notice: &str) {
    let Some(game) = Game::parent() else {
        message(notice, MB_OK);
        return;
    };
    let Ok(studio) = update::startup_studio(&update::Online, release) else {
        message(notice, MB_OK);
        return;
    };
    if !game.running() {
        return;
    }
    let prompt = format!(
        "Castle Telemetry {} is available. Your game plugins are version {}.\n\n\
         Close Castle Crashers and open Studio to review the update?\n\n\
         Yes — Close the game and update in Studio. Unsaved progress may be lost.\n\
         No — Keep playing.",
        release.version, update::PRODUCT
    );
    let consent = message(&prompt, MB_YESNO | MB_DEFBUTTON2 | MB_SETFOREGROUND) == IDYES;
    if let Err(why) = handoff(
        consent,
        || game.request_close(),
        || unsafe { WaitForSingleObject(game.process.as_raw_handle(), 30_000) == WAIT_OBJECT_0 },
        || studio.spawn().is_ok(),
    ) {
        message(&format!("{why}\n\n{MANUAL}"), MB_OK);
    }
}
