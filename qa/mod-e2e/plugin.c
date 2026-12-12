/*
 * Harmless synthetic test plugin for the mod end-to-end test.
 *
 * It does nothing when loaded. Its only export writes one marker file,
 * named after the plugin, into the directory the test host passes in.
 * It reads nothing, opens no network connection and starts no process.
 * Build with -DPLUGIN_NAME="\"name\"".
 */
#include <windows.h>
#include <stdio.h>

#ifndef PLUGIN_NAME
#error "define PLUGIN_NAME"
#endif

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved)
{
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int vi_test_plugin_run(const char *state_dir)
{
    char path[MAX_PATH];
    if (snprintf(path, sizeof path, "%s\\plugin-%s.marker", state_dir, PLUGIN_NAME) >= (int)sizeof path)
        return 1;
    FILE *marker = fopen(path, "wb");
    if (!marker)
        return 1;
    fputs("loaded by the synthetic test host\n", marker);
    return fclose(marker) == 0 ? 0 : 1;
}
