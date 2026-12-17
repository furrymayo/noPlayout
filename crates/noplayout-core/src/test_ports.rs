//! Test-only port reservations (t_c6a3d84f, follows M4-I5's held rig sockets).
//!
//! A test that needs a port number before the code under test binds it (a settings document,
//! a `Server`/`RossTalk` config) reserves the whole socket set here instead of binding port 0,
//! reading the number and dropping the socket. The reservation keeps every socket the real
//! bind would open: TCP is bound but **not listening** (a connect is refused, so "nothing
//! listens" assertions still hold; another bind of the same address and port fails), UDP is
//! bound. The real bind paths (`http::rebind`, `rosstalk::listener`) take the held socket for
//! the exact address under `cfg(test)` and start listening on it, so that socket is never
//! released between reservation and handoff. A test that plays "another program holding the
//! port" lends one socket out (`lend_tcp`/`lend_udp`) and may hand it back (`restore_tcp`),
//! still without a gap.
//!
//! Sockets are bound without `SO_REUSEADDR` so that a reuse-address bind of the same address
//! and port elsewhere (another test's suggestion probe, a real `TcpListener::bind`) fails while
//! it is held; `listen` sets it afterwards on Unix, which is the state tokio's own bind leaves.
//! This is an exact-address guarantee only, not exclusion of every bind of the port number: on
//! Darwin a reuse-address bind of a specific address (e.g. `127.0.0.1`) can coexist with a held,
//! non-listening IPv4 wildcard socket (review t_ab8601ad). What the registry relies on is
//! continuous ownership of the exact sockets the real bind uses.

use crate::settings::Scope;
use std::cell::RefCell;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Proto {
    Tcp,
    Udp,
}

enum Slot {
    /// Bound, not listening.
    Tcp(tokio::net::TcpSocket),
    /// A listener a test handed back (`restore_tcp`).
    Listening(std::net::TcpListener),
    Udp(std::net::UdpSocket),
    /// Out on loan to the test: the real bind finds nothing and fails against the test's copy.
    Lent,
}

type Held = HashMap<u16, HashMap<(SocketAddr, Proto), Slot>>;

static HELD: LazyLock<Mutex<Held>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Poison-tolerant: one test's misuse panic must not fail every later test.
fn held() -> MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The addresses the real binds use for `scope` (`rosstalk::listener::bind_addrs`,
/// `http::rebind::acquire_listeners`): loopback on both families, or the IPv4 wildcard.
fn ips(scope: Scope) -> Vec<IpAddr> {
    match scope {
        Scope::Localhost => vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()],
        Scope::Anyone | Scope::Lan => vec![Ipv4Addr::UNSPECIFIED.into()],
    }
}

fn ipv6_unavailable(ip: IpAddr, e: &std::io::Error) -> bool {
    ip.is_ipv6()
        && matches!(
            e.kind(),
            std::io::ErrorKind::AddrNotAvailable | std::io::ErrorKind::Unsupported
        )
}

fn bind_tcp(addr: SocketAddr) -> std::io::Result<tokio::net::TcpSocket> {
    let socket = if addr.is_ipv4() {
        tokio::net::TcpSocket::new_v4()?
    } else {
        tokio::net::TcpSocket::new_v6()?
    };
    socket.bind(addr)?;
    Ok(socket)
}

/// Reserve one port for the HTTP listener's set under `scope`.
pub(crate) fn reserve_http(scope: Scope) -> u16 {
    reserve(scope, false)
}

/// Reserve one port for the RossTalk listener's set under `scope` (TCP and UDP per address).
pub(crate) fn reserve_rosstalk(scope: Scope) -> u16 {
    reserve(scope, true)
}

type BindFault = Box<dyn FnMut(SocketAddr, Proto) -> Option<std::io::Error>>;

thread_local! {
    static BIND_FAULT: RefCell<Option<BindFault>> = const { RefCell::new(None) };
}

struct FaultGuard;

impl Drop for FaultGuard {
    fn drop(&mut self) {
        BIND_FAULT.with(|hook| *hook.borrow_mut() = None);
    }
}

fn bind_fault(f: impl FnMut(SocketAddr, Proto) -> Option<std::io::Error> + 'static) -> FaultGuard {
    BIND_FAULT.with(|hook| {
        let mut hook = hook.borrow_mut();
        assert!(hook.is_none(), "a bind fault hook is already installed");
        *hook = Some(Box::new(f));
    });
    FaultGuard
}

