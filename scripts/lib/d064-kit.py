#!/usr/bin/env python3
"""D-064 pinned web image acceptance row. Python 3.9 standard library only."""


import atexit
import contextlib
import grp
import hashlib
import shlex
import errno
import concurrent.futures
import argparse
import collections
import datetime
import os
import signal
import tempfile
import threading
import time
import importlib.util
import ipaddress
import json
import re
import socket
import subprocess
import urllib.parse
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lib"))


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts/lib" / filename)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


show_kit = load("d064_show_kit", "show-kit.py")
driver = load("d064_show_driver", "show-driver.py")
probe = driver.probe
Failure = show_kit.KitFailure
scanner = show_kit.load("d064_scan", ROOT / "scripts/evidence-scan.py")


def validate_url(url, resolve=None):
    """A conservative kit preflight, not a replacement for the engine fetch guard."""
    try:
        parsed = urllib.parse.urlsplit(url)
        host, port = parsed.hostname, parsed.port or 443
        if (parsed.scheme != "https" or not host or parsed.username is not None
                or parsed.password is not None or any(ord(c) < 33 for c in url)):
            raise ValueError()
        key = host.lower().rstrip(".")
        if key == "localhost" or key.endswith((".localhost", ".local")):
            raise ValueError()
        addresses = (resolve or socket.getaddrinfo)(host, port)
        if not addresses:
            raise ValueError()
        for entry in addresses:
            ip = ipaddress.ip_address(entry[4][0])
            if not ip.is_global or ip.is_multicast or ip.is_reserved:
                raise ValueError()
            # Do not accept embedded/transition address formats in this kit row.
            if ip.version == 6 and (ip.ipv4_mapped or ip.sixtofour or ip.teredo):
                raise ValueError()
        return host, port
    except (ValueError, OSError):
        raise Failure("D064_URL needs public HTTPS; private/LAN hosts need the in-app Allow flow, outside this row") from None


def media_snapshot(entry):
    """Allowlist only: the API's original URL and any unrelated fields never enter evidence."""
    copy = entry.get("copy") or {}
    match = re.fullmatch(r"/media/([0-9a-f]{64})\.(png|jpg|gif|webp|avif|svg)", copy.get("src", ""))
    return {"state": entry.get("state"), "blanked": entry.get("blanked"),
            "category": entry.get("category") if entry.get("category") in ("unreachable", "timeout") else None,
            "sha256": match[1] if match else None, "bytes": copy.get("bytes"),
            "fetchedAt": copy.get("fetchedAt"), "checkedAt": entry.get("checkedAt"),
            "mediaType": copy.get("mediaType")}


def copy_checks(original, snapshots):
    same = bool(snapshots) and bool(original.get("sha256")) and all(
        s and s.get("sha256") == original["sha256"] for s in snapshots)
    saved = bool(snapshots) and all(s and s.get("state") in ("saved", "unreachableUsingCopy")
                                       and s.get("blanked") is False and s.get("sha256") for s in snapshots)
    timestamps_known = all(isinstance(original.get(k), int) and not isinstance(original.get(k), bool)
                           and original[k] > 0 for k in ("checkedAt", "fetchedAt"))
    unchanged = same and saved and timestamps_known and all(
        s.get("state") == original.get("state") and original.get("state") in ("saved", "unreachableUsingCopy") and
        s.get("checkedAt") == original.get("checkedAt") and
        s.get("fetchedAt") == original.get("fetchedAt") for s in snapshots)
    return {"sameSha": bool(same), "savedCopy": bool(saved), "noFetch": bool(unchanged)}


def redacted_bytes(data, deny):
    # Strip every URL (including sanitized engine log URLs), not only query strings.
    data = re.sub(rb'https?://[^\s<>\x22\x27]+', b'<web-address>', data, flags=re.I)
    data = re.sub(rb'\[[0-9a-fA-F:]+\](?::[0-9]+)?', b'<address>', data)
    data = re.sub(rb'(?<![0-9.])(?:[0-9]{1,3}\.){3}[0-9]{1,3}(?![0-9.])', b'<address>', data)
    return scanner.redact(data, deny)[0]


class LogRedactor:
    """Adapter for show-kit: remove addresses before any log reaches results."""
    @staticmethod
    def redact(data, deny):
        return redacted_bytes(data, deny), {}

    findings = staticmethod(scanner.findings)


def write_result(path, value, deny):
    # Redact string leaves BEFORE JSON encoding; quoted URL characters must not
    # corrupt JSON or leave query tails in the serialized evidence.
    def clean(item):
        if isinstance(item, str):
            data = re.sub(rb'https?://\S+', b'<web-address>', item.encode(), flags=re.I)
            return redacted_bytes(data, deny).decode("utf-8", errors="replace")
        if isinstance(item, dict):
            return {clean(k): clean(v) for k, v in item.items()}
        if isinstance(item, (list, tuple)):
            return [clean(v) for v in item]
        return item
    data = (json.dumps(clean(value), indent=2) + "\n").encode()
    if scanner.findings(data, deny):
        raise Failure("D-064 evidence could not be redacted")
    temp = path.with_suffix(".tmp")
    temp.write_bytes(data)
    temp.replace(path)


def crop_pixels(image, rect):
    x0, y0, x1, y1 = rect
    if not (0 <= x0 < x1 <= len(image[0]) and 0 <= y0 < y1 <= len(image)):
        raise ValueError("invalid crop")
    return probe.pixels(image, rect)


def crop_compare(before, after, rect):
    a, b = crop_pixels(before, rect), crop_pixels(after, rect)
    fraction = sum(probe.close(x, y, 20) for x, y in zip(a, b)) / len(a)
    return {"matchFraction": fraction, "ok": fraction >= .95}


def logo_painted(image, baseline, rect):
    values = crop_pixels(image, rect)
    # The logo interior must differ from empty air AND the light sponsor panel.
    # A blank panel is not an image. The default red shield easily clears this bar;
    # low-contrast override images may conservatively fail (not a generic logo oracle).
    ink = sum(not probe.close(p, (244, 245, 247), 35) for p in values) / len(values)
    return probe.changed_fraction(image, baseline, rect) > .40 and ink > .10


def verdicts(measured, dry_run):
    result = {}
    for key in ("setup", "pin", "cue", "offlineConfirmed", "replug", "cleanup", "evidenceScan", "execution"):
        result[key] = "PASS" if measured.get(key) is True else "FAIL"
    for section, keys in (("take", ("painted", "sameSha", "savedCopy", "noFetch")),
                          ("recoveryK3", ("k3Detected", "healthy", "cropMatch", "sameSha", "noFetch")),
                          ("recoveryK1", ("healthyNewPid", "cropMatch", "sameSha", "noFetch"))):
        values = measured.get(section, {})
        result[section] = "PASS" if all(values.get(k) is True for k in keys) else "FAIL"
    if "pfCleanup" in measured:
        result["pfCleanup"] = "PASS" if measured["pfCleanup"] is True else "FAIL"
    if dry_run:
        result["offlineConfirmed"] = "SKIPPED"
    failures = [k for k, v in result.items() if v == "FAIL"]
    result["overall"] = "FAIL" if failures else "DRY_RUN_NOT_ACCEPTANCE" if dry_run else "PASS"
    return result


def failover_kind(ch, injected_utc):
    """Use Health's serialized Failure code, correlated to its new lastFailover.

    supervisor::Record carries kind (K1/K3a/...) while lastFailover.kind is only
    warm/cold. No event-text, reason-string or log inference is needed.
    """
    last = (ch.get("recovery") or {}).get("lastFailover") or {}
    at = last.get("atUtcMs")
    if not isinstance(at, int) or isinstance(at, bool) or at <= injected_utc:
        return None
    for record in reversed((ch.get("supervisor") or {}).get("records", [])):
        if record.get("detectedUtcMs") == at:
            return record.get("kind")
    return None


def k3_detected(ch, injected_utc):
    return failover_kind(ch, injected_utc) in ("K3a", "K3b")


def operator_lines(poll, host):
    interfaces, lines = poll["interfaces"], []
    paths = interfaces["onlinePaths"]
    for row in interfaces["interfaces"]:
        name, port = row["name"], row["port"]
        if port == "Wi-Fi" and (interfaces["wifiPower"].get(name) == "On" or name in paths):
            if name in paths:
                lines.append("Wi-Fi (%s) is still on and has a route out. Turn Wi-Fi off." % name)
            else:
                lines.append("Wi-Fi (%s) is still on. Turn Wi-Fi off." % name)
        elif name in paths:
            label = "%s (%s)" % (port, name) if port else name
            lines.append(label + " still has a link and a route out. Unplug its cable.")
    outcome = poll["probe"]["result"]
    if outcome == "reachable":
        lines.append("The test connection to %s still works." % host)
    elif outcome == "timeout-unknown":
        lines.append("The test connection to %s timed out, so the kit can't tell. A VPN (for example Tailscale) may be holding a route; turn it off, then check again." % host)
    if interfaces["signal"] == "unknown":
        for error in interfaces["errors"]:
            lines.append("Couldn't read the network interfaces (%s)." % error)
    return lines


