//! noPlayout D16 additive controlled-folder API. Upstream entry points are untouched.
use crate::{AsyncFileDialog, FileHandle};
#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;
use std::{
    future::Future,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
};

#[derive(Debug)]
pub enum PickOutcome {
    Picked(FileHandle),
    Cancelled,
    Dismissed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickErrorKind {
    NoParent,
    SheetUnavailable,
    Platform,
    ThreadLost,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickError {
    pub kind: PickErrorKind,
    pub stage: &'static str,
    pub code: Option<i64>,
}
impl PickError {
    pub(crate) fn new(kind: PickErrorKind, stage: &'static str, code: Option<i64>) -> Self {
        Self { kind, stage, code }
    }
}
struct Shared {
    phase: AtomicU8,
    dispatch: Mutex<()>,
    #[cfg(target_os = "macos")]
    panel: Mutex<
        Option<dispatch2::MainThreadBound<crate::backend::macos::file_dialog::panel_ffi::Panel>>,
    >,
    #[cfg(target_os = "windows")]
    thread_id: std::sync::atomic::AtomicU32,
    #[cfg(any(target_os = "windows", test))]
    helper: Mutex<Option<std::thread::JoinHandle<()>>>,
    #[cfg(any(target_os = "windows", test))]
    closer_wake: std::sync::Condvar,
    #[cfg(target_os = "windows")]
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    #[cfg(all(target_os = "windows", test))]
    before_check: Option<Arc<windows_tests::Gate>>,
    #[cfg(all(target_os = "windows", test))]
    before_show: Option<Arc<windows_tests::Gate>>,
    #[cfg(all(target_os = "windows", test))]
    expected_owner: usize,
    #[cfg(all(target_os = "windows", test))]
    observed_visible: std::sync::atomic::AtomicBool,
    #[cfg(all(target_os = "windows", test))]
    observed_owner: std::sync::atomic::AtomicBool,
    #[cfg(all(target_os = "windows", test))]
    closer_tick_observed: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    synthetic: bool,
}
impl Shared {
    fn new() -> Self {
        Self {
            phase: AtomicU8::new(0),
            dispatch: Mutex::new(()),
            #[cfg(target_os = "macos")]
            panel: Mutex::new(None),
            #[cfg(target_os = "windows")]
            thread_id: std::sync::atomic::AtomicU32::new(0),
            #[cfg(any(target_os = "windows", test))]
            helper: Mutex::new(None),
            #[cfg(any(target_os = "windows", test))]
            closer_wake: std::sync::Condvar::new(),
            #[cfg(target_os = "windows")]
            worker: Mutex::new(None),
            #[cfg(all(target_os = "windows", test))]
            before_check: None,
            #[cfg(all(target_os = "windows", test))]
            before_show: None,
            #[cfg(all(target_os = "windows", test))]
            expected_owner: 0,
            #[cfg(all(target_os = "windows", test))]
            observed_visible: std::sync::atomic::AtomicBool::new(false),
            #[cfg(all(target_os = "windows", test))]
            observed_owner: std::sync::atomic::AtomicBool::new(false),
            #[cfg(all(target_os = "windows", test))]
            closer_tick_observed: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            synthetic: false,
        }
    }
    fn requested(&self) -> bool {
        self.phase.load(Ordering::Acquire) == 1
    }
    fn finish(&self) -> bool {
        let _dispatch = self.dispatch.lock().unwrap();
        let requested = self.phase.swap(2, Ordering::AcqRel) == 1;
        #[cfg(any(target_os = "windows", test))]
        self.closer_wake.notify_all();
        #[cfg(any(target_os = "windows", test))]
        let helper = self.helper.lock().unwrap().take();
        drop(_dispatch);
        // Keep the dialog thread id alive until the closer can no longer enumerate
        // it: a recycled thread id must never receive a late WM_CLOSE.
        #[cfg(any(target_os = "windows", test))]
        if let Some(helper) = helper {
            let _ = helper.join();
        }
        requested
    }
}
#[derive(Clone)]
pub struct DismissHandle {
    state: Arc<Shared>,
}
impl DismissHandle {
    /// Request closure without waiting for the main loop or making cross-thread COM calls.
    pub fn dismiss(&self) -> bool {
        let _dispatch = self.state.dispatch.lock().unwrap();
        if self
            .state
            .phase
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        #[cfg(any(target_os = "windows", test))]
        self.state.closer_wake.notify_all();
        #[cfg(test)]
        if self.state.synthetic {
            return true;
        }
        request_dismiss(self.state.clone());
        true
    }
}
impl AsyncFileDialog {
    /// Sheet-only on macOS; owned STA dialog on Windows. Keep the explicit owner
    /// alive through construction; the app additionally checks live native ownership.
    pub fn pick_folder_controlled(
        self,
    ) -> Result<
        (
            DismissHandle,
            impl Future<Output = Result<PickOutcome, PickError>> + Send,
        ),
        PickError,
    > {
        self.controlled_with_state(Arc::new(Shared::new()))
    }
    fn controlled_with_state(
        self,
        state: Arc<Shared>,
    ) -> Result<
        (
            DismissHandle,
            impl Future<Output = Result<PickOutcome, PickError>> + Send,
        ),
        PickError,
    > {
        use raw_window_handle::RawWindowHandle;
        let valid = match self.file_dialog.parent {
            #[cfg(target_os = "macos")]
            Some(RawWindowHandle::AppKit(_)) => true,
            #[cfg(target_os = "windows")]
            Some(RawWindowHandle::Win32(_)) => true,
            _ => false,
        };
        if !valid {
            return Err(PickError::new(PickErrorKind::NoParent, "parent", None));
        }
        let handle = DismissHandle {
            state: state.clone(),
        };
        let (tx, rx) = crate::oneshot::channel();
        start(self.file_dialog, state, tx)?;
        Ok((handle, receive(rx)))
    }
}
async fn receive(
    rx: crate::oneshot::Receiver<Result<PickOutcome, PickError>>,
) -> Result<PickOutcome, PickError> {
    rx.await
        .map_err(|_| PickError::new(PickErrorKind::ThreadLost, "completion", None))?
}
#[cfg(any(target_os = "macos", test))]
fn mac_response(
    response: i64,
    path: Option<PathBuf>,
    dismissed: bool,
) -> Result<PickOutcome, PickError> {
    match response {
        1 => path
            .map(|path| PickOutcome::Picked(FileHandle::wrap(path)))
            .ok_or_else(|| PickError::new(PickErrorKind::Platform, "result", None)),
        0 => Ok(if dismissed {
            PickOutcome::Dismissed
        } else {
            PickOutcome::Cancelled
        }),
        code => Err(PickError::new(
            PickErrorKind::Platform,
            "result",
            Some(code),
        )),
    }
}
/// Classify a failed HRESULT. Success obtains the actual shell-item path separately.
#[cfg(any(target_os = "windows", test))]
fn classify(stage: &'static str, hresult: i64) -> Result<PickOutcome, PickError> {
    if stage == "show" && hresult == 0x800704c7u32 as i32 as i64 {
        Ok(PickOutcome::Cancelled)
    } else {
        Err(PickError::new(
            PickErrorKind::Platform,
            stage,
            Some(hresult),
        ))
    }
}
#[cfg(any(target_os = "windows", test))]
fn classify_show(hr: i64, dismissed: bool) -> Result<PickOutcome, PickError> {
    match classify("show", hr) {
        Ok(PickOutcome::Cancelled) if dismissed => Ok(PickOutcome::Dismissed),
        result => result,
    }
}
#[cfg(target_os = "windows")]
pub(crate) fn platform_error(stage: &'static str, hr: i32) -> PickError {
    match classify(stage, i64::from(hr)) {
        Err(error) => error,
        Ok(_) => PickError::new(PickErrorKind::Platform, stage, Some(i64::from(hr))),
    }
}

#[cfg(target_os = "macos")]
#[allow(
    unused_unsafe,
    reason = "published objc2 0.3.1 requires these blocks; newer workspace bindings mark the same methods safe"
)]
fn start(
    opt: crate::FileDialog,
    state: Arc<Shared>,
    tx: crate::oneshot::Sender<Result<PickOutcome, PickError>>,
) -> Result<(), PickError> {
    use crate::backend::macos::{file_dialog::panel_ffi::Panel, utils::run_on_main};
    use objc2_app_kit::NSApplication;
    // The existing dispatcher refuses a non-running background caller. Contain that
    // refusal; this constructor has no run_modal branch or implicit-parent lookup.
    let backup = state.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        run_on_main(move |mtm| {
            let result = (|| {
                let app = NSApplication::sharedApplication(mtm);
                // SAFETY: run_on_main supplied the actual main-thread marker; NSApp is live.
                if !unsafe { app.isRunning() } {
                    return Err(PickError::new(
                        PickErrorKind::SheetUnavailable,
                        "running",
                        None,
                    ));
                }
                let raw = opt
                    .parent
                    .as_ref()
                    .ok_or_else(|| PickError::new(PickErrorKind::NoParent, "parent", None))?;
                let raw = match raw {
                    raw_window_handle::RawWindowHandle::AppKit(raw) => raw,
                    _ => return Err(PickError::new(PickErrorKind::NoParent, "parent", None)),
                };
                // SAFETY: explicit owner is live through construction; main-thread access
                // retains its NSView before obtaining/retaining the associated NSWindow.
                let view = unsafe {
                    objc2::rc::Retained::retain(
                        raw.ns_view.as_ptr().cast::<objc2_app_kit::NSView>(),
                    )
                }
                .ok_or_else(|| PickError::new(PickErrorKind::NoParent, "parent", None))?;
                let parent = view.window().ok_or_else(|| {
                    PickError::new(PickErrorKind::SheetUnavailable, "parent", None)
                })?;
                // SAFETY: retained live explicit NSWindow, accessed on the main thread.
                if !parent.isVisible() || unsafe { parent.attachedSheet() }.is_some() {
                    return Err(PickError::new(
                        PickErrorKind::SheetUnavailable,
                        "sheet",
                        None,
                    ));
                }
                let panel = Panel::build_pick_folder(&opt, mtm);
                *state.panel.lock().unwrap() = Some(dispatch2::MainThreadBound::new(panel, mtm));
                let tx = Mutex::new(Some(tx));
                let completion_state = state.clone();
                let completion = block2::RcBlock::new(move |response: isize| {
                    let panel = completion_state.panel.lock().unwrap().take();
                    let path = panel.as_ref().and_then(|panel| {
                        // SAFETY: AppKit invokes sheet completion on main; the retained
                        // panel and its returned URL remain alive throughout conversion.
                        unsafe { panel.get(mtm).panel.URL().and_then(|url| url.path()) }
                            .map(|path| PathBuf::from(path.to_string()))
                    });
                    let dismissed = completion_state.finish();
                    let result = mac_response(response as i64, path, dismissed);
                    drop(panel); // release the sheet wrapper on main, never a polling thread
                    if let Some(tx) = tx.lock().unwrap().take() {
                        let _ = tx.send(result);
                    }
                });
                let panel = state
                    .panel
                    .lock()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .get(mtm)
                    .panel
                    .clone();
                // SAFETY: main-thread retained explicit parent and panel; AppKit copies
                // the completion block and calls it when this exact sheet ends.
                unsafe { panel.beginSheetModalForWindow_completionHandler(&parent, &completion) };
                Ok(())
            })();
            if result.is_err() {
                state.finish();
            }
            result
        })
    }));
    result.unwrap_or_else(|_| {
        backup.finish();
        Err(PickError::new(
            PickErrorKind::SheetUnavailable,
            "dispatch",
            None,
        ))
    })
}
#[cfg(target_os = "macos")]
#[allow(
    unused_unsafe,
    reason = "published objc2 0.3.1 requires these blocks; newer workspace bindings mark the same methods safe"
)]
fn request_dismiss(state: Arc<Shared>) {
    dispatch2::DispatchQueue::main().exec_async(move || {
        crate::backend::macos::utils::run_on_main(move |mtm| {
            if !state.requested() {
                return;
            }
            let panel = state
                .panel
                .lock()
                .unwrap()
                .as_ref()
                .map(|panel| panel.get(mtm).panel.clone());
            if let Some(panel) = panel {
                // SAFETY: retained NSSavePanel accessed only on the main thread.
                if let Some(parent) = unsafe { panel.sheetParent() } {
                    // SAFETY: main-thread access, retained panel and its current actual
                    // sheet parent. AppKit endSheet:returnCode: ends this sheet and calls
                    // its completion with Cancel; no modal run loop or COM is entered.
                    unsafe {
                        parent.endSheet_returnCode(&panel, objc2_app_kit::NSModalResponseCancel)
                    };
                }
            }
        })
    });
}

