// The one optional, per-user Start menu entry. Never resolve or execute an
// existing link. The target of a managed link can be an old, removed version.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <shlguid.h>
#include <propsys.h>
#include <shellapi.h>
#include <knownfolders.h>
#include <wchar.h>

namespace {
constexpr wchar_t Name[] = L"\\Castle Telemetry Studio.lnk";
constexpr wchar_t Marker[] = L"Open Castle Telemetry Studio (managed by Castle Telemetry)";
enum Action { Query, Install, Remove, Refresh, RemoveInstalled, MigrateDefault, RefreshIcon };
constexpr int Unmanaged = -2;

constexpr wchar_t AppID[] = L"CastleCrashersCommunity.CastleTelemetryStudio";
// System.AppUserModel property IDs. Use the same explicit ID for the window
// and the shortcut even when a new Studio executable has a different name.
enum AppProperty : DWORD { Command = 2, Icon = 3, DisplayName = 4, ID = 5 };
bool property(IPropertyStore* store, AppProperty id, const wchar_t* text) {
    const PROPERTYKEY key = {
        {0x9f4c2855, 0x9f79, 0x4b39, {0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3}}, id
    };
    PROPVARIANT value = {};
    if (text) {
        value.vt = VT_LPWSTR;
        value.pwszVal = const_cast<wchar_t*>(text);
    }
    return SUCCEEDED(store->SetValue(key, value));
}

struct Link {
    IShellLinkW* shell = nullptr;
    IPersistFile* file = nullptr;
    ~Link() {
        if (file) file->Release();
        if (shell) shell->Release();
    }
    bool create() {
        return SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER,
                                          IID_IShellLinkW, reinterpret_cast<void**>(&shell))) &&
               SUCCEEDED(shell->QueryInterface(IID_IPersistFile, reinterpret_cast<void**>(&file)));
    }
};

// Installed copies keep their path on update. Portable and legacy copies
// must still supply the complete versioned name.
bool studio_name(const wchar_t* p) {
    if (!_wcsicmp(p, L"castle-telemetry-studio.exe")) return true;
    constexpr wchar_t Prefix[] = L"castle-telemetry-studio-v";
    if (_wcsnicmp(p, Prefix, ARRAYSIZE(Prefix) - 1)) return false;
    p += ARRAYSIZE(Prefix) - 1;
    for (int i = 0; i < 3; ++i) {
        const wchar_t* start = p;
        while (*p >= L'0' && *p <= L'9') ++p;
        if (p == start || (p - start > 1 && *start == L'0')) return false;
        if (i < 2 && *p++ != L'.') return false;
    }
    return !_wcsicmp(p, L".exe");
}

// Preserve the directory when refreshing, even if other installs exist.
bool studio(const wchar_t* path, wchar_t* folder) {
    if (!path || !*path || path[1] != L':' || path[2] != L'\\' ||
        wcslen(path) >= MAX_PATH || wcschr(path, L'/')) return false;
    const wchar_t* slash = wcsrchr(path, L'\\');
    if (!studio_name(slash + 1)) return false;
    size_t length = slash - path;
    if (length == 2) ++length; // Keep the slash in a drive root.
    wmemcpy(folder, path, length);
    folder[length] = 0;
    return true;
}

int inspect(const wchar_t* path, wchar_t* old, wchar_t* folder,
            const wchar_t* icon = nullptr, bool* matches = nullptr) {
    DWORD flags = GetFileAttributesW(path);
    if (flags == INVALID_FILE_ATTRIBUTES)
        return GetLastError() == ERROR_FILE_NOT_FOUND ? 0 : -1;
    if (flags & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) return Unmanaged;
    Link link;
    wchar_t description[MAX_PATH] = {}, args[MAX_PATH] = {};
    if (!link.create() || FAILED(link.file->Load(path, STGM_READ | STGM_SHARE_DENY_WRITE))) return -1;
    if (link.shell->GetDescription(description, MAX_PATH) != S_OK || wcscmp(description, Marker) ||
        FAILED(link.shell->GetArguments(args, MAX_PATH)) || args[0] ||
        link.shell->GetPath(old, MAX_PATH, nullptr, SLGP_RAWPATH) != S_OK ||
        wcslen(old) == MAX_PATH - 1 || !studio(old, folder)) return Unmanaged;
    if (matches && icon) {
        wchar_t existing[MAX_PATH] = {};
        int index = 0;
        *matches = link.shell->GetIconLocation(existing, MAX_PATH, &index) == S_OK &&
                   !index && !_wcsicmp(existing, icon);
    }
    return 1;
}

