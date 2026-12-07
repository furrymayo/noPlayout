//! Per-run analysis and thresholds (PLAN §5.5). Input is what a receiver sees: per frame the
//! timecode and the decoded patches. Nothing here reads noPlayout's own counters.

use serde::Serialize;

/// One received frame (FILL), with the KEY of the same timecode if one arrived.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observed {
    pub tc_100ns: i64,
    /// Patch A and B: `(n, s_us)`; `None` = unreadable.
    pub a: Option<(u32, u64)>,
    pub b: Option<(u32, u64)>,
    /// KEY plane: the alpha patch's `n` and the ramp error count; `None` = no KEY with this tc.
    pub key: Option<(Option<u32>, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Mode {
    A,
    B,
}

#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub mode: Mode,
    /// Output rate `num/den`.
    pub num: u32,
    pub den: u32,
    /// Frames ignored at the start.
    pub warmup: usize,
    /// Judge against the first-air bar (D-038): the reference runs (the kit's S1a/S1b rows,
    /// `NOPLAYOUT_ORACLE_FIRST_AIR=1`) set it; the detector tests and CI leave it off, so an
    /// injected repeat is a `repeats` failure there on every host and rate.
    pub first_air: bool,
    /// The row's frame geometry, as actually judged (the dump's frame lines, the received
    /// frames); `None` = unknown. D-038, D-040 and D-044 are written for the **1920 × 1080**
    /// 59.94 mode-A first-air row only (ADR 0110 §1), so every one of their exceptions goes
    /// through [`Spec::first_air_row`], which needs the geometry to be known and exactly that.
    /// Unknown geometry is judged strictly.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The one authorised first-air row (D-038): 1920 × 1080.
pub const FIRST_AIR_ROW_SIZE: (u32, u32) = (1920, 1080);

/// `NOPLAYOUT_ORACLE_FIRST_AIR`: the judge binary's switch for [`Spec::first_air`].
pub const ENV_FIRST_AIR: &str = "NOPLAYOUT_ORACLE_FIRST_AIR";

/// `NOPLAYOUT_ORACLE_FRAMES_OUT=<path>`: both judge paths also write every judged frame as one
/// CSV line, `frame,tcUs,n,sUs,lagUs,arrivalUs` (`n`, `sUs`, `lagUs` empty when patch A is
/// unreadable; `arrivalUs`, the receiver's monotonic clock at the frame's arrival, empty on the
/// dump path), so a run can be re-judged offline under a later rule exactly (D-039/D-040 were
/// re-read from the reports' first 64 lag steps, a bound rather than the statistic) and an
/// `arrivalGaps` finding can be placed in time. The kit sets it next to each row's `report.json`.
pub const ENV_FRAMES_OUT: &str = "NOPLAYOUT_ORACLE_FRAMES_OUT";

/// Write the per-frame sidecar for `frames` (warm-up already applied by the caller) if
/// [`ENV_FRAMES_OUT`] names a path; returns the path written. `arrivals` (ns, one per frame,
/// same slice) fills the `arrivalUs` column; `None` leaves it empty.
pub fn write_frames_sidecar(
    frames: &[Observed],
    arrivals: Option<&[u64]>,
) -> std::io::Result<Option<String>> {
    let Some(path) = std::env::var(ENV_FRAMES_OUT)
        .ok()
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
    else {
        return Ok(None);
    };
    write_frames_sidecar_to(frames, arrivals, &path)?;
    Ok(Some(path))
}

/// [`write_frames_sidecar`] with the path given: creates (truncates) `path` and writes the header
/// plus one line per frame. Split out so the test writes its own file instead of setting the
/// process-wide [`ENV_FRAMES_OUT`], which raced with any sibling test that judged a dump while the
/// variable was set (the CI macos-x64 lane once read 9,007 of 10,001 lines).
pub fn write_frames_sidecar_to(
    frames: &[Observed],
    arrivals: Option<&[u64]>,
    path: &str,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(w, "frame,tcUs,n,sUs,lagUs,arrivalUs")?;
    for (j, f) in frames.iter().enumerate() {
        let tc_us = f.tc_100ns / 10;
        let arrival = arrivals
            .and_then(|a| a.get(j))
            .map_or(String::new(), |ns| (ns / 1000).to_string());
        match f.a {
            Some((n, s)) => {
                let lag = tc_us as f64 - s as f64;
                writeln!(w, "{j},{tc_us},{n},{s},{lag},{arrival}")?;
            }
            None => writeln!(w, "{j},{tc_us},,,,{arrival}")?,
        }
    }
    w.flush()
}

/// [`Spec::first_air`] from the environment (`1`/`true`/`yes` on; unset or anything else off).
pub fn first_air_from_env() -> bool {
    matches!(
        std::env::var(ENV_FIRST_AIR).as_deref().map(str::trim),
        Ok("1") | Ok("true") | Ok("yes")
    )
}

/// D-038 (Caleb, 2026-12-01, "cap 3, keep zero"): the first-air pacing bar for **mode A at
/// 1080p59.94 judged on macOS arm64** allows at most this many single-frame repeats per
/// 10-minute run. Every other bar of the row is unchanged (0 skips, 0 timecode errors, 0 tears
/// or key mismatches, the lag band, the step rule), every other row keeps zero repeats, and
/// zero repeats stays the target for this row too (revisited on CEF #4311 or another fix).
/// The repeats this allows are CEF browser-UI-thread stalls (S1a runs 2–3: 2–3 begin-frames
/// 7–8 ms late inside 300 ms, then a dn 3–4 catch-up at the output), not engine defects; each
/// one is listed in `repeat_at` and named by `scripts/s1a-attribute.py` from the renderer log.
pub const D038_REPEAT_CAP_PER_10_MIN: u32 = 3;
/// Judged frames in ten minutes at 59.94: the unit the D-038 cap is counted per.
const D038_SLOTS_PER_10_MIN: usize = 35_964;

/// D-039 (Caleb, 2026-12-03, option a): under the pin (ADR 0085) a late paint is held one
/// slot and paired with one catch-up skip, so the judge counts the hold and its matched
/// catch-up as **one event**: the held slot is the repeat (`repeats`, counted against the
/// D-038 cap), the catch-up is `skips_paired` and not a skip against the bar. D-038's "0 skips"
/// is `skips_unpaired == 0`: a skip is unpaired when no hold precedes it within this many
/// judged frames, or when it skips more slots than that hold held (an over-catch-up dropped a
/// frame beyond the hold). The window is the one `scripts/s1a-attribute.py` pairs with; the
/// pin catches up at the next paint, normally the very next slot.
pub const D039_CATCH_UP_WINDOW: usize = 4;

/// D-042 (Caleb, 2026-12-03, option b): the pairing reads the **net** lag return across the
/// event's window, not one catch-up frame's own step. The window is the held slot(s), the
/// frames after them up to the one the lag is back on (within [`D039_CATCH_UP_WINDOW`] of the
/// last held slot) and, when that alone does not return, at most this many frames **before**
/// the first held slot — a late-stamped neighbour: a Δn 1 frame whose own lag step is a
/// sub-period step (`P/4 < |Δlag| < P`), immediately before the hold, not used by another
/// matched event. Trace row 2 (2026-12-03): −9.4 ms @475 (late `rAF` stamp), hold +16.7 @476,
/// Δn 2 catch-up −6.6 @477: per step the catch-up came back 0 slots; across 475–477 the lag is
/// back within +0.7 ms, so it is one event. Nothing else is loosened: a skip with no hold in
/// its window, an over-catch-up (dropped more frames than were held), or a window whose net
/// return stays outside [`D042_RETURN_TOLERANCE_PERIODS`] stays unpaired.
pub const D042_LEAD_FRAMES: usize = 1;
/// The per-frame tolerance the net return is judged against, in periods: a quarter period,
/// the same threshold as the §5.5 step rule and the lag-step diagnostic. A catch-up that per
/// step rounded to one slot (`|Δlag + P| < P/2`) under the first D-039 cut now has to bring the
/// lag back to within P/4 of its pre-event level: a tightening, never a loosening.
pub const D042_RETURN_TOLERANCE_PERIODS: f64 = 0.25;

/// Which repeat bar the judge applies to a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RepeatBar {
    /// PLAN §5.5: no repeats.
    #[default]
    Zero,
    /// D-038: `D038_REPEAT_CAP_PER_10_MIN` repeats per 10 minutes, status "partial".
    D038FirstAir,
}

