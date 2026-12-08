#!/usr/bin/env python3
"""Keyboard-kit window wait, live-permission probe and driver.log diagnostics (mini keys run 2026-12-07)."""
import contextlib
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))
import show_keys as keys  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]


def ok(stdout=""):
    return subprocess.CompletedProcess([], 0, stdout, "")


def err(stderr):
    return subprocess.CompletedProcess([], 1, "", stderr)


class WindowWaitTests(unittest.TestCase):
    def setUp(self):
        self.pid = patch.object(keys, "APP_PID", 4242)
        self.pid.start()
        self.sleep = patch.object(keys.time, "sleep")
        self.sleep.start()

    def tearDown(self):
        self.pid.stop()
        self.sleep.stop()

    def test_waits_until_process_window_and_front_then_passes(self):
        results = [err("Can't get application process 1 whose unix id = 4242. (-1728)"),
                   ok("0"), ok("1"), ok("99"), ok("1"), ok("4242")]
        out = io.StringIO()
        with patch.object(keys.subprocess, "run", side_effect=results) as run, contextlib.redirect_stdout(out):
            keys.wait_for_window(timeout=60)
        self.assertEqual(run.call_count, 6)
        self.assertIn("PASS noPlayout window is open and in front", out.getvalue())

    def test_timeout_names_the_part_that_never_happened(self):
        cases = ((err("(-1728)"), keys.WINDOW_UNREACHABLE), (ok("0"), keys.WINDOW_MISSING))
        for result, wanted in cases:
            with self.subTest(wanted=wanted), patch.object(keys.subprocess, "run", return_value=result), \
                    patch.object(keys.time, "monotonic", side_effect=[0, 0, 31]):
                with self.assertRaises(keys.OperatorFailure) as failure:
                    keys.wait_for_window(timeout=30)
                self.assertEqual(str(failure.exception), wanted)
        with patch.object(keys.subprocess, "run", side_effect=[ok("1"), ok("77")]), \
                patch.object(keys.time, "monotonic", side_effect=[0, 31]):
            with self.assertRaises(keys.OperatorFailure) as failure:
                keys.wait_for_window(timeout=30)
            self.assertEqual(str(failure.exception), keys.WINDOW_NOT_FRONT)

    def test_permission_refusal_stops_at_once_with_restart_hint(self):
        with patch.object(keys.subprocess, "run", return_value=err("x (-25211)")) as run:
            with self.assertRaises(keys.OperatorFailure) as failure:
                keys.wait_for_window(timeout=30)
        self.assertEqual(run.call_count, 1)
        self.assertIn("Cmd-Q", str(failure.exception))

    def test_dry_run_sends_nothing(self):
        with patch.object(keys, "DRY", True), \
                patch.object(keys.subprocess, "run", side_effect=AssertionError("OS call in dry-run")):
            keys.wait_for_window()


class DiagnosticsTests(unittest.TestCase):
    def test_raw_stderr_goes_to_driver_log_only_when_enabled(self):
        for enabled in (False, True):
            errors = io.StringIO()
            with self.subTest(enabled=enabled), patch.object(keys, "DIAG_STDERR", enabled), \
                    patch.object(keys.subprocess, "run", return_value=err("36:109: execution error: odd (-1700)")), \
                    contextlib.redirect_stderr(errors):
                with self.assertRaises(keys.OperatorFailure) as failure:
                    keys.apple("ignored")
            # The FAIL line carries macOS's own error text, without the script offsets.
            self.assertIn("(macOS said: odd (-1700))", str(failure.exception))
            self.assertNotIn("36:109", str(failure.exception))
            self.assertEqual("36:109: execution error: odd (-1700)" in errors.getvalue(), enabled)

    def test_key_reads_the_frontmost_pid_in_parentheses(self):
        # Mini keys run 2026-12-07: `whose frontmost is true is not PID` parsed as
        # `frontmost is (true is not PID)` and failed with -1700 at step 1.
        sources = []
        with patch.object(keys, "APP_PID", 4242), patch.object(keys, "apple", side_effect=sources.append):
            keys.key(text="1")
        self.assertIn("set frontPid to unix id of (first application process whose frontmost is true)", sources[0])
        self.assertIn("if frontPid is not 4242 then", sources[0])
        self.assertNotIn("is true is not", sources[0])

    def test_driver_waits_for_the_window_before_step_one(self):
        source = (ROOT / "scripts/lib/show-driver.py").read_text()
        wait, step = source.index("keys.wait_for_window()"), source.index('print(f"STEP {n}/30')
        self.assertLess(wait, step)
        self.assertLess(source.index("keys.DIAG_STDERR = True"), wait)


class PreflightTests(unittest.TestCase):
    def granted(self):
        return [ok("System Events"), ok("true"), ok('{"outcome":"ok"}')]

    def test_live_probe_passes_and_says_so(self):
        out = io.StringIO()
        with patch.object(keys.subprocess, "run", side_effect=self.granted() + [ok("2")]) as run, \
                contextlib.redirect_stdout(out):
            keys.preflight_permissions()
        self.assertEqual(run.call_count, 4)
        self.assertIn("count of windows", run.call_args.args[0][-1])
        self.assertIn("PASS permissions", out.getvalue())

    def test_granted_but_not_live_says_quit_terminal(self):
        with patch.object(keys.subprocess, "run", side_effect=self.granted() + [err("x (-25211)")]):
            with self.assertRaises(keys.OperatorFailure) as failure:
                keys.preflight_permissions()
        self.assertEqual(str(failure.exception), keys.NOT_PICKED_UP)
        self.assertIn("Cmd-Q", str(failure.exception))

    @unittest.skipUnless(sys.platform == "darwin", "macOS AppleScript compiler")
    def test_new_applescript_sources_compile(self):
        sources = []
        with patch.object(keys, "APP_PID", 1), \
                patch.object(keys, "apple", side_effect=lambda text: sources.append(text) or "1"), \
                patch.object(keys, "screenshot_result", return_value={"outcome": "ok"}), \
                patch.object(keys.subprocess, "run", return_value=ok("true")), \
                contextlib.redirect_stdout(io.StringIO()):
            with contextlib.suppress(keys.OperatorFailure):
                keys.wait_for_window(timeout=0)
            keys.preflight_permissions()
        self.assertGreaterEqual(len(sources), 3)
        with tempfile.TemporaryDirectory(prefix="show-applescript-test-") as temp:
            for n, source in enumerate(sources):
                file = Path(temp) / f"source-{n}.applescript"
                file.write_text(source)
                result = subprocess.run(["osacompile", "-o", str(file.with_suffix(".scpt")), str(file)],
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode, 0, (source, result.stderr))


if __name__ == "__main__":
    unittest.main()
