/*
 * The HEM interface for modules that are built from source for the system of
 * the editor. License: MIT, as hiewbie.
 *
 * The names and the meaning follow HEM SDK 0.54, so the source of a module
 * compiles with few changes or none. The layouts do not: integers have fixed
 * widths, pointers have the width of the system, and nothing is packed. A
 * module built with this header runs only in hiewbie, and an original .hem
 * file is not a module of this kind.
 *
 * Text is UTF-8. A module runs in a process of its own with the rights of the
 * user, and the calls below are the only way to the document.
 */
#ifndef HIEWBIE_HEM_H
#define HIEWBIE_HEM_H

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

#define HEM_API
#ifdef _WIN32
#define HEM_EXPORT __declspec(dllexport)
#else
#define HEM_EXPORT __attribute__((visibility("default")))
#endif

#if defined(__GNUC__)
#define HIEWBIE_HEM_INLINE static inline __attribute__((unused))
#else
#define HIEWBIE_HEM_INLINE static inline
#endif

#define HEM_SDK_VERSION_MAJOR 0
#define HEM_SDK_VERSION_MINOR 54

typedef uint8_t HEM_BYTE;
typedef uint16_t HEM_WORD;
typedef uint32_t HEM_DWORD;
typedef uint32_t HEM_UINT;
typedef uint64_t HEM_QWORD;

#define HEM_FILENAME_MAXLEN 260
#define HEM_SHORTNAME_SIZE 16
#define HEM_NAME_SIZE 60
#define HEM_ABOUT_SIZE 48

/* The state of the editor and what a module works with. */
#define HEM_FLAG_TEXT UINT32_C(0x00000001)
#define HEM_FLAG_HEX UINT32_C(0x00000002)
#define HEM_FLAG_CODE UINT32_C(0x00000004)
#define HEM_FLAG_MODEMASK UINT32_C(0x00000007)
#define HEM_FLAG_DISK UINT32_C(0x00000008)
#define HEM_FLAG_FILE UINT32_C(0x00000010)
#define HEM_FLAG_NE UINT32_C(0x00000040)
#define HEM_FLAG_LE UINT32_C(0x00000080)
#define HEM_FLAG_LX UINT32_C(0x00000100)
#define HEM_FLAG_PE UINT32_C(0x00000200)
#define HEM_FLAG_NLM UINT32_C(0x00000400)
#define HEM_FLAG_ELF UINT32_C(0x00000800)
#define HEM_FLAG_PE64 UINT32_C(0x00001000)
#define HEM_FLAG_ELF64 UINT32_C(0x00002000)
#define HEM_FLAG_MACHO UINT32_C(0x00004000)
#define HEM_FLAG_MACHO64 UINT32_C(0x00008000)
#define HEM_FLAG_TE UINT32_C(0x00010000)
#define HEM_FLAG_TE64 UINT32_C(0x00020000)
#define HEM_FLAG_FILEMASK UINT32_C(0x0003FFD8)
#define HEM_FLAG_MARKEDBLOCK UINT32_C(0x80000000)

/* What the editor does after the entry point returned. */
#define HEM_RETURN_SETOFFSET UINT32_C(1)
#define HEM_RETURN_FILERELOAD UINT32_C(2)
#define HEM_RETURN_SETMODE UINT32_C(4)
#define HEM_RETURN_MODE_TEXT 1
#define HEM_RETURN_MODE_HEX 2
#define HEM_RETURN_MODE_CODE 3

#define HEM_FIND_NEXT 1
#define HEM_FIND_BACKWARD 2
#define HEM_FIND_CASESENSITIVE 4
#define HEM_FIND_INMARK 8
#define HEM_FIND_USEMASK 16

#define HEM_INPUT_ESC 0
#define HEM_INPUT_CR 1
#define HEM_KEYBREAK 2
#define HEM_OFFSET_NOT_FOUND UINT64_MAX

