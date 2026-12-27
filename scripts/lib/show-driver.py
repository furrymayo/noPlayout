#!/usr/bin/env python3
"""Shared 30-step acceptance state machine (API and keyboard). No engine product code."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import uuid

from show_fixtures import FixtureFailure, package_zip

_spec = importlib.util.spec_from_file_location("monitor_probe", Path(__file__).with_name("monitor-probe.py"))
assert _spec is not None and _spec.loader is not None
probe = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(probe)
ROOT = Path(__file__).resolve().parents[2]
CHECKPOINTS = {3: "C1", 5: "C2", 8: "C3", 12: "C4", 16: "C5", 20: "C6", 24: "C7", 30: "C8"}
# Each tuple is (label, operations). Compound pregame/clear steps retain the plan's 30 rows.
STEPS = [
    ("Sponsor on", [("cue", 1), ("take", 1)]),
    ("Matchup on", [("cue", 2), ("take", 2)]),
    ("Lineups then matchup off", [("next-step", 2), ("out", 2)]),
    ("Scorebug on", [("cue", 10), ("take", 10)]),
    ("Start clock", [("action", 10, "startClock", {})]),
    ("Home +2", [("action", 10, "addPoints", {"team": "home", "points": 2})]),
    ("Stop clock", [("action", 10, "stopClock", {})]),
    ("Set game clock 7:43", [("action", 10, "setClock", {"gameClock": "7:43"})]),
    ("Cue player 11", [("cue", 11)]),
    ("Take player 11", [("take", 11)]),
    ("Cue player 12; 11 stays on air", [("cue", 12)]),
    ("Replace player 11 with 12", [("take", 12)]),
    ("Cue player 11 again", [("cue", 11)]),
    ("Replace player 12 with 11", [("take", 11)]),
    ("Player off", [("out", 11)]),
    ("Cue player 12 without taking", [("cue", 12)]),
    ("Cue second-half matchup", [("cue", 2)]),
    ("Second-half matchup on", [("take", 2)]),
    ("Second-half lineups", [("next-step", 2)]),
    ("Matchup off", [("out", 2)]),
    ("Cue ticker", [("cue", 14)]),
    ("Ticker on", [("take", 14)]),
    ("Ticker next item", [("action", 14, "nextItem", {})]),
    ("Ticker off", [("out", 14)]),
    ("Cue Video Board timeout", [("cue", 15)]),
    ("Video Board timeout on", [("take", 15)]),
    ("Video Board timeout off", [("out", 15)]),
    ("Clear Main layer 1", [("cue", 10), ("clear-layer", "1", 1)]),
    ("Clear all channels", [("clear-all",)]),
    ("Verify final empty air", []),
]
def template():
    return json.loads((ROOT / "fixtures/test-shows/basketball.show.json").read_text())


TARGETS = {i["takeId"]: (i["target"]["channelId"], i["target"]["layer"]) for i in template()["items"]}
STAGE = "initialization"


def package_ids():
    hashes = {i["takeId"]: i["graphic"]["versionHash"] for i in template()["items"]}
    return {hashes[v["samples"][0]["takeId"]]: v["manifestId"] for v in
            json.loads(probe.REGION_FILE.read_text())["graphics"].values()}


class Failure(RuntimeError):
    pass


class ReceiverStopped(Failure):
    """The kit receiver ended; this is not evidence about the product's output."""


class Api:
    def __init__(self, port, token):
        self.port, self.token = port, token

    def call(self, method, path, body=None, upload=None, timeout=3):
        if not path.startswith("/api/v1/"):
            raise Failure("refused non-API path")
        # curl reads credentials from stdin, never argv or a temporary config file.
        config = f'header = "x-noplayout-token: {self.token}"\n'
        args = ["curl", "--silent", "--show-error", "--noproxy", "*", "--max-time", str(timeout),
                "--config", "-", "--request", method, "--write-out", "\n%{http_code}"]
        if body is not None:
            args += ["--header", "Content-Type: application/json", "--data-binary", json.dumps(body)]
        if upload:
            args += ["--form", f"file=@{upload};type=application/zip"]
        args += [f"http://localhost:{self.port}{path}"]
        result = subprocess.run(args, input=config, text=True, capture_output=True, timeout=timeout + .1)
        if result.returncode:
            raise Failure(f"{method} {path}: connection/timeout failure")
        text, code = result.stdout.rsplit("\n", 1)
        self.last_status = int(code)
        if int(code) not in (200, 201, 202, 204):
            # No response bodies: settings/diagnostics may carry private paths.
            raise Failure(f"{method} {path}: HTTP {code}")
        return json.loads(text) if text else {}


def stable_id(number):
    return str(uuid.UUID(f"019b0000-0000-7000-8000-{number:012x}"))


