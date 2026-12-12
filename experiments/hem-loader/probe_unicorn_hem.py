#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run one hash-pinned original HEM in a bounded x86 research guest.

This probe is not a general HEM loader, a production sandbox, or a runtime
dependency of hiewbie. It accepts only PeEntryPointHere 1.05 and gives the
guest access only to a synthetic in-memory PE document through six HiewGate
operations. The original DLL must be obtained separately from the official
HIEW catalog.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import resource
import statistics
import struct
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any


EXPECTED_SHA256 = "8b8c67b8f59d6b814ce1b4b5838f7dc6a064f08186e3a18508e2196bd77f7b47"
SOURCE_URL = "https://www.hiew.ru/files/PeEntryPointHere105.zip"
MAX_MODULE_BYTES = 64 * 1024
STACK = 0x300000
SCRATCH = 0x400000
GATE = 0x500000
STOP = GATE + 0x100
PAGE = 0x1000
REGION = 0x10000
HANDLE = 1
CALL_WALL_SECONDS = 2.0
EMU_SEGMENT_TIMEOUT_US = 250_000
EMU_SEGMENT_INSTRUCTIONS = 100_000
MAX_GATE_TRANSITIONS = 64
GATES = {
    1: "GetData",
    5: "FileOpenForWrite",
    6: "FileRead",
    7: "FileWrite",
    8: "Message",
    21: "Global2Local",
}


@dataclass(frozen=True)
class UnicornBindings:
    module: Any
    pefile: Any
    uc_type: Any
    arch_x86: int
    mode_32: int
    hook_code: int
    reg_eax: int
    reg_esp: int
    reg_eip: int


def load_bindings() -> UnicornBindings:
    """Import the opt-in experiment dependencies only when the probe runs."""
    try:
        import pefile  # type: ignore[import-not-found]
        import unicorn  # type: ignore[import-not-found]
        from unicorn import UC_ARCH_X86, UC_HOOK_CODE, UC_MODE_32, Uc
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
    except ImportError as error:
        raise RuntimeError(
            "install experiments/hem-loader/unicorn-requirements.txt in an "
            "isolated environment before running this probe"
        ) from error
    return UnicornBindings(
        module=unicorn,
        pefile=pefile,
        uc_type=Uc,
        arch_x86=UC_ARCH_X86,
        mode_32=UC_MODE_32,
        hook_code=UC_HOOK_CODE,
        reg_eax=UC_X86_REG_EAX,
        reg_esp=UC_X86_REG_ESP,
        reg_eip=UC_X86_REG_EIP,
    )


def pack32(value: int) -> bytes:
    return struct.pack("<I", value & 0xFFFFFFFF)


def signed32(value: int) -> int:
    return struct.unpack("<i", pack32(value))[0]


def percentile95(values: list[float]) -> float:
    if not values:
        raise ValueError("a percentile needs at least one sample")
    return sorted(values)[int((len(values) - 1) * 0.95)]


def normalize_peak_rss_bytes(value: int, system: str) -> int:
    """Normalize getrusage's platform-specific maximum resident-set unit."""
    if value < 0:
        raise ValueError("peak RSS cannot be negative")
    return value if system == "Darwin" else value * 1024


def process_peak_rss_bytes() -> int:
    usage = resource.getrusage(resource.RUSAGE_SELF)
    return normalize_peak_rss_bytes(int(usage.ru_maxrss), platform.system())


def read_verified_module(path: Path) -> bytes:
    with path.open("rb") as source:
        data = source.read(MAX_MODULE_BYTES + 1)
    if len(data) > MAX_MODULE_BYTES:
        raise ValueError(f"module exceeds the {MAX_MODULE_BYTES}-byte research limit")
    digest = hashlib.sha256(data).hexdigest()
    if digest != EXPECTED_SHA256:
        raise ValueError("only the hash-pinned PeEntryPointHere 1.05 DLL is accepted")
    return data


def fixture(pe64: bool = False) -> bytearray:
    """Build the inert PE document that the guest edits but never executes."""
    data = bytearray(0x400)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    data[0x80:0x84] = b"PE\0\0"
    optional_size = 0xF0 if pe64 else 0xE0
    struct.pack_into(
        "<HHIIIHH",
        data,
        0x84,
        0x8664 if pe64 else 0x14C,
        1,
        0,
        0,
        0,
        optional_size,
        0x102,
    )
    optional = 0x98
    struct.pack_into("<H", data, optional, 0x20B if pe64 else 0x10B)
    struct.pack_into("<I", data, optional + 16, 0x1000)
    if pe64:
        struct.pack_into("<Q", data, optional + 24, 0x140000000)
    else:
        struct.pack_into("<I", data, optional + 28, 0x400000)
    struct.pack_into("<II", data, optional + 32, 0x1000, 0x200)
    struct.pack_into("<II", data, optional + 56, 0x2000, 0x200)
    struct.pack_into("<H", data, optional + 68, 3)
    section = optional + optional_size
    data[section : section + 8] = b".text\0\0\0"
    struct.pack_into("<IIII", data, section + 8, 0x200, 0x1000, 0x200, 0x200)
    struct.pack_into("<I", data, section + 36, 0x60000020)
    return data


