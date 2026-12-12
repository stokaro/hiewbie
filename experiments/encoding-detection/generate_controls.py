#!/usr/bin/env python3
"""Generate deterministic controls for the encoding detection evaluation."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path
import struct
import zlib


def samples():
    sentence = "The lamps by the river flickered at dusk. " * 8
    ascii_bytes = sentence.encode("ascii")
    utf8_bytes = (sentence + "Résumé ready. 地図を開く。").encode()
    yield "empty", "empty", b"", "unknown", None, True
    yield "ascii-short", "ascii", b"Safe", "ambiguous", None, True
    yield "ascii-prose", "lamps", ascii_bytes, "ambiguous", None, True
    yield "utf8-prose", "lamps", utf8_bytes, "text", "utf-8", True
    yield "utf8-partial-eof", "lamps", utf8_bytes[:-1], "malformed", None, True
    yield "utf8-partial-sample", "lamps", utf8_bytes[:-1], "text", "utf-8", False
    for endian, marker in (("le", b"\xff\xfe"), ("be", b"\xfe\xff")):
        profile = f"utf-16{endian}"
        encoded = sentence.encode(f"utf-16-{endian}")
        yield f"{profile}-bom", "lamps", marker + encoded, "text", profile, True
        yield f"{profile}-no-bom", "lamps", encoded, "text", profile, True
        yield f"{profile}-odd-bom", "lamps", marker + encoded[:-1], "malformed", profile, True
    yield "utf32le-bom", "lamps", b"\xff\xfe\0\0" + sentence.encode("utf-32-le"), "text", "utf-32le", True
    yield "utf32le-bom-prefix", "lamps", b"\xff\xfe", "unknown", None, False
    yield "null-padding", "padding", bytes(4096), "binary", None, True
    yield "ff-padding", "padding", b"\xff" * 4096, "binary", None, True
    random_bytes = hashlib.shake_256(b"hiewbie-encoding-controls-v1").digest(4096)
    yield "pseudo-random", "random", random_bytes, "binary", None, True
    # Normalize gzip's OS field across Python versions and use stored blocks.
    compressed = bytearray(gzip.compress(ascii_bytes, compresslevel=0, mtime=0))
    compressed[9] = 255
    yield "gzip", "lamps", bytes(compressed), "binary", None, True
    yield "null-delimited-records", "records", b"file-a.csv\0file-b.csv\0notes.txt\0", "binary", None, True
    yield "elf-signature", "embedded", b"\x7fELF\x02\x01\x01" + bytes(57) + utf8_bytes, "binary", None, True
    yield "elf-embedded-text", "embedded", utf8_bytes, "text", "utf-8", True


def binary_corpus(version):
    # Prefixes and derived streams inherit the source's split. Each release
    # of the cohort uses its own original text, seeds, and opaque byte labels.
    if version == "v2":
        fixtures = (
            (b"grid", "Wind moved across the open field. ", b"MZ", "zlib"),
            (b"tide", "By dawn the shoreline was empty. ", b"\x7fELF\x02\x01\x01", "gzip"),
        )
    else:
        fixtures = (
            (b"mill", "Clay settled at the bottom of the jar. ", b"\x89PNG\r\n\x1a\n", "gzip"),
            (b"ford", "The mill stood still under afternoon clouds. ", b"%PDF-1.6\n", "zlib"),
        )
    identity = f"hiewbie-binary-{version}".encode("ascii")
    for split, (salt, sentence, container, compression) in zip(
        ("binary-calibration", "binary-holdout"), fixtures, strict=True,
    ):
        text = (sentence * 120).encode("ascii")
        noise = hashlib.shake_256(identity + b"-random-" + salt).digest(4096)
        mask = hashlib.shake_256(identity + b"-mask-" + salt).digest(len(text))
        cipherlike = bytes(value ^ key for value, key in zip(text, mask, strict=True))
        if compression == "zlib":
            compressed = zlib.compress(text, level=0)
        else:
            gzip_bytes = bytearray(gzip.compress(text, compresslevel=0, mtime=0))
            gzip_bytes[9] = 255
            compressed = bytes(gzip_bytes)
        # Fixed-size little-endian records and NUL-terminated names mix binary
        # fields, ASCII runs and non-ASCII bytes that can look like legacy text.
        records = b"".join(
            struct.pack("<IHB", 0xC0FFEE00 + index, index * 19, 0x80 + index % 32)
            + f"{salt.decode('ascii')}-{index:03d}.dat\0".encode("ascii")
            for index in range(120)
        )
        # Flash-like padding has long uniform spans but also a nonzero header
        # and a short payload. The byte pattern differs across the two splits.
        padding = (b"\xff" if split == "binary-calibration" else b"\x00") * 4096
        padded = salt + padding[4:1024] + noise[:128] + padding[1152:]
        signed = container + bytes(64 - len(container)) + noise[:4032]
        signature_family = "executable-signature" if version == "v2" else "container-signature"
        streams = [
            ("random", "noise-source", noise), ("encrypted-like", "text-source", cipherlike),
            ("compressed", "text-source", compressed), ("structured-records", "record-source", records),
            ("padding", "noise-source", padded), (signature_family, "noise-source", signed),
        ]
        prefixes = [("short", 64), ("prefix", 256)]
        if version == "v3":
            prefixes.append(("long-prefix", 768))
            # A headerless 64 by 64 indexed raster with no NUL bytes or known
            # file signature. Palette indices occupy printable and high bytes.
            raster = bytes(32 + ((x * salt[0] + y * salt[1]) % 192) for y in range(64) for x in range(64))
            streams.append(("raster-index", "raster-source", raster))
        for family, original, content in streams:
            source_group = f"{split}-{original}" if version == "v2" else f"v3-{split}-{original}"
            for label, length in (*prefixes, ("complete", len(content))):
                yield split, (
                    f"{split}-{family}-{label}", source_group, content[:length],
                    "binary", None, length == len(content),
                )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory to create for these controls")
    version_choice = parser.add_mutually_exclusive_group()
    version_choice.add_argument("--binary-v2", dest="version", action="store_const", const="v2", help="add the original binary calibration and holdout sets")
    version_choice.add_argument("--binary-v3", dest="version", action="store_const", const="v3", help="add the independent v3 binary control sets")
    args = parser.parse_args()
    output = args.output
    output.mkdir()

    inputs = [("control", sample) for sample in samples()]
    if args.version:
        inputs.extend(binary_corpus(args.version))
    records = []
    for split, (name, group, content, classification, profile, complete) in inputs:
        file_name = f"{name}.bin"
        (output / file_name).write_bytes(content)
        records.append({
            "id": name,
            "source_group": group,
            "split": split,
            "source": "hiewbie-authored",
            "license": "MIT",
            "file": file_name,
            "bytes": len(content),
            "sha256": hashlib.sha256(content).hexdigest(),
            "complete_sample": complete,
            "expected_class": classification,
            "exact_profile": profile,
        })
    version = args.version or "v1"
    manifest = {"schema": 1, "corpus": f"hiewbie-encoding-controls-{version}", "samples": records}
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
