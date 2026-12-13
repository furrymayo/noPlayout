#!/usr/bin/env python3
"""Attribute each K2g in a show run to the work that blocked painting (ADR 0178, D-057).

Usage: k2g-attribute.py <results-folder>... [--md out.md] [--json out.json]

Reads `logs/app.log` (or `logs/app.log.gz`) of each kit results folder made with
`RUN-SHOW-API-DIAG.command` (or `show-kit.py --diag`): the engine's tracing lines, the output's
`PaintStall` lines and the renderers' `noplayout-renderer: diag ...` lines, which carry the
program page's `noplayout-diag` lines (load phases, long tasks, long animation frames, cadence)
and the renderer's own probe accounting. For every K2g it names the renderer, lists that
renderer's lines around the kill and gives a one-line verdict; it also tabulates long tasks,
paint cadence per renderer, every load, and the `vm.csv` memory samples when present.

Python 3.9, stdlib only (it runs from the kit on the show Mac). Timing numbers from an agent
shell on a Mac with timer coalescing are not evidence; the kit runs from a Terminal .command.
"""
import argparse
import calendar
import gzip
import json
import math
from pathlib import Path
import re
import statistics
import sys

ANSI = re.compile(r"\x1b\[[0-9;]*m")
TRACING = re.compile(r"^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(?:\.(\d+))?Z\s+(\w+)\s+(\S+?):?\s+(.*)$")
DIAG = re.compile(r"noplayout-renderer: diag ch (\S+) slot (\S+) (active|standby): (.*)$")
PAINTSTALL = re.compile(r"noplayout-output: PaintStall inc (\d+) probe (\d+): (.*)$")
AT = re.compile(r"@(\d+)\b")
RECV = re.compile(r" recv@(\d+)$")
FIELD = re.compile(r"(\S+?)=(\S+)")
PAGE_KINDS = ("page on", "load-start", "load-end", "longtask", "loaf", "cadence", "error")
RENDERER_KINDS = ("probe", "second", "ui-thread busy")
K2G_MESSAGE = "K2g: paints stopped reaching the ring"
RESTARTED = "renderer restarted (no paint for 250 ms)"
# The attribution rules (ADR 0178).
UNANSWERED_BEFORE_MS = 400
WINDOW_BEFORE_MS = 1500
WINDOW_AFTER_MS = 200
STALL_MS = 250
TASK_TABLE_MIN_MS = 250
TASK_COUNT_MIN_MS = 50


def strip_ansi(text):
    return ANSI.sub("", text)


def tracing_ms(groups):
    y, mo, d, h, mi, s, frac = groups
    base = calendar.timegm((int(y), int(mo), int(d), int(h), int(mi), int(s), 0, 0, 0)) * 1000
    return base + (int((frac or "0")[:3].ljust(3, "0")))


def read_log(folder):
    folder = Path(folder)
    for name in ("logs/app.log", "logs/app.log.gz", "app.log", "app.log.gz"):
        path = folder / name
        if path.is_file():
            if path.suffix == ".gz":
                with gzip.open(path, "rt", encoding="utf-8", errors="replace") as handle:
                    return [strip_ansi(line.rstrip("\n")) for line in handle]
            return [strip_ansi(line) for line in path.read_text(encoding="utf-8", errors="replace").splitlines()]
    raise FileNotFoundError("no logs/app.log or logs/app.log.gz in " + str(folder))


def fields(text):
    """`key=value` pairs; the last `during=`/`scripts=` style values stop at the next key."""
    out = {}
    for match in FIELD.finditer(text):
        out.setdefault(match[1], match[2])
    return out


def number(value, default=0.0):
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


