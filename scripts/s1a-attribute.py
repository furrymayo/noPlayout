#!/usr/bin/env python3
"""Attribute every S1a residual event (repeat / skip / lag step) of a kit run to a cause.

Input: a kit results folder (`results.json` + `s1a-<mode>-<rate>-<variant>/engine.log`). Each
oracle event (report `lagSteps`, `skipAt`) is placed on the wall clock from the row's
`DumpComplete` time and the output period, and read against the output process's 1 Hz
counters in `engine.log` (`held`, `superseded`, `slots_skipped`, `late_max_us`, selector line).
Causes: late pacer wake (a slot the pacer skipped: timecode error + dn 2 skip with no lag
step), compositor latency mode (dn 1, ±P, step error; ADR 0085), late paint (hold, with or
without a matched catch-up), begin-frame issued late on the renderer UI thread (sub-period dn 1
step), mode-B conversion skip. Nothing here changes a threshold; it reads the oracle's verdict.
Chromium's own stderr lines (`[pid:tid:mmdd/HHMMSS.uuuuuu:LEVEL:file:line]`, local time) are
listed per row with the same t+ offset so a stall can be matched to a browser-process event.
The renderer's own lateness evidence (ADR 0102, `NOPLAYOUT_RENDERER_STATS=1`, exported by the
oracle run scripts) is read the same way: every `noplayout-renderer: late begin-frame: +<us> us
after due @<utc_ms>, last iteration handled <ms> ms, pump <ms> ms ago` line is placed on the
row's clock from its `@<utc_ms>` stamp (row field `renderer_late`: t_rel_s, late_us, handled_ms,
pump_ago_ms), and each oracle event lists the late begin-frames within ±1.5 s of it
(`renderer_late_within_1_5s`, like `chromium_stderr_within_1_5s`). The renderer's 1 Hz line
(`... begin-frames issued N (late max <us> us this second, collapsed C), late lines suppressed S
@<utc_ms>`) gives the row summary `renderer`: stats lines seen, late lines, their max, lines
suppressed by the renderer's 20-per-second limit (so "no late line" means none, not "cut").

S1b (receiver) runs are read the same way: when the folder holds `s1b-<format>-<mode>-<variant>/`
row directories (`report.json` + `engine.log`, written by m2-timing.command; `results.json` may
be absent after an interrupted run), each row's clock is anchored on the receiver's own wall
stamps (`repeatAt: [[frame, unix_us], ...]`; the row needs at least one repeat, otherwise it has
no anchor and only its counters are printed). The output's counters and the renderer's lines
come from the row's engine.log exactly as for S1a.

Usage: scripts/s1a-attribute.py <results-folder> [--json out.json] [--utc-offset -5]  (stdlib only)
"""
import json, re, sys, os
from datetime import datetime, timezone

RUN = sys.argv[1]


def load_rows(run):
    """[(name, mode, rate_str, variant, report, anchor)] — anchor: ("dump", None) for S1a rows (the
    row clock comes from the engine log's DumpComplete), ("receiver", t0_unix_s) for S1b rows."""
    rows = []
    rj = os.path.join(run, "results.json")
    res = json.load(open(rj)) if os.path.exists(rj) else {}
    for row in res.get("s1a", []):
        name = f"s1a-{row['mode']}-{'60000' if row['rate'].startswith('60000') else '50'}-{row['variant']}"
        rows.append((name, row["mode"], row["rate"], row["variant"], row["report"], ("dump", None)))
    for d in sorted(os.listdir(run)):
        if not d.startswith("s1b-") or not os.path.isfile(os.path.join(run, d, "report.json")):
            continue
        if os.path.getsize(os.path.join(run, d, "report.json")) == 0:
            print(f"=== {d}: empty report.json (receiver killed before it judged), skipped", file=sys.stderr)
            continue
        rep = json.load(open(os.path.join(run, d, "report.json")))
        # s1b-<format>-<mode>-<variant>[-N]: the variant may itself contain '-' (tc-pacer+pin); a
        # trailing -N is the kit's suffix for a repeated row name (the formats block's 1080p50 A).
        _, _fmt, mode, variant = d.split("-", 3)
        variant = re.sub(r"-\d+$", "", variant)
        rx = rep.get("receiver", {})
        rate = f"{rx.get('rateNum')}/{rx.get('rateDen')}" if rx.get("rateDen", 1) != 1 else str(rx.get("rateNum"))
        P = rx["rateDen"] / rx["rateNum"]
        anchors = [t_us / 1e6 - at * P for at, t_us in rep.get("repeatAt", [])]
        t0 = sum(anchors) / len(anchors) if anchors else None
        rows.append((d, mode, rate, variant, rep, ("receiver", t0)))
    return rows

