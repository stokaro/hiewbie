#!/usr/bin/env python3
"""Generate deterministic controls for the encoding detection evaluation."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path


def samples():
    sentence = "The lamps by the river flickered at dusk. " * 8
    ascii_bytes = sentence.encode("ascii")
    utf8_bytes = (sentence + "Résumé ready. 地図を開く。").encode()
    yield "empty", "empty", b"", "unknown", None
    yield "ascii-short", "ascii", b"Safe", "ambiguous", None
    yield "ascii-prose", "lamps", ascii_bytes, "ambiguous", None
    yield "utf8-prose", "lamps", utf8_bytes, "text", "utf-8"
    yield "utf8-partial-eof", "lamps", utf8_bytes[:-1], "malformed", None
    for endian, marker in (("le", b"\xff\xfe"), ("be", b"\xfe\xff")):
        profile = f"utf-16{endian}"
        encoded = sentence.encode(f"utf-16-{endian}")
        yield f"{profile}-bom", "lamps", marker + encoded, "text", profile
        yield f"{profile}-no-bom", "lamps", encoded, "text", profile
        yield f"{profile}-odd-bom", "lamps", marker + encoded[:-1], "malformed", profile
    yield "null-padding", "padding", bytes(4096), "binary", None
    yield "ff-padding", "padding", b"\xff" * 4096, "binary", None
    yield "pseudo-random", "random", hashlib.shake_256(b"hiewbie-encoding-controls-v1").digest(4096), "binary", None
    # Normalize gzip's OS field across Python versions and use stored blocks.
    compressed = bytearray(gzip.compress(ascii_bytes, compresslevel=0, mtime=0))
    compressed[9] = 255
    yield "gzip", "lamps", bytes(compressed), "binary", None
    yield "null-delimited-records", "records", b"file-a.csv\0file-b.csv\0notes.txt\0", "binary", None
    yield "elf-signature", "embedded", b"\x7fELF\x02\x01\x01" + bytes(57) + utf8_bytes, "binary", None
    yield "elf-embedded-text", "embedded", utf8_bytes, "text", "utf-8"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory to create for these controls")
    output = parser.parse_args().output
    output.mkdir()

    records = []
    for name, group, content, classification, profile in samples():
        file_name = f"{name}.bin"
        (output / file_name).write_bytes(content)
        records.append({
            "id": name,
            "source_group": group,
            "split": "control",
            "source": "hiewbie-authored",
            "license": "MIT",
            "file": file_name,
            "bytes": len(content),
            "sha256": hashlib.sha256(content).hexdigest(),
            "expected_class": classification,
            "exact_profile": profile,
        })
    manifest = {"schema": 1, "corpus": "hiewbie-encoding-controls-v1", "samples": records}
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
