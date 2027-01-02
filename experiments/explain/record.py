#!/usr/bin/env python3
"""Record what a shared session of hiewbie says about the corpus, for work without an editor.

The editor runs in a terminal of this script, and `hiewbie --mcp` gives the answers.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "scripts"))
from pty_smoke import ESC, F1, F2, McpClient, PtySession  # noqa: E402

CORPUS = HERE / "corpus"


def record(client: McpClient, text: tuple[int, int]) -> dict:
    start, end = text
    symbols = [name for name in client.tool("symbols", limit=200)["names"] if name["offset"]]
    functions = sorted({int(name["offset"], 16) for name in symbols if start <= int(name["offset"], 16) < end})
    rows, queue = {}, list(functions)
    while queue:
        at = queue.pop()
        stop = next((place for place in functions if place > at), end)
        while at < stop and at not in rows:
            answer = client.tool("disassemble", offset=hex(at), count=32)
            for row in answer["rows"]:
                at = int(row["offset"], 16)
                if at >= stop or at in rows:
                    break
                rows[at] = {key: row[key] for key in ("offset", "address", "bytes", "text", "branch")}
                if row["branch"] and row["branch"]["offset"]:
                    queue.append(int(row["branch"]["offset"], 16))
                at += len(row["bytes"].replace(" ", "")) // 2
    state = client.tool("session_state")
    data = client.tool("read_bytes", offset=hex(start), length=end - start)
    return {"state": {key: state[key] for key in ("length", "revision", "decoder", "format")},
            "symbols": symbols, "text": {"offset": start, "length": end - start, "bytes": data["hex"]},
            "rows": [rows[at] for at in sorted(rows)]}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--check", action="store_true", help="compare with the recordings")
    arguments = parser.parse_args()
    binary = arguments.binary.resolve()
    cases = json.loads((CORPUS / "cases.json").read_text())
    for arch in ("x86_64", "aarch64"):
        path = CORPUS / f"{arch}.elf"
        with tempfile.TemporaryDirectory() as folder:
            environment = {"XDG_STATE_HOME": folder, "XDG_CONFIG_HOME": folder}
            with PtySession(binary, path, f"corpus {arch}", editor_options=("--mode", "code"),
                            editor_environment=environment) as session:
                session.send(F1 + b"/", "Open the command index", expect_output=b"Commands")
                session.send(b"session.share\r", "Open the window")
                session.send(F2, "Share it")
                session.wait_for_screen("waiting for a program", "the session is not shared")
                session.send(ESC, "Close the window")
                client = McpClient(binary, environment)
                sections = client.tool("sections")["sections"]
                text = next(section for section in sections if "x" in section["access"])
                start = int(text["offset"], 16)
                answer = json.dumps(record(client, (start, start + text["length"])), indent=1) + "\n"
                client.close()
                session.send(ESC, "Exit", expect_exit=True)
                session.finish()
        output = CORPUS / f"{arch}.session.json"
        if arguments.check:
            if output.read_text() != answer:
                sys.exit(f"{output.name} is out of date")
        else:
            output.write_text(answer)
        used = {case["file"] for case in cases.values()}
        assert path.name in used
        print(f"{output.name}: {len(json.loads(answer)['rows'])} rows")


if __name__ == "__main__":
    main()
