"""Bounded terminal-screen state for PTY qualification assertions."""

from __future__ import annotations

import codecs
import unicodedata


class TerminalScreen:
    """Apply the ANSI operations emitted by hiewbie to a fixed-size screen."""

    def __init__(self, width: int, height: int) -> None:
        if width <= 0 or height <= 0:
            raise ValueError("terminal dimensions must be positive")
        self.width = width
        self.height = height
        self._cells = self._blank_screen()
        self._rendered_rows = [" " * width for _ in range(height)]
        self._dirty_rows: set[int] = set()
        self._row = 0
        self._column = 0
        self._saved_cursor = (0, 0)
        self._state = "ground"
        self._sequence = bytearray()
        self._text = bytearray()
        self._decoder = codecs.getincrementaldecoder("utf-8")("replace")

    def _blank_screen(self) -> list[list[str]]:
        return [[" "] * self.width for _ in range(self.height)]

    def _clear(self) -> None:
        self._cells = self._blank_screen()
        self._rendered_rows = [" " * self.width for _ in range(self.height)]
        self._dirty_rows.clear()
        self._row = 0
        self._column = 0

    def _flush_text(self) -> None:
        if not self._text:
            return
        decoded = self._decoder.decode(bytes(self._text), final=False)
        self._text.clear()
        for character in decoded:
            self._put(character)

    def _put(self, character: str) -> None:
        if unicodedata.combining(character):
            return
        if self._column >= self.width:
            self._column = 0
            self._line_feed()
        self._cells[self._row][self._column] = character
        self._dirty_rows.add(self._row)
        width = 2 if unicodedata.east_asian_width(character) in ("F", "W") else 1
        if width == 2 and self._column + 1 < self.width:
            self._cells[self._row][self._column + 1] = " "
        self._column += width

    def _line_feed(self) -> None:
        self._row += 1
        if self._row >= self.height:
            self._cells.pop(0)
            self._cells.append([" "] * self.width)
            self._dirty_rows.update(range(self.height))
            self._row = self.height - 1

    @staticmethod
    def _parameters(sequence: bytes) -> tuple[bool, list[int | None]]:
        text = sequence.decode("ascii", "ignore")
        private = text.startswith("?")
        if private:
            text = text[1:]
        if not text:
            return private, []
        parameters: list[int | None] = []
        for value in text.split(";"):
            parameters.append(int(value) if value.isdigit() else None)
        return private, parameters

    @staticmethod
    def _parameter(parameters: list[int | None], index: int, default: int) -> int:
        if index >= len(parameters) or parameters[index] in (None, 0):
            return default
        return parameters[index] or default

    def _erase_display(self, mode: int) -> None:
        self._dirty_rows.update(range(self.height))
        if mode in (2, 3):
            self._cells = self._blank_screen()
        elif mode == 1:
            for row in range(self._row):
                self._cells[row] = [" "] * self.width
            self._cells[self._row][: self._column + 1] = [" "] * (self._column + 1)
        else:
            self._cells[self._row][self._column :] = [" "] * (self.width - self._column)
            for row in range(self._row + 1, self.height):
                self._cells[row] = [" "] * self.width

    def _erase_line(self, mode: int) -> None:
        self._dirty_rows.add(self._row)
        if mode == 2:
            self._cells[self._row] = [" "] * self.width
        elif mode == 1:
            self._cells[self._row][: self._column + 1] = [" "] * (self._column + 1)
        else:
            self._cells[self._row][self._column :] = [" "] * (self.width - self._column)

    def _apply_csi(self, final: int) -> None:
        private, parameters = self._parameters(bytes(self._sequence))
        command = chr(final)
        if command in ("H", "f"):
            self._row = min(self.height, self._parameter(parameters, 0, 1)) - 1
            self._column = min(self.width, self._parameter(parameters, 1, 1)) - 1
        elif command == "A":
            self._row = max(0, self._row - self._parameter(parameters, 0, 1))
        elif command == "B":
            self._row = min(self.height - 1, self._row + self._parameter(parameters, 0, 1))
        elif command == "C":
            self._column = min(self.width - 1, self._column + self._parameter(parameters, 0, 1))
        elif command == "D":
            self._column = max(0, self._column - self._parameter(parameters, 0, 1))
        elif command == "G":
            self._column = min(self.width, self._parameter(parameters, 0, 1)) - 1
        elif command == "d":
            self._row = min(self.height, self._parameter(parameters, 0, 1)) - 1
        elif command == "J":
            self._erase_display(self._parameter(parameters, 0, 0))
        elif command == "K":
            self._erase_line(self._parameter(parameters, 0, 0))
        elif command == "s":
            self._saved_cursor = (self._row, self._column)
        elif command == "u":
            self._row, self._column = self._saved_cursor
        elif private and command == "h" and 1049 in parameters:
            self._clear()
        elif private and command == "l" and 1049 in parameters:
            self._clear()

    def feed(self, data: bytes) -> None:
        """Apply a possibly fragmented byte stream to the current screen."""
        for value in data:
            if self._state == "ground":
                if value == 0x1B:
                    self._flush_text()
                    self._state = "escape"
                elif value == 0x0D:
                    self._flush_text()
                    self._column = 0
                elif value == 0x0A:
                    self._flush_text()
                    self._line_feed()
                elif value == 0x08:
                    self._flush_text()
                    self._column = max(0, self._column - 1)
                elif value == 0x09:
                    self._flush_text()
                    self._column = min(self.width - 1, (self._column // 8 + 1) * 8)
                elif value >= 0x20 and value != 0x7F:
                    self._text.append(value)
            elif self._state == "escape":
                if value == ord("["):
                    self._sequence.clear()
                    self._state = "csi"
                elif value == ord("]"):
                    self._state = "osc"
                elif value == ord("7"):
                    self._saved_cursor = (self._row, self._column)
                    self._state = "ground"
                elif value == ord("8"):
                    self._row, self._column = self._saved_cursor
                    self._state = "ground"
                else:
                    self._state = "ground"
            elif self._state == "csi":
                if 0x40 <= value <= 0x7E:
                    self._apply_csi(value)
                    self._sequence.clear()
                    self._state = "ground"
                elif len(self._sequence) < 64:
                    self._sequence.append(value)
                else:
                    self._sequence.clear()
                    self._state = "ground"
            elif self._state == "osc":
                if value == 0x07:
                    self._state = "ground"
                elif value == 0x1B:
                    self._state = "osc_escape"
            elif self._state == "osc_escape":
                self._state = "ground" if value == ord("\\") else "osc"
        self._flush_text()

    def lines(self) -> tuple[str, ...]:
        """Return the rendered rows without exposing mutable cell storage."""
        for row in self._dirty_rows:
            self._rendered_rows[row] = "".join(self._cells[row])
        self._dirty_rows.clear()
        return tuple(self._rendered_rows)

    def cursor(self) -> tuple[int, int]:
        """Return the zero-based row and column of the terminal cursor."""
        return self._row, self._column

    def contains(self, expected: str) -> bool:
        """Return whether one rendered row contains the exact text."""
        return any(expected in row for row in self.lines())