def confirm_offline(dry_run, prompt, poll, record, host, emit=print,
                    clock=time.monotonic, sleep=time.sleep):
    """Keep each poll in the caller's result, even on failure or interruption."""
    if dry_run:
        return "skipped (dry run)"
    for attempt in range(1, 4):
        row = {"try": attempt, "promptedAtUtcMs": int(time.time() * 1000),
               "polls": [], "accepted": False, "operatorLines": []}
        record["tries"].append(row)
        prompt("Unplug the network cable and turn Wi-Fi off now. Leave noComms running. Press Return when done."
               if attempt == 1 else "Fix that, then press Return to check again (try %d of 3)." % attempt)
        end = clock() + 10
        while clock() < end:
            started = clock()
            sample = poll()
            row["polls"].append(sample)
            if sample["probe"]["result"] == "unreachable" and sample["interfaces"]["signal"] == "offline":
                row["accepted"] = record["accepted"] = True
                return True
            # About one-second start-to-start cadence; no extra delay after a slow probe.
            remaining = end - clock()
            if remaining > 0:
                sleep(min(remaining, max(0, 1 - (clock() - started))))
        row["operatorLines"] = operator_lines(row["polls"][-1], host)
        for line in row["operatorLines"]:
            emit(line)
    raise Failure("offline not confirmed after 3 tries: %s; setup failure, not a product failure" %
                  "; ".join(record["tries"][-1]["operatorLines"]))


# Pinned main fixture, verified in origin/main before this kit was authored.
DEFAULT_URL = ("https://raw.githubusercontent.com/furrymayo/noPlayout/"
               "6a95ee647c38f94259c57f608194ef6239afb043/"
               "fixtures/basketball-ograf-package/bball-sponsor-bug/assets/home-logo.svg")
SOURCE_NAME = "NOPLAYOUT D064 Web Image"
# Sponsor .box uses border-box sizing (220 px including padding): measured shield
# interior at the 480x270 monitor raster. Excludes accent x400 and the empty panel.
LOGO_RECT = (408, 20, 418, 30)
SAMPLE_SECONDS = .1
MONITOR_INTERVAL_MS = 4 * 1001 / 60000 * 1000  # proto MonitorConfig: every fourth output slot
# docs/spikes/results/m4-show-20261208/evidence.md, Known issue (D-057).
D057_REFERENCE = {"firstCueToK2gMsApprox": 500, "rendererStallMsApprox": 350,
                  "lastPaintAgeAtKillMs": 353, "unansweredProbeMs": 252,
                  "pacerLateMaxMs": 0, "slotsSkipped": 0}


def connection_outcome(code):
    """A refusal/reset proves an answering host; only route/link errors prove no path."""
    if code is None or code in (errno.ECONNREFUSED, errno.ECONNRESET):
        return "reachable"
    if code in (errno.ENETUNREACH, errno.EHOSTUNREACH, errno.ENETDOWN,
                errno.EHOSTDOWN, errno.EADDRNOTAVAIL):
        return "unreachable"
    return "timeout-unknown"


def probe_outcome(rows):
    outcomes = [r["outcome"] for r in rows]
    if "reachable" in outcomes:
        return "reachable"
    return "unreachable" if outcomes and all(x == "unreachable" for x in outcomes) else "timeout-unknown"


def address_family(address):
    return "inet6" if address[0] == socket.AF_INET6 else "inet"


def resolve_addresses(host, port):
    """Private pipe only: never persist or print this child's address payload."""
    try:
        child = subprocess.run([sys.executable, str(Path(__file__).resolve()),
                                "--resolve-addresses", host, str(port)],
                               capture_output=True, text=True, timeout=3)
        if child.returncode != 0:
            return [], "failed:child"
        value = json.loads(child.stdout)
        return value["addresses"], value["dns"]
    except subprocess.TimeoutExpired:
        return [], "timeout"
    except (OSError, ValueError, KeyError, TypeError):
        return [], "failed:child"


def resolve_child(host, port):
    try:
        addresses = socket.getaddrinfo(host, port, socket.AF_UNSPEC, socket.SOCK_STREAM)
        # Drop duplicate records; keep the tuples only in memory/our private pipe.
        unique = list(dict.fromkeys(addresses))
        return {"addresses": unique, "dns": "resolved" if unique else "failed:EAI_NONAME"}
    except socket.gaierror as error:
        name = next((n for n in dir(socket) if n.startswith("EAI_") and getattr(socket, n) == error.errno), "EAI_UNKNOWN")
        return {"addresses": [], "dns": "failed:" + name}


def tcp_probe_child(addresses):
    # Give every address a chance within the whole-child budget. A silent first
    # address must not conceal an answering later address. No DNS in this child.
    def connect(entry):
        started = time.monotonic()
        code = None
        try:
            family, kind, protocol, _, address = entry
            with socket.socket(family, kind, protocol) as sock:
                sock.settimeout(2.5)
                sock.connect(tuple(address))
        except socket.timeout:
            code = errno.ETIMEDOUT
        except OSError as error:
            code = error.errno if error.errno is not None else -1
        return {"family": address_family(entry), "outcome": connection_outcome(code),
                "errno": errno.errorcode.get(code, "UNKNOWN") if code is not None else None,
                "ms": round((time.monotonic() - started) * 1000, 3)}
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, len(addresses))) as pool:
        return list(pool.map(connect, addresses))


def tcp_probe(addresses):
    started = time.monotonic()
    reason = "NO_CACHED_ADDRESS"
    rows = []
    if addresses:
        try:
            child = subprocess.run([sys.executable, str(Path(__file__).resolve()),
                                    "--cached-tcp-probe"], input=json.dumps(addresses),
                                   capture_output=True, text=True, timeout=3)
            if child.returncode != 0:
                reason = "CHILD_EXIT"
            else:
                rows = json.loads(child.stdout)
                if (not isinstance(rows, list) or len(rows) != len(addresses) or
                        any(r.get("outcome") not in ("reachable", "unreachable", "timeout-unknown") for r in rows)):
                    rows, reason = [], "CHILD_OUTPUT"
        except subprocess.TimeoutExpired:
            rows, reason = [], "CHILD_TIMEOUT"
        except (OSError, ValueError, TypeError, AttributeError):
            rows, reason = [], "CHILD_ERROR"
    if not rows:
        rows = [{"family": address_family(a), "outcome": "timeout-unknown", "errno": reason,
                 "ms": round((time.monotonic() - started) * 1000, 3)} for a in addresses]
    return {"result": probe_outcome(rows), "perAddress": rows,
            "elapsedMs": round((time.monotonic() - started) * 1000, 3)}


def parse_ifconfig(text):
    rows, current = [], None
    for line in text.splitlines():
        if line and not line[0].isspace():
            match = re.match(r"([A-Za-z][A-Za-z0-9]*): flags=[0-9a-fA-F]+<([^>]*)>", line)
            if not match:
                raise ValueError("ifconfig")
            flags = match[2].split(",")
            current = {"name": match[1], "port": None, "status": None,
                       "up": "UP" in flags, "running": "RUNNING" in flags,
                       "defaultRoute": {"v4": False, "v6": False}}
            rows.append(current)
        elif line.strip().startswith("status:"):
            status = line.strip().split(":", 1)[1].strip()
            if current is None or status not in ("active", "inactive"):
                raise ValueError("ifconfig")
            current["status"] = status
    if not rows or len({r["name"] for r in rows}) != len(rows):
        raise ValueError("ifconfig")
    return rows


def parse_default_routes(text):
    paths, column = set(), None
    for line in text.splitlines():
        fields = line.split()
        if "Destination" in fields and "Netif" in fields:
            column = fields.index("Netif")
        elif fields and column is not None:
            if len(fields) <= column or not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", fields[column]):
                raise ValueError("netstat")
            if fields[0] == "default":
                paths.add(fields[column])
    if column is None:
        raise ValueError("netstat")
    return paths


def parse_hardware_ports(text):
    ports, port = {}, None
    for line in text.splitlines():
        if line.startswith("Hardware Port: "):
            port = line.split(": ", 1)[1].strip()
        elif line.startswith("Device: "):
            name = line.split(": ", 1)[1].strip()
            if not port or not re.fullmatch(r"[A-Za-z][A-Za-z0-9]*", name):
                raise ValueError("networksetup ports")
            ports[name], port = port, None
    if not ports or port is not None:
        raise ValueError("networksetup ports")
    return ports


def interface_state(ifconfig, routes4, routes6, hardware, wifi_power, errors):
    """Parse allowlisted fields only. Addresses/raw diagnostics never enter evidence."""
    errors = list(errors)
    def parsed(label, parse, text, fallback):
        try:
            return parse(text)
        except ValueError:
            errors.append(label + ": unparseable")
            return fallback
    rows = parsed("ifconfig", parse_ifconfig, ifconfig, [])
    ports = parsed("networksetup ports", parse_hardware_ports, hardware, {})
    v4 = parsed("netstat inet", parse_default_routes, routes4, set())
    v6 = parsed("netstat inet6", parse_default_routes, routes6, set())
    known = {r["name"] for r in rows}
    if (v4 | v6) - known:
        errors.append("netstat: interface missing from ifconfig")
    online = []
    for row in rows:
        name = row["name"]
        row.update(port=ports.get(name), defaultRoute={"v4": name in v4, "v6": name in v6})
        active = row["status"] == "active" or (row["status"] is None and row["up"] and row["running"])
        if not name.startswith(("lo", "utun")) and active and (name in v4 or name in v6):
            online.append(name)
    return {"signal": "unknown" if errors else "online" if online else "offline",
            "onlinePaths": online, "wifiPower": wifi_power, "interfaces": rows,
            "errors": list(dict.fromkeys(errors))}


