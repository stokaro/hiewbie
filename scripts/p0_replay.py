#!/usr/bin/env python3
"""Materialize UX-OPS-04 inputs and expected results independently of the editor."""

import argparse
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "build"))
from host_inspection import pe32


def pe64() -> bytearray:
    """Give the TEST-006 image a PE32+ header, 64-bit image base and unchanged .text."""
    data = pe32()
    opt = 0x98
    data[opt + 240:opt + 280] = data[opt + 224:opt + 264]
    struct.pack_into("<H", data, 0x84, 0x8664)
    struct.pack_into("<HH", data, opt - 4, 240, 0x22)
    struct.pack_into("<H", data, opt, 0x20B)
    struct.pack_into("<Q", data, opt + 24, 0x140000000)
    struct.pack_into("<4QII", data, opt + 72, 0x100000, 0x1000, 0x100000, 0x1000, 0, 1)
    return data


def command(name, **args):
    return {"id": name, "arguments": args} if args else {"id": name}


def goto(offset):
    return command("navigate.goto", offset=str(offset))


def write_byte(value):
    return command("edit.write-byte", byte=value)


def materialize(directory: Path) -> list[dict]:
    """Every adapter reads the same bytes, JSON recordings and expected offsets."""
    directory.mkdir()
    original = b"ABCDEFGHIJKLMNOP"
    edit = command("edit.begin")
    block = command("block.toggle")
    fill = command("block.fill", pattern=[88, 89])
    cycle = command("view.cycle-mode")
    cases = []

    def recording(name, ids, actions, cursor, generation=0, *, source=original, saved=None, title=None):
        commands = [command("view.set-mode", mode="hex"), *actions]
        script = {"schema_version": 1, "commands": commands,
                  "inspect": {"offset": 0, "length": len(source)}}
        (directory / f"{name}.json").write_text(json.dumps(script), encoding="utf-8")
        (directory / f"{name}.bin").write_bytes(source)
        (directory / f"{name}.out").write_bytes(source if saved is None else saved)
        cases.append({
            "name": name, "scenarios": ids.split(), "commands": len(commands),
            "cursor": cursor, "title": title or f"{cursor:08X}", "generation": generation,
            "save": saved is not None, "check_read_only": name == "one",
            "reopen": saved is not None or name == "discard",
        })

    recording("one", "UX-FRM-01 UX-EDIT-03", [edit, write_byte(88)], 1, 1,
              saved=b"XBCDEFGHIJKLMNOP")
    recording("restore", "UX-EDIT-01 UX-FRM-02", [
        edit, write_byte(88), command("edit.restore-previous-byte"), goto(15), write_byte(77),
    ], 16, 3, saved=b"ABCDEFGHIJKLMNOM")
    recording("discard", "UX-EDIT-02", [
        edit, goto(1), write_byte(88), goto(34), write_byte(89), command("edit.discard"),
    ], 35, 3, source=original * 3)
    recording("history", "UX-EDIT-03", [
        edit, goto(1), write_byte(88), goto(34), write_byte(89), command("edit.undo"), command("edit.redo"),
    ], 35, 4, source=original * 3, saved=b"AXCDEFGHIJKLMNOP" + original + b"ABYDEFGHIJKLMNOP")
    recording("modes", "UX-NAV-01 UX-NAV-02 UX-FRM-09", [
        goto(549), cycle, cycle, cycle, command("view.set-mode", mode="code"),
        command("view.set-mode", mode="hex"), command("navigate.move", delta="-1"),
        command("navigate.move", delta="2"),
    ], 550, source=b"\x90" * 1024)
    recording("reverse", "UX-BLK-01 UX-FRM-02", [
        goto(8), block, goto(13), goto(2), goto(4), block, fill,
    ], 4, 1, saved=b"ABCDXYXYXJKLMNOP")
    recording("all", "UX-BLK-01", [
        goto(0), block, goto(15), command("block.clear"), command("block.select-all"), fill,
    ], 15, 1, saved=b"XY" * 8)
    recording("section", "UX-NAV-02 UX-FMT-01", [
        command("navigate.entry"), command("navigate.dotted", address="0x401012"),
        command("navigate.pe-section-offset", offset="0x11"), command("navigate.return"),
    ], 0x212, source=pe32(), title=".00401012")
    # A pending edit invalidates the parsed image. The title returns to file offsets.
    for name, image in (("pe32", pe32()), ("pe64", pe64())):
        expected = image.copy()
        expected[0x3F0] = 0x42
        recording(name, "UX-FMT-01 UX-FRM-09", [command("navigate.entry"), edit, write_byte(0x42)],
                  0x3F1, 1, source=image, saved=expected)

    # Starting a byte search interrupts macro recording. The native and browser
    # adapters use F7 and Shift+F7, the headless test uses Editor's search API.
    for case in json.loads((ROOT / "tests/fixtures/p0_search.json").read_text(encoding="utf-8")):
        source = bytes(case["source"])
        (directory / f"{case['name']}.bin").write_bytes(source)
        (directory / f"{case['name']}.out").write_bytes(source)
        cases.append(case)

    validate(cases)
    (directory / "cases.json").write_text(json.dumps(cases, indent=2), encoding="utf-8")
    return cases


