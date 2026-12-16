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
    #[cfg(target_os = "windows")]
    helper: Mutex<Option<std::thread::JoinHandle<()>>>,
    #[cfg(target_os = "windows")]
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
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
            #[cfg(target_os = "windows")]
            helper: Mutex::new(None),
            #[cfg(target_os = "windows")]
            worker: Mutex::new(None),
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
        #[cfg(target_os = "windows")]
        let helper = self.helper.lock().unwrap().take();
        drop(_dispatch);
        // Keep the dialog thread id alive until the closer can no longer enumerate
        // it: a recycled thread id must never receive a late WM_CLOSE.
        #[cfg(target_os = "windows")]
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
        let state = Arc::new(Shared::new());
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
                if worker_state.requested() {
                    return Ok(PickOutcome::Dismissed);
                }
                let dialog = IDialog::build_controlled_folder(&opt)?;
                if worker_state.requested() {
                    return Ok(PickOutcome::Dismissed);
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
        .map_err(|_| PickError::new(PickErrorKind::ThreadLost, "spawn", None))?;
    *state.worker.lock().unwrap() = Some(worker);
    Ok(())
}
#[cfg(target_os = "windows")]
fn request_dismiss(state: Arc<Shared>) {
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
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    let shared = state.clone();
    let helper = std::thread::Builder::new()
        .name("rfd_controlled_dismiss".into())
        .spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while shared.requested() && std::time::Instant::now() < deadline {
                let tid = shared.thread_id.load(Ordering::Acquire);
                if tid != 0 {
                    // SAFETY: this is the recorded dialog thread only. Its Done guard
                    // joins this helper before exit, preventing recycled-id targeting.
                    unsafe {
                        EnumThreadWindows(tid, Some(close), 0);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        });
    match helper {
        Ok(helper) => *state.helper.lock().unwrap() = Some(helper),
        Err(_) => log::error!("rfd controlled dismiss helper failed to start"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        use raw_window_handle::{
            DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
            Win32WindowHandle, WindowHandle,
        };
        use std::{
            future::Future,
            task::{Context, Poll, Waker},
            time::{Duration, Instant},
        };
        use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
        struct Owner(HWND);
        impl HasWindowHandle for Owner {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                let raw =
                    Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0 as isize).unwrap());
                // SAFETY: this test owns the live HWND and does not destroy it until
                // both the controlled future and its dialog thread have completed.
                Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
            }
        }
        impl HasDisplayHandle for Owner {
            fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
                Ok(DisplayHandle::windows())
            }
        }
        impl Drop for Owner {
            fn drop(&mut self) {
                // SAFETY: HWND was created on this test thread and is destroyed once
                // after all borrowed picker ownership has ended.
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "rfd controlled owner test\0".encode_utf16().collect();
        // SAFETY: STATIC is a system class (no registration/HINSTANCE required),
        // strings are NUL-terminated and all optional pointer arguments are null.
        let owner = Owner(unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                320,
                240,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        });
        assert!(!owner.0.is_null(), "CreateWindowExW failed");
        let (handle, future) = AsyncFileDialog::new()
            .set_parent(&owner)
            .pick_folder_controlled()
            .unwrap();
        let start = Instant::now();
        let deadline = start + Duration::from_secs(10);
        let mut asked = false;
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        loop {
            if !asked && start.elapsed() >= Duration::from_millis(500) {
                assert!(handle.dismiss());
                asked = true;
            }
            match future.as_mut().poll(&mut context) {
                Poll::Ready(result) => {
                    assert!(asked);
                    assert!(matches!(result, Ok(PickOutcome::Dismissed)));
                    break;
                }
                Poll::Pending => {}
            }
            assert!(
                Instant::now() < deadline,
                "controlled Windows dialog did not dismiss within 10s"
            );
            // SAFETY: this is the owner thread's message queue. Pumping it keeps
            // native owner activation/disable messages responsive while Show runs.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        while !handle
            .state
            .worker
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_finished()
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        handle
            .state
            .worker
            .lock()
            .unwrap()
            .take()
            .unwrap()
            .join()
            .unwrap();
        assert!(!handle.dismiss());
    }
}
