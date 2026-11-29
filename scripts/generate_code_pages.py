#!/usr/bin/env python3
"""Pack Windows UCM conversion tables from the pinned ICU data checkout."""

import argparse
import re
import struct
from pathlib import Path


FILE_NAME = re.compile(r"windows-(\d+)-[^.]+\.ucm")
MAPPING = re.compile(r"<U([0-9A-Fa-f]+)>\s+((?:\\x[0-9A-Fa-f]{2})+)\s+\|([014])")
SUBSTITUTE = re.compile(r"^<subchar>\s+((?:\\x[0-9A-Fa-f]{2})+)", re.MULTILINE)


def encoded_value(raw):
    octets = bytes.fromhex(raw.replace("\\x", ""))
    if len(octets) > 2 or len(octets) == 2 and octets[0] == 0:
        raise ValueError(f"unsupported {raw} in Windows UCM input")
    return int.from_bytes(octets, "big")


def read_page(path):
    source = path.read_text(encoding="latin-1")
    substitute = SUBSTITUTE.search(source)
    fallback = encoded_value(substitute[1]) if substitute else ord("?")
    # Store the first Unicode-to-byte fallback unless a roundtrip exists.
    records = {}
    for line in source.splitlines():
        match = MAPPING.match(line)
        if match:
            point, raw, precision = match.groups()
            point = int(point, 16)
            encoded = encoded_value(raw)
            if point not in records or precision == "0":
                records[point] = encoded
    if not records:
        raise ValueError(f"{path} has no Unicode-to-byte records")
    body = b"".join(struct.pack("<HH", *pair) for pair in sorted(records.items()))
    return fallback, body


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ucm_directory", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    files = {}
    for path in args.ucm_directory.glob("windows-*.ucm"):
        if match := FILE_NAME.fullmatch(path.name):
            page = int(match[1])
            if page in files:
                raise ValueError(f"duplicate Windows code page {page}")
            files[page] = path
    if len(files) != 117:
        raise ValueError(f"expected 117 Windows UCM files from the pinned source, found {len(files)}")

    directory = bytearray()
    body = bytearray()
    for page, path in sorted(files.items()):
        fallback, records = read_page(path)
        body.extend(records)
        directory.extend(struct.pack("<HHI", page, fallback, len(body)))
    args.output.write_bytes(struct.pack("<H", len(files)) + directory + body)


if __name__ == "__main__":
    main()