#define HEM_OK 0
#define HEM_ERROR (-1)
#define HEM_ERR_LOADDLL (-2)
#define HEM_ERR_NOADDRESS_LOAD (-3)
#define HEM_ERR_SDKVER_INCOMPATIBLE (-4)
#define HEM_ERR_UNLOADED (-5)
#define HEM_ERR_NOENTRYPOINT (-6)
#define HEM_ERR_NOADDRESS_HIEWGATE (-7)
#define HEM_ERR_HANDLE_INVALID (-8)
#define HEM_ERR_HIEWGATE_ID_INVALID (-9)
#define HEM_ERR_HIEWGATE_PARM_INVALID (-10)
#define HEM_ERR_HEM_NOTFOUND (-11)
#define HEM_ERR_HEM2HEMGATE_IS_NULL (-12)
#define HEM_ERR_HEMINFO_IS_NULL (-13)
#define HEM_ERR_HEMINFO_SIZE_MISMATCH (-14)
#define HEM_ERR_HIEWDATA_SIZE_MISMATCH (-15)
#define HEM_ERR_POINTER_IS_NULL (-16)
#define HEM_ERR_READONLYFILE (-17)
#define HEM_ERR_FNKEYS_INVALID (-18)
#define HEM_ERR_HIEW_VERSION_INVALID (-19)
#define HEM_ERR_INVALID_ARGUMENT (-20)
#define HEM_ERR_INTERNAL (-21)

/* Twelve digits 0 or 1, this character, and twelve labels of six characters. */
#define HEM_FNKEY_DELIMITER '|'
#define HEM_FNKEY_F1 0xFF3B
#define HEM_FNKEY_F2 0xFF3C
#define HEM_FNKEY_F3 0xFF3D
#define HEM_FNKEY_F4 0xFF3E
#define HEM_FNKEY_F5 0xFF3F
#define HEM_FNKEY_F6 0xFF40
#define HEM_FNKEY_F7 0xFF41
#define HEM_FNKEY_F8 0xFF42
#define HEM_FNKEY_F9 0xFF43
#define HEM_FNKEY_F10 0xFF44
#define HEM_FNKEY_F11 0xFF85
#define HEM_FNKEY_F12 0xFF86
#define HEM_FNKEY_SHIFTF1 0xFF54
#define HEM_FNKEY_SHIFTF2 0xFF55
#define HEM_FNKEY_SHIFTF3 0xFF56
#define HEM_FNKEY_SHIFTF4 0xFF57
#define HEM_FNKEY_SHIFTF5 0xFF58
#define HEM_FNKEY_SHIFTF6 0xFF59
#define HEM_FNKEY_SHIFTF7 0xFF5A
#define HEM_FNKEY_SHIFTF8 0xFF5B
#define HEM_FNKEY_SHIFTF9 0xFF5C
#define HEM_FNKEY_SHIFTF10 0xFF5D
#define HEM_FNKEY_SHIFTF11 0xFF87
#define HEM_FNKEY_SHIFTF12 0xFF88
#define HEM_FNKEY_CTRLF1 0xFF5E
#define HEM_FNKEY_CTRLF2 0xFF5F
#define HEM_FNKEY_CTRLF3 0xFF60
#define HEM_FNKEY_CTRLF4 0xFF61
#define HEM_FNKEY_CTRLF5 0xFF62
#define HEM_FNKEY_CTRLF6 0xFF63
#define HEM_FNKEY_CTRLF7 0xFF64
#define HEM_FNKEY_CTRLF8 0xFF65
#define HEM_FNKEY_CTRLF9 0xFF66
#define HEM_FNKEY_CTRLF10 0xFF67
#define HEM_FNKEY_CTRLF11 0xFF89
#define HEM_FNKEY_CTRLF12 0xFF8A
#define HEM_FNKEY_ALTF1 0xFF68
#define HEM_FNKEY_ALTF2 0xFF69
#define HEM_FNKEY_ALTF3 0xFF6A
#define HEM_FNKEY_ALTF4 0xFF6B
#define HEM_FNKEY_ALTF5 0xFF6C
#define HEM_FNKEY_ALTF6 0xFF6D
#define HEM_FNKEY_ALTF7 0xFF6E
#define HEM_FNKEY_ALTF8 0xFF6F
#define HEM_FNKEY_ALTF9 0xFF70
#define HEM_FNKEY_ALTF10 0xFF71
#define HEM_FNKEY_ALTF11 0xFF8B
#define HEM_FNKEY_ALTF12 0xFF8C

