"""Tests for scripts/ci-conformance-notes.py (ADR 0180): the job-summary note on each FAIL row.

The engine logs are built from the renderer's actual stats/trigger format literal and the
engine's `channel format` line (both checked against the Rust source below); the numbers are
synthetic parser input, not timing measurements.

Run: python3 -m unittest discover -s scripts/tests -v
"""

import contextlib
import importlib.util
import io
import json
import pathlib
import re
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SCRIPT = HERE.parent / "ci-conformance-notes.py"
T0 = 1797250000000
NTSC = 'INFO noplayout_core::channels: channel format channel=1 width=1920 height=1080 rate="60000/1001"\n'
# The engine's launch line for a renderer (`noplayout_core::children`, checked below).
LAUNCHED = ('2026-12-14T16:06:23.522524Z  INFO noplayout_core::children: launched kind="renderer" '
            'pid=43765 exe=/x/noplayout-renderer\n')


def load():
    spec = importlib.util.spec_from_file_location("ci_conformance_notes", SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


notes_mod = load()


def rust_literal(prefix):
    source = (ROOT / "crates/noplayout-renderer/src/main.rs").read_text()
    literal = re.search(r'"' + re.escape(prefix) + r'(?:[^"\\]|\\.)*"', source, re.S)
    if literal is None:
        raise AssertionError(f"missing production log literal: {prefix}")
    return json.loads(re.sub(r"\\\n\s*", "", literal.group()))


TEMPLATE = rust_literal("noplayout-renderer: stats:")


def block(t, slot, role, paints, issued, late_us):
    """One renderer stats + pump-triggers pair, as the renderer writes it (one write(2))."""
    return TEMPLATE.format(
        paints, 0, 3, 10, issued, late_us, 0, 900, 1, 0, 0, t,
        slot, role, "hint+ 0/0, hint0 10/1, fallback 1/0, probe 0/0", 9900, "off", 0, t,
        last_probe_seq=5,
    )


def renderer(t0, seconds, paints_per_s, bf_per_s, late_us, slot="a", role="active", start=(0, 0)):
    """`seconds` + 1 stats blocks, one a second from `t0`, with the given per-second rates."""
    out, p, b = [], start[0], start[1]
    for i in range(seconds + 1):
        out.append(block(t0 + 1000 * i, slot, role, p, b, late_us))
        p += paints_per_s
        b += bf_per_s
    return "".join(out)


class Case:
    def __init__(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        (self.dir / "logs").mkdir()

    def log(self, name, text):
        (self.dir / "logs" / name).write_text(text)

    def report(self, rows):
        (self.dir / "report.json").write_text(json.dumps({"ok": False, "results": rows}))

    def notes(self, lane="macos-arm64"):
        return notes_mod.notes(str(self.dir), lane)


def row(name, failures, a=None, b=None):
    r = {"name": name, "failures": failures}
    if a is not None:
        r["windowUtcMs"] = [a, b]
    return r


def line_of(text, name):
    found = [l for l in text.splitlines() if l.startswith(f"- **FAIL** `{name}`")]
    assert len(found) == 1, text
    return found[0]


class NotesTest(unittest.TestCase):
    def case(self):
        c = Case()
        self.addCleanup(c.tmp.cleanup)
        return c

    def test_log_formats_match_the_rust_sources(self):
        lines = block(T0, "b", "active", 60, 120, 900).splitlines()
        self.assertEqual(len(lines), 2)
        m = notes_mod.STATS.search(lines[0])
        self.assertIsNotNone(m)
        self.assertEqual(m.groups(), ("60", "120", "900", str(T0)))
        self.assertEqual(notes_mod.TRIG.search(lines[1]).groups(), ("b", "active"))
        # The preview line is not the main stats line.
        preview = rust_literal("noplayout-renderer: preview stats:").format(30, 2, 15, 8, T0)
        self.assertIsNone(notes_mod.STATS.search(preview))
        # The engine's channel format line: message, then channel and rate fields.
        core = (ROOT / "crates/noplayout-core/src/channels.rs").read_text()
        self.assertRegex(
            core,
            r'channel = %spec\.id,[^;]*rate = format!\("\{\}/\{\}", spec\.format\.rate_num, '
            r'spec\.format\.rate_den\),\s*"channel format"',
        )
        self.assertEqual(notes_mod.FORMAT.search(NTSC).groups(), ("1", "60000", "1001"))
        # A renderer launch: the engine's tracing call and the renderer's startup line.
        children = (ROOT / "crates/noplayout-core/src/children.rs").read_text()
        self.assertIn('tracing::info!(kind, pid, exe = %spec.exe.display(), "launched");', children)
        self.assertIn('Kind::Renderer => "renderer",', children)
        self.assertIsNotNone(notes_mod.LAUNCH.search(LAUNCHED))
        startup = rust_literal("noplayout-renderer: channel ").format(1, "a", "156.0.31")
        self.assertIsNotNone(notes_mod.STARTUP.search(startup))

    def test_a_starved_case_is_labelled_and_stays_fail(self):
        c = self.case()
        # CI arm64 shape: 18 begin-frames and 7 paints a second, timer 120 ms late.
        c.log("conformance-0-000.log", NTSC + renderer(T0, 20, 7, 18, 120_000)
              + renderer(T0, 20, 1, 1, 0, slot="b", role="standby"))
        c.report([
            row("conformance/headline", [], T0 - 5000, T0 + 2000),
            row("conformance/scoreboard", ["a renderer recovery in two runs in a row"],
                T0 + 2000, T0 + 20_000),
        ])
        text = c.notes()
        line = line_of(text, "conformance/scoreboard")
        self.assertIn("renderer under real-time rate in this case", line)
        self.assertIn("frame clock median 18.0 of the channel's 59.94 begin-frames/s", line)
        self.assertIn("median 7.0 paints/s", line)
        # Stats lines T0+3000..T0+20000 report the 18 seconds wholly inside the window (the
        # T0+2000 line reports T0+1000..T0+2000); the timer is late in all of them.
        self.assertIn("50 ms or more late in 18 of 18 s (median 120 ms)", line)
        self.assertIn("K2g and recoveries are expected on this runner", line)
        self.assertIn("`a renderer recovery in two runs in a row`", text)
        # Passing rows get no line; the FAIL still reads FAIL.
        self.assertNotIn("conformance/headline", text)
        self.assertIn("still a FAIL", text)

    def test_a_real_time_renderer_is_not_explained_by_the_runner(self):
        c = self.case()
        # Linux shape: 59.94 begin-frames, 10 paints (the paint probe on a still page).
        c.log("case-kill-mid-intro-k1-021.log", NTSC + renderer(T0, 10, 10, 60, 100))
        c.report([row("recovery/kill-mid-intro-k1", ["play 10: 504"], T0, T0 + 10_000)])
        line = line_of(c.notes(), "recovery/kill-mid-intro-k1")
        self.assertIn("renderer kept real time in this case", line)
        self.assertIn("not explained by runner starvation", line)
        self.assertNotIn("expected on this runner", line)
        # 11 lines; the first reports the second before the window.
        self.assertIn("in 0 of 10 s", line)

    def test_the_verdict_threshold_is_ninety_percent_of_the_channel_rate(self):
        for bf, kind in [(53, "starved"), (54, "realtime")]:
            c = self.case()
            c.log("x-000.log", NTSC + renderer(T0, 6, 10, bf, 100))
            m = notes_mod.measure(notes_mod.load(str(c.dir))[0], [], (T0, T0 + 6000))
            self.assertEqual(notes_mod.verdict(m)[0], kind, bf)

    def test_a_50p_channel_is_judged_against_50(self):
        c = self.case()
        fmt = NTSC.replace("60000/1001", "50/1")
        c.log("x-000.log", fmt + renderer(T0, 6, 10, 48, 100))
        c.report([row("pixels/x", ["no frames dumped"], T0, T0 + 6000)])
        line = line_of(c.notes(), "pixels/x")
        self.assertIn("of the channel's 50.00", line)
        self.assertIn("kept real time", line)

    def test_only_the_rows_window_and_the_active_renderer_count(self):
        c = self.case()
        healthy = renderer(T0, 10, 10, 60, 100)
        starved = renderer(T0 + 20_000, 10, 7, 18, 120_000)
        # A standby that is starved inside the window does not decide the verdict.
        standby = renderer(T0, 10, 1, 18, 120_000, slot="b", role="standby")
        c.log("a-000.log", NTSC + healthy + starved)
        c.log("b-001.log", NTSC + standby)
        c.report([
            row("first", ["x"], T0, T0 + 10_000),
            row("second", ["y"], T0 + 20_000, T0 + 30_000),
        ])
        text = c.notes()
        self.assertIn("kept real time", line_of(text, "first"))
        self.assertIn("under real-time rate", line_of(text, "second"))

    def test_a_restarted_renderer_and_a_gap_are_not_rate_samples(self):
        c = self.case()
        # Slot a restarts (counters drop back), then stops writing for 10 s.
        text = (NTSC + renderer(T0, 3, 7, 18, 120_000, start=(5000, 9000))
                + renderer(T0 + 4000, 3, 7, 18, 120_000)
                + block(T0 + 17_000, "a", "active", 10_000, 10_000, 120_000))
        c.log("a-000.log", text)
        seconds = notes_mod.load(str(c.dir))[0]
        rated = [s for s in seconds if s["bf"] is not None]
        self.assertEqual(len(rated), 6)
        self.assertTrue(all(abs(s["bf"] - 18) < 1e-9 for s in rated))

    def test_a_broken_pair_is_dropped(self):
        c = self.case()
        stats, trig = block(T0, "a", "active", 0, 0, 0).splitlines(keepends=True)
        stats2, trig2 = block(T0 + 1000, "a", "active", 7, 18, 0).splitlines(keepends=True)
        # Something between the stats line and its trigger line: that second is dropped.
        c.log("a-000.log", NTSC + stats + trig + stats2 + "INFO something else\n" + trig2)
        self.assertEqual(len(notes_mod.load(str(c.dir))[0]), 1)

    def test_no_stats_in_the_window_gives_no_verdict(self):
        c = self.case()
        c.log("a-000.log", NTSC + renderer(T0, 10, 7, 18, 120_000))
        c.report([row("negative/status", ["status 500"], T0 + 60_000, T0 + 70_000)])
        line = line_of(c.notes(), "negative/status")
        self.assertIn("no note: 0 renderer second(s)", line)
        self.assertNotIn("expected on this runner", line)

    def test_one_rate_sample_gives_no_verdict_and_two_do(self):
        # Review t_f6d3ec67 N-1: the two-sample minimum is enforced, not just the zero case.
        c = self.case()
        c.log("a-000.log", NTSC + renderer(T0, 1, 7, 18, 120_000)
              + renderer(T0 + 10_000, 2, 7, 18, 120_000))
        c.report([
            row("one", ["f"], T0, T0 + 1000),
            row("two", ["g"], T0 + 10_000, T0 + 12_000),
        ])
        text = c.notes()
        self.assertIn("no note: 1 renderer second(s)", line_of(text, "one"))
        self.assertNotIn("expected on this runner", line_of(text, "one"))
        self.assertIn("under real-time rate", line_of(text, "two"))

    def test_a_second_that_straddles_the_case_start_does_not_count(self):
        # Review t_f6d3ec67 S-1: a slow predecessor, then a healthy 1.2 s case. The stats line at
        # +100 ms reports -900..+100, mostly the previous case: only +100..+1100 is this case's.
        c = self.case()
        c.log("a-000.log", NTSC + block(T0 - 900, "a", "active", 0, 0, 120_000)
              + block(T0 + 100, "a", "active", 7, 22, 100)
              + block(T0 + 1100, "a", "active", 17, 82, 100))
        c.report([row("short", ["f"], T0, T0 + 1200)])
        m = notes_mod.measure(notes_mod.load(str(c.dir))[0], [], (T0, T0 + 1200))
        self.assertEqual((m["n"], m["bf"]), (1, 60))
        self.assertEqual(notes_mod.verdict(m)[0], "no-data")
        self.assertNotIn("expected on this runner", line_of(c.notes(), "short"))

    def test_adjacent_cases_never_share_a_second(self):
        c = self.case()
        c.log("a-000.log", NTSC + renderer(T0, 10, 10, 60, 100))
        seconds = notes_mod.load(str(c.dir))[0]
        first = notes_mod.measure(seconds, [], (T0, T0 + 5000))
        second = notes_mod.measure(seconds, [], (T0 + 5000, T0 + 10_000))
        # Ten rated seconds in all; the one ending at the shared boundary is the first case's.
        self.assertEqual((first["n"], second["n"]), (5, 5))
        self.assertEqual((first["late_n"], second["late_n"]), (5, 5))
        # A host stall belongs to the case it ended in.
        stalls = [(T0 + 5000, 300)]
        self.assertEqual(notes_mod.measure(seconds, stalls, (T0, T0 + 5000))["stalls"], 1)
        self.assertEqual(notes_mod.measure(seconds, stalls, (T0 + 5000, T0 + 10_000))["stalls"], 0)

    def test_a_replacement_renderer_is_never_paired_with_the_dead_one(self):
        # Review t_f6d3ec67 S-2: the replacement's counters equal or pass the dead process's, so
        # counters alone can't see the restart. Every launch marker the log can carry ends it:
        # the engine's launch line, the renderer's startup line, and that line cut by another
        # process's write (as in CI's real logs).
        cut = ("noplayout-renderer: channel 1 slot 2026-12-14T16:05:17.329798Z  INFO "
               "noplayout_core::monitor: monitor source connected channel=\"1\" source=Preview\n")
        # The engine's launch line as CI keeps it: tracing's ANSI colours inside the line.
        coloured = ("\x1b[2m2026-12-14T16:06:14.097568Z\x1b[0m \x1b[32m INFO\x1b[0m "
                    "\x1b[2mnoplayout_core::children\x1b[0m\x1b[2m:\x1b[0m launched "
                    "\x1b[3mkind\x1b[0m\x1b[2m=\x1b[0m\"renderer\" \x1b[3mpid\x1b[0m\x1b[2m=\x1b[0m43433\n")
        markers = [LAUNCHED, coloured, "noplayout-renderer: channel 1 slot a up on CEF 156.0.31\n", cut]
        for marker in markers:
            for first in [(10, 60), (20, 120)]:
                c = self.case()
                c.log("a-000.log", NTSC + block(T0, "a", "active", 10, 60, 100) + marker
                      + block(T0 + 2000, "a", "active", *first, 100)
                      + block(T0 + 3000, "a", "active", first[0] + 10, first[1] + 60, 100))
                c.report([row("recovery/x", ["f"], T0, T0 + 3000)])
                m = notes_mod.measure(notes_mod.load(str(c.dir))[0], [], (T0, T0 + 3000))
                self.assertEqual((m["n"], m["bf"]), (1, 60), (marker, first))
                self.assertEqual(notes_mod.verdict(m)[0], "no-data", (marker, first))
                self.assertNotIn("expected on this runner", line_of(c.notes(), "recovery/x"))

    def test_a_launch_on_one_slot_costs_the_other_slot_one_sample_only(self):
        c = self.case()
        healthy = renderer(T0, 4, 10, 60, 100).splitlines(keepends=True)
        # Slot a stays up; the engine launches a renderer (slot b) between its 2nd and 3rd lines.
        c.log("a-000.log", NTSC + "".join(healthy[:4]) + LAUNCHED + "".join(healthy[4:]))
        seconds = notes_mod.load(str(c.dir))[0]
        self.assertEqual(len([s for s in seconds if s["bf"] is not None]), 3)
        self.assertTrue(all(s["bf"] == 60 for s in seconds if s["bf"] is not None))

    def test_a_log_without_a_channel_rate_gives_no_verdict(self):
        c = self.case()
        c.log("a-000.log", renderer(T0, 5, 7, 18, 120_000))
        c.report([row("x", ["f"], T0, T0 + 5000)])
        line = line_of(c.notes(), "x")
        self.assertIn("no verdict, the channel rate is not in the engine log", line)
        self.assertIn("frame clock median 18.0 begin-frames/s", line)

    def test_a_row_without_a_window_says_so(self):
        c = self.case()
        c.log("a-000.log", NTSC + renderer(T0, 5, 7, 18, 120_000))
        c.report([row("old", ["f"]), {"name": "bad", "failures": ["f"], "windowUtcMs": [5, 1]}])
        text = c.notes()
        self.assertIn("no time window", line_of(text, "old"))
        self.assertIn("no time window", line_of(text, "bad"))

    def test_host_stalls_in_the_window_are_counted(self):
        c = self.case()
        c.log("a-000.log", NTSC + renderer(T0, 5, 7, 18, 120_000))
        c.log("host-stalls.log", f"{T0 - 1000} 400\n{T0 + 1000} 150\n{T0 + 2000} 362\n")
        c.report([row("x", ["f"], T0, T0 + 5000)])
        self.assertIn("2 harness host stall(s) up to 362 ms", line_of(c.notes(), "x"))

    def test_missing_report_or_no_fails_never_raises(self):
        c = self.case()
        self.assertIn("cannot read report.json", c.notes())
        (c.dir / "report.json").write_text("{not json")
        self.assertIn("cannot read report.json", c.notes())
        c.report([row("ok-row", [], T0, T0 + 1)])
        self.assertIn("No FAIL rows", c.notes())
        with tempfile.TemporaryDirectory() as empty:
            self.assertIn("cannot read report.json", notes_mod.notes(empty))

    def test_failure_text_is_one_short_safe_line(self):
        c = self.case()
        c.report([row("x`y", ["first `line`\nsecond line" + "z" * 400], T0, T0 + 1)])
        text = c.notes()
        self.assertIn("`x'y`", text)
        self.assertIn("`first 'line'`", text)
        self.assertNotIn("second line", text)
        long = self.case()
        long.report([row("x", ["a" * 400], T0, T0 + 1)])
        quoted = [l for l in long.notes().splitlines() if l.startswith("  - ")][0]
        self.assertLessEqual(len(quoted), notes_mod.QUOTE_MAX + 6)

    def test_main_prints_markdown_and_exits_0(self):
        c = self.case()
        c.report([row("x", ["f"], T0, T0 + 1)])
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = notes_mod.main([str(c.dir), "--lane", "macos-x64", "--title", "(pin)"])
        self.assertEqual(code, 0)
        self.assertTrue(out.getvalue().startswith("### Conformance FAIL notes, macos-x64 (pin)\n"))


if __name__ == "__main__":
    unittest.main()
