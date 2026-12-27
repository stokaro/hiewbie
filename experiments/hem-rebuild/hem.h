#ifndef HIEWBIE_HEM_REBUILD_PROBE_H
#define HIEWBIE_HEM_REBUILD_PROBE_H

/* Source API subset used by XorBlock. The structs use native C alignment. */
#include <stdint.h>
#include <stdlib.h>

#define HEM_API
#ifdef _WIN32
#define HEM_EXPORT __declspec(dllexport)
#else
#define HEM_EXPORT __attribute__((visibility("default")))
#endif
#define HEM_SDK_VERSION_MAJOR 0
#define HEM_SDK_VERSION_MINOR 52
#define HEM_FLAG_HEX UINT32_C(2)
#define HEM_FLAG_CODE UINT32_C(4)
#define HEM_FLAG_FILEMASK UINT32_C(0x0003ffd8)
#define HEM_FLAG_MARKEDBLOCK UINT32_C(0x80000000)
#define HEM_RETURN_FILERELOAD UINT32_C(2)
#define HEM_OK 0
#define HEM_ERR_HIEW_VERSION_INVALID (-19)

typedef uint8_t HEM_BYTE;

typedef struct {
    uint32_t returnActionFlag;
} HEMCALL_TAG;

typedef struct {
    uint64_t fileSize;
    uint64_t offsetMark1;
    uint64_t sizeMark;
} HIEWGATE_GETDATA;

typedef struct {
    uint32_t size;
    uint16_t int_size;
    uint16_t reserved;
    uint8_t sdk_major;
    uint8_t sdk_minor;
    uint8_t module_major;
    uint8_t module_minor;
    uint32_t flags;
    uint32_t reserved2;
    int (*entry)(HEMCALL_TAG *);
    int (*unload)(void);
    int (*peer)(void *);
    uint32_t reserved3;
    uint32_t reserved4;
    uint32_t reserved5;
    uint32_t reserved6;
    char short_name[16];
    char name[60];
    char about1[48];
    char about2[48];
    char about3[48];
} HEMINFO_TAG;

typedef struct {
    int (*document)(void *, HIEWGATE_GETDATA *);
    int (*mask)(void *, HEM_BYTE *, int, int *);
    int (*open_for_write)(void *);
    int (*read)(void *, uint64_t, int, HEM_BYTE *);
    int (*write)(void *, uint64_t, int, const HEM_BYTE *);
} HEM_REBUILD_SERVICES;

typedef struct {
    uint32_t size;
    uint8_t hiewVerMajor;
    uint8_t hiewVerMinor;
    void *context;
    const HEM_REBUILD_SERVICES *services;
    HEMINFO_TAG *hemInfo;
} HIEWINFO_TAG;

static const HIEWINFO_TAG *hiewbie_rebuild_host;

static inline void HiewGate_Set(const HIEWINFO_TAG *host)
{
    hiewbie_rebuild_host = host;
}

static inline int HiewGate_GetData(HIEWGATE_GETDATA *data)
{
    return hiewbie_rebuild_host->services->document(hiewbie_rebuild_host->context, data);
}

static inline int HiewGate_GetStringDual(const char *title, HEM_BYTE *bytes,
                                        int capacity, int previous_length, int *is_hex)
{
    /* The probe answers the prompt with its supplied mask or cancellation. */
    (void)title;
    (void)previous_length;
    return hiewbie_rebuild_host->services->mask(
        hiewbie_rebuild_host->context, bytes, capacity, is_hex);
}

static inline int HiewGate_FileOpenForWrite(void)
{
    return hiewbie_rebuild_host->services->open_for_write(hiewbie_rebuild_host->context);
}

static inline HEM_BYTE *HiewGate_GetMemory(int size)
{
    return size > 0 ? calloc((size_t)size, 1) : NULL;
}

static inline void HiewGate_FreeMemory(void *bytes)
{
    free(bytes);
}

static inline int HiewGate_FileRead(uint64_t offset, int size, HEM_BYTE *bytes)
{
    return hiewbie_rebuild_host->services->read(
        hiewbie_rebuild_host->context, offset, size, bytes);
}

static inline int HiewGate_FileWrite(uint64_t offset, int size, const HEM_BYTE *bytes)
{
    return hiewbie_rebuild_host->services->write(
        hiewbie_rebuild_host->context, offset, size, bytes);
}

static inline int HiewGate_SetErrorMsg(const char *text)
{
    (void)text;
    return -1;
}

#endif
