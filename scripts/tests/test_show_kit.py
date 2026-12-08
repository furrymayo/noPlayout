#!/usr/bin/env python3
"""Stdlib regression tests for the acceptance driver; no engine or keyboard access."""
import contextlib
import copy
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts/lib" / file)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


driver = load("show_driver_test", "show-driver.py")
kit = load("show_kit_test", "show-kit.py")


def snapshot(expected):
    channels = {}
    tally = []
    for n, (ch, layer) in driver.TARGETS.items():
        tally.append({"takeId": n, "onAir": [{"channel": ch, "layer": layer}]
                      if any(x[0] == n for x in expected.air[ch].values()) else [],
                      "cued": [ch] if expected.cued[ch] == n else []})
    for ch in ("1", "2"):
        channels[ch] = {"onAir": [{"layer": layer, "takeId": n, "step": step}
                                 for layer, (n, step) in expected.air[ch].items()],
                        "cued": {"takeId": expected.cued[ch]} if expected.cued[ch] else None}
    return {"channels": channels, "tally": tally, "pending": {},
            "selected": driver.stable_id(expected.selected) if expected.selected else None}


class Tests(unittest.TestCase):
    def test_all_30_expected_states_and_eight_checkpoints(self):
        e = driver.Expected()
        for _, operations in driver.STEPS:
            for op in operations:
                e.apply(op)
            self.assertTrue(e.matches(snapshot(e)))
        self.assertEqual(len(driver.STEPS), 30)
        self.assertEqual(list(driver.CHECKPOINTS), [3, 5, 8, 12, 16, 20, 24, 30])
        self.assertEqual(e.air, {"1": {}, "2": {}})
        self.assertEqual(e.cued, {"1": 10, "2": None})

    def test_state_negative_controls(self):
        e = driver.Expected()
        e.apply(("cue", 10))
        e.apply(("take", 10))
        good = snapshot(e)
        bads = []
        bad = copy.deepcopy(good)
        bad["selected"] = None
        bads.append(bad)
        bad = copy.deepcopy(good)
        bad["pending"] = {"item": ["homeColor"]}
        bads.append(bad)
        for field, value in (("layer", 3), ("takeId", 11), ("step", 1)):
            bad = copy.deepcopy(good)
            bad["channels"]["1"]["onAir"][0][field] = value
            bads.append(bad)
        bad = copy.deepcopy(good)
        bad["channels"]["1"]["cued"] = {"takeId": 12}
        bads.append(bad)
        bad = copy.deepcopy(good)
        bad["tally"] = []
        bads.append(bad)
        for state in bads:
            self.assertFalse(e.matches(state))

    def test_runtime_occlusion_and_absent_matchup(self):
        e = driver.Expected()
        baseline = [[(0, 0, 0)] * 480 for _ in range(270)]
        drawn = [[(200, 100, 20)] * 480 for _ in range(270)]
        measured = driver.channel_pixels(snapshot(e), "1", baseline, baseline)
        self.assertNotIn("matchup", measured["regions"])
        e.apply(("take", 2))
        measured = driver.channel_pixels(snapshot(e), "1", drawn, baseline)
        self.assertEqual(len(measured["apiOnly"]), 5)
        self.assertEqual(set(measured["regions"]), {"matchup"})
        self.assertTrue(all("covered by matchup" in x for x in measured["apiOnly"]))

    def test_hash_mismatch_refuses_before_show_mutations(self):
        template = json.loads((ROOT / "fixtures/test-shows/basketball.show.json").read_text())
        entries = []
        for item in template["items"]:
            n = item["takeId"]
            suffix = driver.package_ids()[item["graphic"]["versionHash"]].removeprefix("bball-")
            if any(x["id"] == suffix for x in entries):
                continue
            item = next(x for x in template["items"] if x["takeId"] == n)
            entries.append({"id": suffix, "current": item["graphic"]["versionHash"]})

        class Api:
            def __init__(self):
                self.calls = []

            def call(self, method, path, body=None, upload=None):
                self.calls.append((method, path))
                if path == "/api/v1/playout":
                    return snapshot(driver.Expected())
                if path == "/api/v1/health":
                    return {"channels": [{"id": ch, "format": {"width": 1920, "height": 1080,
                            "rate_num": 60000, "rate_den": 1001}} for ch in ("1", "2")]}
                if path == "/api/v1/library/import":
                    return {}
                if path == "/api/v1/library":
                    return {"graphics": entries}
                if path.startswith("/api/v1/library/"):
                    return {"manifest": {"id": "bball-" + path.rsplit("/", 1)[1]}}
                raise AssertionError("show mutation after hash mismatch")

        entries[0]["current"] = "0" * 64
        api = Api()
        with tempfile.TemporaryDirectory(prefix="show-hash-test-") as temp:
            with self.assertRaisesRegex(driver.Failure, "hash differs"):
                driver.setup(api, Path(temp))
        self.assertFalse(any(path.startswith("/api/v1/shows") for _, path in api.calls))
        entries[0]["current"] = next(x for x in template["items"] if x["takeId"] == 1)["graphic"]["versionHash"]
        with tempfile.TemporaryDirectory(prefix="show-calibration-hash-test-") as temp:
            file = Path(temp) / "calibration.json"
            doc = json.loads(driver.probe.REGION_FILE.read_text())
            doc["graphics"]["scorebug"]["versionHash"] = "0" * 64
            file.write_text(json.dumps(doc))
            with patch.object(driver.probe, "REGION_FILE", file):
                with self.assertRaisesRegex(driver.Failure, "differs from calibration"):
                    driver.setup(Api(), Path(temp))

    def test_path_manifest_missing_and_escape_refused(self):
        with tempfile.TemporaryDirectory(prefix="kit-path-test-") as temp:
            root = Path(temp)
            import shutil
            for name in kit.PATHS:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                if name.startswith("fixtures/basketball-ograf-package/"):
                    shutil.copytree(ROOT / name, path)
                elif name.startswith("fixtures/test-shows/"):
                    shutil.copyfile(ROOT / name, path)
                else:
                    path.touch()
            kit.check_paths(root)
            (root / "VERSION").unlink()
            with self.assertRaisesRegex(RuntimeError, "VERSION"):
                kit.check_paths(root)
            (root / "VERSION").symlink_to(ROOT / "Cargo.toml")
            with self.assertRaisesRegex(RuntimeError, "escaping"):
                kit.check_paths(root)

    def test_keyboard_dry_run_never_executes_osascript(self):
        import show_keys
        with patch.object(show_keys.subprocess, "run", side_effect=AssertionError("OS call in dry-run")):
            with patch.object(show_keys, "process_tree", return_value=[{"pid": 1}]):
                show_keys.self_test(driver.STEPS)

    def test_refused_accessibility_is_plain_and_no_stderr_leak(self):
        import show_keys
        result = type("Result", (), {"returncode": 1, "stderr": "private detail (1002)", "stdout": ""})()
        with patch.object(show_keys.subprocess, "run", return_value=result):
            with self.assertRaisesRegex(RuntimeError, "not yet allowed") as failure:
                show_keys.apple("ignored")
            self.assertNotIn("private detail", str(failure.exception))

    @unittest.skipUnless(sys.platform == "darwin", "macOS AppleScript compiler")
    def test_applescript_sources_compile_without_execution(self):
        import show_keys
        import subprocess
        sources = []
        with patch.object(show_keys, "APP_PID", 1):
            with patch.object(show_keys, "apple", side_effect=lambda text: sources.append(text) or ""):
                show_keys.activate()
                show_keys.key(36, modifiers=("shift",))
                show_keys.key(text="h")
                show_keys.focused()
        with tempfile.TemporaryDirectory(prefix="show-applescript-test-") as temp:
            for n, source in enumerate(sources):
                file = Path(temp) / f"source-{n}.applescript"
                file.write_text(source)
                result = subprocess.run(["osacompile", "-o", str(file.with_suffix(".scpt")), str(file)],
                                        capture_output=True, timeout=5)
                self.assertEqual(result.returncode, 0, "generated System Events source does not compile")

    def test_profile_cleanup_respects_live_os_lock(self):
        import fcntl
        with tempfile.TemporaryDirectory(prefix="show-cleanup-test-") as temp:
            raw = Path(temp) / "profile"
            (raw / "data").mkdir(parents=True)
            lock = raw / "data/engine.lock"
            lock.touch()
            with lock.open("r+") as handle:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                kit.cleanup_profile(raw)
                self.assertTrue(raw.exists())
            kit.cleanup_profile(raw)
            self.assertFalse(raw.exists())

    def test_ndi_missing_and_not_sending_are_not_passes(self):
        class Api:
            state = "missing"
            def call(self, *args):
                return {"ndi": {"runtime": {"state": self.state}},
                        "channels": [{"ndi": {"senders": [{"state": "off"}]}}]}
        api = Api()
        with self.assertRaisesRegex(driver.Failure, "required"):
            driver.check_ndi(api, require=True)
        self.assertIn("monitor-only", driver.check_ndi(api))
        api.state = "ok"
        with self.assertRaisesRegex(driver.Failure, "not sending"):
            driver.check_ndi(api)

    def test_ndi_found_uses_the_engine_wire_value(self):
        # Mini run 2026-12-07: the driver compared against "found"; the engine serialises
        # RuntimeState::Ok as "ok" (outputs.rs, serde snake_case), so a found runtime failed.
        source = (ROOT / "crates/noplayout-core/src/outputs.rs").read_text()
        enum = source[source.index("pub enum RuntimeState {"):]
        variants = [v.strip().rstrip(",").lower() for v in enum[enum.index("{") + 1:enum.index("}")].splitlines()
                    if v.strip() and not v.strip().startswith("#")]
        self.assertIn("ok", variants)

        class Api:
            def call(self, *args):
                return {"ndi": {"runtime": {"state": "ok"}},
                        "channels": [{"ndi": {"senders": [{"name": "NOPLAYOUT Show Main", "state": "sending"}]}},
                                     {"ndi": {"senders": [{"name": "NOPLAYOUT Show Video Board", "state": "waiting"}]}}]}
        with self.assertRaisesRegex(driver.Failure, "Video Board.*no NDI receiver.*New Window"):
            driver.check_ndi(Api(), require=True, wait=0)
        Api.call = lambda self, *a: {"ndi": {"runtime": {"state": "ok"}},
                                     "channels": [{"ndi": {"senders": [{"name": "a", "state": "sending"}]}}] * 2}
        self.assertEqual(driver.check_ndi(Api(), require=True), "sending on both channels")

    def test_ndi_waits_for_a_second_studio_monitor_window(self):
        answers = iter(["waiting", "waiting", "sending"])

        class Api:
            def call(self, *args):
                state = next(answers)
                return {"ndi": {"runtime": {"state": "ok"}},
                        "channels": [{"ndi": {"senders": [{"name": "Main", "state": "sending"}]}},
                                     {"ndi": {"senders": [{"name": "Video Board", "state": state}]}}]}
        out = io.StringIO()
        with patch.object(driver.time, "sleep"), contextlib.redirect_stdout(out), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(driver.check_ndi(Api(), require=True), "sending on both channels")
        self.assertEqual(out.getvalue().count("WAIT Video Board has no NDI receiver"), 1)


if __name__ == "__main__":
    unittest.main()
