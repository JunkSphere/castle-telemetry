//! 004. Explorer delivers recording paths to Studio's GUI thread. CLI commands,
//! setup, update launches and the ordinary no-file startup stay independent.
use super::egui;
use std::{cell::RefCell, collections::VecDeque, ffi::OsString, os::windows::ffi::{OsStrExt, OsStringExt}, path::{Path, PathBuf}};

thread_local! {
    static REQUESTS: RefCell<VecDeque<PathBuf>> = const { RefCell::new(VecDeque::new()) };
    static UI: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

fn associated(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s|
        ["cctlog", "cctdemo", "cctpart"].iter().any(|ext| s.eq_ignore_ascii_case(ext)))
}

extern "C" fn receive(data: *const u16, count: u32) -> i32 {
    // The native handler validated the byte count. The WM_COPYDATA buffer
    // lives until this callback returns, so queue an owned Unicode path.
    let text = unsafe { std::slice::from_raw_parts(data, count as usize) };
    if text.contains(&0) { return 0; }
    let path = PathBuf::from(OsString::from_wide(text));
    if !path.is_absolute() || !associated(&path) { return 0; }
    let queued = REQUESTS.with_borrow_mut(|paths| {
        if paths.len() >= 64 { return false; }
        paths.push_back(path);
        true
    });
    if queued {
        UI.with_borrow(|ui| if let Some(ctx) = ui { ctx.request_repaint(); });
    }
    i32::from(queued)
}

unsafe extern "C" {
    fn ct_studio_route(path: *const u16, length: u32, callback: extern "C" fn(*const u16, u32) -> i32) -> i32;
    fn ct_studio_end_route();
}

pub(super) fn forwarded(file: Option<&Path>) -> bool {
    let path: Vec<u16> = file.filter(|p| associated(p)).and_then(|p| std::path::absolute(p).ok())
        .map(|p| p.as_os_str().encode_wide().collect()).unwrap_or_default();
    unsafe { ct_studio_route(path.as_ptr(), path.len() as u32, receive) != 0 }
}

pub(super) fn attach(ctx: &egui::Context) {
    UI.with_borrow_mut(|slot| *slot = Some(ctx.clone()));
}

pub(super) fn close() {
    UI.with_borrow_mut(|slot| *slot = None);
    unsafe { ct_studio_end_route() };
}

pub(super) fn dispatch(app: &mut super::App, ctx: &egui::Context) {
    if !REQUESTS.with_borrow(|q| !q.is_empty()) { return; }
    if app.updates.working() || app.recorder.open || app.guide.is_some() || app.split.is_some()
        || app.pack_form.is_some() || app.busy && app.documents.loading.is_none()
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        return;
    }
    let Some(path) = REQUESTS.with_borrow_mut(VecDeque::pop_front) else { return };
    app.open_external(ctx, path);
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}
