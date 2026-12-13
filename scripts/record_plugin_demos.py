#!/usr/bin/env python3
"""Record each example plugin through the real native editor's Unix PTY.

Each scenario generates its own input, loads the checked-in manifest/module,
sends real keys, and checks screens and resulting files. The asciicast retains
actual PTY output and timings. GIFs replay that output with reading-time holds;
captions are outside the terminal. See docs/plugin-demos.md.
"""

from __future__ import annotations

import argparse
import hashlib
import inspect
import json
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
from typing import Any

from pty_smoke import ESC, F1, F2, F5, F11, PtySession, bracketed_paste, sanitized_events, write_recording


ROOT = Path(__file__).resolve().parents[1]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Demo:
    """One isolated input, native session, and recorded scenario."""

    def __init__(self, plugin: str, directory: Path, binary: Path) -> None:
        self.plugin = plugin
        self.directory = directory
        self.source_root = ROOT
        self.binary = binary
        self.session: PtySession | None = None
        self.path: Path | None = None
        self.original: bytes | None = None
        self.events: list[list] = []
        self.checks: list[dict[str, Any]] = []
        self.modules: dict[str, dict[str, str]] = {}
        self.completed = False

    def write(self, name: str, data: bytes | str) -> Path:
        path = self.directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(data, str):
            path.write_text(data, encoding="utf-8")
        else:
            path.write_bytes(data)
        return path

    def open(self, path: Path | str, caption: str = "Open the generated input", *,
             read_only: bool = False, editor_options: tuple[str, ...] = (),
             env: dict[str, str] | None = None) -> Demo:
        if self.session is not None:
            raise RuntimeError("A demonstration must use one continuous native session")
        self.path = self.directory / path if isinstance(path, str) else path
        self.original = self.path.read_bytes()
        # The editor owns its normal paths, inside this disposable session.
        # Do not inherit anyone's installed extensions, grants, or preferences.
        # A local empty INI also blocks legacy settings beside the executable.
        self.write("hiew8.ini", "[HiewIni 5.03]\n")
        environment = {
            "XDG_CONFIG_HOME": str(self.directory / "config"),
            "XDG_STATE_HOME": str(self.directory / "state"),
            "XDG_CACHE_HOME": str(self.directory / "cache"),
            **(env or {}),
        }
        options = editor_options or ("--mode", "hex")
        self.session = PtySession(
            self.binary, self.path, f"plugin demo: {self.plugin}", record=True,
            read_only=read_only, editor_options=options,
            editor_environment=environment, session_seconds=120,
        )
        self.session.__enter__()
        self.show(caption)
        return self

    def show(self, caption: str, visible: str | None = None) -> None:
        assert self.session is not None
        if visible is not None:
            self.session.wait_for_screen(visible, f"Expected visible text {visible!r}")
        self.session.event("m", caption)
        self.checks.append({"caption": caption, "visible": visible})

    def press(self, keys: bytes, caption: str, visible: str | None = None, **kwargs: Any) -> None:
        assert self.session is not None
        self.session.send(keys, caption, **kwargs)
        if visible is not None:
            self.session.wait_for_screen(visible, f"After {caption!r}, expected {visible!r}")
        self.checks.append({"caption": caption, "visible": visible})

    step = press

    def load(self, plugin: str, catalog_open: bool = False) -> None:
        directory = ROOT / "examples/plugins" / plugin
        manifest_path = directory / f"{plugin}.hxe"
        manifest = dict(line.split("=", 1) for line in manifest_path.read_text().splitlines() if "=" in line)
        module_path = directory / manifest["module"]
        if sha256(module_path) != manifest["sha256"]:
            raise RuntimeError(f"Manifest/module hash mismatch for {plugin}")
        for path in (manifest_path, module_path):
            shutil.copyfile(path, self.directory / path.name)
        self.modules[plugin] = {"manifest_sha256": sha256(manifest_path), "module_sha256": sha256(module_path)}
        if not catalog_open:
            self.press(F11, "F11: open the Extensions catalog", visible="Extensions")
        self.press(F2, "F2: choose the plugin manifest", visible="Path:")
        self.press(bracketed_paste(manifest_path.name.encode()),
                   f"Type {manifest_path.name}; keep its Wasm module beside it", visible=manifest_path.name)
        self.press(b"\r", f"Enter: load {manifest['name']}", visible=manifest["name"])

    def goto(self, offset: int) -> None:
        self.press(F5 + f"{offset:X}\r".encode(), f"F5: go to file offset {offset:X}h")

    def mark(self, first: int, last: int) -> None:
        self.goto(first)
        self.press(b"*", f"*: start the block at {first:X}h")
        self.goto(last)
        self.press(b"*", f"*: finish the block at {last:X}h ({last - first + 1} bytes)")

    def command(self, command: str, caption: str, visible: str | None = None) -> None:
        """Run one contributed command through the ordinary command index."""
        self.press(F1 + b"/" + command.encode() + b"\r", caption, visible=visible)

    def finish(
        self,
        expected_bytes: bytes | None = None,
        escapes: int = 3,
        *,
        exit_key: bytes = ESC,
    ) -> None:
        assert self.session is not None and self.path is not None and self.original is not None
        if escapes < 1:
            raise ValueError("An exit sequence must include the final Escape")
        expected = self.original if expected_bytes is None else expected_bytes
        self.session.expect_file(expected)
        self.session.event("m", "[end]")
        for index in range(escapes):
            key = exit_key if index == escapes - 1 else ESC
            self.session.send(key, "Exit editor" if index == escapes - 1 else "Close the remaining dialog",
                              expect_exit=index == escapes - 1)
        self.session.finish()
        self.session.expect_file(expected)
        self.events = sanitized_events(self.session.events, str(self.directory))
        self.checks.append({"file_bytes_verified": True, "length": len(expected),
                            "sha256": hashlib.sha256(expected).hexdigest()})
        self.completed = True

    def close(self) -> None:
        if self.session is not None:
            self.session.close()