def setup(api, out):
    state = api.call("GET", "/api/v1/playout")
    if any(c["onAir"] for c in state["channels"].values()):
        raise Failure("acceptance requires empty air; existing graphics were left untouched")
    if state.get("restoreOffer"):
        raise Failure("answer Restore in the app before running acceptance")
    health = api.call("GET", "/api/v1/health")
    if {c["id"] for c in health["channels"]} != {"1", "2"}:
        raise Failure("acceptance requires exactly channels 1 and 2 at 1080p59.94")
    for c in health["channels"]:
        fmt = c["format"]
        if (fmt["width"], fmt["height"], fmt.get("rate_num", fmt.get("rateNum")), fmt.get("rate_den", fmt.get("rateDen"))) != (1920, 1080, 60000, 1001):
            raise Failure("acceptance requires 1080p59.94 on both channels")
    graphics = {}
    packages = package_ids()
    for manifest_id in sorted(packages.values()):
        directory = ROOT / "fixtures/basketball-ograf-package" / manifest_id
        with tempfile.TemporaryDirectory(prefix="show-import-") as tmp:
            archive = Path(tmp) / "graphic.zip"
            package_zip(directory, archive)
            api.call("POST", "/api/v1/library/import", upload=archive)
        # Look up the returned manifest id instead of guessing import response fields.
        for entry in api.call("GET", "/api/v1/library")["graphics"]:
            manifest = api.call("GET", f'/api/v1/library/{entry["id"]}')["manifest"]
            if manifest["id"] == manifest_id:
                graphics[manifest_id] = entry
    show = template()
    for wanted, manifest_id in packages.items():
        if graphics[manifest_id]["current"] != wanted:
            raise Failure(f"imported {manifest_id} hash differs from the committed show")
    for value in json.loads(probe.REGION_FILE.read_text())["graphics"].values():
        if graphics[value["manifestId"]]["current"] != value["versionHash"]:
            raise Failure("imported graphic hash differs from calibration; diagnostic recalibration required")
    api.call("POST", "/api/v1/shows", {"name": show["name"]})
    items = show["items"]
    for item in items:
        manifest_id = packages[item["graphic"]["versionHash"]]
        item["graphic"]["id"] = graphics[manifest_id]["id"]
    api.call("POST", "/api/v1/rundown/edits", {"op": "insert", "items": items,
             "position": {"groupId": None, "after": None}})
    document = api.call("GET", "/api/v1/rundown")
    (out / "basketball.show.json").write_text(json.dumps(document, indent=2) + "\n")
    api.call("POST", "/api/v1/shows/save")
    return document


class Expected:
    def __init__(self):
        self.air = {"1": {}, "2": {}}
        self.cued = {"1": None, "2": None}
        self.selected = None

    def apply(self, operation):
        op, *args = operation
        if op in ("cue", "take"):
            n = args[0]
            ch, layer = TARGETS[n]
            self.selected = n
            self.cued[ch] = n if op == "cue" else None
            if op == "take":
                self.air[ch][layer] = (n, 0)
        elif op in ("next-step", "out"):
            n = args[0]
            ch, layer = TARGETS[n]
            if op == "out":
                self.air[ch].pop(layer, None)
            else:
                self.air[ch][layer] = (n, 1)
        elif op == "clear-layer":
            self.air[args[0]].pop(args[1], None)
        elif op == "clear-all":
            self.air = {"1": {}, "2": {}}

    def matches(self, state):
        if state.get("pending") or state.get("selected") != (stable_id(self.selected) if self.selected else None):
            return False
        channels = state["channels"]
        if set(channels) != {"1", "2"}:
            return False
        for ch, want in self.air.items():
            channel = channels[ch]
            actual = {x["layer"]: (x.get("takeId"), x["step"]) for x in channel["onAir"]}
            if actual != want:
                return False
            cued = channel.get("cued")
            if (cued.get("takeId") if cued else None) != self.cued[ch]:
                return False
            # Tally, selected and channels must agree; screenshots are separate human UI proof.
            for x in channel["onAir"]:
                if not any(t["takeId"] == x["takeId"] and {"channel": ch, "layer": x["layer"]} in t["onAir"] for t in state["tally"]):
                    return False
        # Tally is sparse in the real API (only cued/on-air items). Validate both directions,
        # including stale extra tally and cues, not just the presence of each on-air item.
        tally = {t["takeId"]: ({(x["channel"], x["layer"]) for x in t["onAir"]}, set(t["cued"]))
                 for t in state["tally"]}
        if len(tally) != len(state["tally"]) or set(tally) - set(TARGETS):
            return False
        for number in TARGETS:
            air = {(ch, layer) for ch, layers in self.air.items() for layer, (n, _) in layers.items() if n == number}
            cues = {ch for ch, n in self.cued.items() if n == number}
            if tally.get(number, (set(), set())) != (air, cues):
                return False
        return True


def poll(api, expected, deadline, journal=None):
    while time.monotonic() < deadline:
        state = api.call("GET", "/api/v1/playout", timeout=max(.001, deadline - time.monotonic()))
        changed = True
        if journal:
            n, length = journal
            ch, _ = TARGETS[n]
            changed = any(x.get("takeId") == n and x["journalLen"] > length for x in state["channels"][ch]["onAir"])
        if expected.matches(state) and changed:
            return state
        time.sleep(.05)
    raise Failure("engine state did not reach the expected selected/tally/cue/layer/step within 3 s")


def execute_api(api, operation):
    op, *args = operation
    if op in ("cue", "take", "next-step", "out"):
        api.call("POST", f"/api/v1/takeid/{args[0]}/{op}", {})
    elif op == "action":
        api.call("POST", f"/api/v1/takeid/{args[0]}/action/{args[1]}", args[2])
    elif op == "clear-layer":
        api.call("POST", "/api/v1/rundown/clear-layer", {"channel": args[0], "layer": args[1]})
    elif op == "clear-all":
        result = api.call("POST", "/api/v1/rundown/clear-all")
        if result.get("failed"):
            raise Failure("CLEAR ALL reported a failed channel")


