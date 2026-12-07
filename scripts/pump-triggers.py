#!/usr/bin/env python3
"""Pump-hint round-up A/B (ADR 0132): CEF pump spins per trigger, and the D-038 row metrics.

For every S1b row folder (`s1b-*` with engine.log and report.json) under the results folders
given, this reads:

  * the renderer's 1 Hz `pump triggers (<slot> <role>): hint+ N/S, hint0 N/S, fallback N/S,
    probe N/S ...` line (cumulative pumps/spins of 9.9 ms or more per trigger, kits with ADR
    0132), paired with the `stats:` line written just before it in the same write(2), whose
    `pump max` gives the share of seconds holding a spin (Robin's "23 % of seconds" metric, also
    available from older logs);
  * the `pump spin (<slot>): took N us, trigger T (hint M ms, started +X us after asked+M ms),
    deferred D us by the guard` lines (the hint values and how late the spun pump started);
  * report.json: the first-air judge (pass, failures, repeats, skips, events, step errors, lag
    band, timecode, arrival gaps) and the row's variant from results.json.

The active renderer is the stream whose trigger line says `active` (one per row; the standby
renderer's lines are reported apart). Rates are per minute over the steady window: from
STEADY_S after the stream's first line to its last line (page load excluded).

Usage: scripts/pump-triggers.py <results folder>... [--json out.json] [--md out.md]
"""
import argparse
import json
import os
import re
import statistics
import sys

ANSI = re.compile(r"\x1b\[[0-9;]*m")
STATS = re.compile(r"noplayout-renderer: stats: .*?pump max (\d+) us, pumps deferred (\d+) forced (\d+), .*@(\d+)")
TRIG = re.compile(
    r"noplayout-renderer: pump triggers \((\w) (active|standby)\): hint\+ (\d+)/(\d+), hint0 (\d+)/(\d+), "
    r"fallback (\d+)/(\d+), probe (\d+)/(\d+) \(.*?\), hint round-up (on|off), spin lines suppressed (\d+) @(\d+)"
)
SPIN = re.compile(
    r"noplayout-renderer: pump spin \((\w)\): took (\d+) us, trigger (\S+?)"
    r"(?: \(hint (-?\d+) ms, started ([+-]\d+) us after asked\+\d+ ms\))?, deferred (\d+) us by the guard @(\d+)"
)
LATE_BF = re.compile(r"noplayout-renderer: late begin-frame: \+(\d+) us")
CARRIED = re.compile(r"noplayout-renderer: deferred pump carried")
TRIGGERS = ["hint+", "hint0", "fallback", "probe"]
SPIN_US = 9_900
STEADY_S = 30


def stream_summary(points):
    """points: [(utc_ms, role, counts[8], pump_max_us|None, suppressed, round_up)] of one slot."""
    if not points:
        return None
    t0 = points[0][0]
    steady = [p for p in points if p[0] - t0 >= STEADY_S * 1000] or points
    first, last = steady[0], steady[-1]
    minutes = max((last[0] - first[0]) / 60000.0, 1e-9)
    # A counter that goes down is a new renderer process on that slot: sum per segment.
    pumps = [0] * 4
    spins = [0] * 4
    seg_start = first
    prev = first
    for p in steady[1:]:
        if any(p[2][i] < prev[2][i] for i in range(8)):
            for i in range(4):
                pumps[i] += prev[2][2 * i] - seg_start[2][2 * i]
                spins[i] += prev[2][2 * i + 1] - seg_start[2][2 * i + 1]
            seg_start = p
        prev = p
    for i in range(4):
        pumps[i] += prev[2][2 * i] - seg_start[2][2 * i]
        spins[i] += prev[2][2 * i + 1] - seg_start[2][2 * i + 1]
    maxes = [p[3] for p in steady if p[3] is not None]
    by = {}
    for i, t in enumerate(TRIGGERS):
        by[t] = {
            "pumps": pumps[i],
            "spins": spins[i],
            "spinsPerMin": round(spins[i] / minutes, 2),
            "pumpsPerMin": round(pumps[i] / minutes, 1),
            "spinShare": round(spins[i] / pumps[i], 4) if pumps[i] else None,
        }
    return {
        "roles": sorted({p[1] for p in steady}),
        "roundUp": sorted({p[5] for p in points}),
        "minutes": round(minutes, 2),
        "byTrigger": by,
        "spinsPerMin": round(sum(spins) / minutes, 2),
        "pumpsPerMin": round(sum(pumps) / minutes, 1),
        "secondsWithSpin": sum(1 for m in maxes if m >= SPIN_US),
        "seconds": len(maxes),
        "secondsWithSpinShare": round(sum(1 for m in maxes if m >= SPIN_US) / len(maxes), 4) if maxes else None,
        "spinLinesSuppressed": sum(p[4] for p in steady),
    }


