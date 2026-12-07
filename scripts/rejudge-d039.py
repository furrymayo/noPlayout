#!/usr/bin/env python3
"""Re-judge kit rows under D-039/D-040/D-042/D-044 from their report.json, or exactly from
frames.csv (card t_39294c1e).

The judge (crates/noplayout-oracle/src/analyze.rs, `pair_events`) pairs each hold (Δn 0; holds
within the window extend one event) with the frames that bring the lag back: the event is matched
at the first frame, within D039_CATCH_UP_WINDOW judged frames of the last held slot, where the net
lag return across the window is back to the pre-event level within P/4 (D-042: the sum of every
frame's Δlag from the first held slot — or from the one late-stamped Δn 1 frame right before it,
P/4 < |Δlag| < P, when the frames from the hold on do not return by themselves). A Δn ≥ 2 skip in a
matched window is paired only if the window's skips together dropped no more than the slots held.
On the D-038 first-air row (mode A, 60000/1001, first air, macOS arm64 judge) the skips check is
"0 unpaired skips" (D-039) and the lag band is judged with the frames of each matched event left
out (D-040: lead frame and held slots up to the frame the lag is back on), and the step-error
count is judged with a counted event's own step errors left out (D-044: stepErrors −
stepErrorsInEvents; a step error outside an event still fails the row). Every other row is
judged as written in §5.5.

Row identity (ADR 0110, mirrors `Spec::first_air_row`): the exception applies only when the row is
known to be exactly 1920 x 1080. The geometry is read from the report's `receiver.width/height`
(S1b rows) and checked against the row label's `<height>p` when there is one (a row labelled 2160p
that received 1080 frames is NOT the row: the two disagree, so the identity is unknown); a dump-path
row (S1a) has no geometry in its report and takes the label's. Unknown geometry refuses the
exception and the row is judged as written. Round-3 amendment: every identity observation must
agree — the receiver's `resolutionOk`/`frameRateOk`, its observed `rateNum/rateDen` against the
judged rate, and the geometry and rate named by every label (the row's and the file's); any
conflict withholds the exception and fails `resolution`/`frameRate`/`rowIdentity` from the
observations, whatever the report's own failure list says (`row_identity`). Round-4 amendment:
the row's `requestedSize`/`receivedSize` (ADR 0111) and the kit's `invalid`, the receiver's alpha
reference size/rate, an unsupported or malformed raster/size (`1440p`, `0x0`: an explicit unknown,
never read as unlabelled) and an explicit mode token in the kit's label grammar (`1080p59.94 B`,
`s1b-1080p50-A-qos`) against the row's mode are reconciled too (`identity_evidence`); a received
size that is not the requested one also fails `resolution`. `first_air` is the report's `repeatBar` when present
(`d038FirstAir`; a `zero` bar was not a first-air judgment); reports older than ADR 0104 have no
bar and are taken as the first-air kit rows they were. The judge host is the kit's reference
mini (macOS arm64) for every row this script is used on; it is not re-derived here.
`--self-test` runs the predicate's checks and exits.

Reports written before those rules carry every lag step (first 64; the runs here have ≤ 20), every
skip index, the whole-row and between-steps bands and the eight frames furthest from the median
lag, which is enough to:
  - apply the pairing (every hold, catch-up and late stamp is a lag step > P/4, so all are listed;
    frames with a smaller step are not, so a sum here can differ from the judge's by less than P/4
    per missing frame — the exact answer is the frames.csv path below);
  - give a LOWER BOUND for the D-040 band: the between-steps band (segments split at every step,
    so no segment contains an event's frames) and the largest |deviation| among the worst frames
    that are not an event's frame (the median frame is itself a non-event frame).
With the row's `frames.csv` (written by the kit since 57b9fcd: frame, tcUs, n, sUs, lagUs per
judged frame) the pairing, the step errors and the between-events band are computed exactly.

Usage:
  rejudge-d039.py <kit results json> [--md] [--all-rows] [--frames-dir <run results dir>]
      Rows come from `s1a` (m1-timing), `s1b` (m2-timing) or `rows` (s1b-rows) in the file. Only
      mode A 60000/1001 rows change bar; `--all-rows` prints the others too (verdict unchanged).
      `--frames-dir`: the kit run folder holding the per-row dirs (`s1b-<label>-<mode>-<variant>`,
      `-2`, `-3`… for a repeated name, in run order); rows with a frames.csv are judged exactly.
  rejudge-d039.py --report <report.json> --mode A --rate 60000/1001 [--frames <frames.csv>] [--md]
      [--label <name>]
      One bare report (a trace row, a hand run). Its geometry is the report's `receiver` object
      or the label's `<height>p`; without either the D-038 exception is withheld.
  rejudge-d039.py --self-test
"""
import csv
import json
import os
import re
import sys

