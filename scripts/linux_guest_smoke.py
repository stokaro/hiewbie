#!/usr/bin/env python3
"""Qualify an extracted GNU/Linux release in a minimum Ubuntu guest."""

import hashlib
import json
import os
import platform
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import pty_smoke as pty

LOADERS = {
    "x86_64": "/lib64/ld-linux-x86-64.so.2",
    "aarch64": "/lib/ld-linux-aarch64.so.1",
    "riscv64": "/lib/ld-linux-riscv64-lp64d.so.1",
}
LARGE_OFFSET = 0x1_0000_0010
MARKER = b"AFTER-4G-LINUX"
CAPABILITY = "decode.x86-32"


def output(binary: Path, *args: str) -> str:
    return subprocess.check_output([str(binary), *args], timeout=20, text=True)


def check(condition: bool, reason: str) -> None:
    if not condition:
        raise pty.SmokeFailure(reason)


def run(binary: Path, version: str, expected_digest: str, commit: str) -> dict:
    machine = os.uname().machine
    loader = LOADERS.get(machine)
    check(loader is not None, f"unsupported GNU/Linux guest machine {machine}")
    digest = hashlib.sha256()
    with binary.open("rb") as file:
        for chunk in iter(lambda: file.read(65536), b""):
            digest.update(chunk)
    identity = digest.hexdigest()
    check(identity == expected_digest, "guest binary differs from inspected artifact")
    check(Path(loader).is_file(), f"GNU {machine} dynamic loader is missing")
    check(output(binary, "--version").strip() == f"hiewbie {version} ({commit[:10]})", "wrong version")
    check("--dump" in output(binary, "--help"), "help did not describe raw-file inspection")
    capabilities = json.loads(output(binary, "--capabilities", "--json"))["capabilities"]
    check(
        any(cap["id"] == CAPABILITY and cap["status"] != "unavailable" for cap in capabilities),
        "x86 Decode is not reported as available",
    )
    hem = next((cap for cap in capabilities if cap["id"] == "extensions.hem"), None)
    check(hem is not None and hem["status"] == "limited",
          "the packaged portable HEM backend is not reported as limited")
    helper = binary.with_name("hiewbie-hem-portable-host")
    check(helper.is_file() and os.access(helper, os.X_OK),
          "the packaged portable HEM helper is missing or not executable")

    # The same modules run on every other platform.
    probe = Path(__file__).resolve().parent
    subprocess.run(
        ["sh", str(probe / "host-inspection/host-inspection.sh"), str(binary)],
        check=True, timeout=120,
    )
    subprocess.run(
        ["sh", str(probe / "extension-check.sh"), str(binary), str(probe / "extensions"),
         str(probe / "extension-check.txt")],
        check=True, timeout=120,
    )

    pty.SESSION_SECONDS = 60.0
    pty.ACTION_SECONDS = 10.0
    with tempfile.TemporaryDirectory(prefix="hiewbie-linux-") as temp:
        workspace = Path(temp)
        hem_input = workspace / "hem-input.bin"
        hem_input.write_bytes(b"portable HEM helper probe")
        unqualified = workspace / "unqualified.hem"
        unqualified.write_bytes(b"MZ-unqualified portable HEM probe")
        refused = subprocess.run(
            [str(binary), "--run-hem", str(unqualified), "--json", str(hem_input)],
            capture_output=True, text=True, timeout=20,
        )
        check(refused.returncode != 0
              and "unqualified.hem during initialization" in refused.stderr
              and "qualified portable HEM profile" not in refused.stderr,
              "the packaged editor did not execute the portable HEM helper protocol")
        print("passed packaged portable HEM helper startup and protocol", flush=True)

        pty.decode_x86(binary, workspace / "decode", record=False)
        print("passed x86 Decode and branch navigation", flush=True)
        edit = workspace / "edit"
        pty.edit_save(binary, edit, record=False)
        expected = bytearray(pty.FIXTURE_BYTES)
        expected[0x10] = 0x7F
        expected[0x20] = ord("Z")
        fixture = edit / pty.FIXTURE_NAME
        check(fixture.read_bytes() == expected, "saved file bytes differ")
        mtime_ns = fixture.stat().st_mtime_ns
        dump = output(binary, "--dump", "--offset", "0x10", "--", str(fixture))
        check("7F 11 12" in dump, "reopened file did not show the saved hex byte")
        with pty.PtySession(binary, fixture, "cancel unsaved edit", record=False) as session:
            session.send(pty.F3, "Begin editing the reopened fixture")
            session.send(b"AB", "Stage a changed first byte")
            session.expect_file(bytes(expected), mtime_ns=mtime_ns)
            session.send(pty.ESC, "Discard the staged edit")
            session.send(pty.ESC, "Exit", expect_exit=True)
            session.finish()
            session.expect_file(bytes(expected), mtime_ns=mtime_ns)
        print("passed edit, save, reopen, cancel, and terminal restoration", flush=True)

        sparse = workspace / "sparse.bin"
        with sparse.open("wb") as file:
            file.write(b"BEGINNING")
            file.seek(LARGE_OFFSET)
            file.write(MARKER)
        info = sparse.stat()
        check(info.st_size == LARGE_OFFSET + len(MARKER), "wrong sparse fixture length")
        check(info.st_blocks * 512 < 64 * 1024, "generated fixture is not sparse")
        dump = output(binary, "--dump", "--offset", hex(LARGE_OFFSET), "--", str(sparse))
        check(MARKER.decode() in dump, "headless dump missed bytes beyond 4 GiB")
        with pty.PtySession(binary, sparse, "sparse-file navigation", record=False) as session:
            session.send(pty.F5, "Open Goto")
            before = len(session.output)
            session.send(f"{LARGE_OFFSET:X}\r".encode(), "Navigate past 4 GiB",
                         expect_output=MARKER[-5:])
            visible = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", session.output[before:])
            check(MARKER in visible, "Hex viewport missed bytes beyond 4 GiB")
            session.send(pty.ESC, "Exit", expect_exit=True)
            session.finish()
        after = sparse.stat()
        check((after.st_size, after.st_mtime_ns) == (info.st_size, info.st_mtime_ns),
              "read-only navigation modified the sparse file")
        print(f"passed sparse file of {info.st_size} bytes at offset {LARGE_OFFSET:#x}", flush=True)

    print(f"Kernel release: {os.uname().release}", flush=True)
    return {
        "sha256": identity,
        "machine": machine,
        "versions": {
            "os": platform.freedesktop_os_release()["VERSION_ID"],
            "kernel": os.uname().release.split("-", 1)[0],
            "glibc": os.confstr("CS_GNU_LIBC_VERSION").split()[1],
        },
        "features": ["GNU ELF dynamic loader"],
        "checks": [
            "startup", "version", "help", "open", "navigation", "edit", "save",
            "reopen", "cancel", "terminal-cleanup", "host-inspection", "cross-isa", "archive-extract",
            "sparse-4g", "portable-hem-helper",
        ],
        "verified_capabilities": [CAPABILITY, "extensions.hem"],
    }


if __name__ == "__main__":
    result = run(Path(sys.argv[1]), *sys.argv[2:5])
    print("HIEWBIE_RUNTIME_JSON=" + json.dumps(result), flush=True)
