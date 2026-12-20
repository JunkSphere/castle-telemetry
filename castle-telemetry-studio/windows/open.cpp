// Explorer launches the registered application once for each file. A hidden,
// message-only window belongs to the same thread as Studio's event loop.
// The Rust receiver copies the path and schedules UI work after dispatch.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <wchar.h>

namespace {
constexpr ULONG_PTR OpenRecording = 0x43544f50;
constexpr wchar_t Channel[] = L"CastleTelemetryStudio.OpenRecording.1";
using Receiver = int (*)(const wchar_t*, unsigned);
Receiver receive = nullptr;
HWND endpoint = nullptr;

bool same_app(HWND window) {
    DWORD pid = 0;
    if (!GetWindowThreadProcessId(window, &pid) || !pid) return false;
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return false;
    WCHAR self[32768], other[32768];
    DWORD n = 32768;
    DWORD len = GetModuleFileNameW(nullptr, self, 32768);
    bool match = len && len < 32768 && QueryFullProcessImageNameW(process, 0, other, &n)
        && CompareStringOrdinal(self, len, other, n, TRUE) == CSTR_EQUAL;
    CloseHandle(process);
    return match;
}

LRESULT CALLBACK dispatch(HWND window, UINT message, WPARAM from, LPARAM value) {
    if (message != WM_COPYDATA) return DefWindowProcW(window, message, from, value);
    auto data = reinterpret_cast<const COPYDATASTRUCT*>(value);
    if (!receive || !data || data->dwData != OpenRecording || !data->lpData
        || !data->cbData || data->cbData > 65534 || data->cbData % sizeof(wchar_t)
        || !same_app(reinterpret_cast<HWND>(from))) return FALSE;
    return receive(static_cast<const wchar_t*>(data->lpData), data->cbData / sizeof(wchar_t));
}
}

extern "C" int ct_studio_route(const wchar_t* path, unsigned length, Receiver callback) {
    WNDCLASSW type{};
    type.hInstance = GetModuleHandleW(nullptr);
    type.lpfnWndProc = dispatch;
    type.lpszClassName = Channel;
    if (!RegisterClassW(&type)) return 0;
    // Serialize election when Explorer starts several instances simultaneously.
    HANDLE lock = CreateMutexW(nullptr, FALSE, L"Local\\CastleTelemetryStudio.Opening.1");
    if (!lock) return 0;
    DWORD acquired = WaitForSingleObject(lock, 3000);
    if (acquired != WAIT_OBJECT_0 && acquired != WAIT_ABANDONED) {
        CloseHandle(lock);
        return 0;
    }
    HWND peer = nullptr;
    while ((peer = FindWindowExW(HWND_MESSAGE, peer, Channel, nullptr)) && !same_app(peer)) {}
    receive = callback;
    endpoint = CreateWindowExW(0, Channel, nullptr, 0, 0, 0, 0, 0, HWND_MESSAGE,
                               nullptr, type.hInstance, nullptr);
    ReleaseMutex(lock);
    CloseHandle(lock);
    if (!endpoint || !peer || !length || length > 32767) return 0;
    DWORD pid = 0;
    if (GetWindowThreadProcessId(peer, &pid)) AllowSetForegroundWindow(pid);
    COPYDATASTRUCT data{OpenRecording, DWORD(length * sizeof(wchar_t)), const_cast<wchar_t*>(path)};
    DWORD_PTR accepted = 0;
    return SendMessageTimeoutW(peer, WM_COPYDATA, reinterpret_cast<WPARAM>(endpoint),
        reinterpret_cast<LPARAM>(&data), SMTO_ABORTIFHUNG | SMTO_BLOCK, 5000, &accepted)
        && accepted == TRUE;
}

extern "C" void ct_studio_end_route() {
    receive = nullptr;
    if (endpoint) DestroyWindow(endpoint);
    endpoint = nullptr;
}
