"""Run HXE examples from an extracted thin macOS test package on its native CPU."""

import argparse
from pathlib import Path
import shutil
import tempfile

import candidate


def replay(archive, out):
    files = candidate.archive_files(archive)
    with tempfile.TemporaryDirectory(prefix="hiewbie-hxe-") as directory:
        root = Path(directory)
        for name in ("hiewbie", "hiewbie-hem-portable-host"):
            data, mode = files[name]
            if mode != 0o755 or data != (out / name).read_bytes():
                raise ValueError(f"Packaged {name} differs from the native build or is not executable")
            (root / name).write_bytes(data)
            (root / name).chmod(mode)
        modules = root / "extensions"
        modules.mkdir()
        for module in (candidate.ROOT / "examples/plugins").glob("*/*.hxe"):
            shutil.copyfile(module, modules / module.name)
        report = candidate.run(["sh", "build/extension-check.sh", root / "hiewbie",
                                modules, "build/extension-check.txt"])
        print(report)
        print(f"HXE test archive SHA-256 {candidate.digest(archive)}")
        print(f"Extracted editor SHA-256 {candidate.digest(root / 'hiewbie')}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=candidate.NATIVE_ARCHITECTURES)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    candidate.require_native(args.target)
    archive = candidate.package_inspected(args.target, out, "Local HXE test package without Developer ID")
    replay(archive, out)


if __name__ == "__main__":
    main()
