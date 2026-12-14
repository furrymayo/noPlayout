//! One editor BeginFrame in flight. A timeout never lets a late paint enter another frame.
use noplayout_proto::EditorPaint;
use std::time::{Duration, Instant};

pub const WAIT: Duration = Duration::from_secs(1);

struct Flight<T> {
    seq: u64,
    asked: Instant,
    ready: bool,
    begun: bool,
    observation: Option<Option<EditorPaint>>,
    paint: Option<T>,
    cancelled: bool,
    draining: bool,
}

pub struct Gate<T> {
    sequence: u64,
    flight: Option<Flight<T>>,
    pub dropped: u64,
}
impl<T> Default for Gate<T> {
    fn default() -> Self {
        Self {
            sequence: 0,
            flight: None,
            dropped: 0,
        }
    }
}
impl<T> Gate<T> {
    pub fn prepare(&mut self, now: Instant) -> Option<u64> {
        if self.flight.is_some() {
            return None;
        }
        self.sequence = self.sequence.checked_add(1)?;
        self.flight = Some(Flight {
            seq: self.sequence,
            asked: now,
            ready: false,
            begun: false,
            observation: None,
            paint: None,
            cancelled: false,
            draining: false,
        });
        Some(self.sequence)
    }
    pub fn ready(&mut self, seq: u64) {
        if let Some(f) = &mut self.flight
            && f.seq == seq
        {
            f.ready = true;
        }
    }
    pub fn abandon_prepared(&mut self, seq: u64) {
        if self
            .flight
            .as_ref()
            .is_some_and(|f| f.seq == seq && !f.begun)
        {
            self.flight = None;
        }
    }
    pub fn begin(&mut self) -> bool {
        if let Some(f) = &mut self.flight
            && f.ready
            && !f.begun
        {
            f.begun = true;
            return true;
        }
        false
    }
    pub fn waiting(&self) -> bool {
        self.flight.is_some()
    }
    pub fn diagnostic(&self) -> String {
        self.flight.as_ref().map_or_else(
            || "idle".into(),
            |f| {
                format!(
                    "seq={} ready={} begun={} observation={} identified={} paint={} cancelled={}",
                    f.seq,
                    f.ready,
                    f.begun,
                    f.observation.is_some(),
                    f.observation.as_ref().is_some_and(Option::is_some),
                    f.paint.is_some(),
                    f.cancelled
                )
            },
        )
    }
    pub fn needs_paint(&self) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.begun && f.observation.is_some() && f.paint.is_none())
    }
    pub fn reset(&mut self) {
        self.flight = None;
    }
    pub fn cancel(&mut self) {
        if let Some(f) = &mut self.flight
            && !f.cancelled
        {
            f.cancelled = true;
            self.dropped = self.dropped.saturating_add(1);
        }
    }
    pub fn resume(&mut self, now: Instant) {
        if let Some(f) = &mut self.flight {
            f.asked = now;
        }
    }
    pub fn expire(&mut self, now: Instant) -> bool {
        if self
            .flight
            .as_ref()
            .is_some_and(|f| !f.draining && now.duration_since(f.asked) >= WAIT)
        {
            self.cancel();
            self.flight.as_mut().expect("checked").draining = true;
            return true;
        }
        false
    }
    pub fn stalled(&self, now: Instant) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|f| f.draining && now.duration_since(f.asked) >= WAIT * 3)
    }
    pub fn observe(
        &mut self,
        seq: u64,
        observation: Option<EditorPaint>,
    ) -> Option<(EditorPaint, T)> {
        let Some(f) = &mut self.flight else {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        };
        if f.seq != seq || !f.begun {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        }
        if f.observation.is_some() {
            self.cancel();
            return None;
        }
        f.observation = Some(observation);
        self.finish()
    }
    pub fn paint(&mut self, paint: T) -> Option<(EditorPaint, T)> {
        let Some(f) = &mut self.flight else {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        };
        if !f.begun {
            self.dropped = self.dropped.saturating_add(1);
            return None;
        }
        if f.paint.is_some() {
            self.cancel();
            return None;
        }
        f.paint = Some(paint);
        self.finish()
    }
    fn finish(&mut self) -> Option<(EditorPaint, T)> {
        let f = self.flight.as_ref()?;
        if f.observation.is_none() || f.paint.is_none() {
            return None;
        }
        let f = self.flight.take().expect("checked");
        if f.cancelled {
            return None;
        }
        match f.observation.flatten() {
            Some(observation) => Some((observation, f.paint.expect("checked"))),
            None => {
                self.dropped = self.dropped.saturating_add(1);
                None
            }
        }
    }
}

