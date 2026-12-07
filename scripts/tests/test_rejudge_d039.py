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
    # A coherent synthetic geometry: the receiver's frames and its alpha reference (round 4 reads
    # both; a mutation of one alone is a contradiction, tested in IdentityAssertionsAreComplete).
    v = copy.deepcopy(rep)
    if size is None:
        v.pop("receiver", None)
    else:
        v["receiver"]["width"], v["receiver"]["height"] = size
        if isinstance(v["receiver"].get("alphaRoundTripReference"), dict):
            v["receiver"]["alphaRoundTripReference"]["size"] = f"{size[0]}x{size[1]}"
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


class ContradictoryIdentityIsStrict(unittest.TestCase):
    """Round-3 amendment (R4), the reviewer's synthetic mutations of the retained Dec 6 report and
    its real frames.csv (t_6d1aa9d9 `identity_controls.py`): every piece of identity evidence must
    agree with the row judged, or the exception is withheld and the row fails. Not hardware
    evidence. On 76eae28 the first three returned D-038 / cap 3 / no failures / PASS (partial)."""

    def judged(self, rep, row=A5994, label="synthetic"):
        with tempfile.TemporaryDirectory() as d:
            csv = pathlib.Path(d) / "frames.csv"
            csv.write_bytes(gzip.decompress(pathlib.Path(f"{DEC6}-frames.csv.gz").read_bytes()))
            return m.rejudge(row, rep, label, str(csv), "macos-arm64")

    def assert_identity_fail(self, j, flag, why):
        self.assertFalse(j["d038"], why)
        self.assertEqual(j["cap"], 0, why)
        self.assertIn("repeats", j["fails"], why)
        self.assertIn(flag, j["fails"], why)
        self.assertEqual(j["verdict"], "FAIL", why)
        self.assertTrue(any("identity contradicts itself" in n for n in j["notes"]), why)

    def test_resolution_flag_false(self):
        rep = copy.deepcopy(report(DEC6))
        rep["receiver"]["resolutionOk"] = False
        j = self.judged(rep)
        self.assert_identity_fail(j, "resolution", "resolutionOk false")

    def test_observed_rate_contradicts_the_judged_rate(self):
        for mutate in ({"rateNum": 50, "rateDen": 1, "frameRateOk": False}, {"rateNum": 50, "rateDen": 1},
                       {"frameRateOk": False}, {"rateNum": 60, "rateDen": 1}):
            rep = copy.deepcopy(report(DEC6))
            rep["receiver"].update(mutate)
            self.assert_identity_fail(self.judged(rep), "frameRate", mutate)

    def test_two_labels_contradict_even_when_the_row_label_resolves(self):
        j = self.judged(report(DEC6), {**A5994, "label": "1080p59.94"}, "synthetic-2160p59.94")
        self.assert_identity_fail(j, "rowIdentity", "row label 1080p vs file label 2160p")

    def test_a_label_naming_another_rate(self):
        for lbl in ("1080p50", "1080p60", "1080p29.97", "1080p25"):
            j = self.judged(report(DEC6), {**A5994, "label": lbl}, "synthetic")
            self.assert_identity_fail(j, "rowIdentity", lbl)

    def test_an_inconsistent_failure_list_cannot_hide_the_flags(self):
        # The report's own failure list says nothing about the contradicting flags.
        rep = copy.deepcopy(report(DEC6))
        rep["receiver"].update(resolutionOk=False, frameRateOk=False)
        rep["failures"], rep["pass"] = [], True
        j = self.judged(rep)
        self.assertIn("resolution", j["fails"])
        self.assertIn("frameRate", j["fails"])
        self.assertEqual(j["verdict"], "FAIL")

    def test_consistent_identity_keeps_the_genuine_rows(self):
        # Controls: consistent flags, rate and labels keep the Dec 6 partial and the Dec 5 pass.
        j = self.judged(report(DEC6), {**A5994, "label": "1080p59.94"}, "S1b 1080p60000 A tc-pacer+pin")
        self.assertTrue(j["d038"])
        self.assertEqual(j["verdict"], "PASS (partial, D-038)")

    def test_cli_contradicting_label_and_rate(self):
        with tempfile.TemporaryDirectory() as d:
            p = pathlib.Path(d) / "rate.json"
            rep = copy.deepcopy(report(DEC6))
            rep["receiver"].update(rateNum=50, rateDen=1, frameRateOk=False)
            p.write_text(json.dumps(rep))
            out = cli("--report", str(p), "--label", "synthetic")
            self.assertRegex(out, r"PASS → FAIL \|")
            self.assertIn("frameRate", out)
            self.assertIn("identity contradicts itself", out)
            p = pathlib.Path(d) / "hd.json"
            p.write_text(json.dumps(report(DEC6)))
            out = cli("--report", str(p), "--label", "synthetic-1080p50")
            self.assertRegex(out, r"PASS → FAIL \|")
            self.assertIn("rowIdentity", out)


