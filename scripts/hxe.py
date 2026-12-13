"""Inspect HXE metadata and encode independent test fixtures.

Production packaging uses ``cargo xtask extension pack`` and the shared Rust
reader. This small, independent encoder lets Python acceptance scenarios make
their own artifacts; it is not an application loader or a legacy converter.
"""

from __future__ import annotations

from pathlib import Path


MAGIC = b"\x00asm\x01\x00\x00\x00"
SECTION = b"hiewbie.manifest"
MAX_MANIFEST_BYTES = 4096


def _u32(data: bytes, offset: int) -> tuple[int, int]:
    value = 0
    for shift in range(0, 35, 7):
        if offset >= len(data):
            raise ValueError("truncated Wasm section length")
        byte = data[offset]
        offset += 1
        if shift == 28 and byte & 0xF0:
            raise ValueError("Wasm section length exceeds u32")
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, offset
    raise ValueError("invalid Wasm section length")


def _leb(value: int) -> bytes:
    result = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        result.append(byte | (0x80 if value else 0))
        if not value:
            return bytes(result)


def _sections(data: bytes):
    if not data.startswith(MAGIC):
        raise ValueError("expected binary HXE; rebuild the old text extension")
    offset = len(MAGIC)
    while offset < len(data):
        start = offset
        section_id = data[offset]
        length, payload = _u32(data, offset + 1)
        end = payload + length
        if end > len(data):
            raise ValueError("truncated Wasm section")
        name, contents = b"", payload
        if section_id == 0:
            name_length, contents = _u32(data, payload)
            name_end = contents + name_length
            if name_end > end:
                raise ValueError("truncated Wasm custom section name")
            name = data[contents:name_end]
            name.decode("utf-8")
            contents = name_end
        yield section_id, name, start, end, contents
        offset = end


def manifest_bytes(data: bytes) -> bytes:
    found = [data[contents:end] for _, name, _, end, contents in _sections(data)
             if name == SECTION]
    if len(found) != 1:
        raise ValueError("HXE needs exactly one hiewbie.manifest section")
    if not found[0] or len(found[0]) > MAX_MANIFEST_BYTES:
        raise ValueError("HXE manifest is empty or exceeds its size limit")
    return found[0]


def manifest(path: Path) -> str:
    return manifest_bytes(path.read_bytes()).decode("utf-8")


def fields(path: Path) -> tuple[int, dict[str, list[str]]]:
    lines = manifest(path).splitlines()
    if not lines or lines[0] != "hiewbie-extension 4":
        raise ValueError(f"{path}: unsupported embedded manifest schema")
    result: dict[str, list[str]] = {}
    for line in lines[1:]:
        if "=" not in line:
            raise ValueError(f"{path}: invalid manifest field")
        key, value = line.split("=", 1)
        result.setdefault(key, []).append(value)
    if result.get("kind") not in (["plugin"], ["operation"], ["key-map"]):
        raise ValueError(f"{path}: unsupported extension kind")
    if "module" in result or "sha256" in result:
        raise ValueError(f"{path}: embedded metadata cannot name a companion module or self hash")
    return 4, result


def module_bytes(data: bytes) -> bytes:
    """Explicitly extract the original module for fixture repackaging."""
    manifest_bytes(data)
    return MAGIC + b"".join(data[start:end] for _, name, start, end, _ in _sections(data)
                             if name != SECTION)


def pack_fixture(metadata: str, module: bytes | None = None) -> bytes:
    """Encode a fixture independently of the Rust packer; no guest executes."""
    module = MAGIC if module is None else module
    if any(name == SECTION for _, name, _, _, _ in _sections(module)):
        raise ValueError("module already contains hiewbie.manifest")
    encoded = metadata.encode("utf-8")
    contents = _leb(len(SECTION)) + SECTION + encoded
    return module + b"\x00" + _leb(len(contents)) + contents