WINDOW = 4  # D039_CATCH_UP_WINDOW
LEAD = 1  # D042_LEAD_FRAMES
TOL_PERIODS = 0.25  # D042_RETURN_TOLERANCE_PERIODS
CAP_PER_10_MIN = 3
SLOTS_PER_10_MIN = 35_964
RATE_OF = {"25": "25/1", "29.97": "30000/1001", "50": "50/1", "59.94": "60000/1001", "60000": "60000/1001"}
FIRST_AIR_ROW_SIZE = (1920, 1080)  # analyze::FIRST_AIR_ROW_SIZE
REFERENCE_JUDGE_HOST = "macos-arm64"  # analyze::Spec::JUDGE_IS_MACOS_ARM64
SIZE_OF_LINES = {720: (1280, 720), 1080: (1920, 1080), 2160: (3840, 2160)}


# The kit's label grammar (scripts/m2-timing.command, m1-timing.command; round-4 amendment): a
# format token `<lines>p[<rate>]` (`1080p59.94`, `2160p50`, `1080p60000`), optionally followed by
# a mode token — one capital letter standing alone after a single ` `, `_` or `-` — as in the
# row label `1080p59.94`, the display label `S1b 1080p59.94 A tc-pacer+pin` and the row dir /
# s1b-rows name `s1b-2160p50-A-qos`. Nothing else in a label is read: descriptive text
# (`reference run …`, variants, file names) asserts no identity.
FORMAT_TOKEN = re.compile(r"(?<!\d)(\d+)p(\d+(?:\.\d+)?)?(?![A-Za-z\d])")
MODE_AFTER_FORMAT = re.compile(r"[ _-]([A-Z])(?=[ _-]|$)")
# ADR 0111: the kit's `requestedSize` / `receivedSize` are `<w>x<h>`, lowercase x, nothing else.
SIZE_TOKEN = re.compile(r"(\d+)x(\d+)")
MODES = ("A", "B")


def label_formats(label):
    """[(lines, rate token or None, mode token or None)] for every format token in a label."""
    label = label or ""
    out = []
    for m in FORMAT_TOKEN.finditer(label):
        mode = MODE_AFTER_FORMAT.match(label, m.end())
        out.append((int(m.group(1)), m.group(2), mode.group(1) if mode else None))
    return out


def label_geometry(label):
    """`1080p59.94` / `s1b-2160p50-A-qos` / `S1b 1080p60000 A tc-pacer+pin` → (w, h); None when
    the label names no raster; `"?<lines>p"` for a raster this tool does not know (`1440p`):
    an explicit unknown geometry, never equal to a real size and never read as unlabelled."""
    f = label_formats(label)
    if not f:
        return None
    return SIZE_OF_LINES.get(f[0][0], f"?{f[0][0]}p")


def label_rate(label):
    """The rate a label names (`1080p59.94` → 60000/1001), None when it names none, and
    `"?<token>"` for a rate token this tool does not know (never equal to a real rate, so an
    unknown rate label contradicts rather than confirms)."""
    f = [r for _l, r, _m in label_formats(label) if r]
    if not f:
        return None
    return RATE_OF.get(f[0], "?" + f[0])


def label_mode(label):
    """The mode a label names in the kit grammar (`1080p59.94 B`, `s1b-1080p50-A-qos`), None when
    it names none, `"?<letter>"` for a mode token that is neither A nor B."""
    f = [md for _l, _r, md in label_formats(label) if md]
    if not f:
        return None
    return f[0] if f[0] in MODES else "?" + f[0]


def parse_size(value):
    """A kit size string → (w, h), or `"?<value>"` (explicit but unknown: malformed, empty, 0x0)."""
    if isinstance(value, str):
        m = SIZE_TOKEN.fullmatch(value)
        if m and int(m.group(1)) > 0 and int(m.group(2)) > 0:
            return (int(m.group(1)), int(m.group(2)))
    return f"?{value!r}"


def receiver_size(rx):
    w, h = rx.get("width"), rx.get("height")
    if isinstance(w, int) and isinstance(h, int) and not isinstance(w, bool) and w > 0 and h > 0:
        return (w, h)
    return f"?{w!r}x{h!r}"


def show_geometry(g):
    return f"{g[0]}x{g[1]}" if isinstance(g, tuple) else f"unknown {g[1:]}"