class DiagLine:
    """One `noplayout-renderer: diag ...` line, placed on the wall clock by its own stamp."""

    def __init__(self, order, ch, slot, role, body):
        self.order, self.ch, self.slot, self.role = order, ch, slot, role
        self.recv_ms = None
        match = RECV.search(body)
        if match:
            self.recv_ms = int(match[1])
            body = body[:match.start()]
        self.body = body
        self.kind = next((k for k in PAGE_KINDS + RENDERER_KINDS if body.startswith(k)), "other")
        self.page = self.kind in PAGE_KINDS
        self.fields = fields(body)
        if self.kind == "loaf":
            # Script items carry one space each (`(fl <ms>)`), so the key=value scan stops short.
            match = re.search(r" scripts=(.*) during=", body)
            if match:
                self.fields["scripts"] = match[1]
        stamps = [int(m[1]) for m in AT.finditer(body)]
        # `probe N answered +x ms (probe @T)` and every other line stamp its own start/end.
        self.t_ms = stamps[-1] if stamps else self.recv_ms
        self.dur_ms = number(self.fields.get("dur"), 0.0) if self.kind in ("longtask", "loaf") else 0.0

    @property
    def renderer(self):
        return "ch %s slot %s" % (self.ch, self.slot)

    def overlaps(self, start_ms, end_ms):
        if self.t_ms is None:
            return False
        return self.t_ms < end_ms and start_ms < self.t_ms + self.dur_ms

    def __repr__(self):
        return "<%s %s %s @%s>" % (self.renderer, self.role, self.kind, self.t_ms)


class K2g:
    def __init__(self, order, t_ms, inc, probe_seq, channel):
        self.order, self.t_ms, self.inc, self.probe_seq, self.channel = order, t_ms, inc, probe_seq, channel
        self.channel_name = None
        self.paintstall = None
        self.renderer = None
        self.how = "no unanswered probe within %d ms before it and no renderer went silent" % UNANSWERED_BEFORE_MS


class Run:
    def __init__(self):
        self.k2gs = []
        self.diag = []
        self.other_restarts = []

    def renderers(self):
        seen = []
        for line in self.diag:
            if line.renderer not in seen:
                seen.append(line.renderer)
        return seen

    def lines_of(self, renderer):
        return [line for line in self.diag if line.renderer == renderer]


def parse(lines):
    run = Run()
    last_paintstall = None
    for order, line in enumerate(lines):
        diag = DIAG.search(line)
        if diag:
            run.diag.append(DiagLine(order, diag[1], diag[2], diag[3], diag[4]))
            continue
        stall = PAINTSTALL.search(line)
        if stall:
            last_paintstall = line[stall.start():]
            continue
        tracing = TRACING.match(line)
        if not tracing:
            continue
        message = tracing[10]
        if K2G_MESSAGE in message:
            f = fields(message)
            k2g = K2g(order, tracing_ms(tracing.groups()[:7]), f.get("inc"), f.get("probe_seq"), f.get("channel"))
            k2g.paintstall = last_paintstall
            run.k2gs.append(k2g)
        elif "health event" in message and RESTARTED in message:
            name = message.split("event=", 1)[1].split(" renderer restarted", 1)[0] if "event=" in message else None
            pending = [k for k in run.k2gs if k.channel_name is None]
            if pending:
                pending[-1].channel_name = name
            else:
                run.other_restarts.append((tracing_ms(tracing.groups()[:7]), name))
    return run


def attribute(run):
    """Name the renderer of each K2g: an `unanswered` line within 400 ms before it, else the
    renderer with no lines after the kill (the one that was killed)."""
    for k2g in run.k2gs:
        candidates = run.renderers()
        if k2g.channel is not None:
            same = [r for r in candidates if r.startswith("ch %s " % k2g.channel)]
            candidates = same or candidates
        hit = None
        for line in run.diag:
            if line.renderer in candidates and line.kind == "probe" and "unanswered" in line.body \
                    and line.t_ms is not None and k2g.t_ms - UNANSWERED_BEFORE_MS <= line.t_ms <= k2g.t_ms:
                hit = line
        if hit:
            k2g.renderer, k2g.how = hit.renderer, "probe unanswered %d ms before the kill" % (k2g.t_ms - hit.t_ms)
            continue
        silent = []
        for renderer in candidates:
            after = [l for l in run.lines_of(renderer) if l.t_ms is not None and l.t_ms > k2g.t_ms]
            if not after:
                silent.append(renderer)
        if len(silent) == 1:
            k2g.renderer, k2g.how = silent[0], "the only renderer with no lines after the kill"
        elif len(silent) > 1:
            k2g.how = "ambiguous: no lines after the kill from " + ", ".join(silent)
    return run.k2gs


