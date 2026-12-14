#!/usr/bin/env python3
"""Build the pinned WASM adapter and package its local-only static assets."""

import argparse
import json
import pathlib
import re
import subprocess
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
ASSETS = (
    "index.html", "terminal.css", "terminal.mjs", "worker.mjs", "edit-spool.mjs",
    "shell.mjs", "actions.mjs", "context-menu.mjs",
    "assets/favicon.svg", "assets/instrument-sans-var-latin.woff2",
    "assets/ibm-plex-mono-400-latin.woff2", "assets/ibm-plex-mono-400-symbols.woff2",
    "assets/OFL-Instrument-Sans.txt", "assets/OFL-IBM-Plex.txt",
)
LEGACY_HEM_ASSETS = ("hem-worker.mjs",)
# Only these archive members may be binary; the rest must be auditable text.
BINARY_ASSETS = re.compile(r"hiewbie_(web|hem_browser)\.wasm|assets/[a-z0-9-]+\.woff2")
# File names from the HIEW distribution, matching the native packaging guard.
REFERENCE_MATERIAL = re.compile(r"(?i)(^|/)(hiew\d*\.(exe|hlp|ini|xlt|ord|chm|key)|[^/]*\.hem)$")


def source_identity(*, require_commit: bool = False, channel: str = "development") -> dict:
    # Notice collection also runs on Python 3.10, without tomllib. Import the
    # source metadata helper only when building the browser package needs it.
    from web_build_info import source_identity as read_source_identity

    return read_source_identity(require_commit=require_commit, channel=channel)


def build_wasm(package: str, target: str) -> pathlib.Path:
    wasm = None
    with subprocess.Popen(
        [
            "cargo", "build", "--locked", "--release", "--package", package,
            "--target", "wasm32-unknown-unknown", "--message-format", "json-render-diagnostics",
        ],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        text=True,
    ) as cargo:
        for line in cargo.stdout:
            event = json.loads(line)
            if event.get("reason") == "compiler-artifact" and event["target"]["name"] == target:
                for name in event["filenames"]:
                    if name.endswith(".wasm"):
                        wasm = pathlib.Path(name)
        if cargo.wait():
            raise SystemExit(cargo.returncode)
    if wasm is None or not wasm.is_file():
        raise SystemExit("Cargo did not report the browser WASM artifact.")
    return wasm


def encoding_data_notices() -> dict[str, bytes]:
    """Generated mapping data is outside Cargo's registry dependency graph."""
    return {
        f"notices/native-encodings/{name}": (ROOT / "data/encodings" / name).read_bytes()
        for name in ("ICU-LICENSE.txt", "source-notices.txt", "manifest.json")
    }


def dependency_notices(packages: tuple[str, ...] = ("hiewbie-web",)) -> dict[str, bytes]:
    """Collect the WebAssembly graph's notices with the native packaging collector."""
    with tempfile.TemporaryDirectory() as directory:
        outputs = []
        # The collector resolves the locked graph offline, which needs every
        # package source, not only those the WebAssembly build downloaded.
        subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
        for index, package in enumerate(packages):
            output = pathlib.Path(directory) / f"tree-{index}"
            subprocess.run(
                [
                    "cargo", "xtask", "notices", "--package", package,
                    "--target", "wasm32-unknown-unknown", "--output", str(output),
                ],
                cwd=ROOT,
                check=True,
            )
            outputs.append(output)
        notices = {}
        inventories = []
        for output in outputs:
            for path in sorted(output.rglob("*")):
                if not path.is_file():
                    continue
                name = path.relative_to(output).as_posix()
                content = path.read_bytes()
                if name == "notices/inventory.json":
                    inventories.append(json.loads(content))
                elif name in notices and notices[name] != content:
                    raise SystemExit(f"The packaged graphs disagree about {name}.")
                else:
                    notices[name] = content
        inventory = inventories[0]
        records = {
            (record["package"], record["version"], record["locked_source"]): record
            for found in inventories for record in found["registry_packages"]
        }
        inventory["registry_packages"] = [records[key] for key in sorted(records)]
        if len(packages) > 1:
            inventory["helpers"] = [
                {
                    "file": "hiewbie_hem_browser.wasm",
                    "application": "hiewbie-hem-browser",
                    "target": "wasm32-unknown-unknown",
                }
            ]
        notices["notices/inventory.json"] = (
            json.dumps(inventory, indent=2, sort_keys=True) + "\n"
        ).encode()
    for name, content in encoding_data_notices().items():
        if notices.get(name) != content:
            raise SystemExit(f"The notice collector did not retain {name} unchanged.")
    inventory = json.loads(notices["notices/inventory.json"])
    rows = []
    for record in inventory["registry_packages"]:
        revision = record.get("source_revision")
        rows.append(
            f"{record['package']} {record['version']} | {record['license']} | {record['locked_source']}"
            + (f" | {revision}" if revision else "")
        )
    notices["notices/dependencies.txt"] = (
        "Locked WebAssembly dependency graph\n\n" + "\n".join(sorted(rows)) + "\n"
    ).encode()
    return notices


