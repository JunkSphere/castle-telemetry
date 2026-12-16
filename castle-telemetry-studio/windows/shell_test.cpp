// Native smoke test. Keep the test executable unversioned, so it can never
// match an existing managed Studio shortcut. No Studio preferences are opened.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <propsys.h>
#include <shellapi.h>
#include <initguid.h>
#include <propkey.h>
#include <cstdio>
#include <string>

extern "C" void ct_studio_taskbar(HWND, const wchar_t*, int);

struct TempIcon {
    std::wstring path;
    ~TempIcon() { if (!path.empty()) DeleteFileW(path.c_str()); }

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
        HICON icon = static_cast<HICON>(LoadImageW(nullptr, path.c_str(), IMAGE_ICON, 16, 16, LR_LOADFROMFILE));
        if (!icon) return false;
        DestroyIcon(icon);
        return true;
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
    if (!n || n >= MAX_PATH || !a.create(120) || !b.create(230)) return false;
    const std::wstring command = std::wstring(L"\"") + exe + L"\"";
    bool ok = true;
    for (const auto* icon : {&a, &b}) {
        ct_studio_taskbar(window, icon->path.c_str(), 1);
        ok &= check(store, PKEY_AppUserModel_ID, L"CastleCrashersCommunity.CastleTelemetryStudio");
        ok &= check(store, PKEY_AppUserModel_RelaunchCommand, command.c_str());
        ok &= check(store, PKEY_AppUserModel_RelaunchDisplayNameResource, L"Castle Telemetry Studio");
        ok &= check(store, PKEY_AppUserModel_RelaunchIconResource, (icon->path + L",0").c_str());
    }
    ct_studio_taskbar(window, nullptr, 0);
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
    if (ok) std::puts("Taskbar properties updated and cleared.");
    return ok ? 0 : 1;
}