def top_script(line):
    scripts = line.fields.get("scripts", "none")
    return scripts.split(";")[0] if scripts != "none" else "none"


def stall_window(k2g, lines):
    """[last paint, kill]: from the unanswered line's `last paint N ms ago`, else 250 ms."""
    for line in reversed(lines):
        if line.kind == "probe" and "unanswered" in line.body and line.t_ms is not None and line.t_ms <= k2g.t_ms:
            match = re.search(r"last paint (\d+) ms ago", line.body)
            if match:
                return line.t_ms - int(match[1]), k2g.t_ms
    return k2g.t_ms - STALL_MS, k2g.t_ms


def verdict(k2g, window_lines):
    start, end = stall_window(k2g, window_lines)
    tasks = [l for l in window_lines if l.kind in ("longtask", "loaf") and l.overlaps(start, end)]
    if tasks:
        longest = max(tasks, key=lambda l: l.dur_ms)
        text = "%s %.1f ms at @%d (stall window @%d..@%d) during=%s" % (
            longest.kind, longest.dur_ms, longest.t_ms, start, end, longest.fields.get("during", "none"))
        if longest.kind == "loaf":
            text += " top-script=%s" % top_script(longest)
        return text
    busy = [l.body for l in window_lines if l.kind == "ui-thread busy"]
    text = "no page long task in the window (stall window @%d..@%d)" % (start, end)
    if busy:
        text += "; renderer: " + " | ".join(busy)
    return text


def k2g_reports(run):
    reports = []
    for k2g in attribute(run):
        lines = run.lines_of(k2g.renderer) if k2g.renderer else []
        window = sorted([l for l in lines if l.t_ms is not None and k2g.t_ms - WINDOW_BEFORE_MS <= l.t_ms <= k2g.t_ms + WINDOW_AFTER_MS],
                        key=lambda l: (l.t_ms, l.order))
        reports.append({
            "at_ms": k2g.t_ms, "inc": k2g.inc, "probe_seq": k2g.probe_seq, "channel": k2g.channel,
            "channel_name": k2g.channel_name, "paintstall": k2g.paintstall, "renderer": k2g.renderer, "how": k2g.how,
            "lines": ["%+d ms %s %s" % (l.t_ms - k2g.t_ms, l.role, l.body) for l in window],
            "verdict": verdict(k2g, window) if k2g.renderer else "unattributed: " + k2g.how,
        })
    return reports


def long_tasks(run, reports):
    table, count = [], 0
    for line in run.diag:
        if line.kind not in ("longtask", "loaf") or line.t_ms is None:
            continue
        if line.dur_ms >= TASK_COUNT_MIN_MS:
            count += 1
        if line.dur_ms < TASK_TABLE_MIN_MS:
            continue
        owner = "-"
        for n, r in enumerate(reports, 1):
            if r["renderer"] == line.renderer and r["at_ms"] - WINDOW_BEFORE_MS <= line.t_ms <= r["at_ms"] + WINDOW_AFTER_MS:
                owner = "K2g #%d" % n
        table.append({"at_ms": line.t_ms, "renderer": line.renderer, "role": line.role, "kind": line.kind, "dur_ms": line.dur_ms,
                      "during": line.fields.get("during", "none"), "top_script": top_script(line) if line.kind == "loaf" else "-",
                      "k2g": owner})
    return table, count


def p90(values):
    if not values:
        return 0.0
    ordered = sorted(values)
    return ordered[max(0, math.ceil(0.9 * len(ordered)) - 1)]


def median(values):
    return statistics.median(values) if values else 0.0


