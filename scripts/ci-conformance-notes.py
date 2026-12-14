#!/usr/bin/env python3
"""Job-summary notes for the macOS conformance FAILs (ADR 0180, D-065).

The hosted macOS runners cannot render CEF in real time (D-027, ADR 0071): their renderers
manage about 7-9 paints and 17-25 begin-frames a second against the channel's 59.94, and their
timers wake 100 ms or more late, so K2g recoveries there are correct detections. This script
puts that measurement next to each FAIL, so nobody has to re-diagnose it per PR.

For every FAIL row in `<dir>/report.json` it reads the renderer's own 1 Hz stats
(`NOPLAYOUT_RENDERER_STATS=1`, which CI sets) out of the kept engine logs in `<dir>/logs/`,
for the seconds wholly inside the row's `windowUtcMs`, and prints one Markdown line with:

  * the frame clock: begin-frames issued per second by the active renderer, against the
    channel's rate (the engine log's `channel format ... rate="N/D"` line);
  * paints per second of the active renderer;
  * the renderer's timer lateness: seconds whose `late max` was LATE_MS or more, and the median;
  * host stalls the harness's own witness saw in the window (`logs/host-stalls.log`).

The verdict is the frame clock alone: below REALTIME_FRACTION of the channel rate (median over
the case) the renderer was "under real-time rate in this case" and K2g is expected on this
runner; otherwise it "kept real time" and the FAIL is not explained by runner starvation. The
paint rate is reported but not judged: a page with nothing moving paints about 10 times a second
(the paint probe) on healthy hardware too.

A FAIL stays a FAIL: this only annotates the job summary. No row, tolerance, K2g budget or clock
window changes (D-065).

Usage: scripts/ci-conformance-notes.py <conformance dir> [--lane NAME] [--title TEXT]
Prints Markdown on stdout; exits 0 whatever it finds (it never gates).
"""
import argparse
import json
import os
import re
import statistics
import sys

# Frame clock below this fraction of the channel rate (median over the case): under real time.
REALTIME_FRACTION = 0.9
# A renderer second whose `late max` is at least this many ms counts as a late second.
LATE_MS = 50
# Fewest paired renderer seconds in a window for a verdict.
MIN_SECONDS = 2
# Two consecutive stats lines of one renderer form a rate sample when this far apart (s).
PAIR_MIN_S = 0.5
PAIR_MAX_S = 5.0
# Longest failure text quoted under a row.
QUOTE_MAX = 200

ANSI = re.compile(r"\x1b\[[0-9;]*m")
STATS = re.compile(
    r"noplayout-renderer: stats: paints (\d+), .*?begin-frames issued (\d+) "
    r"\(late max (\d+) us this second\b.*@(\d{13})\s*$"
)
TRIG = re.compile(r"noplayout-renderer: pump triggers \((\w+) (active|standby)\)")
FORMAT = re.compile(r'channel format channel=(\S+) .*?rate="(\d+)/(\d+)"')
# A new renderer process: the engine's launch line (one tracing event, so a whole line), or the
# renderer's own startup line. The startup line is several write(2)s, so in a shared log another
# process's line can land inside it; only its prefix is matched.
LAUNCH = re.compile(r'noplayout_core::children: launched kind="renderer"')
STARTUP = re.compile(r"noplayout-renderer: channel ")