class Probe:
    def __init__(
        self,
        dll: bytes,
        load_base: int,
        bindings: UnicornBindings,
        scheduling: str = "all-gates",
    ) -> None:
        started = time.perf_counter_ns()
        self.bindings = bindings
        pe = bindings.pefile.PE(data=dll)
        if pe.FILE_HEADER.Machine != 0x14C or pe.OPTIONAL_HEADER.Magic != 0x10B:
            raise ValueError("expected an x86 PE32 module")
        if getattr(pe, "DIRECTORY_ENTRY_IMPORT", []):
            raise ValueError("this probe implements no Win32 imports")
        self.preferred_base = pe.OPTIONAL_HEADER.ImageBase
        self.base = load_base
        self.scheduling = scheduling
        self.pending_error: Exception | None = None
        self.image_size = (pe.OPTIONAL_HEADER.SizeOfImage + PAGE - 1) & -PAGE
        exports = {symbol.name: symbol.address for symbol in pe.DIRECTORY_ENTRY_EXPORT.symbols}
        self.load_entry = load_base + exports[b"Hem_Load"]
        self.dll_entry = load_base + pe.OPTIONAL_HEADER.AddressOfEntryPoint
        if load_base != self.preferred_base:
            pe.relocate_image(load_base)
        mapped = pe.get_memory_mapped_image()
        self.uc = bindings.uc_type(bindings.arch_x86, bindings.mode_32)
        self.uc.mem_map(load_base, self.image_size)
        self.uc.mem_write(load_base, mapped)
        self.uc.mem_map(STACK, REGION)
        self.uc.mem_map(SCRATCH, REGION)
        self.uc.mem_map(GATE, PAGE)
        self.uc.mem_write(GATE, b"\xC3")
        self.uc.hook_add(bindings.hook_code, self.pause_at_gate, begin=GATE, end=GATE)
        self.events: list[dict[str, Any]] = []
        self.document = fixture()
        self.answer = "Y"
        self.readonly = False
        self.pe64 = False
        self.cursor = 0x240
        self.write_open = False
        self.call_tag = SCRATCH + 0x1000
        self.in_lifecycle = True
        attached = self.call(self.dll_entry, [self.base, 1, 0])
        if attached != 1:
            raise AssertionError(f"DLL_PROCESS_ATTACH returned {attached}")
        info = bytearray(296)
        struct.pack_into("<I4BII", info, 0, 296, 0, 54, 8, 63, GATE, HANDLE)
        name = b"PeEntryPointHere.hem\0"
        info[16 : 16 + len(name)] = name
        self.uc.mem_write(SCRATCH, bytes(info))
        loaded = self.call(self.load_entry, [SCRATCH])
        if loaded != 0:
            raise AssertionError(f"Hem_Load returned {loaded}")
        metadata = self.u32(SCRATCH + 276)
        self.entry = self.u32(metadata + 20)
        self.unload = self.u32(metadata + 24)
        self.name = self.cstr(metadata + 64, 60)
        self.in_lifecycle = False
        self.setup_us = (time.perf_counter_ns() - started) / 1000

    def u32(self, address: int) -> int:
        return struct.unpack("<I", self.uc.mem_read(address, 4))[0]

    def u64(self, address: int) -> int:
        return struct.unpack("<Q", self.uc.mem_read(address, 8))[0]

    def cstr(self, address: int, limit: int = 1024) -> str:
        if not address:
            return ""
        result = bytearray()
        for index in range(limit):
            value = bytes(self.uc.mem_read(address + index, 1))
            if value == b"\0":
                return result.decode("cp1252", errors="replace")
            result.extend(value)
        raise ValueError("unterminated guest string")

    def pause_at_gate(self, uc: Any, _address: int, _size: int, _user_data: Any) -> None:
        if self.scheduling == "ui-only":
            try:
                stack = self.uc.reg_read(self.bindings.reg_esp)
                tag = self.u32(stack + 4)
                if self.in_lifecycle:
                    raise RuntimeError("unexpected gateway call during initialization")
                if self.u32(tag + 4) != 8:
                    value = self.dispatch(tag)
                    self.uc.reg_write(self.bindings.reg_eax, value & 0xFFFFFFFF)
                    return
            except Exception as error:  # noqa: BLE001 - delivered after emulation stops
                self.pending_error = error
        uc.emu_stop()

    def call(self, address: int, arguments: list[int]) -> int:
        self.pending_error = None
        stack = STACK + REGION - 0x100 - 4 * (len(arguments) + 1)
        self.uc.mem_write(stack, pack32(STOP) + b"".join(pack32(value) for value in arguments))
        self.uc.reg_write(self.bindings.reg_esp, stack)
        self.uc.reg_write(self.bindings.reg_eip, address)
        deadline = time.monotonic() + CALL_WALL_SECONDS
        for _ in range(MAX_GATE_TRANSITIONS):
            if time.monotonic() >= deadline:
                raise TimeoutError("per-call wall-clock budget exhausted")
            self.uc.emu_start(
                self.uc.reg_read(self.bindings.reg_eip),
                STOP,
                timeout=EMU_SEGMENT_TIMEOUT_US,
                count=EMU_SEGMENT_INSTRUCTIONS,
            )
            if self.pending_error:
                raise self.pending_error
            program_counter = self.uc.reg_read(self.bindings.reg_eip)
            if program_counter == STOP:
                return signed32(self.uc.reg_read(self.bindings.reg_eax))
            if program_counter != GATE:
                raise RuntimeError(
                    "guest stopped unexpectedly or exhausted its segment budget "
                    f"at {program_counter:#x}"
                )
            if self.in_lifecycle:
                raise RuntimeError("unexpected gateway call during initialization")
            stack = self.uc.reg_read(self.bindings.reg_esp)
            return_address = self.u32(stack)
            tag = self.u32(stack + 4)
            value = self.dispatch(tag)
            self.uc.reg_write(self.bindings.reg_eax, value & 0xFFFFFFFF)
            self.uc.reg_write(self.bindings.reg_esp, stack + 4)
            self.uc.reg_write(self.bindings.reg_eip, return_address)
        raise TimeoutError("gateway transition budget exhausted")

    def dispatch(self, tag: int) -> int:
        size, call_id, handle = struct.unpack("<III", self.uc.mem_read(tag, 12))
        if handle != HANDLE or call_id not in GATES:
            raise ValueError(f"unsupported HEM request {call_id}, handle {handle}")
        event: dict[str, Any] = {"id": call_id, "name": GATES[call_id]}
        self.events.append(event)
        expected = {1: 312, 5: 12, 6: 28, 7: 28, 8: 20, 21: 28}
        if size != expected[call_id]:
            raise ValueError(f"unexpected legacy structure size {size} for gate {call_id}")
        if call_id == 8:
            event["text"] = self.cstr(self.u32(tag + 16))
            event["answer"] = self.answer
            return ord(self.answer)
        if call_id == 1:
            filename = b"synthetic-fixture.exe\0"
            self.uc.mem_write(tag + 12, filename + bytes(260 - len(filename)))
            self.uc.mem_write(
                tag + 272,
                struct.pack(
                    "<5Q",
                    len(self.document),
                    self.cursor,
                    0xFFFFFFFFFFFFFFFF,
                    0xFFFFFFFFFFFFFFFF,
                    0,
                ),
            )
            return 0
        if call_id == 21:
            offset = self.u64(tag + 12)
            base = 0x140000000 if self.pe64 else 0x400000
            local = (
                base + 0x1000 + offset - 0x200
                if 0x200 <= offset < 0x400
                else 0xFFFFFFFFFFFFFFFF
            )
            self.uc.mem_write(tag + 20, struct.pack("<Q", local))
            event.update({"file_offset": offset, "virtual_address": local})
            return 0
        if call_id == 5:
            self.write_open = not self.readonly
            return -17 if self.readonly else 0
        offset, buffer, length = struct.unpack("<QII", self.uc.mem_read(tag + 12, 16))
        if offset + length > len(self.document):
            raise ValueError("synthetic document bounds exceeded")
        event.update({"offset": offset, "bytes": length})
        if call_id == 6:
            self.uc.mem_write(buffer, bytes(self.document[offset : offset + length]))
            return length
        if not self.write_open or self.readonly:
            return -17
        self.document[offset : offset + length] = self.uc.mem_read(buffer, length)
        return 0

    def run(
        self,
        *,
        pe64: bool = False,
        answer: str = "Y",
        readonly: bool = False,
        cursor: int = 0x240,
    ) -> dict[str, Any]:
        self.pe64 = pe64
        self.answer = answer
        self.readonly = readonly
        self.cursor = cursor
        self.events = []
        self.write_open = False
        self.document = fixture(pe64)
        before = bytes(self.document)
        tag = bytearray(140)
        struct.pack_into("<II", tag, 0, 140, (0x1000 if pe64 else 0x200) | 2)
        self.uc.mem_write(self.call_tag, bytes(tag))
        started = time.perf_counter_ns()
        code = self.call(self.entry, [self.call_tag])
        elapsed_us = (time.perf_counter_ns() - started) / 1000
        expected = bytearray(before)
        mapped_cursor = 0x200 <= cursor < 0x400
        should_change = answer == "Y" and not readonly and mapped_cursor
        if should_change:
            struct.pack_into("<I", expected, 0xA8, 0x1000 + cursor - 0x200)
        if bytes(expected) != bytes(self.document):
            raise AssertionError("guest output differs from independently calculated bytes")
        expected_code = 0 if answer != "Y" or should_change else (301 if not mapped_cursor else 302)
        if code != expected_code:
            raise AssertionError(f"expected module result {expected_code}, got {code}")
        return_action = self.u32(self.call_tag + 8)
        if return_action != (2 if should_change else 0):
            raise AssertionError("unexpected HEM return action")
        return {
            "fixture": "PE32+" if pe64 else "PE32",
            "answer": answer,
            "readonly": readonly,
            "cursor": cursor,
            "return_code": code,
            "return_action": return_action,
            "entry_before": 0x1000,
            "entry_after": struct.unpack_from("<I", self.document, 0xA8)[0],
            "exact_document_match": True,
            "gate_calls": len(self.events),
            "trace": list(self.events),
            "elapsed_us": elapsed_us,
        }

    def close(self) -> None:
        if self.unload:
            self.call(self.unload, [])
        detached = self.call(self.dll_entry, [self.base, 0, 0])
        if detached != 1:
            raise AssertionError("unexpected DLL_PROCESS_DETACH result")


