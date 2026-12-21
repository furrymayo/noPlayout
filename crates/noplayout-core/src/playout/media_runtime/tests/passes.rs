use super::*;

pub(super) fn summaries(rx: &mut broadcast::Receiver<PlayoutEvent>) -> Vec<Value> {
    let mut result = vec![];
    while let Ok(event) = rx.try_recv() {
        if let Some(summary) = event.payload.get("summary") {
            result.push(summary.clone());
        }
    }
    result
}

pub(super) fn failed() -> FetchResult {
    FetchResult::Failed(FetchError {
        category: ErrorCategory::Unreachable,
        status: None,
        hops: 0,
        approval_host: None,
    })
}

#[tokio::test]
async fn show_open_summary_waits_for_all_fetches() {
    let mut actor = actor_with_items(3);
    let mut rx = actor.events.subscribe();
    actor.media_open_pass();
    assert!(
        summaries(&mut rx).is_empty(),
        "no immediate summary while checks run"
    );
    complete_fetch(
        &mut actor,
        "https://img.test/0.png".into(),
        FetchKind::Pin,
        failed(),
    );
    assert!(summaries(&mut rx).is_empty());
    complete_fetch(
        &mut actor,
        "https://img.test/1.png".into(),
        FetchKind::Pin,
        failed(),
    );
    assert!(summaries(&mut rx).is_empty());
    complete_fetch(
        &mut actor,
        "https://img.test/2.png".into(),
        FetchKind::Pin,
        failed(),
    );
    assert_eq!(
        summaries(&mut rx),
        vec![
            json!({"trigger":"showOpen","total":3,"saved":0,"notSaved":3,"blanked":0,"changed":0,"failedKeptCopy":0})
        ]
    );
    actor.media.reset();
}

#[tokio::test]
async fn check_all_summary_supersedes_unfinished_open_pass() {
    let mut actor = actor_with_items(2);
    let mut rx = actor.events.subscribe();
    actor.media_open_pass();
    actor.media_refresh(None).unwrap();
    assert!(summaries(&mut rx).is_empty());
    for i in 0..2 {
        complete_fetch(
            &mut actor,
            format!("https://img.test/{i}.png"),
            FetchKind::Pin,
            failed(),
        );
    }
    assert_eq!(
        summaries(&mut rx),
        vec![
            json!({"trigger":"checkAll","total":2,"saved":0,"notSaved":2,"blanked":0,"changed":0,"failedKeptCopy":0})
        ]
    );
    actor.media.reset();
}

pub(super) fn stored(side: u32) -> FetchResult {
    FetchResult::Stored {
        sha256: crate::media::sha256_hex(&png(side, side)),
        media_type: crate::media::MediaType::Png,
        bytes: png(side, side).len() as u64,
        width: side,
        height: side,
        etag: None,
        last_modified: None,
    }
}

#[tokio::test]
async fn show_open_summary_waits_for_unused_checks_without_counting_their_outcomes() {
    for result in [stored(16), failed()] {
        let mut actor = actor_with_items(1);
        let unused = "https://img.test/unused.png";
        actor.media_enqueue(unused.into(), FetchKind::Pin);
        complete_fetch(&mut actor, unused.into(), FetchKind::Pin, stored(8));
        let mut rx = actor.events.subscribe();
        actor.media_open_pass();
        complete_fetch(
            &mut actor,
            "https://img.test/0.png".into(),
            FetchKind::Pin,
            stored(8),
        );
        assert!(actor.media.in_flight.contains_key(unused));
        assert!(
            summaries(&mut rx).is_empty(),
            "every check queued at open must finish before the summary"
        );
        complete_fetch(
            &mut actor,
            unused.into(),
            FetchKind::VerifyThenFetch,
            result,
        );
        assert_eq!(
            summaries(&mut rx),
            vec![
                json!({"trigger":"showOpen","total":1,"saved":1,"notSaved":0,"blanked":0,"changed":0,"failedKeptCopy":0})
            ]
        );
        actor.media.reset();
    }
}

#[tokio::test]
async fn check_all_summary_does_not_inherit_unused_open_checks() {
    let mut actor = actor_with_items(1);
    let unused = "https://img.test/unused.png";
    actor.media_enqueue(unused.into(), FetchKind::Pin);
    complete_fetch(&mut actor, unused.into(), FetchKind::Pin, stored(8));
    let mut rx = actor.events.subscribe();
    actor.media_open_pass();
    actor.media_refresh(None).unwrap();
    complete_fetch(
        &mut actor,
        "https://img.test/0.png".into(),
        FetchKind::Pin,
        stored(8),
    );
    assert!(actor.media.in_flight.contains_key(unused));
    assert_eq!(
        summaries(&mut rx),
        vec![
            json!({"trigger":"checkAll","total":1,"saved":1,"notSaved":0,"blanked":0,"changed":0,"failedKeptCopy":0})
        ]
    );
    complete_fetch(
        &mut actor,
        unused.into(),
        FetchKind::VerifyThenFetch,
        stored(16),
    );
    assert!(summaries(&mut rx).is_empty());
    actor.media.reset();
}

#[tokio::test]
async fn check_all_summary_counts_changed_failed_kept_and_blanked() {
    let mut actor = actor_with_items(3);
    for i in 0..2 {
        actor.media_enqueue(format!("https://img.test/{i}.png"), FetchKind::Pin);
        complete_fetch(
            &mut actor,
            format!("https://img.test/{i}.png"),
            FetchKind::Pin,
            stored(8),
        );
    }
    let mut rx = actor.events.subscribe();
    actor.media_refresh(None).unwrap();
    complete_fetch(
        &mut actor,
        "https://img.test/0.png".into(),
        FetchKind::Pin,
        stored(16),
    );
    assert!(summaries(&mut rx).is_empty());
    complete_fetch(
        &mut actor,
        "https://img.test/1.png".into(),
        FetchKind::Pin,
        failed(),
    );
    assert!(summaries(&mut rx).is_empty());
    complete_fetch(
        &mut actor,
        "https://img.test/2.png".into(),
        FetchKind::Pin,
        FetchResult::Failed(FetchError {
            category: ErrorCategory::UnsafeSvg,
            status: None,
            hops: 0,
            approval_host: None,
        }),
    );
    assert_eq!(
        summaries(&mut rx),
        vec![
            json!({"trigger":"checkAll","total":3,"saved":2,"notSaved":1,"blanked":1,"changed":1,"failedKeptCopy":1})
        ]
    );
    assert_eq!(
        (
            actor.media.total,
            actor.media.not_saved,
            actor.media.blanked
        ),
        (3, 1, 1)
    );
    actor.media.reset();
}

#[tokio::test]
async fn no_fetch_pass_reports_blanked_and_empty_show_is_silent() {
    let mut actor = actor_with_items(1);
    let id = actor.show.document().items[0].id;
    actor
        .show
        .apply(Edit::SetData {
            item_id: id,
            data: json!({"logo":"http://localhost/logo.png"})
                .as_object()
                .unwrap()
                .clone(),
        })
        .unwrap();
    let mut rx = actor.events.subscribe();
    actor.media_open_pass();
    assert_eq!(
        summaries(&mut rx),
        vec![
            json!({"trigger":"showOpen","total":1,"saved":0,"notSaved":1,"blanked":1,"changed":0,"failedKeptCopy":0})
        ]
    );
    actor.media.reset();
    actor.show = Rundown::new(Show::new("Empty")).unwrap();
    actor.media_open_pass();
    assert!(summaries(&mut rx).is_empty());
}