def interface_snapshot():
    def read(label, argv):
        try:
            child = subprocess.run(argv, capture_output=True, text=True, timeout=3,
                                   env=dict(os.environ, LC_ALL="C", LANG="C"))
            if child.returncode == 0:
                return child.stdout, None
            return "", label + ": failed"
        except subprocess.TimeoutExpired:
            return "", label + ": timeout"
        except OSError:
            return "", label + ": unavailable"
    commands = [("ifconfig", ["/sbin/ifconfig", "-a"]),
                ("netstat inet", ["/usr/sbin/netstat", "-rn", "-f", "inet"]),
                ("netstat inet6", ["/usr/sbin/netstat", "-rn", "-f", "inet6"]),
                ("networksetup ports", ["/usr/sbin/networksetup", "-listallhardwareports"])]
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        outputs = list(pool.map(lambda cmd: read(*cmd), commands))
    errors = [error for _, error in outputs if error]
    power = {}
    try:
        ports = parse_hardware_ports(outputs[3][0])
    except ValueError:
        ports = {}
    for name, port in ports.items():
        if port == "Wi-Fi":
            label = "networksetup Wi-Fi " + name
            text, error = read(label, ["/usr/sbin/networksetup", "-getairportpower", name])
            match = re.fullmatch(r"Wi-Fi Power \(" + re.escape(name) + r"\): (On|Off)\s*", text)
            power[name] = match[1] if match and not error else None
            if error or not match:
                errors.append(error or label + ": unparseable")
    return interface_state(outputs[0][0], outputs[1][0], outputs[2][0], outputs[3][0], power, errors)


def network_poll(host, port, addresses):
    at = int(time.time() * 1000)
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        tcp = pool.submit(tcp_probe, addresses)
        dns = pool.submit(resolve_addresses, host, port)
        interfaces = pool.submit(interface_snapshot)
        probe_result = tcp.result()
        probe_result["dns"] = dns.result()[1]  # informational; never replaces the cached addresses
        return {"atUtcMs": at, "probe": probe_result, "interfaces": interfaces.result()}


def prepare_offline_check(host, port, result):
    addresses, dns = resolve_addresses(host, port)
    record = {"rule": "accept only probe=unreachable AND interfaces=offline; unknown != offline; 3 tries x 10 s",
              "cachedAddressCount": len(addresses),
              "cachedFamilies": sorted({address_family(a) for a in addresses}),
              "baseline": None, "tries": [], "accepted": False}
    result["offlineCheck"] = record
    if not addresses:
        raise Failure("no cached addresses (%s); setup failure, not a product failure" % dns)
    record["baseline"] = network_poll(host, port, addresses)
    baseline = record["baseline"]
    if baseline["probe"]["result"] != "reachable" or baseline["interfaces"]["signal"] != "online":
        raise Failure("offline detector self-check failed: probe=%s, interfaces=%s; setup failure, not a product failure" %
                      (baseline["probe"]["result"], baseline["interfaces"]["signal"]))
    return addresses


def pf_status(text):
    values = re.findall(r"^Status: (Enabled|Disabled)(?:\s.*)?$", text, re.M)
    if len(values) != 1:
        raise Failure("Couldn't read the firewall status; setup failure, not a product failure")
    return values[0]


def pf_packets(text, label):
    # -vsr may include @0 and a separate evaluation/packet/byte counter line.
    rules = [line for line in text.splitlines() if re.match(r"^(?:@\d+\s+)?(?:block|pass)\b", line)]
    counts = re.findall(r"\bPackets:\s*(\d+)\b", text)
    if len(rules) != 1 or ('label "' + label + '"') not in rules[0] or len(counts) != 1:
        raise Failure("Couldn't read the logo firewall counter; setup failure, not a product failure")
    return int(counts[0])


def pf_table_count(text):
    try:
        values = [ipaddress.ip_address(line.strip()) for line in text.splitlines() if line.strip()]
        if len(values) != len(set(values)):
            raise ValueError()
        return len(values)
    except ValueError:
        raise Failure("Couldn't read the logo firewall table; setup failure, not a product failure") from None


PF_ANCHOR = "com.apple/noplayout.d064"
PF_SIGNALS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)


@contextlib.contextmanager
def defer_pf_signals(deliver=True):
    # Other kit threads can receive a process-directed signal while main is
    # masked; Python still dispatches their handler on main. Queue the handler
    # as well as masking main/its root children until the token is recorded.
    queued = []
    handlers = {sig: signal.signal(sig, lambda signum, frame: queued.append(signum)) for sig in PF_SIGNALS}
    previous = signal.pthread_sigmask(signal.SIG_BLOCK, PF_SIGNALS)
    try:
        yield
    finally:
        try:
            signal.pthread_sigmask(signal.SIG_SETMASK, previous)
        finally:
            for sig, handler in handlers.items():
                signal.signal(sig, handler)
        if deliver and queued:
            handler = handlers[queued[0]]
            if callable(handler):
                handler(queued[0], None)
            elif handler != signal.SIG_IGN:
                raise KeyboardInterrupt()


def is_admin():
    try:
        return grp.getgrnam("admin").gr_gid in set(os.getgroups()) | {os.getgid()}
    except KeyError:
        return False


