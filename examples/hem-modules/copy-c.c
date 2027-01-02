/*
 * Copy the marked block as a C array or as a string literal. License: MIT.
 *
 * It shows a menu, memory of the editor and the clipboard, which original
 * modules get from Windows.
 */
#include "hem.h"

#include <stdio.h>

#define LIMIT 65536

static HEMINFO_TAG hem;

static int HEM_API entry(HEMCALL_TAG *call)
{
    static const char *layouts[] = {"C array", "String literal"};
    HIEWGATE_GETDATA data = {0};
    HEM_BYTE *bytes;
    HEM_UINT count, index;
    char *text, *end;
    int layout, result;

    (void)call;
    result = HiewGate_GetData(&data);
    if (result != HEM_OK) return result;
    if (data.sizeMark > LIMIT) {
        HiewGate_SetErrorMsg("The block is larger than 64 KiB");
        return HEM_ERROR;
    }
    layout = HiewGate_Menu("Copy as", layouts, 2, 20, 1, NULL, NULL, NULL, NULL);
    if (layout <= 0) return layout;

    count = (HEM_UINT)data.sizeMark;
    /* At most six characters for a byte, and the text around them. */
    bytes = HiewGate_GetMemory(count * 7 + 128);
    if (!bytes) return HEM_ERROR;
    text = end = (char *)bytes + count;
    if (HiewGate_FileRead(data.offsetMark1, count, bytes) != (int)count) {
        HiewGate_FreeMemory(bytes);
        return HEM_ERROR;
    }
    end += sprintf(end, layout == 1 ? "const unsigned char data[%u] = {" : "\"", (unsigned)count);
    for (index = 0; index < count; index++) {
        if (layout == 1)
            end += sprintf(end, "%s0x%02X", index ? (index % 12 ? "," : ",\n") : "", bytes[index]);
        else
            end += sprintf(end, "\\x%02X", bytes[index]);
    }
    strcpy(end, layout == 1 ? "};\n" : "\"");
    result = HiewbieGate_Clipboard(text);
    HiewGate_FreeMemory(bytes);
    return result;
}

HEM_EXPORT int HEM_API Hem_Load(HIEWINFO_TAG *info)
{
    int result = HiewGate_Set(info);
    if (result != HEM_OK) return result;
    hem.cbSize = sizeof hem;
    hem.sizeOfInt = sizeof(int);
    hem.sdkVerMajor = HEM_SDK_VERSION_MAJOR;
    hem.sdkVerMinor = HEM_SDK_VERSION_MINOR;
    hem.hemVerMajor = 1;
    hem.hemFlag = HEM_FLAG_MODEMASK | HEM_FLAG_FILEMASK | HEM_FLAG_MARKEDBLOCK;
    hem.EntryPoint = entry;
    strcpy((char *)hem.shortName, "CopyC");
    strcpy((char *)hem.name, "Copy the block as C");
    strcpy((char *)hem.about1, "An array or a string literal");
    info->hemInfo = &hem;
    return HEM_OK;
}
