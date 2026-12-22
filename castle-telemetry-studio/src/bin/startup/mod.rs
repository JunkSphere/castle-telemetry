//! Runs entirely in the helper. The game never waits on the dialog or network.
use super::{MANUAL, handoff, matches_game, standalone_window, update};
use std::{
    env,
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{Diagnostics::ToolHelp::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

unsafe extern "C" {
    fn ct_desktop_update(exe: *const u16, args: *const u16, folder: *const u16) -> i32;
    fn ct_update_prompt(
        game: HANDLE, stop: HANDLE, body: *const u16, style: MESSAGEBOX_STYLE,
        notify_studio: extern "C" fn() -> i32, large: HICON, small: HICON,
    ) -> MESSAGEBOX_RESULT;
}

fn desktop_update(exe: &Path, args: &OsStr, folder: &Path) -> bool {
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<_>>();
    let exe = wide(exe.as_os_str());
    let args = wide(args);
    let folder = wide(folder.as_os_str());
    // The Explorer bridge consumes these NUL-terminated buffers synchronously.
    unsafe { ct_desktop_update(exe.as_ptr(), args.as_ptr(), folder.as_ptr()) != 0 }
}

struct PromptIcon(HICON);

impl Drop for PromptIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DestroyIcon(self.0); }
        }
    }
}

fn message(game: Option<&Game>, stop: HANDLE, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    extern "C" fn notify_studio() -> i32 {
        i32::from(update::notify_running_studio())
    }
    let process = game.map_or(null_mut(), |game| game.process.as_raw_handle());
    let body: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let colours = super::prompt_icon::saved();
    let icon = |metric| unsafe {
        let size = GetSystemMetrics(metric);
        let mut dib = super::prompt_icon::dib(size, colours);
        // Each pointer refers to a complete locally rendered icon resource.
        PromptIcon(CreateIconFromResourceEx(
            dib.as_mut_ptr(), dib.len() as u32, 1, 0x00030000, size, size, LR_DEFAULTCOLOR,
        ))
    };
    let large = icon(SM_CXICON);
    let small = icon(SM_CXSMICON);
    // All handles and the message outlive this synchronous, ownerless dialog.
    unsafe { ct_update_prompt(process, stop, body.as_ptr(), style, notify_studio, large.0, small.0) }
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

    fn window(&self) -> Option<HWND> {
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
        // Never prompt for or close an ambiguous, disabled or stale window.
        unsafe {
            (EnumWindows(Some(find), (&mut search as *mut Search) as LPARAM) != 0
                && !search.window.is_null()
                && GetWindowThreadProcessId(search.window, &mut pid) != 0
                && pid == self.pid
                && GetWindowLongW(search.window, GWL_STYLE) as u32 & WS_DISABLED == 0
                && self.running()).then_some(search.window)
        }
    }

    fn request_close(&self, window: HWND) -> bool {
        // Recheck ownership and require the very window for which consent was given.
        self.window() == Some(window) && unsafe { PostMessageW(window, WM_CLOSE, 0, 0) != 0 }
    }
}

pub(super) fn offer(release: &update::Release, notice: &str, stop: HANDLE) {
    // The game may already have exited while the release check was running.
    let Some(game) = Game::parent().filter(Game::running) else { return };
    let handles = [game.process.as_raw_handle(), stop];
    let active = |ms| unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) == WAIT_TIMEOUT };
    if !active(0) { return; }
    // Give an existing Studio the notice before any standalone work. Studio
    // can also start while the game is initialising or checks are in flight.
    let Some(window) = standalone_window(
        update::notify_running_studio, || game.window(), || active(250),
    ) else { return };
    let still_needed = || active(0) && !update::notify_running_studio() && game.window() == Some(window);
    let studio = update::startup_studio(&update::Online, release);
    if !still_needed() { return; }
    // Null arguments check that the desktop can take the request without
    // opening anything. Never fall back to launching a child of the game.
    let studio = studio.ok().filter(|_| unsafe { ct_desktop_update(null(), null(), null()) != 0 });
    if !still_needed() { return; }
    let Some(studio) = studio else {
        message(Some(&game), stop, notice, MB_OK);
        return;
    };
    let prompt = format!(
        "Castle Telemetry {} is available. Your game plugins are version {}.\n\n\
         Close Castle Crashers and open Studio to review the update?\n\n\
         Yes — Close the game and update in Studio. Unsaved progress may be lost.\n\
         No — Keep playing.",
        release.version, update::PRODUCT
    );
    let consent = message(Some(&game), stop, &prompt, MB_YESNO | MB_DEFBUTTON2) == IDYES
        && active(0) && !update::notify_running_studio();
    let mut launch_attempted = false;
    if let Err(why) = handoff(
        consent,
        || game.request_close(window),
        || unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 30_000) == WAIT_OBJECT_0 },
        || {
            launch_attempted = true;
            update::notify_running_studio() || studio.open_update(desktop_update).is_ok()
        },
    ) {
        // Only a failed post-close launch needs a notice after the game exits.
        let owner = (!launch_attempted).then_some(&game);
        message(owner, stop, &format!("{why}\n\n{MANUAL}"), MB_OK);
    }
}

// Reject UNC, device and remote mapped drives before touching a recording.
pub(super) fn local_drive(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
    // DRIVE_REMOVABLE, DRIVE_FIXED and DRIVE_RAMDISK.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

pub(super) fn single_file(file: &std::fs::File) -> bool {
    // Win32 BY_HANDLE_FILE_INFORMATION. Query the already-open file, not its name.
    #[repr(C)]
    #[derive(Default)]
    struct FileInfo {
        attributes: u32,
        times: [FILETIME; 3],
        serial: u32,
        size: [u32; 2],
        links: u32,
        index: [u32; 2],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(handle: HANDLE, info: *mut FileInfo) -> i32;
    }
    let mut info = FileInfo::default();
    // FILE_ATTRIBUTE_DIRECTORY or FILE_ATTRIBUTE_REPARSE_POINT.
    (unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0 })
        && info.attributes & 0x410 == 0 && info.links == 1
}
