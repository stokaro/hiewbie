"""Real-process regressions for the Unix PTY harness's ownership boundary."""

from __future__ import annotations

import io
import json
import os
from pathlib import Path
import select
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock

if os.name == "posix":
    import pty
    import termios

import pty_smoke
from terminal_screen import TerminalScreen


MOCK_EDITOR = """
import json
import os
from pathlib import Path
import select
import signal
import sys
import termios
import time
import tty

original = termios.tcgetattr(0)
Path("process.json").write_text(json.dumps({
    "pid": os.getpid(), "sid": os.getsid(0), "pgrp": os.getpgrp(),
}))
tty.setraw(0)
os.write(1, b"\\x1b[?1049h\\x1b[?2004h\\x1b[?25l")
command = os.read(0, 1)
if command in (b"c", b"w"):
    os.write(1, b"Staging block output 8/8")
    if command == b"c":
        time.sleep(0.4)
        temporary = Path("staged.bin")
        temporary.write_bytes(b"ABCDABCD")
        temporary.replace("extract.bin")
    command = os.read(0, 1)
if command == b"u":
    os.write(1, b"\\x1b[2;14H0052\\x1b[25;75HTrunc")
    assert os.read(0, 1) == b"\\x1b"
    os.write(1, b"\\x1b[0 q")
    time.sleep(0.5)
    os.write(1, b"\\x1b[2;16H41\\x1b[25;75HQuit ")
    command = os.read(0, 1)
if command == b"v":
    os.write(1, b"Input visible")
    time.sleep(0.4)
    os.write(1, b"Preview ready")
    command = os.read(0, 1)
if command == b"l":
    os.write(1, b"Analyze 10%")
    time.sleep(0.6)
    os.write(1, b"\x1b[1mthird\x1b[0m.bin")
    command = os.read(0, 1)
if command == b"e":
    os.write(1, b"\x1b[2J\x1b[1;1HELF logical section")
    time.sleep(0.6)
    os.write(1, b"\x1b[3;5H45 4C 46\x1b[3;14H20 44 41 54 41")
    command = os.read(0, 1)
if command == b"r":
    os.write(1, b"Processing...")
    for step in range(150):
        if select.select([0], [], [], 0.02)[0]:
            command = os.read(0, 1)
            break
        os.write(1, b"Progress ")
    if command == b"q":
        os.write(1, b"Scan canceled")
    else:
        os.write(1, b"Scan completed")
if command == b"h":
    os.write(1, b"\x1b[2J" + b"x" * 8192)
    command = os.read(0, 1)
if command == b"1":
    draft = command
    while not draft.endswith(b"Z"):
        draft += os.read(0, 1)
    assert draft == b"100000001\\t1\\tZ"
    os.write(1, b"\x1b[10;9H100000001\x1b[12;9H1")
    if select.select([0], [], [], 0.5)[0]:
        raise AssertionError("Enter arrived before the replacement was drawn")
    os.write(1, b"\x1b[14;9HZ")
    assert os.read(0, 1) == b"\\r"
    time.sleep(0.5)
    os.write(1, b"Checking decoder context")
    command = os.read(0, 1)
if command == b"t":
    os.write(1, b"\x1b[1;1HChecking decoder context")
    os.write(1, b"\x1b[1;1HIndex")
    os.write(1, b"\x1b[1;1HReview ready            ")
    command = os.read(0, 1)
if command == b"p":
    temporary = Path("staged.bin")
    temporary.write_bytes(b"ABCDABCD")
    temporary.replace("extract.bin")
    os.write(1, b"Finishing block export\\x1b[39m\\x1b[49m\\x1b[59m\\x1b[0m")
    time.sleep(0.15)
    os.write(1, b"Published block export\\x1b[39m\\x1b[49m\\x1b[59m\\x1b[0m")
    time.sleep(0.2)
    os.write(1, b"Back in viewer\\x1b[39m\\x1b[49m\\x1b[59m\\x1b[0m")
    command = os.read(0, 1)
if command == b"\\x1b" and os.read(0, 4) == b"[20~":
    os.write(1, b"\\x1b[0 q")
    temporary = Path("staged.bin")
    temporary.write_bytes(b"ABCDABCD")
    temporary.replace("extract.bin")
    time.sleep(0.4)
    os.write(1, b"Quit")
    command = os.read(0, 1)
if command == b"!":
    os.kill(os.getpid(), signal.SIGTERM)
if command == b"s":
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    time.sleep(60)
if RESTORE:
    termios.tcsetattr(0, termios.TCSANOW, original)
os.write(1, b"\\x1b[?25h\\x1b[?2004l\\x1b[?1049l")
if command == b"d":
    time.sleep(0.35)
if command == b"x":
    # Finish before the normal cleanup deadline but after the test's limit.
    time.sleep(2)
sys.exit(EXIT_CODE)
"""