impl Spec {
    /// Whether this judge is on macOS arm64 (the receiver host in S1a and S1b).
    pub const JUDGE_IS_MACOS_ARM64: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

    /// **The one predicate every D-038 / D-040 / D-044 exception goes through** (ADR 0110 §1):
    /// this row is the first-air row — judged for first air (`first_air`), exactly 1920 × 1080
    /// (`width` / `height` known and equal to [`FIRST_AIR_ROW_SIZE`]), mode A at 60000/1001,
    /// on a macOS arm64 judge. Anything else, including unknown geometry, is not the row and
    /// is judged as written in PLAN §5.5. The repeat bar, the D-039 skip pairing rule, the
    /// D-040 between-events band and the D-044 step rule are all derived from
    /// [`Self::repeat_bar`], which is this predicate.
    pub fn first_air_row(&self) -> bool {
        self.first_air_row_on(Self::JUDGE_IS_MACOS_ARM64)
    }

    /// [`Self::first_air_row`] with the judge host given, for tests on any host.
    pub fn first_air_row_on(&self, macos_arm64: bool) -> bool {
        self.first_air
            && macos_arm64
            && (self.width, self.height) == (Some(FIRST_AIR_ROW_SIZE.0), Some(FIRST_AIR_ROW_SIZE.1))
            && self.mode == Mode::A
            && self.num == 60_000
            && self.den == 1001
    }

