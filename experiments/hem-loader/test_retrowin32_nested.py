"""Unit checks for the retrowin32 nested-callback trace validator."""

import unittest

from probe_retrowin32_nested import EXPECTED, validate


class NestedCallbackTraceTests(unittest.TestCase):
    def test_exact_trace_passes(self):
        self.assertEqual(validate("\n".join(EXPECTED) + "\n", 0), EXPECTED)

    def test_missing_proof_or_failed_guest_is_rejected(self):
        with self.assertRaises(ValueError):
            validate("\n".join(EXPECTED[:-1]) + "\n", 0)
        with self.assertRaises(ValueError):
            validate("\n".join(EXPECTED) + "\n", 1)


if __name__ == "__main__":
    unittest.main()