def log(message):
    # Progress and diagnostics for the kept, redacted logs/driver.log (stderr); never the key.
    print(time.strftime("%H:%M:%S ") + message, file=sys.stderr, flush=True)


NDI_WATCH = None  # (Popen, status path, per-instance metadata) while receivers run.
RESULTS = None  # The run's results folder (main()), where the watcher's status goes.


def start_ndi_watch(names, status, bin_dir=None):
    """The kit's own NDI receivers, one per source, held for the whole run.

    Studio Monitor connection counts proved unreliable on the mini (0 at most checkpoints with
    both windows open), so "sending" is proven by frames our receiver gets. Studio Monitor is
    for the operator's eyes only."""
    global NDI_WATCH
    oracle = Path(bin_dir or os.environ.get("NOPLAYOUT_BIN", "")) / "noplayout-oracle"
    if not oracle.is_file():
        raise Failure("the kit's NDI receiver (bin/noplayout-oracle) is missing; re-copy the kit")
    args = [str(oracle), "watch", "--status", str(status)]
    for name in names:
        args += ["--name", name]
    # stdin stays open while the driver lives; the watcher stops when it closes. Its stderr is
    # the driver's (logs/driver.log).
    state = {"spawnMono": time.monotonic(), "spawnClockNs": watch_clock_ns(),
             "foundAnySource": False}
    proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    NDI_WATCH = (proc, Path(status), state)
    log(f"NDI watch started for {names}")


def stop_ndi_watch():
    """Reap and record every receiver end without masking a failure in a finally block."""
    global NDI_WATCH
    if NDI_WATCH is None:
        return
    proc, status, state = NDI_WATCH
    NDI_WATCH = None

    def diagnostic(message):
        try:
            log(message)
        except Exception:
            pass  # Even a closed stderr must not replace the original failure.

    how = "stdin-close"
    try:
        if proc.poll() is not None:
            how = "already-exited"
    except Exception:
        diagnostic("NDI receiver exit: could not poll receiver")
    try:
        if proc.stdin:
            proc.stdin.close()
    except Exception:
        diagnostic("NDI receiver exit: could not close stdin")
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        how = "killed-after-timeout"
        try:
            proc.kill()
            proc.wait(timeout=5)
        except Exception:
            diagnostic("NDI receiver exit: could not reap receiver after kill")
    except Exception:
        diagnostic("NDI receiver exit: could not wait for receiver")

    rc = proc.returncode
    signal_name = None
    if rc is not None and rc < 0:
        import signal
        try:
            signal_name = signal.Signals(-rc).name
        except ValueError:
            signal_name = f"SIG{-rc}"
    record = {"event": "receiver-exit", "pid": proc.pid, "how": how,
              "elapsedS": round(time.monotonic() - state["spawnMono"], 3),
              "returncode": rc, "exitCode": rc if rc is not None and rc >= 0 else None,
              "signal": signal_name, "foundAnySource": state["foundAnySource"], "stage": STAGE}
    try:
        with status.with_name("receiver-events.jsonl").open("a") as events:
            events.write(json.dumps(record) + "\n")
    except Exception:
        diagnostic("NDI receiver exit: could not write receiver-events.jsonl")
    diagnostic(f"NDI receiver exit: pid={record['pid']} how={how} exit={record['exitCode']} "
               f"signal={signal_name} elapsed={record['elapsedS']:.3f}s")
    return record


def watch_clock_ns():
    """Now on the NDI watcher's own clock, `noplayout-frames` `clock::mono_ns` (the
    `writtenMonoNs` of its status): `mach_absolute_time` on macOS, which is CLOCK_UPTIME_RAW,
    and CLOCK_MONOTONIC on Linux. Same machine, same clock: a `cargo test` in noplayout-frames
    proves the macOS identity. Elsewhere, Python's own monotonic clock (Windows: QPC, as the
    Rust side)."""
    if sys.platform == "darwin":
        return time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)
    if sys.platform.startswith("linux"):
        return time.clock_gettime_ns(time.CLOCK_MONOTONIC)
    return time.monotonic_ns()


def read_ndi_watch(status, now_ns=None):
    """The watcher's status (oracle `watch` JSON) with `elapsedMs`, the time since the watcher
    wrote it, measured now on the watcher's own clock (`None` when the status carries no usable
    write time). None while the file is not written yet or unreadable."""
    try:
        watch = json.loads(status.read_text())
    except (OSError, ValueError):
        return None
    if not isinstance(watch, dict):
        return None
    written = watch.get("writtenMonoNs")
    if isinstance(written, int) and not isinstance(written, bool) and written >= 0:
        now = watch_clock_ns() if now_ns is None else now_ns
        watch["elapsedMs"] = (now - written) / 1e6
    else:
        watch["elapsedMs"] = None
    return watch