def cadence(run):
    rows = []
    for renderer in run.renderers():
        active = [l for l in run.lines_of(renderer) if l.role == "active"]
        seconds = [l for l in active if l.kind == "second"]
        pages = [l for l in active if l.kind == "cadence"]
        paints = [number(re.search(r"paints (\d+)", l.body)[1]) for l in seconds if re.search(r"paints (\d+)", l.body)]
        probe_paints = [number(re.search(r"probe-paints (\d+)", l.body)[1]) for l in seconds if re.search(r"probe-paints (\d+)", l.body)]
        content = [number(re.search(r"content-paints (\d+)", l.body)[1]) for l in seconds if re.search(r"content-paints (\d+)", l.body)]
        ratios = [pp / p for p, pp in zip(paints, probe_paints) if p > 0]
        rafs = [number(l.fields.get("rafs")) for l in pages]
        mutated = [number(l.fields.get("mutated-frames")) for l in pages]
        if not seconds and not pages:
            continue
        rows.append({"renderer": renderer, "active_seconds": len(seconds),
                     "paints": (median(paints), p90(paints)), "probe_paints": (median(probe_paints), p90(probe_paints)),
                     "content_paints": (median(content), p90(content)), "probe_ratio": median(ratios) if ratios else None,
                     "cadence_windows": len(pages), "rafs": (median(rafs), p90(rafs)) if pages else None,
                     "mutated_frames": (median(mutated), p90(mutated)) if pages else None})
    return rows


def loads(run):
    starts = {}
    rows = []
    for line in run.diag:
        if line.kind == "load-start":
            starts[(line.renderer, line.fields.get("inst"), line.fields.get("gen"))] = line.fields
        elif line.kind == "load-end":
            f = line.fields
            start = starts.get((line.renderer, f.get("inst"), f.get("gen")), {})
            rows.append({"at_ms": line.t_ms, "renderer": line.renderer, "graphic": f.get("graphic", "-"), "inst": f.get("inst", "-"),
                         "cued": start.get("cued", "?"), "status": f.get("status", "?"), "import_first": f.get("import-first", "?"),
                         "manifest_ms": number(f.get("manifest")), "import_ms": number(f.get("import")),
                         "graphic_load_ms": number(f.get("graphic-load")), "total_ms": number(f.get("total")),
                         "first_raf": f.get("first-raf", "?")})
    return rows


def vm_summary(folder):
    path = Path(folder) / "logs" / "vm.csv"
    if not path.is_file():
        return None
    rows = [line.split(",") for line in path.read_text().splitlines()[1:] if line.strip()]
    if not rows:
        return {"samples": 0}
    cols = "utc_ms,page_size,free,active,inactive,wired,compressed,pageins,pageouts,swapins,swapouts".split(",")
    data = [dict(zip(cols, (int(v) for v in row))) for row in rows if len(row) == len(cols)]
    if not data:
        return {"samples": 0}
    page = data[0]["page_size"] or 16384
    mib = lambda pages: pages * page / 1048576.0
    return {"samples": len(data), "min_free_mib": mib(min(d["free"] for d in data)),
            "max_compressed_mib": mib(max(d["compressed"] for d in data)),
            "swapins_delta": data[-1]["swapins"] - data[0]["swapins"], "swapouts_delta": data[-1]["swapouts"] - data[0]["swapouts"],
            "pageouts_delta": data[-1]["pageouts"] - data[0]["pageouts"]}


def analyze_folder(folder):
    run = parse(read_log(folder))
    reports = k2g_reports(run)
    table, count = long_tasks(run, reports)
    return {"folder": Path(folder).name, "k2gs": reports, "other_restarts": run.other_restarts, "long_tasks": table,
            "long_tasks_50ms": count, "cadence": cadence(run), "loads": loads(run), "vm": vm_summary(folder),
            "diag_lines": len(run.diag), "renderers": run.renderers()}


def fmt(value):
    if value is None:
        return "-"
    text = "%.1f" % value if isinstance(value, float) else str(value)
    # Script items use `|` inside a value; keep the markdown table intact.
    return text.replace("|", "\\|")


def pair(value):
    return "-" if value is None else "%s / %s" % (fmt(value[0]), fmt(value[1]))


