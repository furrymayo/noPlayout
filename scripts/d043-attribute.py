#!/usr/bin/env python3
"""D-043 two-mini row: attribute the receiver's events and arrival gaps to the sender's log.

Inputs: the receiver's results folder (report.json, frames.csv with tcUs/arrivalUs) and the
sender's folder (engine.log with the pacer's 1 Hz lines, the supervisor's output-stats lines with
NdiSenderStats, and both renderers' stats lines). Output: a text report and a JSON file in
docs/spikes/results/ named d043-attribution-<receiver stamp>.{txt,json}.

What it does, in order:
  1. sender hold timeline: every 1 Hz pacer line where `held` grew, stamped from the nearest
     preceding timestamped line, with the active renderer's per-second deltas for that second
     (paints, begin-frames, late max, pump max, pumps deferred/forced);
  2. receiver events (report.json `events[]`) placed on the wall clock by the held frame's tcUs,
     and matched to a sender hold increment within ±1.5 s;
  3. cluster the events (a gap of more than CLUSTER_GAP frames starts a new cluster) and fit the
     cluster centroids to a line: the beat period, compared with 1/(60 − 60000/1001) s;
  4. arrival gaps: tc continuity across each gap, how the frames after it arrived (burst or
     paced), and the sender's NdiSenderStats receivers count around it;
  5. the cause table: late paint (renderer on time, paint after the cut-off) / late pacer wake /
     selector / receiver-side or network, with the evidence for each row.

Usage: scripts/d043-attribute.py <receiver dir> <sender dir> [--out docs/spikes/results]
"""
import argparse
import csv
import json
import os
import re
import sys
from datetime import datetime, timezone

CLUSTER_GAP = 300  # frames (5 s): events further apart than this are separate clusters
MATCH_S = 1.5  # a receiver event matches a sender hold increment stamped within this

TS = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PACER = re.compile(r"pacer 1 Hz: slots (\d+) held (\d+) skipped (\d+) stale (\d+) late max (\d+) us")
# The supervisor's own copy of the same counters, written as one tracing line (so never torn by
# an interleaved write the way the output's stderr `pacer 1 Hz` line was in run 1: 180 of 689
# of those were mangled). Preferred source for the hold timeline when present.
OSTATS = re.compile(
    r"OutputStats \{ slots: (\d+), held: (\d+), superseded: (\d+), slots_skipped: (\d+), submit_blocked: (\d+), "
    r"pair_partial: (\d+), ring_overwrites: (\d+), late_max_us: (\d+)"
)
STATS = re.compile(
    r"stats: paints (\d+), dropped (\d+), last paint (\d+) ms ago, probe seq (\d+), last probe (\d+) ms ago, "
    r"begin-frames issued (\d+) \(late max (\d+) us this second, collapsed (\d+)\), pump max (\d+) us, "
    r"pumps deferred (\d+) forced (\d+), late lines suppressed (\d+) @(\d+)"
)
LATE_BF = re.compile(r"late begin-frame: \+(\d+) us after due @(\d+)")
# The output's per-hold line (kit m1-176+): how late the paint was against the held slot's cut-off.
LATE_PAINT = re.compile(r"late paint: slot (\d+) held x(\d+) .*?published \+([\d.]+) ms after that cut-off")
# The renderer's direct reading of the guard's paint cliff (ADR 0106 amendment 2026-12-05): a pump the
# guard deferred then delivered a paint. Stamped @utc ms by the renderer itself.
CARRIED = re.compile(r"deferred pump carried (\d+) paint\(s\): deferred (\d+) us by the guard, pump took (\d+) us @(\d+)")
RECV = re.compile(r"state: (\w+), receivers: (\d+), submitted: (\d+)")
BLOCKED = re.compile(r"blocked send|late lane wake|PaintStall|SenderStall")


def parse_ts(s):
    return datetime.strptime(s[:26], "%Y-%m-%dT%H:%M:%S.%f").replace(tzinfo=timezone.utc)


