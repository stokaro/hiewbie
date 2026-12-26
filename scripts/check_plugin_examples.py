#!/usr/bin/env python3
"""Validate the complete example-plugin integration and recording inventory."""

from __future__ import annotations

import hashlib
import inspect
import json
from pathlib import Path
import re
import sys
from typing import Any, Callable

from hxe import fields, manifest as embedded_manifest


ROOT = Path(__file__).resolve().parents[1]
INVENTORY = Path("examples/plugins/inventory.json")
INDEX = Path("examples/plugins/README.md")
HEX_64 = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
SURFACE_STATES = {
    "available",
    "available-view-only",
    "service",
    "unavailable-native-program",
}


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def scenario_name(scenario: Callable[..., Any]) -> str:
    return f"{scenario.__module__}::{scenario.__name__}"


def scenario_digest(scenario: Callable[..., Any]) -> str:
    return hashlib.sha256(inspect.getsource(scenario).encode("utf-8")).hexdigest()


def expected_paths(plugin: str) -> tuple[str, list[str]]:
    directory = f"examples/plugins/{plugin}"
    return (
        f"{directory}/README.md",
        [
            f"{directory}/native-demo.cast",
            f"{directory}/native-demo.gif",
            f"{directory}/native-demo.json",
        ],
    )


def caption_errors(text: str, recorded: dict[str, dict[str, Any]]) -> list[str]:
    """Check what a document says about embedded native recordings.

    Each caption, from the image to the next heading, must name the commit and
    host that the recording's metadata names, and its count of recordings.
    """
    errors: list[str] = []
    for found in re.finditer(r"\]\(([a-z0-9-]+)/native-demo\.gif\)", text):
        plugin = found.group(1)
        metadata = recorded.get(plugin)
        if metadata is None:
            errors.append(f"index: {plugin} recording has no metadata")
            continue
        end = re.compile(r"^#", re.MULTILINE).search(text, found.end())
        caption = text[found.end() : end.start() if end else len(text)]
        commit = metadata.get("source_commit", "")
        for named in re.findall(r"commit/([0-9a-f]{7,40})", caption):
            if named != commit:
                errors.append(f"index: {plugin} caption links {named}, recorded {commit}")
        for named in re.findall(r"\[`([0-9a-f]{7,40})`\]", caption):
            if not commit.startswith(named):
                errors.append(f"index: {plugin} caption names {named}, recorded {commit}")
        host = metadata.get("host", {})
        count = re.search(r"one of the (\d+) native (\S+) (\S+) PTY recordings", caption)
        if count:
            if int(count.group(1)) != len(recorded):
                errors.append(
                    f"index: {plugin} caption counts {count.group(1)} recordings, "
                    f"there are {len(recorded)}"
                )
            if (count.group(2), count.group(3)) != (host.get("system"), host.get("machine")):
                errors.append(
                    f"index: {plugin} caption names {count.group(2)} {count.group(3)}, "
                    f"recorded on {host.get('system')} {host.get('machine')}"
                )
    return errors


