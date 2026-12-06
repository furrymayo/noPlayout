"""Tests for scripts/rejudge-d039.py (ADR 0110; re-review round 2, R4): the D-038/D-040/D-044
exceptions apply ONLY to the exact first-air row (1920 x 1080, mode A, 60000/1001, first air,
macOS arm64 judge); every other identity is re-judged as written from the observations, never
by keeping a report's earlier relaxed failure list.

The identity mutations below are deliberately synthetic (a retained two-repeat report with its
geometry, label, mode, rate, bar or judge host changed): they test the re-judge's identity
handling, not new timing evidence. The genuine D-043 rows stay as they were judged.

Run: python3 -m unittest discover -s scripts/tests -v
"""

import copy
import gzip
import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
SCRIPT = HERE.parent / "rejudge-d039.py"
RESULTS = HERE.parent.parent / "docs" / "spikes" / "results"
# Dec 6 D-043 (two repeats, whole-row band 34.5 ms, between-events band 1.718 ms): PASS (partial).
DEC6 = RESULTS / "m2-fixup-20261205" / "d043-receiver-m4mini-20261206T144517Z"
# Dec 5 run 3 D-043 (0 repeats, whole-row band 2.31675 ms): PASS.
DEC5 = RESULTS / "d043-receiver-m4mini-20261205T161702Z"

spec = importlib.util.spec_from_file_location("rejudge_d039", SCRIPT)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

A5994 = {"mode": "A", "rate": "60000/1001"}


def report(prefix):
    return json.loads(pathlib.Path(f"{prefix}-report.json").read_text())


def with_geometry(rep, size):
    v = copy.deepcopy(rep)
    if size is None:
        v.pop("receiver", None)
    else:
        v["receiver"]["width"], v["receiver"]["height"] = size
    return v


def cli(*args):
    return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True, check=True).stdout


class GenuineRowsKeepTheirVerdicts(unittest.TestCase):
    def test_dec6_two_repeats_passes_partial_exactly(self):
        with tempfile.TemporaryDirectory() as d:
            csv = pathlib.Path(d) / "frames.csv"
            csv.write_bytes(gzip.decompress(pathlib.Path(f"{DEC6}-frames.csv.gz").read_bytes()))
            j = m.rejudge(A5994, report(DEC6), "dec6", str(csv))
        self.assertTrue(j["d038"])
        self.assertEqual((j["repeats"], j["cap"], j["fails"]), (2, 3, []))
        self.assertTrue(j["exact"])
        self.assertAlmostEqual(j["lo"], 1.718, places=3)
        self.assertEqual(j["verdict"], "PASS (partial, D-038)")

    def test_dec5_run3_passes(self):
        with tempfile.TemporaryDirectory() as d:
            csv = pathlib.Path(d) / "frames.csv"
            csv.write_bytes(gzip.decompress(pathlib.Path(f"{DEC5}-frames.csv.gz").read_bytes()))
            j = m.rejudge(A5994, report(DEC5), "dec5", str(csv))
        self.assertEqual((j["repeats"], j["fails"]), (0, []))
        self.assertAlmostEqual(j["band"], 2.31675, places=5)
        self.assertEqual(j["verdict"], "PASS")

    def test_dec5_run3_also_passes_strict(self):
        # 0 repeats, 0 skips, whole-row band inside the limit: strict cannot make it fail.
        for size in [(3840, 2160), None]:
            j = m.rejudge(A5994, with_geometry(report(DEC5), size), "dec5-strict")
            self.assertFalse(j["d038"])
            self.assertEqual(j["verdict"], "PASS", size)