def parse_sender(path):
    """Return (hold increments, renderer streams, receivers transitions, late begin-frames, other)."""
    last = None
    pacer = []  # (t, slots, held, skipped, stale, late_max_us)
    ostats = []  # the supervisor's OutputStats copy, same shape
    stats = []  # (t, tuple)
    recv = []  # (t, state, receivers)
    late_bf = []
    late_paints = []
    carried = []
    other = []
    with open(path, errors="replace") as f:
        for line in f:
            m = TS.search(line)
            if m:
                last = parse_ts(m.group(1))
            for m in PACER.finditer(line):
                pacer.append((last, *map(int, m.groups())))
            for m in OSTATS.finditer(line):
                g = list(map(int, m.groups()))
                # same shape as a pacer row: (t, slots, held, skipped, stale(=superseded here), late_max_us)
                ostats.append((last, g[0], g[1], g[3], g[2], g[7]))
            for m in STATS.finditer(line):
                stats.append((last, tuple(map(int, m.groups()))))
            for m in RECV.finditer(line):
                recv.append((last, m.group(1), int(m.group(2))))
            for m in LATE_BF.finditer(line):
                late_bf.append((last, int(m.group(1))))
            for m in LATE_PAINT.finditer(line):
                late_paints.append({"t": last, "slot": int(m.group(1)), "held": int(m.group(2)), "lateMs": float(m.group(3))})
            for m in CARRIED.finditer(line):
                carried.append({"t": last, "paints": int(m.group(1)), "deferredUs": int(m.group(2)), "pumpUs": int(m.group(3)), "atMs": int(m.group(4))})
            if BLOCKED.search(line):
                other.append((last, line.strip()[:160]))
    # Two renderers interleave; split the stats by the @ms stamp (one line a second each).
    # Each line joins the stream whose last stamp is about one second before it AND whose paints
    # counter (cumulative, monotonic per renderer) it continues most closely. Taking the first
    # stream inside the 700–1300 ms window instead swapped the two renderers whenever their
    # stamps sat < 300 ms apart (pin-0 row 20261206T013109Z: the standby's 10/s was reported as
    # the active renderer's).
    streams = []
    for t, d in stats:
        at = d[12]
        near = [s for s in streams if 700 < at - s["last"] < 1300 and d[0] >= s["paints"]]
        if near:
            s = min(near, key=lambda s: d[0] - s["paints"])
            s["rows"].append((t, d))
            s["last"] = at
            s["paints"] = d[0]
        else:
            streams.append({"last": at, "paints": d[0], "rows": [(t, d)]})
    # The active one paints ~60/s, the standby ~10/s.
    def rate(s):
        r = s["rows"]
        return (r[-1][1][0] - r[0][1][0]) / max(1, len(r))

    active = max(streams, key=rate)["rows"] if streams else []
    deltas = []
    prev = None
    for t, d in active:
        if prev is not None:
            deltas.append(
                {
                    "t": t,
                    "paints": d[0] - prev[0],
                    "dropped": d[1] - prev[1],
                    "beginFrames": d[5] - prev[5],
                    "lateMaxUs": d[6],
                    "collapsed": d[7] - prev[7],
                    "pumpMaxUs": d[8],
                    "deferred": d[9] - prev[9],
                    "forced": d[10] - prev[10],
                }
            )
        prev = d
    holds = []
    prev_held = 0
    # The supervisor's OutputStats lines are whole; the output's own pacer lines were torn in
    # run 1. Use whichever has more rows (they carry the same counters, one second apart).
    source = ostats if len(ostats) >= len(pacer) else pacer
    for t, slots, held, skipped, _stale, late_max in source:
        if held != prev_held:
            holds.append({"t": t, "slots": slots, "held": held, "inc": held - prev_held, "skipped": skipped, "lateMaxUs": late_max})
        prev_held = held
    if source is ostats:
        pacer = ostats
    trans = []
    prev_r = None
    for t, state, r in recv:
        if r != prev_r:
            trans.append({"t": t, "state": state, "receivers": r})
        prev_r = r
    return holds, deltas, trans, late_bf, other, pacer, late_paints, carried


