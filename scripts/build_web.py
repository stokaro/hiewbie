#!/usr/bin/env python3
"""Build the pinned WASM adapter and package its local-only static assets."""

import argparse
import json
import pathlib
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
NOTICES = ROOT / "data/notices"
# Crate archives that omit their license files. The copies come from the
# upstream revisions recorded in data/notices/README.md.
UPSTREAM_NOTICES = {
    ("iced-x86", "1.22.0"): [ROOT / "web/notices/iced-x86-1.22.0-LICENSE.txt"],
    **{
        (name, version): [NOTICES / f"{name}-{version}" / file for file in files]
        for name, version, files in (
            ("wasmi", "2.0.4", ("LICENSE-MIT", "LICENSE-APACHE")),
            ("wasmi_core", "2.0.5", ("LICENSE-MIT", "LICENSE-APACHE")),
            ("wasmi_ir", "2.0.5", ("LICENSE-MIT", "LICENSE-APACHE")),
            ("wasmi_collections", "2.0.5", ("LICENSE-MIT", "LICENSE-APACHE")),
            ("wasmparser", "0.228.0", (
                "LICENSE-MIT", "LICENSE-APACHE", "LICENSE-Apache-2.0_WITH_LLVM-exception",
            )),
        )
    },
}


def source_identity(*, require_commit: bool = False, channel: str = "development") -> dict:
    # Notice collection also runs on Python 3.10, without tomllib. Import the
    # source metadata helper only when building the browser package needs it.
    from web_build_info import source_identity as read_source_identity

    return read_source_identity(require_commit=require_commit, channel=channel)


def build_wasm() -> pathlib.Path:
    wasm = None
    with subprocess.Popen(
        [
            "cargo", "build", "--locked", "--release", "--package", "hiewbie-web",
            "--target", "wasm32-unknown-unknown", "--message-format", "json-render-diagnostics",
        ],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        text=True,
    ) as cargo:
        for line in cargo.stdout:
            event = json.loads(line)
            if event.get("reason") == "compiler-artifact" and event["target"]["name"] == "hiewbie_web":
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


def dependency_notices() -> dict[str, bytes]:
    # Use the locked, filtered graph so the archive can be rebuilt offline
    # from the same Cargo cache. Include notices for resolved build tools too.
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "wasm32-unknown-unknown"],
        cwd=ROOT,
    ))
    packages = {package["id"]: package for package in metadata["packages"]}
    dependencies = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
    pending = [next(key for key, package in packages.items() if package["name"] == "hiewbie-web")]
    seen = set()
    notices = encoding_data_notices()
    inventory = []
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        pending.extend(dependencies[package_id])
        package = packages[package_id]
        if package["source"] is None:
            continue
        name, version = package["name"], package["version"]
        paths = [
            path for path in pathlib.Path(package["manifest_path"]).parent.iterdir()
            if path.is_file() and path.name.lower().startswith(("license", "copying", "notice", "copyright", "unlicense"))
        ]
        if package["license_file"]:
            paths.append(pathlib.Path(package["manifest_path"]).parent / package["license_file"])
        paths.extend(UPSTREAM_NOTICES.get((name, version), ()))
        if not paths and (name, version, package["license"]) != ("yaxpeax-arm", "0.5.0", "0BSD"):
            raise SystemExit(f"No retained license files for {name} {version}.")
        for path in sorted(set(paths)):
            notices[f"notices/{name}-{version}/{path.name}"] = path.read_bytes()
        inventory.append(f"{name} {version} | {package['license']} | {package['source']}")
    notices["notices/dependencies.txt"] = (
        "Locked WebAssembly dependency graph\n\n" + "\n".join(sorted(inventory)) + "\n"
    ).encode()
    return notices


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default=ROOT / "dist/hiewbie-web.zip", type=pathlib.Path)
    parser.add_argument(
        "--channel",
        choices=("development", "release-candidate"),
        default="development",
        help="record whether the exact archive is a development build or a qualification candidate",
    )
    options = parser.parse_args()
    identity = source_identity(channel=options.channel)
    wasm = build_wasm()
    options.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=options.output.parent, delete=False) as output:
        staged = pathlib.Path(output.name)
    try:
        assets = {name: (ROOT / "web" / name).read_bytes() for name in ASSETS}
        assets["hiewbie_web.wasm"] = wasm.read_bytes()
        assets["build-info.json"] = (json.dumps(identity, indent=2, sort_keys=True) + "\n").encode()
        assets["LICENSE"] = (ROOT / "LICENSE").read_bytes()
        assets["README.md"] = (ROOT / "web" / "README.md").read_bytes()
        assets["THIRD_PARTY_NOTICES.md"] = (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes()
        assets.update(dependency_notices())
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
