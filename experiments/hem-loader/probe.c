/* SPDX-License-Identifier: MIT */
/* Load only a test DLL generated from module.c beside this executable. */
#include <stdio.h>
#include <wchar.h>
#include <windows.h>

typedef unsigned int (*Probe)(unsigned int);

static int check(const wchar_t *name, int compatible) {
    wchar_t path[MAX_PATH];
    DWORD length = GetModuleFileNameW(NULL, path, MAX_PATH);
    if (!length || length >= MAX_PATH) return 1;
    wchar_t *slash = wcsrchr(path, L'\\');
    if (!slash || (size_t)(slash - path) + wcslen(name) + 2 > MAX_PATH) return 1;
    wcscpy(slash + 1, name);

    HMODULE module = LoadLibraryExW(path, NULL,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!module) {
        DWORD error = GetLastError();
        wprintf(L"host=%zu-bit dll=%ls loader-error=%lu\n", sizeof(void *) * 8, name, error);
        return compatible || error != ERROR_BAD_EXE_FORMAT;
    }

    Probe probe = (Probe)GetProcAddress(module, "hiewbie_probe");
    unsigned int result = probe ? probe(41) : 0;
    wprintf(L"host=%zu-bit dll=%ls result=%u\n", sizeof(void *) * 8, name, result);
    FreeLibrary(module);
    return !compatible || result != 42;
}

int main(void) {
    return check(L"probe-x86.dll", sizeof(void *) == 4)
        | check(L"probe-x64.dll", sizeof(void *) == 8);
}
