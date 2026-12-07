#!/usr/bin/env python3
"""F-3 follow-ups: negative controls, never substituted for live show evidence."""
import contextlib
import io
import json
import os
from pathlib import Path
import pty
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

from test_show_review import ROOT, driver, kit, keys, frame, paint, state_after, minimal_kit, api_for
from test_show_rereview import crop_image


class FollowupTests(unittest.TestCase):
    def test_F3_empty_baseline_matching_reference_is_rejected(self):
        key, rect = "C1-ch1-sponsor-exclusive", (388, 12, 456, 44)
        # 50% is the rejecting boundary, not just a completely blank reference.
        for fraction, recalibrate in ((.5, False), (1, False), (.5, True), (1, True)):
            crop = [[(77, 88, 99)] * 68 for _ in range(32)]
            for row in crop:
                row[:round(68 * (1 - fraction))] = [(200, 100, 20)] * round(68 * (1 - fraction))
            image = paint(frame(), rect)
            with self.subTest(baseline_match=fraction, recalibration=recalibrate), tempfile.TemporaryDirectory() as temp, \
                    patch.object(driver, "RECALIBRATE_REFERENCES", recalibrate), \
                    patch.object(driver, "reference_specs", return_value=[(key, "sponsor", rect)]), \
                    patch.object(driver.probe, "capture"), patch.object(driver.probe, "judge", return_value={}), \
                    patch.object(driver.probe, "decode", side_effect=lambda path, *a: crop if Path(path).suffix == ".png" else image), \
                    patch.object(driver.time, "sleep"):
                with self.assertRaisesRegex(driver.Failure, "reference cannot distinguish an empty channel"):
                    driver.settled_capture(Mock(), state_after(3), "1", Path(temp), "C1", frame((77, 88, 99)))

    def test_F3_inventory_drops_both_vacuous_scorebug_crops(self):
        crops = json.loads(driver.probe.REGION_FILE.read_text())["references"]["crops"]
        for label in ("step-22", "step-23"):
            self.assertNotIn(label + "-ch1-scorebug-exclusive", crops)

    def test_F4_recalibration_records_all_mismatches_and_worst_delta(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            for label in ("C1", "C2"):
                with patch.object(driver, "RECALIBRATE_REFERENCES", True), \
                        patch.object(driver.probe, "capture"), patch.object(driver.probe, "judge", return_value={}), \
                        patch.object(driver.probe, "decode", side_effect=lambda path, *a:
                            crop_image(path) if Path(path).suffix == ".png" else frame((0, 255, 0))), \
                        patch.object(driver.time, "sleep"):
                    driver.settled_capture(api_for(3 if label == "C1" else 5), state_after(3 if label == "C1" else 5), "1", out, label, frame())
            measured = json.loads((out / "reference-candidates/match.json").read_text())
            self.assertEqual(set(measured), {"C1-ch1-sponsor-exclusive", "C2-ch1-sponsor-exclusive"})
            for value in measured.values():
                self.assertEqual(value["matchPercent"], 0)
                self.assertEqual(value["worstPixelDelta"], 255)
                self.assertFalse(value["meetsMinimum"])

    def test_F4_session_and_folder_identify_recalibration(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); minimal_kit(root)
            with patch.object(kit, "ROOT", root), patch.object(kit, "discover", side_effect=kit.KitFailure("probe stop")), \
                    patch.object(kit, "launch_app", return_value=Mock(pid=999)), patch.object(kit, "stop"), \
                    patch.object(kit.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "Aqua", "")), \
                    patch.object(sys, "argv", ["show-kit.py", "--recalibrate-references"]), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(kit.entrypoint(), 1)
            folder = next((root / "results").iterdir())
            self.assertTrue(folder.name.endswith("-show-api-recalibration"))
            self.assertIs(json.loads((folder / "session.json").read_text())["recalibration"], True)

    def test_F5_prompted_accessibility_and_actionable_not_yet_wording(self):
        results = [subprocess.CompletedProcess([], 1, "", "(-1743)"),
                   subprocess.CompletedProcess([], 0, "false", ""),
                   subprocess.CompletedProcess([], 0, '{"outcome":"permission"}', "")]
        with patch.object(keys.subprocess, "run", side_effect=results) as run:
            with self.assertRaises(keys.OperatorFailure) as failure:
                keys.preflight_permissions()
        source = run.call_args_list[1].args[0][-1]
        self.assertIn("AXIsProcessTrustedWithOptions", source)
        self.assertIn("AXTrustedCheckOptionPrompt", source)
        self.assertIn("true", source)
        text = str(failure.exception)
        self.assertEqual(text.count("not yet allowed"), 3)
        self.assertIn("use + to add Terminal if it is not listed", text)
        self.assertIn("choose Quit & Reopen if macOS offers it, then double-click again", text)
        self.assertNotIn("refused", text)

    def test_N2_reference_error_names_crop(self):
        with patch.object(driver.probe, "decode", side_effect=lambda path, *a: crop_image(path)), \
                patch.object(driver.probe, "capture"), patch.object(driver.probe, "judge", return_value={}):
            # Call via settled_capture to exercise the baseline and reference wiring.
            decode = driver.probe.decode.side_effect
            with patch.object(driver.probe, "decode", side_effect=lambda path, *a:
                    decode(path, *a) if Path(path).suffix == ".png" else frame((255,255,255))), \
                    patch.object(driver.time, "sleep"):
                with self.assertRaisesRegex(driver.Failure, "reference mismatch.*C3-ch1-scorebug-home-score"):
                    # Only this specific crop is under test.
                    with patch.object(driver, "reference_specs", return_value=[
                            ("C3-ch1-scorebug-home-score", "scorebug", (266,231,280,260))]):
                        driver.settled_capture(Mock(), state_after(8), "1", Path("unused"), "C3", frame())

    def test_N3_window_and_bridge_failure_outcomes_are_saved(self):
        for outcome in ("window", "error"):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temp, \
                    patch.object(keys, "activate"), patch.object(keys, "apple", return_value="0,0,1,1"), \
                    patch.object(keys.subprocess, "run", return_value=subprocess.CompletedProcess(
                        [], 0, json.dumps({"outcome": outcome}), "private")):
                with self.assertRaises(keys.OperatorFailure):
                    keys.evidence(Path(temp), "C1", Path(temp))
                info = (Path(temp) / "C1-window.json").read_text()
                self.assertEqual(json.loads(info)["outcome"], outcome)
                self.assertNotIn("private", info)

    def test_N1_dead_tty_and_second_signal_do_not_interrupt_cleanup(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            master, slave = pty.openpty()
            proc = subprocess.Popen([sys.executable, __file__, "--hangup-probe", temp],
                                    stdout=slave, stderr=slave, start_new_session=True)
            os.close(slave)
            child_pid = None
            try:
                deadline = time.monotonic() + 8
                while not (out / "ready").exists() and time.monotonic() < deadline:
                    time.sleep(.01)
                self.assertTrue((out / "ready").exists())
                child_pid = int((out / "ready").read_text())
                os.close(master); master = None
                proc.send_signal(signal.SIGHUP)
                while not (out / "stopping").exists() and time.monotonic() < deadline:
                    time.sleep(.01)
                self.assertTrue((out / "stopping").exists())
                proc.send_signal(signal.SIGTERM)
                proc.wait(timeout=8)
                self.assertEqual(proc.returncode, 1)
                with self.assertRaises(ProcessLookupError):
                    os.kill(child_pid, 0)
                self.assertIn("interrupted", (out / "log.txt").read_text())
                self.assertTrue((out / "stopped").exists())
            finally:
                if master is not None:
                    os.close(master)
                if proc.poll() is None:
                    proc.kill(); proc.wait(timeout=5)
                if child_pid:
                    try:
                        os.killpg(child_pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass


def hangup_probe(temp):
    out = Path(temp)
    child_file = out / "child.py"
    child_file.write_text("import os,time\nfrom pathlib import Path\n"
                          "Path(__file__).with_name('ready').write_text(str(os.getpid()))\n"
                          "print('STEP 1/30 probe',flush=True)\ntime.sleep(60)\n")
    original_stop = kit.stop_driver
    def stop(child):
        (out / "stopping").touch()
        time.sleep(.4)  # Give the parent a deterministic second-signal window.
        original_stop(child)
        (out / "stopped").touch()
    kit.stop_driver = stop
    kit.main = lambda: kit.stream_driver([sys.executable, str(child_file)], os.environ.copy(), out, out)
    return kit.entrypoint()


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--hangup-probe":
        sys.exit(hangup_probe(sys.argv[2]))
    unittest.main()
