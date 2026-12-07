/* Observe the public LoadMapEx module through the documented HEM SDK. */
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include "hem.h"

enum { PROBE_HANDLE = 1, MAX_NAMES = 256, MAX_NAME_BYTES = 192, MAX_ALLOCATIONS = 16 };

struct probe_name {
    HEM_QWORD offset;
    int local;
    int comment;
    char name[MAX_NAME_BYTES];
};

static HEM_BYTE image[16384];
static size_t image_length;
static struct probe_name names[MAX_NAMES];
static unsigned name_count;
static unsigned rejected_count;
static unsigned unsupported_count;
static HEM_BYTE *allocations[MAX_ALLOCATIONS];

static HEM_BYTE *probe_allocate(HEM_UINT size) {
    if (size == 0 || size > 2 * 1024 * 1024) return NULL;
    for (unsigned index = 0; index < MAX_ALLOCATIONS; ++index) {
        if (allocations[index] == NULL) {
            allocations[index] = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size);
            return allocations[index];
        }
    }
    return NULL;
}

static int probe_free(HEM_BYTE *pointer) {
    if (pointer == NULL) return HEM_ERR_POINTER_IS_NULL;
    for (unsigned index = 0; index < MAX_ALLOCATIONS; ++index) {
        if (allocations[index] == pointer) {
            HeapFree(GetProcessHeap(), 0, pointer);
            allocations[index] = NULL;
            return HEM_OK;
        }
    }
    return HEM_ERR_HIEWGATE_PARM_INVALID;
}

static int names_gate(HIEWGATE_NAMES *request) {
    if (request->subfunction == HEM_NAMES_CLEAR) {
        name_count = 0;
        return HEM_OK;
    }
    if (request->subfunction == HEM_NAMES_COUNT_NAME) {
        return (int)name_count;
    }
    if (request->subfunction != HEM_NAMES_ADD_LOCAL && request->subfunction != HEM_NAMES_ADD_GLOBAL) {
        printf("unsupported-names\t%d\n", request->subfunction);
        ++unsupported_count;
        return HEM_ERR_HIEWGATE_PARM_INVALID;
    }
    if (request->name == NULL || name_count == MAX_NAMES) {
        return HEM_ERR_HIEWGATE_PARM_INVALID;
    }
    const char *name = (const char *)request->name;
    const size_t length = strnlen(name, MAX_NAME_BYTES);
    if (length == 0 || length == MAX_NAME_BYTES) {
        return HEM_ERR_HIEWGATE_PARM_INVALID;
    }
    const int local = request->subfunction == HEM_NAMES_ADD_LOCAL;
    const int comment = request->bComment != 0;
    for (unsigned index = 0; index < name_count; ++index) {
        const struct probe_name *previous = &names[index];
        if (previous->local == local && previous->comment == comment &&
            (previous->offset == request->offset || strcmp(previous->name, name) == 0)) {
            ++rejected_count;
            return HEM_ERROR;
        }
    }
    struct probe_name *entry = &names[name_count++];
    entry->offset = request->offset;
    entry->local = local;
    entry->comment = comment;
    memcpy(entry->name, name, length + 1);
    return HEM_OK;
}

