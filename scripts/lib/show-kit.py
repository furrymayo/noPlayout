#!/usr/bin/env python3
"""Double-click show kit lifecycle. Isolated settings-driven app, never an existing engine."""
import argparse
import contextlib
import datetime
import fcntl
import importlib.util
import json
import os
from pathlib import Path
from show_fixtures import FixtureFailure
from show_keys import OperatorFailure
import re
import selectors
import signal
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
# Every static kit dependency lives in this manifest. xtask and --check-paths validate it.
PATHS = [
    "RUN-SHOW-KEYS.command", "RUN-SHOW-API.command", "RUN-SHOW-API-DIAG.command", "SHOW.md", "VERSION",
    "scripts/k2g-attribute.py",
    "RUN-S1-ROWS.command", "S1.md", "scripts/lib/s1-rows.py", "scripts/lib/s1_common.py",
    "RUN-S1-D038-CLOCK.command", "scripts/lib/s1-clock-load.py",
    "fixtures/test-shows/basketball-s1.show.json",
    "bin/noPlayout.app/Contents/MacOS/noplayout-app", "bin/noplayout-engine", "bin/noplayout-output",
    "bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer", "bin/host/ograf-host.js",
    "bin/noplayout-oracle",
    "scripts/show-api.sh", "scripts/evidence-scan.py", "scripts/lib/show-driver.py",
    "scripts/lib/monitor-probe.py", "scripts/lib/show_calibration.py", "scripts/lib/show_keys.py",
    "scripts/lib/show-kit.py", "scripts/lib/show_fixtures.py", "fixtures/test-shows/basketball.show.json",
    "fixtures/test-shows/basketball-regions.json", "docs/test-shows/basketball-show.md",
] + ["fixtures/basketball-ograf-package/bball-" + name for name in
     ("sponsor-bug", "matchup", "scorebug", "lower-third", "ticker", "stat-card")]
PATHS += ["fixtures/test-shows/basketball-reference-" + key + ".png" for key in
          json.loads((ROOT / "fixtures/test-shows/basketball-regions.json").read_text())["references"]["crops"]]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


STAGE = "kit startup"


class KitFailure(RuntimeError):
    """Curated operator-facing errors only."""


def keep_logs_default():
    return os.environ.get("S7A_KEEP_LOGS", "1") == "1"


def check_paths(root):
    from show_fixtures import package_hash
    for name in PATHS:
        path = root / name
        if not path.resolve().is_relative_to(root.resolve()) or not path.exists():
            raise KitFailure("kit path missing or escaping kit: " + name)
    regions = json.loads((root / "fixtures/test-shows/basketball-regions.json").read_text())
    packages = {v["manifestId"]: v["versionHash"] for v in regions["graphics"].values()}
    if len(packages) != 6:
        raise KitFailure("kit requires exactly six calibrated packages")
    for name, wanted in packages.items():
        directory = root / "fixtures/basketball-ograf-package" / name
        if not directory.resolve().is_relative_to(root.resolve()) or package_hash(directory) != wanted:
            raise KitFailure("kit package hash differs or file missing: " + name)
    print("PASS show-kit paths: all dependencies and six package hashes verified inside the kit")


def launch_app(args, env, log):
    return subprocess.Popen(args, env=env, stdout=log, stderr=log, start_new_session=True)