def spin_summary(spins):
    out = {}
    for t in TRIGGERS:
        s = [x for x in spins if x["trigger"] == t]
        if not s:
            continue
        d = {"lines": len(s), "tookMedianUs": int(statistics.median(x["took"] for x in s)),
             "tookMaxUs": max(x["took"] for x in s),
             "deferredByGuard": sum(1 for x in s if x["deferred"] > 0)}
        hs = [x for x in s if x["hint"] is not None]
        if hs:
            hist = {}
            for x in hs:
                hist[x["hint"]] = hist.get(x["hint"], 0) + 1
            d["hintMs"] = dict(sorted(hist.items()))
            offs = sorted(x["start"] for x in hs)
            d["startVsHintUs"] = {"median": offs[len(offs) // 2], "p10": offs[len(offs) // 10],
                                  "p90": offs[(len(offs) * 9) // 10], "min": offs[0], "max": offs[-1]}
        out[t] = d
    return out


def parse_engine_log(path):
    streams = {}
    spins = {}
    late_bf = []
    carried = 0
    pending_max = None
    trig_seen = False
    with open(path, errors="replace") as f:
        for raw in f:
            line = ANSI.sub("", raw)
            m = STATS.search(line)
            if m:
                pending_max = int(m.group(1))
                continue
            m = TRIG.search(line)
            if m:
                trig_seen = True
                slot, role = m.group(1), m.group(2)
                counts = [int(m.group(i)) for i in range(3, 11)]
                streams.setdefault(slot, []).append(
                    (int(m.group(13)), role, counts, pending_max, int(m.group(12)), m.group(11)))
                pending_max = None
                continue
            m = SPIN.search(line)
            if m:
                spins.setdefault(m.group(1), []).append({
                    "took": int(m.group(2)), "trigger": m.group(3),
                    "hint": int(m.group(4)) if m.group(4) is not None else None,
                    "start": int(m.group(5)) if m.group(5) is not None else None,
                    "deferred": int(m.group(6)), "utc": int(m.group(7))})
                continue
            m = LATE_BF.search(line)
            if m:
                late_bf.append(int(m.group(1)))
                continue
            if CARRIED.search(line):
                carried += 1
    return streams, spins, late_bf, carried, trig_seen


def row_variant(results, rowdir):
    name = os.path.basename(rowdir)
    for r in (results or {}).get("s1b") or []:
        v = r.get("variant")
        if v and name.startswith("s1b-") and (name.endswith("-" + v) or ("-" + v + "-") in name + "-"):
            return r
    return None


def judge(rep):
    rx = rep.get("receiver") or {}
    return {
        "pass": rep.get("pass"),
        "failures": rep.get("failures"),
        "frames": rep.get("frames"),
        "repeats": rep.get("repeats"),
        "repeatCap": rep.get("repeatCap"),
        "skips": rep.get("skips"),
        "events": rep.get("eventsTotal"),
        "stepErrors": rep.get("stepErrors"),
        "stepErrorsJudged": rep.get("stepErrorsJudged"),
        "lagBandJudgedMs": rep.get("lagBandJudgedMs"),
        "lagBandLimitMs": round(rep["lagBandLimitMs"], 3) if rep.get("lagBandLimitMs") else None,
        "timecodeErrors": rep.get("timecodeErrors"),
        "tears": rep.get("tears"),
        "keyMismatch": rep.get("keyMismatch"),
        "arrivalGaps": rx.get("arrivalGaps"),
        "maxArrivalGapMs": round(rx["maxArrivalGapMs"], 1) if rx.get("maxArrivalGapMs") is not None else None,
        "alphaRoundTripErrors": rx.get("alphaRoundTripErrors"),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("folders", nargs="+")
    ap.add_argument("--json")
    ap.add_argument("--md")
    a = ap.parse_args()
    rows = []
    for folder in a.folders:
        results = None
        rj = os.path.join(folder, "results.json")
        if os.path.exists(rj):
            try:
                with open(rj) as f:
                    results = json.load(f)
            except ValueError:
                results = None
        for name in sorted(os.listdir(folder)):
            rowdir = os.path.join(folder, name)
            log = os.path.join(rowdir, "engine.log")
            rep = os.path.join(rowdir, "report.json")
            if not (name.startswith("s1b-") and os.path.isfile(log)):
                continue
            streams, spins, late_bf, carried, trig_seen = parse_engine_log(log)
            row = {"folder": os.path.basename(os.path.normpath(folder)), "row": name,
                   "triggerLines": trig_seen}
            meta = row_variant(results, rowdir)
            if meta:
                row["variant"] = meta.get("variant")
                row["cefPumpHintRoundUp"] = meta.get("cefPumpHintRoundUp")
                row["cefPumpGuardUs"] = meta.get("cefPumpGuardUs")
                row["kit"] = meta.get("kit")
                row["session"] = meta.get("session")
            if os.path.isfile(rep):
                with open(rep) as f:
                    row["judge"] = judge(json.load(f))
            row["lateBeginFrameLines"] = len(late_bf)
            row["deferredPumpCarriedLines"] = carried
            row["renderers"] = {}
            for slot, pts in sorted(streams.items()):
                s = stream_summary(pts)
                if s:
                    s["spinLines"] = spin_summary([x for x in spins.get(slot, [])
                                                   if x["utc"] - pts[0][0] >= STEADY_S * 1000])
                    row["renderers"][slot] = s
            rows.append(row)
    out = {"spinThresholdUs": SPIN_US, "steadyAfterS": STEADY_S, "rows": rows}
    if a.json:
        with open(a.json, "w") as f:
            json.dump(out, f, indent=1)
    md = render_md(rows)
    if a.md:
        with open(a.md, "w") as f:
            f.write(md)
    sys.stdout.write(md)


def active_of(row):
    for slot, s in row["renderers"].items():
        if s["roles"] == ["active"]:
            return slot, s
    return None, None


def render_md(rows):
    L = []
    L.append("## Spins per minute by trigger (active renderer, steady window)\n")
    L.append("| row | variant | round-up | min | hint+ | hint0 | fallback | probe | all | spin share of hint+ pumps | seconds with a spin |")
    L.append("|---|---|---|---|---|---|---|---|---|---|---|")
    for r in rows:
        slot, s = active_of(r)
        if not s:
            L.append(f"| {r['row']} | {r.get('variant', '?')} | ? | | (no trigger lines) | | | | | | |")
            continue
        b = s["byTrigger"]
        hs = b["hint+"]["spinShare"]
        L.append(
            f"| {r['row']} | {r.get('variant', '?')} | {','.join(s['roundUp'])} | {s['minutes']} | "
            f"{b['hint+']['spinsPerMin']} | {b['hint0']['spinsPerMin']} | {b['fallback']['spinsPerMin']} | "
            f"{b['probe']['spinsPerMin']} | **{s['spinsPerMin']}** | "
            f"{'-' if hs is None else f'{hs * 100:.2f} %'} ({b['hint+']['spins']}/{b['hint+']['pumps']}) | "
            f"{s['secondsWithSpin']}/{s['seconds']} ({(s['secondsWithSpinShare'] or 0) * 100:.1f} %) |")
    L.append("\n## Pumps per minute by trigger (active renderer)\n")
    L.append("| row | hint+ | hint0 | fallback | probe | all |")
    L.append("|---|---|---|---|---|---|")
    for r in rows:
        slot, s = active_of(r)
        if s:
            b = s["byTrigger"]
            L.append(f"| {r['row']} | {b['hint+']['pumpsPerMin']} | {b['hint0']['pumpsPerMin']} | "
                     f"{b['fallback']['pumpsPerMin']} | {b['probe']['pumpsPerMin']} | {s['pumpsPerMin']} |")
    L.append("\n## Spun hint+ pumps: the hint and where the pump started (active renderer)\n")
    L.append("| row | spin lines | hint ms histogram | start vs asked+hint, us (p10 / median / p90) | took median / max us | deferred by the guard |")
    L.append("|---|---|---|---|---|---|")
    for r in rows:
        slot, s = active_of(r)
        if s and "hint+" in s["spinLines"]:
            d = s["spinLines"]["hint+"]
            o = d.get("startVsHintUs", {})
            L.append(f"| {r['row']} | {d['lines']} | {d.get('hintMs')} | {o.get('p10')} / {o.get('median')} / {o.get('p90')} | "
                     f"{d['tookMedianUs']} / {d['tookMaxUs']} | {d['deferredByGuard']} |")
    L.append("\n## D-038 row metrics (first-air judge)\n")
    L.append("| row | pass | failures | repeats (cap) | skips | events | step errors (judged) | lag band ms (limit) | tc errors | arrival gaps (max ms) | late begin-frame lines | deferred-pump paints |")
    L.append("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for r in rows:
        j = r.get("judge") or {}
        L.append(
            f"| {r['row']} | {j.get('pass')} | {','.join(j.get('failures') or []) or '-'} | {j.get('repeats')} ({j.get('repeatCap')}) | "
            f"{j.get('skips')} | {j.get('events')} | {j.get('stepErrors')} ({j.get('stepErrorsJudged')}) | "
            f"{j.get('lagBandJudgedMs')} ({j.get('lagBandLimitMs')}) | {j.get('timecodeErrors')} | "
            f"{j.get('arrivalGaps')} ({j.get('maxArrivalGapMs')}) | {r['lateBeginFrameLines']} | {r['deferredPumpCarriedLines']} |")
    L.append("\n## Standby renderer (for reference)\n")
    L.append("| row | spins/min | hint+ | hint0 | fallback | probe |")
    L.append("|---|---|---|---|---|---|")
    for r in rows:
        for slot, s in r["renderers"].items():
            if s["roles"] == ["standby"]:
                b = s["byTrigger"]
                L.append(f"| {r['row']} ({slot}) | {s['spinsPerMin']} | {b['hint+']['spinsPerMin']} | "
                         f"{b['hint0']['spinsPerMin']} | {b['fallback']['spinsPerMin']} | {b['probe']['spinsPerMin']} |")
    return "\n".join(L) + "\n"


if __name__ == "__main__":
    main()