#[cfg(target_os = "windows")]
fn start(
    opt: crate::FileDialog,
    state: Arc<Shared>,
    tx: crate::oneshot::Sender<Result<PickOutcome, PickError>>,
) -> Result<(), PickError> {
    use crate::backend::win_cid::{file_dialog::dialog_ffi::IDialog, utils::init_com};
    let closer_state = state.clone();
    // Fail before spawning the worker if no closer can be reserved. No new API or
    // error kind: retain the existing ThreadLost/spawn result and optional OS code.
    install_closer(
        state.clone(),
        move || {
            #[cfg(test)]
            closer_state
                .closer_tick_observed
                .store(true, Ordering::Release);
            let tid = closer_state.thread_id.load(Ordering::Acquire);
            if tid != 0 {
                post_close_windows(tid, &closer_state);
            }
        },
        |work| {
            std::thread::Builder::new()
                .name("rfd_controlled_dismiss".into())
                .spawn(work)
        },
    )?;
    let worker_state = state.clone();
    let worker = std::thread::Builder::new()
        .name("rfd_controlled_folder".into())
        .spawn(move || {
            struct Done(Arc<Shared>);
            impl Drop for Done {
                fn drop(&mut self) {
                    self.0.finish();
                }
            }
            let done = Done(worker_state.clone());
            // SAFETY: this query has no pointer arguments and identifies this live thread.
            worker_state.thread_id.store(
                unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
                Ordering::Release,
            );
            let result = init_com(|| {
                #[cfg(test)]
                if let Some(gate) = &worker_state.before_check {
                    gate.wait();
                }
                if worker_state.requested() {
                    return Ok(PickOutcome::Dismissed);
                }
                let dialog = IDialog::build_controlled_folder(&opt)?;
                if worker_state.requested() {
                    return Ok(PickOutcome::Dismissed);
                }
                #[cfg(test)]
                if let Some(gate) = &worker_state.before_show {
                    gate.wait();
                }
                if let Err(hr) = dialog.show() {
                    return classify_show(i64::from(hr), worker_state.requested());
                }
                dialog
                    .get_controlled_result()
                    .map(|path| PickOutcome::Picked(FileHandle::wrap(path)))
            })
            .map_err(|hr| platform_error("coInitializeEx", hr))
            .and_then(|result| result);
            let dismissed = worker_state.finish();
            let result = match result {
                Ok(PickOutcome::Cancelled) if dismissed => Ok(PickOutcome::Dismissed),
                result => result,
            };
            drop(done); // also protects panic paths; helper ended before thread-id reuse
            let _ = tx.send(result);
        })
        .map_err(|error| {
            state.finish();
            PickError::new(
                PickErrorKind::ThreadLost,
                "spawn",
                error.raw_os_error().map(i64::from),
            )
        })?;
    *state.worker.lock().unwrap() = Some(worker);
    Ok(())
}
#[cfg(target_os = "windows")]
fn request_dismiss(_state: Arc<Shared>) {
    // dismiss() already awakened the pre-reserved closer under dispatch.
}
#[cfg(target_os = "windows")]
fn post_close_windows(tid: u32, state: &Shared) {
    use windows_sys::{
        core::BOOL,
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible, PostMessageW, WM_CLOSE},
        },
    };
    unsafe extern "system" fn close(hwnd: HWND, _data: LPARAM) -> BOOL {
        // SAFETY: EnumThreadWindows supplies a current top-level HWND for the
        // dialog thread; visibility is queried and closure is posted, never sent.
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                #[cfg(test)]
                {
                    // SAFETY: synchronous EnumThreadWindows borrows live Shared
                    // for this callback only; no pointer escapes enumeration.
                    let state = &*(_data as *const Shared);
                    state.observed_visible.store(true, Ordering::Release);
                    state.observed_owner.fetch_or(
                        windows_sys::Win32::UI::WindowsAndMessaging::GetWindow(
                            hwnd,
                            windows_sys::Win32::UI::WindowsAndMessaging::GW_OWNER,
                        ) as usize
                            == state.expected_owner,
                        Ordering::AcqRel,
                    );
                }
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    // SAFETY: tid belongs to the owned worker; finish joins its closer before
    // worker exit, so the id cannot be recycled during enumeration.
    unsafe {
        EnumThreadWindows(tid, Some(close), state as *const Shared as LPARAM);
    }
}

