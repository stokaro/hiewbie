#!/usr/bin/env python3
"""Explain the code at the cursor of a shared hiewbie session.

Share the session in the editor first (F1, /, `session.share`, F2), then run one of

    explain.py --show
    explain.py --program -- claude -p
    explain.py --api anthropic --model NAME --key-variable ANTHROPIC_API_KEY
    explain.py --api openai --url http://127.0.0.1:11434/v1/chat/completions --model NAME

`--show` prints the request and sends nothing. After an answer, a number goes to the place of a statement in the
editor, `+` asks again with more context, and an empty line ends.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys

from ask import Answer, Api, Executable, Failed, plain, prompt
from context import Row, collect

URLS = {"anthropic": "https://api.anthropic.com/v1/messages", "openai": "https://api.openai.com/v1/chat/completions"}
WIDER = {"slice": "combined", "window": "combined", "blocks": "combined", "combined": "function", "auto": "function"}


class Session:
    """A source of context that asks the editor through `hiewbie --mcp`."""

    def __init__(self, command: list[str]) -> None:
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.number = 0
        self.state = self.tool("session_state")
        self.rows: dict[int, Row | None] = {}
        self.symbols = self.names()
        code = [s for s in self.tool("sections")["sections"] if "x" in s["access"]]
        cursor = int(self.state["cursor"]["offset"], 16)
        place = next(((int(s["offset"], 16), s["length"]) for s in code
                      if 0 <= cursor - int(s["offset"], 16) < s["length"]), (0, self.state["length"]))
        self.start, self.length = place

    def tool(self, name: str, **arguments: object) -> dict:
        self.number += 1
        message = {"jsonrpc": "2.0", "id": self.number, "method": "tools/call", "params": {
            "name": name, "arguments": arguments, "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": {"name": "explain", "version": "1"},
                "io.modelcontextprotocol/clientCapabilities": {},
            }}}
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()
        answer = json.loads(self.process.stdout.readline() or b"{}")
        if "result" not in answer:
            raise Failed("hiewbie --mcp gave no answer")
        content = answer["result"]["structuredContent"]
        if answer["result"]["isError"]:
            raise Failed(plain(content["error"]["message"], 200))
        return content

    def names(self) -> dict[int, str]:
        found, skip = {}, 0
        while skip is not None and len(found) < 4000:
            part = self.tool("symbols", limit=500, skip=skip)
            found.update({int(s["offset"], 16): plain(s["name"], 80) for s in part["names"] if s["offset"]})
            skip = part["next_skip"]
        return found

    def row(self, offset: int) -> Row | None:
        if offset not in self.rows:
            self.rows[offset] = None
            if offset < self.state["length"]:
                for row in map(Row.read, self.tool("disassemble", offset=hex(offset), count=32)["rows"]):
                    self.rows[row.offset] = self.rows.get(row.offset) or row
        return self.rows[offset]

    def read(self, offset: int, length: int) -> bytes:
        if length <= 0 or not 0 <= offset < self.state["length"]:
            return b""
        return bytes.fromhex(self.tool("read_bytes", offset=hex(offset), length=length)["hex"])

    def revision(self) -> str:
        return self.state["revision"]

    def changed(self) -> bool:
        """Whether the user edited the file, or chose another decoder, after the context was made."""
        now = self.tool("session_state")
        return any(now[key] != self.state[key] for key in ("revision", "decoder", "file"))


def show(answer: Answer, stale: bool) -> None:
    if stale:
        print("The file changed after this question. The answer is about the old bytes.")
    print(answer.summary)
    for number, statement in enumerate(answer.statements, 1):
        places = ", ".join(f"{offset:08X}" for offset in statement.places)
        doubt = "" if answer.proven(statement) else "  (not proven by a place in the context)"
        print(f"{number:3}. {statement.kind}: {statement.text}{'  [' + places + ']' if places else ''}{doubt}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--hiewbie", default="hiewbie", help="the editor's program")
    parser.add_argument("--session", help="the number that the window of the editor shows")
    parser.add_argument("--strategy", default="auto")
    parser.add_argument("--question", default="Explain what this code is doing here.")
    parser.add_argument("--language", default="English")
    parser.add_argument("--detail", default="short")
    way = parser.add_mutually_exclusive_group(required=True)
    way.add_argument("--show", action="store_true", help="print the request and send nothing")
    way.add_argument("--program", action="store_true", help="give the request to the program after --")
    way.add_argument("--api", choices=URLS)
    parser.add_argument("--url")
    parser.add_argument("--model")
    parser.add_argument("--key-variable", help="the environment variable with the key")
    parser.add_argument("command", nargs="*")
    arguments = parser.parse_args()
    try:
        backend = None
        if arguments.program:
            backend = Executable(arguments.command)
        elif arguments.api:
            if not arguments.model:
                parser.error("--api needs --model")
            backend = Api(arguments.api, arguments.url or URLS[arguments.api], arguments.model, arguments.key_variable)
        session = Session([arguments.hiewbie, "--mcp", *(["--session", arguments.session] if arguments.session else [])])
        cursor, block = int(session.state["cursor"]["offset"], 16), session.state["block"]
        selection = (int(block["offset"], 16), int(block["offset"], 16) + block["length"]) if block else None
        strategy = arguments.strategy
        while True:
            context = collect(session, cursor, strategy, selection=selection)
            text = prompt(context, arguments.question, arguments.language, arguments.detail)
            if backend is None:
                print(text)
                return
            print(f"Sending {len(text.encode())} bytes about {len(context.rows)} rows to {backend.describe()}", flush=True)
            answer = Answer.read(backend.ask(text), context)
            show(answer, session.changed())
            while (choice := input("> ").strip()).isdigit():
                places = answer.statements[int(choice) - 1].places if 0 < int(choice) <= len(answer.statements) else []
                if places:
                    session.tool("go_to", offset=hex(places[0]), view="code")
            if choice != "+" or strategy not in WIDER:
                return
            strategy = WIDER[strategy]
    except (Failed, ValueError) as error:
        sys.exit(f"explain: {error}")
    except (EOFError, KeyboardInterrupt):
        print()


if __name__ == "__main__":
    main()
