// SPDX-License-Identifier: GPL-3.0-only
//! The protocol end to end: two engines in this process on loopback find each other, pair,
//! exchange packets and a payload, and unpair. (The Android app's ProtocolTest/EngineTest.)

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::*;

type Rx = async_channel::Receiver<Event>;

/// A port nobody else here gets: each call goes on, and below 32768 the system gives none away by itself. (A port it had
/// picked was sometimes taken by another test before the engine listened on it.)
fn free_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(21000);
    loop {
        let port = NEXT.fetch_add(10, std::sync::atomic::Ordering::Relaxed);
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

fn engine(name: &str, trusted: HashMap<String, Vec<u8>>) -> (Arc<Engine>, Rx, tempdir::Dir) {
    let dir = tempdir::Dir::new(name);
    let (tcp, pay) = (free_port(), free_port());
    let cfg = Config {
        name: name.to_string(),
        kind: "phone".into(),
        bind: Ipv4Addr::LOCALHOST,
        udp_port: 0,
        peer_udp_port: 9,
        tcp_ports: (tcp, tcp),
        payload_ports: (pay, pay.saturating_add(8)),
        broadcast: false,
        targets: vec![],
        incoming: vec!["kdeconnect.ping".into(), "kdeconnect.share.request".into()],
        outgoing: vec!["kdeconnect.ping".into(), "kdeconnect.share.request".into()],
        download_dir: dir.0.clone(),
        allow_loopback: true,
    };
    let (tx, rx) = async_channel::unbounded();
    let _g = crate::rt::rt().enter();
    let e = Engine::start(cfg, tls::Identity::generate().unwrap(), trusted, tx);
    (e, rx, dir)
}

/// The next event that `pick` takes, within 10 s.
fn wait<T>(rx: &Rx, what: &str, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    crate::rt::rt().block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(v) = pick(rx.recv().await.expect("engine gone")) {
                    return v;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {what} within 10 s"))
    })
}

/// No event that `pick` takes arrives within `ms`.
fn none(rx: &Rx, ms: u64, what: &str, mut pick: impl FnMut(&Event) -> bool) {
    crate::rt::rt().block_on(async {
        let _ = tokio::time::timeout(Duration::from_millis(ms), async {
            loop {
                let ev = rx.recv().await.expect("engine gone");
                assert!(!pick(&ev), "unexpected {what}: {ev:?}");
            }
        })
        .await;
    });
}

fn listening(rx: &Rx) -> u16 {
    wait(rx, "listener", |ev| match ev {
        Event::Listening(r) => Some(r.expect("listen")),
        _ => None,
    })
}

/// Two started engines with a link between them (a found b).
fn linked() -> ((Arc<Engine>, Rx, tempdir::Dir), (Arc<Engine>, Rx, tempdir::Dir)) {
    let a = engine("Phone", HashMap::new());
    let b = engine("Desk computer", HashMap::new());
    listening(&a.1);
    let port = listening(&b.1);
    a.0.discovered(IpAddr::V4(Ipv4Addr::LOCALHOST), port, b.0.device_id().to_string(), packet::PROTOCOL_VERSION);
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    let seen = wait(&a.1, "connection on a", |ev| match ev {
        Event::Connected(i, s) if i.id == ib => Some((i, s)),
        _ => None,
    });
    assert_eq!(seen.0.name, "Desk computer");
    assert_eq!(seen.1, PairState::NotPaired);
    assert!(seen.0.accepts("kdeconnect.ping"));
    wait(&b.1, "connection on b", |ev| matches!(&ev, Event::Connected(i, _) if i.id == ia).then_some(()));
    (a, b)
}

fn pair(a: &(Arc<Engine>, Rx, tempdir::Dir), b: &(Arc<Engine>, Rx, tempdir::Dir)) {
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    let key_a = a.0.request_pair(&ib).expect("a key to compare");
    assert_eq!(a.0.pair_state(&ib), PairState::Requested);
    let key_b = wait(&b.1, "pair request", |ev| match ev {
        Event::PairRequest { id, key } if id == ia => Some(key),
        _ => None,
    });
    assert_eq!(key_a, key_b, "both sides show the same code");
    assert_eq!(key_a.len(), 8);
    assert_eq!(b.0.pair_state(&ia), PairState::RequestedByPeer);
    assert!(b.0.accept_pair(&ia));
    wait(&a.1, "paired on a", |ev| matches!(&ev, Event::Paired(i) if i.id == ib).then_some(()));
    assert!(a.0.is_trusted(&ib) && b.0.is_trusted(&ia));
    assert_eq!(a.0.pair_state(&ib), PairState::Paired);
}