class PfBlock:
    """Own only one anchor and one pf enable reference, never the global ruleset.

    runner/admin are dependency injection for tests, not environment overrides.
    tools can replace executables only for an explicit, non-root dry rehearsal.
    No elevated process executes a kit file or inherits a new session/TTY.
    """
    def __init__(self, run_id, result, measured, runner=None, admin=None, emit=print,
                 dry_run=False, tools=None, watchdog_seconds=600):
        if not re.fullmatch(r"[A-Za-z0-9-]{1,64}", run_id):
            raise Failure("Invalid firewall run label")
        if (tools is not None or watchdog_seconds != 600) and not dry_run:
            raise Failure("Firewall test overrides need --dry-run")
        if dry_run and (tools is None or os.geteuid() == 0):
            raise Failure("Firewall dry run needs fake tools and a non-root account; no real sudo or pfctl will run")
        self.sudo, self.pfctl = "/usr/bin/sudo", "/sbin/pfctl"
        if tools is not None:
            self.sudo, self.pfctl = (str((tools / n).resolve()) for n in ("sudo", "pfctl"))
            if any(not Path(p).is_file() or not os.access(p, os.X_OK) for p in (self.sudo, self.pfctl)):
                raise Failure("Firewall dry run needs executable fake sudo and pfctl")
        self.runner, self.admin, self.emit = runner or subprocess.run, admin or is_admin, emit
        self.dry_run, self.seconds = dry_run, watchdog_seconds
        self.label, self.token = "d064-" + run_id, None
        self.authorized = self.touched = self.closed = self.enable_attempted = False
        self.done, self.keepalive = threading.Event(), None
        self.measured = measured
        self.record = result["pfBlock"] = {"anchor": PF_ANCHOR, "label": self.label,
            "addressCount": {"inet": 0, "inet6": 0}, "statusBefore": None,
            "tokenObtained": False, "watchdog": {"armed": False, "seconds": self.seconds},
            "tokenReleased": False, "restored": False, "simulated": dry_run}
        atexit.register(self.cleanup)

    def root(self, args, stdin=None, check=True):
        try:
            child = self.runner([self.sudo, "-n", self.pfctl] + args,
                input=stdin, capture_output=True, text=True, timeout=8,
                env=dict(os.environ, LC_ALL="C", LANG="C"))
        except (OSError, subprocess.TimeoutExpired):
            raise Failure("The logo firewall command couldn't finish; setup failure, not a product failure") from None
        if check and child.returncode != 0:
            # No argv/stdout/stderr in evidence: states and tables can carry addresses.
            raise Failure("The logo firewall command was refused; setup failure, not a product failure")
        return child

    def authorize(self):
        if not self.dry_run and not self.admin():
            raise Failure("This step needs an administrator account on this Mac. Log in as an admin and run the kit again.")
        self.emit("The kit will block only the logo's web address on this Mac for up to 10 minutes. The show network, NDI, noComms and remote access stay up. Enter your Mac password once when asked.")
        # Foreground, inherited Terminal stdin/stdout; never read the password.
        try:
            child = self.runner([self.sudo, "-v"], timeout=120)
        except (OSError, subprocess.TimeoutExpired):
            raise Failure("Administrator permission wasn't granted; setup failure, not a product failure") from None
        if child.returncode:
            raise Failure("Administrator permission wasn't granted; setup failure, not a product failure")
        self.authorized = True
        self.keepalive = threading.Thread(target=self.keep_ticket, daemon=True)
        self.keepalive.start()

    def keep_ticket(self):
        while not self.done.wait(60):
            try:
                child = self.runner([self.sudo, "-n", "-v"], capture_output=True, timeout=8)
                if child.returncode:
                    self.record["ticketRefreshFailed"] = True
            except (OSError, subprocess.TimeoutExpired):
                self.record["ticketRefreshFailed"] = True

    def start_transaction(self, rules):
        # One system shell owns startup through watchdog installation, independently
        # of Python's lifetime. Before it can mutate pf it ignores Terminal signals
        # and broken result pipes, and installs an EXIT rollback. No root kit files,
        # global -d, token handoff file, new session or per-TTY sudo-ticket loss.
        p, a = shlex.quote(self.pfctl), shlex.quote(PF_ANCHOR)
        script = '''# d064-start-transaction
trap '' HUP INT TERM PIPE
# The foreground sudo/sh may be killed by the caller's command timeout. Its
# protected worker must still finish rollback/timer installation in that case.
# Save the pipe before launching an async list: dash replaces fd 0 with
# /dev/null before applying its redirections, so <&0 cannot preserve it.
exec 3<&0
(
set -f
p=%s
a=%s
label=%s
token=
cleanup() {
    current=$("$p" -a "$a" -sr 2>/dev/null)
    case "$current" in
        *"$label"*) "$p" -a "$a" -F all >/dev/null 2>&1 ;;
    esac
    if [ -n "$token" ]; then "$p" -X "$token" >/dev/null 2>&1; fi
}
trap 'cleanup' EXIT
"$p" -a "$a" -f - >/dev/null 2>&1 || exit 71
enabled=$("$p" -E 2>&1)
enable_rc=$?
# Token lines are ASCII words. No external parser or untrusted shell evaluation.
old_ifs=$IFS
IFS='
'
for line in $enabled; do
    IFS=' '
    set -- $line
    IFS='
'
    if [ "$#" -eq 3 ] && [ "$1" = Token ] && [ "$2" = : ]; then
        case "$3" in ''|*[!0-9]*) ;; *) token=$3 ;; esac
    fi
done
IFS=$old_ifs
[ "$enable_rc" -eq 0 ] || exit 72
# Enabled, but the release reference is unknown: the EXIT trap still flushes.
[ -n "$token" ] || exit 74
( trap '' HUP INT TERM PIPE; /bin/sleep %d; cleanup ) </dev/null >/dev/null 2>&1 &
[ "$!" -gt 0 ] || exit 73
trap - EXIT
# The watchdog already owns the token if Python dies before reading this pipe.
printf 'Token : %%s\\n' "$token" || :
) <&3 3<&- &
worker=$!
# The worker has fd 0 only; neither it nor its watchdog inherits saved fd 3.
exec 3<&-
wait "$worker"
''' % (p, a, shlex.quote('label "' + self.label + '"'), self.seconds)
        try:
            child = self.runner([self.sudo, "-n", "/bin/sh", "-c", script],
                input=rules, capture_output=True, text=True, timeout=8, cwd="/",
                env={"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"})
        except (OSError, subprocess.TimeoutExpired):
            raise Failure("Couldn't finish firewall startup; its independent undo owns any started block") from None
        if child.returncode == 74:
            self.record["enableReferenceUnknown"] = True
            raise Failure("The firewall was switched on but its release reference couldn't be read; setup failure, not a product failure")
        if child.returncode:
            raise Failure("Couldn't finish firewall startup; its startup rollback was requested")
        match = re.findall(r"^Token\s*:\s*([0-9]+)\s*$", child.stdout, re.M)
        if len(match) != 1:
            raise Failure("Couldn't read the firewall enable token; the independent timer still owns cleanup")
        self.token = match[0]
        self.record["tokenObtained"] = True
        self.record["watchdog"]["armed"] = True

    def load(self, addresses):
        if not self.authorized or self.closed:
            raise Failure("Firewall permission is not ready")
        values = sorted({str(ipaddress.ip_address(a[4][0])) for a in addresses})
        if not values:
            raise Failure("No logo addresses to block; setup failure, not a product failure")
        self.record["addressCount"] = {"inet": sum(ipaddress.ip_address(a).version == 4 for a in values),
                                       "inet6": sum(ipaddress.ip_address(a).version == 6 for a in values)}
        self.count = len(values)
        rule = 'block return out quick to <d064logo> label "' + self.label + '"\n'
        normalized = 'table <d064logo> { <addresses> }\n' + rule
        self.record["rulesSha256"] = hashlib.sha256(normalized.encode()).hexdigest()
        try:
            with defer_pf_signals():
                self.record["statusBefore"] = pf_status(self.root(["-s", "info"]).stdout)
                main = self.root(["-sr"]).stdout
                if not re.search(r'^anchor "com\.apple/\*"(?: all)?\s*$', main, re.M):
                    raise Failure("The Mac's built-in firewall rules aren't loaded, so the kit can't block the logo safely.")
                if self.root(["-a", PF_ANCHOR, "-sr"]).stdout.strip():
                    raise Failure("Another logo firewall test still owns the anchor. Wait ten minutes before trying again.")
                # Mark before loading so partial load failures still get undone.
                self.touched = True
                self.enable_attempted = True
                self.start_transaction('table <d064logo> { ' + ', '.join(values) + ' }\n' + rule)
                self.record["loadedAtUtcMs"] = int(time.time() * 1000)
                has_states = False
                if self.record["statusBefore"] == "Enabled":
                    # Anchor rules hide stateful passes from main -sr. Inspect the
                    # in-memory state listing too; never retain or print it.
                    states = self.root(["-ss"]).stdout
                    has_states = any(address in states for address in values)
                if self.record["statusBefore"] == "Enabled" and (has_states or re.search(r"\b(?:keep|modulate|synproxy) state\b", main)):
                    for address in values:
                        self.root(["-k", "0.0.0.0/0" if ipaddress.ip_address(address).version == 4 else "::/0", "-k", address])
                self.readback()
        except BaseException:
            self.cleanup()
            raise

    def readback(self):
        text = self.root(["-a", PF_ANCHOR, "-sr"]).stdout.strip()
        # pfctl canonicalizes the implicit source as `from any`.
        pattern = r'block return out quick (?:from any )?to <d064logo> label "' + re.escape(self.label) + '"'
        if not re.fullmatch(pattern, text):
            raise Failure("The logo firewall rule didn't read back exactly; setup failure, not a product failure")
        count = pf_table_count(self.root(["-a", PF_ANCHOR, "-t", "d064logo", "-T", "show"]).stdout)
        if count != self.count or pf_status(self.root(["-s", "info"]).stdout) != "Enabled":
            raise Failure("The logo firewall table or enable state didn't read back; setup failure, not a product failure")
        self.record["readback"] = {"rules": 1, "tableCount": count}
        return True

    def packets(self):
        return pf_packets(self.root(["-a", PF_ANCHOR, "-vsr"]).stdout, self.label)

    def cleanup(self):
        if self.closed:
            return
        with defer_pf_signals(deliver=False):
            ok = not self.enable_attempted or self.token is not None
            try:
                if self.touched:
                    # Do not let an old owner's finally flush a newer run.
                    rules = self.root(["-a", PF_ANCHOR, "-sr"]).stdout
                    if (not rules.strip() or ('label "' + self.label + '"') in rules or
                            not re.search(r'label "d064-[A-Za-z0-9-]+"', rules)):
                        self.root(["-a", PF_ANCHOR, "-F", "all"])
                    else:
                        ok = False
            except Exception:
                ok = False
            # Token release must still be tried if flush/readback failed.
            if self.token:
                try:
                    self.record["tokenReleased"] = self.root(["-X", self.token], check=False).returncode == 0
                    ok = ok and self.record["tokenReleased"]
                except Exception:
                    ok = False
            if self.touched:
                try:
                    after = self.root(["-a", PF_ANCHOR, "-sr"]).stdout
                    self.record["anchorRulesAfter"] = len([s for s in after.splitlines() if s.strip()])
                    self.record["statusAfter"] = pf_status(self.root(["-s", "info"]).stdout)
                    self.record["restored"] = self.record["statusAfter"] == self.record["statusBefore"]
                    ok = ok and self.record["restored"] and self.record["anchorRulesAfter"] == 0
                except Exception:
                    ok = False
                self.record["unloadedAtUtcMs"] = int(time.time() * 1000)
                self.measured["pfCleanup"] = bool(ok)
                if not ok:
                    self.emit("FIREWALL CLEANUP FAILED. Keep this Terminal open. Run: " + self.fix_line())
            else:
                self.measured["pfCleanup"] = True
            self.done.set()
            if self.keepalive:
                self.keepalive.join(timeout=10)
            self.closed = True
            atexit.unregister(self.cleanup)

    def fix_line(self):
        if self.token:
            return 'sudo /sbin/pfctl -X ' + self.token
        # Without a token -F all may not be the whole fix. The kit never runs -d;
        # only a person who saw the prior state decides on it.
        fix = 'sudo /sbin/pfctl -a ' + PF_ANCHOR + ' -F all'
        before, after = self.record["statusBefore"], self.record.get("statusAfter")
        if self.record.get("enableReferenceUnknown") or after != before:
            fix += ', then check sudo /sbin/pfctl -s info'
            if before == "Disabled" and after == "Enabled":
                fix += '. The firewall was off before this run: sudo /sbin/pfctl -d puts it back the way it was'
        return fix


@contextlib.contextmanager
def pf_guard(block):
    def interrupted(signum, frame):
        raise KeyboardInterrupt()
    handlers = {sig: signal.signal(sig, interrupted) for sig in PF_SIGNALS}
    try:
        yield block
    finally:
        try:
            block.cleanup()
        finally:
            for sig, handler in handlers.items():
                signal.signal(sig, handler)


