// Real helper dialogs with a manual-reset event standing in for the game.
// Only the test's own thread can receive a simulated button press.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cwchar>

extern "C" int ct_update_prompt(HANDLE, HANDLE, const wchar_t*, UINT, int (*)(), HICON, HICON);

namespace {
HANDLE game, stop, studio;
constexpr UINT question = MB_YESNO | MB_DEFBUTTON2;
LONG notices;
HICON largeIcon, smallIcon;

int notifyStudio() {
    if (WaitForSingleObject(studio, 0) != WAIT_OBJECT_0) return 0;
    InterlockedIncrement(&notices);
    return 1;
}

DWORD WINAPI ask(void* style) {
    return ct_update_prompt(game, stop, L"Test update prompt", *static_cast<UINT*>(style), notifyStudio, largeIcon, smallIcon);
}

BOOL CALLBACK findDialog(HWND window, LPARAM data) {
    wchar_t type[32];
    if (IsWindowVisible(window) && GetClassNameW(window, type, 32) && !wcscmp(type, L"#32770")) {
        *reinterpret_cast<HWND*>(data) = window;
        return FALSE;
    }
    return TRUE;
}

bool hasIcon(HWND dialog, WPARAM size, HICON expected) {
    DWORD_PTR icon = 0;
    return SendMessageTimeoutW(dialog, WM_GETICON, size, 0, SMTO_ABORTIFHUNG, 1000, &icon)
        && icon == reinterpret_cast<DWORD_PTR>(expected);
}

bool exercise(UINT style, HANDLE signal, int expected, bool late = false) {
    ResetEvent(game);
    ResetEvent(stop);
    ResetEvent(studio);
    InterlockedExchange(&notices, 0);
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
        auto shown = GetTickCount64();
        while (largeIcon && (!hasIcon(dialog, ICON_BIG, largeIcon) || !hasIcon(dialog, ICON_SMALL, smallIcon))) {
            if (GetTickCount64() - shown > 1500) return false;
            Sleep(10);
        }
        if (style == question) {
            DWORD_PTR button = 0;
            if (!SendMessageTimeoutW(dialog, DM_GETDEFID, 0, 0, SMTO_ABORTIFHUNG, 1000, &button)
                || HIWORD(button) != DC_HASDEFID || LOWORD(button) != IDNO) return false;
        }
        if (signal) SetEvent(signal);
        else PostMessageW(dialog, WM_COMMAND, expected, reinterpret_cast<LPARAM>(GetDlgItem(dialog, expected)));
    }
    DWORD result = 0;
    bool ok = WaitForSingleObject(thread, 3000) == WAIT_OBJECT_0 &&
              GetExitCodeThread(thread, &result) && result == DWORD(expected);
    CloseHandle(thread);
    return ok && notices == (signal == studio ? 1 : 0);
}
}

int main() {
    game = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    stop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    studio = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    if (!game || !stop || !studio) return 1;
    if (!exercise(question, game, IDNO, true)) return 2;
    if (!exercise(question, game, IDNO)) return 3;
    // The first visible prompt had no custom icon. Check both sizes on
    // every subsequent dialog, including the informational variant.
    largeIcon = LoadIconW(nullptr, MAKEINTRESOURCEW(32513));
    smallIcon = LoadIconW(nullptr, MAKEINTRESOURCEW(32515));
    if (!largeIcon || !smallIcon || largeIcon == smallIcon) return 12;
    if (!exercise(MB_OK, game, IDNO)) return 4;
    if (!exercise(question, stop, IDNO)) return 5;
    if (!exercise(question, nullptr, IDNO)) return 6;
    if (!exercise(question, nullptr, IDYES)) return 7;
    // A running Studio gets the notice instead of either standalone dialog.
    if (!exercise(question, studio, IDNO, true)) return 8;
    if (!exercise(MB_OK, studio, IDNO, true)) return 9;
    // Starting Studio while either dialog is visible must also cancel it.
    if (!exercise(question, studio, IDNO)) return 10;
    if (!exercise(MB_OK, studio, IDNO)) return 11;
    CloseHandle(studio);
    CloseHandle(game);
    CloseHandle(stop);
    return 0;
}