RE_STATS = re.compile(
    r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z\s+DEBUG noplayout_core::supervisor: output stats "
    r"s=OutputStats \{ slots: (\d+), held: (\d+), superseded: (\d+), slots_skipped: (\d+), "
    r"submit_blocked: (\d+), pair_partial: (\d+), ring_overwrites: (\d+), late_max_us: (\d+), "
    r"last_paint_seq: (\d+)")
RE_PACER = re.compile(
    r"pacer 1 Hz: slots (\d+) held (\d+) skipped (\d+) stale (\d+) late max (\d+) us \| selector "
    r"(?:phase (-?[\d.]+) ms|unlocked) cut-off ([\d.]+) ms before T_k, relocks (\d+) bursts (\d+) \| policy"
    r"(?: [a-z-]+ \| displaced in-submit/waiting ([^\n]*))?")
# The output lane's own account of a `submit_blocked` increment (sink.rs): the SDK's send call
# held the thread (blocked send) or the thread was between submits and did not run (late lane
# wake). Both ≤ 1/s per lane; kits before m1-142 write neither and no 1 Hz split.
RE_LANE = re.compile(
    r"noplayout-output: (blocked send|late lane wake): lane (\S+) plane (\w+) "
    r"slot (\d+) (?:took|waited) ([\d.]+) ms, (\d+) frames? displaced")
# The output's placement of a late paint (kits from m1-176; unstamped, placed like RE_LANE) and the
# renderer's direct reading of the pump guard's paint cliff (ADR 0106 amendment 2026-12-05; stamped
# with Unix ms). A hold with a `late paint:` of a few ms and a `carried` line whose deferral is the
# guard (≥ 9.5 ms: the request landed at the guard's edge, deferred to the deadline + 0.5 ms) is the
# cliff; a hold of a whole period or more with `0 superseded` and no such line is Chromium's.
RE_LATE_PAINT = re.compile(
    r"noplayout-output: late paint: slot (\d+) held x(\d+) \(cut-off ([\d.]+) ms before T_k\); next paint "
    r"seq (\d+) published \+([\d.]+) ms after that cut-off, aired at slot (\d+) seq (\d+), (\d+) superseded")
RE_CARRIED = re.compile(
    r"noplayout-renderer: deferred pump carried (\d+) paint\(s\): deferred (\d+) us by the guard, "
    r"pump took (\d+) us @(\d+)")
GUARD_EDGE_US = 9500
RE_DUMP = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z\s+WARN .*DumpComplete \{ frames: (\d+) \}")
RE_ANSI = re.compile(r"\x1b\[[0-9;]*m")
# Chromium's own stderr: [pid:tid:mmdd/HHMMSS.uuuuuu:LEVEL:file(line)] message (local time).
RE_CEF = re.compile(r"^\[(\d+):(\d+):(\d\d)(\d\d)/(\d\d)(\d\d)(\d\d)\.(\d+):(\w+):([^\]]+)\] (.*)")
# The renderer's lateness lines (ADR 0102), stamped with Unix ms by the renderer itself.
RE_LATE = re.compile(
    r"noplayout-renderer: late begin-frame: \+(\d+) us after due @(\d+), last iteration handled (\d+) ms, "
    r"pump (\d+) ms ago(?: took (\d+) us)?")
RE_RSTATS = re.compile(
    r"noplayout-renderer: stats: paints (\d+), dropped (\d+), .*begin-frames issued (\d+) \(late max (\d+) us this second, collapsed (\d+)\), "
    r"(?:pump max (\d+) us, )?(?:pumps deferred (\d+)(?: forced \d+)?, )?late lines suppressed (\d+) @(\d+)")
UTC_OFFSET_H = float(sys.argv[sys.argv.index("--utc-offset") + 1]) if "--utc-offset" in sys.argv else -5.0


def ts(s):
    return datetime.strptime(s, "%Y-%m-%dT%H:%M:%S.%f").replace(tzinfo=timezone.utc).timestamp()


