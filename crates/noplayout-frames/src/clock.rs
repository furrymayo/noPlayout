//! The channel clock's arithmetic and the machine-wide monotonic time base (PLAN §5.1).
//!
//! `mono_ns()` reads a clock every process on the machine shares (macOS `CLOCK_UPTIME_RAW`, the
//! same count as `mach_absolute_time`; Linux `CLOCK_MONOTONIC`; Windows QPC), so the output
//! process's `T_k`, the renderers' begin-frame deadlines and `painted_at` stamps compare
//! directly. `T_k` is computed from `k` each time in `u128`, never accumulated.

/// Frame rate as an exact fraction (60000/1001, 50/1, 30000/1001, 25/1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}

impl Rate {
    pub const P5994: Rate = Rate {
        num: 60000,
        den: 1001,
    };
    pub const P50: Rate = Rate { num: 50, den: 1 };
    pub const P2997: Rate = Rate {
        num: 30000,
        den: 1001,
    };
    pub const P25: Rate = Rate { num: 25, den: 1 };

    /// `ceil(fps)`: CEF's free-running rate in mode B (60 for 59.94).
    pub fn ceil_fps(self) -> u32 {
        self.num.div_ceil(self.den)
    }

    /// One frame period in ns (rounded down).
    pub fn period_ns(self) -> u64 {
        (u64::from(self.den) * 1_000_000_000) / u64::from(self.num)
    }
}

/// `T_k = epoch + floor(k · den · 10⁹ / num)` ns.
pub fn t_k(epoch_ns: u64, k: u64, rate: Rate) -> u64 {
    let off = (u128::from(k) * u128::from(rate.den) * 1_000_000_000) / u128::from(rate.num);
    epoch_ns + off as u64
}

/// `tc(k) = U0 + floor(k · den · 10⁷ / num)` in 100 ns units.
pub fn tc_k(u0_100ns: i64, k: u64, rate: Rate) -> i64 {
    let off = (u128::from(k) * u128::from(rate.den) * 10_000_000) / u128::from(rate.num);
    u0_100ns + off as i64
}

/// The first slot whose deadline is at or after `now_ns`.
pub fn k_at_or_after(epoch_ns: u64, now_ns: u64, rate: Rate) -> u64 {
    if now_ns <= epoch_ns {
        return 0;
    }
    let d = u128::from(now_ns - epoch_ns);
    let num = u128::from(rate.num);
    let den_ns = u128::from(rate.den) * 1_000_000_000;
    // smallest k with k·den_ns/num ≥ d  ⇔  k ≥ d·num/den_ns
    let mut k = (d * num).div_ceil(den_ns) as u64;
    while k > 0 && t_k(epoch_ns, k - 1, rate) >= now_ns {
        k -= 1;
    }
    while t_k(epoch_ns, k, rate) < now_ns {
        k += 1;
    }
    k
}

