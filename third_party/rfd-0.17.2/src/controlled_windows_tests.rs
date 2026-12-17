//! Real Windows controls; never replace a native result with a simulated outcome.
use super::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use std::{
    pin::Pin,
    sync::mpsc::{self, Receiver, SyncSender},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::*,
};

static SERIAL: Mutex<()> = Mutex::new(());
pub(super) struct Gate {
    entered: SyncSender<()>,
    release: Mutex<Receiver<()>>,
}
impl Gate {
    pub(super) fn wait(&self) {
        self.entered.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(15))
            .expect("test must release owned worker barrier");
    }
}
struct Owner(HWND);
impl HasWindowHandle for Owner {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0 as isize).unwrap());
        // SAFETY: test owns this live HWND through dialog completion and worker join.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
    }
}
impl HasDisplayHandle for Owner {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}
impl Owner {
    fn new() -> Self {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "rfd controlled owner test\0".encode_utf16().collect();
        // SAFETY: system STATIC class, terminated strings, null optional parameters;
        // this test thread owns and pumps the resulting window.
        let hwnd = unsafe {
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
        };
        assert!(!hwnd.is_null(), "CreateWindowExW failed");
        Self(hwnd)
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: owner is destroyed once on its creation thread, after Case cleanup.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
fn pump() {
    // SAFETY: stack MSG belongs to this owner thread; only its own queue is pumped.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    std::thread::sleep(Duration::from_millis(5));
}
fn visible_owned_dialog(state: &Shared, owner: HWND) -> bool {
    struct Probe {
        owner: HWND,
        found: bool,
    }
    unsafe extern "system" fn inspect(hwnd: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: EnumThreadWindows calls synchronously while stack Probe is live;
        // HWND is a current top-level window on the recorded worker thread.
        unsafe {
            let probe = &mut *(data as *mut Probe);
            if hwnd != probe.owner
                && IsWindowVisible(hwnd) != 0
                && GetWindow(hwnd, GW_OWNER) == probe.owner
            {
                probe.found = true;
                return 0;
            }
        }
        1
    }
    let _dispatch = state.dispatch.lock().unwrap();
    if state.phase.load(Ordering::Acquire) == 2 {
        return false;
    }
    let tid = state.thread_id.load(Ordering::Acquire);
    let mut probe = Probe {
        owner,
        found: false,
    };
    if tid != 0 {
        // SAFETY: dispatch prevents finish/thread exit during this synchronous query;
        // Probe is live for the callback, and owner is on a different test thread.
        unsafe {
            EnumThreadWindows(tid, Some(inspect), &mut probe as *mut Probe as LPARAM);
        }
    }
    probe.found
}
type ResultFuture = Pin<Box<dyn Future<Output = Result<PickOutcome, PickError>> + Send>>;
struct Case {
    handle: DismissHandle,
    future: ResultFuture,
    release: Option<SyncSender<()>>,
}
impl Case {
    fn poll(&mut self) -> Option<Result<PickOutcome, PickError>> {
        match self
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(value) => Some(value),
            Poll::Pending => None,
        }
    }
    fn finished(&self) -> bool {
        self.handle
            .state
            .worker
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|worker| worker.is_finished())
    }
    fn release(&mut self) {
        if let Some(tx) = self.release.take() {
            let _ = tx.send(());
        }
    }
    fn join(&self) {
        if let Some(worker) = self.handle.state.worker.lock().unwrap().take() {
            worker.join().unwrap();
        }
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        self.release();
        self.handle.dismiss();
        let end = Instant::now() + Duration::from_secs(5);
        while !self.finished() && Instant::now() < end {
            // Failure cleanup also closes a visible late dialog if the regression
            // deliberately restores the old expired closer. No cross-thread COM.
            {
                let _dispatch = self.handle.state.dispatch.lock().unwrap();
                if self.handle.state.phase.load(Ordering::Acquire) != 2 {
                    let tid = self.handle.state.thread_id.load(Ordering::Acquire);
                    if tid != 0 {
                        post_close_windows(tid, &self.handle.state);
                    }
                }
            }
            pump();
        }
        if self.finished() {
            self.join();
        } else {
            eprintln!("D16_NATIVE_CLEANUP_FAILED: owned worker did not exit");
            if !std::thread::panicking() {
                panic!("owned native resources did not terminate");
            }
        }
    }
}
#[derive(Clone, Copy)]
enum Mode {
    Visible,
    Early,
    Late,
}
fn run(mode: Mode) {
    // Preserve a prior test failure, but still exercise the other native controls
    // after its bounded resource cleanup rather than fail only on mutex poisoning.
    let _serial = SERIAL.lock().unwrap_or_else(|error| error.into_inner());
    let owner = Owner::new();
    let mut state = Shared::new();
    state.expected_owner = owner.0 as usize;
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let gate = Arc::new(Gate {
        entered: entered_tx,
        release: Mutex::new(release_rx),
    });
    match mode {
        Mode::Visible => {}
        Mode::Early => state.before_check = Some(gate),
        Mode::Late => state.before_show = Some(gate),
    }
    let state = Arc::new(state);
    let (handle, future) = AsyncFileDialog::new()
        .set_parent(&owner)
        .controlled_with_state(state.clone())
        .unwrap();
    let mut case = Case {
        handle,
        future: Box::pin(future),
        release: (!matches!(mode, Mode::Visible)).then_some(release_tx),
    };
    if !matches!(mode, Mode::Visible) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while entered_rx.try_recv().is_err() {
            assert!(case.poll().is_none(), "native worker ended before barrier");
            assert!(
                Instant::now() < deadline,
                "native barrier readiness exceeded 10s"
            );
            pump();
        }
        assert!(case.handle.dismiss());
        if matches!(mode, Mode::Late) {
            let closer_ready = Instant::now() + Duration::from_secs(5);
            while !state.closer_tick_observed.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < closer_ready,
                    "requested closer never started servicing"
                );
                pump();
            }
            let until = Instant::now() + Duration::from_millis(2300);
            while Instant::now() < until {
                pump();
            }
            assert_eq!(state.phase.load(Ordering::Acquire), 1);
            assert!(!case.finished());
        }
        case.release();
    } else {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !visible_owned_dialog(&state, owner.0) {
            assert!(
                case.poll().is_none(),
                "native worker ended without a visible owned dialog"
            );
            assert!(
                Instant::now() < deadline,
                "actual visible owned dialog readiness exceeded 10s"
            );
            pump();
        }
        eprintln!("D16_NATIVE visible_owned_dialog_observed=true before_dismiss=true");
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            pump();
        }
        assert!(case.handle.dismiss());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let outcome = loop {
        if let Some(value) = case.poll() {
            break value;
        }
        assert!(Instant::now() < deadline, "native dismissal exceeded 10s");
        pump();
    };
    assert!(
        matches!(outcome, Ok(PickOutcome::Dismissed)),
        "actual native result was not Dismissed"
    );
    while !case.finished() {
        assert!(Instant::now() < deadline, "native worker did not end");
        pump();
    }
    case.join();
    if matches!(mode, Mode::Early) {
        assert!(!state.observed_visible.load(Ordering::Acquire));
    } else {
        assert!(
            state.observed_visible.load(Ordering::Acquire),
            "no actual visible worker dialog observed before WM_CLOSE"
        );
        assert!(
            state.observed_owner.load(Ordering::Acquire),
            "native dialog did not preserve owner HWND"
        );
    }
    assert!(!case.handle.dismiss());
    eprintln!("D16_NATIVE dismissed=true worker_ended=true closer_joined=true visible_observed={} early={} late_show={}", state.observed_visible.load(Ordering::Acquire), matches!(mode, Mode::Early), matches!(mode, Mode::Late));
}
pub(super) fn run_visible() {
    run(Mode::Visible);
}
#[test]
fn real_windows_early_request_ends_without_showing() {
    run(Mode::Early);
}
#[test]
fn real_windows_late_show_after_old_closer_lifetime_is_dismissed() {
    run(Mode::Late);
}
