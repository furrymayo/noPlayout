#!/usr/bin/env python3
"""R3 review probes as permanent regressions; stdlib only, no live keys or engine.

Synthetic frames are negative oracle controls, never claimed as show evidence.
"""
import contextlib
import copy
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


driver = load("review_driver", "scripts/lib/show-driver.py")
kit = load("review_kit", "scripts/lib/show-kit.py")
scanner = load("review_scan", "scripts/evidence-scan.py")
import show_keys as keys
import show_calibration as calibration


def state_after(n):
    expected = driver.Expected()
    for _, operations in driver.STEPS[:n]:
        for op in operations:
            expected.apply(op)
    return {"channels": {ch: {"onAir": [{"layer": l, "takeId": i, "step": s}
            for l, (i, s) in expected.air[ch].items()]} for ch in ("1", "2")}}


def api_for(n):
    return Mock(port=1, token="test", call=Mock(return_value=state_after(n)))


def frame(color=(0, 0, 0)):
    return [[color] * 480 for _ in range(270)]


def paint(image, rect, color=(200, 100, 20)):
    for y in range(rect[1], rect[3]):
        for x in range(rect[0], rect[2]):
            image[y][x] = color
    return image


def minimal_kit(root):
    for name in kit.PATHS:
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if name.startswith("fixtures/basketball-ograf-package/"):
            shutil.copytree(ROOT / name, path)
        elif name.startswith("fixtures/test-shows/"):
            shutil.copyfile(ROOT / name, path)
        else:
            path.touch()


