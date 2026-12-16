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
const MAX_ATTEMPTS: usize = 1000;

/// A second socket of the set collided: drop this attempt and pick another port.
fn retry_attempt(e: &std::io::Error, windows: bool) -> bool {
    e.kind() == std::io::ErrorKind::AddrInUse || (windows && e.raw_os_error() == Some(WSAEACCES))
}

/// Port 0 picks the first TCP socket atomically; a collision on a later socket of the set
/// (another family, UDP) retries the whole acquisition, never the test.
fn reserve(scope: Scope, udp: bool) -> u16 {
    reserve_within(scope, udp, MAX_ATTEMPTS)
}

fn reserve_within(scope: Scope, udp: bool, max_attempts: usize) -> u16 {
    let ips = ips(scope);
    // Keep each incomplete set's port-0 TCP socket (and any companions) bound so
    // the next port-0 pick cannot return the same rejected port. Never register it.
    let mut rejected = Vec::new();
    let mut last = None;
    'attempt: for _ in 0..max_attempts {
        let first = bind_tcp(SocketAddr::new(ips[0], 0)).expect("bind a port-0 TCP socket");
        let port = first.local_addr().unwrap().port();
        let mut slots = HashMap::new();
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
                        last = Some(e);
                        rejected.push(slots);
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
                        last = Some(e);
                        rejected.push(slots);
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
        // If IPv6 loopback is unavailable and no secondary bind reaches the hook,
        // only successful reservation is required.
        if let Some(rejected) = *rejected.borrow() {
            assert_rejected_ports_are_distinct_and_unregistered(&[rejected], port);
        }
        assert!(held().contains_key(&port));
        release(port);
    }

    #[test]
    fn a_colliding_companion_socket_never_retries_the_same_port() {
        let rejected = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&rejected);
        let _fault = bind_fault(move |addr, proto| {
            if proto == Proto::Udp {
                let mut seen = seen.borrow_mut();
                if seen.len() < 5 {
                    seen.push(addr.port());
                    return Some(io::Error::from(ErrorKind::AddrInUse));
                }
            }
            None
        });
        let port = reserve_rosstalk(Scope::Localhost);
        let rejected = rejected.borrow();
        assert_eq!(rejected.len(), 5);
        assert_rejected_ports_are_distinct_and_unregistered(&rejected, port);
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

    #[test]
    #[should_panic(
        expected = "could not reserve a complete socket set for Localhost in 8 attempts"
    )]
    fn colliding_companion_sockets_eventually_exhaust_the_attempt_bound() {
        let _fault = bind_fault(|_, proto| {
            (proto == Proto::Udp).then(|| io::Error::from(ErrorKind::AddrInUse))
        });
        reserve_within(Scope::Localhost, true, 8);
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
