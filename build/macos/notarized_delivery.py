#!/usr/bin/env python3
"""Verify existing notarized code and package it without rebuilding or signing."""

import argparse
import copy
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import shlex
import subprocess
import tarfile
import tempfile
import time
import urllib.request

import candidate
from sign import digest, write_json

REPOSITORY = "stokaro/hiewbie"
SOURCE_RUN = 47514655460
SOURCE_COMMIT = "2365e28d66b1f787b231d2a6b4da2d2f1b0a8b9e"
NOTARY_RUN = 47511928266
NOTARY_COMMIT = "a7e6a88fc512cb6b8dbcfd119e8c4f84cedb853a"
TEAM = "G663WAP3L2"
CONFIG = Path(__file__).with_name("notarized_delivery_inputs.json")


def command(args, log, *, check=True, timeout=120):
    result = subprocess.run([str(x) for x in args], capture_output=True, text=True,
                            stdin=subprocess.DEVNULL, check=False, timeout=timeout)
    log.write_text(result.stdout + result.stderr)
    if check and result.returncode:
        raise RuntimeError(f"{args[0]} failed with {result.returncode}; see {log.name}")
    return result


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        raise ValueError("GitHub metadata unexpectedly redirected")


def github(resource):
    request = urllib.request.Request(
        f"https://api.github.com/repos/{REPOSITORY}/{resource}",
        headers={"Authorization": "Bearer " + os.environ["GITHUB_TOKEN"],
                 "Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"})
    with urllib.request.build_opener(NoRedirect).open(request, timeout=60) as response:
        body = response.read(2 * 1024 * 1024 + 1)
    if len(body) > 2 * 1024 * 1024:
        raise ValueError("Oversized GitHub metadata")
    return json.loads(body)


def check_run(run, run_id, commit, event, branch, conclusion):
    if (run["id"] != run_id or run["head_sha"] != commit or run["event"] != event or
            run["head_branch"] != branch or run["status"] != "completed" or
            run["conclusion"] != conclusion or
            run["head_repository"]["full_name"] != REPOSITORY or
            run["repository"]["full_name"] != REPOSITORY):
        raise ValueError("Unexpected artifact source workflow")


def provenance(target, out):
    config = json.loads(CONFIG.read_text())[target]
    source = github(f"actions/runs/{SOURCE_RUN}")
    check_run(source, SOURCE_RUN, SOURCE_COMMIT, "push",
              "ci/macos-signed-test-delivery-20261205", "success")
    notary = github(f"actions/runs/{NOTARY_RUN}")
    # The original packaging job failed after Accepted because of lipo argv.
    check_run(notary, NOTARY_RUN, NOTARY_COMMIT, "workflow_dispatch", "main", "failure")
    artifacts = []
    for kind, run_id, name in (
            ("source", SOURCE_RUN, f"hiewbie-signed-test-{target}"),
            ("notary", NOTARY_RUN, f"macos-diagnostics-{target}")):
        expected = config[kind + "_artifact"]
        artifact = github(f"actions/artifacts/{expected['id']}")
        if (artifact["id"] != expected["id"] or artifact["name"] != name or
                artifact["expired"] or artifact["digest"] != "sha256:" + expected["sha256"] or
                artifact["workflow_run"]["id"] != run_id):
            raise ValueError("Unexpected Actions artifact identity")
        artifacts.append(artifact)
    write_json(out / "provenance.json", {
        "source_run": SOURCE_RUN, "source_commit": SOURCE_COMMIT,
        "notary_run": NOTARY_RUN, "notary_source_commit": NOTARY_COMMIT,
        "artifacts": artifacts,
    })


def validate_manifest(files):
    metadata = json.loads(files["package.json"][0])
    if set(files) != set(metadata["files"]) | {"package.json"}:
        raise ValueError("Unrecorded package file")
    for name, record in metadata["files"].items():
        data, mode = files[name]
        if (hashlib.sha256(data).hexdigest() != record["sha256"] or
                len(data) != record["size"] or mode != record["mode"]):
            raise ValueError(f"Package file mismatch: {name}")
    return metadata