def parse_log(path):
    stats, pacer, dump, cef, late, rstats, lane = [], [], None, [], [], [], []
    late_paints, carried = [], []
    year = None
    for line in open(path, errors="replace"):
        line = RE_ANSI.sub("", line)
        m = RE_LATE_PAINT.search(line)
        if m:
            late_paints.append(dict(t=stats[-1]["t"] if stats else None, slot=int(m.group(1)), held=int(m.group(2)),
                                    cutoff_ms=float(m.group(3)), seq=int(m.group(4)), late_ms=float(m.group(5)),
                                    aired_slot=int(m.group(6)), aired_seq=int(m.group(7)), superseded=int(m.group(8))))
            continue
        m = RE_CARRIED.search(line)
        if m:
            carried.append(dict(t=int(m.group(4)) / 1000.0, paints=int(m.group(1)), deferred_us=int(m.group(2)),
                                pump_us=int(m.group(3))))
            continue
        m = RE_LANE.search(line)
        if m:
            # Unstamped stderr; placed at the latest `output stats` stamp seen before it (≤ 1 s early).
            lane.append(dict(t=stats[-1]["t"] if stats else None, kind=m.group(1), lane=m.group(2),
                             plane=m.group(3), slot=int(m.group(4)), ms=float(m.group(5)), dropped=int(m.group(6))))
            continue
        m = RE_LATE.search(line)
        if m:
            late.append(dict(t=int(m.group(2)) / 1000.0, late_us=int(m.group(1)), handled_ms=int(m.group(3)),
                             pump_ago_ms=int(m.group(4)), pump_took_us=int(m.group(5) or -1)))
            continue
        m = RE_RSTATS.search(line)
        if m:
            rstats.append(dict(t=int(m.group(9)) / 1000.0, paints=int(m.group(1)), dropped=int(m.group(2)),
                               issued=int(m.group(3)), late_max_us=int(m.group(4)),
                               collapsed=int(m.group(5)), pump_max_us=int(m.group(6) or -1),
                               pumps_deferred=int(m.group(7) or -1), suppressed=int(m.group(8))))
            continue
        m = RE_STATS.search(line)
        if m:
            g = m.groups()
            year = year or int(g[0][:4])
            stats.append(dict(t=ts(g[0]), slots=int(g[1]), held=int(g[2]), superseded=int(g[3]),
                              slots_skipped=int(g[4]), submit_blocked=int(g[5]), late_max_us=int(g[8]),
                              last_paint_seq=int(g[9])))
        m = RE_PACER.search(line)
        if m:
            g = m.groups()
            pacer.append(dict(slots=int(g[0]), held=int(g[1]), skipped=int(g[2]), stale=int(g[3]),
                              late_max=int(g[4]), phase=g[5], cutoff=float(g[6]), relocks=int(g[7]),
                              bursts=int(g[8]), displaced=(g[9] or "").strip() or None))
        m = RE_DUMP.search(line)
        if m:
            dump = (ts(m.group(1)), int(m.group(2)))
        m = RE_CEF.match(line)
        if m and year:
            pid, _tid, mo, da, hh, mi, ss, us, lvl, src, msg = m.groups()
            local = datetime(year, int(mo), int(da), int(hh), int(mi), int(ss), int(us[:6].ljust(6, "0")),
                             tzinfo=timezone.utc).timestamp() - UTC_OFFSET_H * 3600.0
            cef.append(dict(t=local, pid=int(pid), level=lvl, src=src.split("/")[-1], msg=msg[:160]))
    return stats, pacer, dump, cef, late, rstats, lane, late_paints, carried


def increments(stats, key):
    """[(t_prev, t_now, delta)] where the cumulative counter grew."""
    out = []
    for a, b in zip(stats, stats[1:]):
        d = b[key] - a[key]
        if d > 0:
            out.append((a["t"], b["t"], d))
    return out


