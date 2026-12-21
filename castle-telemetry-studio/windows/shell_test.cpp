// Build shortcut.cpp with CT_SHELL_TEST so every operation uses a private
// Programs folder. The test-only symbol below prevents linking without it.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <shobjidl.h>
#include <shlguid.h>
#include <propsys.h>
#include <shellapi.h>
#include <initguid.h>
#include <propkey.h>
#include <cstdio>
#include <string>

void ct_studio_test_paths(const wchar_t*, const wchar_t*);
extern "C" int ct_studio_taskbar(HWND, const wchar_t*, int);
extern "C" int ct_studio_shortcut(const wchar_t*, int, const wchar_t*);
enum Action { Query, Install };

// 006. Count notifications after the group has its new resource. The
// window, icon handles and files all belong to this process for the test.
static WNDPROC original_proc = nullptr;
static int icon_messages = 0;
LRESULT CALLBACK observe(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
    if (message == WM_SETICON && w == ICON_BIG) ++icon_messages;
    return CallWindowProcW(original_proc, hwnd, message, w, l);
}

struct TempIcon {
    std::wstring path;
    HICON handle = nullptr;
    ~TempIcon() {
        if (handle) DestroyIcon(handle);
        if (!path.empty()) DeleteFileW(path.c_str());
    }

    bool create(BYTE red) {
        wchar_t dir[MAX_PATH] = {}, file[MAX_PATH] = {};
        DWORD n = GetTempPathW(MAX_PATH, dir);
        if (!n || n >= MAX_PATH || !GetTempFileNameW(dir, L"cts", 0, file)) return false;
        path = std::wstring(file) + L".ico";
        if (!MoveFileW(file, path.c_str())) {
            DeleteFileW(file);
            path.clear();
            return false;
        }
        n = GetLongPathNameW(path.c_str(), file, MAX_PATH);
        if (!n || n >= MAX_PATH) return false;
        path = file;
        // Single 16px 32-bit icon with a BITMAPINFOHEADER and an empty AND mask.
        BYTE data[22 + 40 + 16 * 64 + 16 * 4] = {
            0,0, 1,0, 1,0, 16,16,0,0, 1,0, 32,0, 104,4,0,0, 22,0,0,0,
            40,0,0,0, 16,0,0,0, 32,0,0,0, 1,0, 32,0
        };
        for (int p = 62; p < 62 + 16 * 64; p += 4) {
            data[p+2] = red;
            data[p+3] = 255;
        }
        HANDLE f = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, TRUNCATE_EXISTING, 0, nullptr);
        if (f == INVALID_HANDLE_VALUE) return false;
        DWORD written = 0;
        BOOL ok = WriteFile(f, data, sizeof data, &written, nullptr);
        CloseHandle(f);
        if (!ok || written != sizeof data) return false;
        handle = static_cast<HICON>(LoadImageW(nullptr, path.c_str(), IMAGE_ICON, 16, 16, LR_LOADFROMFILE));
        return handle != nullptr;
    }
};

struct TempPrograms {
    std::wstring dir, exe, link;
    ~TempPrograms() {
        ct_studio_test_paths(nullptr, nullptr);
        if (!link.empty()) DeleteFileW(link.c_str());
        if (!exe.empty()) DeleteFileW(exe.c_str());
        if (!dir.empty()) RemoveDirectoryW(dir.c_str());
    }
    bool create(const wchar_t* source) {
        wchar_t temp[MAX_PATH], path[MAX_PATH];
        DWORD n = GetTempPathW(MAX_PATH, temp);
        if (!n || n >= MAX_PATH || !GetTempFileNameW(temp, L"cts", 0, path) ||
            !DeleteFileW(path) || !CreateDirectoryW(path, nullptr)) return false;
        dir = path;
        n = GetLongPathNameW(path, temp, MAX_PATH);
        if (!n || n >= MAX_PATH) return false;
        dir = temp;
        exe = dir + L"\\castle-telemetry-studio.exe";
        link = dir + L"\\Castle Telemetry Studio.lnk";
        if (!CopyFileW(source, exe.c_str(), TRUE)) return false;
        ct_studio_test_paths(dir.c_str(), exe.c_str());
        return true;
    }

    // Open a fresh COM instance for each check. Read the persisted target
    // and resource directly without invoking the shell's target resolver.
    bool verify(const TempIcon& icon, bool makePersonal = false) const {
        IShellLinkW* shell = nullptr;
        IPersistFile* file = nullptr;
        wchar_t target[MAX_PATH] = {}, resource[MAX_PATH] = {};
        int index = -1;
        bool ok = SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER,
                                             IID_PPV_ARGS(&shell))) &&
            SUCCEEDED(shell->QueryInterface(IID_PPV_ARGS(&file))) &&
            SUCCEEDED(file->Load(link.c_str(), STGM_READ)) &&
            shell->GetPath(target, MAX_PATH, nullptr, SLGP_RAWPATH) == S_OK &&
            !_wcsicmp(target, exe.c_str()) &&
            shell->GetIconLocation(resource, MAX_PATH, &index) == S_OK &&
            !index && !_wcsicmp(resource, icon.path.c_str());
        if (ok && makePersonal)
            ok = SUCCEEDED(shell->SetDescription(L"My own shortcut")) &&
                 SUCCEEDED(file->Save(link.c_str(), TRUE));
        if (file) file->Release();
        if (shell) shell->Release();
        if (!ok) std::fprintf(stderr, "Unexpected shortcut target, icon or index (%d)\n", index);
        return ok;
    }
};