def load_inputs(target, source, notary, config):
    archives = list(source.glob("*.tar.gz"))
    if len(archives) != 1 or digest(archives[0]) != config["archive_sha256"]:
        raise ValueError("Input archive differs from reviewed bytes")
    archive = archives[0]
    if archive.with_name(archive.name + ".sha256").read_text() != f"{digest(archive)}  {archive.name}\n":
        raise ValueError("Input checksum sidecar differs")
    files = candidate.archive_files(archive)
    metadata = validate_manifest(files)
    signed = json.loads((source / "signing/test-signing.json").read_text())
    runtime = json.loads((source / f"runtime-{target}/runtime.json").read_text())
    build = json.loads((source / "source.json").read_text())
    binary, mode = files["hiewbie"]
    identity = {"target": target, "source_commit": SOURCE_COMMIT,
                "sha256": hashlib.sha256(binary).hexdigest(), "size": len(binary)}
    if (metadata["identity"] != identity or mode != 0o755 or
            build["commit"] != SOURCE_COMMIT or build["target"] != target or
            signed["sha256"] != identity["sha256"] or signed["size"] != identity["size"] or
            signed["team_id"] != TEAM or signed["notarization_status"] != "NotRequested" or
            signed["notarization_requested"] is not False or
            signed["hardened_runtime"] is not True or signed["secure_timestamp"] is not True or
            runtime["source_commit"] != SOURCE_COMMIT or runtime["target"] != target or
            runtime["sha256"] != identity["sha256"] or runtime["archive_sha256"] != digest(archive) or
            runtime["help_version_capabilities_pty"] != "passed"):
        raise ValueError("Signed test provenance or native evidence differs")
    apple = json.loads((notary / "signing/notary-log.json").read_text())
    if apple["jobId"] != config["submission_id"] or apple["status"] != "Accepted":
        raise ValueError("Apple submission was not Accepted")
    return files, metadata, signed, runtime, apple


def signature_identity(output, apple, arch, config):
    cdhash = re.search(r"^CDHash=([0-9a-f]{40})$", output, re.MULTILINE)
    if (not cdhash or cdhash[1] != config["cdhash"] or
            f"TeamIdentifier={TEAM}\n" not in output or
            "Authority=Developer ID Application: V-Media s.r.o." not in output or
            "runtime" not in output or "Timestamp=" not in output):
        raise ValueError("Unexpected Developer ID signature or CodeDirectory")
    if not any(row.get("arch") == arch and row.get("cdhash") == cdhash[1]
               and row.get("digestAlgorithm") == "SHA-256" for row in apple["ticketContents"]):
        raise ValueError("Apple Accepted ticket does not cover this code")
    return cdhash[1]


def terminal_launch(binary, out):
    # Open a local harness in Terminal; the downloaded executable itself remains
    # quarantined. No Finder double-click claim, overrides, or quarantine removal.
    status = out / "terminal-exit.txt"
    output = out / "terminal-version.log"
    harness = out / "verify.command"
    harness.write_text("#!/bin/bash\n" + shlex.quote(str(binary)) + " --version > " +
                       shlex.quote(str(output)) + " 2>&1\n" +
                       "hiewbie_exit=$?\nprintf '%s\\n' \"$hiewbie_exit\" > " +
                       shlex.quote(str(status)) + "\nexit \"$hiewbie_exit\"\n")
    harness.chmod(0o755)
    command(["open", "-a", "Terminal", harness], out / "terminal-open.log")
    deadline = time.monotonic() + 120
    while not status.exists() and time.monotonic() < deadline:
        time.sleep(0.25)
    if not status.exists() or status.read_text().strip() != "0":
        raise RuntimeError("Quarantined CLI did not successfully execute in Terminal")
    if "hiewbie 0.1.0" not in output.read_text():
        raise ValueError("Unexpected CLI version output")
    return output.read_text().strip()


def native_checks(target, binary, out, apple, config):
    candidate.require_native(target)
    arch = "arm64" if target == "aarch64-apple-darwin" else "x86_64"
    command(["codesign", "--verify", "--strict", "--verbose=4", binary], out / "codesign.log")
    details = command(["codesign", "--display", "--verbose=4", binary], out / "identity.log")
    cdhash = signature_identity(details.stdout + details.stderr, apple, arch, config)
    command(["lipo", binary, "-verify_arch", arch], out / "architecture.log")
    policy = command(["spctl", "--status"], out / "policy-status.log")
    if "assessments enabled" not in (policy.stdout + policy.stderr).lower():
        raise RuntimeError("Runner does not have standard Gatekeeper assessments enabled")
    command(["xcrun", "swift", Path(__file__).with_name("quarantine_download.swift"), binary],
            out / "quarantine-api.log")
    before = command(["/usr/bin/xattr", "-p", "com.apple.quarantine", binary],
                     out / "quarantine-before.log").stdout.strip()
    if not before:
        raise ValueError("The download quarantine attribute is absent")
    # This first execution precedes any check-notarization / spctl assessment.
    version = terminal_launch(binary, out)
    after = command(["/usr/bin/xattr", "-p", "com.apple.quarantine", binary],
                    out / "quarantine-after.log").stdout.strip()
    if not after:
        raise ValueError("The download quarantine attribute disappeared")
    command(["codesign", "--verify", "--strict", "--verbose=4", "-R=notarized",
             "--check-notarization", binary], out / "notarization-requirement.log")
    assessment = command(["spctl", "--assess", "--type", "execute", "--verbose=4", binary],
                         out / "spctl-cli-diagnostic.log", check=False)
    return {
        "schema_version": 1, "target": target, "macos_version": platform.mac_ver()[0],
        "team_id": TEAM, "sha256": digest(binary), "cdhash": cdhash,
        "notarization_status": "Accepted", "submission_id": config["submission_id"],
        "existing_accepted_ticket_reused": True, "new_notarization_submission": False,
        "gatekeeper_assessments_enabled": True, "quarantined_terminal_launch_passed": True,
        "quarantine_source": "Foundation URLResourceValues.quarantineProperties download API",
        "quarantine_before": before, "quarantine_after": after, "version_output": version,
        "codesign_notarized_requirement_passed": True,
        "spctl_cli_diagnostic": {"exit_code": assessment.returncode,
                                  "output": assessment.stdout + assessment.stderr},
        "stapled": False, "online_ticket_lookup": True,
        "finder_double_click_tested": False, "minimum_runtime_tested": False,
        "release_qualified": False,
    }


