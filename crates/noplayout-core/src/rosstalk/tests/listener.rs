//! ADR 0127 §7–10 over real sockets against D1's rig: a byte-exact Companion transcript,
//! unknown Take IDs, UDP, the 16-client cap, nothing written back, the log limiters.

use crate::health::HealthState;
use crate::playout::tests::rig::*;
use crate::rosstalk::listener::*;
use crate::settings::{RossTalk, RossTalkOps, Scope};
use crate::show::Edit;
use serde_json::json;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

async fn free_port() -> u16 {
    // Even tests that release the sockets before a deliberate bind failure need a
    // candidate usable by UDP as well as TCP, not a Windows excluded UDP port.
    let sockets = reserve_sockets(Scope::Localhost).await;
    sockets[0].0.local_addr().unwrap().port()
}

fn reservation_should_retry(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
    )
}

#[test]
fn reservation_retries_occupied_and_access_denied_ports_only() {
    use std::io::{Error, ErrorKind};
    for kind in [ErrorKind::AddrInUse, ErrorKind::PermissionDenied] {
        assert!(reservation_should_retry(&Error::from(kind)), "{kind:?}");
    }
    for kind in [
        ErrorKind::AddrNotAvailable,
        ErrorKind::Unsupported,
        ErrorKind::Other,
    ] {
        assert!(!reservation_should_retry(&Error::from(kind)), "{kind:?}");
    }
    #[cfg(windows)]
    assert!(reservation_should_retry(&Error::from_raw_os_error(10013)));
}

/// Reserve every socket before passing the actual listeners into the resource.
async fn reserve_port(listener: &RossTalkListener, scope: Scope) -> u16 {
    listener.use_prebound(reserve_sockets(scope).await)
}

/// Port 0 chooses TCP atomically; UDP/IPv6 collisions retry acquisition, never a test.
/// Windows excluded port ranges can allow TCP but refuse UDP with WSAEACCES (10013),
/// so access-denied candidates retry too. Persistent denial still exhausts the bound.
async fn reserve_sockets(scope: Scope) -> Vec<(tokio::net::TcpListener, UdpSocket)> {
    reserve_sockets_with_udp(scope, UdpSocket::bind).await
}

