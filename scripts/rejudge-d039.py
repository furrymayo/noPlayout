#!/usr/bin/env python3
"""Re-judge kit rows under D-039/D-040 from their report.json (card t_39294c1e).

The judge (crates/noplayout-oracle/src/analyze.rs, `pair_events`) pairs each hold (Δn 0;
consecutive holds extend it) with the catch-up(s) within D039_CATCH_UP_WINDOW judged frames whose
lag comes back by m ≥ 1 periods (m ≤ slots held; a Δn ≥ 2 skip pairs only if Δn − 1 ≤ m). On the
D-038 first-air row (mode A, 60000/1001, first air, macOS arm64 judge) the skips check is
"0 unpaired skips" (D-039) and the lag band is judged with the held frames of each matched event
left out (D-040). Reports written before those rules carry every lag step (first 64; the runs
here have ≤ 20), every skip index, the whole-row and between-steps bands and the eight frames
furthest from the median lag, which is enough to:
  - apply D-039 exactly (every hold and catch-up is a lag step > P/4, so all of them are listed);
  - give a LOWER BOUND for the D-040 band: the between-steps band (segments split at every step,
    so no segment contains an event's held frames) and the largest |deviation| among the worst
    frames that are not an event's held frame (the median frame is itself a non-event frame).
The exact between-events band needs the per-frame lag (`frames.csv`, written by the kit since
this change); a bound that is already over the limit decides the row.

Usage: rejudge-d039.py <kit results json> [--md] [--all-rows]
  Rows come from `s1a` (m1-timing), `s1b` (m2-timing) or `rows` (s1b-rows) in the file.
  Only mode A 60000/1001 rows change bar; `--all-rows` prints the others too (verdict unchanged).
"""
import json
import sys

WINDOW = 4  # D039_CATCH_UP_WINDOW
CAP_PER_10_MIN = 3
SLOTS_PER_10_MIN = 35_964
RATE_OF = {"25": "25/1", "29.97": "30000/1001", "50": "50/1", "59.94": "60000/1001", "60000": "60000/1001"}


def pair_events(steps, skip_at, period_ms):
    """Mirror analyze::pair_events on the report's lag steps + skip indices.

    A skip with no lag step (a wrong-tc frame excluded from the lag, or a dn ≥ 2 whose lag did
    not move: a pacer slot skip or an NDI send-path drop) has m = 0 and is unpaired.
    """
    seq = {s["at"]: (s["dn"], s["deltaMs"]) for s in steps}
    for j in skip_at:
        seq.setdefault(j, (2, 0.0))
    events, unpaired, open_ = [], [], None  # open_: [event index, slots left, last held frame]
    for j in sorted(seq):
        dn, dlag = seq[j]
        came_back = max(0, round(-dlag / period_ms))
        if dn == 0:
            if open_ and j - open_[2] <= WINDOW:
                events[open_[0]]["held_slots"] += 1
                open_ = [open_[0], open_[1] + 1, j]
            else:
                events.append(dict(hold_at=j, held_slots=1, catch_up_at=[], matched=False))
                open_ = [len(events) - 1, 1, j]
            continue
        skipped = dn - 1 if dn >= 2 else 0
        paired = False
        if open_ and j - open_[2] <= WINDOW and 1 <= came_back <= open_[1] and skipped <= came_back:
            events[open_[0]]["catch_up_at"].append((j, dn, came_back))
            if came_back == open_[1]:
                events[open_[0]]["matched"] = True
                open_ = None
            else:
                open_[1] -= came_back
            paired = True
        if dn >= 2 and not paired:
            unpaired.append((j, dn, dlag))
        if open_ and j - open_[2] > WINDOW:
            open_ = None
    return events, unpaired


def held_frames(events):
    out = set()
    for e in events:
        if e["matched"] and e["catch_up_at"]:
            out.update(range(e["hold_at"], e["catch_up_at"][-1][0]))
    return out


def band_lower_bound(rep, events):
    """ms: max(between-steps band, largest |deviation| of a non-held frame among lagWorst)."""
    held = held_frames(events)
    worst = [abs(dev) for at, dev in rep.get("lagWorst", []) if at not in held]
    return max(rep.get("lagBandBetweenStepsMs", 0.0), max(worst, default=0.0))


