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


SECTOR = 2048


def plain_iso() -> bytes:
    """boot.iso with the boot record replaced by the descriptor set terminator."""
    image = bytearray(reference.iso_input())
    image[17 * SECTOR:19 * SECTOR] = b"\xffCD001\x01".ljust(2 * SECTOR, b"\0")
    return bytes(image)


INPUTS = {
    "data.bin": DATA,
    "files.zip": reference.zip_input(),
    "camera.jpg": jpeg_input(),
    "short.jpg": jpeg_input()[:9],
    "pe.exe": reference.pe_input(),
    "pe-checksum.exe": reference.with_checksum(reference.pe_input()),
    "probe.lib": reference.lib_input(),
    "boot.iso": reference.iso_input(),
    "plain.iso": plain_iso(),
}
INPUT_NOTES = {
    "files.zip": "one stored member and one deflated member with fixed dates",
    "camera.jpg": "one 8x8 grayscale block, JFIF, comment and a single baseline scan",
    "short.jpg": "first nine bytes of camera.jpg, truncated inside APP0",
    "pe-checksum.exe": "pe.exe with CheckSum set to its size plus 0x1234, reachable through TimeDateStamp",
    "probe.lib": "a COFF archive with both linker members and one i386 object with two code symbols",
    "boot.iso": "22 ISO 9660 sectors with an El Torito catalog in sector 20 and a boot image at RBA 21",
    "plain.iso": "boot.iso without the boot record: the descriptor set ends at sector 17",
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
    mode: str = "hex"

    @property
    def arguments(self) -> tuple[str, ...]:
        result = ["--mode", self.mode]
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


def checksum_cases() -> list[Case]:
    return [
        Case(f"hiew-checksumadjust{suffix}", "hiew-checksumadjust", "CheckSumAdjust.hem", description,
             filename, answer, copy=not suffix, oracle="" if suffix else "checksum-adjust", mode="code")
        for suffix, description, filename, answer in (
            ("-cancel", "dismiss the adjustment menu", "pe-checksum.exe", "Esc"),
            ("-zero", "a zero CheckSum field needs no adjustment", "pe.exe", "1"),
            ("", "adjust TimeDateStamp so the file matches its CheckSum", "pe-checksum.exe", "1"),
        )
    ]


def library_cases() -> list[Case]:
    return [
        Case(f"hiew-libview{suffix}", "hiew-libview", "LibView.hem", description, filename, answer,
             oracle="" if suffix else "libview-lib")
        for suffix, description, filename, answer in (
            ("-cancel", "dismiss the public symbol list", "probe.lib", "Esc"),
            ("-first", "open the first symbol's code", "probe.lib", "1"),
            ("-invalid", "report input that is not a COFF library", "data.bin", "Esc"),
            ("", "open the second symbol's code", "probe.lib", "2"),
        )
    ]


def eltorito_cases() -> list[Case]:
    return [
        Case(f"hiew-eltorito{suffix}", "hiew-eltorito", "ElTorito.hem", description, filename, answer,
             oracle="" if suffix else "eltorito-iso")
        for suffix, description, filename, answer in (
            ("-cancel", "dismiss the boot catalog", "boot.iso", "Esc"),
            ("-record", "open the boot record descriptor", "boot.iso", "1"),
            ("-catalog", "open the boot catalog", "boot.iso", "2"),
            ("-plain", "report an image without a boot record", "plain.iso", "Esc"),
            ("-invalid", "report input that is not an ISO image", "data.bin", "Esc"),
            ("", "open the boot image as code", "boot.iso", "3"),
        )
    ]


def pe_checksum_field(data: bytes) -> int:
    return int.from_bytes(data[0x3C:0x40], "little") + 24 + 64


def pe_checksum(data: bytes) -> int:
    """The PE image checksum: a folded 16-bit sum that skips the field, plus the file size."""
    field = pe_checksum_field(data)
    padded = data + bytes(len(data) % 2)
    total = 0
    for index in range(0, len(padded), 2):
        if field <= index < field + 4:
            continue
        total += padded[index] | padded[index + 1] << 8
        total = (total & 0xFFFF) + (total >> 16)
    return ((total & 0xFFFF) + (total >> 16) & 0xFFFF) + len(data)


def checksum_adjusted(before: bytes, after: bytes | None) -> dict | None:
    """Accept only a copy that changes TimeDateStamp alone and matches the stored CheckSum."""
    if after is None or len(after) != len(before):
        return None
    stamp = int.from_bytes(before[0x3C:0x40], "little") + 8
    changed = [index for index, (old, new) in enumerate(zip(before, after)) if old != new]
    stored = int.from_bytes(after[pe_checksum_field(after):pe_checksum_field(after) + 4], "little")
    if not changed or changed[0] < stamp or changed[-1] >= stamp + 4 or pe_checksum(after) != stored:
        return None
    span = changed[-1] - changed[0] + 1
    return {"summary": f"-{span} +{span} bytes in 1 range, {changed[0]:08X}-{changed[-1]:08X}",
            "ranges": 1, "changed_bytes": str(span), "copied": True}


def is_library(raw: bytes) -> bool:
    """Whether the input starts with the COFF archive signature."""
    return raw[:8] == b"!<arch>\n"


def library_rows(raw: bytes) -> list[tuple[str, int]]:
    """Each public symbol of the second linker member and the file offset of its code."""
    if not is_library(raw):
        raise ValueError("not a COFF archive")
    members, at = [], 8
    while at + 60 <= len(raw):
        size = int(raw[at + 48:at + 58].decode("ascii"))
        members.append((at, raw[at + 60:at + 60 + size]))
        at += 60 + size + size % 2
    second = members[1][1]
    count = int.from_bytes(second[:4], "little")
    offsets = struct.unpack_from(f"<{count}I", second, 4)
    symbols = int.from_bytes(second[4 + 4 * count:8 + 4 * count], "little")
    indices = struct.unpack_from(f"<{symbols}H", second, 8 + 4 * count)
    names = second[8 + 4 * count + 2 * symbols:].split(b"\0")[:symbols]
    rows = []
    for index, name in zip(indices, names):
        member = offsets[index - 1]
        obj = raw[member + 60:]
        _, sections, _, table, total, optional, _ = struct.unpack_from("<HHIIIHH", obj)
        strings = obj[table + 18 * total:]
        for entry in range(total):
            short, value, number = struct.unpack_from("<8sIh", obj, table + 18 * entry)
            label = (short.rstrip(b"\0") if short[:4] != bytes(4)
                     else strings[int.from_bytes(short[4:], "little"):].split(b"\0")[0])
            if label == name:
                break
        else:
            raise ValueError(f"{name!r} is not defined in its member")
        header = 20 + optional + 40 * (number - 1)
        raw_data, flags = struct.unpack_from("<I", obj, header + 20)[0], struct.unpack_from("<I", obj, header + 36)[0]
        if not 0 < number <= sections or not flags & 0x20:
            raise ValueError("the reference covers code symbols only")
        rows.append((name.decode("ascii"), member + 60 + raw_data + value))
    return rows


def eltorito_menu(raw: bytes) -> tuple[list[str], list[tuple[str, str]]] | None:
    """The boot catalog rows and where each row leads, or None without a boot record."""
    record = raw[17 * SECTOR:18 * SECTOR]
    if record[:7] != b"\0CD001\x01" or record[7:30] != b"EL TORITO SPECIFICATION":
        return None
    sector = int.from_bytes(record[0x47:0x4B], "little")
    catalog = raw[sector * SECTOR:sector * SECTOR + 64]
    boot, media, segment, system, _, count, rba = struct.unpack_from("<BBHBBHI", catalog, 32)
    if catalog[1] != 0 or boot != 0x88 or media != 0:
        raise ValueError("the reference covers one bootable no-emulation 80x86 entry")
    identifier = catalog[4:28].rstrip(b"\0").decode("ascii")
    rows = [f"BootCatalog = {sector}, 80x86, '{identifier}'",
            "    Boot │ Emul │ Segment│ Type │Sectors│ RBA",
            f" 0: boot │ None │ 0x{segment:04X} │ 0x{system:02X} │ {count:5} │ {rba}/{rba:08X}"]
    return rows, [(f"{17 * SECTOR:X}", "hex"), (f"{sector * SECTOR:X}", "hex"), (f"{rba * SECTOR:X}", "code")]


def navigation(case: Case) -> tuple[str | None, str | None]:
    """The offset and mode a navigation answer must reach."""
    if case.answer == "Esc":
        return None, None
    if case.module == "LibView.hem":
        return f"{library_rows(INPUTS[case.input_name])[int(case.answer) - 1][1]:X}", "code"
    if case.module == "ElTorito.hem":
        menu = eltorito_menu(INPUTS[case.input_name])
        return menu[1][int(case.answer) - 1] if menu else (None, None)
    return None, None


CASES = {case.name: case for case in (
    *block_cases("sub"), *block_cases("add"), *walker_cases(), *base64_cases(), *mbytes_cases(),
    *checksum_cases(), *library_cases(), *eltorito_cases(),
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
    if case.module in ("LibView.hem", "ElTorito.hem"):
        fields += ("set_mode",)
    elif case.module == "CheckSumAdjust.hem":
        # The Windows helper lets the module write the file itself; hiewbie
        # proposes the same bytes for review, so compare the bytes instead.
        fields = ("result", "exchanges")
        if not native["report"].get("file_changed") or native["report"].get("proposed_edit") is not None:
            return False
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
    elif case.module == "CheckSumAdjust.hem":
        expected_result = 111 if case.answer == "Esc" else 119
    target, mode = navigation(case)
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
        ("no external effects", not report.get("file_changed") and report.get("set_mode") == mode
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
    elif case.module == "CheckSumAdjust.hem":
        checks.append(("adjustment menu", exchange == {
            "service": "Menu", "title": "PE CheckSum Adjuster", "text": ["  Adjust file to conform PE CheckSum"],
            "answer": case.answer, "result": 0 if case.answer == "Esc" else int(case.answer),
        } and offset is None, case.answer))
        expected = checksum_adjusted(source, copy) if case.copy else None
        checks.append(("only TimeDateStamp changes and the CheckSum matches",
                       edit == expected and (expected is not None) == case.copy
                       and bool(report.get("reload")) == case.copy, repr(edit)))
    elif case.module == "LibView.hem" and not is_library(source):
        # The module raises a C++ exception and its own handler reports the
        # input; licensed HIEW 8.63 shows the same message.
        checks.append(("refusal of input that is not a library", exchange == {
            "service": "Message", "title": "LibView Error", "text": ["This is not a valid LIB file"],
            "answer": case.answer, "result": 27,
        }, repr(exchange.get("text"))))
        checks.append(("navigation", offset is None and target is None, f"offset {offset}"))
    elif case.module == "LibView.hem":
        rows = [f"    {index} {at:08X} CODE  {name}" for index, (name, at) in enumerate(library_rows(source))]
        checks.append(("public symbols and code offsets", exchange == {
            "service": "Menu", "title": "*", "text": rows, "answer": case.answer,
            "result": 0 if case.answer == "Esc" else int(case.answer),
        }, f"{len(exchange.get('text') or [])} rows"))
        checks.append(("navigation", offset == target, f"offset {offset}, expected {target}"))
    elif case.module == "ElTorito.hem":
        menu = eltorito_menu(source)
        expected = ({"service": "Menu", "title": " EL TORITO SPECIFICATION ", "text": menu[0],
                     "answer": case.answer, "result": 0 if case.answer == "Esc" else int(case.answer)} if menu
                    else {"service": "Message", "title": "", "text": ["No bootable disk"],
                          "answer": case.answer, "result": 27})
        checks.append(("boot catalog or refusal", exchange == expected, f"{len(exchange.get('text') or [])} rows"))
        checks.append(("navigation", offset == target, f"offset {offset}, expected {target}"))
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
