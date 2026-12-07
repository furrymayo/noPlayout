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
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
# Every static kit dependency lives in this manifest. xtask and --check-paths validate it.
PATHS = [
    "RUN-SHOW-KEYS.command", "RUN-SHOW-API.command", "SHOW.md", "VERSION",
    "bin/noPlayout.app/Contents/MacOS/noplayout-app", "bin/noplayout-engine", "bin/noplayout-output",
    "bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer", "bin/host/ograf-host.js",
    "scripts/show-api.sh", "scripts/evidence-scan.py", "scripts/lib/show-driver.py",
    "scripts/lib/monitor-probe.py", "scripts/lib/show_calibration.py", "scripts/lib/show_keys.py",
    "scripts/lib/show-kit.py", "fixtures/test-shows/basketball.show.json",
    "fixtures/test-shows/basketball-regions.json", "docs/test-shows/basketball-show.md",
] + ["fixtures/basketball-ograf-package/bball-" + name for name in
     ("sponsor-bug", "matchup", "scorebug", "lower-third", "ticker", "stat-card")]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def check_paths(root):
    for name in PATHS:
        path = root / name
        if not path.resolve().is_relative_to(root.resolve()) or not path.exists():
            raise RuntimeError("kit path missing or escaping kit: " + name)
    print("PASS show-kit paths: all dependencies resolve inside the kit")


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
            raise RuntimeError("kit app exited before the engine was ready")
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
    raise RuntimeError("engine lock, persistent key and matching healthy engine were not ready within 60 s; integrate ADR 0136 first")


def stop(app, api, engine_pid):
    # Only our isolated profile is involved; never pgrep/kill any existing app or engine.
    requested = False
    if api:
        try:
            api.call("POST", "/api/v1/internal/shutdown")
            requested = True
        except RuntimeError:
            pass
    if not requested and engine_pid and app.poll() is None:
        parent = subprocess.run(["ps", "-o", "ppid=", "-p", str(engine_pid)],
                                capture_output=True, text=True, timeout=2).stdout.strip()
        if parent == str(app.pid):
            # Failed startup before credential discovery: only a verified direct child.
            import signal
            try:
                os.kill(engine_pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
    # Let the OS reap an exited engine even if the app kept its Child handle alive.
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
            raise RuntimeError("owned engine did not exit after shutdown; profile cleanup is guarded by its OS lock")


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


def copy_logs(raw, out, scanner, deny):
    # Redact in memory BEFORE logs enter the deliverable folder. Never copy the data dir.
    for file in sorted(raw.rglob("*")):
        if file.is_file() and (file.suffix == ".log" or file.name.startswith("engine.")):
            data, _ = scanner.redact(file.read_bytes(), deny)
            if scanner.findings(data, deny):
                raise RuntimeError("kept log could not be redacted")
            dest = out / "logs" / file.relative_to(raw)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--keys", action="store_true")
    p.add_argument("--keep-logs", action="store_true")
    p.add_argument("--dry-run", action="store_true", help="exercise non-keystroke functions only")
    p.add_argument("--check-paths", type=Path, metavar="KIT")
    a = p.parse_args()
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
        raise RuntimeError("Double-click this file in Finder in the logged-in desktop (Aqua), not SSH")
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    mode = "keys" if a.keys else "api"
    # Literal host label: no real machine name in filenames or metadata.
    out = ROOT / "results" / f"host-{stamp}-show-{mode}"
    out.mkdir(parents=True, exist_ok=False)
    metadata = {"kit": (ROOT / "VERSION").read_text().strip(), "session": session, "mode": mode,
                "keepLogs": a.keep_logs, "ndiHumanReview": "pending; record Studio Monitor observations separately"}
    (out / "session.json").write_text(json.dumps(metadata, indent=2) + "\n")
    print("Show results: " + str(out), flush=True)
    print("Leave noComms running. Watch both NDI sources in Studio Monitor; keep hands off during the keyboard run.", flush=True)
    with contextlib.ExitStack() as cleanup:
        raw = Path(tempfile.mkdtemp(prefix="noplayout-show-"))
        cleanup.callback(cleanup_profile, raw)
        data = raw / "data"
        data.mkdir(mode=0o700)
        with socket.socket() as s:
            s.bind(("localhost", 0))
            port = s.getsockname()[1]
        (data / "settings.json").write_text(json.dumps(settings(port), indent=2) + "\n")
        env = {k: v for k, v in os.environ.items() if not k.startswith("NOPLAYOUT_")}
        env.update(NOPLAYOUT_DATA_DIR=str(data), NOPLAYOUT_ENGINE=str(ROOT / "bin/noplayout-engine"),
                   NOPLAYOUT_BIN=str(ROOT / "bin"), NOPLAYOUT_HOST_DIR=str(ROOT / "bin/host"))
        api = None
        engine_pid = None
        app = None
        code = 1
        try:
            with (raw / "app.log").open("w") as log:
                app = subprocess.Popen([str(ROOT / "bin/noPlayout.app/Contents/MacOS/noplayout-app")],
                                       env=env, stdout=log, stderr=log)
                api, engine_pid = discover(driver, data, app)
                env["NOPLAYOUT_SHOW_APP_PID"] = str(app.pid)
                args = ["bash", str(ROOT / "scripts/show-api.sh"), "--port", str(api.port),
                        "--data-dir", str(data), "--results", str(out), "--require-ndi"]
                if a.keys:
                    args.append("--keys")
                # Only the driver's curated checkpoint output is streamed to Terminal.
                with (out / "log.txt").open("w") as saved:
                    run = subprocess.run(args, env=env, capture_output=True, text=True, timeout=600)
                    saved.write(run.stdout)
                    print(run.stdout, end="", flush=True)
                    if run.stderr:
                        (raw / "driver.log").write_text(run.stderr)
                    code = run.returncode
        finally:
            if app:
                if engine_pid is None:
                    try:
                        match = re.fullmatch(r"pid ([1-9][0-9]*) port ([1-9][0-9]*)\s*", (data / "engine.holder").read_text())
                        engine_pid = int(match[1]) if match else None
                    except OSError:
                        pass
                try:
                    stop(app, api, engine_pid)
                except (RuntimeError, OSError, subprocess.SubprocessError):
                    print("FAIL owned app/engine shutdown was not clean; local profile cleanup remains lock-guarded", flush=True)
                    code = 1
            scanner = load("evidence_scan", ROOT / "scripts/evidence-scan.py")
            if a.keep_logs:
                deny = [socket.gethostname().encode(), str(raw).encode(), str(Path.home()).encode()]
                if api:
                    deny.append(api.token.encode())
                copy_logs(raw, out, scanner, deny)
            (out / "exit.json").write_text(json.dumps({"exitCode": code}) + "\n")
            # PNGs require human privacy review before sharing, even after this text scan.
            scanned = subprocess.run([sys.executable, str(ROOT / "scripts/evidence-scan.py"), str(out)], capture_output=True)
            if scanned.returncode:
                print("FAIL evidence scan: keep this results folder local for redaction", flush=True)
                code = 1
        if code:
            raise RuntimeError("show acceptance did not pass; see the checkpoint log in results")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print("FAIL " + (str(error) if isinstance(error, RuntimeError) else "kit launch or I/O failed"), flush=True)
        sys.exit(1)
    finally:
        print("DONE", flush=True)
