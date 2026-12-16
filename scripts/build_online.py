#!/usr/bin/env python3
"""Stage the browser archive and its source identity for Cloudflare Static Assets."""

import argparse
import hashlib
import json
import pathlib
import shutil
import stat
import tempfile
import zipfile

from web_build_info import ROOT, source_identity

MAX_ASSET_BYTES = 25 * 1024 * 1024
MAX_ASSETS = 20_000
REQUIRED = {
    "index.html", "terminal.css", "terminal.mjs", "worker.mjs", "edit-spool.mjs", "hiewbie_web.wasm",
    "LICENSE", "README.md", "THIRD_PARTY_NOTICES.md", "notices/dependencies.txt", "build-info.json",
    "shell.mjs", "actions.mjs", "context-menu.mjs", "assets/favicon.svg", "assets/instrument-sans-var-latin.woff2",
    "assets/ibm-plex-mono-400-latin.woff2", "assets/ibm-plex-mono-400-symbols.woff2",
    "assets/OFL-Instrument-Sans.txt", "assets/OFL-IBM-Plex.txt",
}
LEGACY_HEM_REQUIRED = {"hem-worker.mjs", "hiewbie_hem_browser.wasm"}


def check_hem_assets(identity: dict, names: set[str]) -> bool:
    """Keep package qualification, hosting, and the F11 picker in agreement."""
    enabled = identity.get("legacy_hem", False)
    if not isinstance(enabled, bool):
        raise ValueError("The browser archive's legacy_hem flag must be a boolean.")
    if enabled:
        missing = LEGACY_HEM_REQUIRED - names
        if missing:
            raise ValueError("Legacy HEM assets are missing: " + ", ".join(sorted(missing)))
    elif LEGACY_HEM_REQUIRED & names:
        raise ValueError("Original HEM assets require legacy_hem to be true.")
    return enabled


def stage(archive: pathlib.Path, output: pathlib.Path, identity: dict) -> dict:
    output.parent.mkdir(parents=True, exist_ok=True)
    staged = pathlib.Path(tempfile.mkdtemp(prefix=".online-", dir=output.parent))
    try:
        with zipfile.ZipFile(archive) as package:
            entries = [entry for entry in package.infolist() if not entry.is_dir()]
            names = {entry.filename for entry in entries}
            if len(entries) > MAX_ASSETS or len(names) != len(entries):
                raise ValueError("The browser archive has too many or duplicate asset paths.")
            missing = REQUIRED - names
            if missing:
                raise ValueError(f"The browser archive is incomplete: {', '.join(sorted(missing))}")
            packaged_identity = json.loads(package.read("build-info.json"))
            legacy_hem = check_hem_assets(packaged_identity, names)
            for entry in entries:
                path = pathlib.PurePosixPath(entry.filename)
                if path.is_absolute() or pathlib.PureWindowsPath(entry.filename).drive or ".." in path.parts or "\\" in entry.filename:
                    raise ValueError(f"Invalid browser asset path: {entry.filename}")
                if stat.S_ISLNK(entry.external_attr >> 16):
                    raise ValueError(f"Browser assets must be regular files: {entry.filename}")
                if entry.file_size > MAX_ASSET_BYTES:
                    raise ValueError(f"Browser asset exceeds Cloudflare's 25 MiB limit: {entry.filename}")
                destination = staged / entry.filename
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(package.read(entry))

        if (staged / "hiewbie_web.wasm").read_bytes()[:8] != b"\x00asm\x01\x00\x00\x00":
            raise ValueError("The browser archive does not contain a WebAssembly module.")
        if legacy_hem and (
            staged / "hiewbie_hem_browser.wasm"
        ).read_bytes()[:8] != b"\x00asm\x01\x00\x00\x00":
            raise ValueError("The browser archive does not contain the portable HEM module.")
        if not identity.get("commit") or packaged_identity.get("commit") != identity["commit"]:
            raise ValueError("The browser archive source commit does not match the hosting checkout.")
        metadata = {
            **identity,
            "legacy_hem": legacy_hem,
            "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
            "wasm_sha256": hashlib.sha256((staged / "hiewbie_web.wasm").read_bytes()).hexdigest(),
        }
        if legacy_hem:
            metadata["hem_wasm_sha256"] = hashlib.sha256(
                (staged / "hiewbie_hem_browser.wasm").read_bytes()
            ).hexdigest()
        (staged / "build-info.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")
        if output.exists():
            shutil.rmtree(output)
        staged.replace(output)
        return metadata
    finally:
        if staged.exists():
            shutil.rmtree(staged)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=pathlib.Path, default=ROOT / "dist/hiewbie-web.zip")
    options = parser.parse_args()
    metadata = stage(options.archive, ROOT / "dist/online", source_identity(require_commit=True))
    print(f"Staged development build {metadata['commit']} in dist/online")


if __name__ == "__main__":
    main()