    /// The repeat bar for this row on this judge: D-038 on the first-air row
    /// ([`Self::first_air_row`]); zero otherwise.
    pub fn repeat_bar(&self) -> RepeatBar {
        self.repeat_bar_on(Self::JUDGE_IS_MACOS_ARM64)
    }

    /// [`Self::repeat_bar`] with the judge host given, for tests on any host.
    pub fn repeat_bar_on(&self, macos_arm64: bool) -> RepeatBar {
        if self.first_air_row_on(macos_arm64) {
            RepeatBar::D038FirstAir
        } else {
            RepeatBar::Zero
        }
    }

    /// Repeats allowed for `frames` judged frames under `bar`: 0, or D-038's 3 per started
    /// 10-minute block (a 10-minute row has 35,964 judged slots; 36,444 with the warm-up).
    pub fn repeat_cap(&self, bar: RepeatBar, frames: usize) -> u32 {
        match bar {
            RepeatBar::Zero => 0,
            RepeatBar::D038FirstAir => {
                D038_REPEAT_CAP_PER_10_MIN * frames.div_ceil(D038_SLOTS_PER_10_MIN).max(1) as u32
            }
        }
    }

    pub fn period_us(&self) -> f64 {
        f64::from(self.den) * 1e6 / f64::from(self.num)
    }
    fn period_100ns(&self) -> f64 {
        self.period_us() * 10.0
    }
    /// Nominal source period: the output period in mode A, `1/ceil(fps)` in mode B.
    pub fn nominal_src_us(&self) -> f64 {
        match self.mode {
            Mode::A => self.period_us(),
            Mode::B => 1e6 / f64::from(self.num.div_ceil(self.den)),
        }
    }
    /// 59.94 / 29.97 and friends: mode B rate-converts 1000:1001.
    fn fractional(&self) -> bool {
        self.den == 1001
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub frames: usize,
    pub repeats: u32,
    /// Where each repeat was (frame after warm-up, that frame's timecode in µs), so the run's
    /// renderer log can name its cause (D-038: each allowed repeat is logged with its cause).
    pub repeat_at: Vec<(usize, i64)>,
    /// The repeat bar applied and the repeats it allowed for this run length.
    pub repeat_bar: RepeatBar,
    pub repeat_cap: u32,
    /// The row passed only under D-038 (repeats > 0 within the cap): "partial" in §6.1 terms.
    pub partial: bool,
    /// Every Δn ≥ 2 step (all rows, as before), split by D-039/D-042: `skips_paired` are
    /// catch-ups inside a matched event (the lag back to its pre-event level across the window,
    /// within `D039_CATCH_UP_WINDOW` of the last held slot), `skips_unpaired` the rest (a pacer
    /// slot skip, an NDI send-path drop, a skip with no hold, an over-catch-up, a window that
    /// never returns). Under the D-038 bar the `skips` check is `skips_unpaired == 0`; every
    /// other row keeps `skips == 0` (mode A) or the B rule on `skips`.
    pub skips: u32,
    pub skips_paired: u32,
    pub skips_unpaired: u32,
    /// D-039 events (first 64): each hold with the catch-up that matched it, if one did.
    pub events: Vec<Event>,
    pub events_total: usize,
    /// Of `step_errors`, those on a matched event's own frames (lead, catch-ups). D-044: on the
    /// D-038 first-air row these are the event, already counted against the repeat cap, and the
    /// `stepErrors` check judges `step_errors_judged = step_errors − step_errors_in_events`
    /// (`StepRule::OutsideEvents`); every other row judges `step_errors` as written in §5.5
    /// (`StepRule::Written`). The step rule itself (what a step error is) is unchanged.
    pub step_errors_in_events: u32,
    pub step_rule: StepRule,
    pub step_errors_judged: u32,
    /// D-040: which band the `lagBand` check judged — the whole row, or the row between D-039
    /// events (the held slots of each matched event left out, D-038 first-air row only) — and
    /// that band's value. `lag_band_ms` is always the whole row.
    pub lag_band_rule: LagBandRule,
    pub lag_band_judged_ms: f64,
    pub lag_band_between_events_ms: f64,
    pub backwards: u32,
    pub tears: u32,
    pub key_mismatch: u32,
    /// KEY frames missing for a FILL timecode (one plane only).
    pub unpaired: u32,
    pub ramp_errors: u32,
    pub timecode_errors: u32,
    /// KEY-plane timecode steps that are not one period.
    pub key_timecode_errors: u32,
    pub step_errors: u32,
    pub ds_nonpositive: u32,
    pub unreadable: u32,
    pub src_period_us: f64,
    pub src_period_ok: bool,
    pub lag_band_ms: f64,
    pub lag_band_limit_ms: f64,
    /// Skip indices (frame numbers after warm-up), for the B row's spacing rule.
    pub skip_at: Vec<usize>,
    /// Diagnostics for the lag band (not judged): every jump of `tc − s` between consecutive
    /// judged frames by more than a quarter source period (first 64), how many there were,
    /// and the largest band *between* two jumps. A band made of discrete jumps (held or
    /// skipped slots that never catch up) has a small residual; a drift has a large one.
    pub lag_steps: Vec<LagStep>,
    pub lag_steps_total: usize,
    pub lag_band_between_steps_ms: f64,
    /// Slope of the lag against timecode in ppm, and the band once that slope is removed.
    pub lag_drift_ppm: f64,
    pub lag_band_detrended_ms: f64,
    /// The 1st–99th percentile spread of the lag, and the eight frames furthest from the
    /// median lag as (frame after warm-up, ms from the median).
    pub lag_band_p01_p99_ms: f64,
    pub lag_worst: Vec<(usize, f64)>,
    pub failures: Vec<String>,
    pub pass: bool,
}

/// One jump of the lag (`tc − s`), at frame `at` (after warm-up).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LagStep {
    pub at: usize,
    pub delta_ms: f64,
    /// Δn of the page's paint counter and the timecode step in output periods, from the
    /// previous judged frame.
    pub dn: i64,
    pub tc_periods: f64,
}