def identity_evidence(row, rep, label, rate):
    """Every identity assertion present for a row, reconciled (ADR 0110; round-3 and round-4
    amendments, R4). Returns dict(geometry, conflicts, unknown, size_mismatch).

    Read, when present (an absent field is never invented; `receivedSize: null` is the kit's
    \"nothing received\" and is absent):
      - the receiver's geometry (`receiver.width/height`), its `resolutionOk` / `frameRateOk`
        flags and its observed rate (`rateNum/rateDen`) against the judged rate;
      - the receiver's alpha reference (`receiver.alphaRoundTripReference.size` / `.rate`);
      - the row's `requestedSize` / `receivedSize` (ADR 0111) and the kit's `invalid` verdict;
      - every label (the row's and the file's) in the kit grammar: raster, rate and mode token,
        the mode against the row's `mode`.
    A malformed or unsupported size/raster (`1440p`, `3840X2160x`, `0x0`) is an explicit unknown:
    it withholds the exception on its own and contradicts any other geometry. Geometry is returned
    only when nothing conflicts and every geometry assertion is the same known size; otherwise
    None (unknown or contradictory: strict). `size_mismatch`: a received size differs from
    `requestedSize` (the kit's ADR 0111 geometry mismatch; `resolution` fails)."""
    rx = rep.get("receiver") or {}
    conflicts, geometries = [], []
    if rx.get("resolutionOk") is False:
        conflicts.append("receiver resolutionOk false")
    if rx.get("frameRateOk") is False:
        conflicts.append("receiver frameRateOk false")
    if "rateNum" in rx and "rateDen" in rx and f"{rx['rateNum']}/{rx['rateDen']}" != rate:
        conflicts.append(f"received rate {rx['rateNum']}/{rx['rateDen']} is not {rate}")
    if "width" in rx or "height" in rx:
        geometries.append(("received", receiver_size(rx)))
    ref = rx.get("alphaRoundTripReference")
    if isinstance(ref, dict):
        if "size" in ref:
            geometries.append(("alpha reference", parse_size(ref["size"])))
        if "rate" in ref and RATE_OF.get(ref["rate"], ref["rate"]) != rate:
            conflicts.append(f"alpha reference rate {ref['rate']} is not {rate}")
    requested = None
    for field in ("requestedSize", "receivedSize"):
        if row.get(field) is not None:
            g = parse_size(row[field])
            geometries.append((field, g))
            if field == "requestedSize":
                requested = g
    if row.get("invalid") is not None:
        conflicts.append(f"kit marked the row invalid ({row['invalid']})")
    modes = [("row mode", row["mode"])] if row.get("mode") is not None else []
    for name in (row.get("label"), label):
        for lines, r, md in label_formats(name):
            geometries.append((f"label {name!r}", SIZE_OF_LINES.get(lines, f"?{lines}p")))
            r = RATE_OF.get(r, "?" + r) if r else None
            if r and r != rate:
                conflicts.append(f"label {name!r} names rate {r.lstrip('?')}, not {rate}")
            if md:
                modes.append((f"label {name!r}", md if md in MODES else "?" + md))
    if len({md for _, md in modes}) > 1:
        conflicts.append("mode evidence disagrees: " + ", ".join(f"{w} {md.lstrip('?')}" for w, md in modes))
    if len({g for _, g in geometries}) > 1:
        conflicts.append("geometry evidence disagrees: " + ", ".join(f"{w} {show_geometry(g)}" for w, g in geometries))
    unknown = [f"{w} {show_geometry(g)}" for w, g in geometries if not isinstance(g, tuple)]
    received = [g for w, g in geometries if w in ("received", "receivedSize")]
    size_mismatch = requested is not None and any(g != requested for g in received)
    known = {g for _, g in geometries}
    geometry = next(iter(known)) if len(known) == 1 and not unknown and not conflicts else None
    return dict(geometry=geometry, conflicts=conflicts, unknown=unknown, size_mismatch=size_mismatch)


def row_identity(row, rep, label, rate):
    """(geometry, conflicts) of `identity_evidence`: the row's judged geometry (None when unknown
    or contradictory: strict) and every identity conflict."""
    e = identity_evidence(row, rep, label, rate)
    return e["geometry"], e["conflicts"]


def row_geometry(row, rep, label, rate="60000/1001"):
    """The row's judged geometry, or None when unknown or contradictory (ADR 0110)."""
    return row_identity(row, rep, label, rate)[0]


def first_air_row(mode, rate, geometry, first_air=True, judge_host=REFERENCE_JUDGE_HOST):
    """Mirror of `Spec::first_air_row`: first air, exactly 1920 x 1080, mode A, 60000/1001, judged
    on macOS arm64."""
    return (
        bool(first_air)
        and judge_host == REFERENCE_JUDGE_HOST
        and geometry == FIRST_AIR_ROW_SIZE
        and mode == "A"
        and rate == "60000/1001"
    )