fn injected_bind_error(addr: SocketAddr, proto: Proto) -> Option<std::io::Error> {
    BIND_FAULT.with(|hook| hook.borrow_mut().as_mut().and_then(|f| f(addr, proto)))
}

const WSAEACCES: i32 = 10013;

/// Attempts per reservation. Unix retries only on `AddrInUse`, which on a random port-0 pick
/// is rare, so it keeps the bound it had before Windows excluded ranges (ADR 0179 amendment).
/// Windows hands out port-0 numbers roughly in sequence, so a UDP-excluded range (typically
/// 100-port blocks, several of them) is walked one attempt per number.
const MAX_ATTEMPTS: usize = if cfg!(windows) { 1000 } else { 100 };

/// Process-wide cap on sockets held from rejected attempts (all reservations in flight
/// together; a parallel test run shares it), so retries end in their own diagnostic rather
/// than in `EMFILE` for whichever test opens a descriptor next. Windows has no per-process
/// descriptor ceiling for sockets; what retained sockets pin there is port numbers, at most
/// one per rejected attempt, so 1024 sockets pin at most 1024 of the default 16,384 dynamic
/// ports (about 6%) and cover 1000 single-socket attempts or 341 three-socket ones.
#[cfg(not(unix))]
const RETAINED_SOCKETS: usize = 1024;

/// Unix: one sixteenth of the soft descriptor limit, between 4 (one full localhost RossTalk
/// set) and 64. That is 16 at macOS's launchd default of 256 and 64 at Linux's 1024,
/// leaving the rest for held reservations, live listeners and the test runtimes.
#[cfg(unix)]
fn unix_retained_sockets(soft_limit: usize) -> usize {
    (soft_limit / 16).clamp(4, 64)
}