async fn reserve_sockets_with_udp<F, Fut>(
    scope: Scope,
    mut bind_udp: F,
) -> Vec<(tokio::net::TcpListener, UdpSocket)>
where
    F: FnMut(SocketAddr) -> Fut,
    Fut: std::future::Future<Output = std::io::Result<UdpSocket>>,
{
    const ATTEMPTS: usize = 100;
    let mut rejected = Vec::new();
    let mut errors = Vec::new();
    for attempt in 1..=ATTEMPTS {
        let ip = if scope == Scope::Localhost {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let tcp = match tokio::net::TcpListener::bind((ip, 0)).await {
            Ok(tcp) => tcp,
            Err(e) if reservation_should_retry(&e) => {
                errors.push(format!(
                    "attempt {attempt} IPv4 TCP: {:?} ({:?})",
                    e.kind(),
                    e.raw_os_error()
                ));
                continue;
            }
            Err(e) => panic!(
                "TCP reservation failed: {:?}: {e}; prior: {errors:?}",
                e.kind()
            ),
        };
        let port = tcp.local_addr().unwrap().port();
        let udp = match bind_udp((ip, port).into()).await {
            Ok(udp) => udp,
            Err(e) if reservation_should_retry(&e) => {
                errors.push(format!(
                    "attempt {attempt} IPv4 UDP: {:?} ({:?})",
                    e.kind(),
                    e.raw_os_error()
                ));
                rejected.push((Some(tcp), None));
                continue;
            }
            Err(e) => panic!(
                "UDP reservation failed: {:?}: {e}; prior: {errors:?}",
                e.kind()
            ),
        };
        let mut pairs = vec![(tcp, udp)];
        if scope == Scope::Localhost {
            let tcp = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await;
            let udp = bind_udp((Ipv6Addr::LOCALHOST, port).into()).await;
            match (&tcp, &udp) {
                (Ok(_), Ok(_)) => pairs.push((tcp.unwrap(), udp.unwrap())),
                (Err(e), _) | (_, Err(e)) if ipv6_loopback_unavailable(e) => {}
                (Err(e), _) | (_, Err(e)) if reservation_should_retry(e) => {
                    for (protocol, error) in
                        [("TCP", tcp.as_ref().err()), ("UDP", udp.as_ref().err())]
                    {
                        if let Some(error) = error {
                            errors.push(format!(
                                "attempt {attempt} IPv6 {protocol}: {:?} ({:?})",
                                error.kind(),
                                error.raw_os_error()
                            ));
                        }
                    }
                    rejected.extend(pairs.into_iter().map(|(tcp, udp)| (Some(tcp), Some(udp))));
                    rejected.push((tcp.ok(), udp.ok()));
                    continue;
                }
                (Err(e), _) | (_, Err(e)) => panic!(
                    "IPv6 reservation failed: {:?}: {e}; prior: {errors:?}",
                    e.kind()
                ),
            }
        }
        // Keep failed candidates unavailable to bind(0) until the selected set is complete.
        drop(rejected);
        return pairs;
    }
    panic!(
        "could not reserve a complete RossTalk socket set after {ATTEMPTS} attempts: \
         ports remained occupied or access-denied; per-attempt errors: {errors:?}"
    );
}

#[tokio::test]
async fn reservation_holds_rejected_tcp_candidates_until_a_complete_set_exists() {
    let rejected = Arc::new(std::sync::Mutex::new(None::<SocketAddr>));
    let observe = rejected.clone();
    let sockets = reserve_sockets_with_udp(Scope::Localhost, move |address| {
        let observe = observe.clone();
        async move {
            let old = {
                let mut first = observe.lock().unwrap();
                match *first {
                    None => {
                        *first = Some(address);
                        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
                    }
                    Some(old) => old,
                }
            };
            assert!(
                tokio::net::TcpListener::bind(old).await.is_err(),
                "rejected TCP candidate was released before success"
            );
            UdpSocket::bind(address).await
        }
    })
    .await;
    assert_ne!(
        sockets[0].0.local_addr().unwrap().port(),
        rejected.lock().unwrap().unwrap().port()
    );
}

/// A rig with items 12 (channel 1, layer 1), 13 (channel 1, layer 2) and 5 (channel 2,
/// layer 1), plus a listening RossTalk listener on a free port.
async fn listening_rig(scope: Scope) -> (Rig, RossTalkListener, SocketAddr) {
    let rig = Rig::start(RigOptions::default()).await;
    for (name, hash_, ch, layer, take_id) in [
        ("Scorebug", 'a', "1", 1, 12u16),
        ("Matchup", 'b', "1", 2, 13),
        ("Ticker", 'c', "2", 1, 5),
    ] {
        let id = rig.add(name, &hash(hash_), ch, layer, json!({})).await;
        rig.handle
            .edit(Edit::SetTakeId {
                item_id: id,
                take_id,
            })
            .await
            .unwrap();
    }
    let slot = Arc::new(OnceLock::new());
    slot.set(rig.handle.clone()).ok().unwrap();
    let mut listener = RossTalkListener::new(rig.health.clone(), slot);
    let port = reserve_port(&listener, scope).await;
    let lease = listener
        .apply(
            RossTalk {
                enabled: true,
                port,
            },
            scope,
        )
        .await
        .unwrap();
    listener.commit(lease);
    let addr = listener.local_addr().unwrap();
    assert_eq!(addr.port(), port);
    (rig, listener, (Ipv4Addr::LOCALHOST, port).into())
}

/// Nothing is ever written back: a read sees no bytes within the timeout.
async fn assert_silent(stream: &mut TcpStream) {
    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_millis(300), stream.read(&mut byte)).await;
    assert!(
        read.is_err(),
        "the listener wrote back: {:?}",
        read.map(|r| r.map(|n| &byte[..n]))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn companion_transcript_drives_playout_line_by_line_and_nothing_comes_back() {
    let (rig, mut listener, addr) = listening_rig(Scope::Localhost).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    // The exact bytes Companion's XPression module sends (fixture section A/B), one segment
    // per button press; playout state asserted after each.
    c.write_all(b"CUE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.cued("1").await.is_some() })
            .await
    );
    assert_eq!(rig.cued("1").await.unwrap().layer, 1);
    c.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    // NEXT: TAKE 12 again and cue the next item (13).
    c.write_all(b"NEXT\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.cued("1").await.is_some_and(|c| c.layer == 2) })
            .await
    );
    c.write_all(b"READ\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 2).await.is_some() })
            .await
    );
    c.write_all(b"SEQO 12\r\n").await.unwrap();
    assert!(rig.wait_gone("1", 1).await);
    assert!(rig.on_layer("1", 2).await.is_some());
    c.write_all(b"CLFB 0\r\n").await.unwrap();
    assert!(rig.wait_gone("1", 2).await);
    c.write_all(b"GPI 05\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("2", 1).await.is_some() })
            .await
    );
    c.write_all(b"CRLA\r\n").await.unwrap();
    assert!(rig.wait_gone("2", 1).await);
    // Two commands in one segment, CRLF split across segments, an unknown verb between: the
    // connection survives and order holds.
    c.write_all(b"SEQI 12:1\r\nFOO 1\r\nTAKE 5:1:4\r")
        .await
        .unwrap();
    c.write_all(b"\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    assert!(
        rig.wait_until(|| async { rig.on_layer("2", 4).await.is_some() })
            .await
    );
    c.write_all(b"CLRA\r\n").await.unwrap();
    assert!(rig.wait_gone("1", 1).await && rig.wait_gone("2", 4).await);
    assert_silent(&mut c).await;
    let h = rig.health.snapshot().rosstalk.unwrap();
    assert_eq!(
        (h.enabled, h.port, h.state.as_str()),
        (true, addr.port(), "listening")
    );
    assert_eq!(h.tcp_clients, 1);
    assert_eq!(h.unknown_count, 1);
    assert!(h.last_command_at.is_some());
    drop(c);
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 0 })
            .await
    );
    listener.shutdown().await;
    assert!(TcpStream::connect(addr).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_take_id_changes_nothing_and_is_listed_in_health() {
    let (rig, _listener, addr) = listening_rig(Scope::Localhost).await;
    let seq = (rig.last_seq("1").await, rig.last_seq("2").await);
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"TAKE 47:0:1\r\nCUE 48\r\nGPI 49\r\n")
        .await
        .unwrap();
    assert!(
        rig.wait_until(|| async {
            rig.health
                .snapshot()
                .playout
                .is_some_and(|p| p.unknown_take_ids.len() == 3)
        })
        .await
    );
    let ids: Vec<u16> = rig
        .health
        .snapshot()
        .playout
        .unwrap()
        .unknown_take_ids
        .iter()
        .map(|u| u.take_id)
        .collect();
    assert_eq!(ids, vec![47, 48, 49]);
    assert_eq!((rig.last_seq("1").await, rig.last_seq("2").await), seq);
    assert_silent(&mut c).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn udp_datagrams_carry_one_or_more_commands() {
    let (rig, _listener, addr) = listening_rig(Scope::Localhost).await;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    udp.send_to(b"TAKE 12:0:1\r\nTAKE 13:0:2\r\n", addr)
        .await
        .unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 2).await.is_some() })
            .await
    );
    // A datagram without a terminator is not executed (ADR 0127 §1).
    let seq = rig.last_seq("2").await;
    udp.send_to(b"TAKE 5", addr).await.unwrap();
    udp.send_to(b"CLRA\r\n", addr).await.unwrap();
    assert!(rig.wait_gone("1", 1).await && rig.wait_gone("1", 2).await);
    assert_eq!(rig.last_seq("2").await, seq);
    let mut byte = [0u8; 1];
    assert!(
        tokio::time::timeout(Duration::from_millis(300), udp.recv_from(&mut byte))
            .await
            .is_err(),
        "nothing is written back over UDP"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_seventeenth_tcp_client_is_accepted_and_closed() {
    let (rig, _listener, addr) = listening_rig(Scope::Localhost).await;
    let mut clients = Vec::new();
    for _ in 0..MAX_TCP_CLIENTS {
        let mut c = TcpStream::connect(addr).await.unwrap();
        c.write_all(b"NOOP\r\n").await.unwrap();
        clients.push(c);
    }
    assert!(
        rig.wait_until(|| async {
            rig.health.snapshot().rosstalk.unwrap().tcp_clients == MAX_TCP_CLIENTS
        })
        .await
    );
    let mut extra = TcpStream::connect(addr).await.unwrap();
    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(2), extra.read(&mut byte)).await;
    assert_eq!(read.unwrap().unwrap(), 0, "closed by the listener");
    assert_eq!(
        rig.health.snapshot().rosstalk.unwrap().tcp_clients,
        MAX_TCP_CLIENTS
    );
    // The held clients still work; one leaving frees a slot.
    clients[3].write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    drop(clients.pop());
    assert!(
        rig.wait_until(|| async {
            rig.health.snapshot().rosstalk.unwrap().tcp_clients == MAX_TCP_CLIENTS - 1
        })
        .await
    );
    let mut again = TcpStream::connect(addr).await.unwrap();
    again.write_all(b"CLRA\r\n").await.unwrap();
    assert!(rig.wait_gone("1", 1).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_before_the_playout_actor_exists_are_dropped_not_crashed() {
    let health = HealthState::new();
    let slot: Arc<OnceLock<crate::playout::PlayoutHandle>> = Arc::new(OnceLock::new());
    let mut listener = RossTalkListener::new(health.clone(), slot.clone());
    let port = reserve_port(&listener, Scope::Anyone).await;
    let lease = listener
        .apply(
            RossTalk {
                enabled: true,
                port,
            },
            Scope::Anyone,
        )
        .await
        .unwrap();
    listener.commit(lease);
    assert_eq!(
        listener.local_addr().unwrap(),
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))
    );
    let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    c.write_all(b"TAKE 12:0:1\r\nNEXT\r\n").await.unwrap();
    assert_silent(&mut c).await;
    // Still connected and counted; nothing executed yet is recorded as a command.
    let h = health.snapshot().rosstalk.unwrap();
    assert_eq!((h.tcp_clients, h.last_command_at), (1, None));
    // Once the actor is there the same connection works.
    let rig = Rig::start(RigOptions::default()).await;
    let id = rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    rig.handle
        .edit(Edit::SetTakeId {
            item_id: id,
            take_id: 12,
        })
        .await
        .unwrap();
    slot.set(rig.handle.clone()).ok().unwrap();
    c.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    listener.shutdown().await;
}

