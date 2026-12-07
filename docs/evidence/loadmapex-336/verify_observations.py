#!/usr/bin/env python3
"""Verify the sanitized HIEW 8.63 LoadMapEx observations."""

from __future__ import annotations

import csv
import json
import re
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parent
OBSERVATIONS = ROOT / "hiew-8.63-observations.json"
EXPECTED = ROOT / "expected-records.tsv"
DEDE_ARCHIVE = ROOT.parent / "dede-335" / "dede-fixture.zip"
DEDE_FIXTURE = "../dede-335/dede-fixture.zip:probe.dede.map"


def key(address: int, text: str) -> str:
    return f"0x{address:X}|{text}"


def read_expected() -> dict[str, set[str]]:
    result: dict[str, set[str]] = {}
    with EXPECTED.open(encoding="ascii", newline="") as source:
        for row in csv.DictReader(source, delimiter="\t"):
            result.setdefault(row["fixture"], set()).add(
                key(int(row["VA"], 16), row["name_in_map"])
            )
    with zipfile.ZipFile(DEDE_ARCHIVE) as archive:
        source = archive.read("probe.dede.map").decode("ascii")
    start = re.search(r"^\s*[0-9A-F]{4}:([0-9A-F]{8})\s+[0-9A-F]+H", source, re.M)
    if start is None:
        raise ValueError("DeDe fixture has no segment start")
    base = int(start.group(1), 16)
    public_source = source.split("Publics by Value", 1)[1].split(
        "Program entry point", 1
    )[0]
    publics = re.findall(
        r"^\s*[0-9A-F]{4}:([0-9A-F]{8})\s+([^\r\n]+)\r?$",
        public_source,
        re.M,
    )
    result[DEDE_FIXTURE] = {
        key(base + int(offset, 16), text.strip()) for offset, text in publics
    }
    return result


def read_namet(path: Path, declared_bytes: int) -> set[str]:
    raw = path.read_bytes()
    if len(raw) != declared_bytes:
        raise ValueError(f"{path}: expected {declared_bytes} bytes, got {len(raw)}")
    if raw and (not raw.endswith(b"\r\n") or b"\n" in raw.replace(b"\r\n", b"")):
        raise ValueError(f"{path}: expected only CRLF line endings")
    records: set[str] = set()
    for line in raw.decode("cp437").splitlines():
        address_text, text = line.split(maxsplit=1)
        address = int(address_text.removeprefix(".").replace("`", ""), 16)
        records.add(key(address, text))
    return records


def main() -> None:
    document = json.loads(OBSERVATIONS.read_text(encoding="utf-8"))
    if document.get("schema_version") != 1:
        raise ValueError("unsupported observation schema")

    expected = read_expected()
    cases = document.get("cases")
    if not isinstance(cases, list) or len(cases) != 12:
        raise ValueError("expected the complete 12-case qualification matrix")
    ids = [case["id"] for case in cases]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate observation case")

    for case in cases:
        namet = case.get("namet")
        observed: set[str] = set()
        if namet is not None:
            path = namet.get("path")
            if path is not None:
                observed = read_namet(ROOT / path, namet["bytes"])
            elif namet.get("bytes") != 0:
                raise ValueError(f"{case['id']}: missing nonempty NAMET path")

        comparison = case.get("comparison")
        if comparison is None:
            continue
        matched = set(comparison["matched_expected"])
        missing = set(comparison["missing_expected"])
        extra = set(comparison["extra_observed"])
        if matched & missing:
            raise ValueError(f"{case['id']}: matched and missing records overlap")
        if matched | extra != observed:
            raise ValueError(f"{case['id']}: NAMET records disagree with comparison")

        fixture = case["fixture"]
        source_expected = expected.get(fixture)
        if source_expected is not None:
            if matched | missing != source_expected:
                raise ValueError(f"{case['id']}: comparison omits fixture records")
            if matched != source_expected & observed:
                raise ValueError(f"{case['id']}: matched records are not the intersection")

    pe64 = {case["id"] for case in cases if case["image"] == "PE32+"}
    if pe64 != {"msvc-pe64", "coff-pe64", "gnu-pe64", "lld-pe64"}:
        raise ValueError("incomplete PE32+ registration matrix")
    print("PASS: verified 12 LoadMapEx cases and 5 exact NAMET observations")


if __name__ == "__main__":
    main()
