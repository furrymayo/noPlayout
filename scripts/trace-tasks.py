#!/usr/bin/env python3
"""Chromium startup trace (Perfetto proto, written by the renderer's browser process under
`NOPLAYOUT_CEF_EXTRA_SWITCHES=--trace-startup…`, kit `RUN-TRACE.command`) -> the long tasks on the
browser process's main thread (CrBrowserMain), as seconds since the trace began, next to the
renderer's late begin-frame lines from engine.log. Names what Chromium runs when a begin-frame
is late (S1a doc: the ~30 s task, the 15 s cadence, t+179.6 s).

Needs the `perfetto` package (python3 -m venv ~/venvs/noplayout-trace && . ~/venvs/noplayout-trace/bin/activate
&& pip install perfetto); the first run downloads trace_processor_shell.
Usage: python3 scripts/trace-tasks.py <chrome-trace.json|.pb> <engine.log> [min_ms (default 3)]
The trace's t0 is the browser process start (~0.1-0.2 s after the engine's "launched kind=renderer"
line), so the "launch+" column pairs a late line with trace slices within ±0.5 s only.
"""
import re
import sys
from collections import Counter
from datetime import datetime, timezone

from perfetto.trace_processor import TraceProcessor

trace_path, log_path = sys.argv[1], sys.argv[2]
min_ms = float(sys.argv[3]) if len(sys.argv) > 3 else 3.0
tp = TraceProcessor(trace=trace_path)

q = lambda sql: list(tp.query(sql))
print("threads named CrBrowserMain:")
for r in q("select utid, tid, thread.name as tname, upid, process.pid, process.name as pname from thread left join process using(upid) where thread.name = 'CrBrowserMain'"):
    print(f"  utid={r.utid} tid={r.tid} pid={r.pid} process={r.pname}")
t0 = q("select min(ts) as t0 from slice")[0].t0
print(f"trace t0 = {t0} ns; trace span {q('select (max(ts+dur)-min(ts))/1e9 as s from slice')[0].s:.1f} s")

rows = q(f"""
select s.ts, s.dur, s.name, s.category, t.tid, p.pid, p.name as pname,
       (select group_concat(key || '=' || coalesce(string_value, cast(int_value as text)), ' ') from args a where a.arg_set_id = s.arg_set_id and (a.key like '%posted_from%' or a.key like '%src%' or a.key like '%function%' or a.key like '%file%')) as src
from slice s join thread_track tt on s.track_id = tt.id join thread t using(utid) left join process p using(upid)
where t.name = 'CrBrowserMain' and s.depth = 0 and s.dur >= {int(min_ms * 1e6)}
order by s.ts""")
print(f"\nCrBrowserMain depth-0 slices >= {min_ms} ms: {len(rows)}")
names = Counter()
for r in rows:
    rel = (r.ts - t0) / 1e9
    print(f"  t+{rel:8.3f}s  {r.dur/1e6:7.2f} ms  pid {r.pid} {r.name}  [{r.category}]  {(r.src or '')[:160]}")
    names[(r.name, (r.src or '')[:120])] += 1
print("\nby name:")
for (n, s), c in names.most_common(40):
    print(f"  {c:4d}  {n}  {s}")

# children of the long slices: what ran inside
print("\ninside the long slices (children, top 30 by total time):")
kids = q(f"""
with longs as (
  select s.id, s.ts, s.dur from slice s join thread_track tt on s.track_id = tt.id join thread t using(utid)
  where t.name = 'CrBrowserMain' and s.depth = 0 and s.dur >= {int(min_ms * 1e6)})
select c.name, count(*) as n, sum(c.dur)/1e6 as total_ms, max(c.dur)/1e6 as max_ms
from slice c join longs l on c.parent_id = l.id group by c.name order by total_ms desc limit 30""")
for r in kids:
    print(f"  {r.n:5d}  {r.total_ms:8.1f} ms total  {r.max_ms:7.2f} ms max  {r.name}")

# late begin-frame lines on the launch clock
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
    longs = [((r.ts - t0) / 1e9, r.dur / 1e6, r.name) for r in rows]
    for t_utc, late_us, pump_us in late:
        rel = t_utc - launch
        near = [x for x in longs if abs(x[0] - rel) <= 0.5]
        print(f"  launch+{rel:8.3f}s late +{late_us/1000:.1f} ms pump took {pump_us} us -> " + ("; ".join(f"t+{x[0]:.3f}s {x[1]:.1f} ms {x[2]}" for x in near[:4]) or "-"))