def check_contents(assets: dict[str, bytes]) -> None:
    """Reject HIEW distribution files and binary members other than the editor and fonts."""
    for name, content in assets.items():
        if REFERENCE_MATERIAL.search(name):
            raise SystemExit(f"{name} is HIEW distribution material.")
        if BINARY_ASSETS.fullmatch(name):
            continue
        try:
            content.decode("utf-8")
        except UnicodeDecodeError:
            raise SystemExit(f"{name} is not text; only the editor and fonts may be binary.") from None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default=ROOT / "dist/hiewbie-web.zip", type=pathlib.Path)
    parser.add_argument(
        "--channel",
        choices=("development", "release-candidate"),
        default="development",
        help="record whether the exact archive is a development build or a qualification candidate",
    )
    parser.add_argument(
        "--legacy-hem",
        action="store_true",
        help="include the opt-in original-HEM browser worker and its dependency notices",
    )
    options = parser.parse_args()
    identity = source_identity(channel=options.channel)
    identity["legacy_hem"] = options.legacy_hem
    wasm = build_wasm("hiewbie-web", "hiewbie_web")
    hem_wasm = (
        build_wasm("hiewbie-hem-browser", "hiewbie_hem_browser")
        if options.legacy_hem else None
    )
    options.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=options.output.parent, delete=False) as output:
        staged = pathlib.Path(output.name)
    try:
        assets = {name: (ROOT / "web" / name).read_bytes() for name in ASSETS}
        assets["hiewbie_web.wasm"] = wasm.read_bytes()
        if hem_wasm is not None:
            assets.update({name: (ROOT / "web" / name).read_bytes() for name in LEGACY_HEM_ASSETS})
            assets["hiewbie_hem_browser.wasm"] = hem_wasm.read_bytes()
        assets["build-info.json"] = (json.dumps(identity, indent=2, sort_keys=True) + "\n").encode()
        assets["LICENSE"] = (ROOT / "LICENSE").read_bytes()
        assets["README.md"] = (ROOT / "web" / "README.md").read_bytes()
        assets["THIRD_PARTY_NOTICES.md"] = (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes()
        packages = ("hiewbie-web", "hiewbie-hem-browser") if options.legacy_hem else ("hiewbie-web",)
        assets.update(dependency_notices(packages))
        check_contents(assets)
        with zipfile.ZipFile(staged, mode="w") as archive:
            for name, content in sorted(assets.items()):
                entry = zipfile.ZipInfo(name)
                entry.external_attr = 0o100644 << 16
                archive.writestr(entry, content, compress_type=zipfile.ZIP_DEFLATED)
        staged.chmod(0o644)
        staged.replace(options.output)
    finally:
        staged.unlink(missing_ok=True)
    print(options.output)


if __name__ == "__main__":
    main()
