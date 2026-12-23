#!/usr/bin/env python3
"""Build data/magic/magic.txt from the magic files of the file(1) sources.

Usage:
    python3 -I scripts/update_magic_database.py FILE_SOURCE VERSION COMMIT
    python3 -I scripts/update_magic_database.py --check FILE_SOURCE

FILE_SOURCE is an unpacked source tree of https://github.com/file/file. The
output keeps the rules and their strength lines byte for byte. It drops MIME
types, extensions, Apple types and comments, except comments that hold a
copyright notice.
"""

import argparse
import hashlib
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = ROOT / "data" / "magic"
COPYRIGHT = re.compile(rb"copyright \(c\)", re.IGNORECASE)
DROPPED = (b"!:mime", b"!:ext", b"!:apple")


def comment_block(block):
    """Return a comment block that must stay, without its ruler lines."""
    if not any(COPYRIGHT.search(line) for line in block):
        return []
    return [line for line in block if line.strip(b"#- \t")]


def strip(source):
    kept, block = [], []
    for line in source.split(b"\n"):
        line = line.rstrip(b"\r")
        if line.startswith(b"#"):
            block.append(line)
            continue
        kept += comment_block(block)
        block = []
        if line.strip() and not line.startswith(DROPPED):
            kept.append(line)
    return kept + comment_block(block)


def build(tree):
    files = sorted((tree / "magic" / "Magdir").iterdir())
    digest = hashlib.sha256()
    lines = [b"# Rules of the file(1) magic database, without comments."]
    lines += [b"# See README.md and COPYING in this directory."]
    for path in files:
        data = path.read_bytes()
        digest.update(path.name.encode() + b"\0" + data)
        rules = strip(data)
        if rules:
            lines += [b"#: " + path.name.encode(), *rules]
    text = b"\n".join(lines) + b"\n"
    text.decode("utf-8")
    return text, digest.hexdigest(), len(files)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true")
    parser.add_argument("tree", type=pathlib.Path)
    parser.add_argument("version", nargs="?")
    parser.add_argument("commit", nargs="?")
    options = parser.parse_args()
    text, digest, count = build(options.tree)
    manifest_path = TARGET / "manifest.json"
    if options.check:
        manifest = json.loads(manifest_path.read_text())
        same = (TARGET / "magic.txt").read_bytes() == text
        if not same or manifest["sources_sha256"] != digest:
            sys.exit("data/magic does not match the source tree")
        print("data/magic matches the source tree")
        return
    if not options.version or not options.commit:
        parser.error("VERSION and COMMIT are required")
    manifest = {
        "project": "https://github.com/file/file",
        "version": options.version,
        "commit": options.commit,
        "source_files": count,
        "sources_sha256": digest,
        "magic_txt_sha256": hashlib.sha256(text).hexdigest(),
    }
    TARGET.mkdir(parents=True, exist_ok=True)
    (TARGET / "magic.txt").write_bytes(text)
    (TARGET / "COPYING").write_bytes((options.tree / "COPYING").read_bytes())
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{count} files, {len(text)} bytes")


if __name__ == "__main__":
    main()
