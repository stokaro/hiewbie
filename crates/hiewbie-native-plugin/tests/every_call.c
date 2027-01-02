/* A rebuilt HEM module that makes every call of hem.h. License: MIT. */
#include "hem.h"

#include <stddef.h>
#include <stdio.h>

static HIEWINFO_TAG *hiew;
static HEMINFO_TAG hem;
static int unloaded;

/* The layouts that the worker has to agree with. */
HEM_EXPORT unsigned layout(unsigned index)
{
    static const unsigned values[] = {
        sizeof(HEMCALL_TAG), offsetof(HEMCALL_TAG, returnOffset), offsetof(HEMCALL_TAG, winColMax),
        sizeof(HEMINFO_TAG), offsetof(HEMINFO_TAG, EntryPoint), offsetof(HEMINFO_TAG, shortName),
        offsetof(HEMINFO_TAG, about3), sizeof(HIEWGATE_GETDATA), offsetof(HIEWGATE_GETDATA, filelength),
        offsetof(HIEWGATE_GETDATA, filenameW), sizeof(HIEWINFO_TAG), offsetof(HIEWINFO_TAG, hemFile),
        offsetof(HIEWINFO_TAG, hemInfo), offsetof(HIEWINFO_TAG, services), offsetof(HIEWINFO_TAG, host),
        sizeof(HIEWBIE_HEM_SERVICES), offsetof(HIEWBIE_HEM_SERVICES, clipboard), sizeof(HEM_FNKEYS),
    };
    return index < sizeof values / sizeof *values ? values[index] : 0;
}

