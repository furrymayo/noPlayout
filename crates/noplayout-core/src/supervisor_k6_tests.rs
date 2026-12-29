use super::*;

#[test]
fn t5_configure_deadline_exact_boundaries() {
    let sent = Instant::now();
    let at = |ms| sent + Duration::from_millis(ms);
    assert_eq!(
        output_pong_deadline(Some(sent), at(2499)),
        Duration::from_millis(2500)
    );
    assert_eq!(
        output_pong_deadline(Some(sent), at(2500)),
        Duration::from_millis(2500)
    );
    for ms in [2501, 2600] {
        assert!(
            Duration::from_millis(ms) > output_pong_deadline(Some(sent), at(ms)),
            "hung configure must fail at {ms} ms"
        );
    }
    assert!(!(Duration::from_millis(2499) > output_pong_deadline(Some(sent), at(2499))));
}

#[test]
fn t6_normal_deadline_and_absolute_configure_cap() {
    let sent = Instant::now();
    let at = |ms| sent + Duration::from_millis(ms);
    let normal = output_pong_deadline(None, sent);
    assert_eq!(normal, Duration::from_millis(500));
    assert!(Duration::from_millis(499) < normal);
    assert!(Duration::from_millis(501) > normal);
    // A recent Pong followed by silence, with a permanently missing configure ack.
    // Judge elapsed since send, NOT pong age: no rolling/unbounded grace.
    assert!(Duration::from_millis(600) < output_pong_deadline(Some(sent), at(2499)));
    assert!(Duration::from_millis(600) > output_pong_deadline(Some(sent), at(2501)));
    assert_eq!(
        output_pong_deadline(None, at(600)),
        normal,
        "ack clears the marker"
    );
}

fn output_config() -> noplayout_proto::OutputConfig {
    noplayout_proto::OutputConfig {
        ndi: None,
        monitor: noplayout_proto::MonitorConfig::default(),
    }
}

/// A supervisor whose output handle has no process: `connected` sends succeed, else fail.
fn state_supervisor(connected: bool) -> (Supervisor, Box<dyn std::any::Any + Send>) {
    let (handle, keeper) = ChildHandle::detached_output(connected);
    let data = std::env::temp_dir().join(format!("k6-state-{}", crate::new_token()));
    let sup = Supervisor::with_standby(
        Env {
            channel: "1".into(),
            run: crate::new_token(),
            port: 1,
            data: data.clone(),
            format: Format::HD1080P5994,
            mode: DriveMode::A,
            epoch_mono_ns: noplayout_frames::clock::mono_ns(),
            bus: HostBus::start(&[], crate::time::TimeSource::new(), None, None),
            rings: Registry::new(data.join("rings.txt")),
            output: None,
            output_config: output_config(),
            renderer_exe: data.join("missing-renderer"),
            monitor: None,
            hub: None,
            preview: crate::preview_policy::Policy::default().subscribe(),
        },
        HealthState::new(),
        Some(handle),
        false,
    );
    (sup, keeper)
}

fn configured() -> Event {
    Event::OutputConfigured {
        config: output_config(),
        ok: true,
        why: None,
    }
}

fn grace(sup: &Supervisor) -> (Option<Instant>, u32) {
    let out = sup.output.as_ref().unwrap();
    (out.configure_sent, out.configure_inflight)
}

#[tokio::test]
async fn failed_configure_output_send_marks_no_grace() {
    let (mut sup, _keeper) = state_supervisor(false);
    sup.configure_output().await;
    assert_eq!(
        grace(&sup),
        (None, 0),
        "an unsent configure must neither open grace nor count as in flight"
    );
}

#[tokio::test]
async fn configure_grace_ends_when_every_sent_configure_is_answered() {
    let (mut sup, _keeper) = state_supervisor(true);
    sup.configure_output().await;
    let (first, n) = grace(&sup);
    assert_eq!(n, 1);
    // A second configure queued behind the first (startup + live Apply on the output's
    // serial control thread): the marker moves to the latest send.
    sup.configure_output().await;
    let (latest, n) = grace(&sup);
    assert_eq!(n, 2);
    assert!(latest.unwrap() >= first.unwrap());
    // The first ack must not end the grace of the configure still running behind it.
    sup.output_event(configured()).await;
    assert_eq!(grace(&sup), (latest, 1));
    sup.output_event(Event::OutputConfigured {
        config: output_config(),
        ok: false,
        why: Some("nack also answers".into()),
    })
    .await;
    assert_eq!(grace(&sup), (None, 0), "every configure answered");
    // A stray ack (e.g. from before a respawn reset) cannot underflow the count.
    sup.output_event(configured()).await;
    assert_eq!(grace(&sup), (None, 0));
}

#[test]
fn configure_deadline_tracks_output_rebuild_drain() {
    let source = include_str!("../../noplayout-output/src/ndi_sink.rs");
    let decl = source
        .lines()
        .find(|line| line.starts_with("pub const REBUILD_DRAIN:"))
        .unwrap();
    let ms: u64 = decl
        .split("Duration::from_millis(")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .replace('_', "")
        .parse()
        .unwrap();
    assert_eq!(
        CONFIGURE_PONG_DEADLINE,
        Duration::from_millis(ms) + Duration::from_secs(1)
    );
}
