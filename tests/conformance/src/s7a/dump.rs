//! S7a's receiver stand-in for M1 (no NDI yet): the output process's paint dump, cropped to the
//! two patches, read while it is written. Each dumped slot `k` is timed on the shared monotonic
//! clock from the dump's `epoch.json` (`T_k`, the slot the output sent it in), and its pixels are
//! decoded: patch P (top-left) is the recovery probe's state, patch B (bottom-right) the frame
//! oracle's paint counter `n` (or `probe-timed`'s clock). Raw slot files are deleted once read,
//! so a 20-run series stays small on disk.
//!
//! The analysis ([`outage`]) uses pixels only: a slot is *fresh* when patch B changed since the
//! previous slot, *continuous* when `n` advanced by 1–4 (the same page still painting), and
//! *good* when patch P decodes to the expected state. `t1` is the first fresh, good slot after
//! the picture broke (a held, wrong or discontinuous slot), after which the state stays good
//! for 2 s (PLAN §2.13.1). S7b runs the same judgement on an NDI receiver's arrival times
//! ([`outage_timed`], `crate::s7b`).

use noplayout_oracle::decode::{self, Plane, Probe};
use noplayout_oracle::layout::{PATCH_H, PATCH_W};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const W: u32 = 1920;
pub const H: u32 = 1080;

/// The dump crops: patch P and patch B (`NOPLAYOUT_DUMP_CROP`).
pub fn crops() -> Vec<[u32; 4]> {
    vec![
        [0, 0, PATCH_W, PATCH_H],
        [W - PATCH_W, H - PATCH_H, PATCH_W, PATCH_H],
    ]
}

/// The dump crops: patches P and B, then `extra` (receiver regions, [`Tail::regions`]).
pub fn crop_env_with(extra: &[[u32; 4]]) -> String {
    crops()
        .iter()
        .chain(extra)
        .map(|[x, y, w, h]| format!("{x},{y},{w},{h}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// The output's slot clock (`<dump>/epoch.json`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Epoch {
    pub mono_ns: u64,
    pub num: u64,
    pub den: u64,
}

impl Epoch {
    pub fn read(dir: &Path) -> Option<Epoch> {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("epoch.json")).ok()?).ok()?;
        Some(Epoch {
            mono_ns: v["monoNs"].as_u64()?,
            num: v["rateNum"].as_u64()?,
            den: v["rateDen"].as_u64()?,
        })
    }

    /// `T_k`, ns on the shared monotonic clock.
    pub fn t(&self, k: u64) -> u64 {
        self.mono_ns
            + (u128::from(k) * u128::from(self.den) * 1_000_000_000 / u128::from(self.num)) as u64
    }

    pub fn period_ns(&self) -> f64 {
        self.den as f64 * 1e9 / self.num as f64
    }
}

/// One dumped slot, decoded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub k: u64,
    /// Patch B's `n`: the frame oracle's paint counter, or `probe-timed`'s deciseconds.
    pub b: Option<u32>,
    /// Patch P: the recovery probe's state.
    pub probe: Option<Probe>,
    /// The dump index's `paintSeq` (output-side metadata, read only by the static-scene
    /// control to see that the paint probe's `invalidate` produced paints).
    pub paint_seq: u64,
    /// S7b: the frame's arrival at the NDI receiver (shared monotonic clock, ns); 0 for a
    /// dumped slot, whose time is `Epoch::t(k)`.
    pub t_ns: u64,
}

/// Region bytes the [`Tail`] keeps per slot (`k`), newest last: 10 s at 60 Hz.
pub const REGION_KEEP: usize = 600;

/// Follows a dump directory while the output writes it.
pub struct Tail {
    dir: PathBuf,
    offset: u64,
    partial: String,
    extra: Vec<[u32; 4]>,
    /// FILL (BGRA) bytes of each extra crop ([`crop_env_with`]) by slot, the last
    /// [`REGION_KEEP`] slots.
    pub regions: std::collections::VecDeque<(u64, Vec<Vec<u8>>)>,
    /// The dump index's `paintedAt` (ns, shared monotonic clock) of the same slots as
    /// [`Tail::regions`]: when the renderer published the paint the slot shows (ADR 0074).
    pub painted: std::collections::VecDeque<(u64, u64)>,
    pub epoch: Option<Epoch>,
}

