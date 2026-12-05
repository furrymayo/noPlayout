#!/usr/bin/env python3
"""S1a per-row cause table, evidence checks and distributions from an s1a-attribute.py JSON.

Card t_51adeb86 asks for every residual S1a event (repeat, skip, lag step) in exactly one of:
  (a) late paint       - CEF OSR side. Split for evidence:
        a1  paint missed the output's cut-off: hold, its catch-up skip, latency-mode entry/exit
        a2  paint on time, but its begin-frame was issued late on the renderer UI thread
            (sub-period dn 1 lag step: the rAF stamp carries the issue time; no slot held)
  (b) late pacer wake  - the pacer skipped a slot (frame entered by a wrong tc step)
  (c) mode-B selector  - declared 60->59.94 conversion skip, relock, stale air
  u   unclassified
The bucket rule is s1b-causes.py's `bucket()` (one rule, one place), applied to the cause that
s1a-attribute.py read from the output's 1 Hz counters. Tie-break if a cause string matched more
than one bucket: pipeline order, earliest wins (paint -> selector -> pacer). The script counts
such events (`multi`) so the tie-break is visible; it never silently fires.

Evidence checks per event (from the counters s1a-attribute.py matched within +-2.5 s):
  a1 hold   -> `held` incremented, `slots_skipped` not
  b         -> `slots_skipped` incremented (the pacer's own counter)
  c         -> no `held` increment in the same window (no paint stall behind the skip)
  a2        -> dn 1 and |delta| < P, or the delta named in the cause (no slot change)
Reconciliation: repeat/skip events vs the oracle's `repeats`/`skips`; (b) events vs `timecode`.

Usage: scripts/s1a-causes.py <attribution.json> [--md]   (stdlib only)
"""
import importlib.util
import json
import os
import statistics
import sys

_spec = importlib.util.spec_from_file_location(
    "s1b_causes", os.path.join(os.path.dirname(os.path.abspath(__file__)), "s1b-causes.py"))
assert _spec is not None and _spec.loader is not None
_mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_mod)
bucket = _mod.bucket

KEYS = {
    "a": ("paint", "begin-frame", "latency-mode", "latency mode", "catch-up for the hold", "ui thread"),
    "b": ("pacer slot skipped", "late pacer wake"),
    "c": ("conversion skip", "relock", "stale"),
}


def matches(cause):
    c = cause.lower()
    return [k for k, words in KEYS.items() if any(w in c for w in words)]


def classify(e):
    cause = e.get("cause", "")
    hits = matches(cause)
    if len(hits) > 1:
        top = next(k for k in ("a", "c", "b") if k in hits)  # pipeline order tie-break
        return top, True
    return bucket(cause), False


def sub(e, b):
    if b != "a":
        return b
    k = e.get("kind", "")
    return "a2" if k.startswith("sub-period") else "a1"


def here_all(e, key):
    """Every 1 Hz counter interval that contains the event (an event on a boundary touches two):
    [(abs start t+, increment)]. s1a-attribute.py stores increments as (start, end, delta)
    relative to the event, rounded to 0.1 s, so allow 0.15 s of slack at both ends."""
    return [(round(e.get("t_rel_s", 0) + a, 1), d) for a, b, d in e.get(key, [])
            if a - 0.15 <= 0 <= b + 0.15]


def here(e, key):
    hits = here_all(e, key)
    return hits[0] if hits else None


def over_budget(claims):
    """claims: [(counter, [(start, inc), ...]) per event]. Events whose intervals overlap are
    pooled; a pool fails when more events claim it than the counter grew across its intervals.
    Returns [(counter, starts, increments, events)] for failing pools."""
    pools = []  # [counter, set(starts), {start: inc}, events]
    for counter, ivs in claims:
        starts = {s for s, _ in ivs}
        merged = [p for p in pools if p[0] == counter and p[1] & starts]
        pool = [counter, set(starts), dict(ivs), 1]
        for p in merged:
            pools.remove(p)
            pool[1] |= p[1]
            pool[2].update(p[2])
            pool[3] += p[3]
        pools.append(pool)
    return [(c, sorted(s), sum(inc.values()), n) for c, s, inc, n in pools if n > sum(inc.values())]


def check(e, s, P):
    """True when the event's own evidence agrees with its class (per-event part; the counter
    budget per 1 Hz interval is checked in main())."""
    k = e.get("kind", "")
    if s == "a1":
        if k.startswith("repeat"):
            return here(e, "held_inc") is not None  # the output held a slot in that second
        return True  # catch-up skip / latency-mode exit: owned by its hold, checked there
    if s == "a2":
        return e.get("dn") == 1  # content advanced exactly one frame: no slot held or skipped
    if s == "b":
        return here(e, "slots_skipped_inc") is not None  # the pacer's own counter moved
    if s == "c":
        # dn 2 skip of exactly one period, a superseded paint and no held slot in that second
        return (e.get("dn") == 2 and abs(e.get("delta_ms", 0) + P) < 1.0
                and here(e, "superseded_inc") is not None and here(e, "held_inc") is None)
    return False


def pct(v, p):
    if not v:
        return None
    v = sorted(v)
    i = min(len(v) - 1, max(0, round(p / 100 * (len(v) - 1))))
    return v[i]


def cluster(t):
    if t < 6.0:
        return "start (t<6 s)"
    if 28.5 <= t <= 30.5:
        return "t+29-30 s"
    if 178.5 <= t <= 180.5:
        return "t+179-180 s"
    return "elsewhere"