def validate(root: Path, scenarios: dict[str, Callable[..., Any]]) -> list[str]:
    errors: list[str] = []
    recorded: dict[str, dict[str, Any]] = {}
    inventory_path = root / INVENTORY
    try:
        inventory = json.loads(inventory_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return [f"{inventory_path}: {error}"]
    if (inventory.get("schema"), inventory.get("issue")) != (1, 503):
        errors.append("plugin inventory must be schema 1 for issue 503")
    entries = inventory.get("plugins")
    if not isinstance(entries, list):
        return errors + ["plugin inventory needs a plugins list"]
    by_id = {entry.get("id"): entry for entry in entries if isinstance(entry, dict)}
    if len(by_id) != len(entries) or None in by_id:
        errors.append("plugin inventory IDs must be present and unique")
    if list(by_id) != sorted(by_id):
        errors.append("plugin inventory must be sorted by ID")

    actual = {}
    for path in sorted(inventory_path.parent.glob("*/*.hxe")):
        plugin = path.parent.name
        if path.name != f"{plugin}.hxe":
            errors.append(f"{plugin}: unexpected {path.name}, expected {plugin}.hxe")
            continue
        actual[plugin] = path
    if set(by_id) != set(actual):
        errors.append(
            "inventory/manifests differ: "
            f"missing={sorted(set(actual) - set(by_id))}, "
            f"extra={sorted(set(by_id) - set(actual))}"
        )
    if set(scenarios) != set(actual):
        errors.append(
            "scenario/manifests differ: "
            f"missing={sorted(set(actual) - set(scenarios))}, "
            f"extra={sorted(set(scenarios) - set(actual))}"
        )

    parsed: dict[str, tuple[int, dict[str, list[str]]]] = {}
    providers: dict[str, str] = {}
    for plugin, manifest in actual.items():
        try:
            parsed[plugin] = fields(manifest)
        except ValueError as error:
            errors.append(str(error))
            continue
        _, manifest_fields = parsed[plugin]
        source = manifest.with_suffix(".manifest")
        if not source.is_file() or source.read_text(encoding="utf-8") != embedded_manifest(manifest):
            errors.append(f"{plugin}: embedded metadata differs from its source manifest")
        if manifest.with_suffix(".wasm").exists():
            errors.append(f"{plugin}: distribute only .hxe, not a companion .wasm")
        if manifest_fields.get("kind") != ["plugin"]:
            errors.append(f"{plugin}: expected kind=plugin")
        for service in manifest_fields.get("provides", []):
            name = service.split(":", 1)[0]
            if name in providers:
                errors.append(f"service {name} has duplicate providers")
            providers[name] = plugin

    recorder = root / "scripts/record_plugin_demos.py"
    renderer = root / "scripts/render_plugin_demo.py"
    producer_hashes = {
        "recorder_sha256": digest(recorder) if recorder.is_file() else "",
        "renderer_sha256": digest(renderer) if renderer.is_file() else "",
    }
    allowed_keys = {
        "id", "role", "commands", "views", "dependencies", "demonstrated_by",
        "surfaces", "shortcuts", "scenario", "readme", "recordings",
    }
    for plugin, entry in by_id.items():
        if plugin not in actual or plugin not in parsed or plugin not in scenarios:
            continue
        unknown = set(entry) - allowed_keys
        if unknown:
            errors.append(f"{plugin}: unknown inventory keys {sorted(unknown)}")
        schema, manifest = parsed[plugin]
        if manifest.get("id") != [plugin]:
            errors.append(f"{plugin}: manifest ID does not match its directory")
        commands = [
            f"extension.{plugin}.{line.split(':', 1)[0]}"
            for line in manifest.get("command", [])
        ]
        views = [
            f"extension-view.{plugin}.{line.split(':', 1)[0]}"
            for line in manifest.get("view", [])
        ]
        role = "service" if manifest.get("input") == ["request"] else (
            "resident" if views else "command"
        )
        if entry.get("role") != role:
            errors.append(f"{plugin}: role must be {role}")
        if entry.get("commands") != commands:
            errors.append(f"{plugin}: command inventory does not match the manifest")
        placements = {}
        for line in manifest.get("placement", []):
            local, values = line.split(":", 1)
            placements[local] = values.split(",")
        command_ids = [line.split(":", 1)[0] for line in manifest.get("command", [])]
        if set(placements) != set(command_ids):
            errors.append(f"{plugin}: every command needs one placement declaration")
        for local, values in placements.items():
            if not {"index", "main", "context"}.issubset(values):
                errors.append(f"{plugin}.{local}: example command needs index, main, and context placement")
        shortcuts = {
            f"extension.{plugin}.{local}": chord
            for local, chord in (
                line.split(":", 1) for line in manifest.get("shortcut", [])
            )
        }
        if entry.get("shortcuts", {}) != shortcuts:
            errors.append(f"{plugin}: shortcut inventory does not match the manifest")
        if entry.get("views") != views:
            errors.append(f"{plugin}: view inventory does not match the manifest")
        if role == "service":
            if schema != 4 or commands or views or not entry.get("demonstrated_by"):
                errors.append(f"{plugin}: a service needs a v4 artifact and a consumer demo")
        elif schema != 4 or not commands:
            errors.append(f"{plugin}: an integrated example needs a v4 command")
        dependencies = []
        for service in manifest.get("uses", []):
            provider = providers.get(service.split(":", 1)[0])
            if provider is None:
                errors.append(f"{plugin}: no example provides {service}")
            else:
                dependencies.append(provider)
        if entry.get("dependencies") != dependencies:
            errors.append(f"{plugin}: dependency inventory does not match uses=")
        surfaces = entry.get("surfaces")
        if (
            not isinstance(surfaces, dict)
            or set(surfaces) != {"native", "browser"}
            or any(value not in SURFACE_STATES for value in surfaces.values())
        ):
            errors.append(f"{plugin}: invalid native/browser surface inventory")

        readme, recordings = expected_paths(plugin)
        if entry.get("readme") != readme or entry.get("recordings") != recordings:
            errors.append(f"{plugin}: README or recording paths are not canonical")
        readme_path = root / readme
        if not readme_path.is_file():
            errors.append(f"{plugin}: README is missing")
        else:
            text = readme_path.read_text(encoding="utf-8")
            for command in commands:
                if command not in text:
                    errors.append(f"{plugin}: README does not name {command}")
            if "native-demo.gif" not in text or "native-demo.cast" not in text:
                errors.append(f"{plugin}: README does not link both native recordings")
            readme_requirements = {
                "a browser workflow": r"^## .*browser",
                "a native workflow": r"^## .*native",
                "installation/loading instructions": r"F11|Ctrl\+N|Load extension",
                "a visible result description": r"result|report|finding|row|map|output",
                "close/reopen/unload lifecycle": r"close|reopen|unload|reload",
            }
            for requirement, pattern in readme_requirements.items():
                if not re.search(pattern, text, flags=re.IGNORECASE | re.MULTILINE):
                    errors.append(f"{plugin}: README needs {requirement}")
            if surfaces.get("browser") != "unavailable-native-program" and not re.search(
                r"click|mouse|double", text, flags=re.IGNORECASE
            ):
                errors.append(f"{plugin}: README needs browser pointer actions")

        scenario = scenarios[plugin]
        if entry.get("scenario") != scenario_name(scenario):
            errors.append(f"{plugin}: scenario identity does not match the recorder")
        for relative in recordings:
            if not (root / relative).is_file():
                errors.append(f"{plugin}: missing {relative}")
        metadata_path = root / recordings[2]
        if not metadata_path.is_file():
            continue
        try:
            metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as error:
            errors.append(f"{plugin}: invalid recording metadata: {error}")
            continue
        if metadata.get("plugin") != plugin:
            errors.append(f"{plugin}: recording metadata names another plugin")
        recorded[plugin] = metadata
        source_commit = metadata.get("source_commit")
        if not isinstance(source_commit, str) or not COMMIT.fullmatch(source_commit):
            errors.append(f"{plugin}: recording needs the full source commit")
        expected_scenario = {
            "name": scenario_name(scenario),
            "sha256": scenario_digest(scenario),
        }
        if metadata.get("scenario") != expected_scenario:
            errors.append(f"{plugin}: recording scenario is stale")
        if metadata.get("producer") != producer_hashes:
            errors.append(f"{plugin}: recording producer is stale")
        modules = metadata.get("modules")
        if not isinstance(modules, dict):
            errors.append(f"{plugin}: recording has no module inventory")
            continue
        required_modules = {plugin, *dependencies}
        demonstrated_by = entry.get("demonstrated_by")
        if demonstrated_by:
            required_modules.add(demonstrated_by)
        if not required_modules.issubset(modules):
            errors.append(f"{plugin}: recording omits its module or dependency")
        for module, recorded_module in modules.items():
            # A demonstration can also load a module from the plugins directory.
            module_path = actual.get(module) or root / "plugins" / module / f"{module}.hxe"
            if not module_path.is_file():
                errors.append(f"{plugin}: recorded {module} has no file")
            elif recorded_module != {"artifact_sha256": digest(module_path)}:
                errors.append(f"{plugin}: recorded {module} bytes are stale")
        recording = metadata.get("recording", {})
        rendering = metadata.get("rendering", {})
        cast_path, gif_path = root / recordings[0], root / recordings[1]
        if cast_path.is_file() and recording.get("sha256") != digest(cast_path):
            errors.append(f"{plugin}: cast hash does not match metadata")
        if gif_path.is_file() and rendering.get("sha256") != digest(gif_path):
            errors.append(f"{plugin}: GIF hash does not match metadata")
        if cast_path.is_file() and rendering.get("source_sha256") != digest(cast_path):
            errors.append(f"{plugin}: GIF source hash does not match the cast")
        for value in (recording.get("sha256"), rendering.get("sha256")):
            if not isinstance(value, str) or not HEX_64.fullmatch(value):
                errors.append(f"{plugin}: recording hashes must be SHA-256")
                break
    index = root / INDEX
    if index.is_file():
        errors.extend(caption_errors(index.read_text(encoding="utf-8"), recorded))
    else:
        errors.append(f"{INDEX} is missing")
    return errors


def scenarios() -> dict[str, Callable[..., Any]]:
    sys.path.insert(0, str(ROOT / "scripts"))
    from record_plugin_demos import scenarios as load_scenarios

    return load_scenarios()


def main() -> None:
    workflows = scenarios()
    errors = validate(ROOT, workflows)
    if errors:
        raise SystemExit("Plugin example acceptance failed:\n- " + "\n- ".join(errors))
    print(f"Plugin example acceptance passed: {len(workflows)} HXE artifacts, READMEs, scenarios, and recording sets")


if __name__ == "__main__":
    main()