/// Review R-R finding 5: a same-port family switch stops the old sockets first; when the new
/// bind fails and the old one cannot be rebound either, nothing listens, Health says `failed`
/// and the running configuration is reported disabled so the next apply re-plans the step.
#[tokio::test(flavor = "multi_thread")]
async fn a_double_bind_failure_on_a_family_switch_reports_the_listener_as_off_so_the_next_apply_replans()
 {
    let (rig, mut listener, addr) = listening_rig(Scope::Anyone).await;
    let config = RossTalk {
        enabled: true,
        port: addr.port(),
    };
    listener.fail_next_binds(2);
    let error = listener
        .apply(config.clone(), Scope::Localhost)
        .await
        .err()
        .expect("the switch fails");
    assert!(
        error.ends_with("The old listener couldn't be restored."),
        "{error}"
    );
    assert!(listener.local_addr().is_none());
    let h = rig.health.snapshot().rosstalk.unwrap();
    assert_eq!((h.state.as_str(), h.port), ("failed", addr.port()));
    assert!(h.reason.is_some());
    assert_eq!(
        listener.snapshot(),
        Some(RossTalk {
            enabled: false,
            port: addr.port(),
        })
    );
    // The same enabled document applies again (the store plans a step because running says
    // off) and the listener comes back.
    let lease = listener.apply(config, Scope::Localhost).await.unwrap();
    listener.commit(lease);
    assert_eq!(listener.local_addr().map(|a| a.port()), Some(addr.port()));
    assert_eq!(rig.health.snapshot().rosstalk.unwrap().state, "listening");
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
}