/// A D-039 event: a hold of `held_slots` consecutive repeated frames starting at `hold_at`
/// (frames after warm-up), and the catch-up(s) that brought the lag back. `matched` when the
/// lag is back to its pre-event level, within the per-frame tolerance, across the event's
/// window (D-042); otherwise the offset persists (the ratchet ADR 0085 removed) and the held
/// frames stay in the D-040 band.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub hold_at: usize,
    pub held_slots: u32,
    /// D-042: the late-stamped neighbour frame before the hold whose sub-period step is part
    /// of the net return, when the window needed it (`None` when the frames from the hold on
    /// return by themselves). It is an event frame: out of the D-040 band with the held slots.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_at: Option<usize>,
    /// The catch-ups: (frame, Δn, slots the lag has come back by *so far*, net across the
    /// window). Δn ≥ 2 is a skip (the page kept painting through the hold: the output aired the
    /// newest paint and dropped the ones between); Δn 1 with the stamp jumping several periods
    /// is the exit from a UI-thread stall (the page painted nothing while held, so nothing was
    /// skipped: a step error, §5.5). Every frame after the last held slot with a lag step of its
    /// own or a skip is listed, and the last entry is the frame the lag is back on.
    pub catch_up_at: Vec<(usize, i64, u32)>,
    pub matched: bool,
}

/// D-040: the band the `lagBand` check is judged on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LagBandRule {
    /// PLAN §5.5: max − min of the lag over the whole judged row.
    #[default]
    WholeRow,
    /// D-040 (D-038 first-air row only): the same, with the held frames of each matched D-039
    /// event left out. Everything else stays in: an unmatched hold, a sub-period step, a
    /// drift.
    BetweenEvents,
}

/// D-044: how the `stepErrors` check counts on a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StepRule {
    /// PLAN §5.5: every step error counts.
    #[default]
    Written,
    /// D-044 (D-038 first-air row only): a step error on a counted event's own frames (hold,
    /// lead, catch-up) is the event, already counted against the ≤ 3 cap, and is not counted
    /// again; a step error outside an event still fails the row.
    OutsideEvents,
}