#[test]
fn pair_talk_transfer_unpair() {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());

    // Not paired: a packet is neither sent nor handed on.
    assert!(!a.0.send(&ib, Packet::new("kdeconnect.ping", json!({"message": "too early"}))));
    assert!(a.0.send_raw(&ib, &Packet::new("kdeconnect.ping", json!({"message": "forced"}))));
    none(&b.1, 400, "packet from an unpaired device", |ev| matches!(ev, Event::Packet { .. }));

    pair(&a, &b);

    assert!(a.0.send(&ib, Packet::new("kdeconnect.ping", json!({"message": "hello"}))));
    let got = wait(&b.1, "ping", |ev| match ev {
        Event::Packet { id, packet, payload } if id == ia => Some((packet, payload.is_some())),
        _ => None,
    });
    assert_eq!((got.0.kind.as_str(), got.0.str("message"), got.1), ("kdeconnect.ping", Some("hello"), false));

    // A packet with bytes (an icon, album art): the bytes arrive whole on the payload port.
    let bytes: Vec<u8> = (0..200_000u32).map(|i| (i * 31 % 251) as u8).collect();
    b.0.send_with_bytes(&ia, Packet::new("kdeconnect.ping", json!({"message": "with bytes"})), bytes.clone());
    let got = wait(&a.1, "payload", |ev| match ev {
        Event::Packet { id, payload: Some(Payload::Bytes(v)), .. } if id == ib => Some(v),
        _ => None,
    });
    assert!(got == bytes, "payload differs ({} of {} bytes)", got.len(), bytes.len());

    // A shared file lands in the download folder under its own name.
    let src = b.2 .0.join("note to send.txt");
    std::fs::write(&src, b"line one\nline two\n").unwrap();
    b.0.share_files(&ia, vec![src], json!({}));
    let path = wait(&a.1, "received file", |ev| match ev {
        Event::Transfer(t) if t.incoming && t.state == TransferState::Done => t.path,
        Event::Transfer(Transfer { state: TransferState::Failed(why), .. }) => panic!("transfer failed: {why}"),
        _ => None,
    });
    assert_eq!(path.file_name().unwrap(), "note to send.txt");
    assert!(path.starts_with(&a.2 .0));
    assert_eq!(std::fs::read(&path).unwrap(), b"line one\nline two\n");

    // Unpairing on one side ends the trust on both.
    a.0.unpair(&ib);
    wait(&b.1, "unpaired on b", |ev| matches!(&ev, Event::Unpaired(id) if *id == ia).then_some(()));
    assert!(!a.0.is_trusted(&ib) && !b.0.is_trusted(&ia));
    assert!(!b.0.send(&ia, Packet::new("kdeconnect.ping", json!({}))));
    a.0.shutdown();
    b.0.shutdown();
}

#[test]
fn declined_and_withdrawn_requests() {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());

    a.0.request_pair(&ib).unwrap();
    wait(&b.1, "pair request", |ev| matches!(&ev, Event::PairRequest { id, .. } if *id == ia).then_some(()));
    assert!(b.0.verification_key(&ia).is_some());
    b.0.cancel_pair(&ia);
    let why = wait(&a.1, "refusal", |ev| match ev {
        Event::PairFailed { id, reason } if id == ib => Some(reason),
        _ => None,
    });
    assert_eq!(why, PairFailure::Declined);
    assert_eq!(a.0.pair_state(&ib), PairState::NotPaired);
    assert!(!a.0.is_trusted(&ib) && !b.0.is_trusted(&ia));
    assert!(a.0.verification_key(&ib).is_none());

    // The asker takes the request back: the other side stops asking and can't accept any more.
    a.0.request_pair(&ib).unwrap();
    wait(&b.1, "second request", |ev| matches!(&ev, Event::PairRequest { .. }).then_some(()));
    a.0.cancel_pair(&ib);
    wait(&b.1, "withdrawal", |ev| matches!(&ev, Event::PairFailed { reason: PairFailure::Cancelled, .. }).then_some(()));
    assert!(!b.0.accept_pair(&ia));
    assert!(!b.0.is_trusted(&ia));

    // An answer "yes" nobody asked for pairs nothing.
    assert!(b.0.send_raw(&ia, &Packet::new(packet::PAIR, json!({"pair": true}))));
    none(&a.1, 400, "pairing without a request from us", |ev| matches!(ev, Event::Paired(_)));
    assert!(!a.0.is_trusted(&ib));
    a.0.shutdown();
    b.0.shutdown();
}

/// `e` waits after every packet it sends: the other side's answer is there before the call ends.
fn slow(e: &Arc<Engine>) {
    e.pause.lock().unwrap().after_send = Duration::from_millis(250);
}

fn ask(a: &(Arc<Engine>, Rx, tempdir::Dir), b: &(Arc<Engine>, Rx, tempdir::Dir), what: &str) {
    let ia = a.0.device_id().to_string();
    a.0.request_pair(b.0.device_id()).expect("a request that goes out");
    wait(&b.1, what, |ev| matches!(&ev, Event::PairRequest { id, .. } if *id == ia).then_some(()));
}