bool check(IPropertyStore* store, REFPROPERTYKEY key, const wchar_t* expected) {
    PROPVARIANT value = {};
    HRESULT hr = store->GetValue(key, &value);
    bool ok = SUCCEEDED(hr) && (expected
        ? value.vt == VT_LPWSTR && value.pwszVal && !wcscmp(value.pwszVal, expected)
        : value.vt == VT_EMPTY);
    if (!ok) std::fprintf(stderr, "Property %lu failed (HRESULT %lx, type %u)\n",
                         key.pid, static_cast<unsigned long>(hr), unsigned(value.vt));
    PropVariantClear(&value);
    return ok;
}

bool exercise(HWND window, IPropertyStore* store) {
    wchar_t exe[MAX_PATH] = {};
    DWORD n = GetModuleFileNameW(nullptr, exe, MAX_PATH);
    TempIcon a, b;
    TempPrograms programs;
    if (!n || n >= MAX_PATH || !a.create(120) || !b.create(230) || !programs.create(exe)) return false;
    const wchar_t* target = programs.exe.c_str();
    if (!ct_studio_taskbar(window, a.path.c_str(), 1) ||
        ct_studio_shortcut(target, Query, nullptr) != 0 ||
        ct_studio_shortcut(target, Install, a.path.c_str()) != 1 || !programs.verify(a)) return false;
    // Deny replacement once. Rust must receive a failure and the old link
    // must still point to A when it retries.
    HANDLE lock = CreateFileW(programs.link.c_str(), GENERIC_READ, FILE_SHARE_READ,
                              nullptr, OPEN_EXISTING, 0, nullptr);
    if (lock == INVALID_HANDLE_VALUE) return false;
    int busy = ct_studio_taskbar(window, b.path.c_str(), 1);
    CloseHandle(lock);
    if (busy || !programs.verify(a)) return false;
    const std::wstring command = std::wstring(L"\"") + exe + L"\"";
    bool ok = true;
    original_proc = reinterpret_cast<WNDPROC>(SetWindowLongPtrW(window, GWLP_WNDPROC,
        reinterpret_cast<LONG_PTR>(observe)));
    if (!original_proc) return false;
    for (const auto* icon : {&a, &b, &a}) {
        SendMessageW(window, WM_SETICON, ICON_BIG, reinterpret_cast<LPARAM>(icon->handle));
        icon_messages = 0;
        ok &= ct_studio_taskbar(window, icon->path.c_str(), 1) == 1;
        ok &= programs.verify(*icon);
        ok &= icon_messages > 0;
        ok &= SendMessageW(window, WM_GETICON, ICON_BIG, 0) == reinterpret_cast<LRESULT>(icon->handle);
        ok &= check(store, PKEY_AppUserModel_ID, L"CastleCrashersCommunity.CastleTelemetryStudio");
        ok &= check(store, PKEY_AppUserModel_RelaunchCommand, command.c_str());
        ok &= check(store, PKEY_AppUserModel_RelaunchDisplayNameResource, L"Castle Telemetry Studio");
        ok &= check(store, PKEY_AppUserModel_RelaunchIconResource, (icon->path + L",0").c_str());
    }
    // A different installation and a user-authored shortcut are off limits.
    const std::wstring other = programs.dir + L"\\castle-telemetry-studio-v1.2.3.exe";
    ct_studio_test_paths(programs.dir.c_str(), other.c_str());
    ok &= ct_studio_taskbar(window, b.path.c_str(), 1) == 1;
    ok &= programs.verify(a, true);
    ct_studio_test_paths(programs.dir.c_str(), target);
    ok &= ct_studio_taskbar(window, b.path.c_str(), 1) == 1;
    ok &= ct_studio_shortcut(target, Install, b.path.c_str()) < 0;
    ok &= programs.verify(a);
    ct_studio_taskbar(window, nullptr, 0);
    SetWindowLongPtrW(window, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(original_proc));
    SendMessageW(window, WM_SETICON, ICON_BIG, 0);
    ok &= check(store, PKEY_AppUserModel_ID, nullptr);
    ok &= check(store, PKEY_AppUserModel_RelaunchCommand, nullptr);
    ok &= check(store, PKEY_AppUserModel_RelaunchDisplayNameResource, nullptr);
    ok &= check(store, PKEY_AppUserModel_RelaunchIconResource, nullptr);
    return ok;
}

int main() {
    if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED))) return 1;
    HWND window = CreateWindowExW(0, L"STATIC", L"Studio shell test", WS_OVERLAPPEDWINDOW,
                                  0, 0, 100, 100, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    IPropertyStore* store = nullptr;
    bool ok = window && SUCCEEDED(SHGetPropertyStoreForWindow(window, IID_PPV_ARGS(&store)))
              && exercise(window, store);
    if (store) store->Release();
    if (window) DestroyWindow(window);
    CoUninitialize();
    if (ok) std::puts("Taskbar and managed shortcut changes, retries and ownership verified.");
    return ok ? 0 : 1;
}
