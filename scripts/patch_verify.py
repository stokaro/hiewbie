#!/usr/bin/env python3
"""Verify a hiewbie-patch v1 stream and reproduce it into a NEW output file.

The source is never opened for writing. Neither a failed verification nor an
existing/racing output path is overwritten. See docs/patch-format.md.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from typing import BinaryIO, Iterator


CHUNK_BYTES = 64 * 1024
MAX_LINE_BYTES = 2 * CHUNK_BYTES + 1024
MAX_RANGES = 65_536
MAX_U64 = (1 << 64) - 1


class PatchError(ValueError):
    """The patch or source does not satisfy the versioned format."""


def _unique_object(pairs: list[tuple[str, object]]) -> dict:
    result: dict = {}
    for key, value in pairs:
        if key in result:
            raise PatchError(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def _records(stream: BinaryIO) -> Iterator[dict]:
    while True:
        line = stream.readline(MAX_LINE_BYTES + 1)
        if not line:
            return
        if len(line) > MAX_LINE_BYTES or not line.endswith(b"\n"):
            raise PatchError("oversized or unterminated JSON line")
        try:
            value = json.loads(line.decode("utf-8"), object_pairs_hook=_unique_object)
        except PatchError:
            raise
        except (UnicodeError, ValueError, RecursionError) as error:
            raise PatchError("invalid JSON record") from error
        if not isinstance(value, dict):
            raise PatchError("each JSON line must be an object")
        yield value


def _next(records: Iterator[dict]) -> dict:
    try:
        return next(records)
    except StopIteration as error:
        raise PatchError("truncated patch stream") from error


def _fields(record: dict, kind: str, fields: set[str]) -> None:
    if record.get("type") != kind or set(record) != fields | {"type"}:
        raise PatchError(f"invalid {kind} record or unexpected fields")


def _number(record: dict, key: str) -> int:
    value = record[key]
    if type(value) is not int or not 0 <= value <= MAX_U64:
        raise PatchError(f"{key} must be an unsigned 64-bit integer")
    return value


def _hash(record: dict, key: str) -> str:
    value = record[key]
    if not isinstance(value, str) or re.fullmatch(r"[0-9a-f]{64}", value) is None:
        raise PatchError(f"{key} must be a lowercase SHA-256 digest")
    return value


def _stamp(stream: BinaryIO) -> tuple[int, ...]:
    info = os.fstat(stream.fileno())
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def _open_regular(path: Path) -> BinaryIO:
    # O_NONBLOCK prevents a substituted FIFO from blocking before fstat on Unix.
    if not stat.S_ISREG(path.stat().st_mode):
        raise PatchError("source and patch inputs must be regular files")
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_BINARY", 0)
    descriptor = os.open(path, flags)
    try:
        if not stat.S_ISREG(os.fstat(descriptor).st_mode):
            raise PatchError("source and patch inputs must be regular files")
        return os.fdopen(descriptor, "rb")
    except BaseException:
        os.close(descriptor)
        raise


def _consume(
    source: BinaryIO,
    length: int,
    source_hash,
    *,
    output: BinaryIO | None = None,
    target_hash=None,
    range_hash=None,
) -> None:
    """Consume exact source bytes with one bounded buffer, optionally copying."""
    remaining = length
    while remaining:
        data = source.read(min(remaining, CHUNK_BYTES))
        if not data:
            raise PatchError("source ended before its declared length")
        source_hash.update(data)
        if range_hash is not None:
            range_hash.update(data)
        if output is not None:
            output.write(data)
            target_hash.update(data)
        remaining -= len(data)


def _reconstruct(
    records: Iterator[dict], source: BinaryIO, output: BinaryIO, header: dict
) -> dict:
    source_length = _number(header, "source_length")
    target_length = _number(header, "target_length")
    source_hash = hashlib.sha256()
    target_hash = hashlib.sha256()
    source_at = target_at = ranges = 0
    while True:
        record = _next(records)
        if record.get("type") == "end":
            _fields(record, "end", {"ranges", "target_sha256"})
            if _number(record, "ranges") != ranges:
                raise PatchError("footer range count does not match the patch")
            tail = source_length - source_at
            if target_at + tail != target_length:
                raise PatchError("source and target tails do not match their lengths")
            _consume(source, tail, source_hash, output=output, target_hash=target_hash)
            if source.read(1) or source_hash.hexdigest() != _hash(header, "source_sha256"):
                raise PatchError("source changed while reproducing the patch")
            if target_hash.hexdigest() != _hash(record, "target_sha256"):
                raise PatchError("reproduced target SHA-256 does not match the patch")
            if next(records, None) is not None:
                raise PatchError("unexpected record after the footer")
            return {"ranges": ranges, "bytes": target_length, "sha256": target_hash.hexdigest()}

        _fields(record, "range", {
            "source_offset", "source_length", "target_offset", "target_length", "source_sha256"
        })
        ranges += 1
        if ranges > MAX_RANGES:
            raise PatchError("too many patch ranges")
        old_at, old_length = _number(record, "source_offset"), _number(record, "source_length")
        new_at, new_length = _number(record, "target_offset"), _number(record, "target_length")
        if old_length == 0 and new_length == 0:
            raise PatchError("empty patch range")
        if old_at < source_at or old_at + old_length > source_length:
            raise PatchError("overlapping, unordered, or out-of-bounds source range")
        gap = old_at - source_at
        if new_at != target_at + gap or new_at + new_length > target_length:
            raise PatchError("inconsistent target range or unchanged gap")
        _consume(source, gap, source_hash, output=output, target_hash=target_hash)
        expected_hash = hashlib.sha256()
        _consume(source, old_length, source_hash, range_hash=expected_hash)
        if expected_hash.hexdigest() != _hash(record, "source_sha256"):
            raise PatchError("original-byte precondition does not match the source range")
        written = 0
        while written < new_length:
            data = _next(records)
            _fields(data, "data", {"target_offset", "hex"})
            if _number(data, "target_offset") != new_at + written:
                raise PatchError("replacement chunks are not contiguous")
            encoded = data["hex"]
            if (
                not isinstance(encoded, str)
                or not 0 < len(encoded) <= 2 * CHUNK_BYTES
                or len(encoded) % 2
                or re.fullmatch(r"[0-9a-f]+", encoded) is None
            ):
                raise PatchError("replacement data must be bounded, nonempty lowercase hex")
            payload = bytes.fromhex(encoded)
            if len(payload) > new_length - written:
                raise PatchError("replacement data exceeds its declared range")
            output.write(payload)
            target_hash.update(payload)
            written += len(payload)
        source_at = old_at + old_length
        target_at = new_at + new_length


def apply_patch(source_path: Path, patch_path: Path, output_path: Path) -> dict:
    """Verify source/schema/hashes before publishing a complete new output.

    Publication uses a same-directory hard link, which atomically refuses an
    existing output. The staging file is removed on every exit path. Both reads
    of the original source are hashed, so changes during reconstruction cannot
    silently bind a result to the earlier source hash.
    """
    if os.path.lexists(output_path):
        raise PatchError("output already exists; choose a new path")
    temporary: Path | None = None
    try:
        with _open_regular(source_path) as source, _open_regular(patch_path) as patch:
            stamp = _stamp(source)
            patch_stamp = _stamp(patch)
            records = _records(patch)
            header = _next(records)
            _fields(header, "header", {
                "format", "version", "source_length", "target_length", "source_sha256"
            })
            if header["format"] != "hiewbie-patch" or _number(header, "version") != 1:
                raise PatchError("unsupported patch format or version")
            source_length = _number(header, "source_length")
            _number(header, "target_length")
            if source_length != stamp[2]:
                raise PatchError("source length does not match the patch")
            digest = hashlib.sha256()
            _consume(source, source_length, digest)
            if source.read(1) or digest.hexdigest() != _hash(header, "source_sha256"):
                raise PatchError("source SHA-256 does not match the patch")
            if _stamp(source) != stamp:
                raise PatchError("source changed while verifying its SHA-256")
            source.seek(0)
            with tempfile.NamedTemporaryFile(
                dir=output_path.parent, prefix=".hiewbie-patch-verify-", delete=False
            ) as staging:
                temporary = Path(staging.name)
                result = _reconstruct(records, source, staging, header)
                staging.flush()
                os.fsync(staging.fileno())
                staged_stamp = _stamp(staging)
                staging.seek(0)
                staged_hash = hashlib.sha256()
                _consume(staging, result["bytes"], staged_hash)
                if staging.read(1) or staged_hash.hexdigest() != result["sha256"]:
                    raise PatchError("temporary output bytes changed before publication")
                if _stamp(staging) != staged_stamp:
                    raise PatchError("temporary output changed during final verification")
                if _stamp(source) != stamp or not os.path.samestat(
                    os.fstat(source.fileno()), source_path.stat()
                ):
                    raise PatchError("source changed or was replaced before publication")
                if _stamp(patch) != patch_stamp or not os.path.samestat(
                    os.fstat(patch.fileno()), patch_path.stat()
                ):
                    raise PatchError("patch changed or was replaced before publication")
                staged_info = os.fstat(staging.fileno())
                named_info = temporary.lstat()
                if not stat.S_ISREG(named_info.st_mode) or not os.path.samestat(staged_info, named_info):
                    raise PatchError("temporary output path was replaced before publication")
                os.link(temporary, output_path)
            return result
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("patch", type=Path)
    parser.add_argument("output", type=Path, help="new file; never overwrite an existing path")
    options = parser.parse_args()
    try:
        result = apply_patch(options.source, options.patch, options.output)
    except (PatchError, OSError) as error:
        print(f"Patch verification failed: {error}", file=sys.stderr)
        return 1
    print(f"Verified {result['ranges']} ranges; wrote {result['bytes']} bytes; SHA-256 {result['sha256']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
