use super::applied::PrivateIdentity;
use crate::hostbus::wire::{Action, Method, PageResult};
use serde_json::json;
fn action(seq: u64, method: Method) -> Action {
    Action {
        revision: 0,
        seq,
        ts: crate::time::TimeSource::with_run("private-identity".into()).now(),
        instance_id: "editor-instance".into(),
        generation: 1,
        method,
        params: json!({}),
    }
}
fn result(seq: u64, status: u16) -> PageResult {
    PageResult {
        seq,
        instance_id: "editor-instance".into(),
        generation: 1,
        status_code: status,
        status_message: None,
        current_step: None,
        payload: None,
        replay: false,
    }
}
#[test]
fn only_successfully_applied_private_actions_advance_identity_not_issuance_or_failure() {
    let mut state = PrivateIdentity::default();
    state.queued(&action(11, Method::Load));
    assert_eq!(state.current(), None);
    state.complete(&result(11, 200));
    assert_eq!(state.current(), Some(11));
    state.queued(&action(13, Method::CustomAction));
    assert_eq!(state.current(), Some(11));
    state.complete(&result(13, 422));
    assert_eq!(state.current(), Some(11));
    state.queued(&action(15, Method::CustomAction)); // unanswered
    assert_eq!(state.current(), Some(11));
    state.queued(&action(17, Method::CustomAction));
    state.complete(&result(17, 200));
    assert_eq!(state.current(), Some(17));
    state.complete(&result(999, 200));
    assert_eq!(state.current(), Some(17));
}
#[test]
fn wrong_instance_and_generation_cannot_advance_the_receipt() {
    let mut state = PrivateIdentity::default();
    state.queued(&action(11, Method::Load));
    let mut wrong = result(11, 200);
    wrong.generation = 2;
    state.complete(&wrong);
    assert_eq!(state.current(), None);
    state.complete(&result(11, 200));
    assert_eq!(state.current(), Some(11));
    state.queued(&action(13, Method::UpdateAction));
    let mut wrong = result(13, 200);
    wrong.instance_id = "another-instance".into();
    state.complete(&wrong);
    assert_eq!(state.current(), Some(11));
}
#[test]
fn an_applied_out_of_range_sequence_fails_closed_instead_of_retaining_a_valid_old_one() {
    let mut state = PrivateIdentity::default();
    state.queued(&action(11, Method::Load));
    state.complete(&result(11, 200));
    let seq = u64::from(u32::MAX) + 1;
    state.queued(&action(seq, Method::CustomAction));
    state.complete(&result(seq, 200));
    assert_eq!(state.current(), None);
}

#[test]
fn a_late_success_after_timeout_cannot_advance_or_notify_the_painter() {
    let mut state = PrivateIdentity::default();
    state.queued(&action(11, Method::Load));
    assert!(state.complete(&result(11, 200)));
    state.queued(&action(13, Method::CustomAction));
    state.retain_pending(|seq| *seq != 13);
    assert!(!state.complete(&result(13, 200)));
    assert_eq!(state.current(), Some(11));
    state.queued(&action(17, Method::CustomAction));
    state.cancel_pending();
    assert!(!state.complete(&result(17, 200)));
    assert_eq!(state.current(), Some(11));
}

#[test]
fn successful_dispose_is_also_a_real_applied_host_action() {
    let mut state = PrivateIdentity::default();
    state.queued(&action(11, Method::Load));
    assert!(state.complete(&result(11, 200)));
    state.queued(&action(13, Method::Dispose));
    assert!(!state.complete(&result(13, 422)));
    assert_eq!(state.current(), Some(11));
    state.queued(&action(17, Method::Dispose));
    assert!(state.complete(&result(17, 200)));
    assert_eq!(state.current(), Some(17));
    state.queued(&action(19, Method::Load));
    assert!(state.complete(&result(19, 200)));
    assert_eq!(state.current(), Some(19));
}
