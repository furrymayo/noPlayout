#!/usr/bin/env python3
"""Isolated real-renderer S1 rows 1/3/4/5. No keyboard events or foreign engine attachment."""
import argparse
import datetime
import json
from pathlib import Path
import signal
import socket
import sys
import tempfile
import threading
import time
from typing import Optional

import s1_common as common

ROOT, driver, kit = common.ROOT, common.driver, common.kit
probe = driver.probe


class Rows:
    def __init__(self, engine, out, require_ndi):
        self.engine, self.out, self.require_ndi = engine, out, require_ndi
        self.started_at = common.utc()
        self.failure: Optional[str] = None
        self.kit_version = (ROOT / "VERSION").read_text().strip() if (ROOT / "VERSION").exists() else "unpackaged"
        self.api = engine.api
        self.rows = {key: {"verdict": "FAIL", "reason": "not run", "checks": {}}
                     for key in ("1", "3", "4", "5")}
        self.regions = json.loads(probe.REGION_FILE.read_text())["references"]
        self.score_rect = self.regions["crops"]["C3-ch1-scorebug-home-score"]
        self.clock_rect = self.regions["crops"]["C3-ch1-scorebug-clock"]
        self.zero = None
        self.watch_samples = []
        self.watch_stop = threading.Event()
        self.watch_thread = None

    def watch(self):
        while not self.watch_stop.wait(1):
            status = driver.read_ndi_watch(self.out / "ndi-watch.json")
            names = ["NOPLAYOUT S1 Main", "NOPLAYOUT S1 Video Board"]
            self.watch_samples.append({"at": common.utc(), "gaps": driver.ndi_watch_gaps(status, names)})

    def start_watch(self):
        setattr(driver, "RESULTS", self.out)
        note = driver.check_ndi(self.api, self.require_ndi, bin_dir=ROOT / "bin")
        if self.require_ndi:
            self.watch_thread = threading.Thread(target=self.watch, daemon=True)
            self.watch_thread.start()
        common.write_json(self.out / "ndi-summary.json", {"required": self.require_ndi, "startup": note})

    def stop_watch(self):
        self.watch_stop.set()
        if self.watch_thread:
            self.watch_thread.join(timeout=3)
        driver.stop_ndi_watch()
        common.write_json(self.out / "ndi-summary.json", {"required": self.require_ndi,
                          "samples": self.watch_samples,
                          "gapSamples": sum(bool(s["gaps"]) for s in self.watch_samples),
                          "note": "Gaps include the deliberate engine restart; not a pacing judgment."})

    def save(self):
        common.write_json(self.out / "s1-rows.json", {"rows": self.rows, "kit": self.kit_version,
                          "startedAt": self.started_at,
                          "qualification": "mini NDI acceptance" if self.require_ndi else "local wiring only; NDI not required",
                          "verdict": "PASS" if not self.failure and all(r["verdict"] == "PASS" for r in self.rows.values()) else "FAIL",
                          "failure": self.failure,
                          "ndiRequired": self.require_ndi, "updatedAt": common.utc()})

    def check(self, row, name, result):
        result["at"] = common.utc()
        self.rows[row]["checks"][name] = result
        self.save()
        print("%s row %s %s: %s" % ("PASS" if result["ok"] else "FAIL", row, name,
              json.dumps({k: v for k, v in result.items() if k not in ("at", "ok")})), flush=True)
        if not result["ok"]:
            raise common.Failure("Row " + row + " " + name + " did not pass")

    def operation(self, op):
        result = self.api.call("POST", "/api/v1/takeid/10/" + op, {}, timeout=16)
        if op == "take" and result["play"]["renderer"] != "active":
            raise common.Failure("Scorebug TAKE did not have an active renderer")
        end = time.monotonic() + 16
        while time.monotonic() < end:
            entries = self.api.call("GET", "/api/v1/playout")["channels"]["1"]["onAir"]
            on = any(i.get("takeId") == 10 for i in entries)
            if on == (op == "take"):
                time.sleep(1.5)  # Fixture intro/out, not a timing measurement.
                return
            time.sleep(.1)
        raise common.Failure("Scorebug did not reach the requested on/off-air state")

    def capture(self, label):
        path = self.out / (label + ".jpg")
        probe.capture(self.api.port, self.api.token, "1", path)
        return probe.decode(path)

    def engine_check(self, row):
        end = time.monotonic() + 5
        while True:
            instance = common.inspect_bug(self.api)
            variables, now = common.variables(self.api)
            fields = {"homeScore": "home-score", "awayScore": "away-score", "period": "period",
                      "homeFouls": "home-fouls", "awayFouls": "away-fouls",
                      "homeTimeouts": "home-timeouts", "awayTimeouts": "away-timeouts"}
            comparisons = {field: {"sent": instance["data"].get(field), "api": variables[name]["value"]}
                           for field, name in fields.items()}
            clock = common.clock_check(instance["data"]["gameClock"], variables["game-clock"], now)
            ok = clock["ok"] and (row == "1" or clock["running"]) and all(c["sent"] == c["api"] for c in comparisons.values())
            if ok or time.monotonic() >= end:
                self.check(row, "renderer-data", {"ok": ok, "fields": comparisons, "clock": clock,
                           "instanceId": instance["instanceId"], "journalLen": instance["journalLen"],
                           "serverNow": now})
                return
            time.sleep(.1)

    def pictures(self, row, running=True, before_out=None):
        first = self.capture("row-" + row + "-a")
        first_at = time.monotonic()
        fraction = probe.changed_fraction(first, self.zero, self.score_rect)
        key = "C3-ch1-scorebug-home-score"
        rect = self.score_rect
        reference = probe.decode(probe.REGION_FILE.parent / ("basketball-reference-" + key + ".png"),
                                 (rect[2] - rect[0], rect[3] - rect[1]))
        expected = [p for line in reference for p in line]
        actual = probe.pixels(first, rect)
        match = sum(probe.close(a, b, self.regions["tolerance"]) for a, b in zip(actual, expected)) / len(expected)
        self.check(row, "home-score-picture", {"ok": fraction > 0 and match >= self.regions["minimumMatch"],
                   "changedFromZero": fraction, "referenceMatch": match, "minimumReferenceMatch": self.regions["minimumMatch"],
                   "rect": rect})
        if running:
            time.sleep(1.3)
            second = self.capture("row-" + row + "-b")
            interval = time.monotonic() - first_at
            motion = probe.changed_fraction(second, first, self.clock_rect)
            out_change = probe.changed_fraction(first, before_out, self.clock_rect) if before_out is not None else None
            self.check(row, "clock-picture", {"ok": motion > 0 and interval >= 1.2 and
                       (out_change is None or out_change > 0), "changedFraction": motion,
                       "captureIntervalSeconds": interval, "changedFromBeforeOut": out_change, "rect": self.clock_rect})

    def execute(self, row, function):
        self.rows[row] = {"startedAt": common.utc(), "verdict": "FAIL", "checks": {}}
        try:
            function()
            note = driver.check_ndi(self.api, self.require_ndi, bin_dir=ROOT / "bin")
            self.check(row, "NDI", {"ok": True, "required": self.require_ndi, "observation": note})
            required = {"renderer-data", "home-score-picture", "NDI"}
            if row != "1":
                required.add("clock-picture")
            required.add({"1": "off-air-add", "3": "off-air-continuity",
                          "4": "K1-recovery", "5": "restart-continuity"}[row])
            self.rows[row]["verdict"] = common.row_verdict(self.rows[row]["checks"], required)
        except Exception as error:
            self.rows[row]["reason"] = str(error) if isinstance(error, (common.Failure, probe.Failure)) else type(error).__name__
            raise
        finally:
            self.rows[row]["endedAt"] = common.utc()
            self.save()

    def run(self):
        show_id = common.setup(self.api)
        self.start_watch()
        self.operation("take")
        self.zero = self.capture("score-zero")
        if common.inspect_bug(self.api)["data"].get("homeScore") != 0:
            raise common.Failure("Score-zero capture was not taken with score zero sent to the renderer")
        self.operation("out")

        def row1():
            entries = self.api.call("GET", "/api/v1/playout")["channels"]["1"]["onAir"]
            response = self.api.call("POST", "/api/v1/variables/home-score/add", {"by": 2})
            self.check("1", "off-air-add", {"ok": not entries and response["value"] == 2 and self.api.last_status == 200,
                       "httpStatus": self.api.last_status, "onAirCount": len(entries), "value": response["value"]})
            self.operation("take")
            self.engine_check("1")
            self.pictures("1", running=False)
        self.execute("1", row1)

        # Non-default values make row 3's preservation assertion meaningful.
        for name, value in (("period", "2ND"), ("home-fouls", 3), ("away-fouls", 4), ("game-clock", "7:43")):
            self.api.call("POST", "/api/v1/variables/" + name + "/set", {"value": value})
        self.api.call("POST", "/api/v1/variables/game-clock/start", {})

        def row3():
            before = self.capture("row-3-before-out")
            variables, now = common.variables(self.api)
            start_value, start = common.clock_ms(variables["game-clock"], now), time.monotonic()
            self.operation("out")
            off_start = time.monotonic()
            time.sleep(10.2)
            off_seconds = time.monotonic() - off_start
            self.operation("take")
            after, now = common.variables(self.api)
            elapsed = time.monotonic() - start
            clock = common.clock_ms(after["game-clock"], now)
            kept = {n: after[n]["value"] for n in ("home-score", "away-score", "period", "home-fouls", "away-fouls")}
            wanted = {n: variables[n]["value"] for n in kept}
            self.check("3", "off-air-continuity", {"ok": off_seconds >= 10 and kept == wanted and
                       after["game-clock"]["running"] and abs(clock - (start_value - elapsed * 1000)) <= 1000,
                       "offAirWaitSeconds": off_seconds, "elapsedSeconds": elapsed, "beforeMs": start_value,
                       "afterMs": clock, "expectedMs": start_value - elapsed * 1000, "kept": kept, "before": wanted})
            self.engine_check("3")
            self.pictures("3", before_out=before)
        self.execute("3", row3)

        def row4():
            # Same K1 path and Health records used by S7a; no direct PID guesses.
            before = common.ctl(self.api, "inspect")
            health = self.api.call("GET", "/api/v1/health")
            count = len(health["supervisor"]["records"])
            common.ctl(self.api, "kill-renderer")
            end = time.monotonic() + 20
            records, view = [], before
            recovery = {"restoring": True, "cantDraw": False}
            while time.monotonic() < end:
                health = self.api.call("GET", "/api/v1/health")
                records = health["supervisor"]["records"][count:]
                view = common.ctl(self.api, "inspect")
                recovery = next(c["recovery"] for c in health["channels"] if c["id"] == "1")
                if records and records[0].get("switchedMs") is not None and view["activeInc"] != before["activeInc"] and view["activeInc"] is not None and not recovery["restoring"]:
                    break
                time.sleep(.1)
            instance = common.inspect_bug(self.api)
            self.check("4", "K1-recovery", {"ok": bool(records) and records[0]["kind"] == "K1" and
                       records[0].get("switchedMs") is not None and records[0].get("newInc") == view["activeInc"] and
                       view["activeInc"] != before["activeInc"] and view["activeInc"] is not None and
                       not recovery["restoring"] and not recovery["cantDraw"] and instance["pending"] == 0,
                       "records": records, "beforeInc": before["activeInc"], "afterInc": view["activeInc"],
                       "journalLen": instance["journalLen"], "pending": instance["pending"]})
            self.engine_check("4")
            self.pictures("4")
        self.execute("4", row4)

        def row5():
            self.api.call("POST", "/api/v1/shows/save")
            time.sleep(1.2)
            before, now = common.variables(self.api)
            before_value, started = common.clock_ms(before["game-clock"], now), time.monotonic()
            self.engine.terminate()
            time.sleep(2)
            self.api = self.engine.start()
            state = self.api.call("GET", "/api/v1/playout")
            reopened = state["show"]["id"] == show_id
            if not reopened:
                self.api.call("POST", "/api/v1/shows/" + show_id + "/open")
            after, now = common.variables(self.api)
            elapsed = time.monotonic() - started
            value = common.clock_ms(after["game-clock"], now)
            self.check("5", "restart-continuity", {"ok": after["home-score"]["value"] == before["home-score"]["value"] and
                       after["game-clock"]["running"] and abs(value - (before_value - elapsed * 1000)) <= 1000,
                       "autoReopened": reopened, "scoreBefore": before["home-score"]["value"],
                       "scoreAfter": after["home-score"]["value"], "running": after["game-clock"]["running"],
                       "beforeMs": before_value, "afterMs": value, "elapsedSeconds": elapsed,
                       "expectedMs": before_value - elapsed * 1000, "toleranceMs": 1000})
            if self.api.call("GET", "/api/v1/restore")["offer"]:
                response = self.api.call("POST", "/api/v1/restore", {"accept": True}, timeout=16)
                self.check("5", "restore", {"ok": not response["failed"], "restored": response["restored"]})
            state = self.api.call("GET", "/api/v1/playout")
            if not any(i.get("takeId") == 10 for i in state["channels"]["1"]["onAir"]):
                self.operation("take")
            time.sleep(1.5)
            self.engine_check("5")
            self.pictures("5")
        self.execute("5", row5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--not-required-ndi", action="store_true", help="local wiring only, not mini acceptance")
    parser.add_argument("--keep-logs", action="store_true", default=kit.keep_logs_default())
    parser.add_argument("--results", type=Path)
    args = parser.parse_args()
    kit.check_paths(ROOT)
    common.refuse_foreign_processes()
    if not args.not_required_ndi:
        import subprocess
        session = subprocess.run(["launchctl", "managername"], capture_output=True, text=True, timeout=3).stdout.strip()
        if session != "Aqua":
            raise common.Failure("Double-click in Finder in the logged-in desktop (Aqua), not SSH")
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    out = args.results or ROOT / "results" / common.result_name(stamp)
    out.mkdir(parents=True, exist_ok=False)
    raw = Path(tempfile.mkdtemp(prefix="s1kit-"))
    engine = common.OwnedEngine(raw)
    deny = [socket.gethostname().encode(), str(raw).encode(), str(Path.home()).encode(), str(ROOT).encode()]
    rows = Rows(engine, out, not args.not_required_ndi)
    rows.save()
    ok = False
    co0 = common.co_load()
    try:
        rows.api = engine.start()
        rows.run()
        ok = all(row["verdict"] == "PASS" for row in rows.rows.values())
    except (Exception, KeyboardInterrupt) as error:
        rows.failure = str(error) if isinstance(error, (common.Failure, kit.KitFailure, probe.Failure)) else type(error).__name__
        print("FAIL " + rows.failure, flush=True)
    finally:
        try:
            rows.stop_watch()
        finally:
            engine.close()
        if engine.child and engine.child.returncode != 0:
            rows.failure = "Owned engine shutdown was not clean"
            ok = False
        rows.save()
        common.write_json(out / "co-load.json", {"start": co0, "end": common.co_load()})
        scanner = common.load("s1_scan", "scripts/evidence-scan.py")
        if args.keep_logs:
            kit.copy_logs(raw, out, scanner, deny)
        kit.add_private_key(raw, deny)
        for path in scanner.walk([str(out)]):
            if path.suffix in (".json", ".log", ".txt"):
                data, compressed = scanner.read(path)
                redacted, _ = scanner.redact(data, deny)
                scanner.write(path, redacted, compressed)
                if scanner.findings(redacted, deny):
                    ok = False
        kit.cleanup_profile(raw)
    return ok


def entrypoint():
    handlers = {sig: signal.signal(sig, kit.interrupt_signal) for sig in (signal.SIGHUP, signal.SIGTERM)}
    def timeout(signum, frame):
        raise common.Failure("S1 run exceeded its 550-second budget")
    old_alarm = signal.signal(signal.SIGALRM, timeout)
    signal.alarm(550)
    ok = False
    try:
        ok = main()
    except (Exception, KeyboardInterrupt) as error:
        detail = str(error) if isinstance(error, (common.Failure, kit.KitFailure, probe.Failure)) else type(error).__name__
        print("FAIL " + detail, flush=True)
    finally:
        signal.alarm(0)
        signal.signal(signal.SIGALRM, old_alarm)
        for sig, handler in handlers.items():
            signal.signal(sig, handler)
        print("PASS" if ok else "FAIL", flush=True)
        print("DONE", flush=True)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(entrypoint())
