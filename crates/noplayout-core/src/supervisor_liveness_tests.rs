//! ADR 0207: K3a's silence restarts at a live answer from the authoritative page, as it does
//! at a beat; nothing else a page sends counts.
//!
//! Every case drives the real channel state (`ChannelState::page_at` / `pages_at`) at
//! controlled instants and judges it with the supervisor's own K3a functions (`beat_line`,
//! `k3a_stalled`) at every millisecond, before and after each message. So each phase the
//! supervisor's 100 ms tick can fall on is covered, and no outcome depends on the host
//! scheduler, the socket or the wall clock.
use super::*;
use crate::hostbus::state::{ChannelState, Command, ConnId, Dispatched, Phase, Target};
use crate::hostbus::wire::{HostUp, PageResult, Register, Role};
use serde_json::json;

const ACTIVE: ConnId = 1;
const STANDBY: ConnId = 2;
const LAYER: u32 = 10;
/// Long past the first-beat allowance: every case is on the ordinary K3a path.
const JUDGED: Duration = Duration::from_secs(60);

/// One channel: the active's program page on [`ACTIVE`], a standby's on [`STANDBY`], both
/// beating at 0 ms. `t0` is 0 ms; every message carries its own instant.
struct Bus {
    s: ChannelState,
    t0: Instant,
    n: u64,
}

