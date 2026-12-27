#ifndef HIEWBIE_NATIVE_H
#define HIEWBIE_NATIVE_H

#include <stdint.h>

#if defined(_WIN32)
#define HIEWBIE_NATIVE_EXPORT __declspec(dllexport)
#else
#define HIEWBIE_NATIVE_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define HIEWBIE_NATIVE_ABI_VERSION 1u

typedef struct {
    uint64_t document_length;
    uint64_t offset;
    const uint8_t *bytes;
    uint32_t length;
} HiewbieNativeInput;

HIEWBIE_NATIVE_EXPORT uint32_t hiewbie_native_abi_version(void);

/* Return the number of UTF-8 bytes written, excluding a NUL, or a negative
 * status. The host owns both buffers. Keep neither pointer after returning. */
HIEWBIE_NATIVE_EXPORT int32_t hiewbie_native_analyze(
    const HiewbieNativeInput *input, uint8_t *output, uint32_t capacity);

#ifdef __cplusplus
}
#endif

#endif
