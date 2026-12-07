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
ORIGINAL_DEDE = ROOT.parent / "dede-335" / "original-3.50.02-antloupe.map"
ORIGINAL_DEDE_FIXTURE = "../dede-335/original-3.50.02-antloupe.map"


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


def read_original_dede() -> tuple[set[str], dict[str, int]]:
    raw = ORIGINAL_DEDE.read_bytes()
    if not raw.endswith(b"\r\n") or b"\n" in raw.replace(b"\r\n", b""):
        raise ValueError(f"{ORIGINAL_DEDE}: expected only CRLF line endings")
    source = raw.decode("ascii")
    segment = re.search(
        r"^\s*[0-9A-F]{4}:([0-9A-F]{8})\s+[0-9A-F]+H\s+CODE\s+CODE$",
        source,
        re.M,
    )
    if segment is None:
        raise ValueError("original DeDe fixture has no CODE segment")
    base = int(segment.group(1), 16)
    records: set[str] = set()
    markers = {"<-": 0, "->": 0, "*": 0}
    for offset, text in re.findall(
        r"^\s*[0-9A-F]{4}:([0-9A-F]{8})\s+((?:<-|->|\*)[^\r\n]+)\r?$",
        source,
        re.M,
    ):
        records.add(key(base + int(offset, 16), text))
        marker = next(prefix for prefix in markers if text.startswith(prefix))
        markers[marker] += 1
    return records, markers


def main() -> None:
    document = json.loads(OBSERVATIONS.read_text(encoding="utf-8"))
    if document.get("schema_version") != 1:
        raise ValueError("unsupported observation schema")

    expected = read_expected()
    cases = document.get("cases")
    if not isinstance(cases, list) or len(cases) != 13:
        raise ValueError("expected the complete 13-case qualification matrix")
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

        population = case.get("population_comparison")
        if population is not None:
            if fixture != ORIGINAL_DEDE_FIXTURE:
                raise ValueError(f"{case['id']}: unexpected populated DeDe fixture")
            source_records, source_markers = read_original_dede()
            matched_records = source_records & observed
            extra_records = observed - source_records
            if (
                len(source_records) != population["source_records"]
                or len(matched_records) != population["retained_records"]
                or len(source_records - observed) != population["dropped_records"]
                or len(extra_records) != population["extra_records"]
            ):
                raise ValueError(f"{case['id']}: populated record counts disagree")
            for marker, counts in population["by_marker"].items():
                retained = sum(
                    record.split("|", 1)[1].startswith(marker)
                    for record in matched_records
                )
                if (
                    source_markers[marker] != counts["source"]
                    or retained != counts["retained"]
                    or source_markers[marker] - retained != counts["dropped"]
                ):
                    raise ValueError(f"{case['id']}: {marker} counts disagree")

            collision = population["same_address_case"]
            address = int(collision["address"], 16)
            source_at_address = {
                record.split("|", 1)[1]
                for record in source_records
                if record.startswith(f"0x{address:X}|")
            }
            observed_at_address = {
                record.split("|", 1)[1]
                for record in observed
                if record.startswith(f"0x{address:X}|")
            }
            if source_at_address != set(collision["source"]):
                raise ValueError(f"{case['id']}: source collision rows disagree")
            if observed_at_address != set(collision["retained"]):
                raise ValueError(f"{case['id']}: retained collision rows disagree")

    pe64 = {case["id"] for case in cases if case["image"] == "PE32+"}
    if pe64 != {"msvc-pe64", "coff-pe64", "gnu-pe64", "lld-pe64"}:
        raise ValueError("incomplete PE32+ registration matrix")
    print("PASS: verified 13 LoadMapEx cases and 6 exact NAMET observations")


if __name__ == "__main__":
    main()
