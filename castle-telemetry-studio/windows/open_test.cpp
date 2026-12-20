// Issue 004. Two processes, one GUI thread, real UTF-16 WM_COPYDATA delivery.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cwchar>
extern "C" int ct_studio_route(const wchar_t*, unsigned, int (*)(const wchar_t*, unsigned));
extern "C" void ct_studio_end_route();
constexpr wchar_t path[] = L"C:\\My recordings\\test-\u03a9.cctdemo";
int received = 0;
static int accept_path(const wchar_t* p, unsigned n) {
    if (n != wcslen(path) || wmemcmp(path, p, n)) return 0;
    ++received;
    return 1;
}
int main(int argc, char**) {
    if (argc > 1) {
        bool ok = ct_studio_route(path, unsigned(wcslen(path)), accept_path);
        ct_studio_end_route();
        return ok ? 0 : 1;
    }
    if (ct_studio_route(nullptr, 0, accept_path)) return 2;
    wchar_t exe[32768], args[] = L"open-test.exe child";
    PROCESS_INFORMATION child{};
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    if (!GetModuleFileNameW(nullptr, exe, 32768) || !CreateProcessW(
            exe, args, nullptr, nullptr, FALSE, 0, nullptr, nullptr, &startup, &child)) return 3;
    CloseHandle(child.hThread);
    auto start = GetTickCount64();
    while (GetTickCount64() - start < 10000) {
        auto event = MsgWaitForMultipleObjects(1, &child.hProcess, FALSE, 100, QS_ALLINPUT);
        if (event == WAIT_OBJECT_0) break;
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    }
    DWORD code = 1;
    GetExitCodeProcess(child.hProcess, &code);
    CloseHandle(child.hProcess);
    ct_studio_end_route();
    return !code && received == 1 ? 0 : 4;
}