#[cfg(unix)]
fn descriptor_soft_limit() -> usize {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` only writes the `rlimit` it is given, which outlives the call.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        // The smallest common default (macOS launchd).
        return 256;
    }
    usize::try_from(limit.rlim_cur).unwrap_or(usize::MAX)
}

fn retained_socket_limit() -> usize {
    #[cfg(unix)]
    {
        unix_retained_sockets(descriptor_soft_limit())
    }
    #[cfg(not(unix))]
    {
        RETAINED_SOCKETS
    }
}

/// A count of retained sockets against a fixed limit, shared by every reservation using it.
struct SocketBudget {
    limit: usize,
    used: AtomicUsize,
}

impl SocketBudget {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            used: AtomicUsize::new(0),
        }
    }

    fn used(&self) -> usize {
        self.used.load(Ordering::SeqCst)
    }

    /// Count `n` more sockets, or return the count already in use if that would pass the limit.
    fn take(&self, n: usize) -> Result<(), usize> {
        self.used
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                used.checked_add(n).filter(|total| *total <= self.limit)
            })
            .map(|_| ())
    }

    fn give_back(&self, n: usize) {
        self.used.fetch_sub(n, Ordering::SeqCst);
    }
}

static RETAINED: LazyLock<SocketBudget> =
    LazyLock::new(|| SocketBudget::new(retained_socket_limit()));

type SocketSet = HashMap<(SocketAddr, Proto), Slot>;

/// The rejected attempts of one reservation, every socket still bound, until it returns or
/// unwinds. Never registered, so never handed to a test.
struct Rejected<'a> {
    budget: &'a SocketBudget,
    sets: Vec<SocketSet>,
    sockets: usize,
}

impl<'a> Rejected<'a> {
    fn new(budget: &'a SocketBudget) -> Self {
        Self {
            budget,
            sets: Vec::new(),
            sockets: 0,
        }
    }

    /// Keep a rejected attempt's sockets so the next port-0 pick cannot return its port. If
    /// that would pass the budget, fail the reservation: a rejected port is never offered
    /// again, so there is no retry without holding it.
    fn hold(&mut self, set: SocketSet, scope: Scope, attempt: usize, e: &std::io::Error) {
        let n = set.len();
        if let Err(used) = self.budget.take(n) {
            panic!(
                "could not reserve a complete socket set for {scope:?}: holding the {n} sockets of \
                 rejected attempt {attempt} would pass the retained-socket budget ({used} of {} \
                 in use); last error: {e}",
                self.budget.limit
            );
        }
        self.sockets += n;
        self.sets.push(set);
    }
}

impl Drop for Rejected<'_> {
    fn drop(&mut self) {
        self.sets.clear();
        self.budget.give_back(self.sockets);
    }
}

/// A second socket of the set collided: drop this attempt and pick another port.
fn retry_attempt(e: &std::io::Error, windows: bool) -> bool {
    e.kind() == std::io::ErrorKind::AddrInUse || (windows && e.raw_os_error() == Some(WSAEACCES))
}

/// Port 0 picks the first TCP socket atomically; a collision on a later socket of the set
/// (another family, UDP) retries the whole acquisition, never the test.
fn reserve(scope: Scope, udp: bool) -> u16 {
    reserve_within(scope, udp, MAX_ATTEMPTS, &RETAINED)
}

fn reserve_within(scope: Scope, udp: bool, max_attempts: usize, budget: &SocketBudget) -> u16 {
    let ips = ips(scope);
    // Keep each incomplete set's port-0 TCP socket (and any companions) bound so
    // the next port-0 pick cannot return the same rejected port. Never register it.
    let mut rejected = Rejected::new(budget);
    let mut last = None;
    'attempt: for attempt in 1..=max_attempts {
        let first = bind_tcp(SocketAddr::new(ips[0], 0)).expect("bind a port-0 TCP socket");
        let port = first.local_addr().unwrap().port();
        let mut slots = SocketSet::new();
        slots.insert(
            (SocketAddr::new(ips[0], port), Proto::Tcp),
            Slot::Tcp(first),
        );
        for (i, ip) in ips.iter().copied().enumerate() {
            let addr = SocketAddr::new(ip, port);
            if i > 0 {
                match injected_bind_error(addr, Proto::Tcp).map_or_else(|| bind_tcp(addr), Err) {
                    Ok(s) => {
                        slots.insert((addr, Proto::Tcp), Slot::Tcp(s));
                    }
                    Err(e) if ipv6_unavailable(ip, &e) => continue,
                    Err(e) if retry_attempt(&e, cfg!(windows)) => {
                        rejected.hold(slots, scope, attempt, &e);
                        last = Some(e);
                        continue 'attempt;
                    }
                    Err(e) => panic!("TCP reservation of {addr} failed: {e}"),
                }
            }
            if udp {
                match injected_bind_error(addr, Proto::Udp)
                    .map_or_else(|| std::net::UdpSocket::bind(addr), Err)
                {
                    Ok(s) => {
                        slots.insert((addr, Proto::Udp), Slot::Udp(s));
                    }
                    Err(e) if ipv6_unavailable(ip, &e) => {}
                    Err(e) if retry_attempt(&e, cfg!(windows)) => {
                        rejected.hold(slots, scope, attempt, &e);
                        last = Some(e);
                        continue 'attempt;
                    }
                    Err(e) => panic!("UDP reservation of {addr} failed: {e}"),
                }
            }
        }
        let previous = held().insert(port, slots);
        assert!(previous.is_none(), "port {port} reserved twice");
        return port;
    }
    let last = last.expect("exhaustion follows at least one retried bind error");
    panic!(
        "could not reserve a complete socket set for {scope:?} in {max_attempts} attempts; last error: {last}"
    );
}

/// The held slot for `addr`, if this port is reserved. `None` when the port was never
/// reserved here (a real bind follows) or the slot is lent out (the real bind then fails
/// against the test's copy, as intended). A reserved port asked for an address it was not
/// reserved for is a test bug: reserve with the scope the code under test binds first.
fn take(addr: SocketAddr, proto: Proto) -> Option<Slot> {
    let slot = {
        let mut held = held();
        let slots = held.get_mut(&addr.port())?;
        let slot = slots.remove(&(addr, proto));
        match slot {
            Some(Slot::Lent) => {
                slots.insert((addr, proto), Slot::Lent);
                return None;
            }
            Some(_) if slots.is_empty() => {
                held.remove(&addr.port());
            }
            _ => {}
        }
        slot
    };
    Some(slot.unwrap_or_else(|| {
        panic!(
            "port {} is reserved, but not for {proto:?} {addr}; reserve it with the scope that is \
             bound first, or release() it before a scope change",
            addr.port()
        )
    }))
}

/// For the real TCP bind (`cfg(test)` only): the held socket for `addr`, listening.
pub(crate) fn take_tcp(addr: SocketAddr) -> Option<std::io::Result<tokio::net::TcpListener>> {
    take(addr, Proto::Tcp).map(|slot| match slot {
        Slot::Tcp(socket) => {
            #[cfg(unix)]
            socket.set_reuseaddr(true)?;
            socket.listen(1024)
        }
        Slot::Listening(listener) => {
            listener.set_nonblocking(true)?;
            tokio::net::TcpListener::from_std(listener)
        }
        Slot::Udp(_) | Slot::Lent => unreachable!("TCP slot"),
    })
}

/// For the real UDP bind (`cfg(test)` only): the held socket for `addr`.
pub(crate) fn take_udp(addr: SocketAddr) -> Option<std::io::Result<tokio::net::UdpSocket>> {
    take(addr, Proto::Udp).map(|slot| match slot {
        Slot::Udp(socket) => {
            socket.set_nonblocking(true)?;
            tokio::net::UdpSocket::from_std(socket)
        }
        Slot::Tcp(_) | Slot::Listening(_) | Slot::Lent => unreachable!("UDP slot"),
    })
}

fn lend(addr: SocketAddr, proto: Proto) -> Slot {
    let mut held = held();
    let slots = held
        .get_mut(&addr.port())
        .unwrap_or_else(|| panic!("port {} is not reserved", addr.port()));
    let slot = slots
        .insert((addr, proto), Slot::Lent)
        .unwrap_or_else(|| panic!("{proto:?} {addr} is not reserved"));
    assert!(!matches!(slot, Slot::Lent), "{proto:?} {addr} already lent");
    slot
}

/// Lend the held TCP socket for `addr` to the test, listening ("another program has it").
pub(crate) fn lend_tcp(addr: SocketAddr) -> tokio::net::TcpListener {
    match lend(addr, Proto::Tcp) {
        Slot::Tcp(socket) => socket.listen(1024).unwrap(),
        Slot::Listening(listener) => {
            listener.set_nonblocking(true).unwrap();
            tokio::net::TcpListener::from_std(listener).unwrap()
        }
        Slot::Udp(_) | Slot::Lent => unreachable!("TCP slot"),
    }
}

/// Lend the held UDP socket for `addr` to the test ("another program has the UDP half").
pub(crate) fn lend_udp(addr: SocketAddr) -> tokio::net::UdpSocket {
    match lend(addr, Proto::Udp) {
        Slot::Udp(socket) => {
            socket.set_nonblocking(true).unwrap();
            tokio::net::UdpSocket::from_std(socket).unwrap()
        }
        Slot::Tcp(_) | Slot::Listening(_) | Slot::Lent => unreachable!("UDP slot"),
    }
}

/// Hand a lent TCP listener back: the next real bind of its address takes it over, so the
/// port is never free in between ("the port is free again" without a reacquire).
pub(crate) fn restore_tcp(listener: tokio::net::TcpListener) {
    let addr = listener.local_addr().unwrap();
    let listener = listener.into_std().unwrap();
    let mut held = held();
    let slot = held
        .get_mut(&addr.port())
        .and_then(|slots| slots.get_mut(&(addr, Proto::Tcp)))
        .unwrap_or_else(|| panic!("TCP {addr} was not lent"));
    assert!(matches!(slot, Slot::Lent), "TCP {addr} was not lent");
    *slot = Slot::Listening(listener);
}

/// Drop whatever is still held for `port` (and forget its loans), before the test moves the
/// port to a scope it was not reserved for.
pub(crate) fn release(port: u16) {
    held().remove(&port);
}

/// A TCP port nothing listens on, held bound (connects are refused) for as long as the
/// returned socket lives.
pub(crate) fn closed_tcp_port() -> (tokio::net::TcpSocket, u16) {
    let socket = bind_tcp((Ipv4Addr::LOCALHOST, 0).into()).expect("bind a port-0 TCP socket");
    let port = socket.local_addr().unwrap().port();
    (socket, port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, ErrorKind};
    use std::rc::Rc;

    #[test]
    fn the_attempt_classifier_retries_wsaeacces_only_on_windows() {
        let excluded = io::Error::from_raw_os_error(10013);
        assert!(retry_attempt(&excluded, true));
        assert!(!retry_attempt(&excluded, false));
        for windows in [false, true] {
            assert!(retry_attempt(
                &io::Error::from(ErrorKind::AddrInUse),
                windows
            ));
            assert!(!retry_attempt(
                &io::Error::from(ErrorKind::PermissionDenied),
                windows
            ));
            assert!(!retry_attempt(&io::Error::from(ErrorKind::Other), windows));
        }
    }

    fn assert_rejected_ports_are_distinct_and_unregistered(rejected: &[u16], port: u16) {
        let held = held();
        for (i, rejected_port) in rejected.iter().enumerate() {
            assert_ne!(*rejected_port, port);
            assert!(!rejected[..i].contains(rejected_port));
            assert!(!held.contains_key(rejected_port));
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_excluded_udp_port_on_windows_picks_another_port_before_any_test_sees_it() {
        for scope in [Scope::Localhost, Scope::Anyone] {
            let rejected = Rc::new(RefCell::new(Vec::new()));
            let seen = Rc::clone(&rejected);
            let _fault = bind_fault(move |addr, proto| {
                if proto != Proto::Udp {
                    return None;
                }
                let mut seen = seen.borrow_mut();
                if seen.contains(&addr.port()) {
                    return Some(io::Error::from_raw_os_error(10013));
                }
                if seen.len() < 3 {
                    seen.push(addr.port());
                    return Some(io::Error::from_raw_os_error(10013));
                }
                None
            });
            let port = reserve_rosstalk(scope);
            let rejected = rejected.borrow();
            assert_eq!(rejected.len(), 3);
            assert_rejected_ports_are_distinct_and_unregistered(&rejected, port);
            {
                let held = held();
                let slots = held.get(&port).unwrap();
                let primary = SocketAddr::new(ips(scope)[0], port);
                assert!(matches!(
                    slots.get(&(primary, Proto::Tcp)),
                    Some(Slot::Tcp(_))
                ));
                assert!(matches!(
                    slots.get(&(primary, Proto::Udp)),
                    Some(Slot::Udp(_))
                ));
                let v6 = SocketAddr::new(Ipv6Addr::LOCALHOST.into(), port);
                if scope == Scope::Localhost && slots.contains_key(&(v6, Proto::Tcp)) {
                    assert!(matches!(slots.get(&(v6, Proto::Tcp)), Some(Slot::Tcp(_))));
                    assert!(matches!(slots.get(&(v6, Proto::Udp)), Some(Slot::Udp(_))));
                    assert_eq!(slots.len(), 4);
                } else {
                    assert_eq!(slots.len(), 2);
                }
            }
            release(port);
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_excluded_secondary_tcp_port_on_windows_picks_another_port() {
        let rejected = Rc::new(RefCell::new(None));
        let seen = Rc::clone(&rejected);
        let _fault = bind_fault(move |addr, proto| {
            if proto == Proto::Tcp && addr.ip() == IpAddr::V6(Ipv6Addr::LOCALHOST) {
                let mut seen = seen.borrow_mut();
                if seen.is_none() {
                    *seen = Some(addr.port());
                    return Some(io::Error::from_raw_os_error(10013));
                }
            }
            None
        });
        let port = reserve_rosstalk(Scope::Localhost);
        // The hook runs before the IPv6 bind, so it is reached even without IPv6 loopback.
        let rejected = rejected
            .borrow()
            .expect("the secondary TCP bind reached the hook");
        assert_rejected_ports_are_distinct_and_unregistered(&[rejected], port);
        assert!(held().contains_key(&port));
        release(port);
    }

    /// The errors this platform retries an attempt on.
    fn retryable_errors() -> Vec<fn() -> io::Error> {
        let mut errors: Vec<fn() -> io::Error> = vec![|| io::Error::from(ErrorKind::AddrInUse)];
        if cfg!(windows) {
            errors.push(|| io::Error::from_raw_os_error(10013));
        }
        errors
    }

    fn ipv6_loopback_available() -> bool {
        bind_tcp((Ipv6Addr::LOCALHOST, 0).into()).is_ok()
    }

    /// The failure message of a reservation that is expected to panic.
    fn reservation_failure(reserve: impl FnOnce() -> u16) -> String {
        let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(reserve))
            .expect_err("the reservation should fail");
        match payload.downcast::<String>() {
            Ok(message) => *message,
            Err(payload) => (*payload.downcast::<&str>().unwrap()).to_owned(),
        }
    }

    type Sockets = Vec<(SocketAddr, Proto)>;

    #[derive(Default)]
    struct Trace {
        /// The port of the attempt in progress.
        port: Option<u16>,
        /// The sockets the attempt in progress has bound so far.
        current: Sockets,
        /// Per injected rejection, the sockets that attempt had bound.
        rejected: Vec<Sockets>,
        /// Attempts that started with earlier rejected sockets and found them still held.
        checked: usize,
    }

    /// While retries continue, every socket of every earlier rejected attempt must still be
    /// bound (an exact-address bind of it is refused) and its port must not be registered.
    fn assert_still_held_and_unregistered(rejected: &[Sockets]) {
        let held = held();
        for &(addr, proto) in rejected.iter().flatten() {
            assert!(
                !held.contains_key(&addr.port()),
                "rejected port {} was registered",
                addr.port()
            );
            let rebind = match proto {
                Proto::Tcp => bind_tcp(addr).err(),
                Proto::Udp => std::net::UdpSocket::bind(addr).err(),
            };
            let e = rebind.unwrap_or_else(|| {
                panic!("rejected {proto:?} {addr} was released mid-reservation")
            });
            assert!(
                e.kind() == ErrorKind::AddrInUse
                    || (cfg!(windows) && e.raw_os_error() == Some(WSAEACCES)),
                "rejected {proto:?} {addr}: unexpected rebind error {e}"
            );
        }
    }

    /// Inject `error()` at `target` on the first `faults` attempts that reach it. At the first
    /// hooked bind of every attempt (the primary port-0 TCP socket is already bound by then),
    /// check every earlier rejected socket and that the budget (`used`) counts all of them.
    fn trace_rejections(
        primary: IpAddr,
        target: (IpAddr, Proto),
        faults: usize,
        error: fn() -> io::Error,
        used: impl Fn() -> usize + 'static,
    ) -> (FaultGuard, Rc<RefCell<Trace>>) {
        let trace = Rc::new(RefCell::new(Trace::default()));
        let t = Rc::clone(&trace);
        let guard = bind_fault(move |addr, proto| {
            let mut t = t.borrow_mut();
            if t.port != Some(addr.port()) {
                t.port = Some(addr.port());
                t.current = vec![(SocketAddr::new(primary, addr.port()), Proto::Tcp)];
                if !t.rejected.is_empty() {
                    assert_still_held_and_unregistered(&t.rejected);
                    let traced: usize = t.rejected.iter().map(Vec::len).sum();
                    let used = used();
                    assert!(
                        used >= traced,
                        "the budget counts {used} of {traced} retained sockets"
                    );
                    t.checked += 1;
                }
            }
            if (addr.ip(), proto) == target && t.rejected.len() < faults {
                let set = std::mem::take(&mut t.current);
                t.rejected.push(set);
                return Some(error());
            }
            t.current.push((addr, proto));
            None
        });
        (guard, trace)
    }

    #[test]
    fn rejected_sockets_stay_bound_and_unregistered_while_retries_continue() {
        const FAULTS: usize = 4;
        let v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let any = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
        // (scope, rejected socket, sockets a rejected attempt keeps)
        let mut cases = vec![
            (Scope::Localhost, (v4, Proto::Udp), 1),
            (Scope::Anyone, (any, Proto::Udp), 1),
            // The hook runs before the real bind, so this path is reached without IPv6.
            (Scope::Localhost, (v6, Proto::Tcp), 2),
        ];
        if ipv6_loopback_available() {
            cases.push((Scope::Localhost, (v6, Proto::Udp), 3));
        }
        for error in retryable_errors() {
            for &(scope, target, kept) in &cases {
                let budget = Rc::new(SocketBudget::new(64));
                let port = {
                    let b = Rc::clone(&budget);
                    let (_fault, trace) =
                        trace_rejections(ips(scope)[0], target, FAULTS, error, move || b.used());
                    let port = reserve_within(scope, true, 16, &budget);
                    let trace = trace.borrow();
                    assert_eq!(trace.rejected.len(), FAULTS, "{scope:?} {target:?}");
                    assert!(trace.checked >= FAULTS, "{scope:?} {target:?}");
                    for set in &trace.rejected {
                        assert_eq!(set.len(), kept, "{scope:?} {target:?}: {set:?}");
                    }
                    let ports: Vec<u16> =
                        trace.rejected.iter().map(|set| set[0].0.port()).collect();
                    assert_rejected_ports_are_distinct_and_unregistered(&ports, port);
                    port
                };
                // Rejected sockets live exactly as long as the reservation call.
                assert_eq!(budget.used(), 0, "{scope:?} {target:?}");
                assert!(held().contains_key(&port));
                release(port);
            }
        }
    }

    #[test]
    fn real_reservations_count_against_the_process_wide_budget() {
        let (_fault, trace) = trace_rejections(
            Ipv4Addr::LOCALHOST.into(),
            (Ipv4Addr::LOCALHOST.into(), Proto::Udp),
            2,
            || io::Error::from(ErrorKind::AddrInUse),
            // Other tests may hold retained sockets too: the hook asserts a lower bound.
            || RETAINED.used(),
        );
        let port = reserve_rosstalk(Scope::Localhost);
        assert_eq!(trace.borrow().rejected.len(), 2);
        assert!(trace.borrow().checked >= 2);
        release(port);
    }

    #[cfg(not(windows))]
    #[test]
    #[should_panic(expected = "UDP reservation of")]
    fn other_platforms_still_fail_loudly_on_a_windows_permission_error() {
        let _fault = bind_fault(|_, proto| {
            (proto == Proto::Udp).then(|| io::Error::from_raw_os_error(10013))
        });
        reserve_rosstalk(Scope::Localhost);
    }

    #[cfg(not(windows))]
    #[test]
    #[should_panic(expected = "UDP reservation of")]
    fn other_platforms_still_fail_loudly_on_a_permission_error() {
        let _fault = bind_fault(|_, proto| {
            (proto == Proto::Udp).then(|| io::Error::from(ErrorKind::PermissionDenied))
        });
        reserve_rosstalk(Scope::Localhost);
    }

    #[cfg(windows)]
    #[test]
    #[should_panic(expected = "UDP reservation of")]
    fn windows_still_fails_loudly_on_a_non_retryable_error() {
        let _fault =
            bind_fault(|_, proto| (proto == Proto::Udp).then(|| io::Error::from(ErrorKind::Other)));
        reserve_rosstalk(Scope::Localhost);
    }

    /// Reject every attempt at the IPv4 UDP companion (the first hooked bind, so each rejected
    /// attempt keeps exactly its primary TCP socket), labelling each error with its attempt.
    fn reject_every_attempt() -> (FaultGuard, Rc<RefCell<usize>>) {
        let attempts = Rc::new(RefCell::new(0));
        let seen = Rc::clone(&attempts);
        let guard = bind_fault(move |_, proto| {
            (proto == Proto::Udp).then(|| {
                let mut seen = seen.borrow_mut();
                *seen += 1;
                io::Error::new(ErrorKind::AddrInUse, format!("injected #{seen}"))
            })
        });
        (guard, attempts)
    }

    #[test]
    fn the_attempt_bound_is_exact_and_reports_the_last_retried_error() {
        let budget = SocketBudget::new(64);
        let (_fault, attempts) = reject_every_attempt();
        let message = reservation_failure(|| reserve_within(Scope::Localhost, true, 8, &budget));
        assert_eq!(*attempts.borrow(), 8);
        assert_eq!(
            message,
            "could not reserve a complete socket set for Localhost in 8 attempts; \
             last error: injected #8"
        );
        assert_eq!(
            budget.used(),
            0,
            "rejected sockets outlived the failed call"
        );
    }

    #[test]
    fn the_retained_socket_budget_ends_retries_with_its_own_diagnostic() {
        // One socket per rejected attempt: five fit exactly, the sixth would pass the budget.
        let budget = SocketBudget::new(5);
        let (_fault, attempts) = reject_every_attempt();
        let message = reservation_failure(|| reserve_within(Scope::Localhost, true, 100, &budget));
        assert_eq!(*attempts.borrow(), 6);
        assert_eq!(
            message,
            "could not reserve a complete socket set for Localhost: holding the 1 sockets of \
             rejected attempt 6 would pass the retained-socket budget (5 of 5 in use); \
             last error: injected #6"
        );
        assert_eq!(
            budget.used(),
            0,
            "rejected sockets outlived the failed call"
        );
    }

    #[test]
    fn the_budget_counts_every_socket_and_is_shared_by_concurrent_reservations() {
        fn set(sockets: usize) -> SocketSet {
            (0..sockets)
                .map(|_| {
                    let socket = bind_tcp((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
                    (
                        (socket.local_addr().unwrap(), Proto::Tcp),
                        Slot::Tcp(socket),
                    )
                })
                .collect()
        }
        let e = io::Error::from(ErrorKind::AddrInUse);
        let budget = SocketBudget::new(6);
        let mut first = Rejected::new(&budget);
        first.hold(set(3), Scope::Localhost, 1, &e);
        assert_eq!(budget.used(), 3);
        {
            let mut second = Rejected::new(&budget);
            second.hold(set(3), Scope::Localhost, 1, &e);
            assert_eq!(budget.used(), 6, "a set that fits exactly is held");
            let message = reservation_failure(|| {
                second.hold(set(1), Scope::Localhost, 2, &e);
                0
            });
            assert!(
                message.ends_with(
                    "holding the 1 sockets of rejected attempt 2 would pass the retained-socket \
                     budget (6 of 6 in use); last error: address in use"
                ),
                "{message}"
            );
        }
        assert_eq!(
            budget.used(),
            3,
            "the second reservation gave back only its own"
        );
        drop(first);
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn endless_collisions_end_in_a_reservation_diagnostic_not_in_descriptor_exhaustion() {
        // The real policy (attempt bound and budget size) on a private count, so parallel
        // tests' real reservations never see this one's retained sockets. A rejected attempt
        // here keeps two sockets (IPv4 TCP and UDP; the hook runs before the IPv6 bind).
        let budget = SocketBudget::new(RETAINED.limit);
        let _fault = bind_fault(|addr, proto| {
            (addr.is_ipv6() && proto == Proto::Tcp).then(|| io::Error::from(ErrorKind::AddrInUse))
        });
        let message =
            reservation_failure(|| reserve_within(Scope::Localhost, true, MAX_ATTEMPTS, &budget));
        assert!(
            message.contains("would pass the retained-socket budget"),
            "{message}"
        );
        assert_eq!(budget.used(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn the_unix_budget_is_a_sixteenth_of_the_descriptor_limit() {
        assert_eq!(unix_retained_sockets(32), 4);
        assert_eq!(unix_retained_sockets(256), 16);
        assert_eq!(unix_retained_sockets(1024), 64);
        assert_eq!(unix_retained_sockets(1 << 20), 64);
        assert_eq!(
            RETAINED.limit,
            unix_retained_sockets(descriptor_soft_limit())
        );
        assert_eq!(MAX_ATTEMPTS, 100);
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_budget_covers_its_attempt_bound() {
        assert_eq!(MAX_ATTEMPTS, 1000);
        assert_eq!(RETAINED.limit, 1024);
    }

    #[tokio::test]
    async fn a_reserved_port_refuses_connects_and_other_binds_until_taken() {
        let port = reserve_rosstalk(Scope::Localhost);
        let v4: SocketAddr = (Ipv4Addr::LOCALHOST, port).into();
        assert!(tokio::net::TcpStream::connect(v4).await.is_err());
        assert!(tokio::net::TcpListener::bind(v4).await.is_err());
        assert!(tokio::net::UdpSocket::bind(v4).await.is_err());
        let tcp = take_tcp(v4).unwrap().unwrap();
        let udp = take_udp(v4).unwrap().unwrap();
        assert_eq!(tcp.local_addr().unwrap(), v4);
        assert_eq!(udp.local_addr().unwrap(), v4);
        assert!(tokio::net::TcpStream::connect(v4).await.is_ok());
        let v6: SocketAddr = (Ipv6Addr::LOCALHOST, port).into();
        // Present when the host has IPv6 loopback; either way the port is then fully taken.
        let _ = take_tcp(v6);
        let _ = take_udp(v6);
        assert!(!held().contains_key(&port));
        // A port never reserved here is the real bind's business.
        assert!(take_tcp((Ipv4Addr::LOCALHOST, 1).into()).is_none());
    }

    #[tokio::test]
    async fn a_lent_socket_fails_the_real_take_and_restores_without_a_gap() {
        let port = reserve_http(Scope::Anyone);
        let addr: SocketAddr = (Ipv4Addr::UNSPECIFIED, port).into();
        let taken = lend_tcp(addr);
        assert!(take_tcp(addr).is_none());
        assert!(tokio::net::TcpListener::bind(addr).await.is_err());
        restore_tcp(taken);
        let listener = take_tcp(addr).unwrap().unwrap();
        assert_eq!(listener.local_addr().unwrap(), addr);
    }

    #[test]
    #[should_panic(expected = "reserve it with the scope that is bound first")]
    fn taking_an_address_the_port_was_not_reserved_for_is_a_test_bug() {
        let port = reserve_http(Scope::Anyone);
        let _ = take_tcp((Ipv4Addr::LOCALHOST, port).into());
    }
}