def ndi_watch_gaps(watch, names, max_age_ms=1000):
    """Sources our receiver is not getting frames from, each with a reason, from a status.

    A frame's age counts at the check, not when the watcher wrote the file: the `ageMs` it
    serialized plus the time since it wrote (`elapsedMs`, read_ndi_watch). A stopped or frozen
    watcher therefore ages out with the same one-second bar (review t_5862947a R3)."""
    if watch is None:
        return {n: "our NDI receiver is not reporting" for n in names}
    if watch.get("runtimeMissing"):
        return {n: "our NDI receiver found no NDI runtime on this Mac" for n in names}
    elapsed = watch.get("elapsedMs")
    if not isinstance(elapsed, (int, float)) or isinstance(elapsed, bool) or elapsed != elapsed:
        return {n: "our NDI receiver's status has no write time" for n in names}
    if elapsed < 0:
        return {n: "our NDI receiver's status is dated in the future" for n in names}
    if elapsed > max_age_ms:
        return {n: f"our NDI receiver stopped reporting {elapsed / 1000:.1f} s ago" for n in names}
    seen = {s.get("name"): s for s in watch.get("sources", []) if isinstance(s, dict)}
    gaps = {}
    for n in names:
        s = seen.get(n)
        age = s.get("ageMs") if s is not None else None
        if s is None:
            gaps[n] = "not watched"
        elif not s.get("found"):
            gaps[n] = "not found on the network"
        elif age is None:
            gaps[n] = "found, no frames yet"
        elif not isinstance(age, int) or isinstance(age, bool) or age < 0:
            gaps[n] = f"bad frame age {age!r}"
        elif age + elapsed > max_age_ms:
            gaps[n] = f"no frames for {(age + elapsed) / 1000:.1f} s"
    return gaps


def check_ndi(api, require=False, wait=30, bin_dir=None):
    def checked_watch():
        if NDI_WATCH is None:
            return None
        proc, status, state = NDI_WATCH
        watch = read_ndi_watch(status)
        if watch is not None:
            written = watch.get("writtenMonoNs")
            if (isinstance(written, int) and not isinstance(written, bool)
                    and written >= state["spawnClockNs"]
                    and any(isinstance(s, dict) and s.get("found") is True
                            for s in watch.get("sources", []))):
                state["foundAnySource"] = True
        if proc.poll() is not None:
            record = stop_ndi_watch()
            assert record is not None
            outcome = record["signal"] or f"exit code {record['exitCode']}"
            phase = ("after it had found sources" if record["foundAnySource"]
                     else "before it found any source")
            raise ReceiverStopped(f"infrastructure stop: the kit's own NDI receiver ended with "
                                  f"{outcome}, {record['elapsedS']:.3f} s since start, {phase}; "
                                  "not a product result")
        return watch

    checked_watch()  # Do not hide an existing receiver's exit behind a health/API failure.
    health = api.call("GET", "/api/v1/health")
    # The engine's wire value for a found runtime is "ok" (outputs.rs RuntimeState, snake_case).
    runtime = health["ndi"]["runtime"]["state"]
    if runtime != "ok":
        if require:
            raise Failure(f"NDI runtime is required for the mini acceptance run (engine reports {runtime!r})")
        return "no runtime (monitor-only functional run)"
    names = []
    for channel in health["channels"]:
        senders = channel["ndi"]["senders"]
        if not senders:
            raise Failure("NDI sender is not sending on both channels (a channel has no sender)")
        for s in senders:
            if s["state"] not in ("waiting", "sending"):
                raise Failure(f"NDI sender is not sending on both channels ({s.get('name', 'a sender')}: "
                              f"{s['state']})")
            names.append(s.get("name", ""))
    if NDI_WATCH is None:
        if not require:
            return "senders up (no receiver check)"
        start_ndi_watch(names, Path(RESULTS or tempfile.mkdtemp(prefix="ndi-watch-")) / "ndi-watch.json", bin_dir=bin_dir)
    assert NDI_WATCH is not None
    checked_watch()
    # Proven by frames our own receivers get (the same bar: both sources sending).
    end = time.monotonic() + wait
    while True:
        watch = checked_watch()
        gaps = ndi_watch_gaps(watch, names)
        if watch is not None and not gaps:
            frames = {s["name"]: s["frames"] for s in watch["sources"]}
            log(f"NDI receiving: {frames}")
            return "received on both channels"
        log(f"NDI not received yet: {gaps}")
        if time.monotonic() >= end:
            detail = "; ".join(f"{n}: {why}" for n, why in gaps.items())
            raise Failure(f"NDI sender is not sending: the kit's own NDI receiver got no frames ({detail})")
        time.sleep(1)


def pixel_plan(state, ch, asserted=None):
    from show_calibration import NAMES
    boxes = probe.regions()
    on = {NAMES[x["takeId"]] for x in state["channels"][ch]["onAir"]}
    # Both directions: render/output cross-wiring is invisible to the API.
    foreign = {"timeout"} if ch == "1" else {"sponsor", "scorebug", "lowerThird", "ticker"}
    names = set(boxes) - {"matchup"} if asserted is None else set(asserted) | foreign
    if "matchup" in on:
        names.add("matchup")
    regions, rules, covered = {}, {}, []
    for name in sorted(names):
        others = sorted(on - {name})
        region = probe.exclusive_region(boxes[name], [boxes[x] for x in others])
        if region is None:
            covered.append(f"{name} covered by {', '.join(others)}")
            continue
        if probe.area(region) < json.loads(probe.REGION_FILE.read_text())["exclusiveMinimumArea"]:
            covered.append(f"{name}: too small")
            continue
        regions[name] = region
        rules[name] = "drawn" if name in on else "transparent"
    return regions, rules, covered