/// Wait until the listener closed `c`: a read returns EOF or an error (ADR 0127 §7/§8: a stop
/// closes its clients at commit).
async fn assert_closed_by_listener(c: &mut TcpStream) {
    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(2), c.read(&mut byte)).await;
    match read {
        Ok(Ok(0)) | Ok(Err(_)) => {}
        other => panic!("client still open: {other:?}"),
    }
}

/// `TAKE 12:0:1` on a connection the listener should have dropped changes nothing.
async fn assert_take_is_dead(rig: &Rig, c: &mut TcpStream) {
    let seq = rig.last_seq("1").await;
    let _ = c.write_all(b"TAKE 12:0:1\r\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.on_layer("1", 1).await.is_none(), "orphan client took");
    assert_eq!(rig.last_seq("1").await, seq);
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 0 })
            .await,
        "slot not released: {:?}",
        rig.health.snapshot().rosstalk.unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn disabling_closes_connected_clients_at_commit() {
    let (rig, mut listener, addr) = listening_rig(Scope::Localhost).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"NOOP\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 1 })
            .await
    );
    let lease = listener
        .apply(
            RossTalk {
                enabled: false,
                port: addr.port(),
            },
            Scope::Localhost,
        )
        .await
        .unwrap();
    listener.commit(lease);
    assert_closed_by_listener(&mut c).await;
    assert_take_is_dead(&rig, &mut c).await;
    assert_eq!(rig.health.snapshot().rosstalk.unwrap().state, "off");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_change_closes_clients_of_the_old_port_at_commit() {
    let (rig, mut listener, addr) = listening_rig(Scope::Localhost).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"NOOP\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 1 })
            .await
    );
    let new_port = free_port().await;
    let lease = listener
        .apply(
            RossTalk {
                enabled: true,
                port: new_port,
            },
            Scope::Localhost,
        )
        .await
        .unwrap();
    listener.commit(lease);
    assert_closed_by_listener(&mut c).await;
    assert_take_is_dead(&rig, &mut c).await;
    // The new port serves.
    let mut n = TcpStream::connect((Ipv4Addr::LOCALHOST, new_port))
        .await
        .unwrap();
    n.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_closes_connected_clients() {
    let (rig, mut listener, addr) = listening_rig(Scope::Localhost).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"NOOP\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 1 })
            .await
    );
    listener.shutdown().await;
    assert_closed_by_listener(&mut c).await;
    assert_take_is_dead(&rig, &mut c).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tightening_the_scope_to_this_computer_only_drops_existing_clients() {
    let (rig, mut listener, addr) = listening_rig(Scope::Anyone).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(b"NOOP\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.health.snapshot().rosstalk.unwrap().tcp_clients == 1 })
            .await
    );
    // Same port, other bind family: the old sockets stop before the new ones bind.
    let lease = listener
        .apply(
            RossTalk {
                enabled: true,
                port: addr.port(),
            },
            Scope::Localhost,
        )
        .await
        .unwrap();
    listener.commit(lease);
    assert_closed_by_listener(&mut c).await;
    assert_take_is_dead(&rig, &mut c).await;
    assert_eq!(rig.health.snapshot().rosstalk.unwrap().state, "listening");
    let mut n = TcpStream::connect(addr).await.unwrap();
    n.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
}