def scenarios() -> dict[str, Any]:
    from plugin_demo_basic import SCENARIOS as basic
    from plugin_demo_formats import SCENARIOS as formats
    overlap = set(basic) & set(formats)
    if overlap:
        raise ValueError(f"Duplicate scenarios: {sorted(overlap)}")
    selected = {**basic, **formats}
    expected = {p.parent.name for p in (ROOT / "examples/plugins").glob("*/*.hxe")}
    if set(selected) != expected:
        raise ValueError(f"Scenario coverage mismatch: missing={expected - set(selected)}, extra={set(selected) - expected}")
    return selected


def record(plugin: str, scenario: Any, binary: Path, output: Path, *, source_commit: str,
           binary_version: str, render: bool) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix=f"hiewbie-demo-{plugin}-") as temporary:
        demo = Demo(plugin, Path(temporary).resolve(), binary)
        try:
            scenario(demo)
            if not demo.completed or demo.path is None or demo.original is None:
                raise RuntimeError(f"{plugin}: scenario did not finish and verify its session")
            directory = output / plugin
            directory.mkdir(parents=True, exist_ok=True)
            cast_path = directory / "native-demo.cast"
            manifest = dict(line.split("=", 1) for line in
                            (ROOT / "examples/plugins" / plugin / f"{plugin}.hxe").read_text().splitlines()
                            if "=" in line)
            title = f"Hiewbie native: {manifest['name']}"
            write_recording(cast_path, demo.events, title=title, filename=demo.path.name)
            info: dict[str, Any] = {
                "schema_version": 1,
                "plugin": plugin,
                "title": title,
                "source_commit": source_commit,
                "binary_sha256": sha256(binary),
                "binary_version": binary_version,
                "host": {"system": platform.system(), "machine": platform.machine(), "release": platform.release()},
                "terminal": {"width": 80, "height": 25, "term": "xterm-256color", "transport": "native Unix PTY"},
                "input": {"name": demo.path.name, "sha256": hashlib.sha256(demo.original).hexdigest(),
                          "bytes": len(demo.original), "provenance": "generated by the checked-in scenario"},
                "modules": demo.modules,
                "scenario": {
                    "name": f"{scenario.__module__}::{scenario.__name__}",
                    "sha256": hashlib.sha256(
                        inspect.getsource(scenario).encode("utf-8")
                    ).hexdigest(),
                },
                "producer": {
                    "recorder_sha256": sha256(Path(__file__)),
                    "renderer_sha256": sha256(ROOT / "scripts/render_plugin_demo.py"),
                },
                "checks": demo.checks,
                "recording": {"file": cast_path.name, "sha256": sha256(cast_path)},
            }
            if render:
                from render_plugin_demo import render_cast
                gif_path = directory / "native-demo.gif"
                info["rendering"] = render_cast(cast_path, gif_path, title=title)
                info["rendering"]["source_cast"] = cast_path.name
                info["rendering"]["sha256"] = sha256(gif_path)
            (directory / "native-demo.json").write_text(json.dumps(info, indent=2, ensure_ascii=False) + "\n")
            return info
        except Exception:
            if demo.session is not None:
                failure = ROOT / "target/plugin-demo-failures" / f"{plugin}.cast"
                write_recording(failure, sanitized_events(demo.session.events, str(demo.directory)),
                                title=f"FAILED plugin demo: {plugin}",
                                filename=demo.path.name if demo.path else "input.bin")
            raise
        finally:
            demo.close()


def main() -> None:
    available = scenarios()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="native hiewbie executable")
    parser.add_argument("--plugin", action="append", choices=sorted(available), help="record just this plugin (repeatable)")
    parser.add_argument("--output", type=Path, default=ROOT / "examples/plugins")
    parser.add_argument("--source-commit", help="exact source commit used to build the native binary")
    parser.add_argument("--no-render", action="store_true", help="record and verify the PTY without generating a GIF")
    parser.add_argument("--keep-going", action="store_true", help="try remaining scenarios after a failure")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    source_commit = args.source_commit or subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    binary_version = subprocess.check_output([str(binary), "--version"], text=True).strip()
    failures: list[str] = []
    for plugin in args.plugin or sorted(available):
        try:
            result = record(plugin, available[plugin], binary, args.output.resolve(),
                            source_commit=source_commit, binary_version=binary_version,
                            render=not args.no_render)
            print(f"PASS {plugin}: {len(result['checks'])} checks; {args.output / plugin / 'native-demo.cast'}", flush=True)
        except Exception as error:
            if not args.keep_going:
                raise
            failures.append(plugin)
            print(f"FAIL {plugin}: {error}", flush=True)
    if failures:
        raise SystemExit(f"Failed demonstrations: {', '.join(failures)}")


if __name__ == "__main__":
    main()