class ReviewTests(unittest.TestCase):
    def test_01_discovery_failure_never_copies_key_or_leaks_into_log(self):
        # probe_token_copy.py: api was never discovered, but the token already exists.
        with tempfile.TemporaryDirectory() as temp:
            raw, out = Path(temp) / "raw", Path(temp) / "out"
            (raw / "data").mkdir(parents=True)
            secret = os.urandom(16).hex().encode()
            (raw / "data/engine.token").write_bytes(secret + b"\n")
            (raw / "app.log").write_bytes(b"diagnostic " + secret + b"\n")
            deny = []
            kit.copy_logs(raw, out, scanner, deny)
            self.assertFalse((out / "logs/data/engine.token").exists())
            self.assertIn(secret, deny)
            self.assertNotIn(secret, (out / "logs/app.log").read_bytes())

    def test_01_bare_hex_in_denylist_is_a_token_not_a_harmless_hash(self):
        secret = os.urandom(16).hex().encode()
        self.assertIn((1, "denylist"), scanner.findings(secret, [secret]))
        self.assertEqual(scanner.findings(secret, []), [])
        cleaned, _ = scanner.redact(secret, [secret])
        self.assertEqual(scanner.findings(cleaned, [secret]), [])

    def test_01_discovery_exception_and_ctrl_c_cleanup_keep_no_key(self):
        # Exercise main's finally path, not just copy_logs, without launching a GUI.
        for interruption in (kit.KitFailure("discovery failed"), KeyboardInterrupt()):
            with self.subTest(interruption=type(interruption).__name__), tempfile.TemporaryDirectory() as temp:
                root = Path(temp) / "kit"; root.mkdir(); minimal_kit(root)
                raw = Path(temp) / "profile"; raw.mkdir()
                secret = os.urandom(16).hex()
                child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(20)"], start_new_session=True)
                def discover(*args):
                    (raw / "data/engine.token").write_text(secret + "\n")
                    (raw / "app.log").write_text("diagnostic " + secret + "\n")
                    raise interruption
                try:
                    with patch.object(kit, "ROOT", root), patch.object(kit, "launch_app", return_value=child), \
                            patch.object(kit, "load", side_effect=lambda name, path: scanner if name == "evidence_scan" else driver), \
                            patch.object(kit, "discover", side_effect=discover), \
                            patch.object(kit.tempfile, "mkdtemp", return_value=str(raw)), \
                            patch.object(kit.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "Aqua", "")), \
                            patch.object(sys, "argv", ["show-kit.py", "--keep-logs"]), contextlib.redirect_stdout(io.StringIO()) as output:
                        code = kit.entrypoint()
                    self.assertEqual(code, 1)
                    self.assertIsNotNone(child.poll())
                    self.assertFalse(raw.exists())
                    self.assertTrue(output.getvalue().rstrip().endswith("DONE"))
                    result = next((root / "results").iterdir())
                    self.assertEqual(json.loads((result / "exit.json").read_text())["exitCode"], 1)
                    self.assertFalse((result / "logs/data/engine.token").exists())
                    self.assertNotIn(secret.encode(), (result / "logs/app.log").read_bytes())
                finally:
                    if child.poll() is None:
                        child.terminate(); child.wait(timeout=5)

    def test_02_wrong_channel_picture_refused_and_occlusion_preserved(self):
        # probe_oracle.py section 4: sponsor+scorebug from ch1 must not pass on ch2.
        base, image = frame(), frame()
        boxes = driver.probe.regions()
        paint(image, boxes["sponsor"])
        paint(image, boxes["scorebug"])
        with self.assertRaisesRegex(RuntimeError, "not transparent"):
            driver.channel_pixels(state_after(5), "2", image, base)
        # Step 26 must check ch1 too; a timeout leaking there must fail.
        image = paint(frame(), boxes["sponsor"])
        paint(image, boxes["scorebug"])
        paint(image, boxes["timeout"])
        with self.assertRaisesRegex(RuntimeError, "timeout not transparent"):
            driver.channel_pixels(state_after(26), "1", image, base, asserted={"timeout"})
        measured = driver.channel_pixels(state_after(18), "1", frame((90, 90, 90)), base)
        self.assertIn("matchup", measured["regions"])
        self.assertTrue(any("timeout covered" in x for x in measured["apiOnly"]))

    def test_02_original_oracle_negative_controls_stay_strict(self):
        # probe_oracle.py sections 1-3/5 and the api-5 stale dark OUT frame.
        base, boxes = frame(), driver.probe.regions()
        for erased in (None, "sponsor", "scorebug"):
            image = frame()
            for name in ("sponsor", "scorebug"):
                if erased is not None and erased != name:
                    paint(image, boxes[name])
            with self.subTest(erased=erased), self.assertRaisesRegex(RuntimeError, "not drawn"):
                driver.channel_pixels(state_after(5), "1", image, base)
        image = paint(paint(frame(), boxes["sponsor"]), boxes["scorebug"])
        paint(image, boxes["ticker"])
        with self.assertRaisesRegex(RuntimeError, "ticker not transparent"):
            driver.channel_pixels(state_after(5), "1", image, base, asserted={"sponsor", "scorebug", "ticker"})
        image = paint(paint(paint(frame(), boxes["sponsor"]), boxes["scorebug"]), boxes["lowerThird"])
        with self.assertRaisesRegex(RuntimeError, "lowerThird.*change"):
            driver.channel_pixels(state_after(12), "1", image, base, previous=image)
        with self.assertRaisesRegex(RuntimeError, "not transparent"):
            driver.channel_pixels(state_after(3), "1", frame((81, 81, 81)), base)
        with tempfile.TemporaryDirectory() as temp, patch.object(driver, "sample_pixels", return_value=(base, {"apiOnly": []})) as sample:
            driver.presence_samples(Mock(port=1, token="test"), state_after(26), 26, Path(temp), {"1": base, "2": base})
            self.assertEqual([c.args[2] for c in sample.call_args_list], ["2", "1"])

    def test_03_matchup_missing_and_unchanged_next_step_refused(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            api = Mock(port=1, token="test")
            with patch.object(driver, "sample_pixels", return_value=(frame(), {"apiOnly": []})) as sample:
                driver.presence_samples(api, state_after(18), 18, out, {"1": frame(), "2": frame()})
                self.assertEqual(sample.call_args.args[4], "step-18")
                self.assertIn("matchup", sample.call_args.kwargs["asserted"])
            with self.assertRaisesRegex(RuntimeError, "matchup not drawn"):
                driver.channel_pixels(state_after(18), "1", frame(), frame(), asserted={"matchup"})
            image = frame((100, 100, 100))
            with self.assertRaisesRegex(RuntimeError, "matchup.*10%"):
                driver.channel_pixels(state_after(19), "1", image, frame(), asserted={"matchup"},
                                      changes={"matchup": (image, .10)})

    def test_04_streams_checkpoint_before_timeout_and_retains_it(self):
        with tempfile.TemporaryDirectory() as temp:
            out, raw = Path(temp) / "out", Path(temp) / "raw"
            out.mkdir(); raw.mkdir()
            child = raw / "slow.py"
            child.write_text("import time\nprint('STEP 8/30 Set game clock', flush=True)\n"
                             "print('C2 PASS state + program pixels', flush=True)\ntime.sleep(3)\n")
            seen = []
            def printed(line, **kwargs):
                if "C2 PASS" in line:
                    seen.append("C2 PASS" in (out / "log.txt").read_text())
            with patch("builtins.print", side_effect=printed):
                code = kit.stream_driver([sys.executable, str(child)], os.environ.copy(), out, raw, budget=.3)
            text = (out / "log.txt").read_text()
            self.assertEqual(seen, [True])
            self.assertEqual(code, 1)
            self.assertIn("FAIL timed out after step 8", text)

    def test_05_permission_codes_focus_and_first_call_timeout(self):
        for code, wanted in (("(-1743)", "Automation > Terminal > System Events"),
                             ("(1002)", "Accessibility"), ("(-25211)", "Accessibility"),
                             ("(-1719)", "Accessibility"), ("focus lost (-2700)", "window lost focus")):
            result = subprocess.CompletedProcess([], 1, "", "private " + code)
            with self.subTest(code=code), patch.object(keys.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(RuntimeError, wanted) as failure:
                    keys.apple("ignored")
                self.assertNotIn("private", str(failure.exception))
        with patch.object(keys, "FIRST_CALL", True):
            with patch.object(keys.subprocess, "run", side_effect=subprocess.TimeoutExpired("osascript", 30)) as run:
                with self.assertRaisesRegex(RuntimeError, "answer the macOS permission prompt"):
                    keys.apple("ignored")
                self.assertEqual(run.call_args.kwargs["timeout"], 30)
        with patch.object(keys, "FIRST_CALL", True), patch.object(keys.subprocess, "run",
                return_value=subprocess.CompletedProcess([], 0, "ok", "")) as run:
            keys.apple("ignored"); keys.apple("ignored")
            self.assertEqual([c.kwargs["timeout"] for c in run.call_args_list], [30, 5])

    def test_06_hidden_files_do_not_change_imported_hash(self):
        # probe_hash.py: compare the actual ZIP entries using library.rs's algorithm.
        import zipfile
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "package"
            shutil.copytree(ROOT / "fixtures/basketball-ograf-package/bball-ticker", root)
            (root / ".DS_Store").write_bytes(b"Finder")
            (root / ".hidden").mkdir(); (root / ".hidden/asset").write_bytes(b"hidden")
            (root / "__MACOSX").mkdir(); (root / "__MACOSX/resource").write_bytes(b"resource")
            archive = Path(temp) / "graphic.zip"
            driver.package_zip(root, archive)
            h = hashlib.sha256(b"noplayout-package-v1\0")
            with zipfile.ZipFile(archive) as z:
                for name in sorted(z.namelist()):
                    self.assertFalse(any(x.startswith(".") or x == "__MACOSX" for x in Path(name).parts))
                    data = z.read(name); path = name.encode()
                    h.update(struct.pack(">Q", len(path))); h.update(path)
                    h.update(struct.pack(">Q", len(data))); h.update(data)
            regions = json.loads(driver.probe.REGION_FILE.read_text())
            self.assertEqual(h.hexdigest(), regions["graphics"]["ticker"]["versionHash"])

    def test_07_transient_frame_is_not_judged_until_settled(self):
        with tempfile.TemporaryDirectory() as temp:
            images = [frame((50, 50, 50)), frame((150, 150, 150)), frame((150, 150, 150))]
            with patch.object(driver.probe, "capture"), patch.object(driver.probe, "decode", side_effect=images), \
                    patch.object(driver.time, "sleep") as sleep, \
                    patch.object(driver, "channel_pixels", return_value={"regions": {"sponsor": (4, 4, 30, 30)}, "apiOnly": []}) as judge:
                _, result = driver.sample_pixels(api_for(3), state_after(3), "1", Path(temp), "settle", frame(), asserted={"sponsor"})
            self.assertEqual(judge.call_count, 2)
            self.assertEqual(sleep.call_args_list[0].args[0], .5)
            self.assertGreaterEqual(result["settleMatch"]["sponsor"], .95)

    def test_07_failed_pixels_record_recovery_but_still_fail(self):
        with tempfile.TemporaryDirectory() as temp:
            with patch.object(driver, "settled_capture", side_effect=[RuntimeError("sponsor not transparent"),
                    (frame(), {"apiOnly": [], "regions": {}, "settleMatch": {}})]), \
                    patch.object(driver.time, "monotonic", side_effect=[0, 4]), patch.object(driver.time, "sleep") as sleep:
                with self.assertRaisesRegex(RuntimeError, "sponsor not transparent"):
                    driver.sample_pixels(api_for(3), state_after(3), "1", Path(temp), "C1", frame())
            result = json.loads((Path(temp) / "C1-ch1-pixels.json").read_text())
            self.assertIs(result["recoveredAfter5s"], True)
            self.assertEqual(result["result"], "FAIL")
            sleep.assert_called_once_with(5)

    def test_08_custom_actions_require_pixels_not_just_journal(self):
        image = paint(frame(), driver.probe.regions()["scorebug"])
        paint(image, driver.probe.regions()["sponsor"])
        with self.assertRaisesRegex(RuntimeError, "scorebug.*change"):
            driver.channel_pixels(state_after(8), "1", image, frame(), changes={"scorebug": (image, .001)})
        image = paint(frame(), driver.probe.regions()["ticker"])
        with self.assertRaisesRegex(RuntimeError, "ticker.*change"):
            driver.channel_pixels(state_after(23), "1", image, frame(), asserted={"ticker"}, changes={"ticker": (image, .001)})
        regions = json.loads(driver.probe.REGION_FILE.read_text())
        for name in ("scorebug", "ticker"):
            item = regions["actionChanges"][name]
            self.assertGreater(item["measuredFraction"], item["minimumExclusive"])
            self.assertGreater(item["minimumExclusive"], 0)

    def test_09_missing_package_file_refuses_path_check(self):
        # probe_paths.sh, without copying the CEF payload or mutating the built kit.
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); minimal_kit(root)
            kit.check_paths(root)
            (root / "fixtures/basketball-ograf-package/bball-ticker/graphic.mjs").unlink()
            with self.assertRaisesRegex(RuntimeError, "package hash.*bball-ticker"):
                kit.check_paths(root)

    def test_10_unexpected_exceptions_and_ctrl_c_are_curated(self):
        for error in (TypeError("private"), AttributeError("private"), IndexError("private"),
                      AssertionError("private"), KeyboardInterrupt()):
            for module in (driver, kit):
                with self.subTest(error=type(error).__name__, module=module.__name__):
                    out = io.StringIO()
                    with patch.object(module, "main", side_effect=error), contextlib.redirect_stdout(out):
                        code = module.entrypoint()
                    self.assertEqual(code, 1)
                    self.assertIn("FAIL ", out.getvalue())
                    self.assertNotIn("private", out.getvalue())
                    self.assertNotIn("Traceback", out.getvalue())
                    if module is kit:
                        self.assertTrue(out.getvalue().rstrip().endswith("DONE"))
        # Owned app is insulated from Terminal's Ctrl-C, so cleanup controls its exit.
        with patch.object(kit.subprocess, "Popen") as popen:
            kit.launch_app(["owned-app"], {}, io.StringIO())
            self.assertIs(popen.call_args.kwargs["start_new_session"], True)

    def test_11_budget_and_progress(self):
        import inspect
        self.assertEqual(inspect.signature(kit.stream_driver).parameters["budget"].default, 1200)
        source = (ROOT / "scripts/lib/show-driver.py").read_text()
        self.assertIn('print(f"STEP {n}/30', source)

    def test_12_color_area_and_too_small_exclusive_regions(self):
        regions = json.loads(driver.probe.REGION_FILE.read_text())
        x0, y0, x1, y1 = regions["homeColor"]["region"]
        self.assertGreaterEqual((x1 - x0) * (y1 - y0), 150)
        boxes = {name: (0, 0, 20, 20) for name in driver.probe.regions()}
        with patch.object(driver.probe, "regions", return_value=boxes):
            measured = driver.channel_pixels(state_after(0), "1", frame(), frame())
        self.assertEqual(measured["regions"], {})
        self.assertTrue(any("too small" in x for x in measured["apiOnly"]))
        with self.assertRaisesRegex(RuntimeError, "150"):
            calibration.home_color_region(driver.probe, frame())

    def test_13_log_environment_is_honoured_by_both_launchers(self):
        for name in ("KEYS", "API"):
            source = (ROOT / f"scripts/kit/RUN-SHOW-{name}.command").read_text()
            self.assertIn('${S7A_KEEP_LOGS:-1}', source)
            self.assertNotIn('--keep-logs', source)
        with patch.dict(os.environ, {"S7A_KEEP_LOGS": "0"}):
            self.assertFalse(kit.keep_logs_default())
        with patch.dict(os.environ, {"S7A_KEEP_LOGS": "1"}):
            self.assertTrue(kit.keep_logs_default())

    def test_14_template_is_only_item_source(self):
        self.assertFalse(hasattr(driver, "ITEMS"))
        document = json.loads((ROOT / "fixtures/test-shows/basketball.show.json").read_text())
        self.assertEqual(driver.TARGETS, {i["takeId"]: (i["target"]["channelId"], i["target"]["layer"]) for i in document["items"]})

    def test_15_check_paths_no_done_and_no_pixels_not_acceptance(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); minimal_kit(root)
            output = io.StringIO()
            with patch.object(sys, "argv", ["show-kit.py", "--check-paths", str(root)]), contextlib.redirect_stdout(output):
                self.assertEqual(kit.entrypoint(), 0)
            self.assertNotIn("DONE", output.getvalue())
        self.assertEqual(driver.final_line(True), "PASS (no pixels: not acceptance)")
        self.assertEqual(driver.final_line(False), "PASS")

    def test_16_desktop_only_capture_is_not_window_evidence(self):
        with tempfile.TemporaryDirectory() as temp:
            png = Path(temp) / "window.png"
            # A non-empty PNG is not sufficient, nor is one of the wrong dimensions.
            png.write_bytes(b"\x89PNG\r\n\x1a\n" + struct.pack(">I", 13) + b"IHDR" + struct.pack(">II", 480, 270))
            with self.assertRaisesRegex(RuntimeError, "screenshot check failed"):
                keys.verify_window_capture(png, {"id": 0, "width": 480, "height": 270})
            with self.assertRaisesRegex(RuntimeError, "screenshot check failed"):
                keys.verify_window_capture(png, {"id": 7, "width": 800, "height": 600})
            self.assertEqual(keys.verify_window_capture(png, {"id": 7, "width": 480, "height": 270}), (480, 270))
        for file in ("scripts/kit/SHOW.md", "docs/test-shows/basketball-show.md"):
            text = (ROOT / file).read_text()
            for permission in ("Automation", "Accessibility", "Screen Recording"):
                self.assertIn(permission, text)
        self.assertIn("Usopp", (ROOT / "scripts/kit/SHOW.md").read_text())


if __name__ == "__main__":
    unittest.main()