/// D-039/D-042 pairing over the per-frame sequence `pairs` = (judged frame, Δn, Δs, Δlag in
/// µs): a hold is Δn 0 (holds within the window extend one event); the event is matched at the
/// first frame, within `D039_CATCH_UP_WINDOW` frames of the last held slot, where the lag is
/// back to its pre-event level within `D042_RETURN_TOLERANCE_PERIODS` of a period — summing
/// every frame's Δlag from the first held slot (D-042: or from the one late-stamped frame
/// before it, `D042_LEAD_FRAMES`, when the frames from the hold on do not return by
/// themselves). A skip (Δn ≥ 2) in a matched window is `skips_paired` only if the window's
/// skips together dropped no more frames than the slots held (`Σ(Δn − 1) ≤ held`); every other
/// Δn ≥ 2 is unpaired (a pacer slot skip or an NDI send-path drop: the lag does not move; a
/// skip with no hold; an over-catch-up; a window that never returns). Returns the events and
/// the unpaired skip count.
fn pair_events(pairs: &[(usize, i64, f64, f64)], period_us: f64) -> (Vec<Event>, u32) {
    let tol = period_us * D042_RETURN_TOLERANCE_PERIODS;
    // The open event: index into `events`, frame of the last held slot, Σ Δlag over the held
    // slots, the lead candidate (frame, Δlag) and the non-held frames since the first hold.
    struct Open {
        i: usize,
        last_held: usize,
        hold_sum: f64,
        lead: Option<(usize, f64)>,
        tail: Vec<(usize, i64, f64)>,
    }
    let mut events: Vec<Event> = Vec::new();
    let mut unpaired = 0u32;
    let mut open: Option<Open> = None;
    // The previous pair, and the last frame whose Δlag a matched event used (a frame's step
    // counts in at most one event).
    let mut prev: Option<(usize, i64, f64)> = None;
    let mut consumed_through: Option<usize> = None;
    let unmatched = |o: Open, unpaired: &mut u32| {
        *unpaired += o.tail.iter().filter(|t| t.1 >= 2).count() as u32;
    };
    for &(j, dn, _, dlag) in pairs {
        // The window ends D039_CATCH_UP_WINDOW frames after the last held slot.
        if open
            .as_ref()
            .is_some_and(|o| j - o.last_held > D039_CATCH_UP_WINDOW)
            && let Some(o) = open.take()
        {
            unmatched(o, &mut unpaired);
        }
        if dn == 0 {
            match &mut open {
                Some(o) => {
                    events[o.i].held_slots += 1;
                    o.hold_sum += dlag;
                    o.last_held = j;
                }
                None => {
                    let lead = prev
                        .filter(|&(pj, pdn, pdlag)| {
                            j - pj <= D042_LEAD_FRAMES
                                && pdn == 1
                                && pdlag.abs() > tol
                                && pdlag.abs() < period_us
                                && consumed_through.is_none_or(|c| pj > c)
                        })
                        .map(|(pj, _, pdlag)| (pj, pdlag));
                    events.push(Event {
                        hold_at: j,
                        held_slots: 1,
                        ..Event::default()
                    });
                    open = Some(Open {
                        i: events.len() - 1,
                        last_held: j,
                        hold_sum: dlag,
                        lead,
                        tail: Vec::new(),
                    });
                }
            }
            prev = Some((j, dn, dlag));
            continue;
        }
        match &mut open {
            None => {
                if dn >= 2 {
                    unpaired += 1;
                }
            }
            Some(o) => {
                o.tail.push((j, dn, dlag));
                let strict = o.hold_sum + o.tail.iter().map(|t| t.2).sum::<f64>();
                let lead = if strict.abs() <= tol {
                    None
                } else {
                    o.lead.filter(|l| (strict + l.1).abs() <= tol)
                };
                if strict.abs() <= tol || lead.is_some() {
                    let dropped: u32 = o.tail.iter().map(|t| (t.1 - 1).max(0) as u32).sum();
                    let e = &mut events[o.i];
                    if dropped <= e.held_slots {
                        e.lead_at = lead.map(|l| l.0);
                        let mut returned = -lead.map_or(0.0, |l| l.1);
                        for &(tj, tdn, tdlag) in &o.tail {
                            returned -= tdlag;
                            if tdn >= 2 || tdlag < -tol || tj == j {
                                let slots = (returned / period_us).round().max(0.0) as u32;
                                e.catch_up_at.push((tj, tdn, slots));
                            }
                        }
                        e.matched = true;
                        consumed_through = Some(j);
                        open = None;
                    } else if let Some(o) = open.take() {
                        // The lag is back, but a skip dropped more than was held: an
                        // over-catch-up, unpaired.
                        unmatched(o, &mut unpaired);
                    }
                }
            }
        }
        prev = Some((j, dn, dlag));
    }
    if let Some(o) = open {
        unmatched(o, &mut unpaired);
    }
    (events, unpaired)
}