def self_test():
    hd, uhd = (1920, 1080), (3840, 2160)
    assert first_air_row("A", "60000/1001", hd)
    assert not first_air_row("A", "60000/1001", uhd), "UHD must be strict"
    assert not first_air_row("A", "60000/1001", None), "unknown geometry must be strict"
    assert not first_air_row("B", "60000/1001", hd)
    assert not first_air_row("A", "50/1", hd)
    assert not first_air_row("A", "60000/1001", hd, first_air=False)
    assert label_geometry("1080p59.94") == hd and label_geometry("s1b-2160p50-A-qos") == uhd
    assert label_geometry("S1b 1080p60000 A tc-pacer+pin") == hd and label_geometry("trace-row-2") is None
    rx = {"receiver": {"width": 1920, "height": 1080}}
    assert row_geometry({"label": "1080p60000"}, rx, "") == hd
    assert row_geometry({"label": "2160p59.94"}, rx, "") is None, "label and frames disagree → unknown"
    assert row_geometry({}, rx, "report.json") == hd, "received geometry alone is enough"
    assert row_geometry({"label": "2160p59.94"}, {}, "") == uhd, "a dump row takes the label's"
    assert row_geometry({}, {}, "report.json") is None
    # Round-3 amendment (R4): every identity flag, observed rate and label must agree.
    rx_ok = {"receiver": {"width": 1920, "height": 1080, "rateNum": 60000, "rateDen": 1001,
                          "resolutionOk": True, "frameRateOk": True}}
    assert row_identity({}, rx_ok, "d043-report.json", "60000/1001") == (hd, [])
    for mutate in ({"resolutionOk": False}, {"frameRateOk": False}, {"rateNum": 50, "rateDen": 1}):
        v = {"receiver": dict(rx_ok["receiver"], **mutate)}
        g, c = row_identity({}, v, "", "60000/1001")
        assert g is None and c, mutate
    g, c = row_identity({"label": "1080p59.94"}, rx_ok, "x-2160p59.94", "60000/1001")
    assert g is None and c, "two labels that disagree are contradictory even with a resolved row label"
    for lbl in ("1080p50", "1080p60", "1080p29.97"):
        g, c = row_identity({"label": lbl}, rx_ok, "", "60000/1001")
        assert g is None and c, f"label {lbl} names another rate"
    assert label_rate("S1b 1080p60000 A tc-pacer+pin") == "60000/1001" and label_rate("trace-row-2") is None
    # Round-4 amendment (R4): sizes, unsupported rasters and labelled modes are identity too.
    assert label_geometry("1440p59.94") == "?1440p", "an unsupported raster is explicit unknown, not unlabelled"
    assert label_mode("S1b 1080p59.94 B A probe") == "B" and label_mode("s1b-2160p50-A-qos") == "A"
    assert label_mode("1080p59.94 tc-pacer+pin") is None and label_mode("reference run B") is None
    assert label_mode("S1b 1080p59.94 Bravo") is None and label_mode("1080p59.94 C") == "?C"
    assert parse_size("1920x1080") == hd and all(
        isinstance(parse_size(v), str) for v in ("0x0", "3840X2160x", "", "1920 x 1080", None))
    row_hd = {"mode": "A", "label": "1080p59.94", "requestedSize": "1920x1080", "receivedSize": "1920x1080"}
    assert row_identity(row_hd, rx_ok, "S1b 1080p59.94 A probe", "60000/1001") == (hd, [])
    for mutate in ({"requestedSize": "3840x2160"}, {"receivedSize": "3840x2160"}, {"label": "1440p59.94"},
                   {"label": "1080p59.94 B"}, {"receivedSize": "0x0"}, {"invalid": "geometry mismatch"}):
        g, c = row_identity(dict(row_hd, **mutate), rx_ok, "", "60000/1001")
        assert g is None and c, mutate
    e = identity_evidence({"label": "1440p59.94"}, {}, "", "60000/1001")
    assert e["geometry"] is None and not e["conflicts"] and e["unknown"], "unknown alone withholds"
    assert identity_evidence(dict(row_hd, requestedSize="3840x2160"), rx_ok, "", "60000/1001")["size_mismatch"]
    print("rejudge-d039.py: self-test ok (first-air row predicate, ADR 0110)")


