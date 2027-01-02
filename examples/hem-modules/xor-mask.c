/*
 * XOR the marked block with a mask of up to 20 bytes. License: MIT.
 *
 * A module in the form of HEM SDK 0.54 that is built for the system of the
 * editor. It reads the block, asks for the mask and writes the changed bytes
 * into the edit.
 */
#include "hem.h"

static HEMINFO_TAG hem;

static int HEM_API entry(HEMCALL_TAG *call)
{
    static HEM_BYTE mask[20], bytes[4096];
    HIEWGATE_GETDATA data = {0};
    HEM_QWORD done = 0;
    int hex = 1, length, result;

    (void)call;
    result = HiewGate_GetData(&data);
    if (result != HEM_OK) return result;
    length = HiewGate_GetStringDual("XOR mask", mask, sizeof mask, 0, &hex);
    if (length <= 0) return length;
    result = HiewGate_FileOpenForWrite();
    if (result != HEM_OK) return result;

    HiewGate_MessageWaitOpen("XOR, Esc stops");
    while (done < data.sizeMark) {
        HEM_QWORD left = data.sizeMark - done;
        int count = (int)(left < sizeof bytes ? left : sizeof bytes), index;
        count = HiewGate_FileRead(data.offsetMark1 + done, (HEM_UINT)count, bytes);
        if (count <= 0) break;
        for (index = 0; index < count; index++) bytes[index] ^= mask[(done + index) % length];
        result = HiewGate_FileWrite(data.offsetMark1 + done, (HEM_UINT)count, bytes);
        if (result != HEM_OK) break;
        done += count;
        if (HiewGate_IsKeyBreak() == HEM_KEYBREAK) {
            /* A failed module changes nothing: the editor drops its writes. */
            HiewGate_SetErrorMsg("Stopped");
            result = HEM_ERROR;
            break;
        }
    }
    HiewGate_MessageWaitClose();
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
    strcpy((char *)hem.shortName, "XorMask");
    strcpy((char *)hem.name, "XOR the block with a mask");
    strcpy((char *)hem.about1, "The mask repeats over the block");
    info->hemInfo = &hem;
    return HEM_OK;
}
