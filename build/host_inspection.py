#!/usr/bin/env python3
"""Build original TEST-006 images without using hiewbie or a target toolchain."""

import shutil
import struct
import sys
from pathlib import Path


def pe32():
    """i386 PE32. The entry is in the last 16 bytes of .text."""
    data = bytearray(0x400)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    struct.pack_into("<4sHHIIIHH", data, 0x80, b"PE\0\0", 0x14C, 1, 0, 0, 0, 224, 0x102)
    header = 0x98
    struct.pack_into("<H", data, header, 0x10B)
    struct.pack_into("<I", data, header + 4, 0x200)
    struct.pack_into("<6I", data, header + 16, 0x11F0, 0x1000, 0, 0x400000, 0x1000, 0x200)
    struct.pack_into("<HH", data, header + 40, 6, 0)
    struct.pack_into("<HH", data, header + 48, 6, 0)
    struct.pack_into("<II", data, header + 56, 0x2000, 0x200)
    struct.pack_into("<H", data, header + 68, 3)
    struct.pack_into("<6I", data, header + 72, 0x100000, 0x1000, 0x100000, 0x1000, 0, 1)
    struct.pack_into("<8sIIIIIIHHI", data, header + 224, b".text", 0x200, 0x1000,
                     0x200, 0x200, 0, 0, 0, 0, 0x60000020)
    data[0x3F0:0x3F8] = bytes.fromhex("B8 2A 00 00 00 C3 90 90")
    return data


def macho():
    """Thin arm64 Mach-O with LC_SEGMENT_64 and LC_MAIN above 4 GiB."""
    data = bytearray(0x108)
    struct.pack_into("<8I", data, 0, 0xFEEDFACF, 0x0100000C, 0, 2, 2, 96, 1, 0)
    struct.pack_into("<II16sQQQQIIII", data, 32, 0x19, 72, b"__TEXT", 0x100000000,
                     0x4000, 0, len(data), 5, 5, 0, 0)
    struct.pack_into("<IIQQ", data, 104, 0x80000028, 24, 0x100, 0)
    data[0x100:] = bytes.fromhex("40 05 80 52 C0 03 5F D6")
    return data


def elf64():
    """Little-endian x86-64 ELF, one executable PT_LOAD with a zero-fill tail."""
    data = bytearray(0x88)
    struct.pack_into("<16sHHIQQQIHHHHHH", data, 0, b"\x7fELF\x02\x01\x01",
                     2, 62, 1, 0x400080, 64, 0, 0, 64, 56, 1, 64, 0, 0)
    struct.pack_into("<IIQQQQQQ", data, 64, 1, 5, 0, 0x400000, 0x400000, len(data), 0x100, 0x1000)
    data[0x80:] = bytes.fromhex("B8 35 00 00 00 C3 90 90")
    return data


def prepare(directory):
    directory.mkdir()
    for name, image in (("pe32", pe32()), ("macho", macho()), ("elf64", elf64())):
        (directory / (name + ".bin")).write_bytes(image)
    for name in ("host-inspection.txt", "host-inspection.sh"):
        shutil.copyfile(Path(__file__).with_name(name), directory / name)


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))