def change_region(name, regions):
    if name in ("scorebug", "ticker"):
        actions = json.loads(probe.REGION_FILE.read_text()).get("actionChanges", {})
        if name in actions:
            return tuple(actions[name]["region"])
    return regions[name]


def reference_specs(label, ch):
    settings = json.loads(probe.REGION_FILE.read_text())["references"]
    prefix = f"{label}-ch{ch}-"
    return [(key, key[len(prefix):].split("-", 1)[0], tuple(rect))
            for key, rect in settings["crops"].items() if key.startswith(prefix)]


def check_references(image, label, ch, regions, rules, baseline, *, fail_on_mismatch=True, diagnostics=None):
    settings = json.loads(probe.REGION_FILE.read_text())["references"]
    measured = {}
    for key, name, rect in reference_specs(label, ch):
        # Presence samples assert a subset, but references also bind the other fixed
        # drawn content in that same picture. Never infer a pass from missing geometry.
        if name not in regions or rules.get(name) != "drawn":
            raise Failure(f"reference region unavailable for {name} at {label}")
        if key.endswith("-exclusive") and rect != tuple(regions[name]):
            raise Failure(f"reference exclusive region differs for {name} at {label}")
        path = probe.REGION_FILE.parent / ("basketball-reference-" + key + ".png")
        crop = probe.decode(path, (rect[2] - rect[0], rect[3] - rect[1]))
        actual = probe.pixels(image, rect)
        expected = [p for row in crop for p in row]
        fraction = sum(probe.close(a, b, settings["tolerance"]) for a, b in zip(actual, expected)) / len(actual)
        baseline_fraction = sum(probe.close(a, b, settings["tolerance"]) for a, b in
                                zip(probe.pixels(baseline, rect), expected)) / len(expected)
        if baseline_fraction >= .50:
            raise Failure(f"reference cannot distinguish an empty channel: {key}")
        measured[key] = round(fraction, 6)
        if diagnostics is not None:
            diagnostics[key] = {"matchPercent": round(fraction * 100, 6),
                                "worstPixelDelta": max(abs(a - b) for p, q in zip(actual, expected) for a, b in zip(p, q)),
                                "baselineMatchPercent": round(baseline_fraction * 100, 6),
                                "meetsMinimum": fraction >= settings["minimumMatch"]}
        if fail_on_mismatch and fraction < settings["minimumMatch"]:
            raise Failure(f"reference mismatch {name} at {label} ({key}): {fraction:.2%}")
    return measured


def save_reference_candidates(image, label, ch, out):
    # Only diagnostic crops enter results. Committed files are always read-only.
    import struct
    import zlib
    folder = out / "reference-candidates"
    folder.mkdir(exist_ok=True)
    for key, _, rect in reference_specs(label, ch):
        rows = [row[rect[0]:rect[2]] for row in image[rect[1]:rect[3]]]
        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        payload = b"".join(b"\x00" + bytes(c for pixel in row for c in pixel) for row in rows)
        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 2, 0, 0, 0))
        png += chunk(b"IDAT", zlib.compress(payload)) + chunk(b"IEND", b"")
        (folder / ("basketball-reference-" + key + ".png")).write_bytes(png)


RECALIBRATE_REFERENCES = False


def channel_pixels(state, ch, image, baseline, previous=None, asserted=None, changes=None):
    regions, rules, covered = pixel_plan(state, ch, asserted)
    changes = dict(changes or {})
    if previous is not None:
        changes["lowerThird"] = (previous, .10)
    if set(changes) - set(regions):
        raise Failure("pixel change comparison requires a usable exclusive region")
    measured = probe.judge(image, baseline, rules, regions)
    for name, (before, minimum) in changes.items():
        fraction = probe.changed_fraction(image, before, change_region(name, regions))
        measured[name + "Changed"] = round(fraction, 6)
        if fraction <= minimum:
            raise Failure(f"{name} did not change more than {minimum * 100:g}%")
    return {"baselineMatch": measured, "regions": regions, "apiOnly": covered,
            "changeRegions": {name: change_region(name, regions) for name in changes}}


