// Real helper dialogs with a manual-reset event standing in for the game.
// Only the test's own thread can receive a simulated button press.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cwchar>

extern "C" int ct_update_prompt(HANDLE, HANDLE, const wchar_t*, UINT);

namespace {
HANDLE game, stop;
constexpr UINT question = MB_YESNO | MB_DEFBUTTON2 | MB_SETFOREGROUND;

DWORD WINAPI ask(void* style) {
    return ct_update_prompt(game, stop, L"Test update prompt", *static_cast<UINT*>(style));
}

BOOL CALLBACK findDialog(HWND window, LPARAM data) {
    wchar_t type[32];
    if (IsWindowVisible(window) && GetClassNameW(window, type, 32) && !wcscmp(type, L"#32770")) {
        *reinterpret_cast<HWND*>(data) = window;
        return FALSE;
    }
    return TRUE;
}

bool exercise(UINT style, HANDLE signal, int expected, bool late = false) {
    ResetEvent(game);
    ResetEvent(stop);
    if (late && !SetEvent(signal)) return false;
    DWORD id = 0;
    HANDLE thread = CreateThread(nullptr, 0, ask, &style, 0, &id);
    if (!thread) return false;
    HWND dialog = nullptr;
    auto start = GetTickCount64();
    while (!dialog && GetTickCount64() - start < 5000 && WaitForSingleObject(thread, 10) == WAIT_TIMEOUT)
        EnumThreadWindows(id, findDialog, reinterpret_cast<LPARAM>(&dialog));
    if (late) {
        if (dialog) return false;
    } else {
        if (!dialog) return false;
        if (signal) SetEvent(signal);
        else PostMessageW(dialog, WM_COMMAND, expected, reinterpret_cast<LPARAM>(GetDlgItem(dialog, expected)));
    }
    DWORD result = 0;
    bool ok = WaitForSingleObject(thread, 3000) == WAIT_OBJECT_0 &&
              GetExitCodeThread(thread, &result) && result == DWORD(expected);
    CloseHandle(thread);
    return ok;
}
}

int main() {
    game = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    stop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    if (!game || !stop) return 1;
    if (!exercise(question, game, IDNO, true)) return 2;
    if (!exercise(question, game, IDNO)) return 3;
    if (!exercise(MB_OK, game, IDNO)) return 4;
    if (!exercise(question, stop, IDNO)) return 5;
    if (!exercise(question, nullptr, IDNO)) return 6;
    if (!exercise(question, nullptr, IDYES)) return 7;
    CloseHandle(game);
    CloseHandle(stop);
    return 0;
}
