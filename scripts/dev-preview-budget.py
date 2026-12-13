#!/usr/bin/env python3
"""Preview budget probe (ADR 0124 §7 method, D-056 option A amendment): the standby renderer's
process tree (browser process + CEF helpers) `cputime` delta over N seconds and RSS summed, with a
cued graphic animating in the preview, (1) with one preview monitor viewer connected and (2) with
no viewer (paused). One 1-channel engine in harness mode, no NDI. Cost numbers, not timing: agent
shells coalesce timers.

Run from the repo after `cargo build --release -p noplayout-core -p noplayout-output
-p noplayout-renderer && cargo xtask bundle --release && cargo xtask web`:

    python3 scripts/dev-preview-budget.py [--seconds 10] [--bin target/release]

Python 3.9 stdlib only (the kit's Mac has no packages).
"""
import argparse
import base64
import importlib.util
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
TOKEN_HEADER = "x-noplayout-token"
LAYER = "10"


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


class Engine:
    def __init__(self, bin_dir, host_dir, token):
        self.token = token
        self.root = Path(tempfile.mkdtemp(prefix="preview-budget-"))
        sys.path.insert(0, str(ROOT / "scripts/lib"))
        kit = load("show_kit_budget", ROOT / "scripts/lib/show-kit.py")
        # Previews are off by default everywhere (D-058): the General switch, as the kit's
        # RUN-SHOW-API-PREVIEWS sets it.
        (self.root / "settings.json").write_text(json.dumps(kit.settings(8686, previews=True)))
        env = {k: v for k, v in os.environ.items() if not k.startswith("NOPLAYOUT_")}
        env.update(NOPLAYOUT_DATA_DIR=str(self.root), NOPLAYOUT_HOST_DIR=str(host_dir),
                   NOPLAYOUT_OUTPUT=str(bin_dir / "noplayout-output"),
                   NOPLAYOUT_RENDERER=str(bin_dir / "noplayout-renderer.app/Contents/MacOS/noplayout-renderer"),
                   NOPLAYOUT_NDI="0", NOPLAYOUT_STANDBY="1", NOPLAYOUT_UI_TOKEN=token)
        self.env = env
        self.exe = bin_dir / "noplayout-engine"
        self.log = (self.root / "engine.log").open("w")
        self.child = subprocess.Popen([str(self.exe), "--port", "0"], env=env, stdin=subprocess.DEVNULL,
                                      stdout=subprocess.PIPE, stderr=self.log, text=True)
        assert self.child.stdout is not None
        deadline = time.monotonic() + 30
        self.port = None
        while time.monotonic() < deadline and self.port is None:
            line = self.child.stdout.readline()
            if not line:
                raise SystemExit("engine exited before listening; log at " + str(self.root))
            marker = "noplayout-engine: listening on http://"
            if marker in line:
                self.port = int(line.strip().split(marker, 1)[1].rsplit(":", 1)[1])
        if self.port is None:
            raise SystemExit("no listening line within 30 s")
        threading.Thread(target=lambda: [None for _ in self.child.stdout], daemon=True).start()

    def get(self, path):
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", headers={TOKEN_HEADER: self.token})
        with urllib.request.urlopen(req, timeout=5) as r:
            return json.loads(r.read())

    def post(self, path):
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", method="POST", data=b"",
                                     headers={TOKEN_HEADER: self.token})
        with urllib.request.urlopen(req, timeout=5) as r:
            return r.read()

    def channel(self):
        return self.get("/api/v1/health")["channels"][0]

    def wait(self, what, ok, secs=60):
        deadline = time.monotonic() + secs
        while time.monotonic() < deadline:
            try:
                if ok(self.channel()):
                    return
            except Exception:
                pass
            time.sleep(0.2)
        raise SystemExit(f"{what} not ready within {secs} s; log at {self.root}")

    def ctl(self, *args):
        out = subprocess.run([str(self.exe), "ctl", "--port", str(self.port), *args], env=self.env,
                             capture_output=True, text=True, timeout=30)
        if out.returncode != 0:
            raise SystemExit(f"ctl {args}: {out.stderr.strip()}")
        return json.loads(out.stdout) if out.stdout.strip().startswith("{") else out.stdout

    def stop(self):
        try:
            self.post("/api/v1/internal/shutdown")
        except Exception:
            self.child.terminate()
        try:
            self.child.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.child.kill()
        self.log.close()
        shutil.rmtree(self.root, ignore_errors=True)