/// Analyse FILL frames in arrival order plus the KEY plane's timecodes in arrival order.
pub fn analyze(spec: &Spec, frames: &[Observed], key_tcs: &[i64]) -> Report {
    let mut r = Report::default();
    let rows: Vec<&Observed> = frames.iter().skip(spec.warmup).collect();
    r.frames = rows.len();
    let p100 = spec.period_100ns();
    let tc_ok = |d: i64| (d as f64 - p100).abs() <= 1.0;

    // Decoded (n, s) per frame: A when readable.
    let mut ns: Vec<Option<(i64, f64)>> = Vec::with_capacity(rows.len());
    for f in &rows {
        match (f.a, f.b) {
            (Some(a), Some(b)) => {
                if a != b {
                    r.tears += 1;
                }
            }
            _ => r.unreadable += 1,
        }
        match &f.key {
            None => r.unpaired += 1,
            Some((alpha, ramp)) => {
                r.ramp_errors += ramp;
                match (alpha, f.a) {
                    (Some(n), Some((na, _))) if *n != na => r.key_mismatch += 1,
                    (None, _) => r.unreadable += 1,
                    _ => {}
                }
            }
        }
        ns.push(f.a.map(|(n, s)| (i64::from(n), s as f64)));
    }

    // Timecode steps; a frame entered by a wrong step is left out of the lag band.
    let mut bad_tc = vec![false; rows.len()];
    for j in 1..rows.len() {
        if !tc_ok(rows[j].tc_100ns - rows[j - 1].tc_100ns) {
            r.timecode_errors += 1;
            bad_tc[j] = true;
        }
    }
    let keys: Vec<i64> = key_tcs.iter().copied().skip(spec.warmup).collect();
    r.key_timecode_errors = keys.windows(2).filter(|w| !tc_ok(w[1] - w[0])).count() as u32;

    // Δn classes and the source period. Per consecutive readable pair: (frame, Δn, Δs, Δlag),
    // Δlag = Δtc − Δs in µs (the lag's jump into this frame; D-039 reads the catch-ups off it).
    let pairs: Vec<(usize, i64, f64, f64)> = (1..rows.len())
        .filter_map(|j| match (ns[j - 1], ns[j]) {
            (Some((n0, s0)), Some((n1, s1))) => {
                let dtc = (rows[j].tc_100ns - rows[j - 1].tc_100ns) as f64 / 10.0;
                Some((j, n1 - n0, s1 - s0, dtc - (s1 - s0)))
            }
            _ => None,
        })
        .collect();
    let mut ratios: Vec<f64> = pairs
        .iter()
        .filter(|p| p.1 >= 1)
        .map(|p| p.2 / p.1 as f64)
        .collect();
    ratios.sort_by(f64::total_cmp);
    let p_hat = ratios.get(ratios.len() / 2).copied().unwrap_or(0.0);
    r.src_period_us = p_hat;
    r.src_period_ok = (p_hat - spec.nominal_src_us()).abs() <= spec.nominal_src_us() * 0.005;
    let mut step_error_at: Vec<usize> = Vec::new();
    for &(j, dn, ds, _) in &pairs {
        match dn {
            0 => {
                r.repeats += 1;
                if r.repeat_at.len() < 64 {
                    r.repeat_at.push((j, rows[j].tc_100ns / 10));
                }
            }
            d if d < 0 => r.backwards += 1,
            d if d >= 2 => {
                r.skips += 1;
                r.skip_at.push(j);
            }
            _ => {}
        }
        if dn >= 1 && (ds - dn as f64 * p_hat).abs() > p_hat / 4.0 {
            r.step_errors += 1;
            step_error_at.push(j);
        }
        if dn >= 1 && ds <= 0.0 {
            r.ds_nonpositive += 1;
        }
    }
    // D-039: pair each hold with its catch-up(s).
    let (events, unpaired) = pair_events(&pairs, p_hat);
    r.skips_unpaired = unpaired;
    r.skips_paired = r.skips - unpaired;
    r.events_total = events.len();
    // Frames inside a matched event: from the lead frame (D-042) or the first held slot up to
    // (not including) the last catch-up, which is the frame the lag is back on. D-040 leaves
    // these out of the judged band.
    let mut in_event = vec![false; rows.len()];
    for e in &events {
        if e.matched
            && let Some(&(end, _, _)) = e.catch_up_at.last()
        {
            let start = e.lead_at.unwrap_or(e.hold_at);
            for f in in_event.iter_mut().take(end).skip(start) {
                *f = true;
            }
        }
    }
    // Step errors that are a matched event's own frame other than a hold (a Δn 1 exit from a
    // UI-thread stall has Δs = (held + 1)·P; a skip with Δs ≠ Δn·P likewise; the D-042 lead
    // frame's late stamp). What a step error is (§5.5) is unchanged by D-039/D-040/D-042/D-044;
    // D-044 decides below whether these count on the D-038 row.
    r.step_errors_in_events = step_error_at
        .iter()
        .filter(|&&j| {
            events
                .iter()
                .any(|e| e.lead_at == Some(j) || e.catch_up_at.iter().any(|&(at, _, _)| at == j))
        })
        .count() as u32;
    r.events = events.into_iter().take(64).collect();

    // Lag band in µs: tc − s, constant offset irrelevant.
    let lags: Vec<f64> = (0..rows.len())
        .filter(|&j| !bad_tc[j])
        .filter_map(|j| ns[j].map(|(_, s)| rows[j].tc_100ns as f64 / 10.0 - s))
        .collect();
    let band = match (
        lags.iter().copied().reduce(f64::min),
        lags.iter().copied().reduce(f64::max),
    ) {
        (Some(lo), Some(hi)) => hi - lo,
        _ => 0.0,
    };
    r.lag_band_ms = band / 1000.0;
    // D-040: the same statistic over the frames outside every matched D-039 event.
    let between = (0..rows.len())
        .filter(|&j| !bad_tc[j] && !in_event[j])
        .filter_map(|j| ns[j].map(|(_, s)| rows[j].tc_100ns as f64 / 10.0 - s))
        .fold((f64::MAX, f64::MIN), |(lo, hi), l| (lo.min(l), hi.max(l)));
    let band_between = if between.1 >= between.0 {
        between.1 - between.0
    } else {
        0.0
    };
    r.lag_band_between_events_ms = band_between / 1000.0;
    // Where the band comes from (diagnostic): jumps between consecutive judged frames.
    let mut prev: Option<(usize, f64)> = None;
    let (mut seg_lo, mut seg_hi, mut seg_band) = (f64::MAX, f64::MIN, 0.0f64);
    for j in (0..rows.len()).filter(|&j| !bad_tc[j]) {
        let Some((n, s)) = ns[j] else { continue };
        let lag = rows[j].tc_100ns as f64 / 10.0 - s;
        if let Some((jp, lp)) = prev
            && (lag - lp).abs() > p_hat / 4.0
        {
            r.lag_steps_total += 1;
            if r.lag_steps.len() < 64 {
                r.lag_steps.push(LagStep {
                    at: j,
                    delta_ms: (lag - lp) / 1000.0,
                    dn: n - ns[jp].map_or(n, |(n0, _)| n0),
                    tc_periods: (rows[j].tc_100ns - rows[jp].tc_100ns) as f64 / p100,
                });
            }
            seg_band = seg_band.max(seg_hi - seg_lo);
            (seg_lo, seg_hi) = (f64::MAX, f64::MIN);
        }
        (seg_lo, seg_hi) = (seg_lo.min(lag), seg_hi.max(lag));
        prev = Some((j, lag));
    }
    if seg_hi >= seg_lo {
        seg_band = seg_band.max(seg_hi - seg_lo);
    }
    r.lag_band_between_steps_ms = seg_band / 1000.0;
    // Linear fit of the lag against timecode (diagnostic): a slope is a rate mismatch
    // between the page's frame time and the output clock; the residual band is the jitter.
    let pts: Vec<(f64, f64)> = (0..rows.len())
        .filter(|&j| !bad_tc[j])
        .filter_map(|j| {
            let t = rows[j].tc_100ns as f64 / 10.0;
            ns[j].map(|(_, s)| (t, t - s))
        })
        .collect();
    if pts.len() >= 2 {
        let k = pts.len() as f64;
        let (mt, ml) = pts
            .iter()
            .fold((0.0, 0.0), |(a, b), (t, l)| (a + t / k, b + l / k));
        let (sxy, sxx) = pts.iter().fold((0.0, 0.0), |(a, b), (t, l)| {
            (a + (t - mt) * (l - ml), b + (t - mt) * (t - mt))
        });
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        r.lag_drift_ppm = slope * 1e6;
        let res = pts.iter().map(|(t, l)| l - ml - slope * (t - mt));
        let (lo, hi) = res.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        r.lag_band_detrended_ms = (hi - lo) / 1000.0;
        // Spread without the tails, and the worst frames: a band set by a few outliers (a
        // stall) looks different from one set by a wide distribution (jitter).
        let mut ls: Vec<f64> = pts.iter().map(|(_, l)| *l).collect();
        ls.sort_by(f64::total_cmp);
        let q = |p: f64| ls[((ls.len() - 1) as f64 * p).round() as usize];
        let med = q(0.5);
        r.lag_band_p01_p99_ms = (q(0.99) - q(0.01)) / 1000.0;
        let mut worst: Vec<(usize, f64)> = (0..rows.len())
            .filter(|&j| !bad_tc[j])
            .filter_map(|j| ns[j].map(|(_, s)| (j, rows[j].tc_100ns as f64 / 10.0 - s - med)))
            .collect();
        worst.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        r.lag_worst = worst
            .iter()
            .take(8)
            .map(|&(j, d)| (j, (d / 100.0).round() / 10.0))
            .collect();
    }
    let limit_us = match spec.mode {
        Mode::A => spec.period_us() / 4.0,
        Mode::B => 1.25 * p_hat,
    };
    r.lag_band_limit_ms = limit_us / 1000.0;

    // Thresholds (§5.5 table; repeats per the row's bar: D-038 on the first-air row only,
    // `Spec::first_air_row` — 1920 × 1080, A 59.94, first air, macOS arm64 judge).
    r.repeat_bar = spec.repeat_bar();
    r.repeat_cap = spec.repeat_cap(r.repeat_bar, r.frames);
    let mut fail = |what: &str, bad: bool| {
        if bad {
            r.failures.push(what.to_owned());
        }
    };
    fail("repeats", r.repeats > r.repeat_cap);
    fail("backwards", r.backwards > 0);
    fail("tears", r.tears > 0);
    fail("keyMismatch", r.key_mismatch > 0 || r.ramp_errors > 0);
    fail("unpaired", r.unpaired > 0);
    fail("timecode", r.timecode_errors > 0);
    fail("keyTimecode", r.key_timecode_errors > 0);
    // D-044: on the D-038 first-air row a step error on a counted event's own frames is the
    // event (already counted in `repeats`) and is not counted again; every other row counts
    // every step error, as written in §5.5. A step error outside an event fails either way.
    r.step_rule = match r.repeat_bar {
        RepeatBar::D038FirstAir => StepRule::OutsideEvents,
        RepeatBar::Zero => StepRule::Written,
    };
    r.step_errors_judged = match r.step_rule {
        StepRule::Written => r.step_errors,
        StepRule::OutsideEvents => r.step_errors - r.step_errors_in_events,
    };
    fail("stepErrors", r.step_errors_judged > 0);
    fail("unreadable", r.unreadable > 0);
    fail("sourcePeriod", !r.src_period_ok);
    // D-040: on the D-038 first-air row the band is judged between D-039 events; every other
    // row on the whole row, as written in §5.5.
    r.lag_band_rule = match r.repeat_bar {
        RepeatBar::D038FirstAir => LagBandRule::BetweenEvents,
        RepeatBar::Zero => LagBandRule::WholeRow,
    };
    let judged_band = match r.lag_band_rule {
        LagBandRule::WholeRow => band,
        LagBandRule::BetweenEvents => band_between,
    };
    r.lag_band_judged_ms = judged_band / 1000.0;
    fail("lagBand", judged_band > limit_us + 1.0);
    let skips_ok = match (spec.mode, r.repeat_bar) {
        // D-039: "0 skips" on the D-038 row is 0 unpaired skips; a matched catch-up is part
        // of its hold's event, already counted in `repeats`.
        (Mode::A, RepeatBar::D038FirstAir) => r.skips_unpaired == 0,
        (Mode::A, RepeatBar::Zero) => r.skips == 0,
        (Mode::B, _) if spec.fractional() => {
            let max = r.frames.div_ceil(1000) as u32 + 1;
            let all_two = pairs.iter().filter(|p| p.1 >= 2).all(|p| p.1 == 2);
            let spaced = r.skip_at.windows(2).all(|w| w[1] - w[0] >= 900);
            r.skips <= max && all_two && spaced
        }
        (Mode::B, _) => r.skips == 0,
    };
    fail("skips", !skips_ok);
    r.pass = r.failures.is_empty();
    r.partial = r.pass && r.repeats > 0;
    r
}
