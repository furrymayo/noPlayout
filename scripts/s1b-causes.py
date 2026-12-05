#!/usr/bin/env python3
"""Per-row cause table for an s1a-attribute.py JSON (card t_39294c1e item 1, S1b rows).

Buckets every event into exactly one of the card's three causes:
  (a) late paint         — CEF OSR: paint miss, UI-thread stall / late begin-frame, latency-mode
                           entry/exit, hold+skip catch-up pairs (the skip is the late paint's catch-up)
  (b) late pacer wake    — the output pacer skipped a slot (slots_skipped), the frame entered by a
                           wrong tc step: the oracle's `timecode` error and the dn ≥ 2 skip
  (c) mode-B selector    — declared 60→59.94 conversion skips (by design), relocks, stale
  (d) NDI send path      — the lane's NDI send call was still in flight when the next snapshot was
                           offered (`submit_blocked`), the queued frames were dropped at the sender
plus `unattributed`.
Usage: s1b-causes.py attrib.json [--md]
"""
import json
import sys


def bucket(cause: str) -> str:
    c = cause.lower()
    if "ndi send blocked" in c or "ndi send path" in c:
        return "d"
    if "pacer slot skipped" in c or "late pacer wake" in c:
        return "b"
    if "conversion skip" in c or "relock" in c or "stale" in c:
        return "c"
    if (
        "paint" in c
        or "cef-" in c
        or "begin-frame" in c
        or "latency-mode" in c
        or "latency mode" in c
        or "catch-up for the hold" in c
        or "ui thread" in c
        or "ui-thread" in c
    ):
        return "a"
    return "u"


def main() -> None:
    path = sys.argv[1]
    md = "--md" in sys.argv
    d = json.load(open(path))
    rows = d["rows"] if isinstance(d, dict) else d
    hdr = (
        "| row | rep | skip | tc | step | (a) late paint | (b) late pacer wake | (c) mode-B selector | (d) NDI send path | unattributed | evidence |"
    )
    if md:
        print(hdr)
        print("|---|---|---|---|---|---|---|---|---|---|---|")
    for r in rows:
        ev = r.get("events", [])
        n = {"a": 0, "b": 0, "c": 0, "d": 0, "u": 0}
        kinds = {"a": {}, "b": {}, "c": {}, "d": {}, "u": {}}
        for e in ev:
            b = bucket(e.get("cause", ""))
            n[b] += 1
            k = e.get("kind", "?").split(" (")[0]
            kinds[b][k] = kinds[b].get(k, 0) + 1
        o = r.get("oracle", {})
        out = r.get("output", {})
        rend = r.get("renderer", {})
        evidence = []
        if n["b"]:
            evidence.append(
                f"pacer slots_skipped {out.get('slots_skipped')} late max {out.get('late_max_us')} us; receiver arrival gaps {o.get('arrival_gaps')} (max {o.get('max_arrival_gap_ms')} ms), key tc {o.get('key_tc_errors')}"
            )
        if n["a"]:
            evidence.append(
                f"renderer late begin-frames {rend.get('late_lines')} (max {rend.get('late_max_us')} us), output held {out.get('held')}"
            )
        if n["c"]:
            evidence.append(f"output superseded {out.get('superseded')} relocks {out.get('relocks')}")
        if n["d"]:
            evidence.append(
                f"output submit_blocked {out.get('submit_blocked')} (pacer slots_skipped {out.get('slots_skipped')}); receiver arrival gaps {o.get('arrival_gaps')} (max {o.get('max_arrival_gap_ms')} ms), key tc {o.get('key_tc_errors')}"
            )
        fmt = lambda b: ", ".join(f"{v} {k}" for k, v in kinds[b].items()) or "0"  # noqa: E731
        line = (
            f"| {r['row']} | {o.get('repeats')} | {o.get('skips')} | {o.get('tc_errors')} | {o.get('step_errors')} "
            f"| {n['a']}: {fmt('a')} | {n['b']}: {fmt('b')} | {n['c']}: {fmt('c')} | {n['d']}: {fmt('d')} | {n['u']} | {'; '.join(evidence)} |"
        )
        print(line if md else line.replace(" | ", "  "))
        if not md:
            for e in ev:
                print(f"    {bucket(e.get('cause',''))} @{e.get('at'):>6} t+{e.get('t_rel_s', 0):7.1f}s {e.get('kind')}: {e.get('cause')}")


if __name__ == "__main__":
    main()
