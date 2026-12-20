import json
import tempfile
import unittest
from pathlib import Path

from normalize_function_key_sweep import LAYERS, PAIRS, classify, compare, footer_slots, windows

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
    def test_geometry_without_saved_screens_matches_the_original_classification(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            base = screen({23: "a block hint"})
            panel = screen({10: "   ╔══════╗", 11: "   ║secret║", 12: "   ╚══════╝"})
            cases = [
                {"key": "F1", "changed_rows": [10, 11, 12, 23]},
                {"key": "F2", "changed_rows": [23]},
                {"key": "F3", "changed_rows": [23]},
            ]
            write_state(root / "ref", "hex", cases, {
                "baseline": base, "F1": panel, "F2": screen({}), "F3": screen({23: "notice"}),
            })
            cases[0]["geometry"] = {"opened": [10, 3, 8, 3], "document_row": True}
            cases[1]["geometry"] = {"document_row": True}
            cases[2]["geometry"] = {}
            write_state(root / "candidate", "hex", cases, {})
            path = root / "candidate" / "hex.json"
            report = json.loads(path.read_text(encoding="utf-8"))
            report["held_layers"]["shift"].update(
                body_unchanged=False, geometry={"opened": [8, 4, 12, 3]})
            path.write_text(json.dumps(report), encoding="utf-8")
            result = compare([root / "ref"], [root / "candidate"], ["hex"], 25)["hex"]
        self.assertEqual(result["matching_keys"], 3)
        self.assertEqual(result["keys"]["F1"], ["window 10,3 8x3"] * 2)
        self.assertEqual(result["keys"]["F2"], ["none"] * 2)
        self.assertEqual(result["keys"]["F3"], ["notice"] * 2)
        self.assertEqual(result["footers"]["candidate"]["shift"]["window"], "8,4 12x3")
        self.assertEqual(classify({"geometry": {"closed": True}}, None, None, 25), "closed")

    def test_fact_report_cannot_supply_a_label_as_window_geometry(self):
        for box in (["private", 2, 3, 4], [0, 0, 100, 25], [0, 0, 1, 0], [1, 2, 3]):
            with self.subTest(box=box), self.assertRaises(ValueError):
                classify({"geometry": {"opened": box}}, None, None, 25)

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


class PublishedSweep(unittest.TestCase):
    """Make a skipped state, key or layer visible even if both sides omit it."""

    def test_complete_pairs_and_decisions(self):
        docs = Path(__file__).resolve().parents[1] / "docs"
        capture = docs / "evidence" / "hiew-8.63-windows-function-key-sweep.json"
        report = json.loads(capture.read_text(encoding="utf-8"))
        register = (docs / "ux-deviations.md").read_text(encoding="utf-8")
        states = set("text hex decode hexedit decodeedit hexblock decodeblock search goto "
                     "files history texttabs decodealign tables chart bits macros searchhistory".split())
        keys = {f"{prefix}F{number}" for number in range(1, 13)
                for prefix in ("", "Ctrl+", "Alt+", "Shift+")}
        decisions = report["decisions"]
        explained = decisions["effect_differences"]
        exceptions = decisions["reference_outlier"]
        bars = report["footer_differences"]
        for code in {*explained.values(), *exceptions.values(), *bars.values(), "FK-01", "FK-45"}:
            self.assertIn(f"\n### {code}\n", register)
        self.assertEqual(set(report["results"]), {"80x25", "100x35"})
        for size, by_state in report["results"].items():
            self.assertEqual(set(by_state), states)
            matches = notices = unchanged_bars = 0
            differences, different_bars = set(), set()
            for name, row in by_state.items():
                with self.subTest(size=size, state=name):
                    self.assertEqual(set(row["effects"]), keys)
                    self.assertEqual(row["keys_pressed"], len(keys))
                    self.assertEqual(set(row["footers"]), set(LAYERS + PAIRS))
                    same = 0
                    for key, effect in row["effects"].items():
                        if isinstance(effect, str):
                            same += 1
                            pair = (effect,)
                        else:
                            pair = (effect["reference"], effect["candidate"])
                            self.assertNotEqual(*pair)
                            if pair == ("none", "notice"):
                                notices += 1
                            else:
                                differences.add(f"{name} {key}")
                        for value in pair:
                            self.assertRegex(value, r"^(none|exit|notice|title|footer|view|closed|"
                                             r"window \d+,\d+ \d+x\d+)$")
                    self.assertEqual(row["matching_keys"], same)
                    matches += same
                    for layer, footer in row["footers"].items():
                        if "same" in footer:
                            self.assertEqual(set(footer), {"same"})
                            unchanged_bars += 1
                        else:
                            self.assertNotEqual(footer["reference"], footer["candidate"])
                            different_bars.add(f"{name} {layer}")
                        for data in footer.values():
                            self.assertEqual(len(data["labels"]), 10 if size == "80x25" else 12)
            outliers = {k.removeprefix(size + " ") for k in exceptions if k.startswith(size + " ")}
            self.assertEqual(differences, set(explained) | outliers)
            self.assertEqual(different_bars, set(bars))
            summary = report["summary"][size]
            self.assertEqual(summary["chords"], len(keys) * len(states))
            self.assertEqual(summary["unchanged_inputs"], summary["chords"])
            self.assertEqual(summary["same_effect"], matches)
            self.assertEqual(summary["notice_only_in_hiewbie"], notices)
            self.assertEqual(summary["other_effect_differences"], len(differences))
            self.assertEqual(summary["footers"], len(states) * len(LAYERS + PAIRS))
            self.assertEqual(summary["same_footer"], unchanged_bars)


if __name__ == "__main__":
    unittest.main()
