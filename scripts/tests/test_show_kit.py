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
import time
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

    def test_show_previews_env_maps_to_settings_and_session(self):
        # D-056 option A acceptance (RUN-SHOW-API-PREVIEWS): SHOW_PREVIEWS=on|off|auto writes
        # ui.previewMonitors true/false/omitted and is recorded in session.json, "auto" included.
        for env, value, recorded in (("on", True, True), ("off", False, False), ("auto", None, "auto"), (None, None, "auto")):
            with patch.dict(kit.os.environ, {}, clear=False):
                kit.os.environ.pop("SHOW_PREVIEWS", None)
                if env is not None:
                    kit.os.environ["SHOW_PREVIEWS"] = env
                self.assertEqual(kit.preview_setting(), value, env)
                ui = kit.settings(18686, previews=value)["ui"]
                if value is None:
                    self.assertNotIn("previewMonitors", ui)
                else:
                    self.assertIs(ui["previewMonitors"], value)
                self.assertEqual(kit.preview_session_value(value), recorded)
        with patch.dict(kit.os.environ, {"SHOW_PREVIEWS": "yes"}):
            with self.assertRaisesRegex(RuntimeError, "SHOW_PREVIEWS"):
                kit.preview_setting()
        self.assertNotIn("previewMonitors", kit.settings(18686)["ui"], "the default is unchanged")
        launcher = ROOT / "scripts/kit/RUN-SHOW-API-PREVIEWS.command"
        self.assertIn('export SHOW_PREVIEWS="on"', launcher.read_text())
        self.assertIn("RUN-SHOW-API-PREVIEWS.command", kit.PATHS)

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
        # "waiting" (no receiver count) is not a failure any more: the kit's own receiver decides.
        with tempfile.TemporaryDirectory() as tmp, self.fake_oracle(tmp, {"NOPLAYOUT Show Main": 12}), \
                contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaisesRegex(driver.Failure, "own NDI receiver got no frames.*Video Board: found, no frames"):
                driver.check_ndi(Api(), require=True, wait=2)

    @contextlib.contextmanager
    def fake_oracle(self, tmp, frames, frozen=False):
        """bin/noplayout-oracle stand-in: writes a watch status until its stdin closes (`frozen`:
        once `<status>.freeze` exists it stops writing but stays alive, like a hung watcher). Its
        `writtenMonoNs` is on the real watcher's clock (`clock::mono_ns`: CLOCK_UPTIME_RAW on
        macOS)."""
        script = Path(tmp) / "noplayout-oracle"
        script.write_text(
            "#!" + sys.executable + "\n"
            "import json, os, sys, threading, time\n"
            "clock = time.CLOCK_UPTIME_RAW if sys.platform == 'darwin' else time.CLOCK_MONOTONIC\n"
            "a = sys.argv[1:]\n"
            "status = a[a.index('--status') + 1]\n"
            "names = [a[i + 1] for i, x in enumerate(a) if x == '--name']\n"
            f"frames = {frames!r}\n"
            f"frozen = {frozen!r}\n"
            "done = threading.Event()\n"
            "threading.Thread(target=lambda: (sys.stdin.read(), done.set()), daemon=True).start()\n"
            "while not done.is_set():\n"
            "    if not (frozen and os.path.exists(status + '.freeze')):\n"
            "        src = [dict(name=n, found=True, connected=n in frames, frames=frames.get(n, 0),\n"
            "                    recentFrames=0, ageMs=40 if n in frames else None, disconnects=0, error=None)\n"
            "               for n in names]\n"
            "        open(status + '.tmp', 'w').write(json.dumps({'kit': 'noplayout-show-ndi-watch',\n"
            "            'writtenMonoNs': time.clock_gettime_ns(clock), 'sources': src}))\n"
            "        os.replace(status + '.tmp', status)\n"
            "    time.sleep(0.05)\n"
            "open(status + '.stopped', 'w').write('stdin closed')\n")
        script.chmod(0o755)
        with patch.dict(driver.os.environ, {"NOPLAYOUT_BIN": tmp}), patch.object(driver, "RESULTS", Path(tmp)):
            try:
                yield
            finally:
                driver.stop_ndi_watch()
        self.assertTrue((Path(tmp) / "ndi-watch.json.stopped").exists(), "watcher must stop when stdin closes")

    def test_ndi_is_proven_by_frames_our_receiver_gets(self):
        # Mini run 2026-12-07: both Studio Monitor windows open, yet the senders counted 0
        # receivers at most checkpoints. The kit now holds its own receivers; "waiting" senders
        # whose frames reach our receiver pass, the same bar proven by received frames.
        class Api:
            def call(self, *args):
                return {"ndi": {"runtime": {"state": "ok"}},
                        "channels": [{"ndi": {"senders": [{"name": "Main", "state": "waiting"}]}},
                                     {"ndi": {"senders": [{"name": "Video Board", "state": "waiting"}]}}]}
        errors = io.StringIO()
        with tempfile.TemporaryDirectory() as tmp, self.fake_oracle(tmp, {"Main": 300, "Video Board": 299}), \
                contextlib.redirect_stderr(errors):
            self.assertEqual(driver.check_ndi(Api(), require=True, wait=5), "received on both channels")
            # Held for the whole run: a later checkpoint reuses the same receivers.
            proc = driver.NDI_WATCH[0]
            self.assertEqual(driver.check_ndi(Api(), require=True, wait=5), "received on both channels")
            self.assertIs(driver.NDI_WATCH[0], proc)
        self.assertIn("NDI receiving: {'Main': 300, 'Video Board': 299}", errors.getvalue())

    def test_ndi_watch_gaps_name_each_reason(self):
        now = {"kit": "noplayout-show-ndi-watch", "elapsedMs": 0, "sources": [
            {"name": "A", "found": True, "ageMs": 40, "frames": 9},
            {"name": "B", "found": True, "ageMs": 4200, "frames": 9},
            {"name": "C", "found": False, "ageMs": None, "frames": 0},
            {"name": "D", "found": True, "ageMs": None, "frames": 0}]}
        self.assertEqual(driver.ndi_watch_gaps(now, ["A", "B", "C", "D", "E"]),
                         {"B": "no frames for 4.2 s", "C": "not found on the network",
                          "D": "found, no frames yet", "E": "not watched"})
        self.assertEqual(driver.ndi_watch_gaps(None, ["A"]), {"A": "our NDI receiver is not reporting"})
        self.assertIn("no NDI runtime", driver.ndi_watch_gaps({"runtimeMissing": True}, ["A"])["A"])

    def write_status(self, tmp, written_ns, sources):
        status = Path(tmp) / "ndi-watch.json"
        status.write_text(json.dumps({"kit": "noplayout-show-ndi-watch", "writtenMonoNs": written_ns,
                                      "sources": sources}))
        return status

    def test_ndi_frame_age_counts_at_the_check_not_at_the_write(self):
        # Review t_5862947a R3: a status written 2.5 s ago with ageMs 900 passed as "received",
        # although the last frame was then at least 3.4 s old. The age at the check is the
        # serialized age plus the time since the write, against the same 1 s bar.
        ms = 1_000_000
        src = lambda age: [{"name": n, "found": True, "ageMs": age, "frames": 10} for n in ("Main", "Board")]
        names = ["Main", "Board"]
        with tempfile.TemporaryDirectory() as tmp:
            now = 50_000 * ms
            gaps = lambda written, age: driver.ndi_watch_gaps(
                driver.read_ndi_watch(self.write_status(tmp, written, src(age)), now_ns=now), names)
            # The reviewer's stopped writer: refused on both channels.
            self.assertEqual(gaps(now - 2500 * ms, 900),
                             {n: "our NDI receiver stopped reporting 2.5 s ago" for n in names})
            # Fresh, and the boundary on both sides of 1000 ms.
            self.assertEqual(gaps(now - 100 * ms, 40), {})
            self.assertEqual(gaps(now - 400 * ms, 600), {})
            self.assertEqual(gaps(now - 401 * ms, 600), {n: "no frames for 1.0 s" for n in names})
            self.assertEqual(gaps(now - 300 * ms, 900), {n: "no frames for 1.2 s" for n in names})
            self.assertEqual(gaps(now, 1000), {})
            self.assertEqual(gaps(now, 1001), {n: "no frames for 1.0 s" for n in names})
            # A status from the future (another clock, another boot) proves nothing.
            self.assertEqual(gaps(now + 5 * ms, 40),
                             {n: "our NDI receiver's status is dated in the future" for n in names})
            # No frame yet stays its own reason.
            self.assertEqual(gaps(now - 100 * ms, None), {n: "found, no frames yet" for n in names})
            # A bad frame age is refused, not compared.
            for bad in (-5, "40", 4.5, True):
                self.assertIn("bad frame age", gaps(now - 100 * ms, bad)["Main"])
            # A status without a usable write time (an older watcher, a corrupt file) is refused.
            for written in (None, -1, "50000000000", 1.5, True):
                self.assertEqual(gaps(written, 40),
                                 {n: "our NDI receiver's status has no write time" for n in names})
            # Unreadable or not an object: not reporting.
            status = Path(tmp) / "ndi-watch.json"
            for text in ("{", "[]", ""):
                status.write_text(text)
                self.assertIsNone(driver.read_ndi_watch(status, now_ns=now))
            self.assertIsNone(driver.read_ndi_watch(Path(tmp) / "absent.json", now_ns=now))
            # The missing-runtime failure is unchanged.
            status.write_text(json.dumps({"kit": "noplayout-show-ndi-watch", "runtimeMissing": True, "places": 2}))
            self.assertIn("no NDI runtime", driver.ndi_watch_gaps(driver.read_ndi_watch(status, now_ns=now), names)["Main"])

    def test_ndi_stale_writer_fails_the_required_check(self):
        # The reviewer's probe end to end through check_ndi: wait=0, a 2.5 s-old status.
        class Api:
            def call(self, *args):
                return {"ndi": {"runtime": {"state": "ok"}},
                        "channels": [{"ndi": {"senders": [{"name": n, "state": "sending"}]}} for n in ("Main", "Board")]}
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()):
            status = self.write_status(tmp, driver.watch_clock_ns() - 2_500_000_000,
                                       [{"name": n, "found": True, "ageMs": 900, "frames": 10} for n in ("Main", "Board")])
            with patch.object(driver, "NDI_WATCH", (None, status)):
                with self.assertRaisesRegex(driver.Failure, "stopped reporting"):
                    driver.check_ndi(Api(), require=True, wait=0)

    def test_ndi_frozen_watcher_fails_within_the_wait(self):
        # A watcher process that is alive but no longer writes (hung) must not keep passing.
        class Api:
            def call(self, *args):
                return {"ndi": {"runtime": {"state": "ok"}},
                        "channels": [{"ndi": {"senders": [{"name": "Main", "state": "sending"}]}}]}
        with tempfile.TemporaryDirectory() as tmp, self.fake_oracle(tmp, {"Main": 30}, frozen=True), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(driver.check_ndi(Api(), require=True, wait=5), "received on both channels")
            status = driver.NDI_WATCH[1]
            Path(str(status) + ".freeze").touch()
            time.sleep(1.4)
            with self.assertRaisesRegex(driver.Failure, "Main: our NDI receiver stopped reporting"):
                driver.check_ndi(Api(), require=True, wait=0)

    def test_missing_oracle_is_a_clear_failure(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(driver.os.environ, {"NOPLAYOUT_BIN": tmp}):
            with self.assertRaisesRegex(driver.Failure, "bin/noplayout-oracle"):
                driver.start_ndi_watch(["Main"], Path(tmp) / "s.json")

    def test_failure_line_names_engine_refusals(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "app.log"
            log.write_text("2026-12-08T01:19:36Z  INFO noplayout_core::x: fine\n"
                           "2026-12-08T01:19:37.750331Z  WARN noplayout_core::http::rebind: cross-origin "
                           "state-changing request refused origin=tauri://localhost\n"
                           "noplayout-output: pacer 1 Hz: WARN not core\n")
            lines = driver.app_log_excerpt(log)
        self.assertEqual(len(lines), 1)
        self.assertEqual(driver.refused_requests(lines), 1)
        self.assertEqual(driver.app_log_excerpt(Path("/nonexistent/app.log")), [])


if __name__ == "__main__":
    unittest.main()