static int HEM_API probe_gate(void *data) {
    const HIEWGATE_NULL *header = data;
    if (header == NULL || header->cbSize < (int)sizeof(*header) || header->hemHandle != PROBE_HANDLE) {
        return HEM_ERR_HANDLE_INVALID;
    }
    switch (header->callId) {
    case HIEWGATE_ID_GETDATA: {
        HIEWGATE_GETDATA supplied = {0};
        const size_t legacy_size = offsetof(HIEWGATE_GETDATA, filenameW);
        const size_t requested = (size_t)header->cbSize;
        if (requested < legacy_size || requested > sizeof(supplied)) {
            return HEM_ERR_HIEWDATA_SIZE_MISMATCH;
        }
        memcpy(&supplied, header, sizeof(*header));
        memcpy(supplied.filename, "probe.exe", sizeof("probe.exe"));
        supplied.filelength = image_length;
        memcpy(data, &supplied, requested);
        return HEM_OK;
    }
    case HIEWGATE_ID_FILEREAD: {
        if (header->cbSize < (int)sizeof(HIEWGATE_FILEREAD)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        const HIEWGATE_FILEREAD *request = data;
        if (request->buffer == NULL || request->offset > image_length) return HEM_ERROR;
        const size_t start = (size_t)request->offset;
        const size_t available = image_length - start;
        const size_t count = request->bytes < available ? request->bytes : available;
        memcpy(request->buffer, image + start, count);
        return (int)count;
    }
    case HIEWGATE_ID_GETMEMORY: {
        if (header->cbSize < (int)sizeof(HIEWGATE_GETMEMORY)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        HIEWGATE_GETMEMORY *request = data;
        request->retPmem = probe_allocate(request->bytes);
        return request->retPmem != NULL ? HEM_OK : HEM_ERR_INTERNAL;
    }
    case HIEWGATE_ID_FREEMEMORY: {
        if (header->cbSize < (int)sizeof(HIEWGATE_FREEMEMORY)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        const HIEWGATE_FREEMEMORY *request = data;
        return probe_free(request->pMem);
    }
    case HIEWGATE_ID_GETFILENAME: {
        if (header->cbSize < (int)sizeof(HIEWGATE_GETFILENAME)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        HIEWGATE_GETFILENAME *request = data;
        if (request->filename == NULL) return HEM_ERR_POINTER_IS_NULL;
        memcpy(request->filename, "probe.map", sizeof("probe.map"));
        return HEM_INPUT_CR;
    }
    case HIEWGATE_ID_NAMES:
        if (header->cbSize < (int)offsetof(HIEWGATE_NAMES, nameBufferLength)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        return names_gate(data);
    case HIEWGATE_ID_MESSAGE: {
        if (header->cbSize < (int)sizeof(HIEWGATE_MESSAGE)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        const HIEWGATE_MESSAGE *request = data;
        if (request->msg != NULL) printf("message\t%.180s\n", (const char *)request->msg);
        return HEM_OK;
    }
    case HIEWGATE_ID_SETERRORMSG: {
        if (header->cbSize < (int)sizeof(HIEWGATE_SETERRORMSG)) return HEM_ERR_HIEWGATE_PARM_INVALID;
        const HIEWGATE_SETERRORMSG *request = data;
        if (request->errorMsg != NULL) printf("error-message\t%.180s\n", (const char *)request->errorMsg);
        return HEM_OK;
    }
    case HIEWGATE_ID_NULL:
    case HIEWGATE_ID_MESSAGEWAITOPEN:
    case HIEWGATE_ID_MESSAGEWAITCLOSE:
    case HIEWGATE_ID_ISKEYBREAK:
        return HEM_OK;
    case HIEWGATE_ID_FILEOPENFORWRITE:
    case HIEWGATE_ID_FILEWRITE:
        return HEM_ERR_READONLYFILE;
    default:
        printf("unsupported-gate\t%d\t%d\n", header->callId, header->cbSize);
        ++unsupported_count;
        return HEM_ERR_HIEWGATE_ID_INVALID;
    }
}

int main(int argc, char **argv) {
    if (argc != 3 || (strcmp(argv[2], "32") != 0 && strcmp(argv[2], "64") != 0)) {
        fputs("usage: hem-probe ABSOLUTE_MODULE_PATH 32|64\n", stderr);
        return 2;
    }
    FILE *source = NULL;
    if (fopen_s(&source, "probe.exe", "rb") != 0) return 2;
    image_length = fread(image, 1, sizeof(image), source);
    const int read_ok = feof(source) && !ferror(source);
    fclose(source);
    if (!read_ok || image_length < 2 || image[0] != 'M' || image[1] != 'Z') return 2;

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
    host.hemHandle = PROBE_HANDLE;
    if (strcpy_s((char *)host.hemFile, sizeof(host.hemFile), argv[1]) != 0) {
        FreeLibrary(library);
        return 2;
    }
    const int load_status = load(&host);
    printf("load-result\t%d\n", load_status);
    if (load_status != HEM_OK || host.hemInfo == NULL || host.hemInfo->EntryPoint == NULL) {
        FreeLibrary(library);
        return 2;
    }
    const HEMINFO_TAG *plugin = host.hemInfo;
    printf("module\t%.*s\t%u.%02u\tsdk\t%u.%02u\tflags\t0x%08lX\n",
           HEM_SHORTNAME_SIZE, (const char *)plugin->shortName,
           (unsigned)plugin->hemVerMajor, (unsigned)plugin->hemVerMinor,
           (unsigned)plugin->sdkVerMajor, (unsigned)plugin->sdkVerMinor, plugin->hemFlag);
    const HEM_DWORD format = strcmp(argv[2], "32") == 0 ? HEM_FLAG_PE : HEM_FLAG_PE64;
    const HEM_DWORD mode = (plugin->hemFlag & HEM_FLAG_CODE) ? HEM_FLAG_CODE : HEM_FLAG_HEX;
    if ((plugin->hemFlag & format) == 0 || (plugin->hemFlag & mode) == 0) {
        printf("inactive\tPE%s\n", argv[2]);
    } else {
        HEMCALL_TAG request = {0};
        request.cbSize = sizeof(request);
        request.hemFlag = format | mode;
        request.winColMax = 80;
        request.winRowMax = 25;
        printf("entry-result\t%d\n", plugin->EntryPoint(&request));
    }
    for (unsigned index = 0; index < name_count; ++index) {
        const struct probe_name *entry = &names[index];
        printf("record\t%s\t%s\t0x%llX\t%s\n", entry->local ? "local" : "global",
               entry->comment ? "comment" : "name", entry->offset, entry->name);
    }
    printf("totals\t%u names\t%u rejected duplicates\t%u unsupported calls\n",
           name_count, rejected_count, unsupported_count);
    if (plugin->Unload != NULL) plugin->Unload();
    FreeLibrary(library);
    for (unsigned index = 0; index < MAX_ALLOCATIONS; ++index) {
        if (allocations[index] != NULL) HeapFree(GetProcessHeap(), 0, allocations[index]);
    }
    return unsupported_count == 0 ? 0 : 1;
}
