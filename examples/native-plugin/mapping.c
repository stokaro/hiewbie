#include "hiewbie_native.h"

#include <inttypes.h>
#include <stdio.h>

#if defined(_WIN32)
#include <windows.h>
#else
#include <unistd.h>
#endif

static uint64_t mapping_alignment(void)
{
#if defined(_WIN32)
    SYSTEM_INFO system;
    GetSystemInfo(&system);
    return system.dwAllocationGranularity;
#else
    long page_size = sysconf(_SC_PAGESIZE);
    return page_size > 0 ? (uint64_t)page_size : 0;
#endif
}

uint32_t hiewbie_native_abi_version(void)
{
    return HIEWBIE_NATIVE_ABI_VERSION;
}

int32_t hiewbie_native_analyze(
    const HiewbieNativeInput *input, uint8_t *output, uint32_t capacity)
{
    uint64_t alignment = mapping_alignment();
    if (alignment == 0) {
        return -1;
    }

    uint32_t zeroes = 0;
    for (uint32_t index = 0; index < input->length; ++index) {
        if (input->bytes[index] == 0) {
            ++zeroes;
        }
    }
    int written = snprintf(
        (char *)output, capacity,
        "Snapshot: %" PRIu32 " bytes, %" PRIu32 " zero bytes\n"
        "Offset 0x%" PRIX64 " in a %" PRIu64 "-byte document\n"
        "OS mapping alignment: %" PRIu64 " bytes (%s)",
        input->length, zeroes, input->offset, input->document_length,
        alignment, input->offset % alignment == 0 ? "aligned" : "unaligned");
    return written > 0 && (uint32_t)written < capacity ? written : -2;
}
