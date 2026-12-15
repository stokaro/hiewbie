#!/usr/bin/env python3
"""Validate the sanitized HIEW 8.63 settings inventory.

With ``--ini`` this also checks the key-name set of a private configuration.
It never prints or retains values, paths, file hashes, or configuration text.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "docs/evidence/hiew-8.63-settings-inventory.json"
RUST = ROOT / "crates/hiewbie/src/hiew_ini.rs"
MAX_BYTES = 64 * 1024
DISPOSITIONS = {"exact", "additive-equivalent", "intentional-difference"}


def inventory_names(document: dict) -> dict[str, str]:
    dispositions = document.get("dispositions")
    if not isinstance(dispositions, dict) or set(dispositions) != DISPOSITIONS:
        raise ValueError("inventory must contain the three setting dispositions")
    names: dict[str, str] = {}
    for disposition, group in dispositions.items():
        if disposition != "exact" and not group.get("decision"):
            raise ValueError(f"{disposition} settings require an explicit decision")
        for name in group.get("keys", []):
            folded = name.casefold()
            if folded in names:
                raise ValueError(f"setting {name} is classified more than once")
            names[folded] = disposition
    if len(names) != document.get("key_count"):
        raise ValueError("key_count does not match the classified key names")
    return names


def rust_names(source: str, const_name: str) -> set[str]:
    match = re.search(
        rf"const\s+{re.escape(const_name)}\s*:[^=]+?=\s*&\[(.*?)\n\s*\];",
        source,
        flags=re.DOTALL,
    )
    if not match:
        raise ValueError(f"cannot find Rust constant {const_name}")
    return {name.casefold() for name in re.findall(r'"([A-Za-z][A-Za-z0-9]+)"', match.group(1))}


def private_ini_names(path: Path) -> set[str]:
    data = path.read_bytes()
    if len(data) > MAX_BYTES:
        raise ValueError(f"private INI exceeds the {MAX_BYTES}-byte limit")
    text = data.decode("latin-1")
    lines = text.lstrip("\ufeff").splitlines()
    if not lines or not re.fullmatch(r"\s*\[HiewIni\s+5\.03\]\s*", lines[0], re.IGNORECASE):
        raise ValueError("private INI does not start with [HiewIni 5.03]")
    names = set()
    for line in lines[1:]:
        entry = line.split(";", 1)[0].strip()
        if not entry:
            continue
        if "=" not in entry:
            raise ValueError("private INI has a setting without an equals sign")
        name = entry.split("=", 1)[0].strip()
        if not re.fullmatch(r"[A-Za-z][A-Za-z0-9]+", name):
            raise ValueError("private INI has an invalid setting name")
        folded = name.casefold()
        if folded in names:
            raise ValueError(f"private INI repeats setting {name}")
        names.add(folded)
    return names


def check(ini: Path | None = None) -> str:
    document = json.loads(INVENTORY.read_text(encoding="utf-8"))
    classified = inventory_names(document)
    source = RUST.read_text(encoding="utf-8")
    for disposition, constant in [
        ("additive-equivalent", "ADDITIVE_EQUIVALENTS"),
        ("intentional-difference", "INTENTIONAL_DIFFERENCES"),
    ]:
        implemented = rust_names(source, constant)
        expected = {
            name for name, actual in classified.items() if actual == disposition
        }
        if implemented != expected:
            raise ValueError(
                f"Rust {disposition} keys differ from the inventory"
            )
    if ini is not None:
        observed = private_ini_names(ini)
        expected = set(classified)
        if observed != expected:
            missing = sorted(expected - observed)
            extra = sorted(observed - expected)
            raise ValueError(
                f"private key-name set differs: missing={missing}, extra={extra}"
            )
    suffix = " and matches the supplied private key-name set" if ini is not None else ""
    return f"PASS: {len(classified)} HIEW 8.63 setting names classified{suffix}"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--ini", type=Path, help="private owner configuration; values are never output")
    arguments = parser.parse_args()
    try:
        print(check(arguments.ini))
    except (OSError, ValueError, json.JSONDecodeError) as error:
        raise SystemExit(f"settings inventory: {error}") from error


if __name__ == "__main__":
    main()
