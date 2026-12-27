#!/usr/bin/env python3
"""Receiver lifecycle evidence uses real child processes, without NDI or the engine."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import test_show_kit

# Reuse the existing healthy receiver without inheriting its test methods.
driver = test_show_kit.load("receiver_exit_driver_test", "show-driver.py")
NAMES = ("Main", "Board")


class Api:
    def call(self, *args):
        return {"ndi": {"runtime": {"state": "ok"}}, "channels": [
            {"ndi": {"senders": [{"name": n, "state": "sending"}]}} for n in NAMES]}


class ReceiverExitTests(unittest.TestCase):
    @contextlib.contextmanager
    def receiver(self, tmp, ending="signal", write=True, found=False):
        root = Path(tmp)
        script = root / "noplayout-oracle"
        script.write_text(
            "#!" + sys.executable + "\n"
            "import json, os, signal, sys, time\n"
            "from pathlib import Path\n"
            "args = sys.argv[1:]\n"
            "status = Path(args[args.index('--status') + 1])\n"
            "with (status.parent / 'spawns').open('a') as out: out.write('spawn\\n')\n"
            "clock = time.CLOCK_UPTIME_RAW if sys.platform == 'darwin' else time.CLOCK_MONOTONIC\n"
            f"if {write!r}:\n"
            f"    sources = [dict(name=n, found={found!r}, frames=0, ageMs=None) for n in {NAMES!r}]\n"
            "    status.write_text(json.dumps(dict(writtenMonoNs=time.clock_gettime_ns(clock), sources=sources)))\n"
            f"if {ending == 'signal'!r}:\n"
            "    signal.signal(signal.SIGTERM, signal.SIG_DFL)\n"
            "    os.kill(os.getpid(), signal.SIGTERM)\n"
            f"if {ending == 'hold'!r}:\n"
            "    sys.stdin.read()\n"
            "    time.sleep(60)\n"
            "sys.exit(3)\n")
        script.chmod(0o755)
        with patch.object(driver, "RESULTS", root), contextlib.redirect_stderr(io.StringIO()) as logs:
            try:
                yield logs
            finally:
                driver.stop_ndi_watch()

    def records(self, tmp):
        return [json.loads(line) for line in (Path(tmp) / "receiver-events.jsonl").read_text().splitlines()]

    def stopped(self, tmp, wording):
        with self.assertRaisesRegex(driver.Failure, "infrastructure stop:.*" + wording) as caught:
            driver.check_ndi(Api(), require=True, wait=30, bin_dir=tmp)
        self.assertIsInstance(caught.exception, driver.ReceiverStopped)
        self.assertIn("the kit's own NDI receiver ended", str(caught.exception))
        self.assertIn("not a product result", str(caught.exception))
        return caught.exception

    def test_signal_exit_is_an_infrastructure_stop(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp) as logs:
            self.stopped(tmp, "SIGTERM.*before it found any source")
            records = self.records(tmp)
            self.assertEqual(len(records), 1)
            record = records[0]
            self.assertEqual(record["event"], "receiver-exit")
            self.assertEqual(record["how"], "already-exited")
            self.assertEqual(record["returncode"], -15)
            self.assertEqual(record["signal"], "SIGTERM")
            self.assertIsNone(record["exitCode"])
            self.assertIs(record["foundAnySource"], False)
            self.assertGreater(record["pid"], 0)
            self.assertGreaterEqual(record["elapsedS"], 0)
            self.assertEqual(record["elapsedS"], round(record["elapsedS"], 3))
            self.assertEqual(record["stage"], driver.STAGE)
            self.assertIn("signal=SIGTERM", logs.getvalue())
            self.assertIsNone(driver.stop_ndi_watch())
            self.assertEqual(self.records(tmp), records)

    def test_exit_code_is_an_infrastructure_stop(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit"):
            self.stopped(tmp, "exit code 3.*before it found any source")
            record, = self.records(tmp)
            self.assertEqual(record["how"], "already-exited")
            self.assertEqual(record["returncode"], 3)
            self.assertEqual(record["exitCode"], 3)
            self.assertIsNone(record["signal"])
            self.assertIs(record["foundAnySource"], False)

    @contextlib.contextmanager
    def healthy(self, tmp):
        with patch.object(test_show_kit, "driver", driver), \
                test_show_kit.Tests().fake_oracle(tmp, {n: 12 for n in NAMES}), \
                contextlib.redirect_stderr(io.StringIO()) as logs:
            yield logs

    def test_commanded_stop_records_success_beside_status_without_results(self):
        with tempfile.TemporaryDirectory() as tmp, self.healthy(tmp):
            # s1-rows owns a status path without setting RESULTS.
            with patch.object(driver, "RESULTS", None):
                driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
                self.assertEqual(driver.check_ndi(Api(), require=True), "received on both channels")
                record = driver.stop_ndi_watch()
            self.assertIsInstance(record, dict)
            self.assertEqual(record["how"], "stdin-close")
            self.assertEqual(record["exitCode"], 0)
            self.assertEqual(record["returncode"], 0)
            self.assertIsNone(record["signal"])
            self.assertIs(record["foundAnySource"], True)
            self.assertEqual(self.records(tmp), [record])
            self.assertIsNone(driver.NDI_WATCH)

    def test_signal_exit_is_not_retried(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp):
            self.stopped(tmp, "SIGTERM")
            self.assertEqual((Path(tmp) / "spawns").read_text().splitlines(), ["spawn"])
            self.assertIsNone(driver.NDI_WATCH)

    def test_stale_predecessor_does_not_count_as_found(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit", write=False):
            (Path(tmp) / "ndi-watch.json").write_text(json.dumps({
                "writtenMonoNs": driver.watch_clock_ns() - 1,
                "sources": [{"name": n, "found": True, "frames": 0, "ageMs": None} for n in NAMES]}))
            self.stopped(tmp, "before it found any source")
            record, = self.records(tmp)
            self.assertIs(record["foundAnySource"], False)
            self.assertEqual(record["exitCode"], 3)

    def test_unwritable_events_directory_logs_and_returns(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit") as logs:
            driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
            driver.NDI_WATCH[0].wait()  # The fake exits on its own, without a startup deadline.
            root = Path(tmp)
            root.chmod(0o500)
            try:
                record = driver.stop_ndi_watch()
            finally:
                root.chmod(0o700)
            self.assertIsInstance(record, dict)
            self.assertEqual(record["exitCode"], 3)
            self.assertIsNone(driver.NDI_WATCH)
            self.assertFalse((root / "receiver-events.jsonl").exists())
            self.assertIn("could not write receiver-events.jsonl", logs.getvalue())
            self.assertNotIn(tmp, logs.getvalue())

    def test_exit_after_finding_sources_is_an_infrastructure_stop(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit", found=True):
            self.stopped(tmp, "exit code 3.*after it had found sources")
            record, = self.records(tmp)
            self.assertIs(record["foundAnySource"], True)

    def test_already_exited_receiver_is_checked_before_health(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit"):
            driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
            driver.NDI_WATCH[0].wait()  # No first-exec timeout: this fake exits on its own.
            with patch.object(Api, "call", side_effect=AssertionError("health must not hide receiver exit")):
                self.stopped(tmp, "exit code 3")
            self.assertIsNone(driver.NDI_WATCH)

    def test_entrypoint_keeps_fail_prefix_and_exit_one(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit"), \
                patch.object(driver, "main", side_effect=lambda: driver.check_ndi(Api(), require=True, bin_dir=tmp)), \
                patch.object(driver, "STAGE", "receiver-check"), \
                contextlib.redirect_stderr(io.StringIO()) as logs, contextlib.redirect_stdout(logs):
            self.assertEqual(driver.entrypoint(), 1)
            self.assertIn("FAIL receiver-check: infrastructure stop:", logs.getvalue())
            self.assertIn("not a product result", logs.getvalue())

    def test_stdin_timeout_kills_and_reaps_receiver(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="hold"):
            driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
            proc = driver.NDI_WATCH[0]
            try:
                record = driver.stop_ndi_watch()
            finally:
                proc.wait()  # Reap even the old driver's kill-without-wait RED control.
            self.assertIsInstance(record, dict)
            self.assertEqual(record["how"], "killed-after-timeout")
            self.assertEqual(record["returncode"], -9)
            self.assertEqual(record["signal"], "SIGKILL")
            self.assertIsNone(record["exitCode"])
            self.assertEqual(self.records(tmp), [record])

    def test_unknown_signal_uses_numeric_name(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit"):
            driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
            proc = driver.NDI_WATCH[0]
            proc.wait()
            # A reaped child is safe to give an otherwise unrepresentable platform signal.
            with patch.object(proc, "returncode", -999):
                record = driver.stop_ndi_watch()
            self.assertIsInstance(record, dict)
            self.assertEqual(record["signal"], "SIG999")
            self.assertIsNone(record["exitCode"])

    def test_broken_stderr_does_not_mask_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp, self.receiver(tmp, ending="exit"):
            driver.start_ndi_watch(NAMES, Path(tmp) / "ndi-watch.json", bin_dir=tmp)
            driver.NDI_WATCH[0].wait()
            with patch.object(driver, "log", side_effect=OSError("closed stderr")):
                record = driver.stop_ndi_watch()
            self.assertIsInstance(record, dict)
            self.assertEqual(record["exitCode"], 3)
            self.assertEqual(self.records(tmp), [record])


if __name__ == "__main__":
    unittest.main()