def read_log(path):
    """Active-renderer seconds in one engine log: a list of dicts with `t` (UTC ms, the line's
    stamp, the end of the second it reports), `from` (UTC ms, when that second began: the same
    renderer's previous line, or `t` - 1 s for a renderer's first line), `paints` and `bf` (per
    second, None for a renderer's first line or a gap/restart), `late_ms` and `nominal` (the
    channel rate in effect, None when the log has none).

    A rate is only ever taken between two lines of one renderer process. The stats lines carry
    no process identity and a replacement's counters can catch up with the dead process's, so
    counters alone cannot tell; every renderer launch in the log ends every slot's history (a
    live renderer on another slot loses one rate sample, never gains a wrong one)."""
    out = []
    prev = {}  # slot -> (paints, issued, t, role)
    nominal = None
    pending = None
    with open(path, errors="replace") as f:
        for raw in f:
            line = ANSI.sub("", raw)
            if LAUNCH.search(line) or STARTUP.search(line):
                prev.clear()
                pending = None
                continue
            m = FORMAT.search(line)
            if m:
                # Channel 1 is the program channel; take another only while channel 1 is unknown.
                if m.group(1) == "1" or nominal is None:
                    nominal = int(m.group(2)) / int(m.group(3))
                pending = None
                continue
            m = STATS.search(line)
            if m:
                pending = tuple(int(x) for x in m.groups())
                continue
            m = TRIG.search(line)
            if not m or pending is None:
                # The renderer writes its stats and trigger lines in one write(2): anything else
                # between them means the pair is broken, so drop it.
                pending = None
                continue
            slot, role = m.groups()
            paints, issued, late_us, t = pending
            pending = None
            last = prev.get(slot)
            # A counter that went down is a new renderer on the same slot.
            if last and (paints < last[0] or issued < last[1] or t <= last[2]):
                last = None
            prev[slot] = (paints, issued, t, role)
            if role != "active":
                continue
            s = {
                "t": t,
                "from": last[2] if last else t - 1000,
                "paints": None,
                "bf": None,
                "late_ms": late_us / 1000,
                "nominal": nominal,
            }
            if last and last[3] == "active":
                dt = (t - last[2]) / 1000
                if PAIR_MIN_S <= dt <= PAIR_MAX_S:
                    s["paints"] = (paints - last[0]) / dt
                    s["bf"] = (issued - last[1]) / dt
            out.append(s)
    return out


def read_stalls(path):
    """The harness's host-stall witness: (UTC ms, gap ms) per line."""
    out = []
    if not os.path.exists(path):
        return out
    with open(path, errors="replace") as f:
        for line in f:
            p = line.split()
            if len(p) >= 2 and p[0].isdigit() and p[1].isdigit():
                out.append((int(p[0]), int(p[1])))
    return out


def load(directory):
    logs = os.path.join(directory, "logs")
    seconds = []
    if os.path.isdir(logs):
        for name in sorted(os.listdir(logs)):
            if name.endswith(".log") and name != "host-stalls.log":
                seconds.extend(read_log(os.path.join(logs, name)))
    return seconds, read_stalls(os.path.join(logs, "host-stalls.log"))


def measure(seconds, stalls, window=None):
    """Summary of the active-renderer seconds (inside `window` [from, to] UTC ms if given).

    A renderer second counts for a case only when all of it lies inside the case's window
    (`from` >= the window's start and `t` <= its end): a second that straddles two cases belongs
    to neither, and no second can count for two adjacent cases. A host stall counts for the case
    in which it ended (from < t <= to)."""
    if window is not None:
        a, b = window
        seconds = [s for s in seconds if a <= s["from"] and s["t"] <= b]
        stalls = [g for t, g in stalls if a < t <= b]
    else:
        stalls = [g for _, g in stalls]
    rated = [s for s in seconds if s["bf"] is not None]
    lates = [s["late_ms"] for s in seconds]
    ratios = [s["bf"] / s["nominal"] for s in rated if s["nominal"]]
    nominals = [s["nominal"] for s in rated if s["nominal"]]
    return {
        "n": len(rated),
        "bf": statistics.median([s["bf"] for s in rated]) if rated else None,
        "paints": statistics.median([s["paints"] for s in rated]) if rated else None,
        "ratio": statistics.median(ratios) if ratios else None,
        "nominal": max(set(nominals), key=nominals.count) if nominals else None,
        "late_n": len(lates),
        "late_hits": sum(1 for x in lates if x >= LATE_MS),
        "late_median": statistics.median(lates) if lates else None,
        "stalls": len(stalls),
        "stall_max": max(stalls) if stalls else 0,
    }


