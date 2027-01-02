# Runs a script of the user for the hiewbie plugins `python` and `python-edit`.
# License: MIT. CONTEXT and SCRIPT stand in front of this text.
#
# The script sees two modules. `hiew` has the names of PyHiew that make sense
# without its windows. `hiewbie` has the rest. What the script prints becomes
# text in the editor, and a file that it writes into its folder a document.

import io
import os
import sys
import traceback
import types

MAX_TEXT = 256 * 1024
MAX_ROWS = 2000
MAX_ROW = 240
MAX_DERIVED = 15 * 1024 * 1024
MAX_WRITES = 1024
MAX_WRITTEN = 1024 * 1024
MAX_FINDINGS = 1000
OK, ERROR, READ_ONLY = 0, -1, -17
FIND_BACKWARD, FIND_CASE, FIND_IN_BLOCK, FIND_WITH_MASK = 2, 4, 8, 16

_result = sys.stdout.buffer
_document = open(sys.argv[1], "rb")
_length = _document.seek(0, os.SEEK_END)
_offset, _mark, _size = CONTEXT["offset"], CONTEXT["mark"], CONTEXT["size"]
_answers = [answer.strip() for answer in CONTEXT["answers"].split("|")] if CONTEXT["answers"] else []
_writes = []
_findings = []
_state = {"derived": None, "goto": None, "error": None, "find": None}


class Unavailable(RuntimeError):
    """A function that needs the windows or the process of HIEW."""


def _line(text):
    text = str(text)[:MAX_ROW]
    return "".join(c if c.isprintable() else "\N{MIDDLE DOT}" for c in text)


def read(offset, size):
    """Bytes of the document with the changes that this script made before."""
    if offset < 0 or size < 0:
        raise ValueError("a negative offset or size")
    _document.seek(offset)
    data = bytearray(_document.read(size))
    for start, new in _writes:
        for index in range(max(start, offset), min(start + len(new), offset + len(data))):
            data[index - offset] = new[index - start]
    return bytes(data)


def write(offset, data):
    """Propose other bytes. The editor asks the user before it applies them."""
    if not CONTEXT["writes"]:
        raise Unavailable("this plugin changes nothing; use `Change bytes with Python`")
    data = bytes(data)
    if offset < 0 or offset + len(data) > _length:
        raise ValueError("the bytes do not fit into the file")
    if len(_writes) >= MAX_WRITES or sum(len(new) for _, new in _writes) + len(data) > MAX_WRITTEN:
        raise ValueError("too many changes")
    if data:
        _writes.append((offset, data))


def derive(name, data):
    """Open bytes that the script made as a read-only document."""
    if CONTEXT["writes"]:
        raise Unavailable("this plugin opens no document; use `Run a Python script`")
    data = bytes(data)
    if len(data) > MAX_DERIVED:
        raise ValueError(f"{name}: {len(data)} bytes are more than {MAX_DERIVED}")
    _state["derived"] = (_line(name) or "derived", data)


def mark(offset, size, text):
    """Add a row that leads to a place in the file."""
    if not 0 <= offset <= offset + size <= _length:
        raise ValueError("the place is not in the file")
    if len(_findings) < MAX_FINDINGS:
        _findings.append((offset, size, _line(text)))


def ask(title="", default=None):
    """The next answer of the field `Answers`. An empty one is the default."""
    return _answers and _answers.pop(0) or default


def _module(name, **members):
    module = types.ModuleType(name)
    vars(module).update(members)
    sys.modules[name] = module
    return module


_module(
    "hiewbie", read=read, write=write, derive=derive, mark=mark, ask=ask, length=_length, cursor=_offset,
    block=(_mark, _size) if _size else None, arguments=list(_answers), Unavailable=Unavailable,
)


class Data:
    hemHandle = callId = 0
    filename = filenameW = sys.argv[1]
    filelength, offsetCurrent, sizeMark = _length, _offset, _size
    offsetMark1, offsetMark2 = (_mark, _mark + _size - 1) if _size else (0, 0)

    @staticmethod
    def GetCurrentOffset():
        return _offset

    @staticmethod
    def GetFileName():
        return Data.filename

    @staticmethod
    def GetSel():
        return (Data.offsetMark1, Data.offsetMark2, Data.sizeMark)

    @staticmethod
    def GetSelData():
        return read(_mark, _size) if _size else None


def _file_read(offset, size):
    data = read(offset, size)
    return (len(data), data or None)


def _file_write(offset, data):
    write(offset, data)
    return OK


def _message(title, text):
    print(f"{title}: {text}")
    return OK


def _find(flags, offset, data, mask=None):
    if flags & FIND_WITH_MASK:
        raise Unavailable("hiew.Find has no mask here")
    data = bytes(data)
    folded = flags & FIND_CASE == 0
    needle = data.lower() if folded else data
    first, last = (_mark, _mark + _size) if flags & FIND_IN_BLOCK else (0, _length)
    step, at = 1 << 20, offset
    _state["find"] = (flags, data)
    if not data:
        return None
    while first <= at < last:
        if flags & FIND_BACKWARD:
            start = max(first, at - step)
            part = read(start, min(last, at + len(data)) - start)
        else:
            start = at
            part = read(start, min(step + len(data) - 1, last - start))
        part = part.lower() if folded else part
        found = part.rfind(needle) if flags & FIND_BACKWARD else part.find(needle)
        if found >= 0:
            _state["find"] = (flags, data, start + found + (-1 if flags & FIND_BACKWARD else 1))
            return start + found
        if flags & FIND_BACKWARD:
            if start == first:
                return None
            at = start
        else:
            at = start + step
    return None


def _find_next():
    return _find(*(_state["find"][i] for i in (0, 2, 1))) if len(_state["find"] or ()) == 3 else None