#[cfg(target_os = "macos")]
mod os {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    unsafe extern "C" {
        fn mach_absolute_time() -> u64;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
        fn mach_wait_until(deadline: u64) -> i32;
        fn pthread_set_qos_class_self_np(qos: u32, relpri: i32) -> i32;
    }
    fn timebase() -> (u64, u64) {
        static TB: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
        *TB.get_or_init(|| {
            let mut tb = Timebase { numer: 0, denom: 0 };
            // SAFETY: valid out-parameter.
            unsafe { mach_timebase_info(&mut tb) };
            (u64::from(tb.numer.max(1)), u64::from(tb.denom.max(1)))
        })
    }
    pub fn mono_ns() -> u64 {
        let (n, d) = timebase();
        // SAFETY: no preconditions.
        let t = unsafe { mach_absolute_time() };
        (u128::from(t) * u128::from(n) / u128::from(d)) as u64
    }
    pub fn sleep_until_ns(deadline_ns: u64) {
        let (n, d) = timebase();
        let ticks = (u128::from(deadline_ns) * u128::from(d) / u128::from(n)) as u64;
        // SAFETY: no preconditions; returns early only on interruption.
        unsafe { mach_wait_until(ticks) };
    }
    pub fn elevate() -> bool {
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: affects only the calling thread.
        unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) == 0 }
    }

    /// `THREAD_TIME_CONSTRAINT_POLICY` for the calling thread (ADR 0087, which gates what
    /// ADR 0071 applied unconditionally): `period` is one slot, `computation` the CPU the
    /// thread needs per slot, `constraint` how long after the slot's start that work must be
    /// done, all converted to `mach_absolute_time` units; preemptible. The kernel demotes a
    /// thread that keeps overrunning its computation, so the budget must cover the real
    /// per-slot work (the pacer's take + convert, ADR 0081: 1.3–2 ms at 1080p).
    /// `thread_time_constraint_policy_data_t` (mach/thread_policy.h); libc's mach bindings
    /// are deprecated, so the few calls are declared here like the ones above.
    #[repr(C)]
    struct TimeConstraintPolicy {
        period: u32,
        computation: u32,
        constraint: u32,
        preemptible: i32,
    }
    unsafe extern "C" {
        fn mach_thread_self() -> u32;
        fn mach_port_deallocate(task: u32, name: u32) -> i32;
        static mach_task_self_: u32;
        fn thread_policy_set(thread: u32, flavor: u32, info: *const i32, count: u32) -> i32;
    }
    const THREAD_TIME_CONSTRAINT_POLICY: u32 = 2;
    pub fn elevate_periodic(period_ns: u64, computation_ns: u64, constraint_ns: u64) -> bool {
        let (n, d) = timebase();
        let ticks = |ns: u64| -> u32 {
            u32::try_from(u128::from(ns) * u128::from(d) / u128::from(n)).unwrap_or(u32::MAX)
        };
        let policy = TimeConstraintPolicy {
            period: ticks(period_ns),
            computation: ticks(computation_ns),
            constraint: ticks(constraint_ns),
            preemptible: 1,
        };
        let count = (std::mem::size_of::<TimeConstraintPolicy>() / 4) as u32;
        // SAFETY: a valid policy struct for this flavor with its own count, applied to the
        // calling thread's port; `mach_thread_self` returns a new send right, released again.
        unsafe {
            let thread = mach_thread_self();
            let rc = thread_policy_set(
                thread,
                THREAD_TIME_CONSTRAINT_POLICY,
                (&policy as *const TimeConstraintPolicy).cast::<i32>(),
                count,
            );
            mach_port_deallocate(mach_task_self_, thread);
            rc == 0
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    fn now(clock: libc::clockid_t) -> u64 {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: valid out-parameter.
        unsafe { libc::clock_gettime(clock, &mut ts) };
        ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
    }
    pub fn mono_ns() -> u64 {
        now(libc::CLOCK_MONOTONIC)
    }
    pub fn sleep_until_ns(deadline_ns: u64) {
        let ts = libc::timespec {
            tv_sec: (deadline_ns / 1_000_000_000) as libc::time_t,
            tv_nsec: (deadline_ns % 1_000_000_000) as libc::c_long,
        };
        // SAFETY: valid timespec; absolute deadline on CLOCK_MONOTONIC.
        unsafe {
            libc::clock_nanosleep(
                libc::CLOCK_MONOTONIC,
                libc::TIMER_ABSTIME,
                &ts,
                std::ptr::null_mut(),
            )
        };
    }
    pub fn elevate() -> bool {
        // SCHED_FIFO only if permitted, else a nicer nice (PLAN §5.1).
        let p = libc::sched_param { sched_priority: 10 };
        // SAFETY: affects only the calling thread.
        unsafe {
            libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &p) == 0
                || libc::setpriority(libc::PRIO_PROCESS, 0, -10) == 0
        }
    }
}

#[cfg(windows)]
mod os {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, INFINITE,
        SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_TIME_CRITICAL, TIMER_ALL_ACCESS,
        WaitForSingleObject,
    };
    fn freq() -> u64 {
        static F: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *F.get_or_init(|| {
            let mut f = 0i64;
            // SAFETY: valid out-parameter.
            unsafe { QueryPerformanceFrequency(&mut f) };
            f.max(1) as u64
        })
    }
    pub fn mono_ns() -> u64 {
        let mut c = 0i64;
        // SAFETY: valid out-parameter.
        unsafe { QueryPerformanceCounter(&mut c) };
        (u128::from(c as u64) * 1_000_000_000 / u128::from(freq())) as u64
    }
    pub fn sleep_until_ns(deadline_ns: u64) {
        let now = mono_ns();
        if deadline_ns <= now {
            return;
        }
        // Relative due time in 100 ns units (negative = relative).
        let due = -(((deadline_ns - now) / 100) as i64).max(1);
        thread_local! {
            static TIMER: windows_sys::Win32::Foundation::HANDLE = unsafe {
                CreateWaitableTimerExW(
                    std::ptr::null(),
                    std::ptr::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS,
                )
            };
        }
        TIMER.with(|&t| {
            if t.is_null() {
                std::thread::sleep(std::time::Duration::from_nanos(deadline_ns - now));
                return;
            }
            // SAFETY: valid timer handle owned by this thread.
            unsafe {
                SetWaitableTimer(t, &due, 0, None, std::ptr::null(), 0);
                WaitForSingleObject(t, INFINITE);
            }
        });
    }
    pub fn elevate() -> bool {
        // SAFETY: affects only the calling thread.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) != 0 }
    }
    pub fn elevate_process() -> bool {
        use windows_sys::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
        };
        // SAFETY: the pseudo-handle of the calling process; changes only its priority class.
        unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) != 0 }
    }
    #[cfg(test)]
    pub fn process_class_is_above_normal() -> bool {
        use windows_sys::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass,
        };
        // SAFETY: the pseudo-handle of the calling process.
        unsafe { GetPriorityClass(GetCurrentProcess()) == ABOVE_NORMAL_PRIORITY_CLASS }
    }
}