def numbers(m):
    nominal = f" of the channel's {m['nominal']:.2f}" if m["nominal"] else ""
    text = (
        f"frame clock median {m['bf']:.1f}{nominal} begin-frames/s, "
        f"median {m['paints']:.1f} paints/s, "
        f"renderer timer {LATE_MS} ms or more late in {m['late_hits']} of {m['late_n']} s "
        f"(median {m['late_median']:.0f} ms)"
    )
    if m["stalls"]:
        text += f", {m['stalls']} harness host stall(s) up to {m['stall_max']} ms"
    return text


def verdict(m):
    """(kind, text) for one window's measurement."""
    if m["n"] < MIN_SECONDS:
        return "no-data", (
            f"no note: {m['n']} renderer second(s) with stats wholly inside this case's window "
            f"(at least {MIN_SECONDS} needed)"
        )
    if m["ratio"] is None:
        return "no-rate", f"no verdict, the channel rate is not in the engine log: {numbers(m)}"
    if m["ratio"] < REALTIME_FRACTION:
        return "starved", (
            f"renderer under real-time rate in this case: {numbers(m)}; "
            "K2g and recoveries are expected on this runner (D-027, ADR 0180)"
        )
    return "realtime", (
        f"renderer kept real time in this case ({numbers(m)}): "
        "not explained by runner starvation"
    )


def quote(text):
    first = (text or "").splitlines()[0] if text else ""
    first = "".join(c for c in first if c.isprintable()).replace("`", "'")
    if len(first) > QUOTE_MAX:
        first = first[: QUOTE_MAX - 1] + "…"
    return f"`{first}`" if first else "(no failure text)"


def notes(directory, lane="", title=""):
    """The Markdown block for one conformance directory."""
    head = f"### Conformance FAIL notes{', ' + lane if lane else ''}{' ' + title if title else ''}"
    path = os.path.join(directory, "report.json")
    try:
        with open(path) as f:
            report = json.load(f)
    except (OSError, ValueError) as e:
        return f"{head}\n\nNo notes: cannot read report.json ({type(e).__name__}); the harness may not have finished.\n"
    rows = [r for r in report.get("results", []) if r.get("failures")]
    if not rows:
        return f"{head}\n\nNo FAIL rows in report.json.\n"
    seconds, stalls = load(directory)
    out = [
        head,
        "",
        "Each FAIL below is still a FAIL. The note is the active renderer's own per-second "
        "stats over that case, from the kept engine logs (ADR 0180).",
        "",
    ]
    whole = measure(seconds, stalls)
    if whole["n"] >= MIN_SECONDS:
        out.append(f"Whole run: {numbers(whole)}.")
        out.append("")
    for r in rows:
        name = str(r.get("name", "?")).replace("`", "'")
        w = r.get("windowUtcMs")
        if (
            isinstance(w, list)
            and len(w) == 2
            and all(isinstance(x, (int, float)) for x in w)
            and w[0] <= w[1]
        ):
            _, text = verdict(measure(seconds, stalls, (w[0], w[1])))
        else:
            text = "no note: report.json has no time window for this row"
        out.append(f"- **FAIL** `{name}`: {text}.")
        out.append(f"  - {quote(str(r['failures'][0]))}")
    return "\n".join(out) + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description="Job-summary notes for conformance FAILs (ADR 0180).")
    ap.add_argument("dir", help="the conformance output folder (target/conformance)")
    ap.add_argument("--lane", default="", help="lane name for the heading")
    ap.add_argument("--title", default="", help="extra heading text, e.g. (under the pin)")
    a = ap.parse_args(argv)
    sys.stdout.write(notes(a.dir, a.lane, a.title))
    return 0


if __name__ == "__main__":
    sys.exit(main())
