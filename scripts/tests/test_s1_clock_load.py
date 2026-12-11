"""Clock-load and shell-plan tests. All shell reports here are explicit unit doubles."""
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))
import s1_common as common

clock = common.load("s1_clock_test", "scripts/lib/s1-clock-load.py")
BASE = "d8bdc6c"
TRACE = ROOT / "scripts/tests/fixtures/s1_clock_trace.py"
SNAPSHOT = json.loads((ROOT / "scripts/tests/fixtures/s1-clock-plan-d8bdc6c.json").read_text())
assert SNAPSHOT["baseline"] == BASE and SNAPSHOT["unitFixtureOnly"] is True


def normalize(value, root):
    text = json.dumps(value, sort_keys=True).replace(str(root), "<unit-root>")
    text = re.sub(r"NOPLAYOUT s1b A [0-9]+", "NOPLAYOUT s1b A <pid>", text)
    # Own engine PID is an argument of the helper only, never compared across runs.
    text = re.sub(r'("--engine-pid", )"[0-9]+"', r'\1"<pid>"', text)
    text = re.sub(r'"x-noplayout-token: [^"]+"', '"<launch-credential>"', text)
    text = re.sub(r'"http://[^/\"]+(/api/[^\"]+)"', r'"<loopback>\1"', text)
    return text


def trace_records(root):
    return [json.loads(line) for line in (root / "trace.jsonl").read_text().splitlines()]


