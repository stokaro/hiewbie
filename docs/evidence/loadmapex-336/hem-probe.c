/* Check the public LoadMapEx registration through the documented HEM SDK. */
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include "hem.h"

static unsigned callbacks;

static int HEM_API probe_gate(void *data) {
    (void)data;
    ++callbacks;
    return HEM_ERR_HIEWGATE_ID_INVALID;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("usage: hem-probe ABSOLUTE_MODULE_PATH\n", stderr);
        return 2;
    }
    HMODULE library = LoadLibraryExA(argv[1], NULL, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    if (library == NULL) {
        fprintf(stderr, "LoadLibraryEx failed: %lu\n", GetLastError());
        return 2;
    }
    typedef int (HEM_API *hem_load)(HIEWINFO_TAG *);
    hem_load load = (hem_load)GetProcAddress(library, "Hem_Load");
    if (load == NULL) {
        fputs("The public Hem_Load entry point was unavailable\n", stderr);
        FreeLibrary(library);
        return 2;
    }
    HIEWINFO_TAG host = {0};
    host.cbSize = sizeof(host);
    host.sdkVerMajor = 0;
    host.sdkVerMinor = 42;
    host.hiewVerMajor = 8;
    host.hiewVerMinor = 0x63;
    host.HiewGate = probe_gate;
    host.hemHandle = 1;
    if (strcpy_s((char *)host.hemFile, sizeof(host.hemFile), argv[1]) != 0) {
        FreeLibrary(library);
        return 2;
    }
    const int result = load(&host);
    printf("load-result\t%d\n", result);
    const HEMINFO_TAG *module = host.hemInfo;
    if (result != HEM_OK || module == NULL ||
        module->cbSize < (int)(offsetof(HEMINFO_TAG, shortName) + HEM_SHORTNAME_SIZE) ||
        module->EntryPoint == NULL || callbacks != 0) {
        FreeLibrary(library);
        return 2;
    }
    printf("module\t%.*s\t%u.%02u\tsdk\t%u.%02u\tflags\t0x%08lX\n",
           HEM_SHORTNAME_SIZE, (const char *)module->shortName,
           (unsigned)module->hemVerMajor, (unsigned)module->hemVerMinor,
           (unsigned)module->sdkVerMajor, (unsigned)module->sdkVerMinor, module->hemFlag);
    const HEM_DWORD expected = HEM_FLAG_PE | HEM_FLAG_CODE | HEM_FLAG_HEX | HEM_FLAG_TEXT;
    const int matches = module->hemVerMajor == 1 && module->hemVerMinor == 0 &&
                        module->sdkVerMajor == 0 && module->sdkVerMinor == 42 &&
                        module->hemFlag == expected;
    if (module->Unload != NULL) module->Unload();
    FreeLibrary(library);
    return matches ? 0 : 1;
}