/// "This computer only" binds both loopbacks like the HTTP port (`http/rebind.rs`); anyone
/// and LAN bind the IPv4 wildcard.
#[test]
fn bind_addresses_follow_the_access_scope() {
    assert_eq!(
        bind_addrs(Scope::Localhost, 7788),
        vec![
            SocketAddr::from((Ipv4Addr::LOCALHOST, 7788)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, 7788)),
        ]
    );
    assert_eq!(
        bind_addrs(Scope::Anyone, 7788),
        vec![SocketAddr::from((Ipv4Addr::UNSPECIFIED, 7788))]
    );
    assert_eq!(
        bind_addrs(Scope::Lan, 7788),
        vec![SocketAddr::from((Ipv4Addr::UNSPECIFIED, 7788))]
    );
}

/// A host without IPv6 (`::1` not available) still gets "This computer only" on IPv4 alone;
/// any other `::1` failure fails the step like an IPv4 one.
#[test]
fn only_a_missing_ipv6_loopback_is_tolerated() {
    use std::io::{Error, ErrorKind};
    assert!(ipv6_loopback_unavailable(&Error::from(
        ErrorKind::AddrNotAvailable
    )));
    assert!(ipv6_loopback_unavailable(&Error::from(
        ErrorKind::Unsupported
    )));
    assert!(!ipv6_loopback_unavailable(&Error::from(
        ErrorKind::AddrInUse
    )));
    assert!(!ipv6_loopback_unavailable(&Error::from(
        ErrorKind::PermissionDenied
    )));
}

