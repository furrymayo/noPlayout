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
import zipfile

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
ITEMS = [
    (1, "Sponsor", "sponsor-bug", "1", 2, {"sponsorName": "ACCEPTANCE", "logo": ""}, []),
    (2, "Matchup", "matchup", "1", 4, {"eventTitle": "BASKETBALL", "eventSubtitle": "ACCEPTANCE SHOW", "awayName": "AWAY", "homeName": "HOME"}, []),
    (10, "Scorebug", "scorebug", "1", 1, {"homeColor": "#b3202a", "awayAbbr": "AWAY", "homeAbbr": "HOME", "gameClock": "20:00", "clockRunning": False}, ["startClock", "addPoints", "stopClock", "setClock"]),
    (11, "#23 Mitchell", "lower-third", "1", 3, {"firstName": "JORDAN", "lastName": "MITCHELL", "number": "23", "detail": "GUARD", "teamColor": "#b3202a"}, []),
    (12, "#11 Carter", "lower-third", "1", 3, {"firstName": "ALEX", "lastName": "CARTER", "number": "11", "detail": "FORWARD", "teamColor": "#1f4fa3"}, []),
    (14, "Ticker", "ticker", "1", 5, {"label": "SCORES", "paused": True, "items": [{"text": "ACCEPTANCE ONE"}, {"text": "ACCEPTANCE TWO"}]}, ["nextItem"]),
    (15, "Timeout", "stat-card", "2", 1, {"firstName": "TIMEOUT", "lastName": "HOME", "title": "VIDEO BOARD", "number": "", "note": "ACCEPTANCE", "stats": []}, []),
]
TARGETS = {n: (ch, layer) for n, _, _, ch, layer, _, _ in ITEMS}


class Failure(RuntimeError):
    pass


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
    for suffix in sorted({i[2] for i in ITEMS}):
        directory = ROOT / "fixtures/basketball-ograf-package" / f"bball-{suffix}"
        with tempfile.TemporaryDirectory(prefix="show-import-") as tmp:
            archive = Path(tmp) / "graphic.zip"
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
                for file in sorted(directory.rglob("*")):
                    if file.is_file():
                        z.write(file, str(file.relative_to(directory)))
            api.call("POST", "/api/v1/library/import", upload=archive)
        # Look up the returned manifest id instead of guessing import response fields.
        for entry in api.call("GET", "/api/v1/library")["graphics"]:
            manifest = api.call("GET", f'/api/v1/library/{entry["id"]}')["manifest"]
            if manifest["id"] == f"bball-{suffix}":
                graphics[suffix] = entry
    template = json.loads((ROOT / "fixtures/test-shows/basketball.show.json").read_text())
    for number, _, suffix, _, _, _, _ in ITEMS:
        wanted = next(i for i in template["items"] if i["takeId"] == number)["graphic"]["versionHash"]
        if graphics[suffix]["current"] != wanted:
            raise Failure(f"imported bball-{suffix} hash differs from the committed show")
    if probe.REGION_FILE.exists():
        for value in json.loads(probe.REGION_FILE.read_text())["graphics"].values():
            suffix = value["manifestId"].removeprefix("bball-")
            if graphics[suffix]["current"] != value["versionHash"]:
                raise Failure("imported graphic hash differs from calibration; diagnostic recalibration required")
    api.call("POST", "/api/v1/shows", {"name": template["name"]})
    items = template["items"]
    for item in items:
        suffix = next(i[2] for i in ITEMS if i[0] == item["takeId"])
        item["graphic"]["id"] = graphics[suffix]["id"]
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


def check_ndi(api, require=False):
    health = api.call("GET", "/api/v1/health")
    runtime = health["ndi"]["runtime"]["state"]
    if runtime != "found":
        if require:
            raise Failure("NDI runtime is required for the mini acceptance run")
        return "no runtime (monitor-only functional run)"
    for channel in health["channels"]:
        senders = channel["ndi"]["senders"]
        if not senders or any(s["state"] != "sending" for s in senders):
            raise Failure("NDI sender is not sending on both channels")
    return "sending on both channels"


def channel_pixels(state, ch, image, baseline, previous=None, asserted=None):
    from show_calibration import NAMES
    boxes = probe.regions()  # Constants of record: fixtures/test-shows/basketball-regions.json.
    on = {NAMES[x["takeId"]] for x in state["channels"][ch]["onAir"]}
    names = {"timeout"} if ch == "2" else {"sponsor", "scorebug", "lowerThird", "ticker"}
    # A full-frame matchup is API-only while absent, not an assertion of empty background.
    if "matchup" in on:
        names.add("matchup")
    if asserted is not None:
        names = set(asserted)
    regions, rules, covered = {}, {}, []
    for name in sorted(names):
        others = sorted(on - {name})
        region = probe.exclusive_region(boxes[name], [boxes[x] for x in others])
        if region is None:
            covered.append(f"{name} covered by {', '.join(others)}")
            continue
        regions[name] = region
        rules[name] = "drawn" if name in on else "transparent"
    if previous is not None and "lowerThird" not in regions:
        raise Failure("C4 requires an exclusive lower-third region")
    measured = probe.judge(image, baseline, rules, regions, previous)
    return {"baselineMatch": measured, "regions": regions, "apiOnly": covered}


