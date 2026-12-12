#!/usr/bin/env python3
# SPDX-License-Identifier: MIT

import importlib.util
import sys
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("probe_retrowin32_win32_trace.py")
SPEC = importlib.util.spec_from_file_location("probe_retrowin32_win32_trace", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
probe = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = probe
SPEC.loader.exec_module(probe)


class Retrowin32Win32TraceTests(unittest.TestCase):
    def test_trace_parser_keeps_call_order_and_duplicates(self):
        stderr = "noise\nHIEWBIE_WIN32_TRACE\t26001234\tGetProcessHeap\nHIEWBIE_WIN32_TRACE\t00401234\tHeapAlloc\nHIEWBIE_WIN32_TRACE\t26005678\tHeapAlloc\n"
        self.assertEqual(
            probe.parse_trace(stderr),
            [
                (0x26001234, "GetProcessHeap"),
                (0x00401234, "HeapAlloc"),
                (0x26005678, "HeapAlloc"),
            ],
        )

    def test_missing_or_empty_trace_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no valid"):
            probe.parse_trace("ordinary stderr")
        with self.assertRaisesRegex(ValueError, "invalid"):
            probe.parse_trace("HIEWBIE_WIN32_TRACE\t\n")

    def test_contract_lines_distinguish_edit_and_no_edit(self):
        accepted = probe.required_lines(probe.POLICIES["accept"])
        canceled = probe.required_lines(probe.POLICIES["cancel"])
        self.assertEqual(accepted[-1], "staged bytes match the expected patch")
        self.assertEqual(canceled[-1], "staged bytes match the original document")


if __name__ == "__main__":
    unittest.main()
