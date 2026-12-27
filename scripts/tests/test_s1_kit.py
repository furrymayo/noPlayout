"""Pure S1 kit checks; Python 3.9 stdlib, no live engine needed."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))
import s1_common as common

spec = importlib.util.spec_from_file_location("s1_rows_test", ROOT / "scripts/lib/s1-rows.py")
assert spec is not None and spec.loader is not None
rows = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rows)


class S1KitTests(unittest.TestCase):
    def clock(self, display, value=463200, running=True, tenths=True):
        return {"display": display, "valueMs": value, "running": running,
                "anchorServerUs": 1000000 if running else None,
                "direction": "down", "tenthsUnderMinute": tenths}

    def test_rows_launchers_export_kit_binary_and_host_paths(self):
        for launcher in ("RUN-S1-ROWS.command", "RUN-S1-D038-CLOCK.command"):
            text = (ROOT / "scripts/kit" / launcher).read_text()
            self.assertIn('export NOPLAYOUT_BIN="$KIT/bin"', text)
            self.assertIn('NOPLAYOUT_HOST_DIR="$KIT/bin/host"', text)

    def test_rows_find_ndi_receiver_without_inherited_noplayout_environment(self):
        driver = rows.driver
        names = ["Main", "Video Board"]
        api = MagicMock()
        api.call.return_value = {"ndi": {"runtime": {"state": "ok"}},
                                 "channels": [{"ndi": {"senders": [{"name": name, "state": "sending"}]}}
                                              for name in names]}
        watch = {"elapsedMs": 0, "sources": [{"name": name, "found": True, "ageMs": 0, "frames": 2}
                                             for name in names]}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            oracle = root / "bin/noplayout-oracle"
            oracle.parent.mkdir()
            oracle.write_text("#!/bin/sh\nexit 0\n")
            oracle.chmod(0o755)
            engine = type("Engine", (), {"api": api})()
            with patch.dict(driver.os.environ, {}, clear=True), \
                    patch.object(rows, "ROOT", root), \
                    patch.object(driver, "NDI_WATCH", None), \
                    patch.object(driver, "RESULTS", root), \
                    patch.object(driver.subprocess, "Popen") as popen, \
                    patch.object(driver, "read_ndi_watch", return_value=watch):
                popen.return_value.configure_mock(pid=1, returncode=0)
                popen.return_value.poll.return_value = None
                run = rows.Rows(engine, root, True)
                # Both row call sites must supply the kit bin path. Re-enter the startup
                # path for execute too, rather than letting an existing watcher hide it.
                with patch.object(rows.threading, "Thread"):
                    run.start_watch()
                self.assertEqual(popen.call_args.args[0][0], str(oracle))
                driver.stop_ndi_watch()
                run.execute("1", lambda: None)
                self.assertEqual(popen.call_count, 2)
                self.assertEqual(popen.call_args.args[0][0], str(oracle))
                driver.stop_ndi_watch()

    def test_countdown_round_up_display_not_raw_anchor(self):
        clock = self.clock("7:44")
        result = common.clock_check("7:44", clock, {"utcUs": 1000000})
        self.assertTrue(result["ok"])
        self.assertEqual(result["liveMs"], 463200)
        self.assertEqual(result["expectedDisplayMs"], 464000)
        self.assertEqual(result["unitMs"], 1000)
        self.assertTrue(common.clock_check("7:43", clock, {"utcUs": 1000000})["ok"])
        self.assertFalse(common.clock_check("7:42", clock, {"utcUs": 1000000})["ok"])

    def test_tenths_round_up_and_minute_transition(self):
        clock = self.clock("42.4", 42310)
        self.assertTrue(common.clock_check("42.3", clock, {"utcUs": 1000000})["ok"])
        self.assertTrue(common.clock_check("42.5", clock, {"utcUs": 1000000})["ok"])
        self.assertFalse(common.clock_check("42.2", clock, {"utcUs": 1000000})["ok"])
        clock = self.clock("1:00", 59950)
        self.assertEqual(common.clock_check("1:00", clock, {"utcUs": 1000000})["unitMs"], 1000)
        clock = self.clock("59.9", 59900)
        self.assertTrue(common.clock_check("1:00", clock, {"utcUs": 1000000})["ok"])
        self.assertEqual(common.clock_check("1:00", clock, {"utcUs": 1000000})["unitMs"], 100)

    def test_clock_elapsed_running_stopped_and_up(self):
        clock = self.clock("7:43")
        self.assertEqual(common.clock_ms(clock, {"utcUs": 2200000}), 462000)
        clock["direction"] = "up"
        self.assertEqual(common.clock_ms(clock, {"utcUs": 2200000}), 464400)
        clock["running"] = False
        clock["anchorServerUs"] = None
        self.assertEqual(common.clock_ms(clock, {"utcUs": 2200000}), 463200)
        clock = self.clock("0.0", 100)
        self.assertEqual(common.clock_ms(clock, {"utcUs": 2200000}), 0)

    def test_verdict_fail_closed(self):
        self.assertEqual(common.row_verdict({"engine": {"ok": True}}, ("engine", "picture")), "FAIL")
        self.assertEqual(common.row_verdict({"engine": {"ok": True}, "picture": {"ok": True}}), "PASS")
        for checks in ({}, {"a": {}}, {"a": {"ok": 1}}, {"a": {"ok": False}},
                       {"engine": {"ok": True}, "picture": {"ok": False}}):
            self.assertEqual(common.row_verdict(checks), "FAIL")

    def test_foreign_engine_and_app_refused_without_signals_or_arguments(self):
        for process in ("/somewhere/noplayout-engine", "/somewhere/noPlayout.app/Contents/MacOS/noplayout-app", "noPlayout"):
            with self.assertRaisesRegex(common.Failure, "Another noPlayout"):
                common.refuse_foreign_processes(["/usr/bin/python3", process])
        common.refuse_foreign_processes(["nocommsd", "/kit/bin/noplayout-oracle", "python3"])
        with patch.object(common.subprocess, "run") as run:
            run.return_value.stdout = "/other/noplayout-engine\n"
            with self.assertRaises(common.Failure):
                common.refuse_foreign_processes()
            self.assertEqual(run.call_args.args[0], ["ps", "-A", "-o", "comm="])

    def test_result_name_has_literal_privacy_label(self):
        self.assertEqual(common.result_name("20261208T000000Z"), "host-20261208T000000Z-s1-rows")
        self.assertEqual(common.result_name("stamp"), "host-stamp-s1-rows")

    def test_atomic_json_writer_preserves_failure_and_numbers(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "s1-rows.json"
            value = {"ok": False, "reason": "picture refused", "match": 0,
                     "fraction": .3, "startedAt": common.utc()}
            common.write_json(file, value)
            self.assertEqual(json.loads(file.read_text()), value)
            self.assertFalse(file.with_suffix(".json.tmp").exists())
            value["ok"] = True
            common.write_json(file, value)
            self.assertTrue(json.loads(file.read_text())["ok"])

    def test_row_failure_is_retained_not_retried_into_pass(self):
        engine = type("Engine", (), {"api": None})()
        with tempfile.TemporaryDirectory() as directory:
            run = rows.Rows(engine, Path(directory), False)
            with self.assertRaises(common.Failure):
                run.execute("1", lambda: run.check("1", "picture", {"ok": False, "match": .1}))
            result = json.loads((Path(directory) / "s1-rows.json").read_text())
            self.assertEqual(result["verdict"], "FAIL")
            self.assertEqual(result["rows"]["1"]["verdict"], "FAIL")
            self.assertIn("endedAt", result["rows"]["1"])
            self.assertEqual(result["rows"]["3"]["reason"], "not run")

    def test_discovery_mismatch_never_adopts_or_stops_foreign_api(self):
        with tempfile.TemporaryDirectory() as directory:
            engine = common.OwnedEngine(Path(directory))
            child = MagicMock(pid=123)
            child.poll.return_value = None
            child.returncode = 0
            foreign = MagicMock(port=engine.port)
            with patch.object(common.kit, "launch_app", return_value=child), \
                    patch.object(common.kit, "discover", return_value=(foreign, 456)):
                with self.assertRaisesRegex(common.Failure, "Refused to attach"):
                    engine.start()
            self.assertIsNone(engine.api)
            engine.close()
            foreign.call.assert_not_called()
            child.send_signal.assert_called_once_with(common.signal.SIGTERM)

    def test_failure_metadata_overrides_all_row_passes(self):
        engine = type("Engine", (), {"api": None})()
        with tempfile.TemporaryDirectory() as directory:
            run = rows.Rows(engine, Path(directory), False)
            for row in run.rows.values():
                row["verdict"] = "PASS"
            run.failure = "shutdown failed"
            run.save()
            self.assertEqual(json.loads((Path(directory) / "s1-rows.json").read_text())["verdict"], "FAIL")

    def test_api_exposes_measured_status_not_inferred_success(self):
        response = type("Response", (), {"returncode": 0, "stdout": '{"value":2}\n202'})()
        api = common.driver.Api(1, "test-key")
        with patch.object(common.driver.subprocess, "run", return_value=response):
            self.assertEqual(api.call("POST", "/api/v1/variables/home-score/add", {"by": 2}), {"value": 2})
        self.assertEqual(api.last_status, 202)

    def test_all_new_static_dependencies_are_packaging_requirements(self):
        for name in ("RUN-S1-ROWS.command", "S1.md", "scripts/lib/s1_common.py", "scripts/lib/s1-rows.py",
                     "fixtures/test-shows/basketball-s1.show.json"):
            self.assertIn(name, common.kit.PATHS)


if __name__ == "__main__":
    unittest.main()