def sample_pixels(api, state, ch, out, label, baseline, previous=None, asserted=None):
    # HTTP state can lead the monitor encode/relay. Keep one credited stream and require
    # two successive fresh frames to satisfy the unchanged state-derived pixel rules.
    # A stable but wrong picture never passes; neither does a single transient match.
    started = time.monotonic()
    deadline = started + 3
    frames = probe.program_frames(api.port, api.token, ch, deadline)
    trace, consecutive = [], 0
    measured = {}
    last_error = RuntimeError("no fresh matching program frames")
    try:
        for index, data in enumerate(frames):
            if index == 0:
                continue  # The relay's cached frame may predate this checkpoint.
            path = out / f"{label}-ch{ch}.jpg"
            path.write_bytes(data)
            image = probe.decode(path)
            current = api.call("GET", "/api/v1/playout")
            def picture_state(channel):
                # A live-data Result can grow the journal while occupancy/step stay fixed.
                return {**channel, "onAir": [{k: v for k, v in entry.items() if k != "journalLen"}
                                             for entry in channel["onAir"]]}
            if picture_state(current["channels"][ch]) != picture_state(state["channels"][ch]):
                raise Failure("engine channel state changed during pixel observation")
            try:
                measured = channel_pixels(state, ch, image, baseline, previous, asserted)
            except RuntimeError as error:
                last_error = error
                consecutive = 0
            else:
                consecutive += 1
            trace.append({"frame": index, "matched": consecutive > 0,
                          "consecutive": consecutive, "elapsedMs": round((time.monotonic() - started) * 1000)})
            if consecutive >= 2 and time.monotonic() <= deadline:
                measured["freshMatchingFrames"] = consecutive
                return image, measured
    except (TimeoutError, StopIteration):
        pass
    finally:
        frames.close()
        (out / f"{label}-ch{ch}-frame-sync.json").write_text(json.dumps(trace, indent=2) + "\n")
    raise last_error


def home_color_control(api, expected, out, baseline, keyboard=None):
    settings = json.loads(probe.REGION_FILE.read_text())["homeColor"]
    rect, color = settings["region"], settings["value"]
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
        end = time.monotonic() + 3
        while True:
            image, _ = sample_pixels(api, poll(api, expected, time.monotonic() + 3), "1", out, label, baseline)
            fraction = probe.color_fraction(image, rect, color)
            if (fraction >= .50 if positive else fraction < .20):
                return fraction
            if time.monotonic() >= end:
                raise Failure("homeColor positive/negative pixel control failed")
            time.sleep(.1)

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
            _, measured = sample_pixels(api, state, ch, out, label, baseline[ch], previous)
            (out / f"{label}-ch{ch}-pixels.json").write_text(json.dumps(measured, indent=2) + "\n")
            covered.extend(measured["apiOnly"])
        if n == 8:
            home_color_control(api, expected, out, baseline["1"], keyboard)
    notes = "".join(f"; pixels: n/a ({case})" for case in covered)
    return f"{label} PASS state + {'pixels SKIPPED' if no_pixels else 'program pixels'}; NDI {ndi}{notes}"


def main():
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
    a = parser.parse_args()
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
    document = setup(api, out)
    if a.setup_only:
        print("PASS show imported and created through API")
        return
    import show_calibration
    baseline = {} if a.no_pixels else show_calibration.baselines(sys.modules[__name__], api, out)
    if a.calibrate:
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
    for n, (_, operations) in enumerate(STEPS, 1):
        for operation in operations:
            journal = None
            if operation[0] == "action":
                ch, _ = TARGETS[operation[1]]
                entries = api.call("GET", "/api/v1/playout")["channels"][ch]["onAir"]
                journal = (operation[1], next(x["journalLen"] for x in entries if x["takeId"] == operation[1]))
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
        if n in (10, 22, 26) and not a.no_pixels:
            if n == 10:
                time.sleep(1.2)
            # Presence samples before replacement/OFF: not extra acceptance checkpoints.
            ch = "2" if n == 26 else "1"
            state = poll(api, expected, time.monotonic() + 3)
            label = "player11" if n == 10 else f"step-{n:02d}"
            name = {10: "lowerThird", 22: "ticker", 26: "timeout"}[n]
            _, measured = sample_pixels(api, state, ch, out, label, baseline[ch], asserted={name})
            (out / f"{label}-ch{ch}-pixels.json").write_text(json.dumps(measured, indent=2) + "\n")
        if n in CHECKPOINTS:
            line = checkpoint(api, expected, n, out, a.no_pixels, a.require_ndi, baseline, keys)
            if keys is not None:
                keys.evidence(out, CHECKPOINTS[n], a.data_dir)
            print(line, flush=True)
            lines.append(line)
    print("PASS", flush=True)
    (out / "result.txt").write_text("\n".join(lines + ["PASS"]) + "\n")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, ValueError, KeyError, StopIteration, subprocess.SubprocessError) as e:
        # Only our curated failures are printable. Library/network errors can contain private URLs/paths.
        print(f"FAIL {e}" if isinstance(e, (Failure, RuntimeError)) else f"FAIL acceptance {type(e).__name__} (see the failed stage)", flush=True)
        sys.exit(1)
