"""S1 kit plumbing. Python 3.9 stdlib; reuse the show kit's client and cleanup."""
import datetime
import importlib.util
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / file)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


kit = load("s1_show_kit", "scripts/lib/show-kit.py")
driver = load("s1_show_driver", "scripts/lib/show-driver.py")
Failure = driver.Failure


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def write_json(path, value):
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


def result_name(stamp):
    return "host-" + stamp + "-s1-rows"


def refuse_foreign_processes(processes=None):
    # comm, not command: never collect another process's arguments or credentials.
    if processes is None:
        result = subprocess.run(["ps", "-A", "-o", "comm="], capture_output=True,
                                text=True, timeout=5, check=True)
        processes = result.stdout.splitlines()
    names = {Path(line.strip()).name.lower() for line in processes}
    if names.intersection({"noplayout-engine", "noplayout-app", "noplayout", "noplayout.app"}):
        raise Failure("Another noPlayout engine or app is running. Run this kit only between shows, after closing noPlayout. Leave noComms running.")


def co_load():
    result = subprocess.run(["pgrep", "-x", "nocommsd"], capture_output=True, text=True, timeout=3)
    pids = result.stdout.split()
    cpu = None
    if pids:
        cpu = subprocess.run(["ps", "-o", "time=", "-p", pids[0]], capture_output=True,
                             text=True, timeout=3).stdout.strip() or None
    return {"at": utc(), "nocommsd": bool(pids), "nocommsdCpuTime": cpu,
            "loadavg": list(os.getloadavg())}


def ctl(api, op, **fields):
    return api.call("POST", "/api/v1/internal/ctl", dict(op=op, channel="1", **fields), timeout=16)


def inspect_bug(api, layer=1):
    view = ctl(api, "inspect")
    found = [i for i in view["instances"] if i["layer"] == layer and not i["cued"]]
    if len(found) != 1:
        raise Failure("Expected exactly one scorebug instance on its layer")
    return found[0]


def variables(api):
    response = api.call("GET", "/api/v1/variables")
    return {v["remoteName"]: v for v in response["variables"]}, response["serverNow"]


def clock_ms(clock, server_now):
    now = server_now["utcUs"]
    value = clock["valueMs"]
    if clock["running"]:
        elapsed = max(0, now - clock["anchorServerUs"]) / 1000
        value += elapsed if clock["direction"] == "up" else -elapsed
    return max(0, value) if clock["direction"] == "down" else value


def display_ms(text):
    if ":" in text:
        minutes, seconds = text.split(":")
        return int(minutes) * 60000 + round(float(seconds) * 1000)
    return round(float(text) * 1000)


def clock_check(sent, clock, server_now):
    # Compare displayed units, not raw anchor ms. Countdown rounds UP (ADR 0173),
    # and switches to tenths only at <=59.9 s. The API display is the sampled truth.
    expected = display_ms(clock["display"])
    actual = display_ms(sent)
    unit = 100 if "." in clock["display"] else 1000
    return {"ok": abs(actual - expected) <= unit, "sent": sent,
            "apiDisplay": clock["display"], "actualMs": actual, "expectedDisplayMs": expected,
            "liveMs": clock_ms(clock, server_now), "unitMs": unit,
            "errorMs": actual - expected, "running": clock["running"]}


def row_verdict(checks, required=()):
    return "PASS" if (checks and set(required).issubset(checks)
                      and all(c.get("ok") is True for c in checks.values())) else "FAIL"


def setup(api, target_channel=None):
    show = json.loads((ROOT / "fixtures/test-shows/basketball-s1.show.json").read_text())
    # K1 keeps its original order. K2 imports first, maps the full preset to the
    # oracle's existing channel, and opens it before any oracle Load/Play.
    info = None
    if target_channel is None:
        info = api.call("POST", "/api/v1/shows", {"name": show["name"]})
    else:
        for item in show["items"]:
            item["target"]["channelId"] = target_channel
    imported = {}
    for manifest_id in sorted(set(driver.package_ids().values())):
        with tempfile.TemporaryDirectory(prefix="s1-import-") as tmp:
            archive = Path(tmp) / "graphic.zip"
            driver.package_zip(ROOT / "fixtures/basketball-ograf-package" / manifest_id, archive)
            api.call("POST", "/api/v1/library/import", upload=archive, timeout=16)
        for entry in api.call("GET", "/api/v1/library")["graphics"]:
            manifest = api.call("GET", "/api/v1/library/" + entry["id"])["manifest"]
            if manifest["id"] == manifest_id:
                imported[manifest_id] = entry
    if info is None:
        info = api.call("POST", "/api/v1/shows", {"name": show["name"]})
    for value in show["variables"]:
        draft = {k: v for k, v in value.items() if k not in
                 ("running", "valueMs", "anchorUtcMs")}
        api.call("POST", "/api/v1/variables", draft)
    packages = driver.package_ids()
    for item in show["items"]:
        entry = imported[packages[item["graphic"]["versionHash"]]]
        if entry["current"] != item["graphic"]["versionHash"]:
            raise Failure("S1 preset package hash differs from the committed fixture")
        item["graphic"]["id"] = entry["id"]
    api.call("POST", "/api/v1/rundown/edits", {"op": "insert", "items": show["items"],
             "position": {"groupId": None, "after": None}})
    api.call("POST", "/api/v1/shows/save")
    api.call("POST", "/api/v1/shows/" + info["id"] + "/open")
    return info["id"]


class OwnedEngine:
    def __init__(self, raw):
        self.raw, self.data = raw, raw / "data"
        self.data.mkdir(mode=0o700)
        with socket.socket() as sock:
            sock.bind(("localhost", 0))
            self.port = sock.getsockname()[1]
        if self.port == 8686:
            raise Failure("Reserved operator port was selected; run again")
        settings = kit.settings(self.port)
        for channel in settings["channels"]:
            channel["ndi"]["sourceName"] = "NOPLAYOUT S1 " + channel["name"]
        write_json(self.data / "settings.json", settings)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("NOPLAYOUT_")}
        self.env.update(NOPLAYOUT_DATA_DIR=str(self.data), NOPLAYOUT_BIN=str(ROOT / "bin"),
                        NOPLAYOUT_HOST_DIR=str(ROOT / "bin/host"))
        self.child, self.api = None, None
        self.logs = []

    def start(self):
        log = (self.raw / ("engine-%d.log" % len(self.logs))).open("w")
        self.logs.append(log)
        # No --port: ordinary settings launch, not the harness's environment channels.
        self.child = kit.launch_app([str(ROOT / "bin/noplayout-engine")], self.env, log)
        api, pid = kit.discover(driver, self.data, self.child)
        if pid != self.child.pid or api.port != self.port:
            raise Failure("Refused to attach: isolated engine identity does not match owned child")
        self.api = api
        return self.api

    def terminate(self):
        if self.child and self.child.poll() is None:
            self.child.send_signal(signal.SIGTERM)
            try:
                self.child.wait(timeout=30)
            except subprocess.TimeoutExpired:
                kit.stop_driver(self.child)
                raise Failure("Owned engine did not stop gracefully within 30 seconds")
        if self.child and self.child.returncode != 0:
            raise Failure("Owned engine did not exit cleanly")

    def close(self):
        if self.child and self.child.poll() is None:
            try:
                # A PID handle proves ownership even if discovery failed or a port was reused.
                self.child.send_signal(signal.SIGTERM)
                self.child.wait(timeout=30)
            except Exception:
                kit.stop_driver(self.child)
        for log in self.logs:
            log.close()
