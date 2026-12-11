#!/usr/bin/env python3
"""Opt-in D-038 clock load: prepare before oracle, run after oracle. Python 3.9 stdlib."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import sys
import threading
import time

import s1_common as common

RESET_SECONDS = 45.0
VALUE_MS = 59900
SAMPLE_SECONDS = 5.0
SCOREBUG_LAYER = 1
ORACLE_LAYER = 10
METHOD = ("ctl inspect scorebug journalLen growth after TAKE, sampled every 5 seconds; "
          "Load/Play excluded; includes reset, follower-clock and recovery Updates; "
          "no other scorebug actions issued")


def fresh_result():
    return {"ok": False, "reason": "not prepared", "phase": "initial", "preparedAt": None,
            "startedAt": None, "stoppedAt": None, "sets": 0, "liveUpdates": 0,
            "measurement": METHOD, "resetIntervalSeconds": RESET_SECONDS,
            "scorebugLayer": SCOREBUG_LAYER, "oracleLayer": ORACLE_LAYER, "samples": []}


def save(out, result):
    common.write_json(out, result)


def output_identity(health):
    # Deliberately omit changing counters, sender receiver counts and private names.
    channels = []
    for channel in health["channels"]:
        supervisor = channel["supervisor"]
        channels.append({"id": channel["id"], "format": channel["format"],
                         "outputPid": channel["output"]["pid"],
                         "outputGeneration": supervisor["outputGeneration"],
                         "outputRecycles": supervisor["outputRecycles"],
                         "ndi": {key: channel["ndi"][key] for key in ("enabled", "layout", "fill_type")},
                         "senderIdentities": [{"kind": sender["kind"], "nameSha256": hashlib.sha256(sender["name"].encode()).hexdigest()}
                                              for sender in channel["ndi"]["senders"]],
                         "testPattern": channel["test_pattern"]})
    return channels


def owned_health(api, engine_pid):
    health = api.call("GET", "/api/v1/health")
    if health["engine"]["pid"] != engine_pid:
        raise common.Failure("Refused clock load: API engine is not the row's owned engine")
    return health


def prepare(api, engine_pid, out):
    result = fresh_result()
    save(out, result)
    try:
        before = owned_health(api, engine_pid)
        if [c["id"] for c in before["channels"]] != ["1"]:
            raise common.Failure("Clock row requires the oracle's single existing channel 1")
        if common.ctl(api, "inspect")["instances"]:
            raise common.Failure("Clock prepare requires empty air, before oracle Load/Play")
        identity = output_identity(before)
        if not identity[0]["outputPid"]:
            raise common.Failure("Oracle output has not started")
        result["outputBeforePrepare"] = identity
        result["showId"] = common.setup(api, target_channel="1")
        api.call("POST", "/api/v1/variables/game-clock/set", {"value": "0:59.9"})
        result["sets"] = 1
        variables, _ = common.variables(api)
        clock = variables["game-clock"]
        if clock["running"] or clock["valueMs"] != VALUE_MS:
            raise common.Failure("Prepared Game clock must be stopped at 59.9 seconds")
        # Observe another Health interval: a delayed channel/output reconfigure is unsafe too.
        time.sleep(1.1)
        after = output_identity(owned_health(api, engine_pid))
        result["outputAfterPrepare"] = after
        if after != identity:
            raise common.Failure("Prepare changed oracle output identity or format; row is invalid")
        if common.ctl(api, "inspect")["instances"]:
            raise common.Failure("Prepare unexpectedly put a graphic on air")
        result.update(phase="prepared", preparedAt=common.utc(), reason="prepared; clock load not started")
        save(out, result)
        return result
    except BaseException as error:
        result.update(ok=False, phase="failed", reason=safe_reason(error))
        save(out, result)
        raise


def reset_due(now, last_set):
    if now - last_set >= VALUE_MS / 1000:
        raise common.Failure("Clock reset deadline missed; cannot certify continuous running tenths")
    return now - last_set >= RESET_SECONDS


def bug(api):
    return common.inspect_bug(api, SCOREBUG_LAYER)


def sample(api, result, start, baseline):
    instance = bug(api)
    if (instance["instanceId"], instance["generation"]) != tuple(result["instance"]):
        raise common.Failure("Scorebug instance changed; journal growth is no longer comparable")
    length = instance["journalLen"]
    if length < baseline or (result["samples"] and length < result["samples"][-1]["journalLen"]):
        raise common.Failure("Scorebug journal shrank; live update count is unavailable")
    variables, server_now = common.variables(api)
    clock = variables["game-clock"]
    live = common.clock_ms(clock, server_now)
    sent = instance["data"]["gameClock"]
    check = common.clock_check(sent, clock, server_now)
    if not clock["running"] or not 0 < live <= VALUE_MS or "." not in sent or not check["ok"]:
        raise common.Failure("Game clock is not linked, running under a minute with current tenths")
    result["samples"].append({"at": common.utc(), "elapsedSeconds": time.monotonic() - start,
                              "journalLen": length, "liveMs": live, "rendererClock": sent,
                              "apiDisplay": clock["display"], "pending": instance["pending"]})
    result["liveUpdates"] = length - baseline
    result["durationSeconds"] = time.monotonic() - start
    result["updatesPerSecond"] = result["liveUpdates"] / max(.001, result["durationSeconds"])


def run(api, engine_pid, out, stop, seconds=None, parent_pid=None):
    result = json.loads(out.read_text())
    if result["phase"] != "prepared":
        raise common.Failure("Clock load was not prepared; original failure is retained")
    started = False
    start = time.monotonic()
    try:
        identity = output_identity(owned_health(api, engine_pid))
        if identity != result["outputAfterPrepare"]:
            raise common.Failure("Oracle output changed between prepare and clock start")
        oracle = [i for i in common.ctl(api, "inspect")["instances"] if i["layer"] == ORACLE_LAYER and not i["cued"]]
        if len(oracle) != 1 or oracle[0]["currentStep"] != 0:
            raise common.Failure("Clock load must start after the oracle has played on layer 10")
        taken = api.call("POST", "/api/v1/takeid/10/take", {}, timeout=16)
        result["takeHttpStatus"] = api.last_status
        if taken["channel"] != "1" or taken["layer"] != SCOREBUG_LAYER or taken["play"]["renderer"] != "active":
            raise common.Failure("Scorebug TAKE did not target active oracle channel 1 layer 1")
        instance = bug(api)
        baseline = instance["journalLen"]
        result["instance"] = [instance["instanceId"], instance["generation"]]
        result["baselineJournalLen"] = baseline
        api.call("POST", "/api/v1/variables/game-clock/start", {})
        started = True
        start = last_set = time.monotonic()
        result.update(phase="running", startedAt=common.utc(), reason="clock load in progress",
                      startedMonoNs=common.driver.watch_clock_ns())
        next_sample = start
        while True:
            now = time.monotonic()
            if parent_pid is not None and os.getppid() != parent_pid:
                raise common.Failure("Row parent exited before stopping the clock load")
            if reset_due(now, last_set):
                # Validate before resetting so a stopped/expired clock cannot be masked.
                sample(api, result, start, baseline)
                owned_health(api, engine_pid)
                response = api.call("POST", "/api/v1/variables/game-clock/set", {"value": "0:59.9"})
                if not response["running"]:
                    raise common.Failure("Clock set unexpectedly stopped the running clock")
                result["sets"] += 1
                last_set = time.monotonic()
                result.setdefault("resetAtSeconds", []).append(last_set - start)
                # The actor's shared 50 ms gate may still hold the reset's diff.
                # We just sampled before setting; the next regular sample is five seconds later.
                next_sample = last_set + SAMPLE_SECONDS
            if now >= next_sample:
                sample(api, result, start, baseline)
                if output_identity(owned_health(api, engine_pid)) != identity:
                    raise common.Failure("Oracle output identity or format changed during clock load")
                save(out, result)
                next_sample = time.monotonic() + SAMPLE_SECONDS
            if stop.is_set() or (seconds is not None and now - start >= seconds):
                break
            stop.wait(.1)
        sample(api, result, start, baseline)
        if result["liveUpdates"] <= 0:
            raise common.Failure("No live scorebug Updates were observed")
        result.update(ok=True, reason="clock load completed", phase="complete")
    except BaseException as error:
        result.update(ok=False, reason=safe_reason(error), phase="failed")
    finally:
        if started:
            result["stoppingMonoNs"] = common.driver.watch_clock_ns()
            try:
                owned_health(api, engine_pid)
                api.call("POST", "/api/v1/variables/game-clock/stop", {})
            except Exception:
                result.update(ok=False, reason="Could not stop Game clock before engine shutdown", phase="failed")
        result["stoppedAt"] = common.utc()
        save(out, result)
    return result["ok"]


def safe_reason(error):
    return str(error) if isinstance(error, (common.Failure, common.kit.KitFailure)) else type(error).__name__


def coverage(path, result):
    # arrivalUs is the receiver's machine-wide mono clock; reuse show-driver's
    # exact matching clock, not Python monotonic on macOS (a different epoch).
    with path.open() as source:
        arrivals = [int(row["arrivalUs"]) for row in csv.DictReader(source)]
    start_us, stop_us = result["startedMonoNs"] // 1000, result["stoppingMonoNs"] // 1000
    return {"ok": len(arrivals) == 35964 and start_us <= min(arrivals) <= max(arrivals) <= stop_us,
            "judgedFrames": len(arrivals), "clockStartUs": start_us, "clockStopUs": stop_us,
            "firstArrivalUs": min(arrivals) if arrivals else None,
            "lastArrivalUs": max(arrivals) if arrivals else None}


def finish(out):
    scanner = common.load("s1clock_scan", "scripts/evidence-scan.py")
    deny = [socket.gethostname().encode(), str(common.ROOT).encode(), str(Path.home()).encode()]
    rows = sorted(out.glob("s1b-*-s1clock"))
    ok = bool(rows)
    if not rows:
        result = fresh_result()
        result.update(phase="failed", stoppedAt=common.utc(),
                      reason="No S1 clock row produced; check NDI availability and row startup")
        save(out / "s1clock.json", result)
        print("FAIL S1 clock: " + result["reason"], flush=True)
    # Delete only this completed run's isolated data, under its row dirs, after checking its lock.
    for row in rows:
        data = row / "data"
        if data.exists():
            with (data / "engine.lock").open("r+") as lock:
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    raise common.Failure("Owned row engine still holds its lock; evidence retained locally")
                # Retain engine file logs before removing caches/profile, never credentials.
                for log in data.rglob("*.log"):
                    if log.is_file() and not log.is_symlink():
                        redacted, _ = scanner.redact(log.read_bytes(), deny)
                        dest = row / "logs" / log.relative_to(data)
                        dest.parent.mkdir(parents=True, exist_ok=True)
                        dest.write_bytes(redacted)
                shutil.rmtree(data)
        try:
            clock = json.loads((row / "s1clock.json").read_text())
            if clock["ok"] is True:
                try:
                    clock["coverage"] = coverage(row / "frames.csv", clock)
                except (OSError, ValueError, KeyError):
                    clock["coverage"] = {"ok": False, "reason": "Judged arrival evidence unavailable"}
                if not clock["coverage"]["ok"]:
                    clock.update(ok=False, phase="failed", reason="Clock load did not cover all 35,964 judged frame arrivals")
                save(row / "s1clock.json", clock)
            report = json.loads((row / "report.json").read_text())
            ok = ok and clock["ok"] is True and clock["phase"] == "complete" and report["pass"] is True
        except (OSError, ValueError, KeyError):
            ok = False
    for path in scanner.walk([str(out)]):
        if path.is_file() and not path.is_symlink() and path.suffix in (".json", ".log", ".txt", ".csv", ".gz"):
            content, compressed = scanner.read(path)
            redacted, _ = scanner.redact(content, deny)
            scanner.write(path, redacted, compressed)
            if scanner.findings(redacted, deny):
                ok = False
    return ok


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("preflight", "prepare", "run", "finish", "fail"))
    parser.add_argument("--port", type=int)
    parser.add_argument("--engine-pid", type=int)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--seconds", type=float)
    args = parser.parse_args()
    if args.phase == "preflight":
        common.kit.check_paths(common.ROOT)
        common.refuse_foreign_processes()
        import subprocess
        session = subprocess.run(["launchctl", "managername"], capture_output=True, text=True, timeout=3).stdout.strip()
        if session != "Aqua":
            raise common.Failure("Double-click the clock launcher in Finder in the logged-in Aqua desktop")
        return True
    if args.phase == "finish":
        return finish(args.out)
    if args.phase == "fail":
        try:
            result = json.loads(args.out.read_text())
        except (OSError, ValueError):
            result = fresh_result()
        if result["phase"] == "complete" and result["ok"] is True:
            return True
        if result["phase"] != "failed":
            result.update(ok=False, phase="failed", reason="Clock helper did not exit cleanly before engine shutdown")
            save(args.out, result)
        return False
    # The oracle's launch credential is inherited, never passed on argv or written to evidence.
    token = os.environ.get("NOPLAYOUT_UI_TOKEN")
    if not token or not args.engine_pid or not args.port or args.port == 8686 or not args.out:
        raise common.Failure("Clock load needs the row's owned engine identity and inherited launch credential")
    api = common.driver.Api(args.port, token)
    if args.phase == "prepare":
        prepare(api, args.engine_pid, args.out)
        return True
    stop = threading.Event()
    signal.signal(signal.SIGTERM, lambda signum, frame: stop.set())
    signal.signal(signal.SIGINT, lambda signum, frame: stop.set())
    return run(api, args.engine_pid, args.out, stop, args.seconds, os.getppid())


if __name__ == "__main__":
    try:
        success = main()
    except (Exception, KeyboardInterrupt) as error:
        print("FAIL S1 clock: " + safe_reason(error), flush=True)
        success = False
    sys.exit(0 if success else 1)