class _List:
    _title, _lines = "", []

    def Create(self, title, lines, width=0, *_, **__):
        self._title, self._lines = title, [str(line) for line in lines]
        return True

    def Show(self, sel_line=0):
        print(f"{self._title}:")
        for line in self._lines:
            print(f"  {line}")
        return (0, 0)


class Window(_List):
    @staticmethod
    def FromString(title, text, width=0, *_, **__):
        window = Window()
        window.Create(title, text if isinstance(text, list) else str(text).splitlines())
        return window.Show()


class Menu(_List):
    """The next answer is the number of the line, from 1, or its text."""

    def Show(self, sel_line=0):
        answer = ask(self._title)
        if answer is None:
            super().Show()
            print("  (write the number of a line into Answers)")
            return (-1, 0)
        for number, line in enumerate(self._lines):
            if answer in (str(number + 1), line):
                return (number, 0)
        raise ValueError(f"{self._title}: there is no line {answer!r}")


class Names:
    """Names and comments become rows that lead to their places."""

    @staticmethod
    def _add(offset, text):
        mark(offset, 1 if offset < _length else 0, text)
        return OK

    AddLocal = AddGlobal = AddLocalComment = AddGlobalComment = _add


def _goto(offset):
    _state["goto"] = offset


def _error(text):
    _state["error"] = str(text)
    return OK


def _missing(name):
    if name.startswith(("_", "HEM_")):
        raise AttributeError(f"module 'hiew' has no attribute {name!r}")

    def call(*_, **__):
        raise Unavailable(f"hiew.{name} is not available here")

    return call


_hiew = _module(
    "hiew", Data=Data, Names=Names, Window=Window, Menu=Menu, GetData=lambda: Data, FileRead=_file_read,
    FileWrite=_file_write, FileOpenForWrite=lambda: OK if CONTEXT["writes"] else READ_ONLY, Find=_find,
    FindNext=_find_next, Message=_message, MessageBox=lambda message, title="Info": _message(title, message),
    GetString=lambda title, max_input, init_val="": (ask(title, init_val) or "")[:max_input] or None,
    GetFilename=lambda title, filename="": ask(title, filename or "derived.bin"), SetErrorMsg=_error,
    GetLastResult=lambda: OK, MessageWaitOpen=lambda msg="": OK, MessageWaitClose=lambda: None,
    IsKeyBreak=lambda: False, ReturnOffset=_goto, ReturnMode=lambda mode: None, ReturnCode=lambda rc: None,
    ReturnReload=lambda: None, ResetReturnAction=lambda: _goto(None), dbg=print, HEM_OK=OK, HEM_ERROR=ERROR,
    HEM_RETURN_MODE_TEXT=1, HEM_RETURN_MODE_HEX=2, HEM_RETURN_MODE_CODE=3, HEM_FIND_NEXT=1,
    HEM_FIND_BACKWARD=FIND_BACKWARD, HEM_FIND_CASESENSITIVE=FIND_CASE, HEM_FIND_INMARK=FIND_IN_BLOCK,
    HEM_FIND_USEMASK=FIND_WITH_MASK,
)
_hiew.__getattr__ = _missing


def _copy(text):
    derive("clipboard.txt", str(text).encode("utf-8", "replace"))
    print("No pyperclip: the text is in the document clipboard.txt")


try:
    import pyperclip as _  # noqa: F401
except ImportError:
    _module("pyperclip", copy=_copy)


def _report(text):
    """A line with two lengths, lines of text, and the bytes of the document."""
    data = b""
    rows = text.getvalue()[:MAX_TEXT].splitlines()
    lines = ["T " + _line(row) for row in rows[:MAX_ROWS]]
    if len(rows) > MAX_ROWS:
        lines.append(f"T ... {len(rows) - MAX_ROWS} more lines")
    lines += [f"N {offset} {size} {text}" for offset, size, text in _findings]
    lines += [f"W {offset} {new.hex()}" for offset, new in _writes]
    if _state["derived"]:
        name, data = _state["derived"]
        lines.append("D " + name)
    if _state["goto"] is not None:
        lines.append(f"G {int(_state['goto'])}")
    if _state["error"]:
        lines.append("X " + _line(_state["error"]))
    lines = "".join(line + "\n" for line in lines).encode("utf-8", "replace")
    _result.write(b"hiewbie-python 1 %d %d\n" % (len(lines), len(data)) + lines)
    _result.write(data)
    _result.flush()


def _run():
    printed = io.StringIO()
    sys.stdout = sys.stderr = printed
    sys.stdin = io.StringIO()
    before = set(os.listdir("."))
    sys.argv = [CONTEXT["script"]]
    try:
        exec(compile(SCRIPT, CONTEXT["script"], "exec"), {"__name__": "__main__", "__file__": CONTEXT["script"]})
        made = sorted(set(os.listdir(".")) - before)
        if made and CONTEXT["writes"]:
            print(f"{made[0]} is not kept: this plugin opens no document")
        elif made and not _state["derived"]:
            with open(made[0], "rb") as file:
                derive(made[0], file.read(MAX_DERIVED + 1))
            if len(made) > 1:
                print(f"Only the first of {len(made)} files opens: {made[0]}")
    except SystemExit as end:
        if end.code:
            _error(end.code)
    except BaseException as error:
        where = [f for f in traceback.extract_tb(error.__traceback__) if f.filename == CONTEXT["script"]]
        place = f"line {where[-1].lineno}: " if where else ""
        if isinstance(error, SyntaxError):
            place = f"line {error.lineno}: "
        # A script that failed changes nothing.
        _writes.clear()
        _state["derived"] = None
        _error(f"{place}{type(error).__name__}: {error}")
    _report(printed)


_run()
