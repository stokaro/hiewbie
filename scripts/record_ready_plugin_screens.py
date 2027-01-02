#!/usr/bin/env python3
"""Capture the installed HXE catalog through the native editor and its real PTY."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib

from hxe import fields
from pty_smoke import DOWN, F8, F10, RIGHT, bracketed_paste, nes_fixture, write_recording
from record_plugin_demos import Demo, ROOT, sha256
from render_plugin_demo import render_cast


# Small code samples use known instructions from the decoder fixtures or generated
# examples. The native screen must contain the last field before it is captured.
# Bytes, instruction byte order, and a visible result.
CODE = {
    "alpha": ("01102042 0c100040 0000e943 0000e047", "little", "sextl"),
    "avr": ("000c ff0f 010d 0000 0895", "little", "add"),
    "chip8": ("00e0 a20c 600c 6108 d015 120a", "big", "DRW"),
    "cosmac": ("f805 a2 f812 b2 52 22 00", "big", "LDI"),
    "ebc": ("2a01 2a11 0400", "little", "STORESP"),
    "ebpf": ("b70000002a000000 0400000001000000 9500000000000000", "little", "exit"),
    "huc6280": ("a912 8520 0112 4800 60", "little", "ORA"),
    "ia64": ("00000000010000000002000000000400", "little", "nop.i"),
    "loongarch": ("cd480400 daf80400 66aa0500", "little", "alsl.w"),
    "m6809": ("8605 9720 8e1234 4c 39", "big", "RTS"),
    "m68k": ("7005 5280 41f900001000 4e71 4e75", "big", "rts"),
    "mcs51": ("7405 758212 04 f5a0 22", "big", "RET"),
    "mips": ("05000824 0470df02 0490e000 0668e802 0800e003 00000000", "little", "sllv"),
    "mos6502": ("a905 8520 a203 ca d0fd 60", "little", "DEX"),
    "msp430": ("0044 82440202 024f 0343 3041", "little", "MOV"),
    "pdp11": ("c015 0500 800a 0000 0100 0200", "little", "HALT"),
    "pic": ("0530 8c00 0000 0800 0900", "little", "RETURN"),
    "ppc": ("05006038 d9c8680d 00000060 2000804e", "little", "twi"),
    "riscv": ("1305a002 13051500 67800000", "little", "ret"),
    "s390": ("a7280005 1823 0101 0102 07fe", "big", "upt"),
    "sparc": ("9e05c000 8007c000 d203c000 81c3e008 01000000", "big", "add"),
    "superh": ("05e0 a2de 769f 93c7 0b00 0900", "little", "mov.l"),
    "tms9900": ("0200a234 0210a234 021fa234 1000 045b", "big", "LI"),
    "w65816": ("a905 8520 48 68 c220 a93412 8d0020 e220 60", "little", "REP"),
    "xtensa": ("000160 f0f160 f00160 000080", "little", "abs"),
    "z80": ("011205 3e2a 320040 3c 00 c9", "little", "RET"),
}


def game_boy() -> bytes:
    """Generated two-bank cartridge following the signature and checksums of the test fixture."""
    image = bytearray(0x8000)
    image[0x100:0x10c] = bytes.fromhex("00 c3 50 01 ce ed 66 66 cc 0d 00 0b")
    image[0x134:0x13d] = b"HXE DEMO "
    image[0x143] = 0x80
    image[0x150:0x157] = bytes.fromhex("3e 42 e0 44 00 18 fb")
    image[0x14d] = (-sum(image[0x134:0x14d]) - 25) & 255
    image[0x14e:0x150] = (sum(image) & 65535).to_bytes(2, "big")
    return bytes(image)


def gba() -> bytes:
    """Generated ARM7TDMI cartridge with the fixed header byte and valid checksum."""
    image = bytearray(512)
    image[:4] = bytes.fromhex("2e0000ea")  # B C0h
    image[0xa0:0xa8] = b"HXE DEMO"
    image[0xac:0xb2] = b"AHBEHB"
    image[0xb2] = 0x96
    image[0xbd] = (-sum(image[0xa0:0xbd]) - 0x19) & 255
    image[0xc0:0xc8] = bytes.fromhex("2a00a0e3 1eff2fe1")  # MOV R0,#42; BX LR
    return bytes(image)


def capture(demo: Demo, manifest: dict[str, list[str]]) -> str:
    plugin = demo.plugin
    title = manifest["name"][0]
    options = ("--mode", "hex", "--theme", "classic")
    if plugin == "fatbin":
        caption = "Each embedded image has its own ID, stored range and compression details."
        demo.write("host.elf", (ROOT / "tests/fixtures/gpu/cuda-host.elf").read_bytes())
        demo.open("host.elf", editor_options=options)
        demo.session.wait_for_screen("00000150:", "Expected the last lines of the ELF Hex view")
        demo.command("extension.fatbin.browse", "List CUDA images", visible="x Extract")
        demo.session.wait_for_screen("ID CB0", "Expected the second sm_90 CUBIN")
        demo.press(b"\x1b[B" * 5, caption, visible="CUDA fatbin  6/7")
        demo.finish(escapes=2)
        return caption
    if plugin == "sass":
        caption = "In Decode, press the number beside @P1 BRA at B70h to jump back to AF0h."
        demo.write("paths.cubin", (ROOT / "tests/fixtures/gpu/sass-sm90.cubin").read_bytes())
        demo.open("paths.cubin", editor_options=options)
        demo.goto(0xB70)
        demo.press(b"\x01", "Choose a decoder for this kernel", visible="sass.sm90")
        demo.press(b"7\r", caption, visible="@P1 BRA")
        demo.session.wait_for_screen("00000AF0 --↑2", "Expected the numbered branch in Decode")
        demo.finish(escapes=1)
        return caption
    if plugin == "cubin":
        caption = "The CUBIN index lists two kernels, a device helper and the records that describe them."
        demo.write("sample.cubin", (ROOT / "tests/fixtures/gpu/sample.cubin").read_bytes())
        demo.open("sample.cubin", editor_options=options)
        demo.command("extension.cubin.browse", "Inspect this CUDA object", visible="Enter Go to")
        demo.session.wait_for_screen("Kernel  fill", "Expected both kernels in the CUBIN view")
        demo.press(b"\x1b[B" * 12, caption, visible="NVIDIA CUBIN  13/")
        demo.finish(escapes=2)
        return caption
    if plugin == "ksy":
        caption = "The fields of a made-up format, and the one at the cursor, by a Kaitai Struct description."
        folder = ROOT / "plugins/ksy/tests"
        demo.write("parcel.bin", (folder / "parcel.bin").read_bytes())
        demo.write("parcel.ksy", (folder / "parcel.ksy").read_bytes())
        demo.open("parcel.bin", editor_options=options)
        demo.goto(0x17)
        demo.command("extension.ksy.open", "Name the description", visible="Description (.ksy)")
        demo.press(bracketed_paste(str(demo.directory / "parcel.ksy").encode()) + b"\r",
                   caption, visible="magic = 50 41 52 43")
        demo.session.wait_for_screen("len = 4", "Expected the field at the cursor")
        # Escape returns to the editor, and the view stays open behind it.
        demo.finish(escapes=2, exit_key=F10)
        return caption
    if plugin == "parser-output":
        caption = "The chunks of a WAV file, as a small Python script prints them."
        wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0" + struct.pack("<IIHH", 44100, 176400, 4, 16)
        demo.write("tone.wav", wav + b"data\x04\0\0\0\x01\x02\x03\x04")
        programs = ROOT / "plugins/parser-output/tests"
        demo.open("tone.wav", editor_options=options,
                  env={"PATH": f"{programs}{os.pathsep}{os.environ['PATH']}"})
        demo.goto(0x18)
        demo.command("extension.parser-output.open", "Run the parser", visible="hiewbie-parser")
        demo.press(b"y", caption, visible="rate = 44100")
        demo.press(DOWN, caption, visible="bits = 16")
        demo.finish(escapes=2)
        return caption
    if plugin == "detect-it-easy":
        caption = "The parts of a made-up file with the findings of a stand-in for diec."
        demo.write("toy.exe", b"MZ" + bytes(510) + b"OVERLAY text")
        programs = ROOT / "plugins/detect-it-easy/tests"
        demo.open("toy.exe", editor_options=options,
                  env={"PATH": f"{programs}{os.pathsep}{os.environ['PATH']}"})
        demo.command("extension.detect-it-easy.scan", "Choose the scan", visible="Scan:")
        demo.press(RIGHT + b"\r", "Allow the program", visible="wants to run a program")
        demo.press(b"y", caption, visible="3 findings, 1 of them guesses")
        demo.finish(escapes=2)
        return caption
    if plugin in {"python", "python-edit"}:
        packed = zlib.compress(b"A document inside another file. " * 12)
        demo.write("save.dat", b"SAVE" + len(packed).to_bytes(4, "little") + packed + b"END.")
        demo.open("save.dat", editor_options=options)
        demo.goto(8)
        demo.press(b"*" + RIGHT * (len(packed) - 1) + b"*", "Mark the packed bytes")
        script, answers = {"python": ("python/scripts/inflate.py", b""),
                           "python-edit": ("python-edit/scripts/xor.py", b"DE AD")}[plugin]
        demo.command(f"extension.{plugin}.run", "Name the script", visible="Script (.py)")
        demo.press(bracketed_paste(str(ROOT / "plugins" / script).encode()) + b"\t" + answers + b"\r",
                   "Allow the program", visible="wants to run a program")
        if plugin == "python":
            caption = "A script unpacked the marked bytes, and Enter opens them as a document."
            demo.press(b"y", caption, visible="Open inflated.bin, 384 bytes")
            demo.finish(escapes=2)
        else:
            caption = "The editor shows what the script wants to change, and asks."
            demo.press(b"y", caption, visible="The script proposes")
            demo.finish(escapes=3)
        return caption
    if plugin == "ptx":
        caption = "Enter opens the fill kernel at byte 120h in the PTX source."
        demo.write("samples.ptx", (ROOT / "tests/fixtures/gpu/samples.ptx").read_bytes())
        demo.open("samples.ptx", editor_options=("--mode", "text", "--theme", "classic"))
        demo.command("extension.ptx.browse", "Find entry points", visible="NVIDIA PTX  2/11")
        demo.press(b"\x1b[B" * 3, "Select the fill kernel", visible="NVIDIA PTX  5/11")
        demo.press(b"\r", caption, visible="ld.param.u64 addr")
        demo.session.wait_for_screen("00000120", "Expected the exact entry name in Text")
        demo.finish(escapes=1)
        return caption
    if plugin in {"gameboy", "gba", "nes-cartridge"}:
        image, suffix, name = {
            "gameboy": (game_boy, "gb", "Game Boy cartridge"),
            "gba": (gba, "gba", "Game Boy Advance cartridge"),
            "nes-cartridge": (nes_fixture, "nes", "NES cartridge"),
        }[plugin]
        caption = f"The {name} header for a generated ROM displayed with F8."
        demo.write(f"demo.{suffix}", bytes(image()))
        demo.open(f"demo.{suffix}", editor_options=options)
        demo.press(F8, caption, visible="IRQ/BRK" if plugin == "nes-cartridge" else name)
        demo.finish(escapes=2)
        return caption

    decoder = manifest["decoder"][0].split(":", 1)[0]
    if plugin == "microcode":
        folder = ROOT / "plugins/microcode/profiles"
        demo.write("demo.bin", (folder / "intel-8086.bin").read_bytes())
        demo.write("intel-8086.ucode.json", (folder / "intel-8086.ucode.json").read_bytes())
        caption = "The Intel 8086 profile describes the control transfers in these microcode words."
        demo.open("demo.bin", editor_options=options)
        demo.press(b"\x017\r", "Select the Microcode decoder", visible="Microcode profile")
        demo.press(bracketed_paste(b"intel-8086.ucode.json") + b"\r", caption, visible="SIGMA")
    else:
        sample, order, result = CODE[plugin]
        # Repeat the short, generated sequence so the viewport shows several
        # decoded rows without introducing unrelated bytes.
        demo.write(f"{plugin}.bin", bytes.fromhex(sample) * 3)
        options = ("--mode", "decode", "--theme", "classic", "--base", "1000", "--endian", order)
        caption = f"The {title} decoder shows instructions from a small generated code sample."
        demo.open(f"{plugin}.bin", editor_options=options)
        demo.press(b"\x01", "Open the decoder picker", visible=f"{plugin}.{decoder}"[:15])
        demo.press(b"7\r", caption, visible=result)
    demo.finish(escapes=1)
    return caption


def screen(plugin: str, binary: Path, version: str) -> dict:
    package = ROOT / f"plugins/{plugin}/{plugin}.hxe"
    _, manifest = fields(package)
    title = manifest["name"][0]
    output = ROOT / f"docs/site/public/plugin-screens/{plugin}.png"
    with tempfile.TemporaryDirectory(prefix="hiewbie-plugin-screen-") as temporary:
        directory = Path(temporary)
        demo = Demo(plugin, directory, binary)
        try:
            demo.write(f"config/hiewbie/extensions/{plugin}.hxe", package.read_bytes())
            caption = capture(demo, manifest)
        finally:
            demo.close()
        cast = directory / "demo.cast"
        write_recording(cast, demo.events, title=title, filename=demo.path.name)
        rendered = render_cast(cast, directory / "demo.gif", title=title, poster_path=output)
    return {
        "id": plugin, "caption": caption, "width": rendered["width"], "height": rendered["height"],
        "version": version, "hxeSha256": sha256(package), "imageSha256": sha256(output),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--plugin", action="append", default=[])
    arguments = parser.parse_args()
    binary = arguments.binary.resolve()
    version = subprocess.check_output([binary, "--version"], text=True).strip()
    catalog = {p.stem for p in (ROOT / "plugins").glob("*/*.hxe")}
    supported = set(CODE) | {"gameboy", "gba", "nes-cartridge", "microcode", "ptx", "cubin", "fatbin", "sass",
                             "ksy", "parser-output", "python", "python-edit", "detect-it-easy"}
    if catalog != supported:
        raise ValueError(f"Screenshot fixture coverage differs: missing={catalog-supported}, extra={supported-catalog}")
    selected = set(arguments.plugin) if arguments.plugin else catalog
    if not selected <= catalog:
        parser.error(f"unknown plugin: {', '.join(sorted(selected - catalog))}")
    inventory = ROOT / "docs/site/src/data/plugin-screens.json"
    existing = json.loads(inventory.read_text()) if inventory.exists() else []
    records = {record["id"]: record for record in existing if record["id"] in catalog}
    for plugin in sorted(selected):
        records[plugin] = screen(plugin, binary, version)
        inventory.write_text(json.dumps([records[id] for id in sorted(records)], indent=2) + "\n")
        print(f"Captured {plugin} in {version}", flush=True)


if __name__ == "__main__":
    main()