impl Tail {
    /// Follow a dump whose crops are [`crop_env_with`]`(extra)`.
    pub fn with(dir: &Path, extra: Vec<[u32; 4]>) -> Tail {
        Tail {
            dir: dir.to_path_buf(),
            offset: 0,
            partial: String::new(),
            extra,
            regions: Default::default(),
            painted: Default::default(),
            epoch: None,
        }
    }

    /// The slots written since the last call, decoded; their raw files are removed.
    pub fn poll(&mut self) -> Vec<Frame> {
        if self.epoch.is_none() {
            self.epoch = Epoch::read(&self.dir);
        }
        let Ok(mut f) = std::fs::File::open(self.dir.join("fill.jsonl")) else {
            return vec![];
        };
        let mut text = String::new();
        if f.seek(SeekFrom::Start(self.offset)).is_err() || f.read_to_string(&mut text).is_err() {
            return vec![];
        }
        self.offset += text.len() as u64;
        self.partial.push_str(&text);
        let Some(cut) = self.partial.rfind('\n') else {
            return vec![];
        };
        let complete: String = self.partial.drain(..=cut).collect();
        let mut crops = crops();
        crops.extend(&self.extra);
        let mut out = Vec::new();
        for line in complete.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(k) = v["k"].as_u64() else { continue };
            let name = format!("{k:08}.raw");
            let fill = self.dir.join("fill").join(&name);
            let data = std::fs::read(&fill).unwrap_or_default();
            let _ = std::fs::remove_file(&fill);
            let _ = std::fs::remove_file(self.dir.join("key").join(&name));
            let seq = v["paintSeq"].as_u64().unwrap_or(0);
            out.push(decode_frame(k, seq, &data, &crops));
            if !self.extra.is_empty() {
                self.regions.push_back((k, decode_regions(&data, &crops)));
                self.painted
                    .push_back((k, v["paintedAt"].as_u64().unwrap_or(0)));
                if self.regions.len() > REGION_KEEP {
                    self.regions.pop_front();
                }
                if self.painted.len() > REGION_KEEP {
                    self.painted.pop_front();
                }
            }
        }
        out
    }

    /// Remove whatever raw slot files are left (the key plane may lag the fill index).
    pub fn sweep(&self) {
        for plane in ["fill", "key"] {
            if let Ok(rd) = std::fs::read_dir(self.dir.join(plane)) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

pub fn decode_frame(k: u64, paint_seq: u64, data: &[u8], crops: &[[u32; 4]]) -> Frame {
    let p = Plane {
        width: W,
        height: H,
        bpp: 4,
        data,
        crops,
    };
    Frame {
        k,
        b: decode::read_patch(&p, noplayout_oracle::layout::patch_b(W, H)).map(|(n, _)| n),
        probe: decode::read_probe(&p),
        paint_seq,
        t_ns: 0,
    }
}

/// The bytes of each crop past patches P and B (receiver regions): a raw slot file holds
/// every crop's rows back to back, in `crops` order.
pub fn decode_regions(data: &[u8], crops: &[[u32; 4]]) -> Vec<Vec<u8>> {
    let size = |&[x, y, w, h]: &[u32; 4]| (w.min(W - x.min(W)) * h.min(H - y.min(H)) * 4) as usize;
    let base = self::crops().len().min(crops.len());
    let mut at: usize = crops[..base].iter().map(size).sum();
    crops[base..]
        .iter()
        .map(|c| {
            let n = size(c);
            let r = data.get(at..at + n).map(<[u8]>::to_vec).unwrap_or_default();
            at += n;
            r
        })
        .collect()
}

/// The static-scene control's tally: how far the dump's `paintSeq` advanced in each
/// one-second window of the *slot* clock (`per` slots), fed as slots arrive.
pub struct Windows {
    per: u64,
    /// The last slot taken, and the `paintSeq` the first window is measured from.
    last: Option<(u64, u64)>,
    k0: Option<u64>,
    base: u64,
    max_seq: std::collections::BTreeMap<u64, u64>,
}

impl Windows {
    /// Count only slots after `after` (the last one already read).
    pub fn new(per: u64, after: Option<&Frame>) -> Self {
        Windows {
            per: per.max(1),
            last: after.map(|f| (f.k, f.paint_seq)),
            k0: None,
            base: after.map_or(0, |f| f.paint_seq),
            max_seq: Default::default(),
        }
    }

    /// Take the slots of `frames` newer than the last one taken; returns them.
    pub fn add<'a>(&mut self, frames: &'a [Frame]) -> Vec<&'a Frame> {
        let after = self.last.map(|(k, _)| k);
        let new: Vec<&Frame> = frames
            .iter()
            .filter(|f| after.is_none_or(|k| f.k > k))
            .collect();
        for f in &new {
            let k0 = *self.k0.get_or_insert(f.k);
            if self.last.is_none() {
                self.base = f.paint_seq;
            }
            let w = (f.k - k0) / self.per;
            let m = self.max_seq.entry(w).or_insert(f.paint_seq);
            *m = (*m).max(f.paint_seq);
            self.last = Some((f.k, f.paint_seq));
        }
        new
    }

    /// Per complete window, how many paints arrived (`None`: no slot of it was dumped).
    pub fn paints(&self) -> Vec<Option<u64>> {
        let (Some(k0), Some((last, _))) = (self.k0, self.last) else {
            return vec![];
        };
        let complete = (last + 1 - k0) / self.per;
        let mut prev = self.base;
        (0..complete)
            .map(|w| {
                self.max_seq.get(&w).map(|&m| {
                    let n = m.saturating_sub(prev);
                    prev = prev.max(m);
                    n
                })
            })
            .collect()
    }
}