// The shell can expand DOS aliases (e.g. RUNNER~1) when it saves a link.
// Only expand paths supplied by Studio, never those read from a shortcut.
const wchar_t* shell_path(const wchar_t* path, wchar_t (&expanded)[MAX_PATH]) {
    if (path && !wcsncmp(path, L"\\\\?\\", 4)) path += 4;
    if (path && wcschr(path, L'~')) {
        const DWORD n = GetLongPathNameW(path, expanded, ARRAYSIZE(expanded));
        if (n && n < ARRAYSIZE(expanded)) return expanded;
    }
    return path;
}

void notify_link(const wchar_t* programs, const wchar_t* path, LONG event) {
    SHChangeNotify(event, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, path, nullptr);
    SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, programs, nullptr);
}

bool regular_file(const wchar_t* path) {
    const DWORD flags = GetFileAttributesW(path);
    return flags != INVALID_FILE_ATTRIBUTES && !(flags & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT));
}

int manage(const wchar_t* programs, const wchar_t* target, int action, const wchar_t* icon) {
    wchar_t path[MAX_PATH], old[MAX_PATH] = {}, owner[MAX_PATH] = {};
    if (wcslen(programs) + ARRAYSIZE(Name) > MAX_PATH) return -1;
    lstrcpyW(path, programs);
    lstrcatW(path, Name);
    bool currentIcon = false;
    wchar_t expandedIcon[MAX_PATH], expandedTarget[MAX_PATH];
    icon = shell_path(icon, expandedIcon);
    int state = inspect(path, old, owner, icon, &currentIcon);
    if (action == RemoveInstalled && state != 1) return 0;
    if (state == Unmanaged) return action == RefreshIcon || action == Refresh || action == MigrateDefault ? 0 : -1;
    if (state < 0 || action == Query || (!state && action != Install)) return state;
    target = shell_path(target, expandedTarget);
    if (action == RemoveInstalled && (!target || _wcsicmp(target, old))) return 0;
    if (action == Remove || action == RemoveInstalled) {
        if (!DeleteFileW(path)) return -1;
        notify_link(programs, path, SHCNE_DELETE);
        return 0;
    }
    // A theme change can refresh only this executable's managed entry.
    if (action == RefreshIcon && (!target || _wcsicmp(old, target))) return 0;
    wchar_t folder[MAX_PATH] = {};
    if (!studio(target, folder)) return -1;
    if (action == Refresh && CompareStringOrdinal(owner, -1, folder, -1, TRUE) != CSTR_EQUAL) return 0;
    if (action == MigrateDefault) {
        // Retarget only a managed link to this user's previous full default.
        wchar_t previous[MAX_PATH], current[MAX_PATH];
        DWORD n = ExpandEnvironmentStringsW(L"%LOCALAPPDATA%\\Programs\\Castle Telemetry Studio", previous, MAX_PATH);
        if (!n || n > MAX_PATH || _wcsicmp(owner, previous)) return 0;
        n = ExpandEnvironmentStringsW(L"%LOCALAPPDATA%\\Programs\\Castle-Telemetry-Studio", current, MAX_PATH);
        if (!n || n > MAX_PATH || _wcsicmp(folder, current)) return 0;
    }
    if (!regular_file(target) || (icon && (wcslen(icon) >= MAX_PATH || !regular_file(icon)))) return -1;
    if (state && !_wcsicmp(old, target) && (!icon || currentIcon)) {
        if (action == RefreshIcon)
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, path, nullptr);
        return 1;
    }

    const wchar_t* resource = icon ? icon : target;
    Link link;
    if (!link.create() || FAILED(link.shell->SetPath(target)) ||
        FAILED(link.shell->SetWorkingDirectory(folder)) ||
        FAILED(link.shell->SetIconLocation(resource, 0)) ||
        FAILED(link.shell->SetDescription(Marker))) return -1;
    IPropertyStore* store = nullptr;
    if (SUCCEEDED(link.shell->QueryInterface(IID_PPV_ARGS(&store)))) {
        if (property(store, ID, AppID)) store->Commit();
        store->Release();
    }
    // Save first. A failed save cannot truncate the user's previous link.
    wchar_t reservation[MAX_PATH], tmp[MAX_PATH];
    if (!GetTempFileNameW(programs, L"ctS", 0, reservation)) return -1;
    lstrcpyW(tmp, reservation);
    // Keep the .lnk extension for IPersistFile even during the staged save.
    if (wcslen(tmp) + 5 > MAX_PATH || !MoveFileW(reservation, lstrcatW(tmp, L".lnk"))) {
        DeleteFileW(reservation);
        return -1;
    }
    wchar_t check[MAX_PATH] = {}, checkFolder[MAX_PATH] = {};
    bool savedIcon = false;
    bool saved = SUCCEEDED(link.file->Save(tmp, FALSE)) &&
        inspect(tmp, check, checkFolder, resource, &savedIcon) == 1 &&
        savedIcon && !_wcsicmp(target, check);
    // A new shortcut is never allowed to replace anything. For retargeting,
    // repeat ownership and target checks after the shell has finished saving.
    if (!saved || (state && (inspect(path, check, checkFolder) != 1 || _wcsicmp(old, check))) ||
        !MoveFileExW(tmp, path, state ? MOVEFILE_REPLACE_EXISTING : 0)) {
        DeleteFileW(tmp);
        return -1;
    }
    notify_link(programs, path, state ? SHCNE_UPDATEITEM : SHCNE_CREATE);
    return 1;
}
} // namespace