/// The private console rendezvous is bounded and typed; no JSON/parser dependency in renderer.
pub fn parse(marker: &str) -> Option<EditorPaint> {
    if marker.len() > 1536 {
        return None;
    }
    let fields: Vec<_> = marker.split(':').collect();
    if fields.len() != 7 {
        return None;
    }
    let hash = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !hash(fields[1])
        || !hash(fields[2])
        || fields[3].is_empty()
        || fields[3].len() > 1024
        || fields[3].len() % 2 != 0
    {
        return None;
    }
    let bytes: Option<Vec<u8>> = fields[3]
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let digit = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            Some(digit(pair[0])? * 16 + digit(pair[1])?)
        })
        .collect();
    let time: f64 = fields[4].parse().ok()?;
    if !time.is_finite() || time < 0.0 {
        return None;
    }
    let boolean = |value: &str| match value {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    };
    let frame_seq = fields[0].parse().ok()?;
    if frame_seq == 0 {
        return None;
    }
    Some(EditorPaint {
        frame_seq,
        document_hash: fields[1].into(),
        draft_hash: fields[2].into(),
        segment_id: String::from_utf8(bytes?).ok()?,
        time_ms_bits: time.to_bits(),
        paused: boolean(fields[5])?,
        looping: boolean(fields[6])?,
        width: 0,
        height: 0,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn observation(seq: u64) -> noplayout_proto::EditorPaint {
        noplayout_proto::EditorPaint {
            frame_seq: seq,
            document_hash: "a".repeat(64),
            draft_hash: "b".repeat(64),
            segment_id: "in".into(),
            time_ms_bits: 250.0_f64.to_bits(),
            paused: true,
            looping: false,
            width: 0,
            height: 0,
        }
    }
    #[test]
    fn either_arrival_order_matches_only_one_ticket() {
        let now = std::time::Instant::now();
        let mut gate = Gate::default();
        let seq = gate.prepare(now).unwrap();
        gate.ready(seq);
        assert!(gate.begin());
        assert!(gate.observe(seq, Some(observation(seq))).is_none());
        let (meta, pixels) = gate.paint(vec![1, 2, 3, 4]).unwrap();
        assert_eq!(meta.frame_seq, seq);
        assert_eq!(pixels, [1, 2, 3, 4]);
        let next = gate.prepare(now).unwrap();
        assert!(next > seq);
        gate.ready(next);
        assert!(gate.begin());
        assert!(gate.paint(vec![5]).is_none());
        assert_eq!(gate.observe(next, Some(observation(next))).unwrap().1, [5]);
    }

    #[test]
    fn cancelling_for_capture_still_requests_a_bounded_discard_drain() {
        let now = Instant::now();
        let mut gate = Gate::default();
        let seq = gate.prepare(now).unwrap();
        gate.ready(seq);
        assert!(gate.begin());
        gate.observe(seq, Some(observation(seq)));
        gate.cancel();
        assert!(
            gate.expire(now + WAIT),
            "capture cancellation must not suppress the drain request"
        );
        assert!(!gate.expire(now + WAIT), "one drain request per ticket");
        assert_eq!(gate.dropped, 1);
        assert!(gate.paint(vec![1]).is_none());
        assert!(gate.prepare(now + WAIT).is_some());
    }
    #[test]
    fn timeout_quarantines_late_counterpart_instead_of_relabelling_it() {
        let now = std::time::Instant::now();
        let mut gate = Gate::default();
        let seq = gate.prepare(now).unwrap();
        gate.ready(seq);
        assert!(gate.begin());
        gate.observe(seq, Some(observation(seq)));
        assert!(gate.expire(now + WAIT));
        assert_eq!(gate.dropped, 1);
        assert!(
            gate.prepare(now + WAIT).is_none(),
            "cannot start a new frame over an orphan"
        );
        assert!(
            gate.paint(vec![1]).is_none(),
            "late paint is discarded, never stamped anew"
        );
        assert!(gate.prepare(now + WAIT).is_some());
    }
    #[test]
    fn unsolicited_stale_empty_and_duplicate_parts_never_produce_a_frame() {
        let now = std::time::Instant::now();
        let mut gate = Gate::default();
        assert!(gate.paint(vec![0]).is_none());
        let seq = gate.prepare(now).unwrap();
        assert!(gate.observe(seq + 1, Some(observation(seq + 1))).is_none());
        gate.ready(seq);
        assert!(gate.begin());
        gate.observe(seq, None);
        assert!(gate.paint(vec![1]).is_none());
        let seq = gate.prepare(now).unwrap();
        gate.ready(seq);
        assert!(gate.begin());
        gate.paint(vec![1]);
        gate.paint(vec![2]);
        assert!(
            gate.observe(seq, Some(observation(seq))).is_none(),
            "duplicate paint makes the pair ambiguous"
        );
        assert!(gate.dropped >= 3);
    }
    #[test]
    fn marker_parser_rejects_nonfinite_times_bad_hashes_and_broken_segments() {
        let marker = format!("7:{}:{}:696e:250:1:0", "a".repeat(64), "b".repeat(64));
        let parsed = parse(&marker).unwrap();
        assert_eq!(parsed.segment_id, "in");
        assert_eq!(f64::from_bits(parsed.time_ms_bits), 250.0);
        for bad in [
            marker.replace(":250:", ":NaN:"),
            marker.replace(":250:", ":-1:"),
            marker.replace(":696e:", ":zz:"),
            marker.replace(&"a".repeat(64), "short"),
            format!("{marker}:extra"),
        ] {
            assert!(parse(&bad).is_none(), "{bad}");
        }
    }
}
