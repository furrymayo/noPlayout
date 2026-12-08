#!/usr/bin/env python3
"""F-2 behavioural regressions. Mock captures are negative controls, never show evidence."""
import contextlib
import io
import json
import os
from pathlib import Path
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import zlib
import unittest
from unittest.mock import Mock, patch

from test_show_review import ROOT, driver, kit, keys, frame, paint, state_after


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    return a if pa <= pb and pa <= pc else (b if pb <= pc else c)


def crop_image(path):
    # Independent reference reader, including on the pre-fix head for RED controls. Pure stdlib
    # (8-bit RGB/RGBA, non-interlaced PNG) so the CI Linux lane runs it too; no macOS `sips`.
    data = Path(path).read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"not a PNG: {path}")
    pos, idat, header = 8, b"", None
    while pos < len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        elif kind == b"IEND":
            break
        pos += 12 + length
    width, height, depth, color, _, _, interlace = header
    if depth != 8 or color not in (2, 6) or interlace:
        raise ValueError(f"unsupported PNG layout {header} in {path}")
    bpp = 3 if color == 2 else 4
    raw, stride, prev, rows = zlib.decompress(idat), width * bpp, None, []
    for y in range(height):
        kind, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        up = prev or bytearray(stride)
        for i in range(stride):
            left = line[i - bpp] if i >= bpp else 0
            corner = up[i - bpp] if i >= bpp else 0
            line[i] = (line[i] + (0, left, up[i], (left + up[i]) // 2, _paeth(left, up[i], corner))[kind]) & 0xFF
        rows.append([tuple(line[x * bpp:x * bpp + 3]) for x in range(width)])
        prev = line
    return rows


def reference_frame(label, ch="1"):
    image = frame()
    # Fixed measured geometry, not the production reference-check implementation.
    rects = {"sponsor": (388,12,456,44), "scorebug": (116,231,364,260),
             "lowerThird": (20,180,204,225)}
    if label in ("C4", "player11"):
        rects["scorebug"] = (116,233,364,260)
        rects["lowerThird"] = (20,180,204,223)
    for name, rect in rects.items():
        path = ROOT / f"fixtures/test-shows/basketball-reference-{label}-ch{ch}-{name}-exclusive.png"
        if not path.exists():
            continue
        crop = crop_image(path)
        for y, row in enumerate(crop, rect[1]):
            image[y][rect[0]:rect[2]] = row
    return image


class RereviewTests(unittest.TestCase):
    @contextlib.contextmanager
    def captures(self, image, before=None, ch2=None):
        def decode(path, *args, **kwargs):
            if Path(path).name in ("C2-ch1.jpg", "player11-ch1.jpg", "step-18-ch1.jpg", "step-22-ch1.jpg") and before is not None:
                return before
            if Path(path).suffix == ".png":
                return crop_image(path)
            if "ch2" in Path(path).stem:
                return frame() if ch2 is None else ch2
            return image
        clock = iter(range(0, 10000, 4))
        with patch.object(driver.probe, "capture"), patch.object(driver.probe, "decode", side_effect=decode), \
                patch.object(driver.time, "sleep"), patch.object(driver.time, "monotonic", side_effect=lambda: next(clock)), \
                patch.object(driver, "poll", side_effect=lambda api, expected, deadline: expected), \
                patch.object(driver, "check_ndi", return_value="test"), patch.object(driver, "home_color_control"):
            yield

    def test_M1_native_jxa_pid1_reports_window_not_script_error(self):
        if sys.platform != "darwin":
            self.skipTest("real macOS JXA bridge")
        real_run, seen = subprocess.run, []
        def execute(*args, **kwargs):
            result = real_run(*args, **kwargs)
            seen.append(result)
            return result
        with patch.object(keys, "APP_PID", 1), patch.object(keys.subprocess, "run", side_effect=execute):
            with self.assertRaises(keys.OperatorFailure):
                keys.window_capture_info("0,0,1,1")
        self.assertEqual(seen[0].returncode, 0, "real screenshot JXA raised a script error")
        self.assertEqual(json.loads(seen[0].stdout)["outcome"], "window")

    def test_M1_outcomes_are_distinct_and_stderr_is_never_shown(self):
        for outcome, message in (("permission", "Screen Recording"), ("window", "screenshot check failed"),
                                 ("error", "screenshot check failed")):
            with self.subTest(outcome=outcome), patch.object(keys.subprocess, "run", return_value=
                    subprocess.CompletedProcess([], 0, json.dumps({"outcome": outcome}), "private")):
                with self.assertRaisesRegex(keys.OperatorFailure, message) as failure:
                    keys.window_capture_info("0,0,1,1")
                if outcome != "permission":
                    self.assertNotIn("Screen Recording", str(failure.exception))
                self.assertNotIn("private", str(failure.exception))

    def test_M2_C3_clock_only_change_fails_home_score_reference(self):
        image = reference_frame("C3")
        # Dropped addPoints changes only a small digit cluster, <5% of the whole scorebug.
        paint(image, (269,236,277,244), (0,0,0))
        before = [row[:] for row in image]
        paint(before, (305,231,364,260), (0,0,0))
        self.assertGreater(driver.probe.changed_fraction(image, before, (116,231,364,260)), .022)
        with tempfile.TemporaryDirectory() as temp, self.captures(image, before):
            with self.assertRaisesRegex(RuntimeError, "reference mismatch scorebug at C3"):
                driver.checkpoint(Mock(port=1, token="test"), state_after(8), 8, Path(temp), False, False,
                                  {"1": frame(), "2": frame()})

    def test_M3_C4_frozen_fade_and_replacement_blends_fail_reference(self):
        correct, old = reference_frame("C4"), reference_frame("player11")
        rect = (20,180,204,225)
        for fraction in (.3, .5, .7):
            image = [row[:] for row in correct]
            for y in range(rect[1],rect[3]):
                for x in range(rect[0],rect[2]):
                    image[y][x] = tuple(round(a*fraction+b*(1-fraction)) for a,b in zip(correct[y][x],old[y][x]))
            with self.subTest(blend=fraction), tempfile.TemporaryDirectory() as temp, self.captures(image, old):
                with self.assertRaisesRegex(RuntimeError, "reference mismatch lowerThird at C4"):
                    driver.checkpoint(Mock(port=1, token="test"), state_after(12), 12, Path(temp), False, False,
                                      {"1": frame(), "2": frame()})
        image = [row[:] for row in correct]
        for y in range(rect[1],rect[3]):
            for x in range(rect[0],rect[2]):
                image[y][x] = tuple(round(a*.4) for a in old[y][x])
        with tempfile.TemporaryDirectory() as temp, self.captures(image, old):
            with self.assertRaisesRegex(RuntimeError, "reference mismatch lowerThird at C4"):
                driver.checkpoint(Mock(port=1, token="test"), state_after(12), 12, Path(temp), False, False,
                                  {"1": frame(), "2": frame()})

    def wiring_image(self, n, ch="1"):
        image = frame()
        boxes, rules, _ = driver.pixel_plan(state_after(n), ch)
        for name, rule in rules.items():
            if rule == "drawn":
                paint(image, boxes[name])
        return image

    def test_F1_C3_unchanged_capture_fails_through_checkpoint(self):
        image = self.wiring_image(8)
        with tempfile.TemporaryDirectory() as temp, self.captures(image, image), \
                patch.object(driver, "check_references", return_value={}, create=True):
            with self.assertRaisesRegex(RuntimeError, "scorebug did not change"):
                driver.checkpoint(Mock(port=1, token="test"), state_after(8), 8, Path(temp), False, False,
                                  {"1": frame(), "2": frame()})

    def test_F1_step23_unchanged_capture_fails_through_presence_samples(self):
        image = self.wiring_image(23)
        with tempfile.TemporaryDirectory() as temp, self.captures(image, image), \
                patch.object(driver, "check_references", return_value={}, create=True):
            with self.assertRaisesRegex(RuntimeError, "ticker did not change"):
                driver.presence_samples(Mock(port=1, token="test"), state_after(23), 23, Path(temp), {"1": frame(), "2": frame()})

    def test_F1_step19_unchanged_capture_fails_through_presence_samples(self):
        image = self.wiring_image(19)
        with tempfile.TemporaryDirectory() as temp, self.captures(image, image), \
                patch.object(driver, "check_references", return_value={}, create=True):
            with self.assertRaisesRegex(RuntimeError, "matchup did not change"):
                driver.presence_samples(Mock(port=1, token="test"), state_after(19), 19, Path(temp), {"1": frame(), "2": frame()})

    def test_F1_F2_moving_four_percent_never_settles_at_99(self):
        # Each consecutive pair differs in 4% of sponsor's exclusive region.
        image, other = self.wiring_image(3), self.wiring_image(3)
        rect = driver.pixel_plan(state_after(3), "1")[0]["sponsor"]
        paint(other, (rect[0],rect[1],rect[0]+3,rect[3]), (50,50,50))
        pairs = iter([image,other] * 8)
        with tempfile.TemporaryDirectory() as temp, self.captures(image), \
                patch.object(driver.probe, "decode", side_effect=lambda path, *a, **kw: frame() if "ch2" in Path(path).stem else next(pairs)), \
                patch.object(driver, "check_references", return_value={}, create=True):
            with self.assertRaisesRegex(RuntimeError, "99%"):
                driver.checkpoint(Mock(port=1, token="test"), state_after(3), 3, Path(temp), False, False,
                                  {"1": frame(), "2": frame()})

    def test_F1_ch2_presence_foreign_graphic_fails(self):
        image = self.wiring_image(26, "2")
        paint(image, driver.probe.regions()["sponsor"])
        with tempfile.TemporaryDirectory() as temp, self.captures(self.wiring_image(26), ch2=image), \
                patch.object(driver, "check_references", return_value={}, create=True):
            with self.assertRaisesRegex(RuntimeError, "sponsor not transparent"):
                driver.presence_samples(Mock(port=1, token="test"), state_after(26), 26, Path(temp), {"1": frame(), "2": frame()})

    def test_M4_signals_stop_real_kit_child(self):
        for sig in (signal.SIGHUP, signal.SIGTERM):
            with self.subTest(signal=sig), tempfile.TemporaryDirectory() as temp:
                p = subprocess.Popen([sys.executable, __file__, "--signal-probe", temp], stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, text=True)
                child_pid = None
                try:
                    self.assertTrue(select.select([p.stdout], [], [], 5)[0], "kit child did not become ready")
                    line = p.stdout.readline().strip()
                    child_pid = int(line)
                    p.send_signal(sig)
                    output, errors = p.communicate(timeout=10)
                    with self.assertRaises(ProcessLookupError):
                        os.kill(child_pid, 0)
                    self.assertEqual(p.returncode, 1)
                    self.assertIn("interrupted", Path(temp, "log.txt").read_text())
                    self.assertNotIn("Traceback", errors)
                finally:
                    if p.poll() is None:
                        p.kill(); p.communicate(timeout=5)
                    if child_pid:
                        try:
                            os.killpg(child_pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass

    def test_F3_preflight_checks_all_permissions_before_app_launch(self):
        with patch.object(kit, "check_paths"), patch.object(keys, "preflight_permissions", create=True,
                side_effect=keys.OperatorFailure("permission missing")) as preflight, \
                patch.object(kit, "launch_app") as launch, \
                patch.object(kit.subprocess, "run", return_value=subprocess.CompletedProcess([],0,"Aqua","")), \
                patch.object(sys, "argv", ["show-kit.py", "--keys"]), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(kit.entrypoint(), 1)
        preflight.assert_called_once_with()
        launch.assert_not_called()

    def test_F3_each_missing_permission_has_one_instruction_and_all_are_checked(self):
        results = [subprocess.CompletedProcess([],1,"","private (-1743)"),
                   subprocess.CompletedProcess([],0,"false",""),
                   subprocess.CompletedProcess([],0,'{"outcome":"permission"}',"")]
        with patch.object(keys.subprocess, "run", side_effect=results) as run:
            with self.assertRaises(keys.OperatorFailure) as failure:
                keys.preflight_permissions()
        text = str(failure.exception)
        self.assertEqual(run.call_count, 3)
        for permission in ("Automation", "Accessibility", "Screen Recording"):
            self.assertEqual(text.count(permission), 1)
        self.assertIn("CGRequestScreenCaptureAccess", run.call_args.args[0][-1])
        self.assertNotIn("private", text)

    @unittest.skipUnless(sys.platform == "darwin", "real macOS Accessibility preflight bridge")
    def test_F3_native_accessibility_preflight_bridge(self):
        real_run, seen = subprocess.run, []
        def execute(*args, **kwargs):
            result = real_run(*args, **kwargs)
            seen.append(result)
            return result
        with patch.object(keys, "apple", return_value="System Events"), \
                patch.object(keys, "screenshot_result", return_value={"outcome":"ok"}), \
                patch.object(keys.subprocess, "run", side_effect=execute):
            try:
                keys.preflight_permissions()
            except keys.OperatorFailure as error:
                self.assertIn("Accessibility", str(error))
        self.assertEqual(seen[0].returncode, 0, "native Accessibility bridge raised a script error")
        self.assertIn(seen[0].stdout.strip(), ("true", "false"))

    def test_reference_inventory_geometry_and_dimensions(self):
        labels = dict(driver.CHECKPOINTS)
        labels.update({10:"player11",18:"step-18",19:"step-19",22:"step-22",23:"step-23",26:"step-26"})
        count = 0
        for n, label in labels.items():
            for ch in ("1", "2"):
                regions, rules, _ = driver.pixel_plan(state_after(n), ch)
                specs = driver.reference_specs(label, ch)
                fixed = {name for name, rule in rules.items() if rule == "drawn"}
                if n == 5:
                    fixed.discard("scorebug")  # Running clock is deliberately not a fixed picture.
                if n in (22, 23):
                    # Ticker occludes all but a nearly empty scorebug strip. Its
                    # presence remains checked; that strip is not reference coverage.
                    fixed.discard("scorebug")
                self.assertEqual({name for _,name,_ in specs}, fixed, (label,ch))
                for key, name, rect in specs:
                    if key.endswith("-exclusive"):
                        self.assertEqual(rect, tuple(regions[name]))
                    path = ROOT / ("fixtures/test-shows/basketball-reference-" + key + ".png")
                    # The kit's decoder needs macOS sips; Linux CI checks dimensions with the stdlib reader.
                    crop = (driver.probe.decode(path, (rect[2]-rect[0],rect[3]-rect[1])) if shutil.which("sips")
                            else crop_image(path))
                    self.assertEqual((len(crop[0]),len(crop)), (rect[2]-rect[0],rect[3]-rect[1]))
                    count += 1
        self.assertEqual(count, len(json.loads(driver.probe.REGION_FILE.read_text())["references"]["crops"]))

    def test_reference_recalibration_is_api_only_and_writes_only_results(self):
        for args in (["--keys"], ["--no-pixels"], ["--calibrate"], ["--setup-only"]):
            with patch.object(sys, "argv", ["show-driver.py","--recalibrate-references"] + args), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(driver.entrypoint(), 1)
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            paths = [ROOT / ("fixtures/test-shows/basketball-reference-" + key + ".png")
                     for key,_,_ in driver.reference_specs("C3","1")]
            original = [p.read_bytes() for p in paths]
            driver.save_reference_candidates(reference_frame("C3"), "C3", "1", out)
            self.assertEqual([p.read_bytes() for p in paths], original)
            self.assertEqual(len(list((out / "reference-candidates").glob("*.png"))), len(paths))

    def test_Na_error_codes_are_delimited_not_pid_substrings(self):
        for stderr in ("process 1002 missing (-1728)", "process 1743 missing (-1728)", "process -17190 missing (-1728)"):
            with patch.object(keys.subprocess, "run", return_value=subprocess.CompletedProcess([],1,"",stderr)):
                with self.assertRaisesRegex(keys.OperatorFailure, "could not reach"):
                    keys.apple("ignored")

    def test_Nb_area_minimums_come_from_calibration(self):
        doc = json.loads(driver.probe.REGION_FILE.read_text())
        doc.update(exclusiveMinimumArea=1000000, homeColorMinimumArea=151)
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "regions.json"; path.write_text(json.dumps(doc))
            with patch.object(driver.probe, "REGION_FILE", path):
                self.assertEqual(driver.pixel_plan(state_after(3), "1")[0], {})
                with self.assertRaisesRegex(RuntimeError, "151"):
                    driver.home_color_control(Mock(), Mock(), Path(temp), frame())

    def test_Nc_fixture_failure_is_curated_at_entrypoints(self):
        from show_fixtures import package_files
        for special in (False, True):
            with tempfile.TemporaryDirectory() as temp:
                path = Path(temp) / "bad"
                if special:
                    os.mkfifo(path)
                else:
                    path.symlink_to(Path(temp) / "absent")
                for module in (driver, kit):
                    with patch.object(module, "main", side_effect=lambda: package_files(Path(temp))), \
                            contextlib.redirect_stdout(io.StringIO()) as output:
                        self.assertEqual(module.entrypoint(), 1)
                    self.assertIn("fixture package contains", output.getvalue())
                    self.assertNotIn("(RuntimeError)", output.getvalue())


def signal_probe(temp):
    def main():
        kit.stream_driver([sys.executable, "-u", "-c", "import os,time; print(os.getpid(),flush=True); time.sleep(60)"],
                          os.environ.copy(), Path(temp), Path(temp))
    kit.main = main
    return kit.entrypoint()


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--signal-probe":
        sys.exit(signal_probe(sys.argv[2]))
    unittest.main()
