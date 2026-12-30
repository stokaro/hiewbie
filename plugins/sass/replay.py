#!/usr/bin/env python3
"""Optional offline reproduction of the direct sm_90 SASS decoder checks.

Run capture and compare in a scratch directory. Only capture uses CUDA.
No vendor output is a plugin input.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
from tempfile import TemporaryDirectory
import unittest

HERE = Path(__file__).resolve().parent
SAMPLE = HERE.parents[1] / "tests" / "fixtures" / "gpu" / "sass-sm90.cubin"
FIXTURE = HERE / "sass.hxe"
# Whole object identity, raw reference identity, slots, recognized, direct branches.
CASES = {
    "sm90": ("70cf0c44f96b69634e9e8319315e2322092110777123c59160a1e4d07c45a9fd",
             "f15a3d666453da382a603e08a19c756684ba323ec39f907336a9b53957da7ed7",
             72, 72, 6),
    "checks": ("e96abecc0f0edd5850b4a65390b83e6206712cebe1572db5c440d35708deb7bd",
               "6d087a3d0cca9c52ce74b7dfd154e5cc5bc8770651d0a6e7e1f6f25454b18fab",
               728, 728, 33),
    "sample": ("be401342afcf5628b0b65ff112698190cbec3e3f1164b33d8183ecf54ea47405",
               "700c9ad46817e47721d9c2ad3e98114eb720c76e4aa94d393bc18a7be14ca894",
               56, 56, 3),
    "arrays": ("cb493614d61ee0cc67497de06a2b4e871d97307f2ff5e829d7705e37218178ee",
               "3ee8358e3e873b903a7698664b910ae34184861bb576267a9c55b40ca93ebad2",
               56, 56, 2),
}


def additional_kernels():
    lines = [".version 8.0", ".target sm_90", ".address_size 64"]
    for k, n in enumerate((1, 2, 4, 8, 20, 72, 131)):
        lines += [f".visible .entry sum{k}(.param .u64 p, .param .u32 count)", "{",
                  ".reg .b64 addr;", ".reg .b32 n, r, v;", ".reg .pred valid;",
                  "ld.param.u64 addr, [p];", "ld.param.u32 n, [count];",
                  "mov.u32 r, %tid.x;", "setp.ge.s32 valid, n, 3;", "@!valid bra done;",
                  '.pragma "nounroll";', "again:"]
        for i in range(n):
            lines += [f"ld.volatile.global.u32 v, [addr+{4*i}];", "add.u32 r, r, v;"]
        lines += ["sub.u32 n, n, 1;", "setp.gt.s32 valid, n, 0;", "@valid bra again;",
                  "done:", f"st.global.u32 [addr+{4*n+8}], r;", "ret;", "}"]
    return "\n".join(lines) + "\n"


def checked(path, digest):
    with path.open("rb") as stream:
        data = stream.read(200_001)
    if len(data) > 200_000 or sha256(data).hexdigest() != digest:
        raise ValueError(f"{path} differs from the measured input")
    return data


def sections(image):
    # Only called after validating a complete generated ELF64 object.
    table = struct.unpack_from("<Q", image, 40)[0]
    count = struct.unpack_from("<H", image, 60)[0]
    for index in range(count):
        fields = struct.unpack_from("<IIQQQQ", image, table + index * 64)
        if fields[1] == 1 and fields[2] & 4:
            yield fields[4], fields[5]


def source_file(name, directory=Path(".")):
    if name == "checks":
        return directory / "checks.cubin"
    return SAMPLE if name == "sm90" else SAMPLE.with_name(f"{name}.cubin")


def capture():
    with TemporaryDirectory() as work:
        root = Path(work)
        (root / "checks.ptx").write_text(additional_kernels(), encoding="ascii")
        subprocess.run(["ptxas", "-arch=sm_90", "-c", "checks.ptx", "-o", "checks.cubin"],
                       cwd=root, check=True, timeout=30)
        for name, (digest, listing, *_) in CASES.items():
            source = source_file(name, root)
            image = checked(source, digest)
            raw = bytearray()
            for offset, size in sections(image):
                (root / "code.raw").write_bytes(image[offset:offset + size])
                raw += subprocess.check_output(
                    ["nvdisasm", "-b", "SM90", "-base", hex(offset), "-ndf", "-hex", "code.raw"],
                    cwd=root, timeout=30)
            if sha256(raw).hexdigest() != listing:
                raise ValueError(f"{name} reference differs from the recorded tool output")
            with Path(name + ".raw.txt").open("xb") as file:
                file.write(raw)
        with Path("checks.cubin").open("xb") as file:
            file.write(checked(root / "checks.cubin", CASES["checks"][0]))


def compare(editor):
    check = unittest.TestCase()
    for name, (digest, listing, slots, recognized, branches) in CASES.items():
        path = source_file(name)
        image = checked(path, digest)
        dump = checked(Path(name + ".raw.txt"), listing).decode("ascii")
        expected = {}
        for address, text, low, high in re.findall(
            r"/\*([0-9a-f]+)\*/\s*([^;\n]+);\s*/\* 0x([0-9a-f]{16}) \*/\s*/\* 0x([0-9a-f]{16}) \*/",
            dump,
        ):
            offset = int(address, 16)
            check.assertNotIn(offset, expected)
            check.assertEqual(struct.pack("<QQ", int(low, 16), int(high, 16)), image[offset:offset+16])
            expected[offset] = " ".join(text.split()).replace(", ", ",")
        check.assertEqual(len(expected), slots)
        decoded = followed = 0
        for offset, size in sections(image):
            for start in range(offset, offset + size, 512):
                count = min(32, (offset + size - start) // 16)
                reply = subprocess.check_output(
                    [editor, "--json", "--run-extension", FIXTURE, "--contribution", "decoder",
                     "--offset", f"{start:X}", "--count", str(count), path], timeout=30)
                rows = json.loads(reply)["instructions"]
                check.assertEqual(len(rows), count)
                for index, row in enumerate(rows):
                    pc = start + 16 * index
                    instruction = expected.pop(pc)
                    check.assertEqual((int(row["offset"]), int(row["address"]), row["length"]),
                                      (pc, pc, 16))
                    check.assertEqual(bytes.fromhex(row["bytes"]), image[pc:pc+16])
                    check.assertEqual(row["status"], "ok")
                    check.assertEqual(row["text"], instruction, f"{pc:X}")
                    decoded += 1
                    if "BRA " in instruction:
                        target = int(instruction.split()[-1], 16)
                        check.assertIn(target, range(offset, offset + size, 16))
                        kind = "branch" if instruction.startswith("@") else "jump"
                        check.assertEqual(row["targets"], [{"kind": kind, "address": str(target)}])
                        followed += 1
                    else:
                        check.assertEqual(row["targets"], [])
        check.assertFalse(expected)
        check.assertEqual((decoded, followed), (recognized, branches))
        print(f"{name} matched {decoded}/{slots} slots including all {followed} branches")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--capture", action="store_true")
    mode.add_argument("--compare", type=Path, metavar="HIEWBIE")
    args = parser.parse_args()
    if args.capture:
        capture()
    else:
        compare(args.compare.resolve())