class Viewer:
    """A minimal /ws/monitor/<ch>/preview client: reads frames, answers `next`, counts JPEGs."""

    def __init__(self, port, token):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=1)
        key = base64.b64encode(secrets.token_bytes(16)).decode()
        self.sock.sendall((f"GET /ws/monitor/1/preview?token={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
                           "Upgrade: websocket\r\nConnection: Upgrade\r\n"
                           f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            head += self.sock.recv(4096)
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise SystemExit("preview socket refused: " + head.split(b"\r\n", 1)[0].decode(errors="replace"))
        self.buf = head.split(b"\r\n\r\n", 1)[1]
        self.frames = 0
        self.states = []
        self.stop = False
        self.thread = threading.Thread(target=self.pump, daemon=True)
        self.thread.start()

    def read(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def send(self, opcode, payload):
        mask = secrets.token_bytes(4)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes([0x80 | opcode, 0x80 | len(payload)]) + mask + masked)

    def pump(self):
        try:
            while not self.stop:
                try:
                    b0, b1 = self.read(2)
                except socket.timeout:
                    continue
                opcode, length = b0 & 0x0F, b1 & 0x7F
                if length == 126:
                    length = struct.unpack(">H", self.read(2))[0]
                elif length == 127:
                    length = struct.unpack(">Q", self.read(8))[0]
                payload = self.read(length)
                if opcode == 2:
                    self.frames += 1
                    self.send(1, b"next")
                elif opcode == 1:
                    self.states.append(payload.decode(errors="replace"))
                elif opcode == 9:
                    self.send(10, payload)
                elif opcode == 8:
                    return
        except (ConnectionError, OSError):
            return

    def close(self):
        self.stop = True
        try:
            self.send(8, b"")
            self.sock.close()
        except OSError:
            pass
        self.thread.join(timeout=3)


def cputime_seconds(text):
    parts = text.strip().split(":")
    seconds = float(parts[-1])
    for i, part in enumerate(reversed(parts[:-1])):
        seconds += int(part) * (60 ** (i + 1))
    return seconds


def tree(pid):
    """(sum of cputime seconds, sum of RSS MB, {pid: (cputime s, rss MB, command)}) over `pid` and
    its descendants (the browser process and its CEF helpers)."""
    rows = subprocess.run(["ps", "-axo", "pid=,ppid=,cputime=,rss=,comm="], capture_output=True, text=True).stdout
    procs = {}
    for line in rows.splitlines():
        cols = line.split(None, 4)
        if len(cols) == 5:
            procs[int(cols[0])] = (int(cols[1]), cputime_seconds(cols[2]), int(cols[3]) / 1024.0,
                                   Path(cols[4]).name)
    members, frontier = set(), {pid}
    while frontier:
        p = frontier.pop()
        members.add(p)
        frontier |= {c for c, (pp, _, _, _) in procs.items() if pp == p and c not in members}
    found = {p: procs[p][1:] for p in members if p in procs}
    cpu = sum(v[0] for v in found.values())
    rss = sum(v[1] for v in found.values())
    return cpu, rss, found


def breakdown(before, after, wall):
    """Per-process CPU % and RSS of a tree between two samples, by command name."""
    out = []
    for pid, (cpu1, rss1, comm) in after.items():
        cpu0 = before.get(pid, (cpu1, rss1, comm))[0]
        out.append({"comm": comm, "cpu_pct": round((cpu1 - cpu0) / wall * 100, 1), "rss_mb": round(rss1)})
    return sorted(out, key=lambda r: -r["cpu_pct"])


def stat_card_update(n):
    return json.dumps({"stats": [{"label": "PTS", "value": str(10 + n)}, {"label": "REB", "value": str(20 + n)},
                                 {"label": "AST", "value": str(30 + n)}]})


def measure(engine, seconds, label):
    """Animate the cued stat card (one update every 400 ms, each ≈1 s of count-up) for `seconds`
    and report the standby and active trees' CPU % and RSS."""
    ch = engine.channel()
    standby, active = ch["standby"]["pid"], ch["renderer"]["pid"]
    s0, a0 = tree(standby), tree(active)
    t0 = time.monotonic()
    n = 0
    while time.monotonic() - t0 < seconds:
        engine.ctl("update", "cued", stat_card_update(n))
        n += 1
        time.sleep(0.4)
    wall = time.monotonic() - t0
    s1, a1 = tree(standby), tree(active)
    row = {"scenario": label, "wall_s": round(wall, 1),
           "standby_cpu_pct": round((s1[0] - s0[0]) / wall * 100, 1), "standby_rss_mb": round(s1[1]),
           "standby_procs": len(s1[2]),
           "active_cpu_pct": round((a1[0] - a0[0]) / wall * 100, 1), "active_rss_mb": round(a1[1])}
    print(json.dumps(row), flush=True)
    print(json.dumps({"standby_breakdown": breakdown(s0[2], s1[2], wall)}), flush=True)
    return row


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--seconds", type=float, default=10)
    p.add_argument("--bin", type=Path, default=ROOT / "target/release")
    p.add_argument("--host", type=Path, default=ROOT / "web/dist/host")
    a = p.parse_args()
    for needed in (a.bin / "noplayout-engine", a.bin / "noplayout-output",
                   a.bin / "noplayout-renderer.app/Contents/MacOS/noplayout-renderer", a.host / "ograf-host.js"):
        if not needed.exists():
            raise SystemExit(f"missing {needed}; see the module docstring for the build steps")
    token = secrets.token_urlsafe(24)
    engine = Engine(a.bin, a.host, token)
    rows = []
    try:
        engine.wait("standby", lambda c: (c.get("supervisor") or {}).get("standbyReady") is True)
        engine.wait("preview page", lambda c: any(pg.get("role") == "preview" for pg in c["supervisor"]["pages"]))
        manifest = engine.ctl("import", str(ROOT / "fixtures/basketball-ograf-package/bball-stat-card"))["manifestUrl"]
        loaded = engine.ctl("load", LAYER, manifest, "--cued")
        assert loaded["result"]["statusCode"] == 200, loaded
        # Row 1: one viewer connected (10 fps cap). Let the resume settle first.
        viewer = Viewer(engine.port, token)
        time.sleep(2)
        frames_before = viewer.frames
        rows.append(measure(engine, a.seconds, "viewer connected (10 fps cap)"))
        rows[-1]["viewer_fps"] = round((viewer.frames - frames_before) / rows[-1]["wall_s"], 1)
        print(json.dumps({"viewer_fps": rows[-1]["viewer_fps"], "states": viewer.states}), flush=True)
        viewer.close()
        # Row 2: no viewer (paused after the 2 s hysteresis).
        time.sleep(3.5)
        rows.append(measure(engine, a.seconds, "no viewer (paused)"))
        engine_log = (engine.root / "engine.log").read_text(errors="replace")
        paused = [l for l in engine_log.splitlines() if "preview paused" in l or "preview resumed" in l]
        print(json.dumps({"pause_resume_lines": len(paused)}), flush=True)
    finally:
        engine.stop()
    print()
    print("| Build | Scenario | Standby tree CPU | Standby tree RSS | Active tree |")
    print("|---|---|---|---|---|")
    for r in rows:
        extra = f" ({r['viewer_fps']} monitor fps)" if "viewer_fps" in r else ""
        print(f"| this branch, release | cued graphic animating, {r['scenario']}{extra} | {r['standby_cpu_pct']} % "
              f"({r['standby_procs']} processes) | {r['standby_rss_mb']} MB | {r['active_cpu_pct']} % / {r['active_rss_mb']} MB |")


if __name__ == "__main__":
    main()