class ClockTests(unittest.TestCase):
    def test_writer_is_fail_closed_until_completion_and_preserves_reason(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "s1clock.json"
            result = clock.fresh_result()
            clock.save(out, result)
            saved = json.loads(out.read_text())
            self.assertIs(saved["ok"], False)
            self.assertEqual(saved["liveUpdates"], 0)
            self.assertIn("journalLen", saved["measurement"])
            result.update(ok=False, phase="failed", reason="prepare changed output")
            clock.save(out, result)
            with patch.object(sys, "argv", ["helper", "fail", "--out", str(out)]):
                self.assertFalse(clock.main())
            self.assertEqual(json.loads(out.read_text())["reason"], "prepare changed output")
            result.update(ok=True, phase="complete", liveUpdates=600, sets=2)
            clock.save(out, result)
            with patch.object(sys, "argv", ["helper", "fail", "--out", str(out)]):
                self.assertTrue(clock.main())
            self.assertEqual(json.loads(out.read_text())["liveUpdates"], 600)
            self.assertFalse(out.with_suffix(".json.tmp").exists())

    def test_reset_schedule_keeps_positive_tenths_under_minute(self):
        last_set = 0
        resets = []
        for tenth in range(6001):
            now = tenth / 10
            if clock.reset_due(now, last_set):
                resets.append(now)
                last_set = now
            remaining = clock.VALUE_MS - (now - last_set) * 1000
            self.assertGreater(remaining, 0)
            self.assertLessEqual(remaining, 59900)
        self.assertEqual(resets, [45 * n for n in range(1, 14)])
        self.assertFalse(clock.reset_due(44.99, 0))
        self.assertTrue(clock.reset_due(45, 0))
        with self.assertRaisesRegex(common.Failure, "deadline missed"):
            clock.reset_due(59.9, 0)

    def test_prepare_mapping_imports_then_opens_before_oracle_load(self):
        packages = common.driver.package_ids()
        entries = [{"id": "unit-" + str(n), "current": key} for n, key in enumerate(packages)]
        manifests = {entry["id"]: packages[entry["current"]] for entry in entries}
        calls = []
        class Api:
            def call(self, method, path, body=None, **kwargs):
                calls.append((method, path, body))
                if path == "/api/v1/library":
                    return {"graphics": entries}
                if path.startswith("/api/v1/library/unit-"):
                    return {"manifest": {"id": manifests[path.rsplit("/", 1)[1]]}}
                if path == "/api/v1/shows":
                    return {"id": "unit-show"}
                return {}
        api = Api()
        common.setup(api, target_channel="1")
        common.ctl(api, "command", command={"cmd": "load", "layer": 10})
        paths = [path for _, path, _ in calls]
        self.assertLess(paths.index("/api/v1/library/import"), paths.index("/api/v1/shows"))
        self.assertLess(paths.index("/api/v1/shows/unit-show/open"), paths.index("/api/v1/internal/ctl"))
        items = next(body["items"] for _, path, body in calls if path == "/api/v1/rundown/edits")
        self.assertTrue(all(item["target"]["channelId"] == "1" for item in items))
        self.assertEqual(next(i["target"]["layer"] for i in items if i["takeId"] == 10), 1)

    def test_changed_output_prepare_is_refused_and_written(self):
        class Api:
            def call(self, *args, **kwargs):
                return {}
        clock_var = {"game-clock": {"running": False, "valueMs": 59900}}
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(clock, "owned_health", return_value={"channels": [{"id": "1"}]}), \
                patch.object(common, "ctl", return_value={"instances": []}), \
                patch.object(common, "setup", return_value="unit-show"), \
                patch.object(common, "variables", return_value=(clock_var, {})), \
                patch.object(clock.time, "sleep"), \
                patch.object(clock, "output_identity", side_effect=[[{"outputPid": 1}], [{"outputPid": 2}]]):
            out = Path(directory) / "s1clock.json"
            with self.assertRaisesRegex(common.Failure, "changed oracle output"):
                clock.prepare(Api(), 1, out)
            result = json.loads(out.read_text())
            self.assertFalse(result["ok"])
            self.assertEqual(result["phase"], "failed")

    def test_finish_keeps_clock_and_judge_verdicts_independent_and_drops_profile(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            row = out / "s1b-unit-s1clock"
            (row / "data/logs").mkdir(parents=True)
            (row / "data/engine.lock").touch()
            (row / "data/engine.token").write_text("unit-key")
            (row / "data/logs/engine.log").write_text("unit engine log\n")
            result = clock.fresh_result()
            result.update(ok=True, phase="complete", liveUpdates=600, startedMonoNs=1000, stoppingMonoNs=4000)
            # Explicit coverage-only fixture: not timing or frame-judge evidence.
            (row / "frames.csv").write_text("frame,arrivalUs\n" + "".join("%d,2\n" % n for n in range(35964)))
            clock.save(row / "s1clock.json", result)
            (row / "report.json").write_text('{"unitFixtureOnly":true,"pass":true}')
            self.assertTrue(clock.finish(out))
            self.assertFalse((row / "data").exists())
            self.assertTrue((row / "logs/logs/engine.log").exists())
            self.assertFalse(any(p.name == "engine.token" for p in row.rglob("*")))
            result.update(ok=False, phase="failed", reason="clock stopped")
            clock.save(row / "s1clock.json", result)
            original_report = (row / "report.json").read_bytes()
            self.assertFalse(clock.finish(out))
            self.assertEqual((row / "report.json").read_bytes(), original_report)
            self.assertEqual(json.loads((row / "s1clock.json").read_text())["reason"], "clock stopped")

    def test_coverage_refuses_late_start_short_csv_and_missing_arrivals(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "frames.csv"
            path.write_text("arrivalUs\n" + "2\n" * 35964)
            result = {"startedMonoNs": 1000, "stoppingMonoNs": 4000}
            self.assertTrue(clock.coverage(path, result)["ok"])
            result["startedMonoNs"] = 3000
            self.assertFalse(clock.coverage(path, result)["ok"])
            path.write_text("arrivalUs\n2\n")
            self.assertFalse(clock.coverage(path, result)["ok"])
            path.write_text("arrivalUs\n\"\"\n")
            with self.assertRaises(ValueError):
                clock.coverage(path, result)

    def test_ownership_refusal_happens_before_any_prepare_mutation(self):
        calls = []
        class ForeignApi:
            def call(self, method, path):
                calls.append((method, path))
                return {"engine": {"pid": 2}}
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "s1clock.json"
            with self.assertRaisesRegex(common.Failure, "not the row's owned"):
                clock.prepare(ForeignApi(), 1, out)
            self.assertEqual(calls, [("GET", "/api/v1/health")])
            self.assertFalse(json.loads(out.read_text())["ok"])

    def test_new_files_are_required_in_kit(self):
        for name in ("RUN-S1-D038-CLOCK.command", "scripts/lib/s1-clock-load.py"):
            self.assertIn(name, common.kit.PATHS)


class ShellPlanTests(unittest.TestCase):
    def run_dev(self, source, flag):
        with tempfile.TemporaryDirectory(prefix="s1kit2-plan-") as temp:
            root = Path(temp)
            (root / "scripts/lib").mkdir(parents=True)
            (root / "bin").mkdir()
            (root / "tmp").mkdir()
            script = root / "scripts/dev-ndi-oracle-run.sh"
            script.write_text(source)
            for name in ("noplayout-engine", "noplayout-oracle", "curl"):
                shutil.copy2(TRACE, root / "bin" / name)
                (root / "bin" / name).chmod(0o755)
            shutil.copy2(TRACE, root / "scripts/lib/s1-clock-load.py")
            env = {key: value for key, value in os.environ.items()
                   if not key.startswith("NOPLAYOUT_") and key not in ("S1_CLOCK", "ALPHA_REF", "NDI_LAYOUT", "NDI_FILL", "PORT", "RUST_LOG")}
            env.update(TRACE_ROOT=str(root), TMPDIR=str(root / "tmp"), NOPLAYOUT_BIN=str(root / "bin"),
                       PATH=str(root / "bin") + os.pathsep + os.environ["PATH"])
            if flag is not None:
                env["S1_CLOCK"] = str(flag)
            child = subprocess.Popen(["/bin/bash", str(script), "A", "35964"], env=env,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            try:
                stdout, stderr = child.communicate(timeout=12)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGTERM)
                child.communicate(timeout=3)
                self.fail("unit shell trace timed out")
            self.assertEqual(child.returncode, 0, stderr.decode())
            records = trace_records(root)
            # Entire engine, ctl and receiver argv + NOPLAYOUT_* env (credentials omitted).
            ordered = sorted(records, key=lambda record: (record["role"], record["args"]))
            return normalize(ordered, root), records

    def test_flag_off_dev_generated_commands_and_env_byte_identical(self):
        expected = json.dumps([{"role": record["role"], "args": record["args"],
                                "env": dict(SNAPSHOT["devCommonEnv"], **record["envExtra"])}
                               for record in SNAPSHOT["dev"]], sort_keys=True)
        new = (ROOT / "scripts/dev-ndi-oracle-run.sh").read_text()
        for flag in (None, 0):
            with self.subTest(flag=flag):
                actual, _ = self.run_dev(new, flag)
                self.assertEqual(actual.encode(), expected.encode())

    def test_generated_prepare_load_play_run_stop_order(self):
        _, records = self.run_dev((ROOT / "scripts/dev-ndi-oracle-run.sh").read_text(), 1)
        steps = []
        for record in records:
            if record["role"] == "helper":
                steps.append(record["args"][0])
            elif record["role"] == "noplayout-engine" and record["args"][0] == "ctl":
                steps.append(record["args"][3])
            elif record["role"] == "curl":
                steps.append("shutdown")
        self.assertEqual(steps, ["prepare", "import", "load", "play", "run", "fail", "shutdown"])

    def run_m2_row(self, source, flag):
        function = source.split("  s1b_row() {", 1)[1].split("\n  }\n  for variant", 1)[0]
        function = "s1b_row() {" + function + "\n}\n"
        with tempfile.TemporaryDirectory(prefix="s1kit2-m2plan-") as temp:
            root = Path(temp)
            (root / "tmp").mkdir()
            (root / "out").mkdir()
            (root / "ref.json").write_text("{}")
            shutil.copy2(TRACE, root / "row-command")
            (root / "row-command").chmod(0o755)
            # Run the actual function with only the external row replaced by an explicit double.
            harness = '''set -u
KIT="$TRACE_ROOT"
OUT="$TRACE_ROOT/out"
variant=tc-pacer+pin; rt=tc-pacer; pin=1; guard=10500; lead=default; hintceil=""
FRAMES=""; KITV=unit-kit; SESSION=unit-session
rows=()
alpha_ref_file() { printf '%s/ref.json' "$TRACE_ROOT"; }
co_load() { printf '{}'; }
json_str() { printf '"%s"' "$1"; }
json_pin() { printf true; }
profile_from_logs() { printf unit-profile; }
lead_from_logs() { printf unit-lead; }
jv() { case "$1" in width) printf 1920 ;; height) printf 1080 ;; pass) printf false ;; esac; }
bash() { "$TRACE_ROOT/row-command" "$@"; }
'''
            harness += function + '\ns1b_row A 60000/1001 1080p60000 1920x1080\n'
            harness += 'printf "%s\\n" "${rows[@]}" > "$TRACE_ROOT/rows.json"\n'
            if flag == 1:
                harness += 's1b_row A 60000/1001 1080p60000 1920x1080\n'
            script = root / "plan.sh"
            script.write_text(harness)
            env = {key: value for key, value in os.environ.items()
                   if not key.startswith("NOPLAYOUT_") and key not in ("S1_CLOCK", "PORT", "NDI_LAYOUT", "NDI_FILL", "ALPHA_REF", "RUST_LOG")}
            env.update(TRACE_ROOT=str(root), TMPDIR=str(root / "tmp"))
            if flag is not None:
                env["S1_CLOCK"] = str(flag)
            result = subprocess.run(["/bin/bash", str(script)], env=env, capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr.decode())
            return (normalize(trace_records(root), root), (root / "rows.json").read_bytes(),
                    sorted(p.name for p in (root / "out").iterdir()))

    def test_flagged_logger_drains_before_redaction_on_system_bash(self):
        source = (ROOT / "scripts/m2-timing.command").read_text()
        setup = source.split('LOG="$OUT/log.txt"', 1)[1].split('FRAMES=${FRAMES:-}', 1)[0]
        footer = source[source.index('if [ "${S1_CLOCK:-0}" = 1 ]; then\n  # Let the logger'):]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            script = root / "logger.sh"
            script.write_text('set -u\nOUT="$TRACE_ROOT"\nLOG="$OUT/log.txt"\nS1_CLOCK=1\n' + setup +
                              "printf 'unit-one\\nunit-two\\n'\n" + footer)
            result = subprocess.run(["/bin/bash", str(script)], env=dict(os.environ, TRACE_ROOT=str(root)),
                                    capture_output=True, text=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "unit-one\nunit-two\n")
            self.assertEqual((root / "log.txt").read_text(), result.stdout)
            self.assertFalse((root / ".s1clock-log-pipe").exists())

    def test_flagged_ndi_version_scan_finishes_and_removes_private_fifo_on_system_bash(self):
        source = (ROOT / "scripts/m2-timing.command").read_text()
        setup = source.split('LOG="$OUT/log.txt"', 1)[1].split('FRAMES=${FRAMES:-}', 1)[0]
        version = source[source.index('[ -n "$NDI_VERSION" ] || NDI_VERSION='):].split('\nprintf ', 1)[0]
        footer = source[source.index('if [ "${S1_CLOCK:-0}" = 1 ]; then\n  # Let the logger'):]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            out = root / "out"
            (out / "x").mkdir(parents=True)
            (out / "x/receiver.log").write_text("NDI runtime TEST 1.2.3 (x)\n")
            script = root / "ndi-version.sh"
            script.write_text('set -u\nOUT="$TRACE_ROOT/out"\nLOG="$OUT/log.txt"\nS1_CLOCK=1\n' + setup +
                              'dirname "$S1_CLOCK_LOG_FIFO" > "$TRACE_ROOT/fifo-dir"\n' +
                              'NDI_VERSION=""\nNDI_OK=1\n' + version + '\necho "$NDI_VERSION"\n' + footer)
            child = subprocess.Popen(["/bin/bash", str(script)], env=dict(os.environ, TRACE_ROOT=str(root)),
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                     start_new_session=True)
            try:
                stdout, stderr = child.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGTERM)
                child.communicate(timeout=3)
                raise
            self.assertEqual(child.returncode, 0, stderr)
            self.assertIn("TEST 1.2.3", stdout)
            for parent, directories, files in os.walk(out):
                for name in directories + files:
                    self.assertFalse((Path(parent) / name).is_fifo())
            fifo_dir = Path((root / "fifo-dir").read_text().strip())
            self.assertNotEqual(fifo_dir, out)
            self.assertNotIn(out, fifo_dir.parents)
            self.assertFalse(fifo_dir.exists())

    def test_flag_off_m2_generated_command_env_and_result_byte_identical(self):
        expected = (json.dumps(SNAPSHOT["m2"]["commands"], sort_keys=True),
                    SNAPSHOT["m2"]["result"].encode(), SNAPSHOT["m2"]["directories"])
        new = (ROOT / "scripts/m2-timing.command").read_text()
        for flag in (None, 0):
            self.assertEqual(expected, self.run_m2_row(new, flag))

    def test_row_names_keep_suffix_including_collision(self):
        _, _, directories = self.run_m2_row((ROOT / "scripts/m2-timing.command").read_text(), 1)
        self.assertEqual(directories, ["s1b-1080p60000-A-tc-pacer+pin-2-s1clock", "s1b-1080p60000-A-tc-pacer+pin-s1clock"])


if __name__ == "__main__":
    unittest.main()