def settled_capture(api, state, ch, out, label, baseline, previous=None, asserted=None, changes=None, color=None):
    regions, _, _ = pixel_plan(state, ch, asserted)
    for key, _, rect in reference_specs(label.removesuffix("-after5s"), ch):
        regions["reference-" + key] = rect
    for name in changes or {}:
        regions[name + "Change"] = change_region(name, regions)
    if color:
        regions["homeColor"] = color[0]
    path = out / f"{label}-ch{ch}.jpg"
    before_path = out / f"{label}-settle-before-ch{ch}.jpg"
    probe.capture(api.port, api.token, ch, path)
    before = probe.decode(path)
    deadline = time.monotonic() + 3
    while True:
        # At least half a second between capture completions, not two adjacent JPEGs.
        time.sleep(.5)
        if path.exists():
            before_path.write_bytes(path.read_bytes())
        probe.capture(api.port, api.token, ch, path)
        image = probe.decode(path)
        matches = {name: probe.baseline_fraction(image, before, box) for name, box in regions.items()}
        if all(f >= .99 for f in matches.values()):
            reference_label = label.removesuffix("-after5s")
            # Use the full state-derived region set to bind every fixed drawn graphic,
            # even when this presence sample additionally singles out one graphic.
            reference_regions, reference_rules, _ = pixel_plan(state, ch)
            # Both fresh captures must satisfy the same state-derived rules. A
            # 99%-similar transient cannot stand in for a second correct picture.
            channel_pixels(state, ch, before, baseline, previous, asserted, changes)
            result = channel_pixels(state, ch, image, baseline, previous, asserted, changes)
            diagnostics = {}
            result["referenceMatch"] = check_references(image, reference_label, ch, reference_regions, reference_rules,
                                                        baseline, fail_on_mismatch=not RECALIBRATE_REFERENCES,
                                                        diagnostics=diagnostics)
            if RECALIBRATE_REFERENCES and not label.endswith("-after5s"):
                save_reference_candidates(image, reference_label, ch, out)
                path = out / "reference-candidates/match.json"
                combined = json.loads(path.read_text()) if path.exists() else {}
                combined.update(diagnostics)
                path.write_text(json.dumps(combined, indent=2) + "\n")
            result["settleMatch"] = {k: round(v, 6) for k, v in matches.items()}
            result["settleIntervalMinimumSeconds"] = .5
            if color:
                rect, value, positive = color
                fraction = probe.color_fraction(image, rect, value)
                result["homeColorFraction"] = fraction
                if not (fraction >= .50 if positive else fraction < .20):
                    raise Failure("homeColor positive/negative pixel control failed")
            current = api.call("GET", "/api/v1/playout")
            def picture_state(channel):
                # Live-data results may grow the journal without changing the picture.
                return {**channel, "onAir": [{k: v for k, v in entry.items() if k != "journalLen"}
                                             for entry in channel["onAir"]]}
            if picture_state(current["channels"][ch]) != picture_state(state["channels"][ch]):
                raise Failure("engine channel state changed during pixel observation")
            result["freshMatchingFrames"] = 2
            return image, result
        if time.monotonic() >= deadline:
            raise Failure("program pixels did not settle to 99% agreement in asserted regions")
        before = image


def sample_pixels(api, state, ch, out, label, baseline, previous=None, asserted=None, changes=None, color=None):
    result_path = out / f"{label}-ch{ch}-pixels.json"
    trace = []
    started = time.monotonic()
    deadline = started + 3
    try:
        while True:
            try:
                image, measured = settled_capture(api, state, ch, out, label, baseline, previous, asserted, changes, color)
                trace.append({"matched": True, "freshMatchingFrames": measured["freshMatchingFrames"],
                              "elapsedMs": round((time.monotonic() - started) * 1000)})
                measured["result"] = "PASS"
                result_path.write_text(json.dumps(measured, indent=2) + "\n")
                return image, measured
            except RuntimeError:
                trace.append({"matched": False, "freshMatchingFrames": 0})
                if time.monotonic() >= deadline:
                    raise
                time.sleep(.1)
    except RuntimeError as error:
        # A recovered picture is diagnostic only. Preserve the failing JPEG and FAIL.
        failed = out / f"{label}-ch{ch}.jpg"
        if failed.exists():
            failed.rename(out / f"{label}-failed-ch{ch}.jpg")
        time.sleep(5)
        recovered, recovery = False, None
        try:
            _, recovery = settled_capture(api, state, ch, out, label + "-after5s", baseline,
                                          previous, asserted, changes, color)
            recovered = True
        except Exception:
            pass
        # Do not print exception strings from foreign libraries or private connection details.
        measured = {"result": "FAIL", "recoveredAfter5s": recovered, "recoveryPixels": recovery}
        result_path.write_text(json.dumps(measured, indent=2) + "\n")
        print(f"{label} ch{ch} pixel FAIL; recoveredAfter5s: {str(recovered).lower()}", flush=True)
        raise error
    finally:
        (out / f"{label}-ch{ch}-frame-sync.json").write_text(json.dumps(trace, indent=2) + "\n")


def presence_samples(api, state, n, out, baseline):
    specs = {10: ("1", "player11", "lowerThird"), 18: ("1", "step-18", "matchup"),
             19: ("1", "step-19", "matchup"), 22: ("1", "step-22", "ticker"),
             23: ("1", "step-23", "ticker"), 26: ("2", "step-26", "timeout")}
    if n not in specs:
        return
    ch, label, name = specs[n]
    changes = {}
    if n == 19:
        changes["matchup"] = (probe.decode(out / "step-18-ch1.jpg"), .10)
    if n == 23:
        minimum = json.loads(probe.REGION_FILE.read_text())["actionChanges"]["ticker"]["minimumExclusive"]
        changes["ticker"] = (probe.decode(out / "step-22-ch1.jpg"), minimum)
    _, measured = sample_pixels(api, state, ch, out, label, baseline[ch], asserted={name}, changes=changes)
    for case in measured["apiOnly"]:
        print(f"STEP {n} ch{ch} pixels: n/a (too small) [{case.split(':')[0]}]" if "too small" in case
              else f"STEP {n} ch{ch} pixels: n/a ({case})", flush=True)
    if n == 26:
        # Also check timeout leakage onto Main while the Video Board is on air.
        sample_pixels(api, state, "1", out, label, baseline["1"])