def prepare_pf_check(host, port, result, api):
    record = result["offlineCheck"] = {"rule": "labelled anchor + blocked TCP + packet delta >= address count + en0/health/NDI online + failed engine refresh with same SHA; 3 tries x 10 s, refresh <= 30 s",
        "baseline": None, "tries": [], "accepted": False}
    # DNS is collected online, right after the pin, not while the block is active.
    addresses = {}
    for attempt in range(3):
        resolved, _ = resolve_addresses(host, port)
        for row in resolved:
            key = (row[0], row[4][0])
            addresses[key] = row
        if attempt < 2:
            time.sleep(1)
    cached = list(addresses.values())
    record["cachedAddressCount"] = len(cached)
    record["cachedFamilies"] = sorted({address_family(a) for a in cached})
    if not cached:
        raise Failure("No cached logo addresses; setup failure, not a product failure")
    baseline = record["baseline"] = network_poll(host, port, cached)
    baseline["ndiRuntimeState"] = api.call("GET", "/api/v1/health")["ndi"]["runtime"]["state"]
    if (baseline["interfaces"]["signal"] != "online" or "en0" not in baseline["interfaces"]["onlinePaths"] or
            not any(r.get("errno") is None for r in baseline["probe"]["perAddress"])):
        raise Failure("offline detector self-check failed: the logo must connect and the show network (en0) must be up; setup failure, not a product failure")
    return cached


def pf_poll(block, api, addresses, ndi_baseline):
    sample = {"atUtcMs": int(time.time() * 1000), "anchorActive": False,
              "counterDelta": 0, "probe": {"blocked": False}, "showNetwork": {"ok": False},
              "refresh": {"checked": False}, "accepted": False}
    try:
        sample["anchorActive"] = block.readback()
        before = block.packets()
        tcp = (json.loads(block.root(["--d064-simulated-probe"]).stdout) if block.dry_run else tcp_probe(addresses))
        sample["simulated"] = block.dry_run
        after = block.packets()
        sample["counterDelta"] = after - before
        rows = tcp.get("perAddress", [])
        # pf on XNU may refuse, reset, time out or report no route. Require a real
        # socket errno, not our probe-child diagnostic codes, on EVERY address.
        blocked = len(rows) == len(addresses) > 0 and all(r.get("errno") in errno.errorcode.values() for r in rows)
        sample["probe"] = dict(tcp, blocked=blocked, addressCount=len(addresses))
    except Failure:
        sample["firewallReadbackFailed"] = True
    interfaces = interface_snapshot()
    health_ok, ndi_state = False, None
    try:
        ndi_state = api.call("GET", "/api/v1/health")["ndi"]["runtime"]["state"]
        health_ok = True
    except Exception:
        pass
    sample["showNetwork"] = {"interfaces": interfaces, "healthOk": health_ok,
        "ndiRuntimeState": ndi_state if ndi_state in ("ok", "missing", "error", "unavailable") else "unknown",
        "ndiUnchanged": ndi_state == ndi_baseline,
        "ok": interfaces["signal"] == "online" and "en0" in interfaces["onlinePaths"] and health_ok and ndi_state == ndi_baseline}
    sample["accepted"] = (sample["anchorActive"] and sample["probe"]["blocked"] and
                          sample["counterDelta"] >= len(addresses) > 0 and sample["showNetwork"]["ok"])
    return sample


def pf_operator_lines(sample):
    lines = []
    if not sample["anchorActive"]:
        lines.append("The logo firewall rule couldn't be verified, so the kit can't continue safely.")
    if not sample["probe"]["blocked"]:
        lines.append("The logo's web address still answers, or the test connection couldn't be checked, so the block isn't proven.")
    if sample["counterDelta"] < sample["probe"].get("addressCount", 1):
        lines.append("The firewall counter didn't move enough, so the kit can't prove the block caught every test connection.")
    network = sample["showNetwork"]
    if not network["ok"]:
        interfaces = network.get("interfaces", {})
        if interfaces.get("signal") != "online" or "en0" not in interfaces.get("onlinePaths", []):
            lines.append("The show network (en0) looks down; check it before continuing.")
        if not network.get("healthOk"):
            lines.append("The kit's engine isn't answering its health check.")
        if not network.get("ndiUnchanged"):
            lines.append("The NDI runtime changed; check it before continuing.")
    return lines


def confirm_pf_offline(block, poll, record, prompt=input, emit=print,
                       clock=time.monotonic, sleep=time.sleep):
    try:
        for attempt in range(1, 4):
            row = {"try": attempt, "polls": [], "accepted": False, "operatorLines": []}
            record["tries"].append(row)
            if not block.dry_run:
                prompt("Press Return to check the logo-only block. Leave cables and Wi-Fi connected, and leave noComms running."
                       if attempt == 1 else "Fix that, then press Return to check again (try %d of 3)." % attempt)
            end = clock() + 10
            while clock() < end:
                started = clock()
                sample = poll()
                row["polls"].append(sample)
                if sample["accepted"]:
                    row["accepted"] = True
                    # The caller must still prove the engine's explicit fetch fails.
                    return True
                remaining = end - clock()
                if remaining > 0:
                    sleep(min(remaining, max(0, 1 - (clock() - started))))
            row["operatorLines"] = pf_operator_lines(row["polls"][-1])
            for line in row["operatorLines"]:
                emit(line)
        raise Failure("logo block not confirmed after 3 tries; setup failure, not a product failure")
    except BaseException:
        block.cleanup()
        raise


def confirm_pf_refresh(api, url, pin, record, clock=time.monotonic, sleep=time.sleep):
    record.update(checked=True, failedWithSameSha=False, simulated=False, reasonCode=None)
    queued = api.call("POST", "/api/v1/rundown/media/refresh", {"url": url})
    end = clock() + 30
    if url not in queued.get("queued", []):
        raise Failure("the block didn't stop the engine's own fetch: refresh wasn't queued; setup failure, not a product failure")
    while clock() < end:
        media = get_media(api, url)
        if media:
            if media.get("sha256") != pin["sha256"] or media.get("blanked") is not False:
                break
            if (media.get("checkedAt") != pin.get("checkedAt") or
                    media.get("fetchedAt") != pin.get("fetchedAt")):
                break  # a successful check/fetch, even if the content SHA is equal
            if media.get("state") == "unreachableUsingCopy":
                reason = media.get("category")
                if reason in ("unreachable", "timeout"):
                    record.update(failedWithSameSha=True, reasonCode=reason)
                    return media
                break
            if media.get("state") not in ("saved", "fetching"):
                break
            # media_state() prioritizes an existing saved copy over in-flight
            # work. Unchanged `saved` is pending, not proof of refresh success;
            # wait for its failure category or changed success timestamps.
        sleep(.1)
    raise Failure("the block didn't stop the engine's own fetch with the saved SHA held; setup failure, not a product failure")


def settings(port):
    result = show_kit.settings(port)
    result["channels"] = result["channels"][:1]
    result["channels"][0]["ndi"]["sourceName"] = SOURCE_NAME
    return result


def channel(health):
    rows = health.get("channels", [])
    if len(rows) != 1 or rows[0].get("id") != "1":
        raise Failure("D-064 requires its own single-channel engine")
    return rows[0]


def get_media(api, url):
    rows = api.call("GET", "/api/v1/rundown/media")["media"]
    for row in rows:
        if row.get("url") == url:
            return media_snapshot(row)
    return None


def discover(data, app):
    # Same lock/token/engine identity checks as show-kit; only channel count differs.
    end = time.monotonic() + 60
    while time.monotonic() < end:
        if app.poll() is not None:
            raise Failure("owned app exited before the engine was ready")
        try:
            match = re.fullmatch(r"pid ([1-9][0-9]*) port ([1-9][0-9]*)\s*",
                                 (data / "engine.holder").read_text())
            token = (data / "engine.token").read_text().strip()
            if match and (data / "engine.lock").exists() and re.fullmatch(r"[A-Za-z0-9._-]{8,256}", token):
                api = driver.Api(int(match[2]), token)
                health = api.call("GET", "/api/v1/health")
                ch = channel(health)
                if health["engine"]["pid"] == int(match[1]) and ch.get("recovery", {}).get("pages"):
                    return api, int(match[1])
        except (OSError, ValueError, driver.Failure, Failure):
            pass
        time.sleep(.1)
    raise Failure("owned single-channel engine was not ready within 60 s")


