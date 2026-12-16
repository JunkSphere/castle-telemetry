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

namespace {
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

extern "C" int ct_desktop_update(const wchar_t* exe, const wchar_t* args, const wchar_t* folder) {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE))) return 0;
    bool ok = desktop(exe, args, folder);
    CoUninitialize();
    return ok;
}
