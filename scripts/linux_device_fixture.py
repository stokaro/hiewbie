#!/usr/bin/env python3
"""Run the Linux device adapter test on a generated loop device in a disposable guest."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile


SCENARIO = "device::linux::tests::disposable_linux_loop_reopen_preserves_unedited_bytes"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test-binary", type=Path, required=True)
    args = parser.parse_args()
    test_binary = args.test_binary.resolve(strict=True)
    test_args = [str(test_binary), "--ignored", "--exact", SCENARIO]
    tests = subprocess.check_output([*test_args, "--list"], text=True).splitlines()
    if f"{SCENARIO}: test" not in tests:
        parser.error("the device fixture scenario is missing from this test binary")

    # Keep compilation outside the privileged invocation. Every attachment
    # made here is an unmounted, private file created for this invocation.
    with tempfile.TemporaryDirectory(prefix="hiewbie-device-") as directory:
        image = Path(directory, "fixture.img")
        image.write_bytes(b"\x11" * (2 * 1024 * 1024))
        selection = subprocess.check_output(
            ["losetup", "--find", "--show", "--nooverlap", "--", str(image)],
            text=True,
        ).strip()
        try:
            env = os.environ.copy()
            env["HIEWBIE_LOOP_FIXTURE"] = str(image)
            env["HIEWBIE_LOOP_SELECTION"] = selection
            subprocess.run(test_args, check=True, env=env)
        finally:
            subprocess.run(["losetup", "--detach", "--", selection], check=True)


if __name__ == "__main__":
    main()