def setup_item(api, raw, url):
    # Import only the existing sponsor fixture; never load/play it before the first CUE.
    from show_fixtures import package_hash
    directory = ROOT / "fixtures/basketball-ograf-package/bball-sponsor-bug"
    archive = raw / "graphic.zip"
    driver.package_zip(directory, archive)
    api.call("POST", "/api/v1/library/import", upload=archive)
    entries = []
    for entry in api.call("GET", "/api/v1/library")["graphics"]:
        manifest = api.call("GET", "/api/v1/library/" + entry["id"])["manifest"]
        if manifest["id"] == "bball-sponsor-bug":
            entries.append(entry)
    if len(entries) != 1 or entries[0]["current"] != package_hash(directory):
        raise Failure("sponsor fixture import/hash verification failed")
    api.call("POST", "/api/v1/shows", {"name": "D064 Web Image"})
    item = {"name": "Pinned logo", "graphic": {"id": entries[0]["id"], "versionHash": entries[0]["current"]},
            "data": {"logo": url, "sponsorName": "", "label": "", "panel": "light"},
            "target": {"channelId": "1", "layer": 2}, "liveUpdate": True,
            "mappings": [], "pinnedActions": []}
    api.call("POST", "/api/v1/rundown/edits", {"op": "add", "items": [item],
             "position": {"groupId": None, "after": None}, "rule": "highestPlusOne"})
    items = api.call("GET", "/api/v1/rundown")["items"]
    if len(items) != 1:
        raise Failure("expected one fresh logo item")
    return items[0]["takeId"]


class Observation:
    """Health/media telemetry runs through the unplug prompt, TAKE, and recovery."""
    def __init__(self, api, url):
        self.api, self.url = api, url
        self.rows, self.errors = [], []
        self.lock = threading.Lock()
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.run, daemon=True)

    def run(self):
        while not self.done.is_set():
            try:
                health = self.api.call("GET", "/api/v1/health")
                media = get_media(self.api, self.url)
                ch = channel(health)
                row = {"mono": time.monotonic(), "utcMs": int(time.time() * 1000),
                       "media": media, "renderer": ch.get("renderer", {}),
                       "recovery": ch.get("recovery", {}), "supervisor": ch.get("supervisor", {}),
                       "events": health.get("events", [])}
                with self.lock:
                    self.rows.append(row)
            except Exception:
                with self.lock:
                    self.errors.append(time.monotonic())
            self.done.wait(SAMPLE_SECONDS)

    def start(self):
        self.thread.start()

    def stop(self):
        self.done.set()
        self.thread.join(timeout=8)
        if self.thread.is_alive():
            raise Failure("telemetry sampler did not stop")

    def since(self, start, end=None):
        with self.lock:
            return [r for r in self.rows if r["mono"] >= start and (end is None or r["mono"] <= end)]

    def checks(self, original, start):
        rows = self.since(start)
        result = copy_checks(original, [r["media"] for r in rows])
        with self.lock:
            gaps = sum(t >= start for t in self.errors)
        result.update(samples=len(rows), telemetryErrors=gaps)
        result["noFetch"] = result["noFetch"] and gaps == 0
        return result


class Pictures:
    """Fresh credit-based program JPEGs over loopback. Bounded memory, no frame dump."""
    def __init__(self, api):
        self.api = api
        self.frames = collections.deque(maxlen=128)
        self.lock = threading.Lock()
        self.done = threading.Event()
        self.ready = threading.Event()
        self.error = False
        self.thread = threading.Thread(target=self.run, daemon=True)

    def run(self):
        ws = None
        try:
            ws = probe.WebSocket(self.api.port, "/ws/monitor/1/program", self.api.token)
            skip = True
            while not self.done.is_set():
                kind, data = ws.receive(time.monotonic() + 5)
                if kind != 2:
                    continue
                if not data.startswith(b"\xff\xd8"):
                    raise Failure("monitor did not return a JPEG")
                if skip:
                    skip = False  # initial relay cache predates this observation
                else:
                    with self.lock:
                        self.frames.append((time.monotonic(), data))
                    self.ready.set()
                ws.send("next")
        except Exception:
            if not self.done.is_set():
                self.error = True
        finally:
            if ws:
                ws.close()

    def start(self):
        self.thread.start()
        if not self.ready.wait(8):
            raise Failure("loopback monitor did not deliver a fresh baseline")

    def stop(self):
        self.done.set()
        self.thread.join(timeout=6)
        if self.thread.is_alive():
            raise Failure("monitor sampler did not stop")

    def latest(self):
        with self.lock:
            if not self.frames:
                raise Failure("no monitor picture")
            return self.frames[-1]

    def after(self, start):
        with self.lock:
            return [f for f in self.frames if f[0] >= start]


def decode_picture(frame, raw):
    path = raw / "sample.jpg"
    path.write_bytes(frame[1])
    return probe.decode(path)


def wait_picture(pictures, start, baseline, raw, deadline):
    seen, received = start, []
    while time.monotonic() < deadline:
        if pictures.error:
            raise Failure("loopback monitor sampler failed")
        for frame in pictures.after(seen):
            if frame[0] <= seen:
                continue
            seen = frame[0]
            received.append(frame[0])
            image = decode_picture(frame, raw)
            if logo_painted(image, baseline, LOGO_RECT):
                return frame, image, received
        time.sleep(.02)
    raise Failure("logo region was not painted before the monitor deadline")


def ndi_info(status):
    watch = driver.read_ndi_watch(status)
    gaps = driver.ndi_watch_gaps(watch, [SOURCE_NAME])
    frames = None
    if watch:
        source = next((s for s in watch.get("sources", []) if s.get("name") == SOURCE_NAME), {})
        frames = source.get("frames")
    return {"receiving": bool(watch) and not gaps, "frames": frames,
            "gaps": list(gaps.values()), "informational": True}


def diagnostic_events(rows, cue_mono, cue_utc):
    events, records = {}, {}
    for row in rows:
        for event in row["events"]:
            if event.get("atUtcMs", 0) >= cue_utc:
                key = (event.get("atUtcMs"), event.get("text"))
                events[key] = dict(event, sinceCueMs=event["atUtcMs"] - cue_utc)
        for record in row["supervisor"].get("records", []):
            detected = record.get("detectedUtcMs")
            if not isinstance(detected, (int, float)) or detected < cue_utc:
                continue
            key = json.dumps(record, sort_keys=True)
            records.setdefault(key, dict(record, detectedSinceCueMs=detected - cue_utc,
                                         observedSinceCueMs=round((row["mono"] - cue_mono) * 1000, 3)))
    all_events = list(events.values())
    all_records = list(records.values())
    special = [x for x in all_events + all_records if re.search(r"K2g|PaintStall|K3", json.dumps(x), re.I)]
    return {"events": all_events, "records": all_records, "k2gPaintStallK3": special}


def log_diagnostics(data):
    # Byte-offset window from immediately before CUE to TAKE+5s. Output's plain
    # stderr has no wall timestamp: preserve window boundaries, never invent times.
    text = re.sub(r"\x1b\[[0-9;]*m", "", data.decode("utf-8", errors="replace"))
    lines = text.splitlines()
    return {"window": "kept log bytes between CUE request and TAKE+5s (plain stderr has no timestamps)",
            "latePaintLines": [s for s in lines if re.search(r"late paint", s, re.I)],
            "k2gPaintStallK3Lines": [s for s in lines if re.search(r"K2g|PaintStall|K3", s, re.I)]}


def recover_copy(api, pictures, observation, pin, offline_start, post_take, raw, out,
                 result, measured, fault):
    """Inject one fault, requiring a new matching Health failure before recovery."""
    is_k3 = fault == "K3"
    section = "recovery" + fault
    # Re-read after K3: the K1 baseline must belong to the renderer now on air.
    before = channel(api.call("GET", "/api/v1/health"))
    old_pid, old_restarts = before["renderer"]["pid"], before["recovery"]["restarts"]
    checks = {"cropMatch": False, "sameSha": False, "noFetch": False,
              "k3Detected" if is_k3 else "healthyNewPid": False}
    if is_k3:
        checks["healthy"] = False
    measured[section] = checks
    started, injected_utc = time.monotonic(), int(time.time() * 1000)
    row = {"row": fault + " holds copy", "injection": "hang 3000 ms, K3" if is_k3 else "kill-renderer (K1 process exit)",
           "injectedAtUtcMs": injected_utc, "oldPid": old_pid, "oldRestarts": old_restarts,
           "failureKindField": "supervisor.records[].kind at recovery.lastFailover.atUtcMs == detectedUtcMs",
           "checks": checks}
    result[section] = row
    payload = ({"op": "hang", "channel": "1", "ms": 3000} if is_k3
               else {"op": "kill-renderer", "channel": "1"})
    api.call("POST", "/api/v1/internal/ctl", payload)
    healthy = None
    while time.monotonic() < started + 45:
        ch = channel(api.call("GET", "/api/v1/health"))
        recovery = ch["recovery"]
        kind = failover_kind(ch, injected_utc)
        beating = any(p.get("page") == "program-active" and
                      isinstance(p.get("sinceLastMs"), (int, float)) and
                      0 <= p["sinceLastMs"] < 500 for p in recovery.get("pages", []))
        page_healthy = (ch["renderer"].get("pid") is not None and ch["renderer"].get("state") == "ok"
                        and recovery.get("restoring") is False and recovery.get("cantDraw") is False and beating)
        row.update(observedFailureKind=kind, newPid=ch["renderer"].get("pid"),
                   newRestarts=recovery.get("restarts"), lastFailover=recovery.get("lastFailover"),
                   lastRecovered=recovery.get("lastRecovered"), recoveryPath=(recovery.get("lastFailover") or {}).get("kind"))
        if is_k3:
            checks.update(k3Detected=k3_detected(ch, injected_utc), healthy=page_healthy)
            ready = checks["k3Detected"] and page_healthy
        else:
            ready = (kind == "K1" and page_healthy and ch["renderer"]["pid"] != old_pid
                     and recovery.get("restarts", 0) > old_restarts and bool(recovery.get("lastRecovered")))
            checks["healthyNewPid"] = bool(ready)
        if ready:
            healthy = ch
            break
        time.sleep(SAMPLE_SECONDS)
    checks.update(observation.checks(pin, offline_start))
    if healthy is None:
        reason = ("no K3-class failover recorded by Health after the hang injection" if is_k3 and not checks["k3Detected"]
                  else "owned renderer did not recover to healthy " + fault + " state within 45 s")
        row["failure"] = reason
        raise Failure(reason)
    healthy_at = time.monotonic()
    row["injectionToHealthyMs"] = round((healthy_at - started) * 1000, 3)
    row["healthyState"] = {"rendererState": healthy["renderer"]["state"],
                           "restoring": healthy["recovery"]["restoring"],
                           "cantDraw": healthy["recovery"]["cantDraw"],
                           "programActiveSinceLastMs": [p["sinceLastMs"] for p in healthy["recovery"]["pages"]
                                                        if p.get("page") == "program-active"]}
    row["failureRecord"] = next(r for r in reversed(healthy["supervisor"]["records"])
                                if r.get("detectedUtcMs") == row["lastFailover"]["atUtcMs"])
    # A new post-healthy monitor picture, not the held frame received during the fault.
    time.sleep(.7)
    recovered_frame = pictures.latest()
    if recovered_frame[0] <= healthy_at:
        raise Failure("no fresh post-recovery monitor picture")
    recovered = decode_picture(recovered_frame, raw)
    match = crop_compare(post_take, recovered, LOGO_RECT)
    (out / (section + ".jpg")).write_bytes(recovered_frame[1])
    checks.update(observation.checks(pin, offline_start), cropMatch=match["ok"])
    row.update(crop=match, monitorSinceHealthyMs=round((recovered_frame[0] - healthy_at) * 1000, 3))


