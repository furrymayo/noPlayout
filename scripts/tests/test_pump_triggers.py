"""Tests for scripts/pump-triggers.py (ADR 0132): per-trigger pumps/spins from the renderer's
1 Hz `pump triggers` line, the spin lines, the active/standby split, the steady window and a
counter reset (a restarted renderer on the same slot).

The engine.log below is synthetic (the line formats are the renderer's, ADR 0132); it tests
the parser, not timing.

Run: python3 -m unittest discover -s scripts/tests -v
"""

import importlib.util
import json
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
SCRIPT = HERE.parent / "pump-triggers.py"


def load():
    spec = importlib.util.spec_from_file_location("pump_triggers", SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def stats(utc, pump_max_us):
    return (
        "noplayout-renderer: stats: paints 1, dropped 0, last paint 1 ms ago, probe seq 0, last probe "
        f"0 ms ago, begin-frames issued 60 (late max 10 us this second, collapsed 0), pump max {pump_max_us} us, "
        f"pumps deferred 0 forced 0, late lines suppressed 0 @{utc}\n"
    )


def trig(utc, slot, role, c, ru="off", sup=0):
    return (
        f"noplayout-renderer: pump triggers ({slot} {role}): hint+ {c[0]}/{c[1]}, hint0 {c[2]}/{c[3]}, "
        f"fallback {c[4]}/{c[5]}, probe {c[6]}/{c[7]} (pumps/spins of 9900 us or more since start), "
        f"hint round-up {ru}, spin lines suppressed {sup} @{utc}\n"
    )


class PumpTriggersTest(unittest.TestCase):
    def setUp(self):
        self.m = load()
        self.tmp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def write_row(self, name, text, report=None):
        row = self.root / "kit" / name
        row.mkdir(parents=True)
        (row / "engine.log").write_text(text)
        if report is not None:
            (row / "report.json").write_text(json.dumps(report))
        return row

    def test_steady_window_rates_split_and_spin_lines(self):
        t0 = 1_800_000_000_000
        log = ""
        # Page load: 30 s that the steady window drops (a 130 ms spin there must not count).
        log += "\x1b[2mnoplayout-renderer: pump spin (a): took 130981 us, trigger fallback, deferred 0 us by the guard @%d\n" % (t0 + 1000)
        log += stats(t0, 130981) + trig(t0, "a", "active", [0, 0, 10, 0, 1, 1, 0, 0])
        log += stats(t0, 50) + trig(t0, "b", "standby", [0, 0, 10, 0, 1, 0, 0, 0])
        # Steady: 30 s .. 150 s (2 minutes) on slot a: +4 hint+ spins, +2 hint0 spins.
        log += stats(t0 + 30_000, 900) + trig(t0 + 30_000, "a", "active", [100, 0, 1000, 0, 50, 1, 0, 0], ru="on")
        log += (
            "noplayout-renderer: pump spin (a): took 10002 us, trigger hint+ (hint 4 ms, started -300 us "
            "after asked+4 ms), deferred 0 us by the guard @%d\n" % (t0 + 40_000)
        )
        log += (
            "noplayout-renderer: pump spin (a): took 10010 us, trigger hint0 (hint 0 ms, started +7 us "
            "after asked+0 ms), deferred 12000 us by the guard @%d\n" % (t0 + 41_000)
        )
        log += "noplayout-renderer: late begin-frame: +5000 us after due @%d\n" % (t0 + 42_000)
        log += stats(t0 + 90_000, 10_001) + trig(t0 + 90_000, "a", "active", [150, 3, 2000, 1, 75, 1, 1, 0], ru="on")
        log += stats(t0 + 150_000, 10_030) + trig(t0 + 150_000, "a", "active", [200, 4, 3000, 2, 100, 1, 2, 0], ru="on", sup=3)
        log += stats(t0 + 150_000, 40) + trig(t0 + 150_000, "b", "standby", [0, 0, 600, 0, 100, 6, 0, 0])
        self.write_row("s1b-1080p59.94-A-tc-pacer+pin+hintceil", log, {
            "pass": True, "failures": [], "frames": 35964, "repeats": 0, "repeatCap": 3, "skips": 0,
            "eventsTotal": 0, "stepErrors": 0, "stepErrorsJudged": 0, "lagBandJudgedMs": 2.3,
            "lagBandLimitMs": 4.1708, "timecodeErrors": 0, "tears": 0, "keyMismatch": 0,
            "receiver": {"arrivalGaps": 0, "maxArrivalGapMs": 23.1, "alphaRoundTripErrors": 0},
        })
        streams, spins, late_bf, carried, seen = self.m.parse_engine_log(
            self.root / "kit" / "s1b-1080p59.94-A-tc-pacer+pin+hintceil" / "engine.log")
        self.assertTrue(seen)
        self.assertEqual(len(late_bf), 1)
        a = self.m.stream_summary(streams["a"])
        self.assertEqual(a["roles"], ["active"])
        self.assertEqual(a["roundUp"], ["off", "on"])
        self.assertEqual(a["minutes"], 2.0)
        self.assertEqual(a["byTrigger"]["hint+"], {
            "pumps": 100, "spins": 4, "spinsPerMin": 2.0, "pumpsPerMin": 50.0, "spinShare": 0.04})
        self.assertEqual(a["byTrigger"]["hint0"]["spins"], 2)
        self.assertEqual(a["byTrigger"]["fallback"]["spins"], 0)
        self.assertEqual(a["spinsPerMin"], 3.0)
        self.assertEqual((a["secondsWithSpin"], a["seconds"]), (2, 3))
        self.assertEqual(a["spinLinesSuppressed"], 3)
        sl = self.m.spin_summary([x for x in spins["a"] if x["utc"] - t0 >= 30_000])
        self.assertEqual(sl["hint+"]["hintMs"], {4: 1})
        self.assertEqual(sl["hint+"]["startVsHintUs"]["median"], -300)
        self.assertEqual(sl["hint0"]["deferredByGuard"], 1)
        self.assertNotIn("fallback", sl, "the page-load spin is outside the steady window")
        b = self.m.stream_summary(streams["b"])
        self.assertEqual(b["roles"], ["standby"])

    def test_a_restarted_renderer_sums_its_segments(self):
        t0 = 1_800_000_000_000
        log = trig(t0, "a", "active", [0] * 8)
        log += trig(t0 + 30_000, "a", "active", [10, 1, 0, 0, 0, 0, 0, 0])
        log += trig(t0 + 60_000, "a", "active", [20, 3, 0, 0, 0, 0, 0, 0])
        # restart: counters go back to zero
        log += trig(t0 + 61_000, "a", "active", [1, 0, 0, 0, 0, 0, 0, 0])
        log += trig(t0 + 90_000, "a", "active", [11, 2, 0, 0, 0, 0, 0, 0])
        self.write_row("s1b-1080p59.94-A-x", log)
        streams, *_ = self.m.parse_engine_log(self.root / "kit" / "s1b-1080p59.94-A-x" / "engine.log")
        s = self.m.stream_summary(streams["a"])
        # segment 1: 30 s..60 s = +10 pumps/+2 spins; segment 2: 61 s..90 s = +10/+2
        self.assertEqual(s["byTrigger"]["hint+"]["pumps"], 20)
        self.assertEqual(s["byTrigger"]["hint+"]["spins"], 4)
        self.assertIsNone(s["secondsWithSpinShare"], "no stats lines paired")

    def test_old_logs_without_trigger_lines_still_report_the_judge(self):
        self.write_row("s1b-1080p59.94-A-default", stats(1, 10_000), {"pass": False, "failures": ["repeats"], "repeats": 4})
        out = self.root / "o.json"
        import contextlib
        import io
        import sys
        argv = sys.argv
        sys.argv = ["pump-triggers.py", str(self.root / "kit"), "--json", str(out)]
        try:
            with contextlib.redirect_stdout(io.StringIO()) as buf:
                self.m.main()
        finally:
            sys.argv = argv
        d = json.loads(out.read_text())
        self.assertEqual(len(d["rows"]), 1)
        self.assertFalse(d["rows"][0]["triggerLines"])
        self.assertEqual(d["rows"][0]["judge"]["repeats"], 4)
        self.assertIn("(no trigger lines)", buf.getvalue())


if __name__ == "__main__":
    unittest.main()