rows_out = []
for name, mode, rate_str, variant, rep, (anchor_kind, anchor_t0) in load_rows(RUN):
    row = dict(mode=mode, rate=rate_str, variant=variant)
    if "/" in rate_str:
        num, den = (int(x) for x in rate_str.split("/"))
    else:
        num, den = int(rate_str), 1
    P = den / num * 1000.0  # ms
    stats, pacer, dump, cef, late, rstats, lane_lines, late_paints, carried = parse_log(os.path.join(RUN, name, "engine.log"))
    judged = rep["frames"]
    if anchor_kind == "dump":
        if dump is None:
            print(f"=== {name}: no DumpComplete in engine.log (partial row?), skipped", file=sys.stderr)
            continue
        t_end, dump_frames = dump
        warm = dump_frames - judged
        t0 = t_end - dump_frames * P / 1000.0  # dump frame 0
    else:
        # Receiver anchor: judged frame 0 at the receiver's clock (NDI transit, a few ms, is
        # inside every ±1.5 s window used below). t0 = row start = first warm-up frame, so t+
        # offsets read like the S1a rows'.
        warm = rep.get("receiver", {}).get("warmup", 120)
        dump_frames = judged + warm
        if anchor_t0 is None:
            # No repeat → no receiver wall stamp. Fall back to the output's first 1 Hz line as an
            # approximate row start (± a second): good enough to list counters, not to pin events.
            print(f"=== {name}: no repeat → no receiver wall stamp; row clock approximated from the output's first stats line", file=sys.stderr)
            if not stats:
                print(f"=== {name}: no output stats either, skipped", file=sys.stderr)
                continue
            t0 = stats[0]["t"]
            anchor_kind = "approx-output-start"
        else:
            t0 = anchor_t0 - warm * P / 1000.0
        t_end = t0 + dump_frames * P / 1000.0

    def t_of(j):  # judged frame j → wall time
        return t0 + (j + warm) * P / 1000.0

    def at_second(t, key, win=2.5):
        """Counter increments whose interval overlaps t±win."""
        return [(round(a - t, 1), round(b - t, 1), d) for a, b, d in increments(stats, key)
                if a - win <= t <= b + win]

    # Pacer-side facts
    slots_skipped = stats[-1]["slots_skipped"] if stats else None
    submit_blocked = stats[-1].get("submit_blocked") if stats else None
    held = stats[-1]["held"] if stats else None
    superseded = stats[-1]["superseded"] if stats else None
    late_max = stats[-1]["late_max_us"] if stats else None
    stale = max((p["stale"] for p in pacer), default=None)
    relocks = max((p["relocks"] for p in pacer), default=None)
    bursts = max((p["bursts"] for p in pacer), default=None)
    # paint rate per second (mode B: should be ceil(fps) per second)
    paint_rates = [(b["last_paint_seq"] - a["last_paint_seq"]) / (b["t"] - a["t"])
                   for a, b in zip(stats, stats[1:]) if b["t"] > a["t"]]
    # late_max_us trajectory (cumulative max): when did it grow?
    late_growth = [(round(b["t"] - t0, 1), b["late_max_us"]) for a, b in zip(stats, stats[1:])
                   if b["late_max_us"] > a["late_max_us"]]

    steps = rep["lagSteps"]
    skip_at = set(rep["skipAt"])
    step_at = {s["at"]: s for s in steps}
    events = []
    # 1. lag steps
    for i, s in enumerate(steps):
        j, d, dn, tcp = s["at"], s["deltaMs"], s["dn"], s["tcPeriods"]
        t = t_of(j)
        nxt = steps[i + 1] if i + 1 < len(steps) else None
        prv = steps[i - 1] if i > 0 else None
        kind, cause = "", ""
        if dn == 0:
            kind = "repeat (+P, slot held)"
            # what follows? (look past the other held slots of the same hold)
            nxt = next((s2 for s2 in steps[i + 1:] if s2["dn"] != 0 and s2["at"] - j <= 4), None)
            periods = round(abs(nxt["deltaMs"]) / P) if nxt else 0
            if nxt and nxt["dn"] == 1 and periods >= 2 and abs(abs(nxt["deltaMs"]) - periods * P) < P / 4:
                cause = ("late paint, Δn 1 catch-up at %d whose stamp jumps %d periods (lag back %d; "
                         "no rAF through the hold; the catch-up is a §5.5 step error, the event's own)"
                         % (nxt["at"], periods + 1, periods))
            elif nxt and nxt["dn"] == 1 and abs(abs(nxt["deltaMs"]) - P) < P / 4:
                cause = "late paint → compositor latency-mode entry; exit at %d (dn 1, −P: step error)" % nxt["at"]
            elif nxt and nxt["at"] - j <= 4 and nxt["dn"] >= 2:
                cause = "late paint, caught up by a dn %d skip at %d (hold+skip pair)" % (nxt["dn"], nxt["at"])
            elif nxt and nxt["at"] - j <= 4 and nxt["dn"] == 1 and abs(nxt["deltaMs"] + d) < P / 4:
                cause = "late paint, lag returns at %d with dn 1 (paint landed late, next on time)" % nxt["at"]
            else:
                cause = "late paint, no matched catch-up within 4 frames (offset persists)"
            if row["mode"] == "B":
                cause = "mode B hold: " + cause
        elif dn == 1 and abs(abs(d) - P) < P / 4:
            kind = "±P step, dn 1 (step error)"
            if prv and j - prv["at"] <= 4 and prv["dn"] == 0:
                cause = "compositor latency-mode exit after the hold at %d" % prv["at"]
            else:
                cause = "paint content one frame behind (latency mode) without a visible hold"
        elif dn == 1:
            kind = "sub-period step, dn 1 (%s)" % ("step error" if abs(d) > P / 4 else "jitter")
            periods = round(abs(d) / P)
            hold = next((s2 for s2 in reversed(steps[:i]) if s2["dn"] == 0 and j - s2["at"] <= 4), None)
            if hold and d < 0 and periods >= 2 and abs(abs(d) - periods * P) < P / 4:
                cause = ("Δn 1 catch-up out of the hold at %d: stamp jumped %d periods, lag back %d (nothing "
                         "painted through the hold); a §5.5 step error on the event's own frame"
                         % (hold["at"], periods + 1, periods))
            else:
                cause = "begin-frame issued late on the renderer UI thread (rAF timestamp jitter %.1f ms)" % abs(d)
        elif dn >= 2:
            kind = "skip (dn %d, −P)" % dn
            if prv and j - prv["at"] <= 4 and prv["dn"] == 0:
                cause = "catch-up for the hold at %d" % prv["at"]
            elif row["mode"] == "B" and den == 1001:
                cause = "declared 60→59.94 conversion skip" if abs(abs(d) - P) < 2 else "selector/conversion"
            else:
                cause = "paint superseded without a hold (two paints in one window)"
        if abs(tcp - 1) > 0.5:
            cause += "; tc advanced %.2f periods (pacer slot skipped before this frame)" % tcp
        ev = dict(at=j, t_rel_s=round(t - t0, 1), kind=kind, dn=dn, delta_ms=round(d, 2), tc_periods=round(tcp, 3),
                  cause=cause, held_inc=at_second(t, "held"), superseded_inc=at_second(t, "superseded"),
                  slots_skipped_inc=at_second(t, "slots_skipped"))
        events.append(ev)
    # 2. skips not in lag steps: timecode-error frames (pacer slot skips) or beyond the 64-step cap
    for j in sorted(skip_at):
        if j in step_at:
            continue
        t = t_of(j)
        # The receiver saw the frame counter jump with a wrong tc step. Which side dropped the
        # frames comes from the output's counters in that second, never assumed: `slots_skipped`
        # = the pacer woke late and skipped the slot; `submit_blocked` = the NDI lane's send call
        # was still in flight when the next snapshot was offered (newest wins, the queued frame
        # dropped: sink.rs `Lane::offer`), so the frames never left the sender = NDI send path.
        skp, blk = at_second(t, "slots_skipped"), at_second(t, "submit_blocked")
        # The lane's own line for that increment, when the kit writes one (m1-142+): "blocked
        # send" = the SDK's send call held the thread; "late lane wake" = the thread was between
        # submits and did not run (not the SDK, the host's scheduling of the sender thread).
        lane_near = [ln for ln in lane_lines if ln["t"] is not None and abs(ln["t"] - t) <= 2.5]
        if skp:
            cause = "frame entered by a wrong tc step (excluded from lag): pacer slot skipped = late pacer wake"
        elif blk and lane_near:
            kinds = ", ".join(f"{ln['kind']} {ln['plane']} slot {ln['slot']} {ln['ms']:.1f} ms {ln['dropped']} displaced"
                              for ln in lane_near)
            where = "NDI send path" if any(ln["kind"] == "blocked send" for ln in lane_near) else \
                "late lane wake (sender thread not scheduled; not the SDK)"
            cause = (f"frame entered by a wrong tc step (excluded from lag): submit_blocked +{sum(n for _, _, n in blk)}, "
                     f"lane says: {kinds} = {where}; pacer slots_skipped 0")
        elif blk:
            cause = ("frame entered by a wrong tc step (excluded from lag): NDI send blocked, submit_blocked +%d "
                     "(lane send call in flight, queued frames dropped) = NDI send path; pacer slots_skipped 0; "
                     "no lane line (kit before m1-142: blocked send and late lane wake not told apart)"
                     % sum(n for _, _, n in blk))
        else:
            cause = "frame entered by a wrong tc step (excluded from lag): no pacer skip and no blocked send in this second"
        events.append(dict(at=j, t_rel_s=round(t - t0, 1), kind="skip (dn ≥ 2) with no lag step", cause=cause,
                           slots_skipped_inc=skp, submit_blocked_inc=blk, held_inc=at_second(t, "held"),
                           superseded_inc=at_second(t, "superseded"), lane_lines=lane_near))
    events.sort(key=lambda e: e["at"])
    # Chromium stderr events on the row's clock, and which oracle events sit within 1.5 s of one.
    cef_events = [dict(t_rel_s=round(c["t"] - t0, 1), pid=c["pid"], level=c["level"], src=c["src"], msg=c["msg"])
                  for c in cef if t0 - 5 <= c["t"] <= t_end + 1]
    # The renderer's late begin-frames (ADR 0102) on the row's clock, and which oracle events sit
    # within 1.5 s of one. Both renderer processes (active and standby) write them; the standby
    # issues a begin-frame every 6th slot only.
    renderer_late = [dict(t_rel_s=round(l["t"] - t0, 1), late_us=l["late_us"], handled_ms=l["handled_ms"],
                          pump_ago_ms=l["pump_ago_ms"]) for l in late if t0 - 5 <= l["t"] <= t_end + 1]
    in_row = [c for c in carried if t0 - 5 <= c["t"] <= t_end + 1]
    at_edge = [c for c in in_row if c["deferred_us"] >= GUARD_EDGE_US]
    lp_in_row = [lp for lp in late_paints if lp["t"] is not None and t0 - 5 <= lp["t"] <= t_end + 1]
    renderer = dict(stats_lines=len(rstats), late_lines=len(renderer_late),
                    late_max_us=max((l["late_us"] for l in renderer_late), default=0),
                    suppressed=sum(r["suppressed"] for r in rstats),
                    stats_late_max_us=max((r["late_max_us"] for r in rstats), default=None),
                    # m1-176+: the pump guard's direct reading. `carried_at_edge` are deferrals of
                    # the whole guard (the request landed at its edge); with a `late paint:` of a
                    # few ms in the same second they are the cliff, without one the lead absorbed it.
                    carried_lines=len(in_row),
                    carried_at_edge=[dict(t_rel_s=round(c["t"] - t0, 1), deferred_us=c["deferred_us"],
                                          pump_us=c["pump_us"]) for c in at_edge],
                    carried_short_deferrals_pump_us=sorted({round(c["pump_us"], -3) for c in in_row if c["deferred_us"] < GUARD_EDGE_US}),
                    late_paint_lines=[dict(t_rel_s=round(lp["t"] - t0, 1), **{k: v for k, v in lp.items() if k != "t"})
                                      for lp in lp_in_row])
    for e in events:
        near = [c for c in cef_events if abs(c["t_rel_s"] - e["t_rel_s"]) <= 1.5]
        if near:
            e["chromium_stderr_within_1_5s"] = [f"{c['src']}: {c['msg'][:80]}" for c in near[:2]]
        near = [l for l in renderer_late if abs(l["t_rel_s"] - e["t_rel_s"]) <= 1.5]
        if near:
            e["renderer_late_within_1_5s"] = [
                f"+{l['late_us']} us @t+{l['t_rel_s']}s (handled {l['handled_ms']} ms, pump {l['pump_ago_ms']} ms ago"
                + (f" took {l['pump_took_us']} us" if l.get("pump_took_us", -1) >= 0 else "") + ")"
                for l in near[:4]]
    # D-038 ledger: every repeat with its cause class, from the renderer's own counters. The
    # engine log interleaves the stats streams of both renderer processes; they are separated
    # by the continuity of `begin-frames issued`, and the active one is the stream at the output
    # rate (the standby issues one in six). Classes: "cef-ui-thread-stall" (a late begin-frame
    # line within 1.5 s, or the active stream's 1 Hz late max in that second ≥ 2.5 ms: the
    # browser UI thread held the begin-frame; steady rows sit at ~1.5 ms), "cef-paint-miss"
    # (begin-frames on time, but fewer paints than begin-frames in that second: the renderer
    # process produced no frame for one), "unattributed" (neither; the renderer stats were not
    # on, or the cause is elsewhere).
    streams = []
    for r_ in rstats:
        best = None
        for s_ in streams:
            last = s_[-1]
            if 0 <= r_["issued"] - last["issued"] <= 200 and 0 < r_["t"] - last["t"] < 3.0 and r_["paints"] >= last["paints"]:
                if best is None or last["t"] > best[-1]["t"]:
                    best = s_
        if best is None:
            streams.append([r_])
        else:
            best.append(r_)
    active_rs = []
    if streams:
        def rate_of(s_):
            return (s_[-1]["issued"] - s_[0]["issued"]) / max(s_[-1]["t"] - s_[0]["t"], 1e-3) if len(s_) > 1 else 0.0
        nominal = 1000.0 / P
        at_rate = [s_ for s_ in streams if rate_of(s_) >= 0.7 * nominal] or streams
        act = max(at_rate, key=len)
        active_rs = list(zip(act, act[1:]))
        if "--debug-streams" in sys.argv:
            print(f"{name}: {len(streams)} renderer stats streams, rates {[round(rate_of(s_), 1) for s_ in streams][:8]}, "
                  f"active {len(act)} samples at {round(rate_of(act), 1)}/s t+{round(act[0]['t'] - t0, 1)}..{round(act[-1]['t'] - t0, 1)}s", file=sys.stderr)
    repeat_ledger = []
    for e in events:
        if e.get("dn") != 0:
            continue
        t = t0 + e["t_rel_s"]
        secs = [(round(a["t"] - t0, 1), b["issued"] - a["issued"], b["paints"] - a["paints"], b["late_max_us"])
                for a, b in active_rs if a["t"] - 1.5 <= t <= b["t"] + 1.5]
        klass, detail = "unattributed", ""
        # The output's own placement first (kits from m1-176): a `late paint:` within 2.5 s. Its
        # lateness is the direct evidence — a few ms with a superseding paint is a hold+skip pair;
        # a period or more with `0 superseded` is a renderer that produced nothing for ≥ 2
        # begin-frames. The renderer's `carried` line (within 1.5 s, deferral at the guard's edge)
        # names the guard as the cause of the few-ms kind (the cliff).
        lp_near = [lp for lp in late_paints if lp["t"] is not None and abs(lp["t"] - t) <= 2.5]
        cliff = [c for c in carried if abs(c["t"] - t) <= 1.5 and c["deferred_us"] >= GUARD_EDGE_US]
        if lp_near and cliff and lp_near[0]["late_ms"] < P / 2:
            lp, c = lp_near[0], cliff[0]
            klass = "guard-cliff"
            detail = (f"late paint: slot {lp['slot']} held x{lp['held']}, next paint +{lp['late_ms']} ms after the "
                      f"cut-off, {lp['superseded']} superseded; carried: deferred {c['deferred_us']} us by the guard "
                      f"(edge {GUARD_EDGE_US}+ us), pump took {c['pump_us']} us @t+{round(c['t'] - t0, 1)}s")
        elif lp_near and lp_near[0]["late_ms"] >= P / 2 and not cliff:
            lp = lp_near[0]
            klass = "cef-paint-miss"
            detail = (f"late paint: slot {lp['slot']} held x{lp['held']}, next paint +{lp['late_ms']} ms after the "
                      f"cut-off, {lp['superseded']} superseded, no guard deferral within 1.5 s")
        if klass != "unattributed":
            pass
        elif "renderer_late_within_1_5s" in e:
            klass, detail = "cef-ui-thread-stall", "; ".join(e["renderer_late_within_1_5s"][:2])
        elif any(s_[3] >= 2500 for s_ in secs):
            klass = "cef-ui-thread-stall"
            detail = "begin-frame late below the line threshold (P/4): " + "; ".join(
                f"t+{s_[0]}s late max {s_[3]} us (issued {s_[1]} paints {s_[2]})" for s_ in secs if s_[3] >= 2500)
        elif any(s_[2] < s_[1] for s_ in secs):
            klass = "cef-paint-miss"
            detail = "; ".join(f"t+{s_[0]}s issued {s_[1]} paints {s_[2]} (late max {s_[3]} us)" for s_ in secs if s_[2] < s_[1])
        elif secs:
            detail = "active renderer in that window: " + "; ".join(f"t+{s_[0]}s issued {s_[1]} paints {s_[2]} late max {s_[3]} us" for s_ in secs[:3])
        elif row["mode"] == "B" and 27.0 <= e["t_rel_s"] <= 31.0:
            # Mode B has no begin-frame instrument (the renderer free-runs); the t+29.8 s hold
            # is the browser's 30 s start-up task seen in every mode-A row's late lines.
            klass = "cef-ui-thread-stall"
            detail = "mode B, by time: the browser's ~30 s start-up task (segmentation_platform maintenance; traced on the dev box)"
        elif row["mode"] == "B":
            detail = "mode B: no begin-frame instrument; output hold only"
        repeat_ledger.append(dict(at=e["at"], t_rel_s=e["t_rel_s"], cause=klass, detail=detail))
    d038 = dict(bar=rep.get("repeatBar"), cap=rep.get("repeatCap"), partial=rep.get("partial"),
                repeats=rep["repeats"], ledger=repeat_ledger)
    rows_out.append(dict(
        row=name, mode=row["mode"], rate=row["rate"], variant=row["variant"], P_ms=round(P, 4),
        judged=judged, warmup=warm, dump_frames=dump_frames, clock_anchor=anchor_kind, chromium_stderr=cef_events,
        renderer=renderer, renderer_late=renderer_late, d038=d038,
        oracle=dict(repeats=rep["repeats"], skips=rep["skips"], tc_errors=rep["timecodeErrors"],
                    key_tc_errors=rep.get("keyTimecodeErrors"),
                    step_errors=rep["stepErrors"], lag_band=rep["lagBandMs"], limit=rep["lagBandLimitMs"],
                    between_steps=rep["lagBandBetweenStepsMs"], p01p99=rep["lagBandP01P99Ms"],
                    steps_total=rep["lagStepsTotal"], failures=rep["failures"],
                    arrival_gaps=rep.get("receiver", {}).get("arrivalGaps"),
                    max_arrival_gap_ms=rep.get("receiver", {}).get("maxArrivalGapMs")),
        output=dict(held=held, superseded=superseded, slots_skipped=slots_skipped, submit_blocked=submit_blocked,
                    late_max_us=late_max,
                    stale=stale, relocks=relocks, bursts=bursts,
                    # m1-142+: per lane "<plane> <in-submit>/<waiting>" at the last 1 Hz line, and the
                    # lane's own blocked-send / late-lane-wake lines (None/[] on earlier kits).
                    displaced_split=pacer[-1].get("displaced") if pacer else None,
                    lane_lines=[dict(t_rel_s=round(ln["t"] - t0, 1) if ln["t"] is not None else None,
                                     **{k: v for k, v in ln.items() if k != "t"}) for ln in lane_lines],
                    paint_rate_min=round(min(paint_rates), 2) if paint_rates else None,
                    paint_rate_max=round(max(paint_rates), 2) if paint_rates else None,
                    late_growth=late_growth, stats_lines=len(stats), pacer_lines=len(pacer)),
        events=events))

