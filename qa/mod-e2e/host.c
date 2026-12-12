/*
 * Independent synthetic test host for the mod end-to-end test.
 *
 * It imitates how the CNF runtime treats its mods folder: plugins are the
 * top-level *.dll and *.asi files, loaded in byte order of the file name.
 * It is not the game and contains none of it.
 *
 *   host.exe <mods dir> <save dir>
 *
 * The host appends one line to <save dir>\host.sav, loads each plugin, calls
 * its vi_test_plugin_run(<save dir>) export and writes the load order to
 * <save dir>\session.log. A missing mods folder means no plugins.
 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef int (*plugin_run)(const char *);

static int by_bytes(const void *a, const void *b)
{
    return strcmp(*(char *const *)a, *(char *const *)b);
}

static int is_plugin(const char *name)
{
    const char *dot = strrchr(name, '.');
    return dot && (_stricmp(dot, ".dll") == 0 || _stricmp(dot, ".asi") == 0);
}

int main(int argc, char **argv)
{
    if (argc != 3) {
        fprintf(stderr, "usage: host.exe <mods dir> <save dir>\n");
        return 2;
    }
    const char *mods = argv[1];
    const char *saves = argv[2];
    char path[MAX_PATH];

    snprintf(path, sizeof path, "%s\\host.sav", saves);
    FILE *save = fopen(path, "ab");
    if (!save)
        return 3;
    fputs("session\n", save);
    fclose(save);

    char *names[64];
    int count = 0;
    WIN32_FIND_DATAA entry;
    snprintf(path, sizeof path, "%s\\*", mods);
    HANDLE find = FindFirstFileA(path, &entry);
    if (find != INVALID_HANDLE_VALUE) {
        do {
            if (!(entry.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && is_plugin(entry.cFileName) && count < 64)
                names[count++] = _strdup(entry.cFileName);
        } while (FindNextFileA(find, &entry));
        FindClose(find);
    }
    qsort(names, count, sizeof names[0], by_bytes);

    snprintf(path, sizeof path, "%s\\session.log", saves);
    FILE *log = fopen(path, "wb");
    if (!log)
        return 3;
    fprintf(log, "plugins %d\n", count);
    int failed = 0;
    for (int i = 0; i < count; i++) {
        snprintf(path, sizeof path, "%s\\%s", mods, names[i]);
        HMODULE module = LoadLibraryA(path);
        plugin_run run = module ? (plugin_run)(void *)GetProcAddress(module, "vi_test_plugin_run") : NULL;
        int status = run ? run(saves) : -1;
        fprintf(log, "%s %d\n", names[i], status);
        failed |= status != 0;
    }
    fclose(log);
    return failed ? 4 : 0;
}