/// Fresh paints (distinct, increasing `paintSeq`) in the slots dumped at or after `from_ns`.
/// A GPU stall that bites freezes `paintSeq`; a stall that does not reach the paint path
/// leaves it climbing (macos-x64 CI, ADR 0077).
pub fn paints_since(frames: &[Frame], e: &Epoch, from_ns: u64) -> u32 {
    let mut last: Option<u64> = None;
    let mut n = 0;
    for f in frames.iter().filter(|f| e.t(f.k) >= from_ns) {
        if last.is_some_and(|l| f.paint_seq > l) {
            n += 1;
        }
        last = Some(last.map_or(f.paint_seq, |l| l.max(f.paint_seq)));
    }
    n
}

/// One injection's outcome at the output (PLAN §2.13.1 t1, held frames, arrival gaps).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outage {
    /// `T_k` of the first slot of the restored picture; `None`: not restored in the data.
    pub t1_ns: Option<u64>,
    /// Slots in `[t0, t1)` that repeated the previous slot (no fresh paint).
    pub held: u32,
    /// Slots in `[t0, t1)` that were fresh but showed the wrong state or no readable patch.
    pub wrong: u32,
    /// Largest gap between consecutive dumped slots in `[t0, t1 + stay]`, ms.
    pub max_gap_ms: f64,
    /// Gaps over 100 ms in the same window.
    pub gaps_over_100ms: u32,
    /// The picture never broke: the old page kept painting until a seamless switch, or the
    /// fault had no visible effect.
    pub seamless: bool,
}

/// Find `t1` after the injection at `t0` (see the module doc). `good` judges patch P; `stay_ns`
/// is how long the state must then stay good (2 s). Dumped slots are timed by `e.t(k)`.
pub fn outage(
    frames: &[Frame],
    e: &Epoch,
    t0: u64,
    good: impl Fn(&Frame) -> bool,
    stay_ns: u64,
) -> Outage {
    outage_timed(frames, |f| e.t(f.k), e.period_ns(), t0, good, stay_ns)
}