/// `::1` is bindable on this host (the real-socket IPv6 tests return early where it is not).
async fn ipv6_loopback_available() -> bool {
    tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0))
        .await
        .is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn this_computer_only_serves_ipv6_loopback_over_tcp_and_udp() {
    if !ipv6_loopback_available().await {
        eprintln!("no IPv6 loopback on this host; skipped");
        return;
    }
    let (rig, listener, addr) = listening_rig(Scope::Localhost).await;
    // `local_addr` still reports the IPv4 loopback.
    assert_eq!(listener.local_addr(), Some(addr));
    let v6: SocketAddr = (Ipv6Addr::LOCALHOST, addr.port()).into();
    let mut c = TcpStream::connect(v6).await.unwrap();
    c.write_all(b"TAKE 12:0:1\r\n").await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 1).await.is_some() })
            .await
    );
    assert_eq!(rig.health.snapshot().rosstalk.unwrap().tcp_clients, 1);
    let udp = UdpSocket::bind((Ipv6Addr::LOCALHOST, 0)).await.unwrap();
    udp.send_to(b"TAKE 13:0:2\r\n", v6).await.unwrap();
    assert!(
        rig.wait_until(|| async { rig.on_layer("1", 2).await.is_some() })
            .await
    );
    assert_silent(&mut c).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_taken_ipv6_loopback_port_fails_the_step_and_leaves_no_ipv4_listener() {
    if !ipv6_loopback_available().await {
        eprintln!("no IPv6 loopback on this host; skipped");
        return;
    }
    let health = HealthState::new();
    let mut listener = RossTalkListener::new(health.clone(), Arc::new(OnceLock::new()));
    let port = free_port().await;
    let taken = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port))
        .await
        .unwrap();
    let error = listener
        .apply(
            RossTalk {
                enabled: true,
                port,
            },
            Scope::Localhost,
        )
        .await
        .err()
        .expect("the taken ::1 port fails the apply");
    assert_eq!(error, format!("Port {port} is in use by another program."));
    assert!(listener.local_addr().is_none());
    assert!(
        TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err(),
        "no IPv4 listener left behind"
    );
    assert!(UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).await.is_ok());
    drop(taken);
    // Anyone binds the IPv4 wildcard only: `::1` stays free.
    let lease = listener
        .apply(
            RossTalk {
                enabled: true,
                port,
            },
            Scope::Anyone,
        )
        .await
        .unwrap();
    listener.commit(lease);
    assert!(
        tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, port))
            .await
            .is_ok()
    );
    listener.shutdown().await;
}

