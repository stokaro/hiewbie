"""Match the saved release report to the measured HIEW requirement replay."""

from collections import Counter
import hashlib
import json
from pathlib import Path
import re

from replay_scenarios import REPO


def check_saved_result(
    page: str, measured: str, output: str, manifest: dict, *,
    lockfile: str | None, candidate_report: Path | None,
) -> None:
    """Check the complete recorded output. Only xtask verifies the archives."""
    rows = page.splitlines()
    digest = hashlib.sha256(output.encode("utf-8")).hexdigest()
    if [row for row in rows if row.startswith("| [Verifier output]")] != [
        f"| [Verifier output](main-candidate.json) SHA-256 | `{digest}` |"
    ]:
        raise SystemExit("Package evidence must preserve the complete verifier output.")
    if lockfile is not None:
        lock = hashlib.sha256(lockfile.encode("utf-8")).hexdigest()
        if [row for row in rows if row.startswith("| [Cargo.lock]")] != [
            f"| [Cargo.lock]({REPO}blob/{measured}/Cargo.lock) SHA-256 | `{lock}` |"
        ]:
            raise SystemExit("Package evidence must identify the measured Cargo.lock.")
    record = json.loads(output)
    if not isinstance(record, dict):
        raise SystemExit("Expected a candidate verifier report.")
    version = record.get("version")
    if (record.get("commit") != measured or not isinstance(version, str) or not version
            or re.findall(r"^\| Source commit \| `([^`\n]+)` \|$", page, re.M) != [measured]
            or re.findall(r"^\| Version \| `([^`\n]+)` \|$", page, re.M) != [version]
            or not re.search(rf"\]\({re.escape(REPO)}actions/runs/[1-9]\d*\)", page)):
        raise SystemExit("Package evidence must identify the measured commit, version, run and verifier output.")

    check_candidate_archives(page, manifest, version, record.get("assets"))
    if candidate_report is not None:
        if json.loads(candidate_report.read_text(encoding="utf-8")) != record:
            raise SystemExit("The supplied verifier output differs from the measured candidate.")


def version(value: object) -> tuple[int, ...]:
    if not isinstance(value, str) or not re.fullmatch(r"[0-9]{1,10}(?:\.[0-9]{1,10})*", value):
        return ()
    parts = tuple(int(part) for part in value.split("."))
    return parts if all(part <= 0xFFFFFFFF for part in parts) else ()


def matches_minimum(spec: dict, component: str, observed: object) -> bool:
    """Follow tests_selected_minimum in xtask. A macOS release includes its updates."""
    floor = version(spec.get("minimum_versions", {}).get(component))
    actual = version(observed)
    if not floor or not actual:
        return False
    if spec["system"] == "macos" and component == "os" and floor[0] >= 11:
        padded = actual + (0,) * (len(floor) - len(actual))
        return actual[0] == floor[0] and padded >= floor
    return actual[:len(floor)] == floor


def meets_class(run: dict, minimum: str) -> bool:
    classes = ("native", "virtual-machine", "emulated")
    return minimum in classes and run.get("class") in classes[:classes.index(minimum) + 1]


def check_native_result(name: str, spec: dict, verified: dict) -> None:
    runtime = verified.get("runtime")
    if (not isinstance(runtime, dict) or runtime.get("minimum_runtime_tested") is not True
            or not meets_class(runtime, spec["minimum_class"]) or not isinstance(runtime.get("versions"), dict)
            or not all(matches_minimum(spec, component, runtime["versions"].get(component))
                       for component in spec["minimum_versions"])):
        raise SystemExit(f"Missing minimum-runtime verification for {name}.")
    if hardware := spec.get("hardware_replay"):
        # The second ARM64 Linux run qualifies the CPU with the selected OS
        # and libc. Its hosted kernel is allowed to be newer.
        run = verified.get("hardware_replay")
        if (not isinstance(run, dict) or run.get("runner") != hardware["runner"]
                or not meets_class(run, hardware["minimum_class"]) or not isinstance(run.get("versions"), dict)
                or not all(matches_minimum(spec, component, run["versions"].get(component))
                           for component in hardware["versions"])):
            raise SystemExit(f"Missing hardware replay for {name}.")
    if spec["system"] == "windows":
        run = verified.get("windows_archive")
        if (not isinstance(run, dict) or run.get("passed") is not True
                or run.get("helper_edit") != "passed" or run.get("host_inspection") != "passed"
                or type(run.get("os_build")) is not int or str(run["os_build"]) != spec["minimum_versions"]["build"]
                or type(run.get("scenarios")) is not int or run["scenarios"] <= 0):
            raise SystemExit(f"Missing Windows ZIP replay for {name}.")