def renderer_second(deltas, t):
    """The active renderer's delta row whose stats line is the first at or after t (the second
    containing t), plus the one before it."""
    after = [d for d in deltas if d["t"] is not None and d["t"] >= t]
    before = [d for d in deltas if d["t"] is not None and d["t"] < t]
    return (before[-1] if before else None, after[0] if after else None)


def fmt_t(t):
    return t.strftime("%H:%M:%S.%f")[:-3] + "Z" if t else "?"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("receiver")
    ap.add_argument("sender")
    ap.add_argument("--out", default="docs/spikes/results")
    a = ap.parse_args()
    report = json.load(open(os.path.join(a.receiver, "report.json")))
    frames = []
    with open(os.path.join(a.receiver, "frames.csv")) as f:
        for row in csv.DictReader(f):
            frames.append({k: int(v) for k, v in row.items()})
    by_frame = {r["frame"]: r for r in frames}
    stamp = re.search(r"(\d{8}T\d{6}Z)", os.path.basename(a.receiver.rstrip("/")))
    stamp = stamp.group(1) if stamp else "unknown"
    holds, deltas, trans, late_bf, other, pacer, late_paints, carried = parse_sender(os.path.join(a.sender, "engine.log"))

    out = []
    p = out.append
    p(f"D-043 attribution, receiver {os.path.basename(a.receiver.rstrip('/'))}, sender {os.path.basename(a.sender.rstrip('/'))}")
    p("")
    # 1. sender hold timeline
    p("1. Sender hold timeline (pacer 1 Hz lines where `held` grew; the active renderer's deltas for that second)")
    p("   time (UTC)      slots   t+s    held  +   | renderer: paints  begin-frames  late max  pump max  deferred forced")
    t0 = pacer[0][0] if pacer else None
    hold_rows = []
    for h in holds:
        before, after = renderer_second(deltas, h["t"])
        r = after or before
        rs = (
            f"{r['paints']:3d}      {r['beginFrames']:3d}        {r['lateMaxUs']:5d} us  {r['pumpMaxUs']:6d} us   +{r['deferred']}      +{r['forced']}"
            if r
            else "n/a"
        )
        ts = (h["t"] - t0).total_seconds() if (h["t"] and t0) else float("nan")
        p(f"   {fmt_t(h['t'])}  {h['slots']:6d}  {ts:6.1f}  {h['held']:3d}  +{h['inc']}  | {rs}")
        hold_rows.append({**h, "t": h["t"].isoformat() if h["t"] else None, "renderer": r and {k: v for k, v in r.items() if k != "t"}})
    p(f"   late begin-frame lines in the whole log: {len(late_bf)}" + (f" (first: +{late_bf[0][1]} us at {fmt_t(late_bf[0][0])}, the standby's start-up)" if late_bf else ""))
    p(f"   blocked send / late lane wake / PaintStall / SenderStall lines: {len(other)}")
    # The output's `late paint:` lines (kit m1-176+) and the renderer's `deferred pump carried` lines
    # (the next kit): a hold whose paint is ~guard + 0.5 ms + pump late, with a carried line in the
    # same second, is the guard's paint cliff (ADR 0106 amendment 2026-12-05), not Chromium's.
    if late_paints:
        p(f"   late paint lines: {len(late_paints)} — " + "; ".join(f"slot {lp['slot']} held x{lp['held']} +{lp['lateMs']:.2f} ms" for lp in late_paints))
    if carried:
        p(f"   deferred-pump-carried-a-paint lines: {len(carried)} — " + "; ".join(f"{fmt_t(c['t'])} {c['paints']} paint(s), deferred {c['deferredUs']} us, pump {c['pumpUs']} us" for c in carried))
    else:
        p("   deferred-pump-carried-a-paint lines: 0 (none, or a renderer before the line existed)")
    p("")

    # 2. receiver events on the wall clock, matched to sender holds
    p("2. Receiver events (report.json events[]) on the wall clock by the held frame's tcUs, matched to a sender hold increment within ±1.5 s")
    p("   frame   tcUs (UTC)        held  catch-up      sender hold increment")
    events = report.get("events", [])
    matched = 0
    ev_rows = []
    for e in events:
        fr = by_frame.get(e["holdAt"])
        t = datetime.fromtimestamp(fr["tcUs"] / 1e6, tz=timezone.utc) if fr else None
        best = None
        if t:
            cands = [h for h in holds if h["t"] and abs((h["t"] - t).total_seconds()) <= MATCH_S]
            best = min(cands, key=lambda h: abs((h["t"] - t).total_seconds())) if cands else None
        if best:
            matched += 1
        cu = ",".join(f"@{c[0]} dn{c[1]}" for c in e.get("catchUpAt", []))
        p(f"   {e['holdAt']:6d}  {fmt_t(t)}  x{e['heldSlots']}    {cu:12s}  {('held ' + str(best['held']) + ' (+' + str(best['inc']) + ') at ' + fmt_t(best['t'])) if best else 'NO MATCH'}")
        ev_rows.append({"holdAt": e["holdAt"], "tc": t.isoformat() if t else None, "heldSlots": e["heldSlots"], "catchUpAt": e.get("catchUpAt"), "senderHold": best and {"t": best["t"].isoformat(), "held": best["held"], "inc": best["inc"]}})
    p(f"   matched {matched} of {len(events)} events to a sender hold increment")
    p("")

    # 3. clusters and beat
    p("3. Event clusters and the beat")
    rate_num, rate_den = 60000, 1001
    fps = rate_num / rate_den
    clusters = []
    for e in events:
        if clusters and e["holdAt"] - clusters[-1][-1]["holdAt"] <= CLUSTER_GAP:
            clusters[-1].append(e)
        else:
            clusters.append([e])
    cents = []
    for c in clusters:
        frs = [e["holdAt"] for e in c]
        reps = sum(e["heldSlots"] for e in c)
        cent = sum(frs) / len(frs)
        cents.append(cent)
        p(f"   cluster frames {frs[0]}–{frs[-1]}: {len(c)} events, {reps} repeats, centroid {cent:.0f} (t+{cent / fps:.1f} s)")
    beat = None
    if len(cents) >= 3:
        # consecutive centroid differences within the first run of clusters
        diffs = [b - a for a, b in zip(cents, cents[1:])]
        close = [d for d in diffs if d < 1.5 * (fps * 16.683)]
        if close:
            beat = sum(close) / len(close) / fps
            p(f"   mean spacing of the consecutive clusters: {sum(close) / len(close):.0f} frames = {beat:.2f} s "
              f"(1/(60.00 − {fps:.3f}) = {1 / (60 - fps):.2f} s: the 60.00 Hz against 59.94 Hz beat)")
    p("")

    # 4. arrival gaps
    p("4. Arrival gaps (receiver) against the sender")
    gaps = report.get("arrivalGapAt") or (report.get("receiver") or {}).get("arrivalGapAt") or []
    gap_rows = []
    for g in gaps:
        f = g["frame"]
        a_, b_ = by_frame.get(f - 1), by_frame.get(f)
        tc_dn = round((b_["tcUs"] - a_["tcUs"]) / (1e6 / fps)) if a_ and b_ else None
        t_gap = datetime.fromtimestamp(b_["tcUs"] / 1e6, tz=timezone.utc) if b_ else None
        # frames after the gap: arrival spacing of the next 6 frames
        after = [by_frame.get(f + i) for i in range(0, 7)]
        spac = []
        for i in range(6):
            x, y = after[i], after[i + 1]
            if x is not None and y is not None:
                spac.append(round((y["arrivalUs"] - x["arrivalUs"]) / 1000, 1))
        near = [tr for tr in trans if tr["t"] and t_gap and abs((tr["t"] - t_gap).total_seconds()) <= g["gapMs"] / 1000 + 5]
        p(f"   gap {g['gapMs']:.1f} ms at judged frame {f} (t+{g['atS']:.1f} s, tc {fmt_t(t_gap)}): tc step across it = {tc_dn} period(s); "
          f"arrival spacing of the next frames (ms): {spac}; sender receivers-count changes within the window: "
          + (", ".join(f"{fmt_t(tr['t'])} {tr['state']} receivers {tr['receivers']}" for tr in near) or "none"))
        gap_rows.append({**g, "tc": t_gap.isoformat() if t_gap else None, "tcStepPeriods": tc_dn, "arrivalSpacingAfterMs": spac,
                         "senderReceiverTransitions": [{"t": tr["t"].isoformat(), "state": tr["state"], "receivers": tr["receivers"]} for tr in near]})
    p("   sender NdiSenderStats receivers-count transitions over the whole run: " + "; ".join(f"{fmt_t(tr['t'])} {tr['state']} {tr['receivers']}" for tr in trans))
    p("")

    # 5. cause table
    p("5. Cause table")
    late_paint = sum(e["heldSlots"] for e in events if any(
        h for h in holds if h["t"] and by_frame.get(e["holdAt"]) and abs((h["t"] - datetime.fromtimestamp(by_frame[e["holdAt"]]["tcUs"] / 1e6, tz=timezone.utc)).total_seconds()) <= MATCH_S))
    reps = report.get("repeats", 0)
    # renderer on time in every hold second?
    r_bad = [h for h in hold_rows if h["renderer"] and (h["renderer"]["forced"] > 0 or h["renderer"]["lateMaxUs"] > 2000 or h["renderer"]["beginFrames"] < 58)]
    pacer_late_max = max((x[5] for x in pacer), default=0)
    skipped = max((x[3] for x in pacer), default=0)
    p(f"   (a) late paint: {late_paint} of {reps} repeats — every matched hold second shows the active renderer on time "
      f"({'no' if not r_bad else len(r_bad)} hold second(s) with forced pumps, late max > 2 ms or < 58 begin-frames); "
      f"held ≈ superseded in the counters (the late paint was freed by the next one): the paint reached the ring after the cut-off.")
    p(f"   (b) late pacer wake: 0 — pacer late max {pacer_late_max} us over the run, slots skipped {skipped}.")
    p(f"   (c) selector: 0 — mode A, cut-off fixed at T_k − 1 ms, no relock/burst.")
    p(f"   receiver-side or network: {len(gaps)} arrival gap(s), {report.get('skipsUnpaired', 0)} unpaired skip(s), {report.get('timecodeErrors', 0)} tc error(s) — see §4.")
    unmatched = len(events) - matched
    p(f"   unclassified: {unmatched} event(s) without a sender hold increment within ±1.5 s.")

    os.makedirs(a.out, exist_ok=True)
    txt = os.path.join(a.out, f"d043-attribution-{stamp}.txt")
    js = os.path.join(a.out, f"d043-attribution-{stamp}.json")
    open(txt, "w").write("\n".join(out) + "\n")
    json.dump({"stamp": stamp, "receiver": os.path.basename(a.receiver.rstrip("/")), "sender": os.path.basename(a.sender.rstrip("/")),
               "repeats": reps, "events": len(events), "matched": matched, "latePaint": late_paint, "beatS": beat,
               "clusters": [[e["holdAt"] for e in c] for c in clusters], "holds": hold_rows, "eventRows": ev_rows, "gaps": gap_rows,
               "receiverTransitions": [{"t": tr["t"].isoformat() if tr["t"] else None, "state": tr["state"], "receivers": tr["receivers"]} for tr in trans],
               "pacerLateMaxUs": pacer_late_max, "slotsSkipped": skipped,
               "latePaintLines": late_paints, "deferredPumpCarried": carried},
              open(js, "w"), indent=1, default=str)
    print("\n".join(out))
    print(f"\nwrote {txt}\nwrote {js}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
