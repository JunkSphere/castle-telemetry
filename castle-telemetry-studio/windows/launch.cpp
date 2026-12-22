// Run the verified update UI from the user's Explorer desktop. Launching a
// child here would put Studio (and its later restarts) in Steam's game tree.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <oleauto.h>
#include <shellapi.h>
#include <shldisp.h>
#include <shlobj.h>
#include <exdisp.h>
#include <shlguid.h>
#include <servprov.h>
#include <cwchar>

namespace {
constexpr wchar_t promptTitle[] = L"Castle Telemetry updates";
using NotifyStudio = int (*)();

// The modal loop dispatches our timer on the helper's own thread. Borrow
// the already verified game handle, so a reused PID cannot extend the wait.
struct Prompt {
    HANDLE game, stop;
    UINT_PTR timer;
    NotifyStudio notify;
    bool redirected;
    HICON largeIcon, smallIcon;
    bool active() {
        if (redirected || (game && WaitForSingleObject(game, 0) != WAIT_TIMEOUT)
            || (stop && WaitForSingleObject(stop, 0) != WAIT_TIMEOUT)) return false;
        // Studio may have opened during the prompt. Once delivered, a late
        // click cannot close the game even if Studio immediately exits.
        redirected = notify && notify();
        return !redirected;
    }
};
thread_local Prompt prompt{};

bool isPrompt(HWND window) {
    wchar_t title[64], type[32];
    return GetClassNameW(window, type, 32) && !wcscmp(type, L"#32770") &&
           GetWindowTextW(window, title, 64) && !wcscmp(title, promptTitle);
}

BOOL CALLBACK applyIcons(HWND window, LPARAM) {
    if (!isPrompt(window)) return TRUE;
    if (prompt.largeIcon) SendMessageW(window, WM_SETICON, ICON_BIG, reinterpret_cast<LPARAM>(prompt.largeIcon));
    if (prompt.smallIcon) SendMessageW(window, WM_SETICON, ICON_SMALL, reinterpret_cast<LPARAM>(prompt.smallIcon));
    prompt.largeIcon = prompt.smallIcon = nullptr;
    return FALSE;
}

// MessageBox has no HWND until its modal loop starts. Set only our own
// window icons on activation, leaving its information glyph and buttons alone.
LRESULT CALLBACK themePrompt(int code, WPARAM w, LPARAM l) {
    if (code == HCBT_ACTIVATE && (prompt.largeIcon || prompt.smallIcon))
        applyIcons(reinterpret_cast<HWND>(w), 0);
    return CallNextHookEx(nullptr, code, w, l);
}

BOOL CALLBACK dismiss(HWND window, LPARAM) {
    if (isPrompt(window)) {
        EndDialog(window, IDNO);
        return FALSE;
    }
    return TRUE;
}

void CALLBACK checkPrompt(HWND, UINT, UINT_PTR timer, DWORD) {
    if (timer != prompt.timer) return;
    if (!prompt.active())
        EnumThreadWindows(GetCurrentThreadId(), dismiss, 0);
    else if (prompt.largeIcon || prompt.smallIcon) // The game may retain foreground activation.
        EnumThreadWindows(GetCurrentThreadId(), applyIcons, 0);
}

template<class T> struct Ref {
    T* ptr = nullptr;
    ~Ref() { if (ptr) ptr->Release(); }
};

struct Text {
    VARIANT value = {};
    explicit Text(const wchar_t* s) {
        value.vt = VT_BSTR;
        value.bstrVal = SysAllocString(s);
    }
    ~Text() { SysFreeString(value.bstrVal); }
};

// Acquire the desktop's automation object, rather than creating a new shell
// object in the helper's own process. No commands go through cmd or PowerShell.
bool desktop(const wchar_t* exe, const wchar_t* args, const wchar_t* folder) {
    Ref<IShellWindows> windows;
    Ref<IDispatch> dispatch, background, app;
    Ref<IServiceProvider> services;
    Ref<IShellBrowser> browser;
    Ref<IShellView> view;
    Ref<IShellFolderViewDual> desktop;
    Ref<IShellDispatch2> shell;
    VARIANT empty = {};
    long hwnd = 0;
    if (FAILED(CoCreateInstance(__uuidof(ShellWindows), nullptr, CLSCTX_LOCAL_SERVER,
                                IID_PPV_ARGS(&windows.ptr))) ||
        windows.ptr->FindWindowSW(&empty, &empty, SWC_DESKTOP, &hwnd, SWFO_NEEDDISPATCH,
                                  &dispatch.ptr) != S_OK || !dispatch.ptr ||
        FAILED(dispatch.ptr->QueryInterface(IID_PPV_ARGS(&services.ptr))) ||
        FAILED(services.ptr->QueryService(SID_STopLevelBrowser, IID_PPV_ARGS(&browser.ptr))) ||
        FAILED(browser.ptr->QueryActiveShellView(&view.ptr)) || !view.ptr ||
        FAILED(view.ptr->GetItemObject(SVGIO_BACKGROUND, IID_PPV_ARGS(&background.ptr))) ||
        FAILED(background.ptr->QueryInterface(IID_PPV_ARGS(&desktop.ptr))) ||
        FAILED(desktop.ptr->get_Application(&app.ptr)) || !app.ptr ||
        FAILED(app.ptr->QueryInterface(IID_PPV_ARGS(&shell.ptr)))) return false;

    if (!exe) return true; // Preflight before the player agrees to close the game.
    Text program(exe), parameters(args), directory(folder), verb(L"open");
    if (!program.value.bstrVal || !parameters.value.bstrVal ||
        !directory.value.bstrVal || !verb.value.bstrVal) return false;
    VARIANT show = {};
    show.vt = VT_I4;
    show.lVal = SW_SHOWNORMAL;
    return shell.ptr->ShellExecute(program.value.bstrVal, parameters.value, directory.value,
                                   verb.value, show) == S_OK;
}
} // namespace

extern "C" int ct_update_prompt(HANDLE game, HANDLE stop, const wchar_t* body, UINT style,
                                NotifyStudio notify, HICON largeIcon, HICON smallIcon) {
    // A missing game handle is only valid for reporting a failed Studio
    // launch after the user agreed to close the game.
    if (prompt.timer || (!game && style != MB_OK)) return IDNO;
    Prompt next{game, stop, 0, notify, false, largeIcon, smallIcon};
    if (!next.active()) return IDNO;
    next.timer = SetTimer(nullptr, 0, 200, checkPrompt);
    if (!next.timer) return IDNO;
    prompt = next;
    HHOOK hook = (largeIcon || smallIcon)
        ? SetWindowsHookExW(WH_CBT, themePrompt, nullptr, GetCurrentThreadId()) : nullptr;
    int result = MessageBoxW(nullptr, body, promptTitle, style | MB_ICONINFORMATION);
    if (hook) UnhookWindowsHookEx(hook);
    KillTimer(nullptr, next.timer);
    // A click racing with game exit, cancellation or Studio never grants consent.
    bool accepted = prompt.active();
    prompt = {};
    return accepted ? result : IDNO;
}

extern "C" int ct_desktop_update(const wchar_t* exe, const wchar_t* args, const wchar_t* folder) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE))) return 0;
    bool ok = desktop(exe, args, folder);
    CoUninitialize();
    return ok;
}