def execute(module_path: Path, repeats: int) -> dict[str, Any]:
    started = time.perf_counter_ns()
    dll = read_verified_module(module_path)
    bindings = load_bindings()
    results: list[dict[str, Any]] = []
    for scheduling in ("all-gates", "ui-only"):
        for base in (0x2A000000, 0x10000000):
            probe = Probe(dll, base, bindings, scheduling)
            cases = [
                probe.run(),
                probe.run(pe64=True),
                probe.run(answer="N"),
                probe.run(readonly=True),
                probe.run(cursor=0x100),
            ]
            timings = [probe.run()["elapsed_us"] for _ in range(repeats)]
            results.append(
                {
                    "load_base": hex(base),
                    "preferred_base": hex(probe.preferred_base),
                    "scheduling": scheduling,
                    "module_name": probe.name,
                    "initialization_us": probe.setup_us,
                    "mapped_guest_bytes": probe.image_size + 2 * REGION + PAGE,
                    "image_bytes": probe.image_size,
                    "cases": cases,
                    "warm_operation_us": {
                        "count": len(timings),
                        "p50": statistics.median(timings),
                        "p95": percentile95(timings),
                        "min": min(timings),
                        "max": max(timings),
                    },
                }
            )
            probe.close()
    if read_verified_module(module_path) != dll:
        raise AssertionError("input artifact changed during the run")
    system = platform.system()
    machine = platform.machine()
    return {
        "schema_version": 1,
        "status": "pass",
        "platform": platform.platform(),
        "system": system,
        "machine": machine,
        "python": platform.python_version(),
        "unicorn": bindings.module.__version__,
        "pefile": bindings.pefile.__version__,
        "dll_sha256": EXPECTED_SHA256,
        "dll_bytes": len(dll),
        "source_archive": SOURCE_URL,
        "input_unchanged": True,
        "native_windows_baseline": False,
        "host_execution": {
            "macos": system == "Darwin",
            "linux": system == "Linux",
            "arm64": machine.lower() in {"arm64", "aarch64"},
            "x86_64": machine.lower() in {"x86_64", "amd64"},
        },
        "timing_scope": (
            "EntryPoint including Python HiewGate adapter, emulated immediate UI answer, "
            "and enabled instruction and wall-clock limits"
        ),
        "resource_limits": {
            "module_bytes": MAX_MODULE_BYTES,
            "call_wall_seconds": CALL_WALL_SECONDS,
            "emulation_segment_timeout_us": EMU_SEGMENT_TIMEOUT_US,
            "emulation_segment_instructions": EMU_SEGMENT_INSTRUCTIONS,
            "gateway_transitions_per_call": MAX_GATE_TRANSITIONS,
        },
        "guest_mapping_is_not_total_process_rss": True,
        "process_peak_rss_bytes": process_peak_rss_bytes(),
        "total_wall_us": (time.perf_counter_ns() - started) / 1000,
        "runs": results,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dll", type=Path)
    parser.add_argument("--repeats", type=int, default=200)
    arguments = parser.parse_args()
    if not 1 <= arguments.repeats <= 10_000:
        parser.error("--repeats must be between 1 and 10000")
    try:
        report = execute(arguments.dll, arguments.repeats)
    except (OSError, RuntimeError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