out = dict(run=os.path.basename(RUN.rstrip("/")), rows=rows_out)
if "--json" in sys.argv:
    json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)

for r in rows_out:
    o, p = r["oracle"], r["output"]
    print(f"\n=== {r['row']}  P={r['P_ms']} ms  judged {r['judged']} (warm-up {r['warmup']})  clock: {r['clock_anchor']}")
    print(f"  oracle: rep {o['repeats']} skip {o['skips']} tc {o['tc_errors']} step {o['step_errors']} "
          f"band {o['lag_band']:.1f}/{o['limit']:.1f} between-steps {o['between_steps']:.1f} p01-99 {o['p01p99']:.1f} steps {o['steps_total']}"
          + (f" | receiver: key tc {o['key_tc_errors']} arrival gaps {o['arrival_gaps']} (max {o['max_arrival_gap_ms']:.1f} ms)"
             if o.get("arrival_gaps") is not None else ""))
    print(f"  output: held {p['held']} superseded {p['superseded']} slots_skipped {p['slots_skipped']} "
          f"submit_blocked {p.get('submit_blocked')} late_max {p['late_max_us']} us "
          f"stale {p['stale']} relocks {p['relocks']} bursts {p['bursts']} paint/s {p['paint_rate_min']}..{p['paint_rate_max']} late_max growth {p['late_growth']}")
    rr = r["renderer"]
    if rr["stats_lines"]:
        print(f"  renderer: stats lines {rr['stats_lines']} late begin-frame lines {rr['late_lines']} (max {rr['late_max_us']} us, "
              f"suppressed {rr['suppressed']}) 1 Hz late max {rr['stats_late_max_us']} us")
        if rr.get("carried_lines"):
            print(f"  guard: {rr['carried_lines']} carried line(s), {len(rr['carried_at_edge'])} at the guard's edge "
                  f"(deferral ≥ {GUARD_EDGE_US} us): "
                  + "; ".join(f"t+{c['t_rel_s']}s deferred {c['deferred_us']} us pump {c['pump_us']} us" for c in rr["carried_at_edge"])
                  + f" | shorter deferrals' pump durations (rounded ms): {rr['carried_short_deferrals_pump_us']}")
        for lp in rr.get("late_paint_lines", []):
            print(f"  late paint: t+{lp['t_rel_s']}s slot {lp['slot']} held x{lp['held']} next paint +{lp['late_ms']} ms after the "
                  f"cut-off ({lp['cutoff_ms']} ms before T_k), {lp['superseded']} superseded")
    else:
        print("  renderer: no stats lines (NOPLAYOUT_RENDERER_STATS was not set for this row)")
    d = r["d038"]
    if d["repeats"] or d["bar"] == "d038FirstAir":
        print(f"  D-038 ledger: {d['repeats']} repeat(s), bar {d['bar'] or 'zero (judge predates D-038)'} cap {d['cap']} partial {d['partial']}")
        for l in d["ledger"]:
            print(f"    @{l['at']:>6} t+{l['t_rel_s']:>6}s {l['cause']:<20} {l['detail']}")
    for e in r["events"]:
        print(f"  @{e['at']:>6} t+{e['t_rel_s']:>6}s {e['kind']:<36} Δ{e.get('delta_ms', ''):>7} dn={e.get('dn', '-')} tcP={e.get('tc_periods', '-')}"
              f"\n          {e['cause']}\n          held{e['held_inc']} sup{e['superseded_inc']} skp{e['slots_skipped_inc']} blk{e.get('submit_blocked_inc', [])}")
        if "chromium_stderr_within_1_5s" in e:
            print(f"          chromium: {e['chromium_stderr_within_1_5s']}")
        if "renderer_late_within_1_5s" in e:
            print(f"          renderer late: {e['renderer_late_within_1_5s']}")
    if r["chromium_stderr"]:
        print("  chromium stderr on the row's clock:")
        for c in r["chromium_stderr"]:
            print(f"    t+{c['t_rel_s']:>6}s pid {c['pid']} {c['level']} {c['src']}: {c['msg'][:100]}")
    if r["renderer_late"]:
        print("  renderer late begin-frames on the row's clock:")
        for l in r["renderer_late"][:60]:
            took = f" took {l['pump_took_us']} us" if l.get("pump_took_us", -1) >= 0 else ""
            print(f"    t+{l['t_rel_s']:>6}s +{l['late_us']} us (handled {l['handled_ms']} ms, pump {l['pump_ago_ms']} ms ago{took})")
        if len(r["renderer_late"]) > 60:
            print(f"    ... {len(r['renderer_late']) - 60} more")