/// Machine-wide monotonic time in ns.
pub fn mono_ns() -> u64 {
    os::mono_ns()
}

/// Raise the calling thread to the real-time class PLAN §5.1 names. `false` if refused.
pub fn elevate_current_thread() -> bool {
    os::elevate()
}

/// The two timing threads whose wakes must land within P/4 (PLAN §5.1, §2.4a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingThread {
    /// The output process's pacer (one wake per slot plus the conversion).
    Pacer,
    /// The renderer's begin-frame thread (one wake per slot, posts to the UI thread).
    BeginFrame,
}

/// Which scheduling policy the timing threads get on macOS (ADR 0087). Windows and Linux
/// keep `elevate_current_thread` whatever the variant: the variant is a macOS question.
///
/// The bare parse default (unset or unknown) stays `qos`; the engine supplies the first-air
/// default to its children on macOS arm64 (`tc-pacer`, ADR 0109), so a child launched by the
/// engine there reads `tc-pacer` unless the engine's environment set the knob explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtPolicy {
    /// `QOS_CLASS_USER_INTERACTIVE` on both threads: the behaviour since M1 and the bare
    /// parse default (CI, test binaries, platforms other than macOS arm64).
    Qos,
    /// `THREAD_TIME_CONSTRAINT_POLICY` on the pacer only; the begin-frame thread keeps QoS.
    TcPacer,
    /// `THREAD_TIME_CONSTRAINT_POLICY` on both threads (what ADR 0071 tried and rejected on
    /// the CI runners; available again only as a measured variant).
    TcBoth,
}

/// Environment switch for the policy variant, read by the output and the renderer.
pub const ENV_RT_POLICY: &str = "NOPLAYOUT_RT_POLICY";
/// Optional override of the time-constraint computation budget, in µs.
pub const ENV_RT_COMPUTATION_US: &str = "NOPLAYOUT_RT_COMPUTATION_US";

impl RtPolicy {
    /// `qos` (default when unset or unknown), `tc-pacer`, `tc-both`.
    pub fn parse(value: Option<&str>) -> RtPolicy {
        match value.map(str::trim) {
            Some("tc-pacer") => RtPolicy::TcPacer,
            Some("tc-both") => RtPolicy::TcBoth,
            _ => RtPolicy::Qos,
        }
    }

    pub fn from_env() -> RtPolicy {
        RtPolicy::parse(std::env::var(ENV_RT_POLICY).ok().as_deref())
    }

    pub fn name(self) -> &'static str {
        match self {
            RtPolicy::Qos => "qos",
            RtPolicy::TcPacer => "tc-pacer",
            RtPolicy::TcBoth => "tc-both",
        }
    }

    /// Whether `thread` runs under the time-constraint policy in this variant.
    pub fn time_constraint(self, thread: TimingThread) -> bool {
        match (self, thread) {
            (RtPolicy::Qos, _) => false,
            (RtPolicy::TcPacer, TimingThread::Pacer) => true,
            (RtPolicy::TcPacer, TimingThread::BeginFrame) => false,
            (RtPolicy::TcBoth, _) => true,
        }
    }
}

/// The time-constraint budget per slot: `computation` defaults to a quarter of the period
/// (ADR 0071's figure, which covers the pacer's 1.3–2 ms take + convert at 1080p with room
/// for the hand-off), overridable in µs by [`ENV_RT_COMPUTATION_US`]; `constraint` is half
/// the period (the slot is lost past P/2 anyway, PLAN §5.3). Both are clamped to the period.
pub fn time_constraint_budget(period_ns: u64, override_us: Option<u64>) -> (u64, u64) {
    let computation = override_us
        .map(|us| us.saturating_mul(1000))
        .unwrap_or(period_ns / 4)
        .clamp(1, period_ns);
    let constraint = (period_ns / 2).max(computation).min(period_ns);
    (computation, constraint)
}