def pair_events(seq, period_ms):
    """Mirror analyze::pair_events (D-039/D-042) over `seq` = sorted [(frame, Δn, Δlag ms)].

    From a report the sequence is sparse (lag steps + skips); from frames.csv it is every judged
    pair. A skip with no lag step (a wrong-tc frame excluded from the lag, or a Δn ≥ 2 whose lag
    did not move: a pacer slot skip or an NDI send-path drop) is unpaired unless a hold's window
    returns through it.
    """
    tol = period_ms * TOL_PERIODS
    events, unpaired = [], []
    open_ = None  # dict(i, last_held, hold_sum, lead, tail)
    prev = None  # the previous pair
    consumed = None  # last frame whose Δlag a matched event used

    def close(o):
        for tj, tdn, tdlag in o["tail"]:
            if tdn >= 2:
                unpaired.append((tj, tdn, tdlag))

    for j, dn, dlag in seq:
        if open_ and j - open_["last_held"] > WINDOW:
            close(open_)
            open_ = None
        if dn == 0:
            if open_:
                events[open_["i"]]["held_slots"] += 1
                open_["hold_sum"] += dlag
                open_["last_held"] = j
            else:
                lead = None
                if (
                    prev
                    and j - prev[0] <= LEAD
                    and prev[1] == 1
                    and tol < abs(prev[2]) < period_ms
                    and (consumed is None or prev[0] > consumed)
                ):
                    lead = (prev[0], prev[2])
                events.append(dict(hold_at=j, held_slots=1, lead_at=None, catch_up_at=[], matched=False))
                open_ = dict(i=len(events) - 1, last_held=j, hold_sum=dlag, lead=lead, tail=[])
            prev = (j, dn, dlag)
            continue
        if not open_:
            if dn >= 2:
                unpaired.append((j, dn, dlag))
        else:
            open_["tail"].append((j, dn, dlag))
            strict = open_["hold_sum"] + sum(t[2] for t in open_["tail"])
            lead = None
            if abs(strict) > tol and open_["lead"] and abs(strict + open_["lead"][1]) <= tol:
                lead = open_["lead"]
            if abs(strict) <= tol or lead:
                dropped = sum(max(t[1] - 1, 0) for t in open_["tail"])
                e = events[open_["i"]]
                if dropped <= e["held_slots"]:
                    e["lead_at"] = lead[0] if lead else None
                    returned = -(lead[1] if lead else 0.0)
                    for tj, tdn, tdlag in open_["tail"]:
                        returned -= tdlag
                        if tdn >= 2 or tdlag < -tol or tj == j:
                            e["catch_up_at"].append((tj, tdn, max(0, round(returned / period_ms))))
                    e["matched"] = True
                    consumed = j
                else:
                    close(open_)  # over-catch-up: the lag is back but a skip dropped more than was held
                open_ = None
        prev = (j, dn, dlag)
    if open_:
        close(open_)
    return events, unpaired


def event_frames(events):
    """Frames inside a matched event (lead frame or first held slot up to, not including, the
    frame the lag is back on): out of the D-040 band."""
    out = set()
    for e in events:
        if e["matched"] and e["catch_up_at"]:
            out.update(range(e["lead_at"] if e["lead_at"] is not None else e["hold_at"], e["catch_up_at"][-1][0]))
    return out


def band_lower_bound(rep, events):
    """ms: max(between-steps band, largest |deviation| of a non-event frame among lagWorst)."""
    held = event_frames(events)
    worst = [abs(dev) for at, dev in rep.get("lagWorst", []) if at not in held]
    return max(rep.get("lagBandBetweenStepsMs", 0.0), max(worst, default=0.0))


def read_frames(path):
    """frames.csv → [(frame, tcUs, n, sUs, lagUs) or (frame, tcUs, None, None, None)].

    The sidecar gained a sixth column, `arrivalUs` (the receiver's clock at arrival, there to
    place `arrivalGaps` in time); it is not part of the pacing judge and is ignored here."""
    out = []
    with open(path, newline="") as f:
        r = csv.reader(f)
        head = next(r)
        assert head[:5] == ["frame", "tcUs", "n", "sUs", "lagUs"], f"{path}: unexpected header {head}"
        for row in r:
            j, tc, n, s, lag = row[:5]
            if n == "":
                out.append((int(j), int(tc), None, None, None))
            else:
                out.append((int(j), int(tc), int(n), float(s), float(lag)))
    return out