#[cfg(any(target_os = "windows", test))]
fn install_closer(
    state: Arc<Shared>,
    tick: impl FnMut() + Send + 'static,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<std::thread::JoinHandle<()>>,
) -> Result<(), PickError> {
    let shared = state.clone();
    let helper = spawn(Box::new(move || closer_loop(&shared, tick))).map_err(|error| {
        PickError::new(
            PickErrorKind::ThreadLost,
            "spawn",
            error.raw_os_error().map(i64::from),
        )
    })?;
    *state.helper.lock().unwrap() = Some(helper);
    Ok(())
}

// Shared by the actual Windows closer and portable lifetime regression.
#[cfg(any(target_os = "windows", test))]
fn closer_loop(state: &Shared, mut tick: impl FnMut()) {
    let mut dispatch = state.dispatch.lock().unwrap();
    while state.phase.load(Ordering::Acquire) != 2 {
        if !state.requested() {
            dispatch = state.closer_wake.wait(dispatch).unwrap();
            continue;
        }
        drop(dispatch);
        tick();
        dispatch = state.dispatch.lock().unwrap();
        if state.requested() {
            dispatch = state
                .closer_wake
                .wait_timeout(dispatch, std::time::Duration::from_millis(50))
                .unwrap()
                .0;
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "controlled_windows_tests.rs"]
mod windows_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closer_spawn_failure_is_a_typed_refusal_before_a_worker_can_start() {
        let state = Arc::new(Shared::new());
        let result = install_closer(
            state.clone(),
            || panic!("no closer may run"),
            |_| Err(std::io::Error::from_raw_os_error(8)),
        );
        assert_eq!(
            result,
            Err(PickError::new(PickErrorKind::ThreadLost, "spawn", Some(8)))
        );
        assert!(state.helper.lock().unwrap().is_none());
        assert!(!state.requested());
    }
    #[test]
    fn reserved_closer_waits_for_request_and_finish_joins_it() {
        let mut raw = Shared::new();
        raw.synthetic = true;
        let state = Arc::new(raw);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut first = true;
        install_closer(
            state.clone(),
            move || {
                if first {
                    tx.send(()).unwrap();
                    first = false;
                }
            },
            |work| std::thread::Builder::new().spawn(work),
        )
        .unwrap();
        assert!(rx.try_recv().is_err());
        assert!(DismissHandle {
            state: state.clone()
        }
        .dismiss());
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(state.finish());
        assert!(state.helper.lock().unwrap().is_none());
        assert!(!DismissHandle { state }.dismiss());
    }
    #[test]
    fn accepted_dismissal_outlives_a_barrier_held_past_the_old_two_seconds() {
        let mut raw = Shared::new();
        raw.synthetic = true;
        let state = Arc::new(raw);
        let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        let worker_state = state.clone();
        let worker = std::thread::spawn(move || {
            assert!(!worker_state.requested());
            entered_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(DismissHandle {
            state: state.clone()
        }
        .dismiss());
        let closer_state = state.clone();
        let (tick_tx, tick_rx) = std::sync::mpsc::sync_channel(1);
        let closer = std::thread::spawn(move || {
            let mut first = true;
            closer_loop(&closer_state, || {
                if first {
                    tick_tx.send(()).unwrap();
                    first = false;
                }
            });
        });
        tick_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2300));
        let stopped_while_requested = closer.is_finished();
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        state.finish();
        closer.join().unwrap();
        assert!(
            !stopped_while_requested,
            "accepted dismissal lost its closer before late Show"
        );
    }
    #[test]
    fn no_parent_is_synchronous_and_never_reaches_a_platform_start() {
        let result = AsyncFileDialog::new().pick_folder_controlled();
        assert!(matches!(
            result,
            Err(PickError {
                kind: PickErrorKind::NoParent,
                ..
            })
        ));
    }
    #[test]
    fn a_dropped_platform_sender_is_thread_lost_not_cancel() {
        let (tx, rx) = crate::oneshot::channel();
        drop(tx);
        assert!(matches!(
            futures::executor::block_on(receive(rx)),
            Err(PickError {
                kind: PickErrorKind::ThreadLost,
                stage: "completion",
                code: None
            })
        ));
    }
    #[test]
    fn mac_ok_requires_a_url_and_preserves_the_selected_path() {
        assert!(
            matches!(mac_response(1,Some("fixture".into()),false),Ok(PickOutcome::Picked(handle)) if handle.path()==std::path::Path::new("fixture"))
        );
        assert!(matches!(
            mac_response(1, None, false),
            Err(PickError {
                kind: PickErrorKind::Platform,
                stage: "result",
                code: None
            })
        ));
    }
    #[test]
    fn mac_cancel_and_dismiss_and_unexpected_response_are_distinct() {
        assert!(matches!(
            mac_response(0, None, false),
            Ok(PickOutcome::Cancelled)
        ));
        assert!(matches!(
            mac_response(0, None, true),
            Ok(PickOutcome::Dismissed)
        ));
        assert!(matches!(
            mac_response(-1001, None, true),
            Err(PickError {
                kind: PickErrorKind::Platform,
                stage: "result",
                code: Some(-1001)
            })
        ));
    }
    #[test]
    fn windows_only_show_cancel_is_cancel_and_flag_selects_dismissed() {
        let cancel = 0x800704c7u32 as i32 as i64;
        assert!(matches!(
            classify_show(cancel, false),
            Ok(PickOutcome::Cancelled)
        ));
        assert!(matches!(
            classify_show(cancel, true),
            Ok(PickOutcome::Dismissed)
        ));
        assert!(
            matches!(classify("getResult",cancel),Err(PickError{kind:PickErrorKind::Platform,stage:"getResult",code:Some(code)}) if code==cancel)
        );
    }
    #[test]
    fn windows_all_other_stage_failures_preserve_hresult_and_stage() {
        for stage in [
            "coInitializeEx",
            "build",
            "setOptions",
            "setFolder",
            "show",
            "getResult",
            "displayName",
        ] {
            let code = 0x80004005u32 as i32 as i64;
            assert!(
                matches!(classify(stage,code),Err(PickError{kind:PickErrorKind::Platform,stage:s,code:Some(c)}) if s==stage&&c==code)
            );
        }
    }
    #[test]
    fn dismissal_is_send_sync_idempotent_and_false_after_done() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<DismissHandle>();
        let mut state = Shared::new();
        state.synthetic = true;
        let handle = DismissHandle {
            state: Arc::new(state),
        };
        assert!(handle.dismiss());
        assert!(!handle.clone().dismiss());
        assert!(handle.state.finish()); // capture the request at the done boundary
        assert!(!handle.dismiss());
        let mut state = Shared::new();
        state.synthetic = true;
        assert!(!state.finish()); // no request can succeed after this boundary
        let done = DismissHandle {
            state: Arc::new(state),
        };
        assert!(!done.dismiss());
    }

    #[cfg(windows)]
    #[test]
    fn real_windows_owner_dismisses_and_dialog_thread_ends() {
        super::windows_tests::run_visible();
    }
}