class WithheldExceptionRecomputesStrict(unittest.TestCase):
    """The reviewer's control: the relaxed two-repeat report under any other identity FAILS."""

    def assert_strict_fail(self, j, why):
        self.assertFalse(j["d038"], why)
        self.assertEqual(j["cap"], 0, why)
        self.assertIn("repeats", j["fails"], why)
        self.assertIn("lagBand", j["fails"], why)  # whole-row 34.5 ms > 4.17 ms
        self.assertIn("stepErrors", j["fails"], why)  # D-044 not applied: every step error counts
        self.assertEqual(j["verdict"], "FAIL", why)

    def test_geometry(self):
        rep = report(DEC6)
        for name, size in [("uhd", (3840, 2160)), ("720p", (1280, 720)), ("unknown", None), ("hd-ish", (1920, 1088))]:
            self.assert_strict_fail(m.rejudge(A5994, with_geometry(rep, size), f"synthetic-{name}"), name)

    def test_label_contradicting_received_geometry(self):
        self.assert_strict_fail(m.rejudge({**A5994, "label": "2160p59.94"}, report(DEC6), "x"), "label 2160p vs 1080 frames")

    def test_mode_rate_bar_and_host(self):
        rep = report(DEC6)
        for row in [{"mode": "B", "rate": "60000/1001"}, {"mode": "A", "rate": "60/1"}, {"mode": "A", "rate": "50/1"},
                    {"mode": "A", "rate": "30000/1001"}]:
            j = m.rejudge(row, rep, "synthetic")
            self.assertFalse(j["d038"], row)
            self.assertIn("repeats", j["fails"], row)
            self.assertEqual(j["verdict"], "FAIL", row)
        zero = copy.deepcopy(rep)
        zero["repeatBar"] = "zero"
        self.assert_strict_fail(m.rejudge(A5994, zero, "bar-zero"), "repeatBar zero")
        for host in ["linux-x64", "windows-x64", "macos-x64"]:
            self.assert_strict_fail(m.rejudge(A5994, rep, "host", judge_host=host), host)

    def test_strict_with_frames_csv_uses_the_csv_counters(self):
        with tempfile.TemporaryDirectory() as d:
            csv = pathlib.Path(d) / "frames.csv"
            csv.write_bytes(gzip.decompress(pathlib.Path(f"{DEC6}-frames.csv.gz").read_bytes()))
            j = m.rejudge(A5994, with_geometry(report(DEC6), (3840, 2160)), "uhd", str(csv))
        self.assert_strict_fail(j, "uhd with frames.csv")
        self.assertAlmostEqual(j["lo"], 34.5, delta=0.1)

    def test_other_failures_are_kept(self):
        rep = with_geometry(report(DEC5), None)
        rep["failures"] = ["timecode"]
        j = m.rejudge(A5994, rep, "x")
        self.assertEqual(j["fails"], ["timecode"])

    def test_mode_b_fractional_skips_undecidable_fails_closed(self):
        rep = copy.deepcopy(report(DEC5))
        rep["skips"], rep["skipAt"], rep["lagSteps"] = 1, [500], []
        j = m.rejudge({"mode": "B", "rate": "60000/1001"}, rep, "b")
        self.assertIn("skips?", j["fails"])
        self.assertEqual(j["verdict"], "FAIL")


class Cli(unittest.TestCase):
    def test_cli_report_identity(self):
        with tempfile.TemporaryDirectory() as d:
            for name, size in [("hd", (1920, 1080)), ("uhd", (3840, 2160)), ("unknown", None)]:
                p = pathlib.Path(d) / f"{name}.json"
                p.write_text(json.dumps(with_geometry(report(DEC6), size)))
                out = cli("--report", str(p), "--label", f"synthetic-{name}")
                if name == "hd":
                    self.assertIn("undecided (needs frames.csv)", out)  # report-only D-040 bound
                else:
                    self.assertRegex(out, r"PASS → FAIL \|")
                    self.assertIn("D-038 exception withheld", out)
            p = pathlib.Path(d) / "hd.json"
            out = cli("--report", str(p), "--judge-host", "linux-x64")
            self.assertRegex(out, r"PASS → FAIL \|")
            self.assertIn("judge host linux-x64", out)
            out = cli("--report", str(p), "--label", "s1b-2160p59.94-A-qos")
            self.assertRegex(out, r"PASS → FAIL \|")

    def test_self_test(self):
        self.assertIn("self-test ok", cli("--self-test"))


if __name__ == "__main__":
    unittest.main()