def home_color_control(api, expected, out, baseline, keyboard=None):
    settings = json.loads(probe.REGION_FILE.read_text())["homeColor"]
    rect, color = settings["region"], settings["value"]
    minimum_area = json.loads(probe.REGION_FILE.read_text())["homeColorMinimumArea"]
    if probe.area(rect) < minimum_area:
        raise Failure(f"homeColor calibration requires at least {minimum_area} pixels; recalibrate")
    item_path = f"/api/v1/rundown/items/{stable_id(10)}/data"

    def set_color(value):
        # Oracle instrumentation, outside the 30 operator steps, in BOTH modes.
        # The unchanged scorebug hides homeColor from its UI schema.
        api.call("PATCH", item_path, {"homeColor": value})
        # Assert the document AND pending state, then observe the real live-update pixels.
        end = time.monotonic() + 3
        while time.monotonic() < end:
            doc = api.call("GET", "/api/v1/rundown")
            data = next(i["data"] for i in doc["items"] if i["takeId"] == 10)
            if data["homeColor"] == value:
                poll(api, expected, end)
                return
            time.sleep(.05)
        raise Failure("homeColor data change did not reach engine")

    def measure(label, positive):
        _, measured = sample_pixels(api, poll(api, expected, time.monotonic() + 3), "1", out, label,
                                    baseline, color=(rect, color, positive))
        return measured["homeColorFraction"]

    positive = measure("C3-homeColor", True)
    try:
        set_color("#1f4fa3")
        negative = measure("C3-homeColor-negative", False)
    finally:
        set_color(color)
    restored = measure("C3-homeColor-restored", True)
    result = {"region": rect, "positive": positive, "negative": negative, "restored": restored}
    (out / "C3-homeColor.json").write_text(json.dumps(result, indent=2) + "\n")


def checkpoint(api, expected, n, out, no_pixels, require_ndi, baseline, keyboard=None):
    label = CHECKPOINTS[n]
    state = poll(api, expected, time.monotonic() + 3)  # State before any pixel assertions.
    (out / f"{label}-state.json").write_text(json.dumps(state, indent=2) + "\n")
    ndi = check_ndi(api, require_ndi)
    covered = []
    if not no_pixels:
        for ch in ("1", "2"):
            previous = probe.decode(out / "player11-ch1.jpg") if n == 12 and ch == "1" else None
            changes = {}
            if n == 8 and ch == "1":
                minimum = json.loads(probe.REGION_FILE.read_text())["actionChanges"]["scorebug"]["minimumExclusive"]
                changes["scorebug"] = (probe.decode(out / "C2-ch1.jpg"), minimum)
            _, measured = sample_pixels(api, state, ch, out, label, baseline[ch], previous, changes=changes)
            (out / f"{label}-ch{ch}-pixels.json").write_text(json.dumps(measured, indent=2) + "\n")
            covered.extend(measured["apiOnly"])
        if n == 8:
            home_color_control(api, expected, out, baseline["1"], keyboard)
    notes = "".join("; pixels: n/a (too small) [" + case.split(":")[0] + "]" if "too small" in case
                    else f"; pixels: n/a ({case})" for case in covered)
    return f"{label} PASS state + {'pixels SKIPPED' if no_pixels else 'program pixels'}; NDI {ndi}{notes}"


def final_line(no_pixels):
    return "PASS (no pixels: not acceptance)" if no_pixels else "PASS"


