"""Shared, independently computed observations for original catalog modules."""

from __future__ import annotations

import base64
import hashlib
import io
import json
import struct
import zipfile
from dataclasses import dataclass
from pathlib import Path

import hem_windows_reference as reference

EVIDENCE = Path(__file__).resolve().parents[1] / "docs/evidence/hem"
DATA = bytes(range(256))


def jpeg_input() -> bytes:
    """One gray 8 x 8 block with a zero DC difference and end-of-block."""

    def segment(marker: int, payload: bytes) -> bytes:
        return bytes((0xFF, marker)) + struct.pack(">H", len(payload) + 2) + payload

    # A single one-bit zero code in each Huffman table. The two codes
    # occupy the high bits of the scan byte. Pad the rest with ones.
    codes = bytes([1]) + bytes(15) + bytes([0])
    return b"".join((
        b"\xff\xd8",
        segment(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"),
        segment(0xFE, b"hiewbie"),
        segment(0xDB, b"\0" + bytes([1]) * 64),
        segment(0xC0, bytes.fromhex("08 0008 0008 01 01 11 00")),
        segment(0xC4, b"\0" + codes + b"\x10" + codes),
        segment(0xDA, bytes.fromhex("01 01 00 00 3F 00")),
        b"\x3f\xff\xd9",
    ))


INPUTS = {
    "data.bin": DATA,
    "files.zip": reference.zip_input(),
    "camera.jpg": jpeg_input(),
    "short.jpg": jpeg_input()[:9],
}
INPUT_NOTES = {
    "files.zip": "one stored member and one deflated member with fixed dates",
    "camera.jpg": "one 8x8 grayscale block, JFIF, comment and a single baseline scan",
    "short.jpg": "first nine bytes of camera.jpg, truncated inside APP0",
}


@dataclass(frozen=True)
class Case:
    name: str
    variant: str
    module: str
    description: str
    input_name: str
    answer: str
    block: str = ""
    read_only: bool = False
    copy: bool = False
    oracle: str = ""

    @property
    def arguments(self) -> tuple[str, ...]:
        result = ["--mode", "hex"]
        if self.read_only:
            result.append("--read-only")
        if self.block:
            result.extend(("--extension-block", self.block))
        return (*result, "--hem-answer", self.answer)


def block_cases(operation: str) -> list[Case]:
    variant = f"hiew-{operation}-block"
    module = f"{operation.title()}Block.hem"
    return [
        Case(variant + suffix, variant, module, f"{operation} block: {description}",
             "data.bin", answer, "10:20", read_only=suffix == "-read-only",
             copy=suffix in ("", "-rotate"), oracle="" if suffix else f"{operation}-block")
        for suffix, description, answer in (
            ("-cancel", "dismiss the mask prompt", "Esc"),
            ("-read-only", "refuse a write to a read-only input", "hex:01"),
            ("-noop", "a zero mask produces no proposal", "hex:00"),
            ("-rotate", "cycle F9 01 7B with byte wrapping", "hex:F9017B"),
            ("", "apply mask 01 to bytes 10 through 1F", "hex:01"),
        )
    ]


def walker_cases() -> list[Case]:
    return [
        Case(f"hiew-filewalker-{name}", "hiew-filewalker", "FileWalker.hem", description,
             filename, answer, oracle="filewalker-zip" if name == "zip" else "")
        for name, description, filename, answer in (
            ("cancel", "cancel the ZIP structure list", "files.zip", "Esc"),
            ("invalid", "reject an unknown signature", "data.bin", "Esc"),
            ("truncated", "report a truncated JPEG segment", "short.jpg", "Esc"),
            ("jpeg", "navigate to the JPEG comment", "camera.jpg", "3"),
            ("zip", "navigate to the second local ZIP header", "files.zip", "2"),
        )
    ]


def base64_cases() -> list[Case]:
    return [
        Case(f"dosprog-base64-{name}", "dosprog-base64", "BASE64.HEM",
             f"encode {block} with {padding} padding characters", "data.bin", "Esc",
             block, oracle="base64" if name == "block" else "")
        for name, block, padding in (("block", "0:40", 2), ("binary", "82:93", 1), ("full", "80:92", 0))
    ]


def mbytes_cases() -> list[Case]:
    return [
        Case(f"hiew-mbytes2csrc-{name}", "hiew-mbytes2csrc", "mbytes2csrc.hem",
             f"C array: {name}", "data.bin", answer, block, oracle="mbytes2csrc" if name == "byte" else "")
        for name, answer, block in (("cancel", "Esc", "10:20"), ("byte", "1", "10:20"),
                                    ("high", "1", "80:91"), ("word", "2", "10:50"), ("dword", "3", "10:50"))
    ]


def c_array(block: bytes, choice: str) -> str:
    """Derive complete C text from little-endian fixture values and the selected element size."""
    width, kind, label, columns = {
        "1": (1, "char", "bytes", 8),
        "2": (2, "short", "words", 8),
        "3": (4, "int", "dwords", 4),
    }[choice]
    if not block or len(block) % width:
        raise ValueError("the reference requires complete, nonempty elements")
    values = [int.from_bytes(block[i:i + width], "little") for i in range(0, len(block), width)]
    tokens = [f"0x{v:0{width * 2}X}" for v in values]
    lines = [", ".join(tokens[i:i + columns]) for i in range(0, len(tokens), columns)]
    body = ", \r\n  ".join(lines)
    return (f"#define MB_BUF_SIZE 0x{len(values):X}\r\n"
            f"unsigned {kind}  marked_{label}[MB_BUF_SIZE] = {{\r\n  {body}\r\n}};\r\n")


CASES = {case.name: case for case in (
    *block_cases("sub"), *block_cases("add"), *walker_cases(), *base64_cases(), *mbytes_cases(),
)}


def arithmetic_bytes(case: Case) -> bytes:
    mask = bytes.fromhex(case.answer.removeprefix("hex:"))
    sign = 1 if case.variant == "hiew-add-block" else -1
    selected = bytes((value + sign * mask[index % len(mask)]) % 256
                     for index, value in enumerate(DATA[0x10:0x20]))
    return DATA[:0x10] + selected + DATA[0x20:]


def zip_rows() -> list[str]:
    """Derive both local and central records independently from the generated archive."""
    raw = INPUTS["files.zip"]
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        members = archive.infolist()
        central = archive.start_dir
    rows = []
    for signature in ("0403", "0201"):
        for member in members:
            offset = member.header_offset if signature == "0403" else central
            rows.append(f"{offset:08X}│{signature}│{member.compress_size:10}│"
                        f"{member.file_size:10}│{member.filename}")
            if signature == "0201":
                central += 46 + len(member.filename.encode("ascii")) + len(member.extra) + len(member.comment)
    rows.append(f"{central:08X}│0605│// End of central directory. Disk number = 0")
    return rows


# SOI, APP0, COM, DQT, SOF0, DHT, SOS, one entropy-coded byte and EOI.
JPEG_MARKERS = (
    (0, "SOI", 0xD8, 0), (2, "APP0", 0xE0, 16), (20, "COM", 0xFE, 9),
    (31, "DQT", 0xDB, 67), (100, "SOF0", 0xC0, 11), (113, "DHT", 0xC4, 38),
    (153, "SOS", 0xDA, 8), (164, "EOI", 0xD9, 0),
)


def walker_menu(case: Case) -> tuple[list[str], str | None]:
    if case.input_name == "files.zip":
        rows = zip_rows()
        return rows, None if case.answer == "Esc" else f"{int(rows[1][:8], 16):X}"
    if case.input_name == "data.bin":
        return ["Nothing found at current offset"], None
    rows = [f"{at:08X}: {name:5} │ {code:02X} │ {size:5}" for at, name, code, size in JPEG_MARKERS]
    if case.input_name == "short.jpg":
        return [*rows[:2], "          <broken>"], None
    # FileWalker counts the SOS marker, size field and payload in this line.
    rows.insert(-1, "      [Image: 11 bytes]")
    return rows, f"{JPEG_MARKERS[2][0]:X}"


def reference_matches(case: Case, report: dict, copy: bytes | None) -> bool:
    """Compare only facts recorded in both original Windows runs."""
    def scenario(filename: str) -> dict:
        entries = json.loads((EVIDENCE / filename).read_text(encoding="utf-8"))["scenarios"]
        return next(item for item in entries if item["name"] == case.oracle)

    native = scenario("windows-helper-reference.json")
    hiew = scenario("windows-hiew-comparison.json")
    output = copy if copy is not None else INPUTS[case.input_name]
    fields = ("result", "exchanges", "set_offset", "proposed_edit")
    return (hiew["agrees"] and hiew["hiew_status"] == "ok"
            and hiew["input_after"]["sha256"] == hashlib.sha256(output).hexdigest()
            and native["arguments"] == list(case.arguments) and native["input"] == case.input_name
            and native["report"]["module"]["sha256"] == report.get("module", {}).get("sha256")
            and all(native["report"].get(key) == report.get(key) for key in fields))


def observations(case: Case, report: dict, copy: bytes | None, source_sha: str | None,
                 clipboard: str | None, can_observe: bool = True) -> list[tuple[str, bool | None, str]]:
    """Apply identical behavior checks to the corpus and the trace replay."""
    exchanges = report.get("exchanges") or []
    exchange = exchanges[0] if len(exchanges) == 1 else {}
    expected_result, expected_error = 0, None
    if case.read_only:
        expected_result, expected_error = -17, "the file is read-only (-17)"
    elif case.name == "hiew-mbytes2csrc-cancel":
        expected_result, expected_error = -1, "the module reported an error (-1)"
    publishes = case.module == "BASE64.HEM" or (case.module == "mbytes2csrc.hem" and case.answer != "Esc")
    edit = report.get("proposed_edit")
    offset = report.get("set_offset")
    source = INPUTS[case.input_name]
    error = report.get("error")
    identity = case.module.split(".")[0]
    modules = json.loads((EVIDENCE / "windows-helper-reference.json").read_text(encoding="utf-8"))["modules"]
    digest = report.get("module", {}).get("sha256")
    checks = [
        ("pinned original", digest == modules[identity]["sha256"], case.module),
        ("module result", report.get("result") == expected_result and error == expected_error,
         f"result {report.get('result')}, error {error}"),
        ("source unchanged", source_sha == hashlib.sha256(source).hexdigest(), str(source_sha)),
        ("no external effects", not report.get("file_changed") and report.get("set_mode") is None
         and (case.copy or (copy is None and not edit)) and (publishes or not report.get("clipboard")),
         "no input write, mode change or unexpected proposal"),
    ]
    if case.oracle:
        checks.append(("Windows helper and licensed HIEW", reference_matches(case, report, copy), case.oracle))
    if case.variant in ("hiew-sub-block", "hiew-add-block"):
        operation = case.module[:3]
        count = 0 if case.answer == "Esc" else len(bytes.fromhex(case.answer[4:]))
        checks.append(("mask prompt", exchange == {
            "service": "GetStringDual", "title": f"Enter {operation} mask", "text": [""],
            "answer": case.answer, "result": count,
        } and offset is None and bool(report.get("reload")) == (not case.read_only), case.answer))
        if case.copy:
            expected = arithmetic_bytes(case)
            checks.append(("full output including unmarked bytes", copy == expected and edit == {
                "summary": "-16 +16 bytes in 1 range, 00000010-0000001F",
                "ranges": 1, "changed_bytes": "16", "copied": True,
            }, hashlib.sha256(copy or b"").hexdigest()))
    elif case.module == "FileWalker.hem":
        rows, target = walker_menu(case)
        message = case.input_name == "data.bin"
        result = 27 if message else 0 if case.answer == "Esc" else int(case.answer)
        checks.append(("structure names, sizes and offsets",
                       exchange.get("service") == ("Message" if message else "Menu")
                       and exchange.get("text") == rows and exchange.get("answer") == case.answer
                       and exchange.get("result") == result, f"{len(exchange.get('text') or [])} rows"))
        checks.append(("navigation", offset == target, f"offset {offset}, expected {target}"))
    elif case.module == "mbytes2csrc.hem":
        checks.append(("C element menu", exchange == {
            "service": "Menu", "title": "", "text": ["Byte", "Word", "Dword"],
            "answer": case.answer, "result": int(case.answer) if publishes else 0,
        } and offset is None, case.answer))
        start, end = (int(value, 16) for value in case.block.split(":"))
        expected = c_array(source[start:end], case.answer) if publishes else None
        checks.append(("complete C source or no publication", clipboard == expected if can_observe else None,
                       f"{len(clipboard or '')} characters" if can_observe else "clipboard unavailable on this backend"))
    elif case.module == "BASE64.HEM":
        start, end = (int(value, 16) for value in case.block.split(":"))
        expected = base64.b64encode(source[start:end]).decode("ascii")
        checks.append(("completion prompt", exchange == {
            "service": "GetString", "title": " Block BASE64: ", "text": [" String copied to clipboard. "],
            "answer": "Esc", "result": 0,
        } and offset is None, "Esc dismisses the completion message"))
        checks.append(("complete clipboard text", clipboard == expected if can_observe else None,
                       repr(clipboard) if can_observe else "clipboard unavailable on this backend"))
    else:
        raise ValueError(f"{case.name}: unknown catalog scenario")
    return checks