def app_env(root, data, raw, diag=False):
    """The owned app's environment: never an inherited NOPLAYOUT_* knob, ours only."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("NOPLAYOUT_")}
    env.update(NOPLAYOUT_DATA_DIR=str(data), NOPLAYOUT_ENGINE=str(root / "bin/noplayout-engine"),
               NOPLAYOUT_BIN=str(root / "bin"), NOPLAYOUT_HOST_DIR=str(root / "bin/host"),
               # The driver copies the engine's WARN/ERROR lines into driver.log on a FAIL.
               NOPLAYOUT_SHOW_APP_LOG=str(raw / "app.log"),
               # The app logs what its UI did with each key (driver.log, keyboard runs).
               NOPLAYOUT_UI_TRACE="1")
    if diag:
        # ADR 0178 (D-057 follow-up): the renderers' load/long-task diagnostics, read from app.log by
        # scripts/k2g-attribute.py. The app and engine pass their environment on to the renderers.
        env["NOPLAYOUT_RENDERER_DIAG"] = "1"
    return env


def session_metadata(root, session, mode, recalibrate, keep_logs, diag=False):
    return {"kit": (root / "VERSION").read_text().strip(), "session": session, "mode": mode,
            "recalibration": recalibrate, "keepLogs": keep_logs, "diag": diag,
            "ndiHumanReview": "pending; record Studio Monitor observations separately"}


VM_STAT_COLUMNS = ("page_size", "free", "active", "inactive", "wired", "compressed", "pageins", "pageouts",
                   "swapins", "swapouts")
VM_STAT_ROWS = {"Pages free": "free", "Pages active": "active", "Pages inactive": "inactive",
                "Pages wired down": "wired", "Pages occupied by compressor": "compressed", "Pageins": "pageins",
                "Pageouts": "pageouts", "Swapins": "swapins", "Swapouts": "swapouts"}


def parse_vm_stat(text):
    """`vm_stat` text → the VM_STAT_COLUMNS values (pages, counts); a missing row is 0."""
    values = {name: 0 for name in VM_STAT_COLUMNS}
    match = re.search(r"page size of ([0-9]+) bytes", text)
    if match:
        values["page_size"] = int(match[1])
    for line in text.splitlines():
        if ":" not in line:
            continue
        label, _, number = line.partition(":")
        key = VM_STAT_ROWS.get(label.strip().strip('"'))
        digits = re.search(r"[0-9]+", number)
        if key and digits:
            values[key] = int(digits[0])
    return values


def run_vm_stat():
    return subprocess.run(["vm_stat"], capture_output=True, text=True, timeout=5).stdout


class VmStatSampler:
    """1 Hz `vm_stat` rows into a CSV (ADR 0178: memory pressure beside a K2g), stdlib only."""

    def __init__(self, path, run=run_vm_stat, interval=1.0):
        self.path, self.run, self.interval = Path(path), run, interval
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, name="vm-stat", daemon=True)

    def start(self):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with self.path.open("w") as out:
            out.write("utc_ms," + ",".join(VM_STAT_COLUMNS) + "\n")
        self._thread.start()
        return self

    def stop(self):
        self._stop.set()
        self._thread.join(timeout=10)

    def _loop(self):
        while True:
            try:
                values = parse_vm_stat(self.run())
                row = [str(int(time.time() * 1000))] + [str(values[name]) for name in VM_STAT_COLUMNS]
                with self.path.open("a") as out:
                    out.write(",".join(row) + "\n")
            except Exception:
                pass  # a missing vm_stat sample is not a show failure
            if self._stop.wait(self.interval):
                return


def stop_driver(child):
    if child.poll() is None:
        os.killpg(child.pid, signal.SIGTERM)
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)


def stream_driver(args, env, out, raw, budget=1200):
    """No pipe buffering deadlock and no lost progress on timeout or Ctrl-C."""
    step = 0
    with (out / "log.txt").open("w") as saved, (raw / "driver.log").open("wb") as errors:
        child = subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=errors,
                                 start_new_session=True, bufsize=0)
        assert child.stdout is not None
        def emit(line):
            nonlocal step
            match = re.match(r"STEP ([0-9]+)/30\b", line)
            if match:
                step = int(match[1])
            saved.write(line + "\n")
            saved.flush()
            print(line, flush=True)
        try:
            end, pending = time.monotonic() + budget, b""
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                while selector.get_map():
                    remaining = end - time.monotonic()
                    if remaining <= 0:
                        if pending:
                            emit(pending.decode("utf-8", errors="replace"))
                        emit(f"FAIL timed out after step {step}")
                        return 1
                    for key, _ in selector.select(min(.1, remaining)):
                        data = os.read(key.fd, 65536)
                        pending += data
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            emit(line.decode("utf-8", errors="replace"))
                        if not data:
                            selector.unregister(key.fileobj)
                if pending:
                    emit(pending.decode("utf-8", errors="replace"))
            try:
                return child.wait(timeout=max(.001, end - time.monotonic()))
            except subprocess.TimeoutExpired:
                emit(f"FAIL timed out after step {step}")
                return 1
        except KeyboardInterrupt:
            emit(f"FAIL interrupted after step {step}; cleaning up owned app and engine")
            raise
        finally:
            stop_driver(child)
            child.stdout.close()


def settings(port):
    channels = [{"id": str(n), "name": name, "format": {"width": 1920, "height": 1080,
                "rateNum": 60000, "rateDen": 1001}, "layers": 16, "web": {"enabled": False},
                "ndi": {"enabled": True, "sourceName": "NOPLAYOUT Show " + name,
                        "mode": "fillAlpha", "fillType": None}}
                for n, name in ((1, "Main"), (2, "Video Board"))]
    return {"schemaVersion": 1, "server": {"port": port, "scope": "localhost", "accessToken": None},
            "channels": channels, "hotkeys": {"layout": "standard", "bindings": {
                "take": ["Space"], "takeAndAdvance": ["Shift+Space"], "nextStep": ["ArrowRight"],
                "out": ["Escape"], "clearAll": ["Shift+Escape"], "selectPrevious": ["ArrowUp"],
                "selectNext": ["ArrowDown"], "sendPending": ["Ctrl+Enter"]}, "inEditMode": False},
            "ui": {"clock24h": True, "uiScale": 1.0, "openLastShow": True,
                   "afterTakeSelectNext": False, "newItemsLiveUpdates": True,
                   "newItemTakeId": "nextFreeAfterAbove"}, "diagnostics": {"logLevel": "info"},
            "rosstalk": {"enabled": False, "port": 7788}, "sourceConnections": {}}


def discover(driver, data, app):
    end = time.monotonic() + 60
    while time.monotonic() < end:
        if app.poll() is not None:
            raise KitFailure("kit app exited before the engine was ready")
        try:
            if not (data / "engine.lock").exists():
                raise ValueError("no lock")
            match = re.fullmatch(r"pid ([1-9][0-9]*) port ([1-9][0-9]*)\s*", (data / "engine.holder").read_text())
            if match:
                # The persistent key is read in-process, never logged or passed in argv.
                token = (data / "engine.token").read_text().strip()
                if not re.fullmatch(r"[A-Za-z0-9._-]{8,256}", token):
                    raise ValueError("invalid key")
                api = driver.Api(int(match[2]), token)
                health = api.call("GET", "/api/v1/health")
                if health["engine"]["pid"] == int(match[1]) and len(health["channels"]) == 2 and all(
                    c.get("recovery", {}).get("pages") for c in health["channels"]):
                    return api, int(match[1])
        except (OSError, ValueError, driver.Failure):
            pass
        time.sleep(.1)
    raise KitFailure("engine lock, persistent key and matching healthy engine were not ready within 60 s; integrate ADR 0136 first")


def stop(app, api, engine_pid):
    # Only our isolated profile is involved; never pgrep/kill any existing app or engine.
    requested = False
    if api:
        try:
            api.call("POST", "/api/v1/internal/shutdown")
            requested = True
        except Exception:
            pass
    if not requested:
        # launch_app created this session: even discovery failure leaves a known,
        # owned group. Never infer ownership from a global process-name search.
        try:
            os.killpg(app.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    # Let the OS reap an exited engine even if the app kept its Child handle alive.
    if app.poll() is None:
        app.terminate()
    try:
        app.wait(timeout=20)
    except subprocess.TimeoutExpired:
        app.kill()
        app.wait(timeout=5)
    if engine_pid:
        end = time.monotonic() + 30
        while time.monotonic() < end:
            try:
                os.kill(engine_pid, 0)
            except ProcessLookupError:
                break
            time.sleep(.1)
        else:
            raise KitFailure("owned engine did not exit after shutdown; profile cleanup is guarded by its OS lock")


def cleanup_profile(raw):
    # Never remove a live engine's profile, including startup failure before discovery.
    lock = raw / "data/engine.lock"
    if lock.exists():
        with lock.open("r+") as handle:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                print("FAIL temporary profile retained locally: its engine still holds the OS lock", flush=True)
                return
            shutil.rmtree(raw)
    else:
        shutil.rmtree(raw)


def add_private_key(raw, deny):
    # Discovery can fail after the engine created its persistent key.
    try:
        value = (raw / "data/engine.token").read_bytes().strip()
    except OSError:
        return
    if value and value not in deny:
        deny.append(value)


def copy_logs(raw, out, scanner, deny):
    # Redact in memory BEFORE logs enter the deliverable folder. Never copy credentials.
    add_private_key(raw, deny)
    for file in sorted(raw.rglob("*")):
        if file.name == "engine.token" or file.is_symlink():
            continue
        if file.is_file() and (file.suffix == ".log" or file.name.startswith("engine.")):
            data, _ = scanner.redact(file.read_bytes(), deny)
            if scanner.findings(data, deny):
                raise KitFailure("kept log could not be redacted")
            dest = out / "logs" / file.relative_to(raw)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)


def main():
    global STAGE
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--keys", action="store_true")
    p.add_argument("--recalibrate-references", action="store_true",
                   help="API diagnostic only; write proposed reference crops to results")
    p.add_argument("--keep-logs", action="store_true", default=keep_logs_default())
    p.add_argument("--dry-run", action="store_true", help="exercise non-keystroke functions only")
    p.add_argument("--diag", action="store_true",
                   help="renderer load/long-task diagnostics in app.log (NOPLAYOUT_RENDERER_DIAG=1) and a 1 Hz vm_stat CSV")
    p.add_argument("--check-paths", type=Path, metavar="KIT")
    a = p.parse_args()
    if a.keys and a.recalibrate_references:
        raise KitFailure("reference recalibration is API-only; do not use the keys launcher")
    if a.check_paths:
        check_paths(a.check_paths)
        return
    driver = load("show_driver", ROOT / "scripts/lib/show-driver.py")
    if a.dry_run:
        import show_keys
        with tempfile.TemporaryDirectory(prefix="show-kit-dry-") as temp:
            raw = Path(temp)
            (raw / "settings.json").write_text(json.dumps(settings(18686)))
            assert json.loads((raw / "settings.json").read_text())["channels"][1]["name"] == "Video Board"
            assert show_keys.process_tree({os.getpid()})
            scanner = load("evidence_scan", ROOT / "scripts/evidence-scan.py")
            (raw / "app.log").write_text("diagnostic log\n")
            copy_logs(raw, raw / "out", scanner, [])
            assert (raw / "out/logs/app.log").read_text() == "diagnostic log\n"
        show_keys.self_test(driver.STEPS)
        print("PASS show-kit dry-run: settings, process sampling, log retention; no app launched or keys sent")
        return
    check_paths(ROOT)
    session = subprocess.run(["launchctl", "managername"], capture_output=True, text=True, timeout=3).stdout.strip()
    if session != "Aqua":
        raise KitFailure("Double-click this file in Finder in the logged-in desktop (Aqua), not SSH")
    if a.keys:
        import show_keys
        STAGE = "permission preflight"
        print("Checking keyboard permissions (Automation, Accessibility, Screen Recording)...", flush=True)
        show_keys.preflight_permissions()
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    mode = "keys" if a.keys else "api-recalibration" if a.recalibrate_references else "api"
    # Literal host label: no real machine name in filenames or metadata.
    out = ROOT / "results" / f"host-{stamp}-show-{mode}"
    out.mkdir(parents=True, exist_ok=False)
    metadata = session_metadata(ROOT, session, mode, a.recalibrate_references, a.keep_logs, a.diag)
    (out / "session.json").write_text(json.dumps(metadata, indent=2) + "\n")
    print("Show results: " + str(out), flush=True)
    print("Leave noComms running and keep hands off during the keyboard run. The kit checks NDI with its own "
          "receivers; Studio Monitor is optional, for your eyes only.", flush=True)
    with contextlib.ExitStack() as cleanup:
        raw = Path(tempfile.mkdtemp(prefix="noplayout-show-"))
        cleanup.callback(cleanup_profile, raw)
        data = raw / "data"
        data.mkdir(mode=0o700)
        with socket.socket() as s:
            s.bind(("localhost", 0))
            port = s.getsockname()[1]
        (data / "settings.json").write_text(json.dumps(settings(port), indent=2) + "\n")
        env = app_env(ROOT, data, raw, a.diag)
        vm = None
        api = None
        engine_pid = None
        app = None
        code = 1
        deny = [socket.gethostname().encode(), str(raw).encode(), str(Path.home()).encode()]
        try:
            with (raw / "app.log").open("w") as log:
                STAGE = "owned app launch"
                app = launch_app([str(ROOT / "bin/noPlayout.app/Contents/MacOS/noplayout-app")], env, log)
                if a.diag:
                    vm = VmStatSampler(out / "logs" / "vm.csv").start()
                STAGE = "engine discovery"
                api, engine_pid = discover(driver, data, app)
                env["NOPLAYOUT_SHOW_APP_PID"] = str(app.pid)
                args = ["bash", str(ROOT / "scripts/show-api.sh"), "--port", str(api.port),
                        "--data-dir", str(data), "--results", str(out), "--require-ndi"]
                if a.keys:
                    args.append("--keys")
                if a.recalibrate_references:
                    args.append("--recalibrate-references")
                STAGE = "show driver"
                code = stream_driver(args, env, out, raw)
        finally:
            add_private_key(raw, deny)
            if app:
                if engine_pid is None:
                    try:
                        match = re.fullmatch(r"pid ([1-9][0-9]*) port ([1-9][0-9]*)\s*", (data / "engine.holder").read_text())
                        engine_pid = int(match[1]) if match else None
                    except OSError:
                        pass
                try:
                    stop(app, api, engine_pid)
                except (Exception, KeyboardInterrupt):
                    print("FAIL owned app/engine shutdown was not clean; local profile cleanup remains lock-guarded", flush=True)
                    code = 1
            if vm:
                vm.stop()
            scanner = load("evidence_scan", ROOT / "scripts/evidence-scan.py")
            add_private_key(raw, deny)
            if api:
                deny.append(api.token.encode())
            if a.keep_logs:
                copy_logs(raw, out, scanner, deny)
            # Include the same deny list even when discovery failed or logs are disabled.
            # PNGs still require human privacy review before sharing.
            if any(scanner.findings(scanner.read(file)[0], deny) for file in scanner.walk([str(out)])):
                print("FAIL evidence scan: keep this results folder local for redaction", flush=True)
                code = 1
            (out / "exit.json").write_text(json.dumps({"exitCode": code}) + "\n")
        if code:
            raise KitFailure("show acceptance did not pass; see the checkpoint log in results")


def interrupt_signal(signum, frame):
    # Cleanup is not re-entrant: another HUP/TERM must not interrupt stop()/killpg.
    for sig in (signal.SIGHUP, signal.SIGTERM):
        signal.signal(sig, signal.SIG_IGN)
    if signum == signal.SIGHUP:
        # A closed Terminal makes stdout/stderr raise EIO, including at Python exit.
        # Progress/interruption is already written separately to log.txt by emit().
        with open(os.devnull, "w") as sink:
            os.dup2(sink.fileno(), 1)
            os.dup2(sink.fileno(), 2)
    raise KeyboardInterrupt


def entrypoint():
    handlers = {sig: signal.signal(sig, interrupt_signal) for sig in (signal.SIGHUP, signal.SIGTERM)}
    try:
        main()
        return 0
    except KeyboardInterrupt:
        print(f"FAIL {STAGE}: interrupted; owned app and engine cleanup requested", flush=True)
    except Exception as error:
        detail = str(error) if isinstance(error, (KitFailure, FixtureFailure, OperatorFailure)) else "kit could not complete (" + type(error).__name__ + ")"
        print(f"FAIL {STAGE}: {detail}", flush=True)
    finally:
        for sig, handler in handlers.items():
            signal.signal(sig, handler)
        if "--check-paths" not in sys.argv:
            print("DONE", flush=True)
    return 1


if __name__ == "__main__":
    sys.exit(entrypoint())