def table(headers, rows):
    out = ["| " + " | ".join(headers) + " |", "|" + "|".join("---" for _ in headers) + "|"]
    for row in rows:
        out.append("| " + " | ".join(fmt(v) for v in row) + " |")
    return "\n".join(out)


def render_markdown(results):
    out = []
    for r in results:
        out.append("# %s" % r["folder"])
        out.append("")
        out.append("%d K2g, %d diag lines from %s." % (len(r["k2gs"]), r["diag_lines"], ", ".join(r["renderers"]) or "no renderer"))
        if r["other_restarts"]:
            out.append("Other renderer restarts without a K2g line: %s." % ", ".join("@%d %s" % (t, n) for t, n in r["other_restarts"]))
        for n, k in enumerate(r["k2gs"], 1):
            out.append("")
            out.append("## K2g #%d @%d (%s, inc %s, probe %s)" % (n, k["at_ms"], k["channel_name"] or "channel %s" % k["channel"], k["inc"], k["probe_seq"]))
            out.append("")
            if k["paintstall"]:
                out.append("- PaintStall: `%s`" % k["paintstall"])
            out.append("- Renderer: %s (%s)" % (k["renderer"] or "unattributed", k["how"]))
            out.append("- **Verdict:** %s" % k["verdict"])
            out.append("")
            out.append("```")
            out.extend(k["lines"] or ["(no diag lines in the window)"])
            out.append("```")
        out.append("")
        out.append("## Long tasks of %d ms or more (%d of %d ms or more in all)" % (TASK_TABLE_MIN_MS, r["long_tasks_50ms"], TASK_COUNT_MIN_MS))
        out.append("")
        out.append(table(["at", "renderer", "role", "kind", "ms", "during", "top script", "K2g"],
                         [(t["at_ms"], t["renderer"], t["role"], t["kind"], t["dur_ms"], t["during"], t["top_script"], t["k2g"]) for t in r["long_tasks"]]))
        out.append("")
        out.append("## Cadence per renderer (active seconds only; median / p90)")
        out.append("")
        out.append(table(["renderer", "active s", "paints/s", "probe-paints/s", "content-paints/s", "probe-paints/paints", "rafs/10 s", "mutated-frames/10 s"],
                         [(c["renderer"], c["active_seconds"], pair(c["paints"]), pair(c["probe_paints"]), pair(c["content_paints"]),
                           "-" if c["probe_ratio"] is None else "%.2f" % c["probe_ratio"], pair(c["rafs"]), pair(c["mutated_frames"]))
                          for c in r["cadence"]]))
        out.append("")
        out.append("## Loads")
        out.append("")
        out.append(table(["at", "renderer", "graphic", "inst", "cued", "status", "import-first", "import ms", "graphic-load ms", "total ms", "first-raf"],
                         [(l["at_ms"], l["renderer"], l["graphic"], l["inst"], l["cued"], l["status"], l["import_first"], l["import_ms"],
                           l["graphic_load_ms"], l["total_ms"], l["first_raf"]) for l in r["loads"]]))
        out.append("")
        vm = r["vm"]
        if vm is None:
            out.append("No `logs/vm.csv` (run without `--diag`).")
        elif not vm.get("samples"):
            out.append("`logs/vm.csv` has no samples.")
        else:
            out.append("## Memory (vm.csv, %d samples)" % vm["samples"])
            out.append("")
            out.append("- min free %.0f MiB, max compressed %.0f MiB" % (vm["min_free_mib"], vm["max_compressed_mib"]))
            out.append("- swapins %+d, swapouts %+d, pageouts %+d over the run" % (vm["swapins_delta"], vm["swapouts_delta"], vm["pageouts_delta"]))
        out.append("")
    return "\n".join(out)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("folders", nargs="+", type=Path)
    p.add_argument("--md", type=Path)
    p.add_argument("--json", type=Path)
    a = p.parse_args(argv)
    results = [analyze_folder(folder) for folder in a.folders]
    text = render_markdown(results)
    print(text)
    if a.md:
        a.md.write_text(text + "\n")
    if a.json:
        a.json.write_text(json.dumps(results, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