class TerminalScreenTests(unittest.TestCase):
    def test_reference_list_pastes_the_filter_then_waits_for_the_form(self) -> None:
        with tempfile.TemporaryDirectory() as root, mock.patch.object(pty_smoke, "PtySession") as pty:
            session = pty.return_value.__enter__.return_value
            session.output = b""
            pty_smoke.reference_navigation_return(Path("editor"), Path(root) / "references")
        session.send.assert_any_call(
            pty_smoke.F1 + b"/\x1b[200~analysis.reference-list\x1b[201~\r",
            mock.ANY,
            expect_output=b"raw_pointers",
        )

    def test_hex_key_fallbacks_submit_each_command_id_in_one_paste(self) -> None:
        with tempfile.TemporaryDirectory() as root, mock.patch.object(pty_smoke, "PtySession") as pty:
            session = pty.return_value.__enter__.return_value
            pty_smoke.later_hex_keys(Path("editor"), Path(root) / "rows")
        for command in (b"navigate.offset-relative", b"view.align-hex-row", b"block.shift-forward"):
            with self.subTest(command=command):
                session.send.assert_any_call(
                    pty_smoke.F1 + b"/\x1b[200~" + command + b"\x1b[201~\r", mock.ANY,
                )

    def test_extension_filter_arrives_in_one_paste_before_enter(self) -> None:
        self.assertEqual(
            pty_smoke.extension_command_keys("pattern-list.find"),
            pty_smoke.F1 + b"/\x1b[200~extension.pattern-list.find\x1b[201~\r",
        )

    def test_form_wait_skips_an_old_match_and_applies_partial_redraws_once(self) -> None:
        session = pty_smoke.PtySession(Path("editor"), Path("file"), "delayed command form")
        session.deadline = time.monotonic() + 2
        session.output.extend(b"Enter the path of a file")
        start = len(session.output)
        session.output.extend(b"Filter extension.pattern-list.")
        chunks = iter((b"find", b"\x1b[2J\x1b[2;", b"4HEnter the path ", b"of a file"))

        def read(_wait):
            session.output.extend(next(chunks))

        with mock.patch.object(session, "read_available", side_effect=read), \
                mock.patch.object(session, "poll_editor", return_value=None), \
                mock.patch.object(TerminalScreen, "feed", autospec=True, side_effect=TerminalScreen.feed) as feed:
            screen = session.wait_for_screen("Enter the path of a file", "missing form", start=start)
        self.assertEqual(screen.lines()[1].strip(), "Enter the path of a file")
        self.assertEqual(b"".join(call.args[1] for call in feed.call_args_list), session.output[start:])

    def test_fragmented_differential_redraw_preserves_exact_screen_cells(self) -> None:
        screen = TerminalScreen(80, 25)
        redraw = (
            b"\x1b[?1049h\x1b[2J\x1b[2;14H\x1b[38;5;14mEB"
            b"\x1b[2;17H\x1b[39m00\x1b[2;20HC3"
        )
        for value in redraw:
            screen.feed(bytes([value]))
        self.assertTrue(screen.contains("EB 00 C3"))
        self.assertEqual(screen.lines()[1][13:21], "EB 00 C3")

    def test_alternate_screen_transition_discards_stale_matches(self) -> None:
        screen = TerminalScreen(20, 3)
        screen.feed(b"OLD MATCH\x1b[?1049h\x1b[2;1HNEW MATCH")
        self.assertFalse(screen.contains("OLD MATCH"))
        self.assertTrue(screen.contains("NEW MATCH"))

    def test_cached_rows_follow_erase_and_scroll(self) -> None:
        screen = TerminalScreen(4, 2)
        screen.feed(b"AB\r\nCD")
        self.assertEqual(screen.lines(), ("AB  ", "CD  "))
        screen.feed(b"\r\nEF")
        self.assertEqual(screen.lines(), ("CD  ", "EF  "))
        screen.feed(b"\x1b[2K")
        self.assertEqual(screen.lines(), ("CD  ", "    "))
        screen.feed(b"\x1b[2J")
        self.assertEqual(screen.lines(), ("    ", "    "))


