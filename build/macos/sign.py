#!/usr/bin/env python3
"""Sign a CLI executable and notarize its unchanged bytes with Apple's tools."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import secrets
import shlex
import shutil
import signal
import subprocess
import tempfile


CERTIFICATE_SECRET_NAMES = (
    "APPLE_CERTIFICATE_BASE64", "APPLE_CERTIFICATE_PASSWORD", "APPLE_TEAM_ID",
    "APPLE_SIGNING_IDENTITY",
)
SECRET_NAMES = CERTIFICATE_SECRET_NAMES + ("APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER_ID")
TEMP_PREFIX = "hiewbie-signing-"
NOTARY_PROFILE = "hiewbie-notary"
PRIVATE_VALUES = []


def redact(text):
    for value in sorted(PRIVATE_VALUES, key=len, reverse=True):
        if value:
            text = text.replace(value, "[redacted]")
    return text


def credentials(*, test_only=False):
    names = CERTIFICATE_SECRET_NAMES if test_only else SECRET_NAMES
    missing = [name for name in names if not os.environ.get(name)]
    if missing:
        raise ValueError("Missing signing secrets: " + ", ".join(missing))
    values = {name: os.environ[name] for name in names}
    if not re.fullmatch(r"[A-Z0-9]{10}", values["APPLE_TEAM_ID"]):
        raise ValueError("APPLE_TEAM_ID must be a ten-character Apple team ID")
    identity = values["APPLE_SIGNING_IDENTITY"]
    if not (identity.startswith("Developer ID Application: ") or
            re.fullmatch(r"[0-9a-fA-F]{40}", identity)):
        raise ValueError("APPLE_SIGNING_IDENTITY must select a Developer ID Application identity")
    if not test_only:
        if not re.fullmatch(r"[A-Za-z0-9]+", values["APPLE_API_KEY_ID"]):
            raise ValueError("APPLE_API_KEY_ID has an invalid format")
        if not re.fullmatch(r"[0-9a-fA-F-]{36}", values["APPLE_API_ISSUER_ID"]):
            raise ValueError("APPLE_API_ISSUER_ID must be the team API key's issuer UUID")
        if "-----BEGIN PRIVATE KEY-----" not in values["APPLE_API_KEY"]:
            raise ValueError("APPLE_API_KEY must contain the downloaded .p8 file contents")
    return values


def command(args, *, check=True, timeout=120):
    # Never include the complete argv in an exception: security takes passwords
    # as command arguments. No shell is used and commands are never traced.
    environment = {name: value for name, value in os.environ.items() if name not in SECRET_NAMES}
    try:
        result = subprocess.run([str(arg) for arg in args], capture_output=True,
                                text=True, timeout=timeout, check=False, env=environment,
                                stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        raise RuntimeError(f"{args[0]} {args[1]} timed out") from None
    if check and result.returncode:
        detail = redact((result.stdout + result.stderr).strip())[-4000:]
        raise RuntimeError(f"{args[0]} {args[1]} failed (exit {result.returncode}): {detail}")
    return result


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def cleanup_directory(work):
    keychain = work / "signing.keychain-db"
    try:
        try:
            saved_list = work / "search-list.json"
            if saved_list.exists():
                original = json.loads(saved_list.read_text())
                if not isinstance(original, list) or not all(
                        isinstance(path, str) and Path(path).is_absolute() for path in original):
                    raise ValueError("Invalid saved keychain search list")
                command(["security", "list-keychains", "-d", "user", "-s", *original])
        finally:
            result = command(["security", "delete-keychain", keychain], check=False)
            # A missing keychain is normal when import failed before creation.
            if result.returncode and keychain.exists():
                raise RuntimeError("Could not remove the temporary signing keychain")
    finally:
        # The private files must disappear even if the security service hangs.
        shutil.rmtree(work)


def cleanup(root):
    for work in root.glob(TEMP_PREFIX + "*"):
        if work.is_dir() and not work.is_symlink():
            cleanup_directory(work)


def store_notary_credentials(work, keychain, values):
    # notarytool requires a regular key file; /dev/stdin and FIFOs fail on macOS.
    # Restrict the plaintext lifetime to this supported import into the encrypted
    # temporary keychain, and remove it before signing, upload, or waiting.
    key = work / "AuthKey.p8"
    try:
        descriptor = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "w") as key_file:
            key_file.write(values["APPLE_API_KEY"])
        command(["xcrun", "notarytool", "store-credentials", NOTARY_PROFILE,
                 "--key", key, "--key-id", values["APPLE_API_KEY_ID"],
                 "--issuer", values["APPLE_API_ISSUER_ID"], "--keychain", keychain])
    finally:
        key.unlink(missing_ok=True)


def sign(binary, reports, *, test_only=False):
    if platform.system() != "Darwin":
        raise ValueError("Apple signing must run on macOS")
    if binary.is_symlink() or not binary.is_file():
        raise ValueError("Signing input must be a regular executable")
    values = credentials(test_only=test_only)
    reports.mkdir(parents=True, exist_ok=True)
    # Reports stay outside the private directory so an always() artifact upload
    # can retain Apple's diagnostics without any signing credentials.
    root = Path(os.environ.get("RUNNER_TEMP", tempfile.gettempdir()))
    work = Path(tempfile.mkdtemp(prefix=TEMP_PREFIX, dir=root))
    keychain = work / "signing.keychain-db"
    password = secrets.token_urlsafe(32)
    PRIVATE_VALUES[:] = [*values.values(), password]
    try:
        certificate = work / "certificate.p12"
        encoded = "".join(values["APPLE_CERTIFICATE_BASE64"].split())
        certificate.write_bytes(base64.b64decode(encoded, validate=True))
        certificate.chmod(0o600)
        original = shlex.split(command(["security", "list-keychains", "-d", "user"]).stdout)
        # Persist before creating/changing keychains. The workflow's always()
        # cleanup can restore this list even after the signing process is killed.
        write_json(work / "search-list.json", original)
        command(["security", "create-keychain", "-p", password, keychain])
        command(["security", "list-keychains", "-d", "user", "-s", *original, keychain])
        command(["security", "set-keychain-settings", "-lut", "21600", keychain])
        command(["security", "unlock-keychain", "-p", password, keychain])
        command(["security", "import", certificate, "-k", keychain,
                 "-P", values["APPLE_CERTIFICATE_PASSWORD"],
                 "-T", "/usr/bin/codesign", "-T", "/usr/bin/security"])
        command(["security", "set-key-partition-list", "-S", "apple-tool:,apple:,codesign:",
                 "-s", "-k", password, keychain])
        if not test_only:
            store_notary_credentials(work, keychain, values)
        command(["codesign", "--force", "--options", "runtime", "--timestamp",
                 "--keychain", keychain, "--sign", values["APPLE_SIGNING_IDENTITY"], binary])
        command(["codesign", "--verify", "--strict", "--verbose=2", binary])
        details = command(["codesign", "--display", "--verbose=4", binary])
        signature = details.stdout + details.stderr
        (reports / "codesign.txt").write_text(signature)
        if f'TeamIdentifier={values["APPLE_TEAM_ID"]}\n' not in signature:
            raise RuntimeError("The signature belongs to a different Apple team")
        if "Authority=Developer ID Application:" not in signature:
            raise RuntimeError("The executable was not signed with Developer ID Application")
        if "runtime" not in signature or "Timestamp=" not in signature:
            raise RuntimeError("The signature lacks Hardened Runtime or a secure timestamp")
        before = digest(binary)
        if test_only:
            write_json(reports / "test-signing.json", {
                "schema_version": 1,
                "kind": "developer-id-signed-test",
                "sha256": before,
                "size": binary.stat().st_size,
                "team_id": values["APPLE_TEAM_ID"],
                "notarization_status": "NotRequested",
                "notarization_requested": False,
                "release_qualified": False,
                "hardened_runtime": True,
                "secure_timestamp": True,
                "stapled": False,
            })
            return
        archive = work / "notarization.zip"
        command(["ditto", "-c", "-k", "--keepParent", binary, archive])
        auth = ["--keychain-profile", NOTARY_PROFILE, "--keychain", keychain]
        result = command(["xcrun", "notarytool", "submit", archive, *auth,
                          "--output-format", "json"], check=False, timeout=10 * 60)
        (reports / "notary-submission.json").write_text(redact(result.stdout))
        (reports / "notary-submit-stderr.txt").write_text(redact(result.stderr))
        try:
            submission = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise RuntimeError("Apple returned no readable notarization result; see diagnostics") from error
        submission_id = submission.get("id", "")
        if result.returncode or not re.fullmatch(r"[0-9a-fA-F-]{36}", submission_id):
            raise RuntimeError("Notarization submission failed; see retained Apple diagnostics")
        # Save the ID before waiting. A slow first submission can be inspected
        # later with notarytool info/log instead of losing its reference.
        (reports / "submission-id.txt").write_text(submission_id + "\n")
        result = command(["xcrun", "notarytool", "wait", submission_id, *auth,
                          "--timeout", "60m", "--output-format", "json"],
                         check=False, timeout=61 * 60)
        (reports / "notary-result.json").write_text(redact(result.stdout))
        (reports / "notary-wait-stderr.txt").write_text(redact(result.stderr))
        command(["xcrun", "notarytool", "log", submission_id, *auth,
                 reports / "notary-log.json"], check=False)
        if result.returncode:
            # A timed-out wait returns exit 69, empty stdout, and JSON on stderr.
            # The upload remains at Apple; this is not an unreadable final result.
            detail = result.stderr.strip()
            try:
                diagnostic = json.loads(detail)
            except json.JSONDecodeError:
                pass
            else:
                if isinstance(diagnostic, dict) and isinstance(diagnostic.get("message"), str):
                    detail = diagnostic["message"]
            detail = redact(detail)[-4000:] or "see retained Apple diagnostics"
            raise RuntimeError(f"Notarization wait failed for submission {submission_id} "
                               f"(exit {result.returncode}): {detail}")
        try:
            completed = json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise RuntimeError("Apple returned no readable notarization result; see diagnostics") from error
        if completed.get("status") != "Accepted":
            raise RuntimeError("Notarization was not Accepted; see retained Apple diagnostics")
        if digest(binary) != before:
            raise RuntimeError("The executable changed after notarization submission")
        command(["codesign", "--verify", "--strict", "--verbose=2", binary])
        write_json(reports / "signing.json", {
            "schema_version": 1,
            "sha256": before,
            "size": binary.stat().st_size,
            "team_id": values["APPLE_TEAM_ID"],
            "notarization_id": submission_id,
            "notarization_status": "Accepted",
            "hardened_runtime": True,
            "secure_timestamp": True,
            "stapled": False,
            "stapling_note": "Apple does not support stapling a bare CLI or ZIP; Gatekeeper can look up the ticket online.",
        })
    finally:
        try:
            cleanup_directory(work)
        finally:
            PRIVATE_VALUES.clear()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    for operation in ("sign", "sign-test"):
        signer = sub.add_parser(operation)
        signer.add_argument("binary", type=Path)
        signer.add_argument("reports", type=Path)
    cleaner = sub.add_parser("cleanup")
    cleaner.add_argument("root", type=Path)
    args = parser.parse_args()
    if args.operation == "cleanup":
        cleanup(args.root)
    else:
        sign(args.binary.absolute(), args.reports.resolve(), test_only=args.operation == "sign-test")


if __name__ == "__main__":
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt("Signing was interrupted")

    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except (ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
        # A TimeoutExpired repr contains argv and could include credentials.
        print("Signing command timed out" if isinstance(error, subprocess.TimeoutExpired) else str(error))
        raise SystemExit(1) from None
