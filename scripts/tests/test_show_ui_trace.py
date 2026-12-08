#!/usr/bin/env python3
"""Keyboard runs wait for the app's own UI trace before TAKE; C3 clock crop (mini runs m1-499)."""
import importlib.util
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))
import show_keys as keys  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]


class UiTraceWaitTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.log = Path(self.tmp.name) / "app.log"
        self.log.write_text("2026-12-08T01:57:18Z  INFO noplayout_core::x: started\n"
                            "noplayout-ui: 10 ms TAKE disabled: Nothing cued\n")
        patches = [patch.dict(os.environ, {"NOPLAYOUT_SHOW_APP_LOG": str(self.log)}),
                   patch.object(keys, "UI_LOG", {"offset": 0, "take": None}),
                   patch.object(keys, "DRY", False)]
        for p in patches:
            p.start()
            self.addCleanup(p.stop)
        self.addCleanup(self.tmp.cleanup)
        keys.ui_lines()  # what execute() does before the cue keys

    def append(self, *lines):
        with self.log.open("a") as f:
            f.write("".join(f"noplayout-ui: {x}\n" for x in lines))

    def test_ready_when_the_cue_is_answered_and_take_shows_it(self):
        self.append("20 ms key Digit1: digit 1 (screen playout, target BODY)",
                    "21 ms key Enter: enter (screen playout, target BODY)",
                    "90 ms cue 1: ok after 69 ms", "95 ms TAKE enabled: Cued · 1 Sponsor")
        keys.wait_cue_shown(1, timeout=1)

    def test_take_still_showing_another_item_is_not_ready(self):
        self.append("90 ms cue 12: ok after 69 ms", "95 ms TAKE enabled: Cued · 1 Sponsor")
        with self.assertRaisesRegex(keys.OperatorFailure, "cue 12 ready.*TAKE key still shows: TAKE enabled: Cued · 1"):
            keys.wait_cue_shown(12, timeout=.3)

    def test_each_reason_is_named(self):
        with self.assertRaisesRegex(keys.OperatorFailure, "logged no cue for it\\)"):
            self.append("20 ms key Digit1: digit 1 (screen playout, target BODY)")
            keys.wait_cue_shown(1, timeout=.3)
        self.append("90 ms cue 1: failed after 900 ms")
        with self.assertRaisesRegex(keys.OperatorFailure, "cue answer was failed after 900 ms"):
            keys.wait_cue_shown(1, timeout=.3)

    def test_no_trace_at_all_keeps_the_old_behaviour(self):
        self.log.write_text("2026-12-08T01:57:18Z  INFO noplayout_core::x: started\n")
        with patch.object(keys, "UI_LOG", {"offset": 0, "take": None}):
            keys.wait_cue_shown(1, timeout=.2)

    def test_cue_operation_waits_before_returning(self):
        sent = []
        with patch.object(keys, "activate"), patch.object(keys, "focused", return_value="AXGroup|"), \
                patch.object(keys, "key", side_effect=lambda code=None, text=None, modifiers=(): sent.append(code or text)), \
                patch.object(keys, "wait_cue_shown") as wait:
            keys.execute(("cue", 12))
        self.assertEqual(sent, ["1", "2", 36])
        wait.assert_called_once_with(12)


class DriverExcerptTests(unittest.TestCase):
    def test_failure_excerpt_carries_the_ui_trace(self):
        spec = importlib.util.spec_from_file_location("show_driver", ROOT / "scripts/lib/show-driver.py")
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "app.log"
            log.write_text("2026-12-08T01:19:36Z  INFO noplayout_core::x: fine\n"
                           "\x1b[2m2026-12-08T02:30:49Z\x1b[0m \x1b[33m WARN\x1b[0m \x1b[2mnoplayout_core::supervisor\x1b[0m"
                           "\x1b[2m:\x1b[0m warm promotion\n"
                           "noplayout-ui: 120 ms key Space: action take (screen playout, target BODY)\n"
                           "noplayout-ui: 121 ms take: not sent (the key is disabled: Nothing cued)\n")
            lines = driver.app_log_excerpt(log)
        self.assertEqual(len(lines), 3)
        self.assertEqual(lines[0], "2026-12-08T02:30:49Z  WARN noplayout_core::supervisor: warm promotion")
        self.assertIn("the key is disabled", lines[2])


class ClockReferenceTests(unittest.TestCase):
    def test_clock_crops_hold_the_game_clock_only(self):
        # Mini API run m1-499: the clock crop also held the running shot clock (reference 20,
        # run 27), which depends on the seconds between Start and Stop clock. Game clock
        # digits end at x=332, the shot clock starts at x=346 (in the 480x270 capture).
        regions = json.loads((ROOT / "fixtures/test-shows/basketball-regions.json").read_text())["references"]
        self.assertEqual(regions["minimumMatch"], 0.95)
        clocks = {k: v for k, v in regions["crops"].items() if k.endswith("-scorebug-clock")}
        self.assertEqual(len(clocks), 5)
        for key, (x0, y0, x1, y1) in clocks.items():
            self.assertEqual((x0, x1), (305, 339), key)
            png = (ROOT / f"fixtures/test-shows/basketball-reference-{key}.png").read_bytes()
            width, height = int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")
            self.assertEqual((width, height), (x1 - x0, y1 - y0), key)


if __name__ == "__main__":
    unittest.main()
