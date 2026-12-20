"""Replay the shared P0 inputs in one terminal window or transport (UX-FRM-08)."""

from pathlib import Path
import json
import subprocess
import sys
import tempfile
import termios
import time

from p0_replay import materialize


def launches(cases):
    for case in cases:
        if case.get("check_read_only"):
            yield case, "read-only"
        yield case, "run"
        if case.get("reopen"):
            yield case, "reopen"


def supervise(binary: Path, root: Path) -> None:
    """Keep the same terminal for every editor. Never send input from this process."""
    data = root / "p0"
    cases = json.loads((data / "cases.json").read_text(encoding="utf-8"))
    before = termios.tcgetattr(sys.stdin)
    for index, (case, stage) in enumerate(launches(cases)):
        name = case["name"]
        args = [binary, "--kbd-flush", "off", "--state", f"./{index}.state", "--mode", "hex"]
        if stage == "read-only":
            args.append("--read-only")
        elif stage == "run" and "commands" in case:
            args.extend(["--macro", f"{name}.json"])
        subprocess.run([*args, "--", f"{name}.bin"], check=True, cwd=data, timeout=60)
        if termios.tcgetattr(sys.stdin) != before:
            raise RuntimeError(f"{name} {stage} changed the terminal discipline")
        print(f"P0 restored {index:02}", flush=True)
        # Wait for the driver to observe the returned screen and the final bytes
        # before the next editor takes ownership. This never types into a shell.
        deadline = time.monotonic() + 30
        while not (root / f"next-{index}").is_file():
            if (root / "release").is_file() or time.monotonic() > deadline:
                raise RuntimeError(f"Driver stopped after {name} {stage}")
            time.sleep(0.03)


def expect(window, *markers, address=None, editing=False, absent=()):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        text = window.screen()
        title = text.partition("\n")[0]
        if (all(s in text for s in markers) and not any(s in text for s in absent)
                and (address is None or address in title and ("EDITMODE" in title) == editing)):
            return
        time.sleep(0.05)
    raise RuntimeError(f"Missing P0 state {markers} at {address} editing={editing}")


def search(window, case):
    for index, offset in enumerate(case["hits"]):
        if not index:
            window.key("f7")
            expect(window, "Hex:")
            window.key(*bytes(case["pattern"]).hex(), "enter")
        else:
            if "goto_before_repeat" in case:
                target = case["goto_before_repeat"]
                window.key("f5", *f"{target:x}", "enter")
                expect(window, address=f"{target:08X}")
            window.key("shift+f7")
        expect(window, address=f"{offset:08X}", absent=("Hex:",))


def verify_file(source, expected, stamp):
    if source.read_bytes() != expected or stamp is not None and source.stat().st_mtime_ns != stamp:
        raise RuntimeError(f"Unexpected P0 contents or modification time for {source.name}")


def exercise(window, index, root, case, stage, original, stamp):
    name = case["name"]
    data = root / "p0"
    source = data / f"{name}.bin"
    expected = (data / f"{name}.out").read_bytes()
    if stage == "reopen":
        verify_file(source, expected, stamp)
        expect(window, "FRO", expected[:4].hex(" ").upper(), absent=("EDITMODE",))
    elif stage == "read-only":
        expect(window, "FRO", address="00000000")
        window.key("f3")
        expect(window, "FRO", "the document is open read-only", address="00000000")
        expected = original
    elif "pattern" in case:
        expect(window, "FRO", address="00000000")
        search(window, case)
    else:
        expect(window, f"Replayed {case['commands']} commands", address=case["title"], editing=case["save"])
        if case["check_read_only"]:
            expect(window, "FWO EDITMODE")
            window.key("f1")
            expect(window, "[HexEdit]")
            window.key("escape")
            expect(window, address=case["title"], editing=True, absent=("[HexEdit]",))
    verify_file(source, original, stamp)
    if stage == "run" and case.get("save"):
        window.key("f9")
        expect(window, "FUO", "Quit", absent=("EDITMODE",))
        stamp = None
        verify_file(source, expected, stamp)
    window.key("f10")
    expect(window, f"P0 restored {index:02}")
    verify_file(source, expected, stamp)
    final = expected, source.stat().st_mtime_ns
    (root / f"next-{index}").touch()
    return final


def replay(binary, open_window, *, parent=Path("/tmp")):
    with tempfile.TemporaryDirectory(prefix="hp0-", dir=parent) as directory:
        root = Path(directory)
        cases = materialize(root / "p0")
        # Capture the originals before starting the first process. A write
        # during startup must not become the expected state for that test.
        files = {path.stem: (path.read_bytes(), path.stat().st_mtime_ns)
                 for path in (root / "p0").glob("*.bin")}
        window = open_window(root, [sys.executable, str(Path(__file__).resolve()), str(binary.resolve()), str(root)])
        try:
            completed = []
            for index, (case, stage) in enumerate(launches(cases)):
                try:
                    files[case["name"]] = exercise(window, index, root, case, stage, *files[case["name"]])
                except RuntimeError as error:
                    raise RuntimeError(f"P0 {case['name']} {stage}: {error}") from error
                completed.append(f"{case['name']}/{stage}")
            window.finish()
        finally:
            window.close()
        return {
            "launches": len(completed), "completed": completed,
            "scenarios": sorted({key for case in cases for key in case["scenarios"]}),
        }


if __name__ == "__main__":
    supervise(Path(sys.argv[1]), Path(sys.argv[2]))
