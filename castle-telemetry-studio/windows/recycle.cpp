// Individual compatibility review only. Never silently fall back to deleting
// permanently if a disk, quota or shell policy prevents use of the Recycle Bin.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <shellapi.h>
#include <wchar.h>

namespace {
bool matches(const wchar_t* path, HANDLE original) {
    HANDLE current = CreateFileW(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_DELETE,
                                 nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (current == INVALID_HANDLE_VALUE) return false;
    BY_HANDLE_FILE_INFORMATION a = {}, b = {};
    bool ok = GetFileInformationByHandle(original, &a) && GetFileInformationByHandle(current, &b)
        && !(b.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT))
        && b.nNumberOfLinks == 1 && a.dwVolumeSerialNumber == b.dwVolumeSerialNumber
        && a.nFileIndexHigh == b.nFileIndexHigh && a.nFileIndexLow == b.nFileIndexLow;
    CloseHandle(current);
    return ok;
}

// Synchronous operation. The sink outlives both the queue and its shell item.
struct RecycleOnly final : IFileOperationProgressSink {
    HANDLE reviewed;
    bool done = false;
    explicit RecycleOnly(HANDLE file) : reviewed(file) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (!IsEqualIID(iid, IID_IUnknown) && !IsEqualIID(iid, __uuidof(IFileOperationProgressSink)))
            return E_NOINTERFACE;
        *out = static_cast<IFileOperationProgressSink*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
    ULONG STDMETHODCALLTYPE Release() override { return 1; }
    HRESULT STDMETHODCALLTYPE PreDeleteItem(DWORD flags, IShellItem* item) override {
        if (!(flags & TSF_DELETE_RECYCLE_IF_POSSIBLE) || !item) return E_ABORT;
        PWSTR file = nullptr;
        if (FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &file))) return E_ABORT;
        bool ok = matches(file, reviewed);
        CoTaskMemFree(file);
        return ok ? S_OK : E_ABORT;
    }
    HRESULT STDMETHODCALLTYPE PostDeleteItem(DWORD, IShellItem*, HRESULT result, IShellItem* bin) override {
        done = SUCCEEDED(result) && bin;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE StartOperations() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE FinishOperations(HRESULT) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE UpdateProgress(UINT, UINT) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE ResetTimer() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PauseTimer() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE ResumeTimer() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE PreRenameItem(DWORD, IShellItem*, LPCWSTR) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PostRenameItem(DWORD, IShellItem*, LPCWSTR, HRESULT, IShellItem*) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PreMoveItem(DWORD, IShellItem*, IShellItem*, LPCWSTR) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PostMoveItem(DWORD, IShellItem*, IShellItem*, LPCWSTR, HRESULT, IShellItem*) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PreCopyItem(DWORD, IShellItem*, IShellItem*, LPCWSTR) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PostCopyItem(DWORD, IShellItem*, IShellItem*, LPCWSTR, HRESULT, IShellItem*) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PreNewItem(DWORD, IShellItem*, LPCWSTR) override { return E_ABORT; }
    HRESULT STDMETHODCALLTYPE PostNewItem(DWORD, IShellItem*, LPCWSTR, LPCWSTR, DWORD, HRESULT, IShellItem*) override { return E_ABORT; }
};
}

extern "C" int ct_recycle_log(const wchar_t* path, HANDLE reviewed) {
    if (!path || wcslen(path) < 4 || path[1] != L':' || path[2] != L'\\' ||
        wcspbrk(path + 2, L"*?:") || !matches(path, reviewed)) return 0;
    const wchar_t drive[] = {path[0], L':', L'\\', 0};
    if (GetDriveTypeW(drive) != DRIVE_FIXED || FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)))
        return 0;
    RecycleOnly sink(reviewed);
    IShellItem* item = nullptr;
    IFileOperation* operation = nullptr;
    BOOL aborted = TRUE;
    constexpr DWORD RecycleOnDelete = 0x00080000; // FOFX_RECYCLEONDELETE
    bool ok = SUCCEEDED(SHCreateItemFromParsingName(path, nullptr, IID_PPV_ARGS(&item)))
        && SUCCEEDED(CoCreateInstance(CLSID_FileOperation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&operation)))
        && SUCCEEDED(operation->SetOperationFlags(FOF_ALLOWUNDO | RecycleOnDelete |
            FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT))
        && SUCCEEDED(operation->DeleteItem(item, &sink))
        && SUCCEEDED(operation->PerformOperations())
        && SUCCEEDED(operation->GetAnyOperationsAborted(&aborted)) && !aborted && sink.done;
    if (operation) operation->Release();
    if (item) item->Release();
    CoUninitialize();
    return ok ? 1 : 0;
}
