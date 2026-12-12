/*
 * Harmless test plugin for real-runtime mod acceptance (M07).
 *
 * When the runtime's mod loader loads it, it appends one line to
 * %TEMP%\vi-test-plugin.log: the process ID and the path it was loaded
 * from. It reads nothing, hooks nothing, starts no thread and exports
 * nothing. In a modded session %TEMP% lies in the isolated modded Wine
 * prefix, so the line shows that the plugin ran, from which deployment, and
 * that it wrote only modded state. A vanilla session must never produce it.
 *
 * Build (MinGW-w64, x64; imports only KERNEL32, no C runtime):
 *   x86_64-w64-mingw32-gcc -shared -O2 -s -nostdlib -Wl,--entry,DllMain \
 *     -o vi-test-plugin.dll real-plugin.c -lkernel32
 *
 * The binary is built for each acceptance run and never committed.
 */
#include <windows.h>

/* Appends the decimal digits of value to out; returns how many. */
static int decimal(char *out, DWORD value)
{
    char digits[10];
    int count = 0;
    int i;

    do {
        digits[count++] = (char)('0' + value % 10);
        value /= 10;
    } while (value != 0);
    for (i = 0; i < count; i++)
        out[i] = digits[count - 1 - i];
    return count;
}

static void record(HMODULE self)
{
    wchar_t temp[MAX_PATH];
    wchar_t log[MAX_PATH + 32];
    wchar_t module[MAX_PATH];
    char line[3 * MAX_PATH + 64];
    DWORD written;
    int length;
    int converted;
    HANDLE file;

    if (GetTempPathW(MAX_PATH, temp) == 0)
        return;
    if (lstrlenW(temp) + 20 >= MAX_PATH)
        return;
    lstrcpyW(log, temp);
    lstrcatW(log, L"vi-test-plugin.log");
    if (GetModuleFileNameW(self, module, MAX_PATH) == 0)
        lstrcpyW(module, L"?");

    lstrcpyA(line, "vi-test-plugin pid=");
    length = lstrlenA(line);
    length += decimal(line + length, GetCurrentProcessId());
    lstrcpyA(line + length, " path=");
    length += 6;
    converted = WideCharToMultiByte(CP_UTF8, 0, module, -1, line + length,
                                    (int)sizeof(line) - length - 2, NULL, NULL);
    if (converted > 1)
        length += converted - 1;
    else
        line[length++] = '?';
    line[length++] = '\r';
    line[length++] = '\n';

    file = CreateFileW(log, FILE_APPEND_DATA, FILE_SHARE_READ, NULL, OPEN_ALWAYS,
                       FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE)
        return;
    WriteFile(file, line, (DWORD)length, &written, NULL);
    CloseHandle(file);
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(instance);
        record(instance);
    }
    return TRUE;
}
