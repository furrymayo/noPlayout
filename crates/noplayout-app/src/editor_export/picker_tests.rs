//! D16 real rfd value mapping and close/exit supervision; no platform UI mocks.
use super::*;
use rfd::controlled::{PickError, PickErrorKind, PickOutcome};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
#[test]
fn controlled_no_parent_and_unavailable_are_distinct_from_app_parent_refusal() {
    for kind in [PickErrorKind::NoParent, PickErrorKind::SheetUnavailable] {
        let error = map_result(Err(PickError {
            kind,
            stage: "sheet",
            code: None,
        }))
        .err()
        .unwrap();
        assert_eq!(
            serde_json::to_value(error).unwrap()["code"],
            "pickerUnavailable"
        );
    }
}
#[test]
fn controlled_platform_and_thread_loss_preserve_stage_and_code_without_paths() {
    for kind in [PickErrorKind::Platform, PickErrorKind::ThreadLost] {
        let error = map_result(Err(PickError {
            kind,
            stage: "show",
            code: Some(0x80004005u32 as i32 as i64),
        }))
        .err()
        .unwrap();
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["code"], "pickerFailed");
        assert_eq!(value["stage"], "show");
        assert_eq!(value["platformCode"], 0x80004005u32 as i32 as i64);
    }
}
#[test]
fn real_cancelled_and_dismissed_values_are_successful_distinct_noops() {
    assert!(matches!(
        map_result(Ok(PickOutcome::Cancelled)),
        Ok(Selection::Cancelled)
    ));
    assert!(matches!(
        map_result(Ok(PickOutcome::Dismissed)),
        Ok(Selection::Dismissed)
    ));
}
#[test]
fn close_and_exit_request_dismiss_but_hold_the_permit_until_the_real_typed_future_resolves() {
    for exit in [false, true] {
        let choosing = Choosing::default();
        let guard = choosing.begin();
        let calls = Arc::new(AtomicUsize::new(0));
        let called = calls.clone();
        guard.attach(Arc::new(move || {
            called.fetch_add(1, Ordering::SeqCst);
        }));
        let flight = super::super::runtime::Flight::default();
        let permit = flight.acquire().unwrap();
        let (tx, mut rx) = tauri::async_runtime::channel(1);
        let task = tauri::async_runtime::spawn(async move {
            let _permit = permit;
            guard.resolve(async move { rx.recv().await.unwrap() }).await
        });
        choosing.window_event("health");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        if exit {
            choosing.exit();
        } else {
            choosing.window_event("main");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(flight.acquire().is_err());
        tx.try_send(Ok(PickOutcome::Dismissed)).unwrap();
        assert!(matches!(
            tauri::async_runtime::block_on(task).unwrap(),
            Ok(Selection::Dismissed)
        ));
        assert!(flight.acquire().is_ok());
        choosing.exit();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
#[test]
fn close_before_handle_install_is_not_lost() {
    let choosing = Choosing::default();
    let guard = choosing.begin();
    choosing.window_event("main");
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    guard.attach(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop(guard);
    choosing.exit();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