def rejudge(row, rep, label):
    mode, rate = row.get("mode"), RATE_OF.get(row.get("rate"), row.get("rate"))
    num, den = (int(x) for x in rate.split("/")) if "/" in rate else (int(rate), 1)
    period_ms = den / num * 1000.0
    frames = rep.get("frames", 0)
    is_d038 = mode == "A" and rate == "60000/1001"
    steps = rep.get("lagSteps", [])
    assert rep.get("lagStepsTotal", len(steps)) == len(steps), f"{label}: lag steps truncated at 64"
    events, unpaired = pair_events(steps, rep.get("skipAt", []), period_ms)
    paired = rep["skips"] - len(unpaired)
    limit = rep["lagBandLimitMs"]
    lo = band_lower_bound(rep, events)
    cap = CAP_PER_10_MIN * max(1, -(-frames // SLOTS_PER_10_MIN)) if is_d038 else 0
    # Step errors on an event's own catch-up, as the judge's stepErrorsInEvents counts them:
    # Δs = tcPeriods·P − Δlag; a step error is |Δs − Δn·P| > P/4. A Δn 2 skip that came back one
    # slot has Δs = 2P (no step error); a Δn 1 stall exit that came back m slots has Δs = (1+m)P.
    by_at = {s["at"]: s for s in steps}
    step_errors_in_events = 0
    for e in events:
        for at, dn, _m in e["catch_up_at"]:
            s = by_at.get(at)
            if s is None:
                continue
            ds = s["tcPeriods"] * period_ms - s["deltaMs"]
            if dn >= 1 and abs(ds - dn * period_ms) > period_ms / 4:
                step_errors_in_events += 1
    fails_before = list(rep.get("failures", []))
    if is_d038:
        fails = [f for f in fails_before if f not in ("repeats", "skips", "lagBand")]
        if rep["repeats"] > cap:
            fails.append("repeats")
        if unpaired:
            fails.append("skips")
        if not any(e["matched"] for e in events):
            # No matched event: no held frame is left out, so the between-events band is the
            # whole-row band, which the report carries exactly.
            lo = rep["lagBandMs"]
            if lo > limit + 0.001:
                fails.append("lagBand")
        elif lo > limit + 0.001:
            fails.append("lagBand")
        else:
            fails.append("lagBand?")  # not decidable from the report: needs frames.csv
    else:
        fails = fails_before
    if fails:
        verdict = "FAIL" if "lagBand?" not in fails or len(fails) > 1 else "undecided (needs frames.csv)"
    else:
        verdict = "PASS (partial, D-038)" if is_d038 and rep["repeats"] > 0 else "PASS"
    notes = []
    for e in events:
        c = "; ".join(f"@{a} dn {d} back {m}" for a, d, m in e["catch_up_at"]) or "none within 4"
        notes.append(f"hold @{e['hold_at']} x{e['held_slots']} → catch-up {c} → {'matched' if e['matched'] else 'UNMATCHED'}")
    for j, dn, dlag in unpaired:
        notes.append(f"unpaired skip @{j} dn {dn} Δlag {dlag:+.1f} ms" + (" (no lag step: wrong-tc frame or send-side drop)" if dlag == 0.0 else ""))
    return dict(
        label=label, variant=row.get("variant", ""), d038=is_d038, frames=frames,
        repeats=rep["repeats"], cap=cap, skips=rep["skips"], paired=paired, unpaired=len(unpaired),
        events=len(events), matched=sum(1 for e in events if e["matched"]),
        band=rep["lagBandMs"], between_steps=rep.get("lagBandBetweenStepsMs"), lo=lo, limit=limit,
        step_errors=rep.get("stepErrors"), step_errors_in_events=step_errors_in_events, tc=rep.get("timecodeErrors"),
        fails_before=fails_before, fails=fails, pass_before=rep.get("pass"), verdict=verdict, notes=notes,
    )


def load_rows(d):
    if "s1a" in d:
        return [(f"S1a {r['mode']} {r['rate']} {r['variant']}", r, r["report"]) for r in d["s1a"]]
    if "s1b" in d:
        return [(f"S1b {r.get('label', '')} {r['mode']} {r['variant']}", r, r["report"]) for r in d["s1b"]]
    if "rows" in d:
        out = []
        for name, rep in d["rows"].items():
            if "error" in rep:
                continue
            parts = name.split("-")  # s1b-1080p50-A-qos
            fmt, mode, variant = parts[1], parts[2], "-".join(parts[3:])
            out.append((name, dict(mode=mode, rate=RATE_OF[fmt[5:]], variant=variant), rep))
        return out
    raise SystemExit("no s1a / s1b / rows in the file")


def main():
    path = sys.argv[1]
    md = "--md" in sys.argv
    all_rows = "--all-rows" in sys.argv
    d = json.load(open(path))
    results = [rejudge(row, rep, label) for label, row, rep in load_rows(d)]
    if md:
        print("| row | repeats (cap) | skips: paired / unpaired | events (matched) | band whole → between events ≥, ms (limit) | stepErr (on catch-ups) | tc | failures before → after | verdict |")
        print("|---|---|---|---|---|---|---|---|---|")
    for r in results:
        if not (r["d038"] or all_rows):
            continue
        be = f"≥ {r['lo']:.2f}" if r["d038"] else "n/a (whole row)"
        before = "PASS" if r["pass_before"] else "FAIL"
        line = (
            f"| {r['label']} | {r['repeats']} ({r['cap']}) | {r['skips']}: {r['paired']} / {r['unpaired']} | {r['events']} ({r['matched']}) "
            f"| {r['band']:.1f} → {be} ({r['limit']:.2f}) | {r['step_errors']} ({r['step_errors_in_events']}) | {r['tc']} "
            f"| {', '.join(r['fails_before']) or '—'} → {', '.join(r['fails']) or '—'} | {before} → {r['verdict']} |"
        )
        print(line if md else line.replace(" | ", "  "))
        for n in r["notes"]:
            print(f"| ↳ {n} | | | | | | | | |" if md else f"    - {n}")


if __name__ == "__main__":
    main()