def main():
    path = sys.argv[1]
    md = "--md" in sys.argv
    d = json.load(open(path))
    rows = d["rows"] if isinstance(d, dict) else d
    tot = dict(a1=0, a2=0, b=0, c=0, u=0, multi=0, bad=0, ev=0)
    a1_stall, a2_jit, b_late, c_gap, when = [], [], [], [], {}
    out = []
    head = ("| row | oracle rep/skip/tc/step | events | (a) late paint a1+a2 | (b) late pacer wake "
            "| (c) mode-B selector | unclassified | evidence checks | reconciled |")
    out.append(head)
    out.append("|---|---|---|---|---|---|---|---|---|")
    for r in rows:
        ev = r.get("events", [])
        P = r["P_ms"]
        n = dict(a1=0, a2=0, b=0, c=0, u=0)
        multi = bad = 0
        rep_ev = skip_ev = 0
        last_c = None
        claims = []  # (counter, intervals) per event that consumes one counter increment
        for e in ev:
            b, m = classify(e)
            s = sub(e, b)
            n[s] += 1
            multi += m
            ok = check(e, s, P)
            claim = ("slots_skipped_inc" if s == "b" else
                     "held_inc" if s == "a1" and e.get("kind", "").startswith("repeat") else None)
            if claim and here_all(e, claim):
                claims.append((claim, here_all(e, claim)))
            bad += not ok
            k = e.get("kind", "")
            if k.startswith("repeat"):
                rep_ev += 1
            if k.startswith("skip"):
                skip_ev += 1
            if s in ("a1", "a2", "b"):
                key = (cluster(e.get("t_rel_s", 0)), s)
                when[key] = when.get(key, 0) + 1
            if s == "a1" and k.startswith("skip") and isinstance(e.get("dn"), int):
                a1_stall.append(e["dn"])  # catch-up dn = slots the paint stall spanned + 1
            if s == "a2" and e.get("delta_ms") is not None:
                a2_jit.append(abs(e["delta_ms"]))
            if s == "c":
                if last_c is not None:
                    c_gap.append(e["at"] - last_c)
                last_c = e["at"]
            if not ok:
                print(f"CHECK FAILED {r['row']} @{e.get('at')} {s}: {k}: {e.get('cause')}", file=sys.stderr)
        o = r["oracle"]
        over = over_budget(claims)
        for c, starts, incs, cnt in over:
            print(f"BUDGET {r['row']} {c} intervals t+{starts}s: +{incs} but {cnt} events claim it", file=sys.stderr)
        bad += len(over)
        recon = rep_ev == o["repeats"] and skip_ev == o["skips"] and n["b"] == o["tc_errors"]
        lg = r["output"].get("late_growth") or []
        b_late.append((r["row"], r["output"].get("slots_skipped"), r["output"].get("late_max_us"),
                       [g for g in lg if g[0] >= 0], n["b"]))
        for key in ("a1", "a2", "b", "c", "u"):
            tot[key] += n[key]
        tot["multi"] += multi
        tot["bad"] += bad
        tot["ev"] += len(ev)
        out.append(
            f"| {r['row']} | {o['repeats']}/{o['skips']}/{o['tc_errors']}/{o['step_errors']} | {len(ev)} "
            f"| {n['a1'] + n['a2']} ({n['a1']}+{n['a2']}) | {n['b']} | {n['c']} | {n['u']} "
            f"| {len(ev) - bad}/{len(ev)} ok | {'yes' if recon else 'NO'} (rep {rep_ev}, skip {skip_ev}, tc {n['b']}) |")
    out.append(
        f"| **total** | | **{tot['ev']}** | **{tot['a1'] + tot['a2']}** ({tot['a1']}+{tot['a2']}) | **{tot['b']}** "
        f"| **{tot['c']}** | **{tot['u']}** | {tot['ev'] - tot['bad']}/{tot['ev']} ok | multi-match {tot['multi']} |")
    print("\n".join(out) if md else "\n".join(x.replace(" | ", "  ") for x in out))

    print("\nDistributions")
    print(f"- (a1) paint stalls, catch-up dn (slots without a new paint + 1): n={len(a1_stall)} "
          + ", ".join(f"dn {k}: {a1_stall.count(k)}" for k in sorted(set(a1_stall))))
    if a2_jit:
        print(f"- (a2) late begin-frame issue, |lag step| ms: n={len(a2_jit)} min {min(a2_jit):.1f} "
              f"p50 {pct(a2_jit, 50):.1f} p90 {pct(a2_jit, 90):.1f} max {max(a2_jit):.1f} "
              f"(> P/4 = 4.2 ms at 59.94 is what the row flags)")
    print("- (b) pacer: per row slots_skipped total (judged-window (b) events; the rest fall before")
    print("  the judged window) / late max, cumulative / late-max growth after t=0 [(t+ s, us)]. Per-wake")
    print("  lateness is not logged (only the running max), so no wake-latency percentiles exist:")
    for row, sk, lm, g, nb in b_late:
        print(f"    {row}: {sk} ({nb}) / {lm} us / {g}")
    if c_gap:
        print(f"- (c) conversion-skip spacing, slots: n={len(c_gap)} min {min(c_gap)} p50 {pct(c_gap, 50)} "
              f"max {max(c_gap)} mean {statistics.mean(c_gap):.0f} (ideal 1/(1-(60000/1001)/60) = 1001)")
    print("- (a)/(b) events by time in row: " + ", ".join(f"{k[0]} {k[1]}: {v}" for k, v in sorted(when.items())))


if __name__ == "__main__":
    main()
