"""Offline checks for the macOS sampler, runnable on any platform."""
import os
import unittest
from unittest.mock import patch

import memory


class MemoryTests(unittest.TestCase):
    def test_responsible_helpers_and_descendants(self):
        exe = "/Applications/Cadence.app/Contents/MacOS/cadence"
        table = {
            101: (1, exe),
            102: (1, "/System/Library/WebKit"),
            103: (101, "codex"),
            104: (103, "git"),
            105: (1, "/System/Unrelated"),
        }
        with patch("os.getpid", return_value=106):
            self.assertEqual(memory.roots("cadence", table), [101])
            self.assertEqual(
                memory.group(table, lambda p: 101 if p == 102 else p, 101, []),
                {101: "app", 102: "helpers", 103: "providers", 104: "tools"},
            )
            with self.assertRaisesRegex(ValueError, "attribute"):
                memory.group(table, lambda p: -1, 101, [])

    def test_explicit_root_cannot_select_a_helper_or_another_app(self):
        exe = "/Applications/T3 Code (Beta).app/Contents/MacOS/T3 Code (Beta)"
        table = {1: (0, exe), 2: (1, exe), 3: (0, exe)}
        self.assertEqual(memory.roots("t3", table), [1, 3])
        self.assertEqual(memory.roots("t3", table, 3), [3])
        self.assertEqual(memory.roots("t3", table, 2), [])
        self.assertEqual(memory.roots("cadence", table, 3), [])

    def test_sampler_is_excluded(self):
        pid = os.getpid()
        with self.assertRaisesRegex(ValueError, "Sampler belongs"):
            memory.group({pid: (1, "app")}, lambda p: p, pid, [])

    def test_combined_requires_matching_deduplicated_summary(self):
        rows = "App [1]: Footprint: 100 B\nHelper [2]: Footprint: 80 B\n"
        report = rows + "Summary Footprint: 150 B\n"
        members = {1: "app", 2: "helpers"}
        self.assertEqual(memory.parse(report, members)["bytes"]["combined"], 150)
        with self.assertRaisesRegex(ValueError, "summary"):
            memory.parse(rows, members)
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            memory.parse(report, {1: "app", 3: "helpers"})

    def test_compare_requires_distinct_matching_runs_and_separation(self):
        reports = [
            dict(app=app, launch=i, scenario="idle", system=["OS", "arch"],
                 interval=1, tail=5, samples=[0] * 15, notes=[],
                 settled_mib=dict(app=i, helpers=0, providers=0, tools=0, combined=i),
                 sampled_peak_mib=10)
            for i, app in enumerate(["cadence"] * 3 + ["t3"] * 3)
        ]

        def compare():
            with patch("memory.Path.read_text", side_effect=map(memory.json.dumps, reports)):
                return memory.compare(["report"] * 6)

        self.assertEqual(compare()["notes"], [])
        reports[2]["settled_mib"]["combined"] = 3
        self.assertEqual(compare()["assessment"], "inconclusive")
        reports[2]["scenario"] = "solo"
        with self.assertRaisesRegex(ValueError, "differ"):
            compare()
        reports[2]["launch"] = 1
        with self.assertRaisesRegex(ValueError, "distinct"):
            compare()


if __name__ == "__main__":
    unittest.main()
