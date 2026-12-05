#!/usr/bin/env python3
"""Chromium startup trace (Perfetto proto, written by the renderer's browser process under
`NOPLAYOUT_CEF_EXTRA_SWITCHES=--trace-startup…`, kit `RUN-TRACE.command`; the kit names the file
`chrome-trace.json` but Chromium writes the proto) -> the long tasks on the browser process's main
thread (CrBrowserMain), named by the task they ran (`posted_from` file:function and its post
delay), as seconds since the trace began; then, for every late begin-frame line in engine.log, the
work of every thread of every Chromium process in a ±0.3 s window (the tracing service's own 5 s
flushes left out). Names what Chromium runs when a begin-frame is late (S1a doc: the ~30 s task,
the 15 s cadence).

Needs the `perfetto` package (python3 -m venv ~/venvs/perfetto && . ~/venvs/perfetto/bin/activate
&& pip install perfetto); the first run downloads trace_processor_shell.
Usage: python3 scripts/trace-tasks.py <chrome-trace.json|.pb> <engine.log> [min_ms (default 3)] [window_min_ms (default 1.5)]
The trace's t0 is the browser process start (~0.1-0.2 s after the engine's "launched kind=renderer"
line), so the "launch+" column pairs a late line with CrBrowserMain slices within ±0.5 s only; a
late line with nothing over `window_min_ms` on any thread is not a Chromium task (S1a doc: the
pump's 10 ms idle wait landing on the begin-frame deadline).
"""
import re
import sys
from collections import Counter
from datetime import datetime, timezone

from perfetto.trace_processor import TraceProcessor

trace_path, log_path = sys.argv[1], sys.argv[2]
min_ms = float(sys.argv[3]) if len(sys.argv) > 3 else 3.0
win_min_ms = float(sys.argv[4]) if len(sys.argv) > 4 else 1.5
WINDOW_S = 0.3
tp = TraceProcessor(trace=trace_path)

q = lambda sql: list(tp.query(sql))
ARGS = (
    "(select group_concat(key || '=' || coalesce(string_value, cast(int_value as text)), ' ') from args a "
    "where a.arg_set_id = {s}.arg_set_id and (a.key like '%posted_from%' or a.key like '%task_delay%' "
    "or a.key like '%interface_tag%' or a.key like '%source.f%'))"
)
NOT_TRACING = "t.name not like 'tracing%' and coalesce(p.name, '') not like 'Service: tracing%'"

print("processes:")
for r in q("select pid, name from process where pid > 0 order by upid"):
    print(f"  pid={r.pid} {r.name or '(browser)'}")
print("threads named CrBrowserMain:")
for r in q("select utid, tid, thread.name as tname, upid, process.pid, process.name as pname from thread left join process using(upid) where thread.name = 'CrBrowserMain'"):
    print(f"  utid={r.utid} tid={r.tid} pid={r.pid} process={r.pname}")
t0 = q("select min(ts) as t0 from slice")[0].t0
print(f"trace t0 = {t0} ns; trace span {q('select (max(ts+dur)-min(ts))/1e9 as s from slice')[0].s:.1f} s")


def task_name(slice_id):
    """The named tasks under a depth-0 `ThreadController active` slice: the longest RunTask
    children by `posted_from` file:function (and the post delay when the task was delayed)."""
    kids = q(f"select s.id, s.dur, s.name, {ARGS.format(s='s')} as src from slice s where s.parent_id = {slice_id} and s.dur >= 500000 order by s.dur desc limit 3")
    out = []
    for k in kids:
        src = k.src or ""
        m = re.search(r"file_name=(\S+) .*?function_name=(\S+)", src)
        where = f"{m.group(1)}:{m.group(2)}" if m else (src[:100] or k.name)
        delay = re.search(r"task_delay_us=(\d+)", src)
        out.append(f"{k.dur/1e6:.1f} ms {where}" + (f" (posted +{int(delay.group(1))/1e6:.0f} s)" if delay else ""))
    return "; ".join(out) or "-"


rows = q(f"""
select s.id, s.ts, s.dur, s.name, s.category, t.tid, p.pid, p.name as pname
from slice s join thread_track tt on s.track_id = tt.id join thread t using(utid) left join process p using(upid)
where t.name = 'CrBrowserMain' and s.depth = 0 and s.dur >= {int(min_ms * 1e6)}
order by s.ts""")
print(f"\nCrBrowserMain depth-0 slices >= {min_ms} ms: {len(rows)}")
names = Counter()
longs = []
for r in rows:
    rel = (r.ts - t0) / 1e9
    task = task_name(r.id)
    print(f"  t+{rel:8.3f}s  {r.dur/1e6:7.2f} ms  pid {r.pid} {r.name} -> {task}")
    names[task.split(";")[0].split(" ms ", 1)[-1]] += 1
    longs.append((rel, r.dur / 1e6, task))