#ifdef CT_SHELL_TEST
static const wchar_t *testPrograms, *testExe;
void ct_studio_test_paths(const wchar_t* programs, const wchar_t* exe) {
    testPrograms = programs;
    testExe = exe;
}
#endif

static int in_programs(const wchar_t* target, int action, const wchar_t* icon) {
#ifdef CT_SHELL_TEST
    return testPrograms ? manage(testPrograms, action == RefreshIcon ? testExe : target, action, icon) : -1;
#else
    PWSTR programs = nullptr;
    int result = -1;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_Programs, KF_FLAG_DEFAULT, nullptr, &programs)))
        result = manage(programs, target, action, icon);
    CoTaskMemFree(programs);
    return result;
#endif
}

extern "C" int ct_studio_shortcut(const wchar_t* target, int action, const wchar_t* icon) {
    if (action < Query || action > MigrateDefault) return -1;
    HRESULT init = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE) return -1;
    int result = in_programs(target, action, icon);
    if (SUCCEEDED(init)) CoUninitialize();
    return result;
}

// 006/012. Explorer can show the taskbar group's relaunch resource instead
// of the window icon. A null icon clears the properties on exit. Notify the
// association cache only after an actual change to Studio's own ProgIDs.
// Return zero on a refresh failure so Studio can retry a busy shortcut.
extern "C" int ct_studio_taskbar(HWND hwnd, const wchar_t* icon, int flags) {
    const bool changed = (flags & 1) != 0;
    if (flags & 2)
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSHNOWAIT, nullptr, nullptr);
    wchar_t exe[MAX_PATH] = {}, command[MAX_PATH + 3] = {}, resource[MAX_PATH + 3] = {};
    if (icon) {
        DWORD n = GetModuleFileNameW(nullptr, exe, MAX_PATH);
        if (!n || n >= MAX_PATH || wcslen(icon) >= MAX_PATH) return 0;
        lstrcpyW(command, L"\"");
        lstrcatW(command, exe);
        lstrcatW(command, L"\"");
        lstrcpyW(resource, icon);
        lstrcatW(resource, L",0");
    }
    HRESULT init = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE) return 0;
    bool refreshed = true;
    if (icon) {
        if (changed)
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, icon, nullptr);
        refreshed = in_programs(exe, RefreshIcon, icon) >= 0;
    }
    IPropertyStore* store = nullptr;
    if (SUCCEEDED(SHGetPropertyStoreForWindow(hwnd, IID_PPV_ARGS(&store)))) {
        // Set the ID last as it tells the taskbar to refresh this group.
        if (!icon || !property(store, Command, command) ||
            !property(store, DisplayName, L"Castle Telemetry Studio") ||
            !property(store, Icon, resource) || !property(store, ID, AppID)) {
            constexpr AppProperty keys[] = {ID, Icon, DisplayName, Command};
            for (auto id : keys) property(store, id, nullptr);
        }
        store->Release();
    }
    // winit sets the large icon while the picker moves. Re-announce its
    // existing handle *after* updating the group resource, without taking
    // ownership, changing grouping, or removing the window from the taskbar.
    if (icon && changed) {
        LRESULT large = SendMessageW(hwnd, WM_GETICON, ICON_BIG, 0);
        if (large) SendMessageW(hwnd, WM_SETICON, ICON_BIG, large);
    }
    if (SUCCEEDED(init)) CoUninitialize();
    return refreshed;
}