/// [`outage`] with the frames' times given by `t` (S7b: the receiver's arrival times, so `t1`
/// is when the restored picture *arrived*, PLAN §2.13.1) and the channel period for the
/// "enough data" test.
pub fn outage_timed(
    frames: &[Frame],
    t: impl Fn(&Frame) -> u64,
    period_ns: f64,
    t0: u64,
    good: impl Fn(&Frame) -> bool,
    stay_ns: u64,
) -> Outage {
    let mut o = Outage::default();
    let Some(i0) = frames.iter().position(|f| t(f) >= t0) else {
        return o;
    };
    let mut prev = frames[..i0].iter().rev().find_map(|f| f.b);
    let mut broken = false;
    let stays = |i: usize| -> bool {
        let until = t(&frames[i]) + stay_ns;
        let last = frames.last().map_or(0, &t);
        if (last as f64) < until as f64 - period_ns {
            return false; // not enough data yet
        }
        frames[i..].iter().take_while(|f| t(f) <= until).all(&good)
    };
    let mut end = frames.len();
    for i in i0..frames.len() {
        let f = &frames[i];
        let fresh = f.b.is_some() && f.b != prev;
        let cont = matches!((prev, f.b), (Some(p), Some(n)) if n > p && n <= p + 4);
        let ok = good(f);
        if !broken && !(fresh && cont && ok) {
            broken = true;
        }
        if broken && fresh && ok && stays(i) {
            o.t1_ns = Some(t(f));
            let until = t(f) + stay_ns;
            end = i + frames[i..].iter().take_while(|g| t(g) <= until).count();
            break;
        }
        if !fresh {
            o.held += 1;
        } else if !ok {
            o.wrong += 1;
        }
        if f.b.is_some() {
            prev = f.b;
        }
    }
    if !broken {
        o.seamless = true;
    }
    let lo = i0.saturating_sub(1);
    for w in frames[lo..end.max(lo + 1).min(frames.len())].windows(2) {
        let gap = (t(&w[1]).saturating_sub(t(&w[0]))) as f64 / 1e6;
        o.max_gap_ms = o.max_gap_ms.max(gap);
        if gap > 100.0 {
            o.gaps_over_100ms += 1;
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: Epoch = Epoch {
        mono_ns: 1_000_000_000,
        num: 60000,
        den: 1001,
    };
    const P: Probe = Probe {
        counter: 3,
        hash: 7,
        step: Some(0),
    };

    fn fr(k: u64, b: u32, ok: bool) -> Frame {
        Frame {
            k,
            b: Some(b),
            probe: ok.then_some(P),
            paint_seq: 0,
            t_ns: 0,
        }
    }

    fn good(f: &Frame) -> bool {
        f.probe == Some(P)
    }

    /// 0..100 painting, 100..130 held (killed), from 130 a new page with its own counter.
    fn kill_series(gap_at: Option<u64>) -> Vec<Frame> {
        let mut v = Vec::new();
        for k in 0..400u64 {
            if gap_at.is_some_and(|g| (g..g + 10).contains(&k)) {
                continue;
            }
            let b = match k {
                0..100 => k as u32,
                100..130 => 99,
                _ => 5000 + k as u32,
            };
            v.push(fr(k, b, true));
        }
        v
    }

    #[test]
    fn paints_since_counts_fresh_paints_after_the_stop_and_none_when_frozen() {
        let at = |k: u64, seq: u64| Frame {
            k,
            b: None,
            probe: None,
            paint_seq: seq,
            t_ns: 0,
        };
        // A stall that bites: paintSeq frozen from slot 100 on.
        let frozen: Vec<Frame> = (0..400).map(|k| at(k, k.min(100))).collect();
        // A stall that missed the paint path: a new paint every 8 slots throughout.
        let climbing: Vec<Frame> = (0..400).map(|k| at(k, k / 8)).collect();
        let from = E.t(160);
        assert_eq!(paints_since(&frozen, &E, from), 0);
        assert_eq!(paints_since(&climbing, &E, from), 29);
        assert_eq!(paints_since(&[], &E, from), 0);
    }

    #[test]
    fn t1_is_the_new_pages_first_slot_and_held_slots_are_counted() {
        let v = kill_series(None);
        let t0 = E.t(100) - 1;
        let o = outage(&v, &E, t0, good, 2_000_000_000);
        assert_eq!(o.t1_ns, Some(E.t(130)));
        assert_eq!((o.held, o.wrong, o.gaps_over_100ms), (30, 0, 0));
        assert!(!o.seamless);
        assert!((o.max_gap_ms - 16.683).abs() < 0.01);
    }

    #[test]
    fn a_wrong_state_after_the_switch_delays_t1_and_must_stay_good_2_s() {
        let mut v = kill_series(None);
        // The new page shows the wrong state for 20 slots, then one good slot, one wrong.
        for f in v
            .iter_mut()
            .filter(|f| (130..150).contains(&f.k) || f.k == 151)
        {
            f.probe = None;
        }
        let o = outage(&v, &E, E.t(100), good, 2_000_000_000);
        assert_eq!(o.t1_ns, Some(E.t(152)));
        assert_eq!((o.held, o.wrong), (30, 21));
    }

    #[test]
    fn not_restored_without_2_s_of_data_and_gaps_are_reported() {
        let v: Vec<Frame> = kill_series(Some(140)).into_iter().take(200).collect();
        let o = outage(&v, &E, E.t(100), good, 2_000_000_000);
        assert_eq!(o.t1_ns, None);
        let v = kill_series(Some(200));
        let o = outage(&v, &E, E.t(100), good, 2_000_000_000);
        assert_eq!(o.t1_ns, Some(E.t(130)));
        assert_eq!(o.gaps_over_100ms, 1);
        assert!(o.max_gap_ms > 180.0);
    }

    #[test]
    fn a_continuous_picture_is_seamless() {
        let v: Vec<Frame> = (0..300).map(|k| fr(k, k as u32, true)).collect();
        let o = outage(&v, &E, E.t(100), good, 2_000_000_000);
        assert!(o.seamless);
        assert_eq!(o.t1_ns, None);
    }

    #[test]
    fn decodes_both_patches_from_a_cropped_slot() {
        let crops = crops();
        let mut full = vec![0u8; (W * H * 4) as usize];
        noplayout_oracle::layout::paint(&mut full, W, H, 42, 0, 0);
        let mut data = Vec::new();
        for [x, y, w, h] in &crops {
            for row in *y..y + h {
                let s = ((row * W + x) * 4) as usize;
                data.extend_from_slice(&full[s..s + (*w * 4) as usize]);
            }
        }
        let f = decode_frame(7, 0, &data, &crops);
        assert_eq!(f.b, Some(42));
        assert_eq!(f.probe.map(|p| p.counter), Some(42));
    }

    /// The static-scene tally counts paints per slot-clock second, whenever the slots are
    /// read, and tells a second with no dumped slot from one without a paint.
    #[test]
    fn windows_count_paints_per_slot_second() {
        let at = |k: u64, s: u64| Frame {
            k,
            b: None,
            probe: None,
            paint_seq: s,
            t_ns: 0,
        };
        // Slot 9 was read before the control started (paintSeq 5); 4 slots per window.
        let before = at(9, 5);
        let mut w = Windows::new(4, Some(&before));
        // Window 0 (k 10..13): one paint. Read in two pieces, the second overlapping.
        assert_eq!(w.add(&[before, at(10, 5), at(11, 6)]).len(), 2);
        assert_eq!(w.add(&[at(11, 6), at(12, 6), at(13, 6)]).len(), 2);
        // Window 1 (14..17): no paint. Window 2 (18..21): nothing dumped. Window 3: 2 paints.
        w.add(&[at(14, 6), at(17, 6), at(22, 7), at(25, 8)]);
        // Window 4 (26, partial) is not counted.
        w.add(&[at(26, 9)]);
        assert_eq!(w.paints(), vec![Some(1), Some(0), None, Some(2)]);
    }
}