def validate(cases: list[dict]) -> None:
    matrix = (ROOT / ".agents/skills/hiew-ux/references/acceptance-matrix.md").read_text(encoding="utf-8")
    required = set(re.findall(r"^\| (UX-[A-Z]+-\d+) \| P0 \|", matrix, re.M))
    covered = {item for case in cases for item in case["scenarios"]}
    if required != covered or len({case["name"] for case in cases}) != len(cases):
        raise SystemExit(f"Duplicate fixture name or changed P0 coverage: {sorted(required ^ covered)}")
    # Several recordings exercise the same matrix row by different routes.
    # Losing PE32+, for example, still leaves every scenario ID covered.
    saves = {"one", "restore", "history", "reverse", "all", "pe32", "pe64"}
    if ({case["name"] for case in cases if case.get("save")} != saves
            or {case["name"] for case in cases if case.get("reopen")} != saves | {"discard"}
            or {case["name"] for case in cases if "commands" in case} != saves | {"discard", "modes", "section"}
            or {case["name"] for case in cases if "pattern" in case} != {"find", "cp866"}
            or {case["name"] for case in cases if case.get("check_read_only")} != {"one"}):
        raise SystemExit("Missing or unexpected P0 recording, search, read-only or save case")


def headless(binary: Path, directory: Path, case: dict) -> None:
    name = case["name"]
    path = directory / f"{name}.bin"
    original = path.read_bytes()
    script = directory / f"{name}.json"
    expected = (directory / f"{name}.out").read_bytes()
    if case["check_read_only"]:
        blocked = directory / "blocked.json"
        blocked.write_text(json.dumps({**json.loads(script.read_text()), "read_only": True}), encoding="utf-8")
        result = subprocess.run([binary, "--replay-commands", blocked, path], capture_output=True, timeout=15)
        if not result.returncode or b"the document is open read-only" not in result.stderr or path.read_bytes() != original:
            raise SystemExit(f"{name}: headless read-only edit was not refused intact")
    report = json.loads(subprocess.check_output([binary, "--replay-commands", script, path], timeout=15))
    fields = {
        "mode": "Hex", "cursor": str(case["cursor"]), "generation": str(case["generation"]),
        "length": str(len(expected)), "editing": case["save"], "dirty": case["save"],
        "commands_run": case["commands"], "bytes": list(expected),
    }
    for key, value in fields.items():
        if report.get(key) != value:
            raise SystemExit(f"{name}: headless mismatch in {key}")
    if path.read_bytes() != original:
        raise SystemExit(f"{name}: headless replay modified the input")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="new directory for Windows or browser replay")
    parser.add_argument("--binary", type=Path, help="check the native executable's headless results")
    parser.add_argument("--pty", action="store_true", help="also drive the native Unix terminal")
    args = parser.parse_args()
    if args.pty and not args.binary:
        parser.error("--pty needs --binary")
    if not args.output and not args.binary:
        parser.error("use --output or --binary")
    with tempfile.TemporaryDirectory() as temporary:
        directory = args.output or Path(temporary) / "p0"
        cases = materialize(directory)
        if args.binary:
            binary = args.binary.resolve(strict=True)
            for case in cases:
                if "commands" in case:
                    headless(binary, directory, case)
            print("PASS: P0 headless command recordings, state and exact bytes")
        if args.pty:
            from p0_pty import replay
            replay(binary, directory, cases)


if __name__ == "__main__":
    main()
