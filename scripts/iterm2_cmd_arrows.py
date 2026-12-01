#!/usr/bin/env python3
"""Install the foreground-only hiewbie key profile for iTerm2 on macOS."""

import json
import os
import plistlib
import subprocess
import sys
from pathlib import Path


def main() -> None:
    if sys.platform != "darwin":
        sys.exit("This profile requires iTerm2 on macOS.")

    preferences = plistlib.loads(
        subprocess.check_output(["defaults", "export", "com.googlecode.iterm2", "-"])
    )
    profiles = preferences.get("New Bookmarks", [])
    current_name = os.environ.get("ITERM_PROFILE")
    default_guid = preferences.get("Default Bookmark Guid")
    parent = next((profile for profile in profiles if profile["Name"] == current_name), None)
    if parent is None:
        parent = next((profile for profile in profiles if profile["Guid"] == default_guid), None)
    if parent is None:
        sys.exit("Open iTerm2 and save a default profile before installing the hiewbie profile.")

    bindings = dict(parent.get("Keyboard Map", {}))
    bindings.update({
        "0xf700-0x100000": {"Action": 10, "Text": "[1;9A"},
        "0xf701-0x100000": {"Action": 10, "Text": "[1;9B"},
    })
    profile = {
        "Name": "hiewbie Cmd arrows",
        "Guid": "73BD3D70-9CC9-469A-908D-304523FEDF76",
        "Dynamic Profile Parent GUID": parent["Guid"],
        "Bound Hosts": ["&hiewbie"],
        "Keyboard Map": bindings,
    }
    destination = (
        Path.home()
        / "Library/Application Support/iTerm2/DynamicProfiles/hiewbie-command-arrows.json"
    )
    contents = json.dumps({"Profiles": [profile]}, indent=2) + "\n"
    destination.parent.mkdir(parents=True, exist_ok=True)
    try:
        with destination.open("x", encoding="utf-8") as file:
            file.write(contents)
    except FileExistsError:
        if destination.read_text(encoding="utf-8") != contents:
            sys.exit("The hiewbie dynamic profile already exists with different settings.")
    print("Installed the hiewbie Cmd arrows profile for iTerm2.")


if __name__ == "__main__":
    main()
