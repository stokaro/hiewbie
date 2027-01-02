"""Collect what a question about one instruction needs, by four strategies.

A source gives rows, bytes and symbols: a shared session of hiewbie, or a recording of one. Nothing here
guesses values of registers or memory. What a strategy cannot know goes to `omitted`.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field
import json
from pathlib import Path
import re

MAX_ROWS = 2000
MAX_DATA = 64
STRATEGIES = ("window", "blocks", "slice", "function", "combined", "auto")
WHOLE_FUNCTION = 120
"""The largest function that `auto` takes as a whole, in rows."""


@dataclass(frozen=True)
class Row:
    offset: int
    address: int
    bytes: bytes
    text: str
    target: int | None
    """The file offset that the instruction can jump to, or call."""

    @property
    def end(self) -> int:
        return self.offset + len(self.bytes)

    @classmethod
    def read(cls, row: dict) -> Row:
        branch = row["branch"] and row["branch"]["offset"]
        address = row["address"] or row["offset"]
        return cls(int(row["offset"], 16), int(address, 16), bytes.fromhex(row["bytes"]), row["text"],
                   int(branch, 16) if branch else None)


class Recording:
    """The answers of a session that record.py wrote."""

    def __init__(self, path: Path) -> None:
        recorded = json.loads(path.read_text())
        self.rows = {row.offset: row for row in map(Row.read, recorded["rows"])}
        self.start, self.length = recorded["text"]["offset"], recorded["text"]["length"]
        self.bytes = bytes.fromhex(recorded["text"]["bytes"])
        self.state = recorded["state"]
        self.symbols = {int(symbol["offset"], 16): symbol["name"] for symbol in recorded["symbols"]}

    def row(self, offset: int) -> Row | None:
        return self.rows.get(offset)

    def read(self, offset: int, length: int) -> bytes:
        return self.bytes[offset - self.start:offset - self.start + length] if offset >= self.start else b""

    def revision(self) -> str:
        return self.state["revision"]


@dataclass
class Effects:
    """What an instruction reads and writes: registers, and `flags`."""
    reads: set[str] = field(default_factory=set)
    writes: set[str] = field(default_factory=set)
    flow: str = "next"
    """next, branch, jump, call, indirect (jump), indirect-call or end"""


X86 = {}
for number, names in enumerate(("rax eax ax al ah", "rbx ebx bx bl bh", "rcx ecx cx cl ch", "rdx edx dx dl dh",
                                "rsi esi si sil", "rdi edi di dil", "rbp ebp bp bpl", "rsp esp sp spl")):
    X86.update(dict.fromkeys(names.split(), names.split()[0]))
for number in range(8, 16):
    X86.update(dict.fromkeys((f"r{number}", f"r{number}d", f"r{number}w", f"r{number}b"), f"r{number}"))
X86_ARGUMENTS = ("rdi", "rsi", "rdx", "rcx", "r8", "r9")
X86_LOST = {"rax", "rcx", "rdx", "rsi", "rdi", "r8", "r9", "r10", "r11", "flags"}
A64_ARGUMENTS = tuple(f"x{number}" for number in range(8))
A64_LOST = {f"x{number}" for number in range(19)} | {"x30", "flags"}


def x86_effects(row: Row) -> Effects:
    name, _, rest = row.text.partition(" ")
    operands = [part.strip() for part in rest.split(",")] if rest else []

    def registers(text: str) -> set[str]:
        return {X86[word] for word in re.findall(r"[a-z]\w+", text) if word in X86}

    if name in ("ret", "int3", "ud2", "hlt", "#UD"):
        return Effects(flow="end", reads={"rax"} if name == "ret" else set())
    if name in ("jmp", "call"):
        reads = registers(rest)
        if name == "jmp":
            return Effects(reads, flow="jump" if row.target is not None else "indirect")
        flow = "call" if row.target is not None else "indirect-call"
        return Effects(reads | set(X86_ARGUMENTS), set(X86_LOST), flow)
    if name[0] == "j" or name.startswith("loop"):
        return Effects({"rcx"} if name.startswith(("loop", "jrcxz", "jecxz")) else {"flags"}, flow="branch")
    if not operands:
        return Effects()
    first, others = operands[0], ",".join(operands[1:])
    effects = Effects(registers(others))
    if name in ("cmp", "test"):
        return Effects(registers(rest), {"flags"})
    if name == "xor" and len(operands) == 2 and operands[0] == operands[1]:
        return Effects(set(), registers(first) | {"flags"})
    if "[" in first:
        effects.reads |= registers(first)
    else:
        effects.writes |= registers(first)
    if name not in ("mov", "lea", "movzx", "movsx", "movsxd", "pop") and not name.startswith("set"):
        effects.reads |= registers(first)
        effects.writes.add("flags")
    if name.startswith(("set", "cmov")):
        effects.reads.add("flags")
    return effects


def a64_effects(row: Row) -> Effects:
    name, _, rest = row.text.partition(" ")

    def registers(text: str) -> set[str]:
        return {f"x{number}" for number in re.findall(r"\b[wx](\d+)\b", text)} | set(re.findall(r"\bsp\b", text))

    operands = [part.strip() for part in re.split(r",(?![^\[]*\])", rest)] if rest else []
    if name in ("ret", "udf", "brk", "hlt") or name.startswith("#"):
        return Effects(flow="end", reads={"x0"} if name == "ret" else set())
    if name in ("b", "br"):
        return Effects(registers(rest) if name == "br" else set(), flow="jump" if name == "b" else "indirect")
    if name in ("bl", "blr"):
        reads = registers(rest) if name == "blr" else set()
        return Effects(reads | set(A64_ARGUMENTS), set(A64_LOST), "call" if name == "bl" else "indirect-call")
    if name.startswith("b."):
        return Effects({"flags"}, flow="branch")
    if name in ("cbz", "cbnz", "tbz", "tbnz"):
        return Effects(registers(operands[0]), flow="branch")
    if name in ("cmp", "cmn", "tst", "ccmp"):
        return Effects(registers(rest) | ({"flags"} if name == "ccmp" else set()), {"flags"})
    # A store writes only its base, and only with an index.
    memory = next((part for part in operands if "[" in part), "")
    based = registers(memory) if memory.endswith("!") or operands and operands[-1].startswith("#") and memory else set()
    if name.startswith("st"):
        return Effects(registers(rest), based)
    count = 2 if name.startswith("ldp") else 1
    effects = Effects(registers(",".join(operands[count:])), registers(",".join(operands[:count])) | based)
    if name in ("adds", "subs", "ands", "bics", "adcs", "sbcs"):
        effects.writes.add("flags")
    if name in ("csel", "csinc", "csinv", "csneg", "cset", "csetm", "cinc", "adc", "sbc"):
        effects.reads.add("flags")
    return effects


class Function:
    """The rows that control can reach from the start of a function, inside its bounds."""

    def __init__(self, source: Recording, cursor: int) -> None:
        self.source, self.cursor = source, cursor
        self.arm = source.state["decoder"].startswith("aarch64")
        self.effects = a64_effects if self.arm else x86_effects
        end = source.start + source.length
        self.start = max((offset for offset in source.symbols if offset <= cursor), default=None)
        self.end = min((offset for offset in source.symbols if offset > cursor), default=end)
        self.rows: dict[int, Row] = {}
        self.next: dict[int, list[int]] = {}
        self.unknown_targets: list[Row] = []
        self.complete = True
        # The cursor first: it can be in code that only an unknown jump reaches, or after MAX_ROWS.
        for begin in (cursor, self.start):
            if begin is not None:
                self.follow(begin)
        self.before: dict[int, list[int]] = {offset: [] for offset in self.rows}
        for offset, following in self.next.items():
            for other in following:
                if other in self.before:
                    self.before[other].append(offset)

    def follow(self, begin: int) -> None:
        queue = deque([begin])
        while queue:
            if len(self.rows) >= MAX_ROWS:
                self.complete = False
                break
            at = queue.popleft()
            if at in self.rows or not (self.start or 0) <= at < self.end:
                continue
            row = self.source.row(at)
            if row is None:
                continue
            self.rows[at] = row
            flow = self.effects(row).flow
            following = [] if flow in ("end", "jump", "indirect") else [row.end]
            if flow in ("branch", "jump") and row.target is not None:
                following.append(row.target)
            if flow in ("indirect", "indirect-call"):
                self.unknown_targets.append(row)
            self.next[at] = [offset for offset in following if (self.start or 0) <= offset < self.end]
            queue.extend(self.next[at])

    def block(self, offset: int) -> list[int]:
        """The offsets of the basic block with this row."""
        first = offset
        while len(self.before[first]) == 1 and self.next[self.before[first][0]] == [first]:
            first = self.before[first][0]
            if first == offset:
                break
        rows = [first]
        while len(self.next[rows[-1]]) == 1:
            following = self.next[rows[-1]][0]
            if len(self.before.get(following, [])) != 1 or following in rows:
                break
            rows.append(following)
        return rows

    def producers(self, offset: int, budget: int) -> tuple[set[int], dict[str, int]]:
        """The rows that give this one its values, and the registers that no row here sets."""
        found: set[int] = set()
        open_values: dict[str, int] = {}
        queue = deque((offset, name) for name in sorted(self.effects(self.rows[offset]).reads))
        seen = set(queue)
        while queue:
            user, name = queue.popleft()
            walk, visited = deque(self.before[user] or [None]), set()
            while walk:
                at = walk.popleft()
                if at is None:
                    open_values.setdefault(name, user)
                    continue
                if at in visited:
                    continue
                visited.add(at)
                effects = self.effects(self.rows[at])
                if name in effects.writes:
                    if len(found) >= budget and at not in found:
                        continue
                    found.add(at)
                    reads = set() if effects.flow in ("call", "indirect-call") else effects.reads
                    for other in sorted(reads):
                        if (at, other) not in seen:
                            seen.add((at, other))
                            queue.append((at, other))
                else:
                    walk.extend(self.before[at] or [None])
        return found, open_values

    def uses(self, offset: int, budget: int) -> set[int]:
        """The first rows that use what this one gives."""
        effects = self.effects(self.rows[offset])
        calls = effects.flow in ("call", "indirect-call")
        names = {"x0" if self.arm else "rax"} if calls else effects.writes
        found: set[int] = set()
        for name in names:
            walk, visited = deque(self.next[offset]), set()
            while walk and len(found) < budget:
                at = walk.popleft()
                if at in visited or at not in self.rows:
                    continue
                visited.add(at)
                other = self.effects(self.rows[at])
                if name in other.reads:
                    found.add(at)
                    # A comparison matters because of the branch after it.
                    if "flags" in other.writes and name != "flags" and not other.writes - {"flags"}:
                        found |= {after for after in self.next[at] if "flags" in self.effects(self.rows[after]).reads}
                if name not in other.writes:
                    walk.extend(self.next[at])
        return found


@dataclass
class Context:
    strategy: str
    revision: str
    decoder: str
    cursor: int
    rows: list[Row]
    data: list[dict]
    omitted: list[str]

    def covers(self, offset: int, length: int) -> bool:
        spans = [(row.offset, row.end) for row in self.rows]
        spans += [(part["offset"], part["offset"] + part["length"]) for part in self.data]
        return all(any(start <= at < end for start, end in spans) for at in range(offset, offset + length))

    def text(self) -> str:
        """The context as a model gets it. Every line is data of the file, and the prompt says so."""
        lines = [f"decoder {self.decoder}, revision {self.revision}, strategy {self.strategy}"]
        last = None
        for row in self.rows:
            if last not in (None, row.offset):
                lines.append("...")
            mark = ">" if row.offset == self.cursor else " "
            lines.append(f"{mark}{row.address:08X}  {row.text}")
            last = row.end
        for part in self.data:
            shown = json.dumps(part["text"]) if part.get("text") else part["hex"]
            lines.append(f"data {part['address']:08X}  {shown}")
        lines += [f"unknown: {line}" for line in self.omitted]
        return "\n".join(lines)


def refer(function: Function, rows: list[Row]) -> tuple[list[dict], list[str]]:
    """Bytes of the file whose address is a part of a row, and the names of called functions."""
    source = function.source
    parts, notes = [], []
    move = rows[0].address - rows[0].offset if rows else 0
    for row in rows:
        flow = function.effects(row).flow
        if flow == "call" and row.target in source.symbols:
            notes.append(f"{row.address:08X} calls {source.symbols[row.target]}, whose code is not here")
        if flow != "next":
            continue
        pattern = r"^adrp? \w+, 0x([0-9a-f]+)" if function.arm else r"\[0x([0-9a-f]+)\]"
        for address in re.findall(pattern, row.text):
            offset = int(address, 16) - move
            limit = min((symbol for symbol in source.symbols if symbol > offset), default=offset + MAX_DATA)
            code = min((at for at in function.rows if at > offset), default=limit)
            data = source.read(offset, max(0, min(limit, code, offset + MAX_DATA) - offset))
            if not data or any(part["offset"] == offset for part in parts):
                if not data:
                    notes.append(f"{row.address:08X} uses {address}, which is not in the file")
                continue
            text, zero, _ = data.partition(b"\0")
            part = {"offset": offset, "address": offset + move, "length": len(data), "hex": data.hex(" ")}
            if zero and len(text) > 1 and all(32 <= byte < 127 for byte in text):
                part.update(length=len(text) + 1, hex=data[:len(text) + 1].hex(" "), text=text.decode("ascii"))
            parts.append(part)
    return parts, notes


def collect(source: Recording, cursor: int, strategy: str, *, selection: tuple[int, int] | None = None,
            references: bool = True, around: int = 12, budget: int = 24) -> Context:
    function = Function(source, cursor)
    if cursor not in function.rows:
        raise ValueError(f"there is no instruction at {cursor:X}")
    if strategy == "auto":
        whole = function.complete and function.start is not None and len(function.rows) <= WHOLE_FUNCTION
        strategy = "function" if whole else "combined"
    omitted = []
    chosen: set[int] = set()
    extra: dict[int, Row] = {}
    if strategy == "window":
        # Linear rows from the start of the function, whether control reaches them or not.
        at, line = function.start if function.start is not None else cursor, []
        while (row := source.row(at)) and len(line) < MAX_ROWS:
            line.append(row)
            at = row.end
        place = next((index for index, row in enumerate(line) if row.offset == cursor), None)
        if place is None:
            omitted.append("the rows before the cursor, because they do not line up with it")
            at, line, place = cursor, [], 0
            while (row := source.row(at)) and len(line) <= around:
                line.append(row)
                at = row.end
        extra = {row.offset: row for row in line[max(0, place - around):place + around + 1]}
        omitted.append("code outside this window")
    if strategy in ("blocks", "combined"):
        # Of a long block only the rows near the cursor, or near the edge that leads to it.
        block = function.block(cursor)
        place = block.index(cursor)
        chosen |= set(block[max(0, place - around):place + around + 1])
        for other in function.before[block[0]]:
            chosen |= set(function.block(other)[-around:])
        for other in function.next[block[-1]]:
            if other in function.rows:
                chosen |= set(function.block(other)[:around])
    if strategy in ("slice", "combined"):
        found, open_values = function.producers(cursor, budget)
        chosen |= {cursor} | found | function.uses(cursor, budget)
        arguments = A64_ARGUMENTS if function.arm else X86_ARGUMENTS
        call = function.effects(function.rows[cursor]).flow in ("call", "indirect-call")
        for name, user in sorted(open_values.items()):
            if call and user == cursor and name in arguments:
                continue
            kind = "an argument or " if name in arguments else ""
            omitted.append(f"{name} at {function.rows[user].address:08X} is {kind}a value from before this function")
        if len(found) >= budget:
            omitted.append("more rows that give values, because the budget is used up")
    if strategy == "combined":
        # Both ways of each branch, with the first rows of the one that is not here.
        for at in sorted(chosen):
            if function.effects(function.rows[at]).flow == "branch":
                for other in function.next[at]:
                    if other in function.rows:
                        chosen |= set(function.block(other)[:4] if function.block(other)[0] == other else [other])
    if strategy == "function":
        start, end = function.start or cursor, function.end
        chosen = {offset for offset in function.rows if start <= offset < end} | {cursor}
    if selection:
        start, end = selection
        chosen |= {offset for offset in function.rows if start <= offset < end}
    rows = [extra.get(offset) or function.rows[offset] for offset in sorted(chosen | set(extra))]
    for row in rows:
        if function.effects(row).flow.startswith("indirect"):
            omitted.append(f"the target of {row.address:08X}, because a register or memory holds it")
    data, notes = refer(function, rows) if references else ([], [])
    left = len(function.rows) - len([row for row in rows if row.offset in function.rows])
    if left:
        omitted.append(f"{left} other rows of this function")
    if function.start is None:
        omitted.append("where the function begins")
    if not function.complete:
        omitted.append(f"the function after {MAX_ROWS} rows, and what comes from there")
    return Context(strategy, source.revision(), source.state["decoder"], cursor, rows, data, omitted + notes)
