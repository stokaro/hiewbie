#!/usr/bin/env python3
"""Build the first plugin in the languages of the documentation and run each one.

    python3 docs/site/scripts/languages.py target/debug c cpp zig assemblyscript wat
    python3 docs/site/scripts/languages.py --containers target/debug go swift d

src/data/languages.json has the commands that the page shows. Each one runs in a
new folder with the source from examples/first-plugin/languages. The module is
packed with the manifest of the Rust project and gets nine bytes. --containers
builds in the image of the language, without its compiler on this computer.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import subprocess
import tempfile
from pathlib import Path

SITE = Path(__file__).resolve().parents[1]
ROOT = SITE.parents[1]
SOURCES = ROOT / "examples/first-plugin/languages"
MANIFEST = ROOT / "examples/first-plugin/selected-bytes/selected-bytes.manifest"
# package.json and package-lock.json pin the npm compilers for this check. The page
# names no version of them, so that a reader gets the current one.
PACKAGES = SITE / "scripts/languages"
MODULE = "selected-bytes.wasm"
MESSAGE = "Message: Selected bytes: 9"


def run(command: list[str], folder: Path, **options) -> str:
    done = subprocess.run(command, cwd=folder, text=True, capture_output=True, timeout=900, **options)
    if done.returncode:
        raise SystemExit(f"{shlex.join(command)}: exit status {done.returncode}\n{done.stdout}{done.stderr}")
    return done.stdout


def build(language: dict, folder: Path, containers: bool) -> None:
    environment = dict(os.environ)
    if package := language.get("package"):
        if package not in json.loads((PACKAGES / "package.json").read_text())["dependencies"]:
            raise SystemExit(f"scripts/languages/package.json does not have {package}")
        for name in ("package.json", "package-lock.json"):
            shutil.copy(PACKAGES / name, folder)
        run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], folder)
        environment["PATH"] = f"{folder / 'node_modules/.bin'}{os.pathsep}{environment['PATH']}"
    command = language["build"]
    if not containers or "image" not in language:
        run(["sh", "-c", command], folder, env=environment)
        return
    # Standard input and output carry the files, so the daemon can be on another computer.
    script = f"mkdir /tmp/plugin && cd /tmp/plugin && cat > {language['file']} && {command} >&2 && cat {MODULE}"
    container = ["docker", "run", "--rm", "--interactive", "--network", "none", "--entrypoint", "sh"]
    with (folder / language["file"]).open("rb") as source, (folder / MODULE).open("wb") as module:
        subprocess.run([*container, language["image"], "-c", script], stdin=source, stdout=module, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("programs", type=Path, help="the folder of hiewbie and hxe")
    parser.add_argument("languages", nargs="*", help="the languages to build, all when there is none")
    parser.add_argument("--containers", action="store_true", help="build in a container where languages.json has an image")
    arguments = parser.parse_args()
    programs = arguments.programs.resolve()
    languages = {language["id"]: language for language in json.loads((SITE / "src/data/languages.json").read_text())}
    if unknown := set(arguments.languages) - set(languages):
        raise SystemExit(f"languages.json does not have {', '.join(sorted(unknown))}")
    for name in arguments.languages or languages:
        language = languages[name]
        with tempfile.TemporaryDirectory(prefix="hiewbie-language-") as temporary:
            folder = Path(temporary)
            shutil.copy(SOURCES / name / language["file"], folder)
            build(language, folder, arguments.containers)
            (folder / "sample.bin").write_bytes(bytes(64))
            plugin = ["selected-bytes.hxe"]
            run([str(programs / "hxe"), "pack", "--manifest", str(MANIFEST), "--module", MODULE, "--output", *plugin], folder)
            run([str(programs / "hxe"), "validate", *plugin, "--probe-abi"], folder)
            report = run([str(programs / "hiewbie"), "--run-extension", *plugin, "--extension-block", "10:19", "sample.bin"], folder)
            if MESSAGE not in report.splitlines():
                raise SystemExit(f"{language['name']}: the plugin did not report nine bytes\n{report}")
            print(f"{language['name']}: {(folder / MODULE).stat().st_size} bytes, the report is right")


if __name__ == "__main__":
    main()