class FileRecordingTests(unittest.TestCase):
    def test_demo_directory_uses_synthetic_names_and_removes_only_owned_fixtures(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            parent = Path(temporary)
            existing = parent / "hiewbie-files-demo"
            existing.mkdir()
            saved = existing / "keep.bin"
            saved.write_bytes(b"existing")
            with pty_smoke.file_recording_workspace(parent) as demo:
                self.assertEqual(demo.name, "hiewbie-files-demo-1")
                (demo / "session.bin").write_bytes(b"fixture")
            self.assertFalse(demo.exists())
            self.assertEqual(saved.read_bytes(), b"existing")

    def test_redaction_keeps_a_border_width_and_joins_a_split_path(self) -> None:
        directory = "/tmp/tmpabcdef0123"
        border = "\u255a\u2550\u2550" + directory + "\u2550\u2550\u255d  shadow"
        redacted = pty_smoke.redact_directory(border, directory)
        self.assertEqual(len(redacted), len(border))
        self.assertTrue(redacted.endswith("\u2550\u255d  shadow"))
        self.assertIn("\u2550<fixture>\u2550", redacted)
        self.assertEqual(
            pty_smoke.redact_directory("saved " + directory + "/names.h", directory),
            "saved <fixture>/names.h",
        )
        events = [[0.0, "o", "\u2550" + directory[:7]], [0.1, "o", directory[7:] + "\u2550"]]
        joined = "".join(text for _, _, text in pty_smoke.sanitized_events(events, directory))
        self.assertEqual(joined, pty_smoke.redact_directory("\u2550" + directory + "\u2550", directory))


@unittest.skipUnless(os.name == "posix", "Unix controlling-terminal semantics required")
class ShardTests(unittest.TestCase):
    def shard_calls(self, index: int, total: int) -> list[str]:
        """The scenarios that one part runs of a replay with five."""
        calls: list[str] = []

        def first(binary):
            calls.append("first")
            return ["event"]

        def outer(binary):
            calls.append("outer")
            return scenarios["first"](binary)

        def helper(value):
            calls.append("helper")

        scenarios = {"first": first, "outer": outer, "helper": helper}
        report = io.StringIO()
        with mock.patch.object(sys, "stdout", report):
            pty_smoke.keep_shard(scenarios, index, total)
            self.addCleanup(sys.stdout.close)
            for name in ("first", "outer", "first", "first", "outer"):
                before = len(calls)
                events = scenarios[name]("binary")
                self.assertEqual(events, ["event"] if len(calls) > before else [])
            print("PASS: a line of main")
            # A function without `binary` is not a scenario.
            scenarios["helper"]("value")
        self.assertEqual(calls.pop(), "helper")
        names = [line.split()[1] for line in report.getvalue().splitlines()]
        # A scenario inside another one runs with its caller.
        self.assertEqual("".join(names).replace("outer", "outerfirst"), "".join(calls))
        return names

    def test_shards_together_run_every_scenario_once(self) -> None:
        for total in (1, 2, 3, 6):
            ran = [self.shard_calls(index, total) for index in range(total)]
            self.assertEqual(sorted(sum(ran, [])), ["first"] * 3 + ["outer"] * 2)

    def test_a_failed_shard_fails_the_replay(self) -> None:
        for codes, expected in (((0, 0), 0), ((0, 1), 1), ((-9, 0), 1)):
            processes = [mock.Mock(**{"wait.return_value": code, "poll.return_value": code}) for code in codes]
            argv = ["pty_smoke.py", "--binary", sys.executable, "--jobs", "2"]
            with (
                mock.patch.object(sys, "argv", argv),
                mock.patch.object(sys, "stderr"),
                mock.patch.object(pty_smoke.subprocess, "Popen", side_effect=processes) as start,
            ):
                self.assertEqual(pty_smoke.main(), expected)
            self.assertEqual([call.args[0][-2:] for call in start.call_args_list], [["--shard", "0/2"], ["--shard", "1/2"]])

    def test_a_shard_takes_no_other_selection(self) -> None:
        for extra in (["--shard", "2/2"], ["--shard", "0/2", "--only-annotations"], ["--jobs", "2", "--shard", "0/2"], ["--jobs", "0"]):
            argv = ["pty_smoke.py", "--binary", sys.executable, *extra]
            with mock.patch.object(sys, "argv", argv), mock.patch.object(sys, "stderr"), self.assertRaises(SystemExit):
                pty_smoke.main()


class PtyLifecycleTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="hiewbie-pty-test-")
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)

    def session(self, *, exit_code: int = 0, restore: bool = True) -> pty_smoke.PtySession:
        script = self.directory / "mock-editor.py"
        script.write_text(f"EXIT_CODE = {exit_code!r}\nRESTORE = {restore!r}\n" + MOCK_EDITOR)
        # Python accepts the harness's `-- <fixture>` arguments without a shell.
        return pty_smoke.PtySession(Path(sys.executable), script, self.id(), editor_options=())

    def test_replay_does_not_inherit_the_callers_extension_catalog(self) -> None:
        config = self.directory / "config"
        extension = config / "hiewbie/extensions/block-sum.hxe"
        extension.parent.mkdir(parents=True)
        example = Path(__file__).resolve().parents[1] / "examples/plugins/block-sum/block-sum.hxe"
        extension.write_bytes(example.read_bytes())

        def check_profile(_binary: Path, root: Path) -> None:
            current = Path(os.environ["XDG_CONFIG_HOME"])
            self.assertEqual(current.parent, root)
            self.assertNotEqual(current, Path(os.environ["XDG_STATE_HOME"]))
            self.assertFalse((current / "hiewbie/extensions").exists())

        argv = ["pty_smoke.py", "--binary", sys.executable, "--only-requirements"]
        with (
            mock.patch.dict(os.environ, XDG_CONFIG_HOME=str(config)),
            mock.patch.object(sys, "argv", argv),
            mock.patch.object(pty_smoke, "requirement_replay", side_effect=check_profile) as replay,
        ):
            self.assertEqual(pty_smoke.main(), 0)
            replay.assert_called_once()
        self.assertEqual(extension.read_bytes(), example.read_bytes())

    def process_info(self) -> dict:
        return json.loads((self.directory / "process.json").read_text())

    def output_blocked_owner(self) -> pty_smoke.PtySession:
        """Create a session owner whose output exceeds the PTY queue capacity."""
        session = pty_smoke.PtySession(Path(sys.executable), self.directory / "unused", self.id())
        session.master, session.slave = pty.openpty()
        os.set_blocking(session.master, False)
        session.process = subprocess.Popen(
            [
                sys.executable,
                "-c",
                "import os\npending = b'x' * 131072\n"
                "while pending:\n    pending = pending[os.write(1, pending):]\n",
            ],
            stdin=session.slave,
            stdout=session.slave,
            stderr=session.slave,
            preexec_fn=pty_smoke.child_session,
            close_fds=True,
        )
        self.addCleanup(session.close)
        return session

    def test_normal_reap_captures_output_instead_of_blocking_its_owner(self) -> None:
        session = self.output_blocked_owner()
        self.assertEqual(session.wait_for_supervisor(2.0, capture=True), 0)
        self.assertEqual(session.output, b"x" * 131072)

    def test_failure_cleanup_drains_without_retriggering_the_output_limit(self) -> None:
        session = self.output_blocked_owner()
        session.output.extend(b"y" * pty_smoke.MAX_OUTPUT_BYTES)
        session.close()
        self.assertEqual(session.process.returncode, 0)
        self.assertEqual(len(session.output), pty_smoke.MAX_OUTPUT_BYTES)

    def test_owner_survives_editor_until_exact_terminal_inspection(self) -> None:
        with self.session() as session:
            child = self.process_info()
            self.assertNotEqual(child["pid"], child["sid"])
            self.assertEqual(child["sid"], session.process.pid)
            self.assertEqual(child["pgrp"], session.process.pid)
            session.send(b"q", "exit mock editor", expect_exit=True)
            self.assertEqual(session.poll_editor(), 0)
            self.assertIsNone(session.process.poll(), "terminal owner exited before validation")
            session.verify_termios_restored()
            self.assertEqual(termios.tcgetattr(session.slave), session.original_termios)
            session.finish()
            self.assertEqual(session.process.returncode, 0)

    def test_intentional_crash_reaps_the_editor_and_its_owner(self) -> None:
        with self.session() as session:
            session.crash_editor()
            self.assertEqual(session.editor_returncode, -signal.SIGKILL)
            self.assertEqual(session.process.returncode, 0)

    def test_delayed_nonzero_editor_exit_is_captured_after_terminal_output(self) -> None:
        with self.session(exit_code=7) as session:
            session.send(b"d", "delayed nonzero mock exit", expect_exit=True)
            self.assertEqual(session.poll_editor(), 7)
            with self.assertRaisesRegex(pty_smoke.SmokeFailure, "editor exit 0, received 7"):
                session.finish()

    def test_old_restoration_cannot_start_a_new_exit_wait(self) -> None:
        with self.session() as session, mock.patch.object(pty_smoke, "ACTION_SECONDS", 0.25):
            session.output.extend(pty_smoke.LEAVE_ALTERNATE_SCREEN)
            with self.assertRaisesRegex(pty_smoke.SmokeFailure, "action deadline expired"):
                session.send(b"w", "wait without leaving the screen", expect_exit=True)

    def test_restoration_still_requires_status_within_explicit_and_session_limits(self) -> None:
        for explicit in (True, False):
            with self.subTest(explicit=explicit), self.session() as session:
                if not explicit:
                    session.deadline = time.monotonic() + 0.5
                with self.assertRaisesRegex(pty_smoke.SmokeFailure, "exit deadline expired"):
                    session.send(b"x", "stall after restoration", expect_exit=True,
                                 action_seconds=0.5 if explicit else None)
                output = session.output[session.last_action_output_start:]
                self.assertIn(pty_smoke.LEAVE_ALTERNATE_SCREEN, output)
                self.assertIsNone(session.poll_editor())

    def test_delayed_block_commit_outlives_quiet_output(self) -> None:
        destination = self.directory / "extract.bin"
        for existing in (False, True):
            with self.subTest(existing=existing):
                if existing:
                    destination.write_bytes(b"ABCD")
                with self.session() as session:
                    session.send(b"c", "confirm delayed block commit", commit_path=destination)
                    self.assertEqual(destination.read_bytes(), b"ABCDABCD")
                    session.send(b"q", "exit after commit", expect_exit=True)
                    session.finish()

    def test_commit_wait_outlives_the_ordinary_action_deadline(self) -> None:
        destination = self.directory / "extract.bin"
        destination.write_bytes(b"ABCD")
        with mock.patch.object(pty_smoke, "ACTION_SECONDS", 0.35):
            with self.session() as session:
                with self.assertRaisesRegex(pty_smoke.SmokeFailure, "waiting for terminal output"):
                    session.send(pty_smoke.F9, "wait for the slow save as an ordinary action",
                                 expect_output=b"Quit")
            destination.write_bytes(b"ABCD")
            with self.session() as session:
                start = len(session.output)
                session.send(pty_smoke.F9, "save past the ordinary deadline", commit_path=destination)
                self.assertEqual(destination.read_bytes(), b"ABCDABCD")
                self.assertIn(b"Quit", session.output[start:])
                session.send(b"q", "exit after the slow commit", expect_exit=True)
                session.finish()

    def test_hex_discard_waits_for_the_restored_cells_after_cursor_reset(self) -> None:
        with self.session() as session:
            session.send(b"u", "draw a Unicode OEM edit", expect_output=b"Trunc")
            session.discard_hex_edit("discard the Unicode word")
            screen = TerminalScreen(80, 25)
            screen.feed(session.output)
            self.assertEqual(screen.lines()[1][13:17], "0041")
            self.assertEqual(screen.lines()[24][74:78], "Quit")
            session.send(b"q", "leave the viewer", expect_exit=True)
            session.finish()

    def test_action_waits_for_preview_after_an_earlier_redraw(self) -> None:
        with self.session() as session:
            session.send(b"v", "wait for delayed preview", expect_output=b"Preview ready")
            self.assertIn(b"Input visiblePreview ready", session.output)
            session.send(b"q", "exit after preview", expect_exit=True)
            session.finish()

    def test_markers_drawn_after_the_quiet_window_are_awaited(self) -> None:
        with self.session() as session:
            before = len(session.output)
            session.send(b"l", "switch files while Analyze draws first")
            self.assertNotIn(b"third", session.output[before:])
            session.wait_for_markers(
                before, (b"Analyze", b"third.bin"), lambda marker: f"missing {marker!r}", strip_sgr=True
            )
            session.send(b"q", "exit after the late title", expect_exit=True)
            session.finish()

    def test_pane_contents_drawn_after_the_title_are_awaited_on_screen(self) -> None:
        with self.session() as session:
            session.send(b"e", "open a pane whose bytes follow its title", expect_output=b"ELF logical section")
            screen = session.wait_for_screen("45 4C 46 20 44 41 54 41", "missing pane bytes")
            self.assertEqual(screen.lines()[2][4:27], "45 4C 46 20 44 41 54 41")
            session.send(b"q", "exit after the pane bytes", expect_exit=True)
            session.finish()

    def test_a_marker_that_never_arrives_fails_with_its_description(self) -> None:
        # Time only the wait: starting and reaping the editor took over three
        # seconds on a hosted macOS x86_64 runner.
        waited = []
        with self.assertRaisesRegex(pty_smoke.SmokeFailure, "missing b'never drawn'"):
            with self.session() as session:
                before = len(session.output)
                session.send(b"l", "draw the late title", expect_output=b"third")
                started = time.monotonic()
                try:
                    session.wait_for_markers(
                        before, (b"third", b"never drawn"), lambda marker: f"missing {marker!r}"
                    )
                finally:
                    waited.append(time.monotonic() - started)
        self.assertLess(waited[0], pty_smoke.ACTION_SECONDS + 1.0)

    def test_action_can_send_input_while_progress_keeps_redrawing(self) -> None:
        with self.session() as session:
            session.send(
                b"r", "start a scan", expect_output=b"Processing...", wait_for_quiet=False
            )
            session.send(b"q", "cancel before the scan completes", expect_exit=True)
            self.assertIn(b"Scan canceled", session.output)
            self.assertNotIn(b"Scan completed", session.output)
            session.finish()

    def test_action_returns_on_its_first_output_while_progress_keeps_redrawing(self) -> None:
        with self.session() as session:
            session.send(b"r", "start a scan without a marker", wait_for_quiet=False)
            session.send(b"q", "cancel before the scan completes", expect_exit=True)
            self.assertIn(b"Scan canceled", session.output)
            self.assertNotIn(b"Scan completed", session.output)
            session.finish()

    def test_progress_window_can_be_canceled_before_output_goes_quiet(self) -> None:
        with self.session() as session:
            self.assertTrue(session.shows_window(b"r", "start a scan", "Processing...", "Scan completed"))
            session.send(b"q", "cancel in the window", expect_exit=True)
            self.assertIn(b"Scan canceled", session.output)
            self.assertNotIn(b"Scan completed", session.output)
            session.finish()

    def test_cold_patch_waits_for_the_replacement_before_preparation(self) -> None:
        with mock.patch.object(pty_smoke, "ACTION_SECONDS", 0.35):
            with self.session() as session:
                pty_smoke.prepare_cold_iso_patch(session)
                self.assertIn(b"Z", session.output[:session.last_action_output_start])
                self.assertIn(b"Checking decoder context", session.output[session.last_action_output_start:])
                session.send(b"q", "exit after preparation", expect_exit=True, action_seconds=2.0)
                session.finish()

    def test_transient_differential_frame_is_observed_within_one_pty_read(self) -> None:
        with self.session() as session:
            session.send(b"t", "draw and replace a transient frame", wait_for_quiet=False)
            lines, _caret = session.wait_until(
                lambda rows, _position: any("Indexing decoder context" in row for row in rows),
                "transient indexing frame was not observed",
                wait_for_quiet=False,
                observe_transitions=True,
            )
            self.assertTrue(any("Indexing decoder context" in row for row in lines))
            session.send(b"q", "exit after transient frame", expect_exit=True)
            session.finish()

    def test_transient_frame_only_snapshots_the_last_action_byte_by_byte(self) -> None:
        with self.session() as session:
            session.send(b"h", "draw a long earlier action")
            session.send(b"t", "draw and replace a transient frame", wait_for_quiet=False)
            snapshots = 0
            original_lines = TerminalScreen.lines

            def counted_lines(screen: TerminalScreen) -> tuple[str, ...]:
                nonlocal snapshots
                snapshots += 1
                return original_lines(screen)

            with mock.patch.object(TerminalScreen, "lines", counted_lines):
                lines, _caret = session.wait_until(
                    lambda rows, _position: any("Indexing decoder context" in row for row in rows),
                    "transient indexing frame was not observed",
                    wait_for_quiet=False,
                    observe_transitions=True,
                )
            self.assertTrue(any("Indexing decoder context" in row for row in lines))
            self.assertLess(snapshots, 500)
            session.send(b"q", "exit after transient frame", expect_exit=True)
            session.finish()

    def test_commit_waits_for_the_editor_redraw_after_inode_replacement(self) -> None:
        destination = self.directory / "extract.bin"
        destination.write_bytes(b"ABCD")
        with self.session() as session:
            session.send(b"p", "replace before the editor has reconciled", commit_path=destination)
            self.assertEqual(destination.read_bytes(), b"ABCDABCD")
            self.assertIn(b"Finishing block export", session.output)
            self.assertIn(b"Published block export", session.output)
            self.assertIn(b"Back in viewer", session.output)
            session.send(b"q", "exit after the completion frame", expect_exit=True)
            session.finish()

    def test_f9_waits_for_view_mode_after_a_quiet_commit(self) -> None:
        destination = self.directory / "extract.bin"
        destination.write_bytes(b"ABCD")
        with self.session() as session:
            start = len(session.output)
            session.send(pty_smoke.F9, "save before a quiet verification phase", commit_path=destination)
            self.assertEqual(destination.read_bytes(), b"ABCDABCD")
            self.assertIn(b"Quit", session.output[start:])
            session.send(b"q", "exit after the view frame", expect_exit=True)
            session.finish()

    def test_unreplaced_destination_cannot_satisfy_commit_wait(self) -> None:
        destination = self.directory / "extract.bin"
        destination.write_bytes(b"ABCD")
        with self.session() as session:
            with self.assertRaisesRegex(
                pty_smoke.SmokeFailure, "waiting for the committed file"
            ):
                session.send(b"w", "stage without committing",
                             commit_path=destination, action_seconds=0.35)
            self.assertEqual(destination.read_bytes(), b"ABCD")
            session.send(b"q", "exit after failed commit wait", expect_exit=True)
            session.finish()

    def test_signal_exit_keeps_the_original_negative_returncode(self) -> None:
        with self.session() as session:
            session.send(b"!", "signal mock editor", expect_exit=True)
            self.assertEqual(session.poll_editor(), -signal.SIGTERM)
            with self.assertRaisesRegex(
                pty_smoke.SmokeFailure, f"editor exit 0, received {-signal.SIGTERM}"
            ):
                session.finish()

    def test_missing_termios_restoration_still_fails(self) -> None:
        with self.session(restore=False) as session:
            session.send(b"q", "exit without restoring raw mode", expect_exit=True)
            with self.assertRaisesRegex(pty_smoke.SmokeFailure, "termios attributes"):
                session.finish()

    def test_observational_read_rejects_unexpected_input(self) -> None:
        with self.session() as session:
            session.send(b"q", "exit mock editor", expect_exit=True)
            os.write(session.master, b"unexpected\n")
            ready, _, _ = select.select([session.slave], [], [], 1.0)
            self.assertTrue(ready, "fixture input did not reach the canonical queue")
            with self.assertRaisesRegex(pty_smoke.SmokeFailure, "unexpected input remained"):
                session.verify_termios_restored()

    def test_supervisor_keeps_the_editor_for_a_longer_session_deadline(self) -> None:
        # A 4 GiB save on macOS outlived the default deadline; the supervisor
        # ended the editor before its session deadline and sent no status.
        status_reader, status_writer = os.pipe()
        release_reader, release_writer = os.pipe()
        # The supervisor closes its own ends of both pipes.
        self.addCleanup(os.close, status_reader)
        self.addCleanup(os.close, release_writer)
        editor = [sys.executable, "-c", "import time; time.sleep(0.6)"]
        result: list[int] = []
        with (
            mock.patch.object(pty_smoke, "SESSION_SECONDS", 0.1),
            mock.patch.object(pty_smoke, "SUPERVISOR_GRACE_SECONDS", 0.0),
        ):
            supervisor = threading.Thread(target=lambda: result.append(
                pty_smoke.supervise_editor(status_writer, release_reader, 3.0, editor)
            ))
            supervisor.start()
            status = os.read(status_reader, 4)
            os.write(release_writer, b"V")
            supervisor.join(5.0)
        self.assertEqual(struct.unpack("!i", status)[0], 0)
        self.assertEqual(result, [0])

    def test_action_timeout_terminates_and_reaps_a_stubborn_editor(self) -> None:
        session = self.session()
        started = time.monotonic()
        with self.assertRaisesRegex(pty_smoke.SmokeFailure, "action deadline expired"):
            with session:
                child = self.process_info()
                session.send(b"s", "stall while ignoring SIGTERM", action_seconds=0.25)
        self.assertLess(time.monotonic() - started, 5.0)
        self.assertIsNotNone(session.process.poll())
        with self.assertRaises(ProcessLookupError):
            os.kill(child["pid"], 0)


if __name__ == "__main__":
    unittest.main()
