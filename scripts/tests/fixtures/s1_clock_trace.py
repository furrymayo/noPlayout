#!/usr/bin/python3
"""Explicit unit-test doubles for shell command/env tracing. Never real row evidence."""
import json
import os
from pathlib import Path
import signal
import sys
import threading
import time

root = Path(os.environ["TRACE_ROOT"])
role = Path(sys.argv[0]).name
args = sys.argv[1:]
if role == "s1-clock-load.py":
    role = "helper"
env = {key: value for key, value in os.environ.items()
       if (key.startswith("NOPLAYOUT_") and "TOKEN" not in key)
       or key in ("PORT", "NDI_LAYOUT", "NDI_FILL", "ALPHA_REF", "RUST_LOG")}
record = {"role": role, "args": args, "env": env}
# One append syscall per process prevents interleaved trace lines.
fd = os.open(str(root / "trace.jsonl"), os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
os.write(fd, (json.dumps(record, sort_keys=True) + "\n").encode())
os.close(fd)
stop = threading.Event()
signal.signal(signal.SIGTERM, lambda signum, frame: stop.set())
fixture_report = {"unitFixtureOnly": True, "width": 1920, "height": 1080, "pass": False}
if role == "noplayout-engine":
    if args[0] == "ctl":
        if "import" in args:
            print(json.dumps({"manifestUrl": "unit-oracle-manifest"}, separators=(",", ":")))
        else:
            print(json.dumps({"unitFixtureOnly": True}))
    else:
        (root / "owned-engine.pid").write_text(str(os.getpid()))
        print("program page configured", flush=True)
        stop.wait(10)
elif role == "noplayout-oracle":
    time.sleep(1)
    print(json.dumps(fixture_report))
elif role == "curl":
    os.kill(int((root / "owned-engine.pid").read_text()), signal.SIGTERM)
elif role == "helper":
    if args[0] == "run":
        stop.wait(10)
elif role == "row-command":
    (Path(os.environ["TMPDIR"]) / "np-ndi-oracle-A").mkdir(exist_ok=True)
    print(json.dumps(fixture_report))