def run_row(api, app, raw, out, url, host, dry_run, result, measured, pf=None):
    take_id = setup_item(api, raw, url)
    result["setup"].update(takeId=take_id, channel="1", sourceName=SOURCE_NAME,
                           preview="D-056 default; no preview subscriber")
    measured["setup"] = True
    result["pin"] = {"statusChanges": []}
    pin_started = time.monotonic()
    previous = None
    while time.monotonic() - pin_started <= 60:
        pin = get_media(api, url)
        state = pin.get("state") if pin else None
        if state != previous:
            result["pin"]["statusChanges"].append({"state": state, "sinceSetMs": round((time.monotonic() - pin_started) * 1000, 3)})
            previous = state
        if pin and pin["state"] == "saved" and pin["sha256"] and pin["bytes"] > 0:
            break
        time.sleep(SAMPLE_SECONDS)
    else:
        raise Failure("no verified saved copy within 60 s")
    result["pin"].update(copy=pin, observedSavedAfterSetMs=round((time.monotonic() - pin_started) * 1000, 3))
    measured["pin"] = True
    port = urllib.parse.urlsplit(url).port or 443
    addresses = prepare_pf_check(host, port, result, api) if pf else prepare_offline_check(host, port, result)
    print("Pinned logo saved; offline detector checked online; opening the first CUE.", flush=True)
    if not dry_run:
        driver.check_ndi(api, require=True, bin_dir=ROOT / "bin", wait=20)
    elif api.call("GET", "/api/v1/health")["ndi"]["runtime"]["state"] == "ok":
        driver.start_ndi_watch([SOURCE_NAME], raw / "ndi-watch.json", ROOT / "bin")
    status = driver.NDI_WATCH[1] if driver.NDI_WATCH else raw / "ndi-watch.json"
    pictures, observation = Pictures(api), Observation(api, url)
    try:
        pictures.start()
        baseline_frame = pictures.latest()
        baseline = decode_picture(baseline_frame, raw)
        (out / "baseline.jpg").write_bytes(baseline_frame[1])
        observation.start()
        log_start = (raw / "app.log").stat().st_size
        cue_mono, cue_utc = time.monotonic(), int(time.time() * 1000)
        driver.execute_api(api, ("cue", take_id))
        measured["cue"] = True
        result["cue"] = {"atUtcMs": cue_utc, "firstGraphicLoad": True,
                         "requestMs": round((time.monotonic() - cue_mono) * 1000, 3)}
        offline_start = time.monotonic()  # conservative: cover the whole unplug prompt too
        # Set the booleans before prompting: a failed/interrupted attempt must still
        # request replug and preserve its accumulated diagnostic polls in main's writer.
        measured["offlineConfirmed"] = result["offlineConfirmed"] = False
        if pf:
            pf.load(addresses)
            confirm_pf_offline(pf, lambda: pf_poll(pf, api, addresses,
                result["offlineCheck"]["baseline"]["ndiRuntimeState"]), result["offlineCheck"])
            refresh = result["offlineCheck"]["tries"][-1]["polls"][-1]["refresh"]
            if dry_run:
                # The fake proves its fixture behavior, not an actual network block.
                fake = json.loads(pf.root(["--d064-simulated-refresh"]).stdout)
                refresh.update(checked=True, simulated=True, failedWithSameSha=fake.get("failedWithSameSha") is True,
                               reasonCode="unreachable" if fake.get("reasonCode") == "unreachable" else None)
                if not refresh["failedWithSameSha"] or refresh["reasonCode"] is None:
                    raise Failure("Fake firewall refresh rehearsal failed")
            else:
                pin = confirm_pf_refresh(api, url, pin, refresh)
            # Refresh is deliberate: start no-fetch measurement AFTER it finishes,
            # anchored to the exact kept SHA/state/check timestamps it returned.
            result["offlineCheck"]["postRefreshCopy"] = pin
            offline_start = time.monotonic()
            result["offlineCheck"]["accepted"] = not dry_run
            measured["offlineConfirmed"] = "skipped (dry run)" if dry_run else True
        else:
            measured["offlineConfirmed"] = confirm_offline(
                dry_run, input, lambda: network_poll(host, port, addresses), result["offlineCheck"], host)
        result["offlineConfirmed"] = measured["offlineConfirmed"]
        result["offlineWindow"] = ("after explicit blocked refresh through post-recovery capture" if pf else
                                   "conservative: unplug prompt start through post-recovery capture")
        # Observe at least one media sample at the beginning of the offline window.
        time.sleep(.2)
        ndi_before = ndi_info(status)
        take = time.monotonic()
        driver.execute_api(api, ("take", take_id))
        reply_ms = (time.monotonic() - take) * 1000
        frame, image, sampling = wait_picture(pictures, take, baseline, raw, take + 15)
        (out / "first-painted.jpg").write_bytes(frame[1])
        # A settled post-TAKE reference, not the first partly-faded logo.
        time.sleep(1.2)
        settled = pictures.latest()
        post_take = decode_picture(settled, raw)
        if not logo_painted(post_take, baseline, LOGO_RECT):
            raise Failure("post-TAKE logo region did not remain painted")
        (out / "post-take.jpg").write_bytes(settled[1])
        while time.monotonic() < take + 5:
            time.sleep(.05)
        take_end = time.monotonic()
        take_checks = observation.checks(pin, offline_start)
        measured["take"] = dict(take_checks, painted=True)
        all_frames = pictures.after(take)
        intervals = [(b[0] - a[0]) * 1000 for a, b in zip(all_frames, all_frames[1:])]
        elapsed_ms = (frame[0] - take) * 1000
        diag = diagnostic_events(observation.since(cue_mono, take_end), cue_mono, cue_utc)
        diag["keptLog"] = log_diagnostics((raw / "app.log").read_bytes()[log_start:])
        result["firstLoad"] = {"takeRequestToFirstPaintedMonitorMs": round(elapsed_ms, 3),
                               "takeRequestReplyMs": round(reply_ms, 3),
                               "cueToTakeMs": round((take - cue_mono) * 1000, 3),
                               "monitorTargetIntervalMs": MONITOR_INTERVAL_MS,
                               "monitorObservedIntervalsMs": [round(x, 3) for x in intervals],
                               "monitorTiming": "JPEG receipt time over loopback, not exposure time; includes relay/transport",
                               "healthMediaTargetIntervalMs": SAMPLE_SECONDS * 1000,
                               "d057Reference": D057_REFERENCE,
                               "comparison": "TAKE to painted monitor %.1f ms; D-057 K2g about 500 ms after first CUE, stall about 350 ms. Different endpoints; informational, not a speedup claim." % elapsed_ms,
                               "diagnostics": diag, "checks": measured["take"],
                               "logoRect": list(LOGO_RECT)}
        result["ndi"] = {"beforeTake": ndi_before, "afterTake": ndi_info(status)}
        print("TAKE measured; keeping only the logo host blocked for renderer recovery." if pf else
              "TAKE measured; keeping the network offline for renderer recovery.", flush=True)
        for fault in ("K3", "K1"):
            recover_copy(api, pictures, observation, pin, offline_start, post_take, raw, out,
                         result, measured, fault)
            result["ndi"]["afterRecovery" + fault] = ndi_info(status)
        result["ndi"]["keptFramesInOfflineWindow"] = all(
            result["ndi"][label]["receiving"] for label in ("beforeTake", "afterTake", "afterRecoveryK3", "afterRecoveryK1"))
        result["ndi"]["limitation"] = "four receiver checkpoints, not a zero-gap continuity oracle"
        result["offlineMediaSamples"] = [{"sinceOfflineMs": round((r["mono"] - offline_start) * 1000, 3),
                                           "media": r["media"]} for r in observation.since(offline_start)]
    finally:
        if pf:
            # Undo first, even if stopping a sampler failed or the Terminal died.
            pf.cleanup()
            measured["replug"] = measured.get("pfCleanup") is True
            result["replug"] = "logo block removed automatically"
        try:
            pictures.stop()
        finally:
            if observation.thread.ident is not None:
                observation.stop()
        if measured.get("offlineConfirmed") is not None:
            if not pf:
                if not dry_run:
                    input("Plug the network back in (and Wi-Fi on). Press Return.")
                measured["replug"] = True
                result["replug"] = "auto-answered (dry run)" if dry_run else "operator acknowledged"
            result["replugCheck"] = network_poll(host, port, addresses)  # informational only


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", help="real app/engine/pin/TAKE/recovery; fake firewall only, never overall PASS")
    parser.add_argument("--offline-mode", choices=("pf", "cable"), default="pf")
    parser.add_argument("--pf-test-tools", type=Path, help="non-root dry-run fake sudo/pfctl directory only")
    parser.add_argument("--pf-test-watchdog-seconds", type=int, default=600, help=argparse.SUPPRESS)
    parser.add_argument("--check-paths", type=Path)
    parser.add_argument("--network-snapshot", nargs="?", const=DEFAULT_URL, metavar="URL",
                        help="read-only network signals and operator diagnosis; no app or prompts")
    args = parser.parse_args()
    if args.network_snapshot is not None:
        parsed = urllib.parse.urlsplit(args.network_snapshot)
        if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password:
            raise Failure("network snapshot needs an HTTPS URL without credentials")
        host, port = parsed.hostname, parsed.port or 443
        addresses, _ = resolve_addresses(host, port)
        poll = network_poll(host, port, addresses)
        poll["operatorLines"] = operator_lines(poll, host)
        # Same privacy scan as kept evidence; never emit raw command output/addresses.
        text = json.dumps(poll, indent=2)
        if scanner.findings(text.encode(), []):
            raise Failure("network snapshot could not be redacted")
        print(text)
        return 0
    if args.check_paths:
        check_paths(args.check_paths)
        return 0
    if (args.pf_test_tools is not None or args.pf_test_watchdog_seconds != 600) and not args.dry_run:
        raise Failure("Firewall test overrides need --dry-run")
    if args.pf_test_watchdog_seconds < 1 or args.pf_test_watchdog_seconds > 600:
        raise Failure("Firewall undo timer must be between 1 and 600 seconds")
    check_paths(ROOT)
    url = os.environ.get("D064_URL", DEFAULT_URL)
    host, _ = validate_url(url)
    common = load("d064_s1_common", "s1_common.py")
    common.refuse_foreign_processes()
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    out = ROOT / "results" / ("host-" + stamp + "-d064-webimage")
    out.mkdir(parents=True, exist_ok=False)
    # Keep the profile near the short extracted kit root, not the long inherited TMPDIR:
    # macOS IPC socket names have a 103-byte limit. Not copied into results.
    raw = Path(tempfile.mkdtemp(prefix=".d64-", dir=ROOT))
    raw.chmod(0o700)
    data = raw / "data"
    data.mkdir(mode=0o700)
    deny = [socket.gethostname().encode(), str(Path.home()).encode(), str(raw).encode(), url.encode()]
    if urllib.parse.urlsplit(url).query:
        deny.append(urllib.parse.urlsplit(url).query.encode())
    measured = {}
    result = {"schemaVersion": 1, "dryRun": args.dry_run, "urlHost": host, "offlineMode": args.offline_mode,
              "setup": {"kit": (ROOT / "VERSION").read_text().strip(), "coLoad": common.co_load()},
              "offlineConfirmed": None, "limitations": ["NDI/physical unplug/mini timing unproven in dry run",
                  "CUE is first graphic load; TAKE is first play, not an uncued load"]}
    app, api, engine_pid, pf = None, None, None, None
    print("D-064 results: " + str(out), flush=True)
    try:
        with contextlib.ExitStack() as scope:
            if args.offline_mode == "pf":
                pf = PfBlock(stamp, result, measured, dry_run=args.dry_run, tools=args.pf_test_tools,
                             watchdog_seconds=args.pf_test_watchdog_seconds)
                scope.enter_context(pf_guard(pf))
                pf.authorize()
            with socket.socket() as sock:
                sock.bind(("localhost", 0))
                port = sock.getsockname()[1]
            (data / "settings.json").write_text(json.dumps(settings(port)))
            env = {k: v for k, v in os.environ.items() if not k.startswith("NOPLAYOUT_")}
            env.update(NOPLAYOUT_DATA_DIR=str(data), NOPLAYOUT_ENGINE=str(ROOT / "bin/noplayout-engine"),
                       NOPLAYOUT_BIN=str(ROOT / "bin"), NOPLAYOUT_HOST_DIR=str(ROOT / "bin/host"),
                       TMPDIR=str(raw))
            # Ensure the kept owned log includes informational recovery/fetch events.
            env.pop("RUST_LOG", None)
            with (raw / "app.log").open("w") as log:
                app = show_kit.launch_app([str(ROOT / "bin/noPlayout.app/Contents/MacOS/noplayout-app")], env, log)
                api, engine_pid = discover(data, app)
                deny.append(api.token.encode())
                driver.RESULTS = raw
                run_row(api, app, raw, out, url, host, args.dry_run, result, measured, pf=pf)
                measured["execution"] = True
    except (Exception, KeyboardInterrupt) as error:
        measured["execution"] = False
        result["failure"] = str(error) if isinstance(error, Failure) else "row interrupted or could not complete (" + type(error).__name__ + ")"
    finally:
        if pf:
            pf.cleanup()
        driver.stop_ndi_watch()
        try:
            if app:
                show_kit.stop(app, api, engine_pid)
            measured["cleanup"] = True
        except Exception:
            measured["cleanup"] = False
        show_kit.add_private_key(raw, deny)
        try:
            # Reuse show-kit redaction/log retention before stricter URL removal.
            if show_kit.keep_logs_default():
                show_kit.copy_logs(raw, out, LogRedactor, deny)
            result["setup"]["coLoadAtEnd"] = common.co_load()
            result["checks"] = measured
            result["verdict"] = verdicts(measured, args.dry_run)
            write_result(out / "d064.json", result, deny)
            measured["evidenceScan"] = not any(scanner.findings(scanner.read(f)[0], deny)
                                                 for f in scanner.walk([str(out)]))
            result["verdict"] = verdicts(measured, args.dry_run)
            write_result(out / "d064.json", result, deny)
        finally:
            show_kit.cleanup_profile(raw)
    verdict = result["verdict"]["overall"]
    print(verdict + ": D-064 web image row. Keep the results folder; review pictures before sharing.", flush=True)
    return 0 if verdict in ("PASS", "DRY_RUN_NOT_ACCEPTANCE") else 1