#define CHECK(condition) \
    do { \
        if (!(condition)) { \
            char text[160]; \
            snprintf(text, sizeof text, "line %d: %s", __LINE__, #condition); \
            HiewGate_SetErrorMsg(text); \
            return HEM_ERROR; \
        } \
    } while (0)

static HEM_BYTE *line(int index, void *data)
{
    static HEM_BYTE text[16];
    snprintf((char *)text, sizeof text, "%s %d", (const char *)data, index);
    return text;
}

static int HEM_API entry(HEMCALL_TAG *call)
{
    HIEWGATE_GETDATA data = {0};
    HIEWGATE_GETHEM2HEMGATE peer = {0};
    HEM_BYTE bytes[20], name[64], *block;
    HEM_BYTE main_keys[] = "110000000000|First SecondThird Fourth                                                ";
    HEM_FNKEYS keys = {main_keys, NULL, NULL, NULL};
    char *lines[] = {"one", "zwei \xC3\xA4"};
    HEM_DWORD key = 0;
    int hex = 1, local = 0;

    printf("a module may write to its standard output\n");
    fflush(stdout);
    CHECK(call->cbSize == (int)sizeof *call && call->hemFlag == (HEM_FLAG_HEX | HEM_FLAG_FILE));
    CHECK(call->winColMax == 80 && call->winRowMax == 25 && call->filenameHash == 7);

    CHECK(HiewGate_GetData(&data) == HEM_OK);
    CHECK(!strcmp((char *)data.filename, "/tmp/\xC3\xA4.bin") && data.filenameW[5] == 0xE4);
    CHECK(data.filelength == 64 && data.offsetCurrent == 3);
    CHECK(data.offsetMark1 == 4 && data.offsetMark2 == 7 && data.sizeMark == 4);

    memset(bytes, 0xCC, sizeof bytes);
    CHECK(HiewGate_FileRead(4, 4, bytes) == 4 && !memcmp(bytes, "\4\5\6\7\xCC", 5));
    CHECK(HiewGate_FileRead(62, 8, bytes) == 2);
    CHECK(HiewGate_FileOpenForWrite() == HEM_OK);
    CHECK(HiewGate_FileWrite(4, 2, (HEM_BYTE *)"\xAA\xBB") == HEM_OK);
    CHECK(HiewGate_GetLastResult() == HEM_OK);

    block = HiewGate_GetMemory(100);
    CHECK(block && !((uintptr_t)block & 7));
    memset(block, 0x5A, 100);
    block = HiewGate_ReallocMemory(block, 5000);
    CHECK(block && block[0] == 0x5A && block[99] == 0x5A);
    CHECK(HiewGate_FreeMemory(block) == HEM_OK);
    CHECK(HiewGate_FreeMemory(bytes) == HEM_OK); /* Refused with a note. */
    CHECK(HiewGate_GetMemory(0) == NULL);

    CHECK(HiewGate_Message("Title", "Text") == HEM_OK);
    CHECK(HiewGate_MessageWaitOpen("Working") == HEM_OK);
    CHECK(HiewGate_IsKeyBreak() == HEM_KEYBREAK);
    CHECK(HiewGate_MessageWaitClose() == HEM_OK);
    CHECK(HiewGate_Window("List", lines, 2, 30, &keys, &key) == 2 && key == HEM_FNKEY_F2);
    CHECK(HiewGate_Menu("Menu", NULL, 3, 30, 2, NULL, &key, line, "row") == 3);
    main_keys[0] = 'x';
    CHECK(HiewGate_Window("List", lines, 2, 30, &keys, &key) == HEM_ERR_FNKEYS_INVALID);

    strcpy((char *)name, "before");
    CHECK(HiewGate_GetString("Name:", name, 8) == HEM_INPUT_CR);
    CHECK(!strcmp((char *)name, "1234567")); /* Cut to the buffer. */
    name[0] = 0;
    CHECK(HiewGate_GetFilename("File:", name) == HEM_INPUT_ESC);
    CHECK(HiewGate_GetStringDual("Find:", bytes, 4, 2, &hex) == 3 && !hex && !memcmp(bytes, "abc", 3));
    CHECK(HiewGate_GetStringDual("Find:", bytes, 21, 0, &hex) == HEM_ERR_HIEWGATE_PARM_INVALID);

    CHECK(HiewGate_MarkBlock(1, 2) == HEM_OK && HiewGate_UnmarkBlock() == HEM_OK);
    CHECK(HiewGate_Names_AddLocal(16, "main") == HEM_OK);
    CHECK(HiewGate_Names_GetGlobalComment(8, name, 4) == name && !strcmp((char *)name, "a\xC3\xA4"));
    CHECK(HiewGate_Names_FindName((HEM_BYTE *)"main", &local) == 16 && local == 1);
    CHECK(HiewGate_Local2Global(0x401000) == 0x200);
    CHECK(HiewGate_Global2Local(0x999) == HEM_OFFSET_NOT_FOUND);
    CHECK(HiewGate_Find(HEM_FIND_USEMASK, 0, (HEM_BYTE *)"ab", 2, (HEM_BYTE *)"\xFF\x0F") == 33);
    CHECK(HiewGate_FindNext() == HEM_OFFSET_NOT_FOUND);
    CHECK(HiewGate_ColorMarker(4, 2, 0x1E) == HEM_OK);
    CHECK(HiewbieGate_Clipboard("copied \xC3\xA4") == HEM_OK);
    CHECK(HiewGate_GetHem2HemGate(&peer, (HEM_BYTE *)"other") == HEM_ERR_HEM_NOTFOUND);

    call->returnActionFlag = HEM_RETURN_SETOFFSET | HEM_RETURN_SETMODE;
    call->returnOffset = 0x20;
    call->returnMode = HEM_RETURN_MODE_CODE;
    return HEM_OK;
}

static int HEM_API unload(void)
{
    return ++unloaded;
}

HEM_EXPORT int HEM_API Hem_Load(HIEWINFO_TAG *info)
{
    int result = HiewGate_Set(info);
    if (result != HEM_OK) return result;
    hiew = info;
    hem.cbSize = sizeof hem;
    hem.sizeOfInt = sizeof(int);
    hem.sdkVerMajor = HEM_SDK_VERSION_MAJOR;
    hem.sdkVerMinor = HEM_SDK_VERSION_MINOR;
    hem.hemVerMajor = 1;
    hem.hemVerMinor = 5;
    hem.hemFlag = HEM_FLAG_MODEMASK | HEM_FLAG_FILEMASK;
    hem.EntryPoint = entry;
    hem.Unload = unload;
    strcpy((char *)hem.shortName, "EveryCall");
    strcpy((char *)hem.name, "Every call of the interface");
    strcpy((char *)hem.about1, "A test");
    hiew->hemInfo = &hem;
    return HEM_OK;
}