def check_recorded_target(name: str, target: dict, verified: dict, *, runtimes: dict | None = None) -> None:
    """Keep the saved target or both universal runs attached to the right archive."""
    if verified["kind"] == "universal":
        inputs = verified.get("inputs")
        runs = verified.get("minimum_runtimes")
        required = Counter(target["inputs"])
        if (not isinstance(inputs, list) or not all(isinstance(item, str) for item in inputs)
                or Counter(inputs) != required or not isinstance(runs, list)
                or not all(isinstance(run, dict) and isinstance(run.get("target"), str)
                           and runtimes and run["target"] in runtimes
                           and matches_minimum(runtimes[run["target"]], "os", run.get("macos_version"))
                           for run in runs)
                or Counter(run["target"] for run in runs) != required):
            raise SystemExit(f"Universal evidence for {name} must cover each input once.")
        return
    if verified.get("target") != target["triple"]:
        raise SystemExit(f"Wrong target in the verification result for {name}.")
    if verified["kind"] == "browser":
        browsers = verified.get("browsers")
        # verify-release emits the current browser first, then the pinned floor.
        minimum = target["runtime"]["minimum_versions"]["chrome"]
        if (not isinstance(browsers, list) or len(browsers) != 2
                or not all(isinstance(row, dict) and row.get("family") == "Google Chrome"
                           and len(version(row.get("version"))) == 4
                           for row in browsers)
                or browsers[1]["version"] != minimum or version(browsers[0]["version"]) <= version(minimum)):
            raise SystemExit(f"Missing current or minimum browser evidence for {name}.")
    if verified["kind"] == "native":
        check_native_result(name, target["runtime"], verified)


def check_candidate_archives(page: str, manifest: dict, version: str, assets: object) -> None:
    """Compare every required package with the verifier and the printed SHA256SUMS."""
    expected = {}
    runtimes = {row["triple"]: row["runtime"] for row in manifest["targets"]}
    for group in ("targets", "supplemental_artifacts"):
        for item in manifest[group]:
            if not item["required"]:
                continue
            name = item["artifact_template"].replace("{version}", version)
            if name in expected:
                raise SystemExit(f"Duplicate required archive {name}.")
            if group == "supplemental_artifacts":
                kind = "universal"
            else:
                kind = "browser" if item["runtime"]["system"] == "browser" else "native"
            expected[name] = (kind, item)

    blocks = re.findall(r"^```text\n(.*?)^```$", page, re.M | re.S)
    if len(blocks) != 1 or not expected or not isinstance(assets, list):
        raise SystemExit("Expected a checksum list and a set of verified archives.")
    checksums = {}
    for line in blocks[0].splitlines():
        match = re.fullmatch(r"([0-9a-f]{64})  ([^/\s]+)", line)
        if not match or match[2] in checksums:
            raise SystemExit(f"Invalid or duplicate candidate checksum: {line}")
        checksums[match[2]] = match[1]
    if checksums.keys() != expected.keys() or len(assets) != len(expected):
        raise SystemExit("Package inventory differs from the required archives.")
    for asset in assets:
        name = asset.get("name") if isinstance(asset, dict) else None
        if (not isinstance(name, str) or name not in checksums
                or asset.get("sha256") != checksums[name]
                or not isinstance(asset.get("verified"), dict)
                or asset["verified"].get("kind") != expected[name][0]):
            raise SystemExit(f"Missing, duplicate or mismatched verification result for {name}.")
        check_recorded_target(name, expected[name][1], asset["verified"], runtimes=runtimes)
        del checksums[name]
