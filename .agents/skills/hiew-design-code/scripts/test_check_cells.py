"""Synthetic cell checks. No HIEW screen files or text are needed."""

import base64
import unittest

from check_cells import check, read_frame


def menu():
    # Build a small three-item menu independently of the checker's formulas.
    grid = [list(" " * 80) for _ in range(25)]
    attributes = bytearray([0x1B, 0] * 2000)
    for y in range(9, 16):
        for x in range(25, 54):
            attributes[2 * (80 * y + x)] = 0x30
    grid[9][51:54] = "[x]"
    for x in range(51, 54):
        attributes[2 * (80 * 9 + x)] = 0x38
    grid[10][27:52] = "╔" + "═" * 23 + "╗"
    grid[14][27:52] = "╚" + "═" * 23 + "╝"
    for y in range(11, 14):
        grid[y][27] = grid[y][51] = "║"
        for x in range(29, 50):
            attributes[2 * (80 * y + x)] = 0x0F if y == 12 else 0x31
    return dict(columns=80, rows=25, screen="\n".join(map("".join, grid)),
                attributes_base64=base64.b64encode(attributes).decode())


class CheckCells(unittest.TestCase):
    def test_correct_frame_and_selection(self):
        rows, colors = read_frame({"frames": [{}, menu()]}, 1)
        self.assertEqual(check(rows, colors, "mode", 1), ((27, 10, 25, 5), []))
        self.assertTrue(check(rows, colors, "mode", 0)[1])

    def test_utf16_units_and_embedded_newlines_keep_their_coordinates(self):
        frame = menu()
        screen = frame["screen"]
        frame["screen"] = "\U0001f600\n\u2028" + screen[4:]
        rows, colors = read_frame(frame, 0)
        self.assertEqual(len(rows[0]), 80)
        self.assertEqual(check(rows, colors, "mode", 1)[1], [])
        frame["screen"] = screen[:80] + " " + screen[81:]
        with self.assertRaises(ValueError):
            read_frame(frame, 0)

    def test_changed_border_padding_and_color(self):
        rows, colors = read_frame(menu(), 0)
        rows[10] = rows[10].replace("╔", "┌")
        colors = bytearray(colors)
        colors[11 * 80 + 25] = 0x70
        colors[12 * 80 + 49] = 0x31
        errors = check(rows, colors, "mode", 1)[1]
        self.assertCountEqual(errors, [("glyph", 27, 10), ("color", 25, 11),
                                       ("color", 49, 12)])

    def test_reject_incomplete_capture_and_invalid_focus(self):
        for key, value in (("columns", 81), ("screen", "short"), ("attributes_base64", "AAAA")):
            with self.assertRaises(ValueError):
                read_frame({**menu(), key: value}, 0)
        with self.assertRaises(ValueError):
            check(*read_frame(menu(), 0), "mode", 3)


if __name__ == "__main__":
    unittest.main()