def exact(frames, period_ms, tc_ok_us=1.0):
    """The judge's pacing counters from the per-frame sidecar: pairs, pairing, step errors, bands."""
    period_us = period_ms * 1000.0
    bad_tc = [False] * len(frames)
    for j in range(1, len(frames)):
        if abs((frames[j][1] - frames[j - 1][1]) - period_us) > tc_ok_us:
            bad_tc[j] = True
    seq, step_error_at, repeats, skips = [], [], 0, 0
    for j in range(1, len(frames)):
        a, b = frames[j - 1], frames[j]
        if a[2] is None or b[2] is None:
            continue
        dn = b[2] - a[2]
        ds = (b[3] - a[3]) / 1000.0
        dlag = (b[4] - a[4]) / 1000.0
        seq.append((j, dn, dlag))
        if dn == 0:
            repeats += 1
        elif dn >= 2:
            skips += 1
        if dn >= 1 and abs(ds - dn * period_ms) > period_ms / 4:
            step_error_at.append(j)
    events, unpaired = pair_events(seq, period_ms)
    in_event = event_frames(events)
    lags = [frames[j][4] / 1000.0 for j in range(len(frames)) if not bad_tc[j] and frames[j][2] is not None]
    between = [
        frames[j][4] / 1000.0 for j in range(len(frames)) if not bad_tc[j] and frames[j][2] is not None and j not in in_event
    ]
    own = {e["lead_at"] for e in events if e["lead_at"] is not None}
    own.update(at for e in events for at, _d, _m in e["catch_up_at"])
    return dict(
        seq=seq,
        events=events,
        unpaired=unpaired,
        repeats=repeats,
        skips=skips,
        band=max(lags) - min(lags) if lags else 0.0,
        between=max(between) - min(between) if between else 0.0,
        step_errors=len(step_error_at),
        step_errors_in_events=sum(1 for j in step_error_at if j in own),
    )


PACING_CHECKS = ("repeats", "skips", "lagBand", "stepErrors")