/// b does `step`, which ends the pairing or the request; a asks again the moment it hears of it.
fn asked_again_at_once(paired: bool, step: impl FnOnce(&Engine, &str) + Send + 'static) {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    if paired { pair(&a, &b) } else { ask(&a, &b, "pair request") }
    slow(&b.0);
    let (e, id) = (b.0.clone(), ia.clone());
    let t = std::thread::spawn(move || step(&e, &id));
    wait(&a.1, "the end of it on a", |ev| matches!(&ev, Event::Unpaired(id) | Event::PairFailed { id, .. } if *id == ib).then_some(()));
    ask(&a, &b, "the new request");
    t.join().unwrap();
    assert_eq!(b.0.pair_state(&ia), PairState::RequestedByPeer);
    assert!(b.0.accept_pair(&ia), "the new request can be accepted");
    wait(&a.1, "paired on a", |ev| matches!(&ev, Event::Paired(i) if i.id == ib).then_some(()));
    assert!(a.0.is_trusted(&ib) && b.0.is_trusted(&ia));
    a.0.shutdown();
    b.0.shutdown();
}

#[test]
fn asked_again_right_after_declining() {
    asked_again_at_once(false, |b, ia| b.cancel_pair(ia));
}

#[test]
fn asked_again_right_after_unpairing() {
    asked_again_at_once(true, |b, ia| b.unpair(ia));
}

#[test]
fn asked_again_right_after_the_time_out() {
    asked_again_at_once(false, |b, ia| {
        let g = b.peers.lock().unwrap()[ia].pair_gen;
        b.pair_timed_out(ia, g);
    });
}

/// A packet that comes the moment our "yes" arrives isn't answered with "not paired".
#[test]
fn a_packet_right_after_accepting() {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    ask(&a, &b, "pair request");
    slow(&b.0);
    let (e, id) = (b.0.clone(), ia.clone());
    let t = std::thread::spawn(move || e.accept_pair(&id));
    wait(&a.1, "paired on a", |ev| matches!(&ev, Event::Paired(i) if i.id == ib).then_some(()));
    assert!(a.0.send(&ib, Packet::new("kdeconnect.ping", json!({}))));
    let mut paired = false;
    wait(&b.1, "the packet on b", |ev| match ev {
        Event::Paired(_) => {
            paired = true;
            None
        }
        Event::Packet { .. } => Some(()),
        _ => None,
    });
    assert!(paired, "the app hears of the pairing before the first packet");
    assert!(t.join().unwrap());
    none(&a.1, 300, "end of the pairing", |ev| matches!(ev, Event::Unpaired(_)));
    assert_eq!((a.0.pair_state(&ib), b.0.pair_state(&ia)), (PairState::Paired, PairState::Paired));
    assert!(a.0.is_trusted(&ib) && b.0.is_trusted(&ia));
    a.0.shutdown();
    b.0.shutdown();
}

/// The "yes" arrives while the request is being taken back: both sides end up the same.
#[test]
fn taken_back_while_the_answer_arrives() {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    ask(&a, &b, "pair request");
    a.0.pause.lock().unwrap().after_look = Duration::from_millis(250);
    assert!(b.0.accept_pair(&ia));
    std::thread::sleep(Duration::from_millis(100));
    a.0.cancel_pair(&ib);
    // What is still on its way may take a moment; then it stays the same on both sides.
    let same = || a.0.pair_state(&ib) == b.0.pair_state(&ia) && a.0.is_trusted(&ib) == b.0.is_trusted(&ia);
    std::thread::sleep(Duration::from_millis(500));
    for _ in 0..50 {
        if same() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(same(), "a: {:?}, b: {:?}", a.0.pair_state(&ib), b.0.pair_state(&ia));
    a.0.shutdown();
    b.0.shutdown();
}

#[test]
fn a_request_with_a_clock_far_off_is_refused() {
    let (a, b) = linked();
    let (ia, ib) = (a.0.device_id().to_string(), b.0.device_id().to_string());
    assert!(a.0.send_raw(&ib, &Packet::new(packet::PAIR, json!({"pair": true, "timestamp": now_secs() - 2 * PAIR_CLOCK_SKEW}))));
    none(&b.1, 500, "request with an old timestamp", |ev| matches!(ev, Event::PairRequest { .. }));
    assert_eq!(b.0.pair_state(&ia), PairState::NotPaired);
    a.0.shutdown();
    b.0.shutdown();
}

mod tempdir {
    /// A folder under the system's temporary folder, removed when dropped.
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new(name: &str) -> Self {
            let n = format!("linkctrl-test-{}-{}-{:x}", std::process::id(), name.replace(' ', "-"), rand::random::<u32>());
            let p = std::env::temp_dir().join(n);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