def check_paths(root):
    for name in ("RUN-D064-WEBIMAGE.command", "D064.md", "VERSION", "scripts/lib/d064-kit.py",
                 "scripts/lib/show-kit.py", "scripts/lib/show-driver.py", "scripts/lib/s1_common.py",
                 "scripts/lib/show_fixtures.py", "scripts/lib/show_keys.py", "scripts/lib/show_calibration.py",
                 "scripts/lib/monitor-probe.py", "scripts/evidence-scan.py",
                 "fixtures/test-shows/basketball.show.json", "fixtures/test-shows/basketball-regions.json",
                 "fixtures/basketball-ograf-package/bball-sponsor-bug", "bin/noplayout-engine",
                 "bin/noplayout-output", "bin/noplayout-oracle", "bin/host/ograf-host.js",
                 "bin/noplayout-renderer.app/Contents/MacOS/noplayout-renderer",
                 "bin/noPlayout.app/Contents/MacOS/noplayout-app"):
        path = root / name
        if not path.exists() or not path.resolve().is_relative_to(root.resolve()):
            raise Failure("D-064 kit path missing or escaping kit: " + name)
    print("D-064 kit dependencies present", flush=True)


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--resolve-addresses":
        print(json.dumps(resolve_child(sys.argv[2], int(sys.argv[3]))))
        sys.exit(0)
    if len(sys.argv) == 2 and sys.argv[1] == "--cached-tcp-probe":
        print(json.dumps(tcp_probe_child(json.load(sys.stdin))))
        sys.exit(0)
    handlers = {sig: signal.signal(sig, show_kit.interrupt_signal) for sig in (signal.SIGHUP, signal.SIGTERM)}
    try:
        sys.exit(main())
    except (Exception, KeyboardInterrupt) as error:
        print("FAIL: " + (str(error) if isinstance(error, Failure) else "D-064 kit could not complete"), flush=True)
        sys.exit(1)
    finally:
        for sig, handler in handlers.items():
            signal.signal(sig, handler)
        if not any(arg.split("=", 1)[0] == "--network-snapshot" for arg in sys.argv[1:]):
            print("DONE", flush=True)