/// PLAN §2.12 rail 4: a state change from a non-loopback address is logged at info with its
/// source; loopback stays at debug (TCP and UDP share `handle_frame`, so one function decides).
#[test]
fn a_done_command_from_a_non_loopback_peer_is_logged_at_info() {
    assert_eq!(
        done_level("127.0.0.1".parse().unwrap()),
        tracing::Level::DEBUG
    );
    assert_eq!(done_level("::1".parse().unwrap()), tracing::Level::DEBUG);
    assert_eq!(
        done_level("::ffff:127.0.0.1".parse().unwrap()),
        tracing::Level::DEBUG
    );
    assert_eq!(
        done_level("192.168.1.20".parse().unwrap()),
        tracing::Level::INFO
    );
    assert_eq!(
        done_level("::ffff:10.0.0.7".parse().unwrap()),
        tracing::Level::INFO
    );
    assert_eq!(done_level("fe80::1".parse().unwrap()), tracing::Level::INFO);
}

#[test]
fn unknown_command_log_shows_five_then_one_summary_per_minute() {
    let t0 = Instant::now();
    let mut r = RateLimit::new(UNKNOWN_LOG_BURST);
    for _ in 0..5 {
        assert_eq!(r.decide(t0), LogDecision::Log);
    }
    for i in 0..10 {
        assert_eq!(r.decide(t0 + Duration::from_secs(i)), LogDecision::Quiet);
    }
    assert_eq!(r.decide(t0 + LOG_WINDOW), LogDecision::Summary(11));
    assert_eq!(
        r.decide(t0 + LOG_WINDOW + Duration::from_secs(1)),
        LogDecision::Quiet
    );
    assert_eq!(r.decide(t0 + LOG_WINDOW * 2), LogDecision::Summary(2));
}

#[test]
fn reconnect_churn_logs_once_per_peer_ip_per_minute_with_the_suppressed_count() {
    let t0 = Instant::now();
    let a = "10.0.0.1".parse().unwrap();
    let b = "10.0.0.2".parse().unwrap();
    let mut churn = ChurnLog::default();
    assert_eq!(churn.connected(a, t0), Some(0));
    assert_eq!(churn.connected(b, t0), Some(0));
    for i in 1..=20 {
        assert_eq!(churn.connected(a, t0 + Duration::from_secs(2 * i)), None);
    }
    assert_eq!(churn.connected(a, t0 + LOG_WINDOW), Some(20));
    assert_eq!(churn.connected(b, t0 + LOG_WINDOW), Some(0));
}

/// Review R-R finding 7: a spoofed-source UDP flood adds one entry per address inside the
/// window; the map is capped, the oldest entry evicted.
#[test]
fn reconnect_churn_log_is_capped_under_a_flood_of_distinct_addresses() {
    let t0 = Instant::now();
    let mut churn = ChurnLog::default();
    for i in 0u32..5000 {
        let ip = std::net::Ipv4Addr::from(0x0b00_0000 + i);
        assert_eq!(
            churn.connected(ip.into(), t0 + Duration::from_millis(u64::from(i))),
            Some(0)
        );
    }
    assert!(
        churn.len() <= CHURN_LOG_MAX,
        "{} entries, cap {CHURN_LOG_MAX}",
        churn.len()
    );
    assert_eq!(CHURN_LOG_MAX, 1024);
    // The newest entries survived: a repeat from the last address is still suppressed.
    let last = std::net::Ipv4Addr::from(0x0b00_0000 + 4999);
    assert_eq!(
        churn.connected(last.into(), t0 + Duration::from_secs(6)),
        None
    );
}