impl Bus {
    fn new() -> Self {
        let mut s = ChannelState::new("1", crate::time::TimeSource::with_run("r".into()));
        let reg = |inc, tok: &str| Register {
            channel: "1".into(),
            role: Role::Program,
            host_version: "t".into(),
            last_seq: None,
            inc: Some(inc),
            token: Some(tok.into()),
        };
        let a = s.new_incarnation("ta".into());
        s.register(ACTIVE, true, &reg(a, "ta")).unwrap();
        s.promote(a);
        let b = s.new_incarnation("tb".into());
        s.register(STANDBY, true, &reg(b, "tb")).unwrap();
        let mut bus = Bus {
            s,
            t0: Instant::now(),
            n: 0,
        };
        bus.beat(ACTIVE, 0);
        bus.beat(STANDBY, 0);
        bus
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    fn send(&mut self, conn: ConnId, ms: u64, msg: HostUp) {
        self.s.page_at(conn, msg, self.at(ms));
    }

    fn beat(&mut self, conn: ConnId, ms: u64) {
        self.n += 1;
        let beat = msg(
            json!({"type": "Beat", "n": self.n, "rafCount": self.n, "lagMs": 1.0,
            "lastAppliedSeq": 0}),
        );
        self.send(conn, ms, beat);
    }

    fn load(&mut self, layer: u32) -> Dispatched {
        self.s
            .dispatch(Command::Load {
                layer,
                graphic_url: "/g".into(),
                data: None,
                cued: false,
            })
            .unwrap()
            .0
    }

    fn update(&mut self) -> Dispatched {
        self.s
            .dispatch(Command::Update {
                target: Target::Layer(LAYER),
                data: json!({"n": 1}),
                skip_animation: false,
            })
            .unwrap()
            .0
    }

    fn answer(&mut self, conn: ConnId, ms: u64, d: &Dispatched) {
        self.send(conn, ms, result(d, false));
    }

    /// How long `conn` has been silent at `ms`, as the supervisor reads it (`beat_age_ms`).
    fn silent(&self, conn: ConnId, ms: u64) -> u64 {
        self.s
            .pages_at(self.at(ms))
            .into_iter()
            .find(|p| p.conn_id == conn)
            .expect("the page is registered")
            .beat_age_ms
    }

    /// `check`'s K3a verdict on the active at `ms`, with the channel as it is now.
    fn k3a(&self, ms: u64) -> bool {
        k3a_stalled(
            JUDGED,
            Duration::from_millis(self.silent(ACTIVE, ms)),
            beat_line(&self.s.instances()),
        )
    }

    /// The first millisecond in `range` at which K3a fires, with nothing sent meanwhile.
    fn first_k3a(&self, range: std::ops::RangeInclusive<u64>) -> Option<u64> {
        range.into_iter().find(|ms| self.k3a(*ms))
    }

    /// The active (and standby) beat every 100 ms over `from..=to`, with no K3a at any ms.
    fn beating(&mut self, from: u64, to: u64) {
        let mut t = from;
        while t <= to {
            assert_eq!(
                self.first_k3a(t.saturating_sub(100)..=t),
                None,
                "beating at {t}"
            );
            self.beat(ACTIVE, t);
            self.beat(STANDBY, t);
            t += 100;
        }
    }
}

fn msg(v: serde_json::Value) -> HostUp {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
}

fn result(d: &Dispatched, replay: bool) -> HostUp {
    HostUp::Result(PageResult {
        seq: d.seq,
        instance_id: d.instance_id.clone(),
        generation: d.generation,
        status_code: 200,
        status_message: None,
        current_step: None,
        payload: None,
        replay,
    })
}

/// What the channel holds when a liveness case sends its message: `l` a load and `c` an update,
/// both answered and committed at 0 ms, and `u` an update dispatched at 1000 ms, still pending.
struct Sent {
    l: Dispatched,
    c: Dispatched,
    u: Dispatched,
}

fn phase(bus: &Bus, d: &Dispatched) -> Phase {
    bus.s
        .instances()
        .into_iter()
        .find(|i| i.instance_id == d.instance_id)
        .expect("the instance")
        .phase
}

/// The E5 slow-load control on a controlled clock, and the Result→Beat gap race (Arm C of the
/// t_4965614d diagnosis) for every gap up to one line. The page beats until 1000 ms, the load
/// arrives right after that beat, the page is silent 1.7 s inside the 2 s loading line, answers
/// at 2700 ms and beats again `gap` ms later. Before ADR 0207 every tick inside the gap judged
/// the whole 1.7 s silence against 500 ms (the load had committed): K3a on a healthy page.
#[test]
fn a_slow_load_answered_before_its_next_beat_is_never_k3a_at_any_tick() {
    for gap in [0, 1, 40, 99, 100, 101, 250, 499, 500] {
        let mut bus = Bus::new();
        bus.beating(100, 1000);
        let d = bus.load(LAYER);
        assert_eq!(phase(&bus, &d), Phase::Loading);
        assert_eq!(
            bus.first_k3a(1000..=2700),
            None,
            "gap {gap}: during the load"
        );
        bus.answer(ACTIVE, 2700, &d);
        assert_eq!(phase(&bus, &d), Phase::Loaded, "the answer committed");
        assert_eq!(
            bus.silent(ACTIVE, 2700),
            0,
            "gap {gap}: the answer is a sign of life"
        );
        assert_eq!(
            bus.first_k3a(2700..=2700 + gap),
            None,
            "gap {gap}: K3a between the answer and the next beat (silent {} ms at the tick)",
            bus.silent(ACTIVE, 2700 + gap)
        );
        bus.beating(2700 + gap, 2700 + gap + 1000);
    }
}

/// Negative control: a page that answers its slow load and then blocks is still K3a, at the
/// first instant its silence since the answer passes the line. The line is 500 ms once nothing
/// is loading, and still 2 s while another load on the channel is.
#[test]
fn a_page_that_answers_then_hangs_is_k3a_one_line_after_its_answer() {
    let mut bus = Bus::new();
    bus.beating(100, 1000);
    let d = bus.load(LAYER);
    bus.answer(ACTIVE, 2700, &d);
    assert_eq!(bus.first_k3a(2700..=10_000), Some(2700 + 501));

    let mut bus = Bus::new();
    bus.beating(100, 1000);
    let first = bus.load(LAYER);
    let second = bus.load(LAYER + 1);
    bus.answer(ACTIVE, 1900, &first);
    assert_eq!(phase(&bus, &second), Phase::Loading);
    assert_eq!(bus.first_k3a(1900..=10_000), Some(1900 + 2001));
}

/// Negative control: a load that is never answered still fails on the 2 s loading line, timed
/// from the page's last beat. The engine's own deadline answer (504, ADR 0062) is not the page
/// showing life: it changes the line, never the silence.
#[test]
fn a_load_that_is_never_answered_still_hits_the_loading_line() {
    let mut bus = Bus::new();
    bus.beating(100, 1000);
    let d = bus.load(LAYER);
    assert_eq!(bus.first_k3a(1000..=10_000), Some(1000 + 2001));
    bus.s.expire(bus.at(60_000));
    assert_eq!(
        phase(&bus, &d),
        Phase::LoadFailed,
        "the deadline answer committed"
    );
    assert_eq!(bus.silent(ACTIVE, 60_000), 59_000);
    assert!(bus.k3a(60_000));
}

/// Which page messages count as liveness (ADR 0207 §1). The active beats at 1000 ms, then at
/// 1300 ms sends one message and nothing after it. Only a live `Result` from the authoritative
/// page restarts its silence (K3a at 1801); everything else leaves K3a at 1501, the same as
/// sending nothing. A standby's live answer does not restart the standby's silence either
/// (its staleness feeds K3b and eligibility, ADR 0067/0079).
#[test]
fn only_a_live_answer_from_the_authoritative_page_counts_as_liveness() {
    let ts = json!({"utcUs": 1, "mono": {"run": "r", "us": 2}});
    // Each case: what the active (or the standby) sends at 1300 ms, and K3a's first ms after.
    type Case = (
        &'static str,
        ConnId,
        fn(&Sent, &serde_json::Value) -> HostUp,
        u64,
    );
    let cases: [Case; 11] = [
        (
            "live answer to a pending action",
            ACTIVE,
            |s, _| result(&s.u, false),
            1801,
        ),
        (
            "live answer the engine already committed (compared only)",
            ACTIVE,
            |s, _| result(&s.c, false),
            1801,
        ),
        (
            "live repeated answer to a load",
            ACTIVE,
            |s, _| result(&s.l, false),
            1801,
        ),
        ("replayed answer", ACTIVE, |s, _| result(&s.c, true), 1501),
        (
            "Synced",
            ACTIVE,
            |s, _| HostUp::Synced { seq: s.c.seq },
            1501,
        ),
        (
            "PageError",
            ACTIVE,
            |_, _| msg(json!({"type": "PageError", "text": "x"})),
            1501,
        ),
        (
            "CheckpointResult",
            ACTIVE,
            |s, ts| {
                msg(
                    json!({"type": "CheckpointResult", "instanceId": s.l.instance_id,
                    "generation": s.l.generation, "frontierSeq": s.c.seq, "cutTs": ts,
                    "state": {}}),
                )
            },
            1501,
        ),
        (
            "CheckpointDeferred",
            ACTIVE,
            |s, _| msg(json!({"type": "CheckpointDeferred", "instanceId": s.l.instance_id})),
            1501,
        ),
        (
            "Register",
            ACTIVE,
            |_, _| {
                msg(
                    json!({"type": "Register", "channel": "1", "role": "program",
                    "hostVersion": "t", "inc": 1, "token": "ta"}),
                )
            },
            1501,
        ),
        (
            "standby's live answer",
            STANDBY,
            |s, _| result(&s.u, false),
            1501,
        ),
        (
            "standby's Synced",
            STANDBY,
            |s, _| HostUp::Synced { seq: s.u.seq },
            1501,
        ),
    ];
    // Every page message kind has a row above: a new kind must be classified here.
    let _exhaustive = |m: &HostUp| match m {
        HostUp::Register(_)
        | HostUp::Result(_)
        | HostUp::Beat { .. }
        | HostUp::Synced { .. }
        | HostUp::PageError { .. }
        | HostUp::CheckpointResult { .. }
        | HostUp::CheckpointDeferred { .. } => (),
    };
    for (what, conn, make, k3a_at) in cases {
        let mut bus = Bus::new();
        let l = bus.load(LAYER);
        bus.answer(ACTIVE, 0, &l);
        bus.answer(STANDBY, 0, &l);
        let c = bus.update();
        bus.answer(ACTIVE, 0, &c);
        bus.answer(STANDBY, 0, &c);
        bus.beating(100, 1000);
        let u = bus.update();
        let sent = Sent { l, c, u };
        bus.send(conn, 1300, make(&sent, &ts));
        assert_eq!(bus.first_k3a(1000..=10_000), Some(k3a_at), "{what}");
        assert_eq!(
            bus.silent(STANDBY, 1300),
            300,
            "{what}: the standby's silence"
        );
    }
}
