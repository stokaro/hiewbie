/* SPDX-License-Identifier: MIT */
#include <stdint.h>

static uint8_t bytes[1024];

static void invert(uint8_t *buffer, uint32_t count) {
    for (uint32_t i = 0; i < count; ++i) {
        buffer[i] ^= 0xff;
    }
}

#ifndef COMPONENT
uint32_t abi_version(void) {
    return 1;
}

uint32_t buffer(void) {
    return (uint32_t)(uintptr_t)bytes;
}

uint32_t transform(uint32_t count) {
    if (count > sizeof bytes) {
        return 0;
    }
    invert(bytes, count);
    return count;
}
#else
/*
 * Single-call canonical ABI fixture. A fresh instance owns a fixed input
 * buffer, transforms in place, and returns a separate address/length record.
 */
uint32_t cabi_realloc(uint32_t address, uint32_t old_size, uint32_t alignment,
                      uint32_t size) {
    if (address || old_size || alignment != 1 || size > sizeof bytes) {
        __builtin_trap();
    }
    return (uint32_t)(uintptr_t)bytes;
}

uint32_t propose(uint32_t address, uint32_t count) {
    static uint32_t result[2];
    if (address != (uint32_t)(uintptr_t)bytes || count > sizeof bytes) {
        __builtin_trap();
    }
    invert(bytes, count);
    result[0] = address;
    result[1] = count;
    return (uint32_t)(uintptr_t)result;
}
#endif