print("\nby task:")
for n, c in names.most_common(40):
    print(f"  {c:4d}  {n}")

# ADR 0104 §Correction acceptance: with `SegmentationPlatform,SegmentationPlatformUkmEngine` in
# `--disable-features` the factory hands out the Dummy service, so no task posted from a
# `segmentation_platform/` source file runs on any thread (the t+0.06 s `ukm_database_impl.cc:
# InitDatabase`, t+5.1 s `shopping_user_model.cc`, t+30 s `storage_service.cc:192`, t+120 s UKM
# cleanup). Judged on the trace's slices, not on the command line echoed in its metadata: Chromium
# ignores an unknown feature name without a word, which is how `SegmentationPlatformFeature` was
# a no-op for five kits.
seg = q(f"""select s.ts, s.dur, {ARGS.format(s='s')} as src
    from slice s where s.arg_set_id in (select arg_set_id from args where key like '%posted_from%'
    and string_value like '%segmentation_platform/%') order by s.ts""")
print(f"\nsegmentation_platform slices (any process, any thread): {len(seg)}"
      + ("  -> service disabled (expected with the registered feature names)" if not seg
         else "  -> SERVICE ALIVE: --disable-features did not reach it"))
seg_by = Counter()
for s in seg:
    m = re.search(r"file_name=(\S+) .*?function_name=(\S+)", s.src or "")
    seg_by[f"{m.group(1).split('/')[-1]}:{m.group(2)}" if m else "?"] += 1
for n, c in seg_by.most_common(12):
    print(f"  {c:4d}  {n}")
if seg:
    print(f"  first t+{(seg[0].ts - t0)/1e9:.3f} s, last t+{(seg[-1].ts - t0)/1e9:.3f} s")

# late begin-frame lines on the launch clock, with every thread's work in the window
RE_LATE = re.compile(r"late begin-frame: \+(\d+) us after due @(\d+), last iteration handled (\d+) ms, pump (\d+) ms ago(?: took (\d+) us)?")
RE_TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
late, launch = [], None
ANSI = re.compile(r"\x1b\[[0-9;]*m")
for raw in open(log_path, errors="replace"):
    line = ANSI.sub("", raw)  # tracing colours its output even when redirected
    m = RE_LATE.search(line)
    if m:
        late.append((int(m.group(2)) / 1000.0, int(m.group(1)), int(m.group(5) or -1)))
    if launch is None and 'launched kind="renderer"' in line:
        mt = RE_TS.match(line)
        if mt:
            launch = datetime.strptime(mt.group(1)[:26], "%Y-%m-%dT%H:%M:%S.%f").replace(tzinfo=timezone.utc).timestamp()
print(f"\nrenderer launch (UTC s) = {launch}; late lines = {len(late)}")
if launch:
    for t_utc, late_us, pump_us in late:
        rel = t_utc - launch
        near = [x for x in longs if abs(x[0] - rel) <= 0.5]
        print(f"  launch+{rel:8.3f}s late +{late_us/1000:.1f} ms pump took {pump_us} us -> "
              + ("; ".join(f"t+{x[0]:.3f}s {x[1]:.1f} ms {x[2]}" for x in near[:4]) or f"no CrBrowserMain slice >= {min_ms:.0f} ms"))
        lo, hi = int(t0 + (rel - WINDOW_S) * 1e9), int(t0 + (rel + WINDOW_S) * 1e9)
        work = q(f"""select s.ts, s.dur, s.name, s.depth, t.name as tname, p.pid, {ARGS.format(s='s')} as src
            from slice s join thread_track tt on s.track_id = tt.id join thread t using(utid) left join process p using(upid)
            where s.ts >= {lo} and s.ts <= {hi} and s.dur >= {int(win_min_ms * 1e6)} and s.depth <= 1 and {NOT_TRACING}
            order by s.dur desc limit 8""")
        if not work:
            print(f"      ±{WINDOW_S} s: nothing >= {win_min_ms} ms on any thread (not a Chromium task)")
        for w in work:
            print(f"      t+{(w.ts - t0)/1e9:8.3f}s {w.dur/1e6:6.2f} ms pid {w.pid} {w.tname}: {w.name} {(w.src or '')[:140]}")
