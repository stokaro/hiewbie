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
DOCUMENTATION = "docs"
DOCUMENTATION_REQUIRED = {
    "index.html", "versions.json", "build-info.json", "robots.txt", "sitemap.xml",
    "version-picker.js", "version-picker.css", "legacy-docs.css",
    "edge/index.html", "edge/404.html", "edge/go/index.html", "edge/pagefind/pagefind.js",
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


def add_documentation(site: pathlib.Path, staged: pathlib.Path) -> None:
    """Put all versions of the documentation beside the editor, in their own folder."""
    missing = sorted(name for name in DOCUMENTATION_REQUIRED if not (site / name).is_file())
    if missing:
        raise ValueError(f"The documentation is not built: {', '.join(missing)}")
    if (staged / DOCUMENTATION).exists():
        raise ValueError("The browser archive already has a folder for the documentation.")
    for path in sorted(site.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"Documentation assets must be regular files: {path.relative_to(site)}")
        if path.is_file() and path.stat().st_size > MAX_ASSET_BYTES:
            raise ValueError(f"Documentation asset exceeds Cloudflare's 25 MiB limit: {path.relative_to(site)}")
    shutil.copytree(site, staged / DOCUMENTATION)
    if sum(path.is_file() for path in staged.rglob("*")) > MAX_ASSETS:
        raise ValueError("The editor and the documentation have too many assets.")


def stage(archive: pathlib.Path, output: pathlib.Path, identity: dict, documentation: pathlib.Path) -> dict:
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
        add_documentation(documentation, staged)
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
    parser.add_argument("--documentation", type=pathlib.Path, default=ROOT / "dist/documentation")
    options = parser.parse_args()
    metadata = stage(
        options.archive, ROOT / "dist/online", source_identity(require_commit=True), options.documentation
    )
    print(f"Staged development build {metadata['commit']} in dist/online")


if __name__ == "__main__":
    main()