class IdentityAssertionsAreComplete(unittest.TestCase):
    """Round-4 amendment (R4), re-review t_f2eb1a1e `identity_round3.py`: every identity assertion
    the kit writes is reconciled before the exception is selected — the row's `requestedSize` /
    `receivedSize` (ADR 0111), the receiver's alpha reference size/rate, an unsupported raster
    token (explicit unknown geometry, not \"unlabelled\") and an explicit mode token in a label
    (`<lines>p<rate> <mode>` / `s1b-<lines>p<rate>-<mode>-<variant>`). Synthetic metadata mutations
    of the retained Dec 6 report and its real frames.csv; not hardware evidence. On cf4064d the
    first four returned D-038 / cap 3 / no failures / PASS (partial)."""

    HEALTHY = {**A5994, "label": "1080p59.94", "requestedSize": "1920x1080", "receivedSize": "1920x1080"}

    def judged(self, row, label=None, rep=None):
        rep = copy.deepcopy(report(DEC6)) if rep is None else rep
        if label is None:
            label = f"S1b {row.get('label', '')} {row.get('mode')} probe"
        with tempfile.TemporaryDirectory() as d:
            csv = pathlib.Path(d) / "frames.csv"
            csv.write_bytes(gzip.decompress(pathlib.Path(f"{DEC6}-frames.csv.gz").read_bytes()))
            return m.rejudge(row, rep, label, str(csv), "macos-arm64")

    def assert_identity_fail(self, j, why, *flags):
        self.assertFalse(j["d038"], why)
        self.assertEqual(j["cap"], 0, why)
        self.assertIn("repeats", j["fails"], why)
        for flag in ("rowIdentity",) + flags:
            self.assertIn(flag, j["fails"], why)
        self.assertEqual(j["verdict"], "FAIL", why)
        self.assertTrue(any("identity contradicts itself" in n for n in j["notes"]), why)

    def assert_withheld_strict(self, j, why):
        self.assertFalse(j["d038"], why)
        self.assertEqual(j["cap"], 0, why)
        self.assertIn("repeats", j["fails"], why)
        self.assertEqual(j["verdict"], "FAIL", why)
        self.assertTrue(any("D-038 exception withheld" in n for n in j["notes"]), why)

    def test_healthy_hd_with_every_assertion_still_passes_partial(self):
        for label in (None, "S1b 1080p59.94 A tc-pacer+pin", "s1b-1080p59.94-A-qos", "1080p60000 A"):
            j = self.judged(self.HEALTHY, label)
            self.assertTrue(j["d038"], label)
            self.assertEqual((j["cap"], j["fails"]), (3, []), label)
            self.assertEqual(j["verdict"], "PASS (partial, D-038)", label)

    def test_requested_uhd_received_hd(self):
        row = {**self.HEALTHY, "requestedSize": "3840x2160"}
        self.assert_identity_fail(self.judged(row), "requested UHD, received HD", "resolution")

    def test_received_size_uhd_vs_receiver_hd(self):
        row = {**self.HEALTHY, "receivedSize": "3840x2160"}
        self.assert_identity_fail(self.judged(row), "row receivedSize UHD vs receiver HD", "resolution")

    def test_unsupported_raster_is_explicit_unknown_not_unlabelled(self):
        row = {**self.HEALTHY, "label": "1440p59.94"}
        self.assert_identity_fail(self.judged(row), "1440p label vs receiver HD")
        # Alone (a dump-style report with no receiver geometry and no sizes) it still withholds.
        rep = copy.deepcopy(report(DEC6))
        rep.pop("receiver")
        j = self.judged({**A5994, "label": "1440p59.94"}, "x", rep)
        self.assert_withheld_strict(j, "1440p label alone")
        self.assertIsNone(j["geometry"])

    def test_labelled_mode_contradicts_row_mode(self):
        self.assert_identity_fail(self.judged({**self.HEALTHY, "label": "1080p59.94 B"}), "row label mode B vs row A")
        self.assert_identity_fail(self.judged(self.HEALTHY, "s1b-1080p59.94-B-qos"), "file label mode B vs row A")
        self.assert_identity_fail(self.judged(self.HEALTHY, "S1b 1080p59.94 C qos"), "unknown mode token")

    def test_descriptive_text_is_not_a_mode_assertion(self):
        for label in ("1080p59.94 tc-pacer+pin", "reference run B", "S1b 1080p59.94 Bravo", "d043-receiver-report.json"):
            j = self.judged({**self.HEALTHY}, label)
            self.assertEqual(j["verdict"], "PASS (partial, D-038)", label)

    def test_malformed_or_empty_sizes_are_not_discarded(self):
        for field, value in (("requestedSize", "3840X2160x"), ("requestedSize", "abc"), ("receivedSize", "0x0"),
                             ("requestedSize", ""), ("receivedSize", "1920 x 1080")):
            row = {**self.HEALTHY, field: value}
            self.assert_identity_fail(self.judged(row), f"{field}={value!r} vs receiver HD")
        rep = copy.deepcopy(report(DEC6))
        rep.pop("receiver")
        j = self.judged({**A5994, "requestedSize": "abc"}, "x", rep)
        self.assert_withheld_strict(j, "malformed requestedSize alone")

    def test_absent_legacy_fields_are_not_invented(self):
        # Pre-ADR 0111 rows have no sizes; the kit writes `receivedSize: null` when nothing arrived.
        for row in ({**A5994, "label": "1080p60000"}, {**self.HEALTHY, "receivedSize": None}):
            j = self.judged(row)
            self.assertEqual(j["verdict"], "PASS (partial, D-038)", row)

    def test_kit_geometry_mismatch_and_alpha_reference(self):
        self.assert_identity_fail(self.judged({**self.HEALTHY, "invalid": "geometry mismatch"}), "kit invalid")
        for key, value in (("size", "3840x2160"), ("rate", "50"), ("size", "bogus")):
            rep = copy.deepcopy(report(DEC6))
            rep["receiver"]["alphaRoundTripReference"][key] = value
            self.assert_identity_fail(self.judged(self.HEALTHY, None, rep), f"alpha reference {key}={value}")

    def test_cli_all_rows_and_report(self):
        cases = {
            "healthy": {},
            "requested-uhd": {"requestedSize": "3840x2160"},
            "received-uhd": {"receivedSize": "3840x2160"},
            "label-1440p": {"label": "1440p59.94"},
            "label-mode-b": {"label": "1080p59.94 B"},
        }
        with tempfile.TemporaryDirectory() as d:
            csv = gzip.decompress(pathlib.Path(f"{DEC6}-frames.csv.gz").read_bytes())
            for name, fields in cases.items():
                row = {**self.HEALTHY, "variant": "probe", **fields, "report": report(DEC6)}
                fixture = pathlib.Path(d) / f"{name}.json"
                fixture.write_text(json.dumps({"s1b": [row]}))
                rowdir = pathlib.Path(d) / f"s1b-{row['label'].replace(' ', '_')}-A-probe"
                rowdir.mkdir(exist_ok=True)
                (rowdir / "frames.csv").write_bytes(csv)
                out = cli(str(fixture), "--frames-dir", d, "--all-rows")
                if name == "healthy":
                    self.assertIn("PASS → PASS (partial, D-038)", out)
                else:
                    self.assertRegex(out, r"PASS → FAIL \|", name)
                    self.assertIn("rowIdentity", out, name)
            p = pathlib.Path(d) / "dec6.json"
            p.write_text(json.dumps(report(DEC6)))
            framespath = pathlib.Path(d) / "frames.csv"
            framespath.write_bytes(csv)
            out = cli("--report", str(p), "--frames", str(framespath), "--label", "1080p59.94 B")
            self.assertRegex(out, r"PASS → FAIL \|")
            self.assertIn("rowIdentity", out)
            out = cli("--report", str(p), "--frames", str(framespath), "--label", "1080p59.94 A")
            self.assertIn("PASS → PASS (partial, D-038)", out)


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
