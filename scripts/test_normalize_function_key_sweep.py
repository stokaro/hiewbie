import json
import tempfile
import unittest
from pathlib import Path

from normalize_function_key_sweep import classify, compare, footer_slots, windows

FOOTER = " 1Help   2Wrap   3       4Mode   5Goto   6LnFeed 7Search 8Table  9Files 10Quit  "


def attributes(disabled: set[int]) -> str:
    cells = ["30"] * len(FOOTER)
    for number in disabled:
        start = (number - 1) * 8 + (1 if number < 10 else 0)
        for column in range(start, start + 8):
            cells[column] = "37"
    return "".join(cells)


def screen(rows: dict[int, str], height: int = 25) -> list[str]:
    return [rows.get(row, "░ 00000000: 41 42").ljust(80) for row in range(height)]


def write_state(directory: Path, state: str, cases: list[dict], frames: dict[str, list[str]]) -> None:
    (directory / "frames").mkdir(parents=True, exist_ok=True)
    for name, rows in frames.items():
        (directory / "frames" / f"{state}-{name}.txt").write_text("\n".join(rows), encoding="utf-8")
    held = {layer: {"footer": FOOTER, "footer_attributes": attributes(set()), "body_unchanged": True}
            for layer in ("shift", "ctrl", "alt")}
    report = {"baseline": {"footer": FOOTER, "footer_attributes": attributes({3})},
              "held_layers": held, "cases": cases}
    (directory / f"{state}.json").write_text(json.dumps(report), encoding="utf-8")


class FooterTests(unittest.TestCase):
    def test_slots_split_labels_and_unavailable_cells(self):
        slots = footer_slots(FOOTER, attributes({3, 10}))
        self.assertEqual(slots["labels"][:4], ["Help", "Wrap", "", "Mode"])
        self.assertEqual(slots["labels"][9], "Quit")
        self.assertEqual(slots["disabled"], [3, 10])

    def test_wide_bar_filler_is_not_part_of_a_label(self):
        wide = FOOTER.rstrip() + " 11Hem    12Names  ▒▒▒▒"
        slots = footer_slots(wide, "")
        self.assertEqual(slots["labels"][10:], ["Hem", "Names"])


class EffectTests(unittest.TestCase):
    def test_a_new_frame_is_named_by_position_and_size(self):
        before = screen({})
        after = screen({10: "   ╔══════╗", 11: "   ║      ║", 12: "   ╚══════╝"})
        self.assertEqual(windows(after), [(10, 3, 8, 3)])
        case = {"unchanged": False, "changed_rows": [10, 11, 12]}
        self.assertEqual(classify(case, before, after, 25), "window 10,3 8x3")

    def test_status_row_only_is_a_notice(self):
        before = screen({})
        after = screen({23: "▼Finish marking a block first"})
        case = {"unchanged": False, "changed_rows": [23]}
        self.assertEqual(classify(case, before, after, 25), "notice")

    def test_a_cleared_hint_from_the_starting_state_is_no_change(self):
        before = screen({23: "▼Block marked"})
        after = screen({23: "▼ 00000170: 41 42"})
        case = {"unchanged": False, "changed_rows": [23]}
        self.assertEqual(classify(case, before, after, 25), "none")

    def test_exit_and_unchanged_take_precedence(self):
        self.assertEqual(classify({"exited": True}, None, None, 25), "exit")
        self.assertEqual(classify({"unchanged": True}, None, None, 25), "none")


class CompareTests(unittest.TestCase):
    def test_pairs_each_chord_without_screen_text(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            base = screen({})
            box = screen({10: "   ╔══════╗", 11: "   ║secret║", 12: "   ╚══════╝"})
            write_state(root / "ref", "hex", [
                {"key": "F1", "unchanged": False, "changed_rows": [10, 11, 12]},
                {"key": "Shift+F5", "unchanged": True},
            ], {"baseline": base, "F1": box})
            write_state(root / "cand", "hex", [
                {"key": "F1", "unchanged": False, "changed_rows": [10, 11, 12]},
                {"key": "Shift+F5", "unchanged": False, "changed_rows": [23]},
            ], {"baseline": base, "F1": box, "Shift-F5": screen({23: "▼Mark a block first"})})
            result = compare([root / "ref"], [root / "cand"], ["hex"], 25)
        keys = result["hex"]["keys"]
        self.assertEqual(keys["F1"], ["window 10,3 8x3", "window 10,3 8x3"])
        self.assertEqual(keys["Shift+F5"], ["none", "notice"])
        self.assertEqual(result["hex"]["matching_keys"], 1)
        self.assertEqual(result["hex"]["footers"]["reference"]["plain"]["disabled"], [3])
        self.assertNotIn("secret", json.dumps(result))
        self.assertNotIn("Mark a block", json.dumps(result))


class HeldPairTests(unittest.TestCase):
    def test_a_held_pair_names_the_window_it_opens_without_its_text(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            base = screen({})
            panel = screen({8: "   ╔══════╗", 9: "   ║secret║", 10: "   ╚══════╝"})
            blank = " " + "".join(f"{n:>2}      " for n in range(1, 11)).strip()
            for side, frames, layer in (
                ("ref", {"baseline": base, "held-ctrl-alt": panel},
                 {"footer": blank, "footer_attributes": attributes(set(range(1, 11))),
                  "body_unchanged": False}),
                ("cand", {"baseline": base, "held-ctrl-alt": base},
                 {"footer": FOOTER, "footer_attributes": attributes(set()),
                  "body_unchanged": True, "release_restores": False}),
            ):
                write_state(root / side, "hex", [], frames)
                report = json.loads((root / side / "hex.json").read_text(encoding="utf-8"))
                report["held_layers"]["ctrl+alt"] = layer
                (root / side / "hex.json").write_text(json.dumps(report), encoding="utf-8")
            result = compare([root / "ref"], [root / "cand"], ["hex"], 25)
        footers = result["hex"]["footers"]
        self.assertEqual(footers["reference"]["ctrl+alt"]["window"], "8,3 8x3")
        self.assertEqual(footers["reference"]["ctrl+alt"]["disabled"], list(range(1, 11)))
        self.assertNotIn("window", footers["candidate"]["ctrl+alt"])
        self.assertFalse(footers["candidate"]["ctrl+alt"]["release_restores"])
        self.assertNotIn("release_restores", footers["reference"]["ctrl+alt"])
        self.assertNotIn("ctrl+shift", footers["reference"])
        self.assertNotIn("secret", json.dumps(result))

if __name__ == "__main__":
    unittest.main()