def main():
    global STAGE, RECALIBRATE_REFERENCES, RESULTS
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, help="otherwise discover engine.holder in --data-dir")
    parser.add_argument("--token")
    parser.add_argument("--token-file", type=Path)
    parser.add_argument("--data-dir", type=Path, default=Path(os.environ.get("NOPLAYOUT_DATA_DIR", Path.home() / "Library/Application Support/noPlayout")))
    parser.add_argument("--results", type=Path)
    parser.add_argument("--no-pixels", action="store_true")
    parser.add_argument("--require-ndi", action="store_true")
    parser.add_argument("--setup-only", action="store_true")
    parser.add_argument("--keys", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--calibrate", action="store_true", help="diagnostic only; writes proposed regions in results")
    parser.add_argument("--recalibrate-references", action="store_true",
                        help="API diagnostic only; run show once and write reference candidates in results")
    a = parser.parse_args()
    if a.recalibrate_references and (a.keys or a.no_pixels or a.calibrate or a.setup_only):
        raise Failure("reference recalibration requires the API show with program pixels, not keys/setup/calibrate")
    RECALIBRATE_REFERENCES = a.recalibrate_references
    log(f"driver start: keys={a.keys} pixels={not a.no_pixels} require_ndi={a.require_ndi} "
        f"recalibrate={a.recalibrate_references}")
    if a.dry_run:
        expected = Expected()
        for n, (_, ops) in enumerate(STEPS, 1):
            for operation in ops:
                expected.apply(operation)
        assert len(STEPS) == 30 and len(CHECKPOINTS) == 8 and not any(expected.air.values())
        import show_keys
        show_keys.self_test(STEPS)
        print("PASS dry-run: 30 steps, 8 checkpoints, final empty air; no keys sent")
        return
    STAGE = "engine discovery"
    if a.port is None:
        holder = (a.data_dir / "engine.holder").read_text().strip()
        match = re.fullmatch(r"pid ([1-9][0-9]*) port ([1-9][0-9]*)", holder)
        if not match:
            raise Failure("engine holder is missing a valid port; use --port explicitly")
        a.port = int(match[2])
    if not 1 <= a.port <= 65535:
        raise Failure("port must be between 1 and 65535")
    token = a.token or (a.token_file or a.data_dir / "engine.token").read_text().strip()
    if not re.fullmatch(r"[A-Za-z0-9._-]{8,256}", token):
        raise Failure("access key file is empty or invalid")
    out = a.results or Path(tempfile.mkdtemp(prefix="basketball-show-"))
    out.mkdir(parents=True, exist_ok=True)
    api = Api(a.port, token)
    RESULTS = out
    STAGE = "show setup"
    document = setup(api, out)
    if a.setup_only:
        print("PASS show imported and created through API")
        return
    if a.require_ndi:
        # Connect the kit's own NDI receivers now and hold them for the whole run, so every
        # checkpoint reads frames that have been flowing, not a connection made just then.
        STAGE = "NDI receivers"
        print("NDI: connecting the kit's own receivers to both sources (Studio Monitor is optional)",
              flush=True)
        check_ndi(api, require=True)
    import show_calibration
    STAGE = "baseline capture"
    baseline = {} if a.no_pixels else show_calibration.baselines(sys.modules[__name__], api, out)
    if a.calibrate:
        STAGE = "diagnostic calibration"
        if a.no_pixels:
            raise Failure("calibrate requires program pixels")
        show_calibration.calibrate(sys.modules[__name__], api, document, baseline, out)
        return
    if not probe.REGION_FILE.exists():
        raise Failure("committed calibration is missing; run diagnostic --calibrate separately")
    expected = Expected()
    lines = []
    keys = None
    if a.keys:
        import importlib
        keys = importlib.import_module("show_keys")
        keys.APP_PID = int(os.environ["NOPLAYOUT_SHOW_APP_PID"])
        keys.DIAG_STDERR = True
        STAGE = "keyboard window"
        keys.wait_for_window()
    for n, (description, operations) in enumerate(STEPS, 1):
        STAGE = f"step {n} ({description})"
        log(STAGE)
        print(f"STEP {n}/30 {description}", flush=True)
        for operation in operations:
            journal = None
            if operation[0] == "action":
                ch, _ = TARGETS[operation[1]]
                entries = api.call("GET", "/api/v1/playout")["channels"][ch]["onAir"]
                journal = (operation[1], next(x["journalLen"] for x in entries if x["takeId"] == operation[1]))
            log(f"  operation {operation[0]} {list(operation[1:])}")
            if keys is not None:
                keys.execute(operation)
            else:
                execute_api(api, operation)
            expected.apply(operation)
            # Poll for at most 3 s after the last input, not while traversing the UI.
            state = poll(api, expected, time.monotonic() + 3, journal)
            (out / f"step-{n:02d}.json").write_text(json.dumps(state) + "\n")
        if n == 12 and not a.no_pixels:
            # The unchanged lower-third's intro lasts 1100 ms; compare settled graphics.
            time.sleep(1.2)
        if n in (10, 18, 19, 22, 23, 26) and not a.no_pixels:
            if n in (10, 18, 19):
                time.sleep(1.2)  # Unchanged fixture intros; settle check still required.
            presence_samples(api, poll(api, expected, time.monotonic() + 3), n, out, baseline)
        if n in CHECKPOINTS:
            line = checkpoint(api, expected, n, out, a.no_pixels, a.require_ndi, baseline, keys)
            if keys is not None:
                keys.evidence(out, CHECKPOINTS[n], a.data_dir)
            log(line)
            print(line, flush=True)
            lines.append(line)
    result = ("PASS diagnostic reference recalibration (not acceptance); review reference-candidates"
              if a.recalibrate_references else final_line(a.no_pixels))
    print(result, flush=True)
    (out / "result.txt").write_text("\n".join(lines + [result]) + "\n")


def app_log_excerpt(path=None, limit=40):
    """WARN/ERROR lines the engine logged (app.log), for driver.log when a step fails.

    What the app actually did with the keys: a refused request, a rejected cue. The raw log
    stays in the private run folder; this copies the matching lines into driver.log, which is
    redacted with the rest of the logs."""
    path = path or os.environ.get("NOPLAYOUT_SHOW_APP_LOG")
    if not path:
        return []
    try:
        lines = Path(path).read_text(errors="replace").splitlines()
    except OSError:
        return []
    keep = [x for x in lines if ((" WARN " in x or " ERROR " in x) and "noplayout_core::" in x)
            or x.startswith("noplayout-ui: ")]
    return keep[-limit:]


def refused_requests(lines):
    return sum("request refused" in x for x in lines)


def entrypoint():
    try:
        main()
        return 0
    except KeyboardInterrupt:
        print(f"FAIL {STAGE}: interrupted; owned processes will be cleaned up", flush=True)
    except Exception as error:
        import traceback
        log(f"FAIL {STAGE}: {type(error).__name__}")
        traceback.print_exc(file=sys.stderr)
        engine = app_log_excerpt()
        for line in engine:
            log(f"  app.log: {line}")
        import show_keys
        safe = isinstance(error, (Failure, probe.Failure, FixtureFailure, show_keys.OperatorFailure))
        detail = str(error) if safe else "acceptance could not complete (" + type(error).__name__ + ")"
        refused = refused_requests(engine)
        if refused:
            detail += (f" (the engine refused {refused} request{'s' if refused > 1 else ''} from the app; "
                       "see logs/driver.log)")
        print(f"FAIL {STAGE}: {detail}", flush=True)
    finally:
        stop_ndi_watch()
    return 1


if __name__ == "__main__":
    sys.exit(entrypoint())