def strict_pacing_fails(mode, rate, rep, ex, frames):
    """The pacing checks judged as written in §5.5 (no D-038/D-039/D-040/D-044 exception), from
    the frames.csv counters when there are some, else the report's raw counters: 0 repeats, the
    whole-row lag band within the limit, every step error counted, and mode A 0 skips (mode B at
    a fractional rate: ≤ frames/1000 + 1 skips, each Δn 2, ≥ 900 frames apart; else 0). Anything
    the report cannot decide fails (`skips?`), never passes."""
    _num, den = (int(x) for x in rate.split("/")) if "/" in rate else (int(rate), 1)
    limit = rep["lagBandLimitMs"]
    repeats = ex["repeats"] if ex else rep["repeats"]
    skips = ex["skips"] if ex else rep["skips"]
    band = ex["band"] if ex else rep["lagBandMs"]
    step_errors = ex["step_errors"] if ex else rep.get("stepErrors", 0)
    out = []
    if repeats > 0:
        out.append("repeats")
    if step_errors > 0:
        out.append("stepErrors")
    if band > limit + 0.001:
        out.append("lagBand")
    if mode == "B" and den != 1:
        at = sorted(rep.get("skipAt", []))
        dn = {s["at"]: s["dn"] for s in rep.get("lagSteps", [])}
        if ex:
            dn = {j: d for j, d, _ in ex["seq"]}
        known = all(j in dn for j in at)
        ok = skips <= -(-frames // 1000) + 1 and all(b - a >= 900 for a, b in zip(at, at[1:]))
        if not ok:
            out.append("skips")
        elif not known or len(at) != skips:
            out.append("skips?")
        elif any(dn[j] != 2 for j in at):
            out.append("skips")
    elif skips > 0:
        out.append("skips")
    return out


def rejudge(row, rep, label, frames_csv=None, judge_host=None):
    mode, rate = row.get("mode"), RATE_OF.get(row.get("rate"), row.get("rate"))
    num, den = (int(x) for x in rate.split("/")) if "/" in rate else (int(rate), 1)
    period_ms = den / num * 1000.0
    frames = rep.get("frames", 0)
    identity = identity_evidence(row, rep, label, rate)
    geometry, conflicts = identity["geometry"], identity["conflicts"]
    first_air = rep.get("repeatBar", "d038FirstAir") == "d038FirstAir"
    is_d038 = first_air_row(mode, rate, geometry, first_air, judge_host or REFERENCE_JUDGE_HOST)
    steps = rep.get("lagSteps", [])
    assert rep.get("lagStepsTotal", len(steps)) == len(steps), f"{label}: lag steps truncated at 64"
    limit = rep["lagBandLimitMs"]
    cap = CAP_PER_10_MIN * max(1, -(-frames // SLOTS_PER_10_MIN)) if is_d038 else 0
    ex = None
    if frames_csv and os.path.exists(frames_csv):
        ex = exact(read_frames(frames_csv), period_ms)
        assert ex["repeats"] == rep["repeats"] and ex["skips"] == rep["skips"], (
            f"{label}: frames.csv counts (repeats {ex['repeats']}, skips {ex['skips']}) differ from the report "
            f"({rep['repeats']}, {rep['skips']})"
        )
        events, unpaired = ex["events"], ex["unpaired"]
        lo, exact_band = ex["between"], True
        step_errors_in_events = ex["step_errors_in_events"]
    else:
        seq = {s["at"]: (s["dn"], s["deltaMs"]) for s in steps}
        for j in rep.get("skipAt", []):
            seq.setdefault(j, (2, 0.0))
        events, unpaired = pair_events([(j,) + seq[j] for j in sorted(seq)], period_ms)
        lo, exact_band = band_lower_bound(rep, events), False
        # Step errors on an event's own frames (lead, catch-ups), as the judge's stepErrorsInEvents
        # counts them: Δs = tcPeriods·P − Δlag; a step error is |Δs − Δn·P| > P/4.
        by_at = {s["at"]: s for s in steps}
        own = {e["lead_at"] for e in events if e["lead_at"] is not None}
        own.update(at for e in events for at, _d, _m in e["catch_up_at"])
        step_errors_in_events = 0
        for at in own:
            s = by_at.get(at)
            if s is None:
                continue
            ds = s["tcPeriods"] * period_ms - s["deltaMs"]
            if s["dn"] >= 1 and abs(ds - s["dn"] * period_ms) > period_ms / 4:
                step_errors_in_events += 1
    paired = rep["skips"] - len(unpaired)
    fails_before = list(rep.get("failures", []))
    step_errors = rep.get("stepErrors", 0)
    # D-044: on the D-038 row a counted event's own step errors are the event, not counted again.
    step_errors_judged = step_errors - step_errors_in_events if is_d038 else step_errors
    if is_d038:
        fails = [f for f in fails_before if f not in ("repeats", "skips", "lagBand", "stepErrors")]
        if rep["repeats"] > cap:
            fails.append("repeats")
        if unpaired:
            fails.append("skips")
        if step_errors_judged > 0:
            fails.append("stepErrors")
        if exact_band:
            if lo > limit + 0.001:
                fails.append("lagBand")
        elif not any(e["matched"] for e in events):
            # No matched event: no frame is left out, so the between-events band is the
            # whole-row band, which the report carries exactly.
            lo, exact_band = rep["lagBandMs"], True
            if lo > limit + 0.001:
                fails.append("lagBand")
        elif lo > limit + 0.001:
            fails.append("lagBand")
        else:
            fails.append("lagBand?")  # not decidable from the report: needs frames.csv
    else:
        # Judged as written (PLAN §5.5), recomputed from the observations — never the report's
        # own failure list, which a relaxed (D-038) judgment of the same report may have trimmed
        # (re-review round 2, R4). The other checks do not depend on the bar and are kept.
        fails = [f for f in fails_before if f not in PACING_CHECKS]
        fails += strict_pacing_fails(mode, rate, rep, ex, frames)
        # The identity checks too are recomputed from the observations, never taken from the
        # report's own failure list (round-3 amendment, R4): a contradicting receiver flag or
        # observed rate fails the row even if an inconsistent list omits it, and a row whose
        # identity evidence contradicts itself cannot be credited as any row.
        rx = rep.get("receiver") or {}
        observed_rate = f"{rx['rateNum']}/{rx['rateDen']}" if "rateNum" in rx and "rateDen" in rx else None
        identity_fails = [
            ("resolution", rx.get("resolutionOk") is False or identity["size_mismatch"]),
            ("frameRate", rx.get("frameRateOk") is False or (observed_rate is not None and observed_rate != rate)),
            ("rowIdentity", bool(conflicts)),
        ]
        fails += [f for f, bad in identity_fails if bad and f not in fails]
        lo, exact_band = (ex["band"] if ex else rep["lagBandMs"]), True
    if fails:
        verdict = "FAIL" if "lagBand?" not in fails or len(fails) > 1 else "undecided (needs frames.csv)"
    else:
        verdict = "PASS (partial, D-038)" if is_d038 and rep["repeats"] > 0 else "PASS"
    notes = []
    if mode == "A" and rate == "60000/1001" and not is_d038:
        why = "not a first-air judgment (repeatBar zero)" if not first_air else (
            f"judge host {judge_host} is not {REFERENCE_JUDGE_HOST}"
            if (judge_host or REFERENCE_JUDGE_HOST) != REFERENCE_JUDGE_HOST
            else "identity contradicts itself: " + "; ".join(conflicts) if conflicts
            else "geometry unknown (" + "; ".join(identity["unknown"]) + ")" if identity["unknown"]
            else "geometry unknown" if geometry is None else f"geometry {geometry[0]}x{geometry[1]}"
        )
        notes.append(f"D-038 exception withheld (ADR 0110): {why}; judged as written (pacing recomputed)")
    for e in events:
        c = "; ".join(f"@{a} dn {d} back {m}" for a, d, m in e["catch_up_at"]) or f"none within {WINDOW}"
        lead = f" (lead @{e['lead_at']})" if e["lead_at"] is not None else ""
        notes.append(f"hold @{e['hold_at']} x{e['held_slots']}{lead} → catch-up {c} → {'matched' if e['matched'] else 'UNMATCHED'}")
    for j, dn, dlag in unpaired:
        notes.append(f"unpaired skip @{j} dn {dn} Δlag {dlag:+.1f} ms" + (" (no lag step: wrong-tc frame or send-side drop)" if dlag == 0.0 else ""))
    return dict(
        label=label, variant=row.get("variant", ""), d038=is_d038, geometry=geometry, frames=frames,
        a5994=mode == "A" and rate == "60000/1001",
        repeats=rep["repeats"], cap=cap, skips=rep["skips"], paired=paired, unpaired=len(unpaired),
        events=len(events), matched=sum(1 for e in events if e["matched"]),
        band=rep["lagBandMs"], between_steps=rep.get("lagBandBetweenStepsMs"), lo=lo, exact=exact_band, limit=limit,
        step_errors=step_errors, step_errors_in_events=step_errors_in_events, step_errors_judged=step_errors_judged,
        tc=rep.get("timecodeErrors"),
        fails_before=fails_before, fails=fails, pass_before=rep.get("pass"), verdict=verdict, notes=notes,
    )


def load_rows(d, frames_dir=None):
    """[(label, row, report, frames.csv path or None)] in run order."""
    seen = {}

    def row_dir(label, mode, variant):
        if not frames_dir:
            return None
        base = f"s1b-{label.replace(' ', '_')}-{mode}-{variant}"
        k = seen.get(base, 0) + 1
        seen[base] = k
        name = base if k == 1 else f"{base}-{k}"
        return os.path.join(frames_dir, name, "frames.csv")

    if "s1a" in d:
        return [(f"S1a {r['mode']} {r['rate']} {r['variant']}", r, r["report"], None) for r in d["s1a"]]
    if "s1b" in d:
        return [
            (f"S1b {r.get('label', '')} {r['mode']} {r['variant']}", r, r["report"], row_dir(r.get("label", ""), r["mode"], r["variant"]))
            for r in d["s1b"]
            if "error" not in r["report"]
        ]
    if "rows" in d:
        out = []
        for name, rep in d["rows"].items():
            if "error" in rep:
                continue
            parts = name.split("-")  # s1b-1080p50-A-qos
            fmt, mode, variant = parts[1], parts[2], "-".join(parts[3:])
            out.append((name, dict(mode=mode, rate=RATE_OF[fmt[5:]], variant=variant), rep, os.path.join(frames_dir, name, "frames.csv") if frames_dir else None))
        return out
    raise SystemExit("no s1a / s1b / rows in the file")


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def main():
    if "--self-test" in sys.argv:
        self_test()
        return
    md = "--md" in sys.argv
    all_rows = "--all-rows" in sys.argv
    host = arg("--judge-host", REFERENCE_JUDGE_HOST)
    if "--report" in sys.argv:
        rep = json.load(open(arg("--report")))
        row = dict(mode=arg("--mode", "A"), rate=arg("--rate", "60000/1001"), variant=arg("--variant", ""))
        results = [rejudge(row, rep, arg("--label", os.path.basename(arg("--report"))), arg("--frames"), host)]
        all_rows = True
    else:
        d = json.load(open(sys.argv[1]))
        results = [rejudge(row, rep, label, fr, host) for label, row, rep, fr in load_rows(d, arg("--frames-dir"))]
    if md:
        print("| row | repeats (cap) | skips: paired / unpaired | events (matched) | band whole → between events, ms (limit) | stepErr (on event frames) → judged | tc | failures before → after | verdict |")
        print("|---|---|---|---|---|---|---|---|---|")
    for r in results:
        # A 59.94 rows are always shown (the exception may have been withheld, which the
        # notes say); other rows with --all-rows.
        if not (r["a5994"] or all_rows):
            continue
        be = (f"{r['lo']:.2f} exact" if r["exact"] else f"≥ {r['lo']:.2f}") if r["d038"] else "n/a (whole row)"
        before = "PASS" if r["pass_before"] else "FAIL"
        line = (
            f"| {r['label']} | {r['repeats']} ({r['cap']}) | {r['skips']}: {r['paired']} / {r['unpaired']} | {r['events']} ({r['matched']}) "
            f"| {r['band']:.1f} → {be} ({r['limit']:.2f}) | {r['step_errors']} ({r['step_errors_in_events']}) → {r['step_errors_judged']} | {r['tc']} "
            f"| {', '.join(r['fails_before']) or '—'} → {', '.join(r['fails']) or '—'} | {before} → {r['verdict']} |"
        )
        print(line if md else line.replace(" | ", "  "))
        for n in r["notes"]:
            print(f"| ↳ {n} | | | | | | | | |" if md else f"    - {n}")


if __name__ == "__main__":
    main()