def make_archive(files, metadata, signed, runtime, apple, native, archive):
    files = copy.deepcopy(files)
    metadata = copy.deepcopy(metadata)
    original_binary = files["hiewbie"][0]
    metadata["build_inputs"].update({
        "notarization": "Accepted", "purpose": "manual notarized macOS test",
        "signing": f"Developer ID team {TEAM}; Accepted ticket {apple['jobId']}",
        "notarization_ticket_cdhash": native["cdhash"], "notarization_reused_ticket": "true",
        "notarization_source_commit": NOTARY_COMMIT, "release_qualified": "false",
    })
    for name, value in (("APPLE-NOTARY-LOG.json", apple), ("NATIVE-VERIFICATION.json", native),
                        ("ORIGINAL-SIGNED-TEST.json", signed), ("ORIGINAL-NATIVE-TEST.json", runtime)):
        files[name] = ((json.dumps(value, indent=2) + "\n").encode(), 0o644)
    files["README.txt"] = (files["README.txt"][0] + (
        "\nDeveloper ID signature and existing Apple Accepted ticket verified.\n"
        "The ticket covers this executable's CodeDirectory hash. No new submission was made.\n"
        "Run this command-line tool from Terminal. The first ticket lookup requires internet access.\n"
        "Bare command-line tools cannot have a stapled ticket. Finder double-click was not tested.\n"
        "This native test does not qualify the full release matrix or the minimum macOS baseline.\n"
    ).encode(), 0o644)
    metadata["files"] = {name: {"sha256": hashlib.sha256(data).hexdigest(), "size": len(data), "mode": mode}
                         for name, (data, mode) in files.items() if name != "package.json"}
    files["package.json"] = ((json.dumps(metadata, indent=2) + "\n").encode(), 0o644)
    stem = archive.name.removesuffix(".tar.gz")
    with archive.open("xb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", filename="", mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode="w") as tar:
            for name, (data, mode) in sorted(files.items()):
                member = tarfile.TarInfo(f"{stem}/{name}")
                member.size, member.mode, member.mtime = len(data), mode, 0
                tar.addfile(member, io.BytesIO(data))
    check = candidate.archive_files(archive)
    validate_manifest(check)
    if check["hiewbie"][0] != original_binary:
        raise ValueError("Repackaging changed the signed executable")
    candidate.checksum(archive)
    return check


def verify(target, source, notary, out):
    config = json.loads(CONFIG.read_text())[target]
    files, metadata, signed, runtime, apple = load_inputs(target, source, notary, config)
    reports = out / "verification"
    reports.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="hiewbie-notarized-") as temporary:
        binary = Path(temporary) / "hiewbie"
        binary.write_bytes(files["hiewbie"][0])
        binary.chmod(0o755)
        native = native_checks(target, binary, reports, apple, config)
        if digest(binary) != signed["sha256"]:
            raise ValueError("Native verification changed the signed executable")
        archive = out / f"hiewbie-0.1.0-notarized-{target}.tar.gz"
        final = make_archive(files, metadata, signed, runtime, apple, native, archive)
        extracted = Path(temporary) / "final-hiewbie"
        extracted.write_bytes(final["hiewbie"][0])
        extracted.chmod(0o755)
        command(["codesign", "--verify", "--strict", "--verbose=4", "-R=notarized",
                 "--check-notarization", extracted], reports / "final-archive-notarization.log")
    native["archive"] = archive.name
    native["archive_sha256"] = digest(archive)
    native["original_archive_sha256"] = config["archive_sha256"]
    native["native_runtime_source_run"] = SOURCE_RUN
    native["source_commit"] = SOURCE_COMMIT
    write_json(out / "VERIFICATION.json", native)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["provenance", "verify"])
    parser.add_argument("--target", choices=["aarch64-apple-darwin", "x86_64-apple-darwin"], required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--notary", type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if args.operation == "provenance":
        provenance(args.target, out)
    else:
        verify(args.target, args.source.resolve(), args.notary.resolve(), out)


if __name__ == "__main__":
    main()