/// What [`elevate_timing_thread`] did, for the process's start-up log line (the kit reads it
/// from `engine.log` to attribute a row to its variant, ADR 0087).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevated {
    /// The platform's elevated class (`elevate_current_thread`).
    Class,
    /// macOS time-constraint policy with this computation budget in ns.
    TimeConstraint { computation_ns: u64 },
    /// Refused by the OS; the thread runs at normal priority.
    Refused,
}

impl std::fmt::Display for Elevated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Elevated::Class => f.write_str("elevated class"),
            Elevated::TimeConstraint { computation_ns } => {
                write!(
                    f,
                    "time-constraint (computation {} us)",
                    computation_ns / 1000
                )
            }
            Elevated::Refused => f.write_str("refused: normal priority"),
        }
    }
}

/// Elevate the calling timing thread per `policy` (ADR 0087). Under a time-constraint
/// variant a refused policy falls back to the class, never to nothing.
pub fn elevate_timing_thread(policy: RtPolicy, thread: TimingThread, period_ns: u64) -> Elevated {
    #[cfg(target_os = "macos")]
    if policy.time_constraint(thread) {
        let over = std::env::var(ENV_RT_COMPUTATION_US)
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok());
        let (computation_ns, constraint_ns) = time_constraint_budget(period_ns, over);
        if os::elevate_periodic(period_ns, computation_ns, constraint_ns) {
            return Elevated::TimeConstraint { computation_ns };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (policy, thread, period_ns);
    if os::elevate() {
        Elevated::Class
    } else {
        Elevated::Refused
    }
}

/// Windows: put the calling process (the engine, the output) in `ABOVE_NORMAL_PRIORITY_CLASS`,
/// so the supervisor and the output's control thread keep answering while the renderers
/// saturate the CPU (ADR 0073). The renderers stay at the normal class. Elsewhere a no-op that
/// returns `true`: macOS and Linux keep their per-thread policy (ADR 0071). `false` if refused.
pub fn elevate_current_process() -> bool {
    #[cfg(windows)]
    {
        os::elevate_process()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Spin margin after the OS timer (PLAN §5.1: deadline − 0.5 ms, then spin).
pub const SPIN_NS: u64 = 500_000;

/// Wait until `deadline_ns` on `mono_ns()`: precise OS timer to `deadline − 0.5 ms`, then spin.
/// Returns the lateness in ns (0 when on time).
pub fn wait_until(deadline_ns: u64) -> u64 {
    let now = mono_ns();
    if deadline_ns > now + SPIN_NS {
        os::sleep_until_ns(deadline_ns - SPIN_NS);
    }
    loop {
        let now = mono_ns();
        if now >= deadline_ns {
            return now - deadline_ns;
        }
        std::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kit's NDI check (scripts/lib/show-driver.py `watch_clock_ns`) reads the watcher's
    /// `writtenMonoNs` against CLOCK_UPTIME_RAW on macOS and CLOCK_MONOTONIC on Linux; this is
    /// the same clock as `mono_ns` (review t_5862947a R3). A sandwich, 1 µs slack for the
    /// tick-to-ns rounding.
    #[cfg(unix)]
    #[test]
    fn mono_ns_is_the_clock_the_kit_reads() {
        #[cfg(target_os = "macos")]
        let id = libc::CLOCK_UPTIME_RAW;
        #[cfg(not(target_os = "macos"))]
        let id = libc::CLOCK_MONOTONIC;
        let read = || {
            let mut ts = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: a valid timespec out-pointer.
            assert_eq!(unsafe { libc::clock_gettime(id, &mut ts) }, 0);
            ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
        };
        for _ in 0..100 {
            let before = read();
            let m = mono_ns();
            let after = read();
            assert!(
                before <= m + 1_000 && m <= after + 1_000,
                "{before} <= {m} <= {after}"
            );
        }
    }

    /// ADR 0073: the engine and the output run above the renderers on Windows; elsewhere the
    /// call changes nothing and reports success.
    #[test]
    fn elevate_current_process_raises_the_class_on_windows_only() {
        assert!(elevate_current_process());
        #[cfg(windows)]
        assert!(os::process_class_is_above_normal());
    }

    #[test]
    fn t_k_is_exact_and_never_accumulates() {
        let r = Rate::P5994;
        assert_eq!(t_k(0, 0, r), 0);
        assert_eq!(t_k(0, 1, r), 16_683_333);
        assert_eq!(t_k(0, 60_000, r), 1_001_000_000_000);
        // 213+ days at 59.94 still exact (u128 inside).
        let k = 1_200_000_000u64;
        assert_eq!(
            t_k(5, k, r),
            5 + (k as u128 * 1001 * 1_000_000_000 / 60000) as u64
        );
        assert_eq!(tc_k(100, 60_000, r), 100 + 10_010_000_000);
        assert_eq!(Rate::P5994.ceil_fps(), 60);
        assert_eq!(Rate::P2997.ceil_fps(), 30);
        assert_eq!(Rate::P50.period_ns(), 20_000_000);
    }

    #[test]
    fn k_at_or_after_brackets_now() {
        for r in [Rate::P5994, Rate::P50, Rate::P2997, Rate::P25] {
            for now in [
                0u64,
                1,
                16_683_333,
                16_683_334,
                999_999_999_999,
                7_777_777_777,
            ] {
                let k = k_at_or_after(1000, 1000 + now, r);
                assert!(t_k(1000, k, r) >= 1000 + now);
                assert!(k == 0 || t_k(1000, k - 1, r) < 1000 + now);
            }
        }
    }

    /// ADR 0087: the variant is a plain word, unknown words mean the default, and the
    /// budget covers the per-slot work without exceeding the slot.
    #[test]
    fn rt_policy_variants_parse_and_budget_stays_inside_the_slot() {
        assert_eq!(RtPolicy::parse(None), RtPolicy::Qos);
        assert_eq!(RtPolicy::parse(Some("qos")), RtPolicy::Qos);
        assert_eq!(RtPolicy::parse(Some(" tc-pacer ")), RtPolicy::TcPacer);
        assert_eq!(RtPolicy::parse(Some("tc-both")), RtPolicy::TcBoth);
        assert_eq!(RtPolicy::parse(Some("realtime")), RtPolicy::Qos);
        assert!(!RtPolicy::Qos.time_constraint(TimingThread::Pacer));
        assert!(RtPolicy::TcPacer.time_constraint(TimingThread::Pacer));
        assert!(!RtPolicy::TcPacer.time_constraint(TimingThread::BeginFrame));
        assert!(RtPolicy::TcBoth.time_constraint(TimingThread::BeginFrame));
        let p = Rate::P5994.period_ns();
        assert_eq!(time_constraint_budget(p, None), (p / 4, p / 2));
        assert_eq!(time_constraint_budget(p, Some(2_000)), (2_000_000, p / 2));
        // A budget past half the slot pushes the constraint out with it, never past the slot.
        assert_eq!(
            time_constraint_budget(p, Some(12_000)),
            (12_000_000, 12_000_000)
        );
        assert_eq!(time_constraint_budget(p, Some(99_000)), (p, p));
    }

    /// The default variant elevates as before; a time-constraint variant either gets the
    /// policy or falls back to the class, never to nothing (CI runners may refuse either).
    #[test]
    fn elevating_a_timing_thread_never_ends_at_normal_priority_silently() {
        let p = Rate::P50.period_ns();
        let t = std::thread::spawn(move || {
            (
                elevate_timing_thread(RtPolicy::Qos, TimingThread::Pacer, p),
                elevate_timing_thread(RtPolicy::TcPacer, TimingThread::Pacer, p),
            )
        });
        let (qos, tc) = t.join().unwrap();
        assert_ne!(qos, Elevated::TimeConstraint { computation_ns: 0 });
        assert!(
            matches!(
                tc,
                Elevated::TimeConstraint { computation_ns } if computation_ns == p / 4
            ) || tc == Elevated::Class
                || tc == Elevated::Refused,
            "{tc:?}"
        );
        #[cfg(target_os = "macos")]
        assert!(
            matches!(tc, Elevated::TimeConstraint { .. }),
            "macOS grants the policy to any thread: {tc:?}"
        );
    }

    #[test]
    fn mono_is_monotonic_and_wait_until_reaches_the_deadline() {
        let a = mono_ns();
        let late = wait_until(a + 2_000_000);
        let b = mono_ns();
        assert!(b >= a + 2_000_000);
        // Generous: CI hosts and coalescing gateways oversleep; only "not early" is a contract.
        assert!(late < 200_000_000, "late {late}");
    }
}
