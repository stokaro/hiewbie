#!/usr/bin/env python3
"""Build two import-free Core Wasm guests and one dynamic-list WIT component."""
import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent / "guests"))
from failures import CASES, module

ROOT = Path(__file__).resolve().parent / "guests"
MEMORY = 4 * 65536


def run(*args):
    subprocess.run([str(arg) for arg in args], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--wasm-ld", default="wasm-ld")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--jco", default="jco")
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    def compile_c(name, exports, *defines):
        obj = out / f"{name}.o"
        run(args.clang, "--target=wasm32-unknown-unknown", "-std=c17", "-O2",
            "-nostdlib", "-Wall", "-Wextra", "-Werror", *defines,
            "-c", ROOT / "invert.c", "-o", obj)
        run(args.wasm_ld, "--no-entry", "--export-memory", "--strip-all",
            f"--max-memory={MEMORY}", *(f"--export={item}" for item in exports),
            obj, "-o", out / f"{name}.wasm")

    compile_c("c", ("abi_version", "buffer", "transform"))
    run(args.rustc, "--edition=2024", "--target=wasm32-unknown-unknown", "--crate-type=cdylib",
        "-C", "opt-level=z", "-C", "panic=abort", "-C", "strip=symbols",
        "-C", "link-arg=-zstack-size=65536", "-C", f"link-arg=--max-memory={MEMORY}",
        ROOT / "invert.rs", "-o", out / "rust.wasm")

    for name, options in CASES.items():
        source = out / f"{name}.wat"
        source.write_text(module(options), encoding="utf-8")
        run(args.jco, "parse", source, "-o", out / f"{name}.wasm")

    compile_c("canonical", ("cabi_realloc", "propose"), "-DCOMPONENT")
    run(args.jco, "embed", out / "canonical.wasm", "--wit", ROOT / "transform.wit",
        "-o", out / "typed.wasm")
    run(args.jco, "new", out / "typed.wasm", "-o", out / "component.wasm")
    run(args.jco, "transpile", out / "component.wasm", "--name", "component",
        "--no-wasi-shim", "--no-nodejs-compat", "--no-typescript", "-b", "0",
        "-o", out / "adapted")


if __name__ == "__main__":
    main()