typedef struct {
    HEM_BYTE *main, *alt, *ctrl, *shift;
} HEM_FNKEYS;

typedef struct {
    int cbSize;
    HEM_DWORD hemFlag;
    HEM_DWORD returnActionFlag;
    HEM_QWORD returnOffset;
    HEM_BYTE returnMode;
    HEM_BYTE reserved1[3];
    HEM_DWORD winColMax;
    HEM_DWORD winRowMax;
    HEM_DWORD filenameHash;
    HEM_BYTE reserved2[104];
} HEMCALL_TAG;

typedef struct {
    int cbSize;
    HEM_WORD sizeOfInt;
    HEM_WORD reserved1;
    HEM_BYTE sdkVerMajor, sdkVerMinor;
    HEM_BYTE hemVerMajor, hemVerMinor;
    HEM_DWORD hemFlag;
    HEM_DWORD reserved2;
    int (HEM_API *EntryPoint)(HEMCALL_TAG *hemCall);
    int (HEM_API *Unload)(void);
    int (HEM_API *Hem2HemGate)(void *);
    int reserved3[4];
    HEM_BYTE shortName[HEM_SHORTNAME_SIZE];
    HEM_BYTE name[HEM_NAME_SIZE];
    HEM_BYTE about1[HEM_ABOUT_SIZE];
    HEM_BYTE about2[HEM_ABOUT_SIZE];
    HEM_BYTE about3[HEM_ABOUT_SIZE];
} HEMINFO_TAG;

typedef struct {
    int cbSize;
    int callId;
    int hemHandle;
    HEM_BYTE filename[HEM_FILENAME_MAXLEN];
    HEM_QWORD filelength;
    HEM_QWORD offsetCurrent;
    HEM_QWORD offsetMark1;
    HEM_QWORD offsetMark2;
    HEM_QWORD sizeMark;
    HEM_WORD filenameW[HEM_FILENAME_MAXLEN];
} HIEWGATE_GETDATA;

typedef struct {
    int cbSize;
    int callId;
    int hemHandle;
    HEM_BYTE shortName[HEM_SHORTNAME_SIZE];
    int (HEM_API *Hem2HemGate)(void *);
} HIEWGATE_GETHEM2HEMGATE;

/* The calls of the editor. A module uses the functions below it. */
typedef struct {
    uint32_t size;
    uint32_t version;
    int (*document)(void *host, HIEWGATE_GETDATA *data);
    int (*open_for_write)(void *host);
    int (*read)(void *host, uint64_t offset, uint32_t bytes, uint8_t *buffer);
    int (*write)(void *host, uint64_t offset, uint32_t bytes, const uint8_t *buffer);
    int (*message)(void *host, const uint8_t *title, const uint8_t *text);
    int (*list)(void *host, int menu, const uint8_t *title, uint8_t **lines, int count, int width,
                int start, const HEM_FNKEYS *keys, uint32_t *key,
                uint8_t *(*line)(int, void *), void *data);
    int (*text)(void *host, const uint8_t *title, uint8_t *text, int capacity, int file);
    int (*dual)(void *host, const uint8_t *title, uint8_t *bytes, int capacity, int length, int *hex);
    int (*wait)(void *host, const uint8_t *text);
    int (*key_break)(void *host);
    int (*set_error)(void *host, const uint8_t *text);
    int (*mark)(void *host, uint64_t first, uint64_t last);
    int (*names)(void *host, int function, int comment, uint64_t *offset, uint8_t *name, int capacity,
                 int *local);
    uint64_t (*translate)(void *host, uint64_t offset, int to_global);
    uint64_t (*find)(void *host, int flags, uint64_t offset, const uint8_t *data, int length,
                     const uint8_t *mask);
    int (*color)(void *host, uint64_t offset, uint32_t length, uint8_t color);
    void *(*memory)(void *host, void *block, uint32_t bytes);
    int (*clipboard)(void *host, const uint8_t *text);
} HIEWBIE_HEM_SERVICES;

