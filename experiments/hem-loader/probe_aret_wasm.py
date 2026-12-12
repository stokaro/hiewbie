#!/usr/bin/env python3
"""Replay the pinned ARET WASM fixture set without the upstream skip path."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def upstream_cases(source):
    test = (source / "tests/wasm_target.rs").read_text(encoding="utf-8")
    cases = re.findall(r'wasm_run\(\s*("[^"]+")\s*,\s*("[^"]+")\s*,?\s*\);', test)
    if len(cases) != 7:
        raise ValueError("expected the seven cases from the pinned upstream Wasm test")
    return [(json.loads(name), json.loads(stdout)) for name, stdout in cases]


def probe_case(args, env, name, expected):
    fixture = args.source / "tests/m1/fixtures" / name
    output = args.output / fixture.stem
    output.mkdir()
    report = {"fixture": name, "input_sha256": sha256(fixture), "run_exit": None}
    translate = subprocess.run(
        [args.aret, "--mode", "transpile", "--target", "wasm", "--out-dir", output, fixture],
        cwd=args.source, env=env, capture_output=True, timeout=100,
    )
    (output / "translate.log").write_bytes(translate.stdout + translate.stderr)
    report["translate_exit"] = translate.returncode
    if translate.returncode != 0:
        return report

    module = output / "app.wasm"
    report["output_sha256"] = sha256(module)
    report["output_bytes"] = module.stat().st_size
    runtime = subprocess.run(
        [args.wasmtime, "run", "-W", "fuel=1000000000", "-W", "max-memory-size=268435456",
         "-W", "timeout=20s", module], capture_output=True, timeout=30,
    )
    (output / "stdout").write_bytes(runtime.stdout)
    (output / "stderr").write_bytes(runtime.stderr)
    report["run_exit"] = runtime.returncode
    report["matched_stdout"] = expected.encode("utf-8") in runtime.stdout
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="pinned ARET checkout")
    parser.add_argument("aret", type=Path, help="native binary built from the checkout")
    parser.add_argument("sdk", type=Path, help="extracted WASI SDK directory")
    parser.add_argument("wasmtime", type=Path, help="Wasmtime executable")
    parser.add_argument("output", type=Path, help="new directory for logs and report")
    args = parser.parse_args()
    for name in ("source", "aret", "sdk", "wasmtime"):
        setattr(args, name, getattr(args, name).resolve(strict=True))
    args.output = args.output.resolve()
    args.output.mkdir()
    clang = args.sdk / "bin/clang"
    sysroot = args.sdk / "share/wasi-sysroot"
    c_file = args.output / "preflight.c"
    c_file.write_bytes(b"int main(void) { return 0; }\n")
    preflight = c_file.with_suffix(".wasm")
    subprocess.run([clang, "--target=wasm32-wasi", f"--sysroot={sysroot}",
                    c_file, "-o", preflight], check=True, timeout=30)
    subprocess.run([args.wasmtime, "run", preflight], check=True, timeout=30)

    env = dict(os.environ, WASM_CC=str(clang), WASI_SYSROOT=str(sysroot))
    reports = []
    for name, expected in upstream_cases(args.source):
        try:
            report = probe_case(args, env, name, expected)
        except subprocess.TimeoutExpired as error:
            report = {"fixture": name, "timeout_seconds": error.timeout}
        reports.append(report)
    data = {"aret_sha256": sha256(args.aret), "preflight_sha256": sha256(preflight),
            "observations": reports}
    (args.output / "report.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    return int(any(row.get("run_exit") != 0 or not row.get("matched_stdout") for row in reports))


if __name__ == "__main__":
    raise SystemExit(main())
