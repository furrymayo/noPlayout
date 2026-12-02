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

Usage: scripts/s1a-attribute.py <results-folder> [--json out.json] [--utc-offset -5]  (stdlib only)
"""
import json, re, sys, os
from datetime import datetime, timezone

RUN = sys.argv[1]
res = json.load(open(os.path.join(RUN, "results.json")))

RE_STATS = re.compile(
    r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z\s+DEBUG noplayout_core::supervisor: output stats "
    r"s=OutputStats \{ slots: (\d+), held: (\d+), superseded: (\d+), slots_skipped: (\d+), "
    r"submit_blocked: (\d+), pair_partial: (\d+), ring_overwrites: (\d+), late_max_us: (\d+), "
    r"last_paint_seq: (\d+)")
RE_PACER = re.compile(
    r"pacer 1 Hz: slots (\d+) held (\d+) skipped (\d+) stale (\d+) late max (\d+) us \| selector "
    r"(?:phase (-?[\d.]+) ms|unlocked) cut-off ([\d.]+) ms before T_k, relocks (\d+) bursts (\d+) \| policy")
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
    r"(?:pump max (\d+) us, )?(?:pumps deferred (\d+), )?late lines suppressed (\d+) @(\d+)")
UTC_OFFSET_H = float(sys.argv[sys.argv.index("--utc-offset") + 1]) if "--utc-offset" in sys.argv else -5.0


def ts(s):
    return datetime.strptime(s, "%Y-%m-%dT%H:%M:%S.%f").replace(tzinfo=timezone.utc).timestamp()


def parse_log(path):
    stats, pacer, dump, cef, late, rstats = [], [], None, [], [], []
    year = None
    for line in open(path, errors="replace"):
        line = RE_ANSI.sub("", line)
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
                              slots_skipped=int(g[4]), late_max_us=int(g[8]), last_paint_seq=int(g[9])))
        m = RE_PACER.search(line)
        if m:
            g = m.groups()
            pacer.append(dict(slots=int(g[0]), held=int(g[1]), skipped=int(g[2]), stale=int(g[3]),
                              late_max=int(g[4]), phase=g[5], cutoff=float(g[6]), relocks=int(g[7]),
                              bursts=int(g[8])))
        m = RE_DUMP.search(line)
        if m:
            dump = (ts(m.group(1)), int(m.group(2)))
        m = RE_CEF.match(line)
        if m and year:
            pid, _tid, mo, da, hh, mi, ss, us, lvl, src, msg = m.groups()
            local = datetime(year, int(mo), int(da), int(hh), int(mi), int(ss), int(us[:6].ljust(6, "0")),
                             tzinfo=timezone.utc).timestamp() - UTC_OFFSET_H * 3600.0
            cef.append(dict(t=local, pid=int(pid), level=lvl, src=src.split("/")[-1], msg=msg[:160]))
    return stats, pacer, dump, cef, late, rstats


def increments(stats, key):
    """[(t_prev, t_now, delta)] where the cumulative counter grew."""
    out = []
    for a, b in zip(stats, stats[1:]):
        d = b[key] - a[key]
        if d > 0:
            out.append((a["t"], b["t"], d))
    return out


rows_out = []
for row in res["s1a"]:
    name = f"s1a-{row['mode']}-{'60000' if row['rate'].startswith('60000') else '50'}-{row['variant']}"
    rep = row["report"]
    num, den = (60000, 1001) if row["rate"].startswith("60000") else (50, 1)
    P = den / num * 1000.0  # ms
    stats, pacer, dump, cef, late, rstats = parse_log(os.path.join(RUN, name, "engine.log"))
    judged = rep["frames"]
    if dump is None:
        print(f"=== {name}: no DumpComplete in engine.log (partial row?), skipped", file=sys.stderr)
        continue
    t_end, dump_frames = dump
    warm = dump_frames - judged
    t0 = t_end - dump_frames * P / 1000.0  # dump frame 0

    def t_of(j):  # judged frame j → wall time
        return t0 + (j + warm) * P / 1000.0

    def at_second(t, key, win=2.5):
        """Counter increments whose interval overlaps t±win."""
        return [(round(a - t, 1), round(b - t, 1), d) for a, b, d in increments(stats, key)
                if a - win <= t <= b + win]

    # Pacer-side facts
    slots_skipped = stats[-1]["slots_skipped"] if stats else None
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
            # what follows?
            if nxt and nxt["at"] - j <= 4 and nxt["dn"] == 1 and abs(abs(nxt["deltaMs"]) - P) < P / 4:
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
        events.append(dict(at=j, t_rel_s=round(t - t0, 1), kind="skip (dn ≥ 2) with no lag step",
                           cause="frame entered by a wrong tc step (excluded from lag): pacer slot skipped = late pacer wake",
                           slots_skipped_inc=at_second(t, "slots_skipped"), held_inc=at_second(t, "held"),
                           superseded_inc=at_second(t, "superseded")))
    events.sort(key=lambda e: e["at"])
    # Chromium stderr events on the row's clock, and which oracle events sit within 1.5 s of one.
    cef_events = [dict(t_rel_s=round(c["t"] - t0, 1), pid=c["pid"], level=c["level"], src=c["src"], msg=c["msg"])
                  for c in cef if t0 - 5 <= c["t"] <= t_end + 1]
    # The renderer's late begin-frames (ADR 0102) on the row's clock, and which oracle events sit
    # within 1.5 s of one. Both renderer processes (active and standby) write them; the standby
    # issues a begin-frame every 6th slot only.
    renderer_late = [dict(t_rel_s=round(l["t"] - t0, 1), late_us=l["late_us"], handled_ms=l["handled_ms"],
                          pump_ago_ms=l["pump_ago_ms"]) for l in late if t0 - 5 <= l["t"] <= t_end + 1]
    renderer = dict(stats_lines=len(rstats), late_lines=len(renderer_late),
                    late_max_us=max((l["late_us"] for l in renderer_late), default=0),
                    suppressed=sum(r["suppressed"] for r in rstats),
                    stats_late_max_us=max((r["late_max_us"] for r in rstats), default=None))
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
        if "renderer_late_within_1_5s" in e:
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
        judged=judged, warmup=warm, dump_frames=dump_frames, chromium_stderr=cef_events,
        renderer=renderer, renderer_late=renderer_late, d038=d038,
        oracle=dict(repeats=rep["repeats"], skips=rep["skips"], tc_errors=rep["timecodeErrors"],
                    step_errors=rep["stepErrors"], lag_band=rep["lagBandMs"], limit=rep["lagBandLimitMs"],
                    between_steps=rep["lagBandBetweenStepsMs"], p01p99=rep["lagBandP01P99Ms"],
                    steps_total=rep["lagStepsTotal"], failures=rep["failures"]),
        output=dict(held=held, superseded=superseded, slots_skipped=slots_skipped, late_max_us=late_max,
                    stale=stale, relocks=relocks, bursts=bursts,
                    paint_rate_min=round(min(paint_rates), 2) if paint_rates else None,
                    paint_rate_max=round(max(paint_rates), 2) if paint_rates else None,
                    late_growth=late_growth, stats_lines=len(stats), pacer_lines=len(pacer)),
        events=events))

out = dict(run=os.path.basename(RUN.rstrip("/")), rows=rows_out)
if "--json" in sys.argv:
    json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)

for r in rows_out:
    o, p = r["oracle"], r["output"]
    print(f"\n=== {r['row']}  P={r['P_ms']} ms  judged {r['judged']} (warm-up {r['warmup']})")
    print(f"  oracle: rep {o['repeats']} skip {o['skips']} tc {o['tc_errors']} step {o['step_errors']} "
          f"band {o['lag_band']:.1f}/{o['limit']:.1f} between-steps {o['between_steps']:.1f} p01-99 {o['p01p99']:.1f} steps {o['steps_total']}")
    print(f"  output: held {p['held']} superseded {p['superseded']} slots_skipped {p['slots_skipped']} late_max {p['late_max_us']} us "
          f"stale {p['stale']} relocks {p['relocks']} bursts {p['bursts']} paint/s {p['paint_rate_min']}..{p['paint_rate_max']} late_max growth {p['late_growth']}")
    rr = r["renderer"]
    if rr["stats_lines"]:
        print(f"  renderer: stats lines {rr['stats_lines']} late begin-frame lines {rr['late_lines']} (max {rr['late_max_us']} us, "
              f"suppressed {rr['suppressed']}) 1 Hz late max {rr['stats_late_max_us']} us")
    else:
        print("  renderer: no stats lines (NOPLAYOUT_RENDERER_STATS was not set for this row)")
    d = r["d038"]
    if d["repeats"] or d["bar"] == "d038FirstAir":
        print(f"  D-038 ledger: {d['repeats']} repeat(s), bar {d['bar'] or 'zero (judge predates D-038)'} cap {d['cap']} partial {d['partial']}")
        for l in d["ledger"]:
            print(f"    @{l['at']:>6} t+{l['t_rel_s']:>6}s {l['cause']:<20} {l['detail']}")
    for e in r["events"]:
        print(f"  @{e['at']:>6} t+{e['t_rel_s']:>6}s {e['kind']:<36} Δ{e.get('delta_ms', ''):>7} dn={e.get('dn', '-')} tcP={e.get('tc_periods', '-')}"
              f"\n          {e['cause']}\n          held{e['held_inc']} sup{e['superseded_inc']} skp{e['slots_skipped_inc']}")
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