typedef struct {
    int cbSize;
    HEM_BYTE sdkVerMajor, sdkVerMinor;
    HEM_BYTE hiewVerMajor, hiewVerMinor;
    int (HEM_API *HiewGate)(void *); /* NULL: there are no packets here. */
    int hemHandle;
    HEM_BYTE hemFile[HEM_FILENAME_MAXLEN];
    HEMINFO_TAG *hemInfo;
    int reserved[4];
    const HIEWBIE_HEM_SERVICES *services;
    void *host;
} HIEWINFO_TAG;

/*
 * One translation unit of a module with several of them defines
 * HIEWBIE_HEM_SHARED before this header in all units and
 * HIEWBIE_HEM_DEFINE in one of them, so that they share the connection.
 */
#if defined(HIEWBIE_HEM_SHARED) && !defined(HIEWBIE_HEM_DEFINE)
extern const HIEWINFO_TAG *hiewbie_hem_info;
extern int hiewbie_hem_result;
#elif defined(HIEWBIE_HEM_SHARED)
const HIEWINFO_TAG *hiewbie_hem_info;
int hiewbie_hem_result;
#else
static const HIEWINFO_TAG *hiewbie_hem_info;
static int hiewbie_hem_result;
#endif

#define HIEWBIE_HEM_CALL(function, ...) \
    (hiewbie_hem_result = hiewbie_hem_info \
        ? hiewbie_hem_info->services->function(hiewbie_hem_info->host, ##__VA_ARGS__) \
        : HEM_ERR_NOADDRESS_HIEWGATE)

HIEWBIE_HEM_INLINE int HiewGate_Set(HIEWINFO_TAG *info)
{
    hiewbie_hem_info = info && info->services && info->services->version == 1
        && info->services->size >= sizeof(HIEWBIE_HEM_SERVICES) ? info : NULL;
    return hiewbie_hem_info ? HEM_OK : HEM_ERR_NOADDRESS_HIEWGATE;
}

HIEWBIE_HEM_INLINE int HiewGate_GetLastResult(void) { return hiewbie_hem_result; }
HIEWBIE_HEM_INLINE int HiewGate_Null(void) { return HEM_OK; }

HIEWBIE_HEM_INLINE int HiewGate_GetData(HIEWGATE_GETDATA *data)
{
    return HIEWBIE_HEM_CALL(document, data);
}

/* Modules do not see each other here. */
HIEWBIE_HEM_INLINE int HiewGate_GetHem2HemGate(HIEWGATE_GETHEM2HEMGATE *gate, HEM_BYTE *name)
{
    (void)name;
    if (gate) gate->Hem2HemGate = NULL;
    return hiewbie_hem_result = HEM_ERR_HEM_NOTFOUND;
}

HIEWBIE_HEM_INLINE HEM_BYTE *hiewbie_hem_memory(void *block, HEM_UINT bytes)
{
    return hiewbie_hem_info
        ? (HEM_BYTE *)hiewbie_hem_info->services->memory(hiewbie_hem_info->host, block, bytes) : NULL;
}

HIEWBIE_HEM_INLINE HEM_BYTE *HiewGate_GetMemory(HEM_UINT bytes)
{
    return bytes ? hiewbie_hem_memory(NULL, bytes) : NULL;
}

HIEWBIE_HEM_INLINE HEM_BYTE *HiewGate_ReallocMemory(HEM_BYTE *block, HEM_UINT bytes)
{
    return bytes ? hiewbie_hem_memory(block, bytes) : NULL;
}

HIEWBIE_HEM_INLINE int HiewGate_FreeMemory(HEM_BYTE *block)
{
    if (!block) return HEM_ERR_POINTER_IS_NULL;
    hiewbie_hem_memory(block, 0);
    return HEM_OK;
}

HIEWBIE_HEM_INLINE int HiewGate_FileOpenForWrite(void)
{
    return HIEWBIE_HEM_CALL(open_for_write);
}

HIEWBIE_HEM_INLINE int HiewGate_FileRead(HEM_QWORD offset, HEM_UINT bytes, HEM_BYTE *buffer)
{
    return HIEWBIE_HEM_CALL(read, offset, bytes, buffer);
}

HIEWBIE_HEM_INLINE int HiewGate_FileWrite(HEM_QWORD offset, HEM_UINT bytes, HEM_BYTE *buffer)
{
    return HIEWBIE_HEM_CALL(write, offset, bytes, buffer);
}

/* Titles and messages are often string literals, which are char. */
#define HiewGate_Message(title, text) \
    HIEWBIE_HEM_CALL(message, (const uint8_t *)(title), (const uint8_t *)(text))
#define HiewGate_MessageWaitOpen(text) HIEWBIE_HEM_CALL(wait, (const uint8_t *)(text))
#define HiewGate_SetErrorMsg(text) HIEWBIE_HEM_CALL(set_error, (const uint8_t *)(text))

HIEWBIE_HEM_INLINE int HiewGate_MessageWaitClose(void)
{
    return HIEWBIE_HEM_CALL(wait, NULL);
}

HIEWBIE_HEM_INLINE int HiewGate_IsKeyBreak(void) { return HIEWBIE_HEM_CALL(key_break); }

#define HiewGate_Window(title, lines, count, width, keys, key) \
    HIEWBIE_HEM_CALL(list, 0, (const uint8_t *)(title), (uint8_t **)(lines), count, width, 1, keys, \
                     key, NULL, NULL)
#define HiewGate_Menu(title, lines, count, width, start, keys, key, line, data) \
    HIEWBIE_HEM_CALL(list, 1, (const uint8_t *)(title), (uint8_t **)(lines), count, width, start, \
                     keys, key, (uint8_t *(*)(int, void *))(line), data)
#define HiewGate_GetString(title, buffer, capacity) \
    HIEWBIE_HEM_CALL(text, (const uint8_t *)(title), (uint8_t *)(buffer), capacity, 0)
#define HiewGate_GetFilename(title, name) \
    HIEWBIE_HEM_CALL(text, (const uint8_t *)(title), (uint8_t *)(name), HEM_FILENAME_MAXLEN, 1)
#define HiewGate_GetStringDual(title, bytes, capacity, length, hex) \
    HIEWBIE_HEM_CALL(dual, (const uint8_t *)(title), (uint8_t *)(bytes), capacity, length, hex)

HIEWBIE_HEM_INLINE int HiewGate_MarkBlock(HEM_QWORD first, HEM_QWORD last)
{
    return HIEWBIE_HEM_CALL(mark, first, last);
}

HIEWBIE_HEM_INLINE int HiewGate_UnmarkBlock(void)
{
    return HIEWBIE_HEM_CALL(mark, UINT64_MAX, UINT64_MAX);
}

/* The numbers of the functions are those of the packets of the SDK. */
HIEWBIE_HEM_INLINE int hiewbie_hem_names(int function, int comment, HEM_QWORD offset, const void *name)
{
    int local = 0;
    return HIEWBIE_HEM_CALL(names, function, comment, &offset, (uint8_t *)(uintptr_t)name, 0, &local);
}

HIEWBIE_HEM_INLINE HEM_BYTE *hiewbie_hem_name(int function, int comment, HEM_QWORD offset,
                                              HEM_BYTE *name, int capacity)
{
    int local = 0;
    return HIEWBIE_HEM_CALL(names, function, comment, &offset, name, capacity, &local) == HEM_OK
        ? name : NULL;
}

HIEWBIE_HEM_INLINE HEM_QWORD HiewGate_Names_FindName(HEM_BYTE *name, int *local)
{
    HEM_QWORD offset = HEM_OFFSET_NOT_FOUND;
    int found = 0;
    if (HIEWBIE_HEM_CALL(names, 38, 0, &offset, name, 0, &found) != HEM_OK) return HEM_OFFSET_NOT_FOUND;
    if (local) *local = found;
    return offset;
}

#define HiewGate_Names_AddGlobal(offset, name) hiewbie_hem_names(1, 0, offset, name)
#define HiewGate_Names_AddLocal(offset, name) hiewbie_hem_names(2, 0, offset, name)
#define HiewGate_Names_DelLocal(offset) hiewbie_hem_names(3, 0, offset, NULL)
#define HiewGate_Names_DelGlobal(offset) hiewbie_hem_names(4, 0, offset, NULL)
#define HiewGate_Names_DelName(name) hiewbie_hem_names(5, 0, 0, name)
#define HiewGate_Names_Clear() hiewbie_hem_names(32, 0, 0, NULL)
#define HiewGate_Names_CountLocal() hiewbie_hem_names(33, 0, 0, NULL)
#define HiewGate_Names_CountGlobal() hiewbie_hem_names(34, 0, 0, NULL)
#define HiewGate_Names_CountName() hiewbie_hem_names(35, 0, 0, NULL)
#define HiewGate_Names_GetLocal(offset, name, size) hiewbie_hem_name(36, 0, offset, name, size)
#define HiewGate_Names_GetGlobal(offset, name, size) hiewbie_hem_name(37, 0, offset, name, size)
#define HiewGate_Names_AddGlobalComment(offset, text) hiewbie_hem_names(1, 1, offset, text)
#define HiewGate_Names_AddLocalComment(offset, text) hiewbie_hem_names(2, 1, offset, text)
#define HiewGate_Names_DelLocalComment(offset) hiewbie_hem_names(3, 1, offset, NULL)
#define HiewGate_Names_DelGlobalComment(offset) hiewbie_hem_names(4, 1, offset, NULL)
#define HiewGate_Names_GetLocalComment(offset, text, size) hiewbie_hem_name(36, 1, offset, text, size)
#define HiewGate_Names_GetGlobalComment(offset, text, size) hiewbie_hem_name(37, 1, offset, text, size)

HIEWBIE_HEM_INLINE HEM_QWORD HiewGate_Global2Local(HEM_QWORD offset)
{
    return hiewbie_hem_info
        ? hiewbie_hem_info->services->translate(hiewbie_hem_info->host, offset, 0) : HEM_OFFSET_NOT_FOUND;
}

HIEWBIE_HEM_INLINE HEM_QWORD HiewGate_Local2Global(HEM_QWORD offset)
{
    return hiewbie_hem_info
        ? hiewbie_hem_info->services->translate(hiewbie_hem_info->host, offset, 1) : HEM_OFFSET_NOT_FOUND;
}

HIEWBIE_HEM_INLINE HEM_QWORD HiewGate_Find(int flags, HEM_QWORD offset, HEM_BYTE *data, int length,
                                           HEM_BYTE *mask)
{
    return hiewbie_hem_info
        ? hiewbie_hem_info->services->find(hiewbie_hem_info->host, flags, offset, data, length, mask)
        : HEM_OFFSET_NOT_FOUND;
}

HIEWBIE_HEM_INLINE HEM_QWORD HiewGate_FindNext(void)
{
    return HiewGate_Find(HEM_FIND_NEXT, 0, NULL, 0, NULL);
}

HIEWBIE_HEM_INLINE int HiewGate_ColorMarker(HEM_QWORD offset, HEM_DWORD length, HEM_BYTE color)
{
    return HIEWBIE_HEM_CALL(color, offset, length, color);
}

/*
 * Not in the SDK: an original module calls Windows for the clipboard. The
 * editor copies the text after the entry point returned HEM_OK.
 */
#define HiewbieGate_Clipboard(text) HIEWBIE_HEM_CALL(clipboard, (const uint8_t *)(text))

#ifdef __cplusplus
}
#endif

#endif
