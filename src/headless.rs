// SPDX-License-Identifier: GPL-3.0-only
//! Test instances only (LINKCTRL_TEST=1): the engine without a window, driven by lines on stdin,
//! for checking the protocol against KDE Connect, GSConnect or another LinkCtrl from a script.
//!
//!   linkctrl --headless          then, one per line:
//!     announce | announce IP | devices | pair ID | accept ID | reject ID | unpair ID
//!     ping ID [TEXT] | send ID TYPE JSON | share ID FILE… | quit
//!
//! Events are printed one per line (READY, CONNECTED, PAIR-REQUEST, PAIRED, PACKET, TRANSFER, …).
//! LINKCTRL_TEST_AUTO_ACCEPT=1 accepts pairing requests by itself.

use std::sync::Arc;

use serde_json::json;

use crate::data::devices;
use crate::net::{self, Event, Packet, Payload};

pub fn run(_args: &[String]) -> i32 {
    if !crate::test_mode() {
        eprintln!("--headless is for test instances (LINKCTRL_TEST=1)");
        return 2;
    }
    let p = crate::data::prefs::load();
    let cfg = crate::data::prefs::engine_config(&p);
    let crate::data::identity::Loaded::Ready(id, saved) = crate::data::identity::load(false) else {
        eprintln!("the keyring didn't answer, or the saved identity can't be used");
        return 1;
    };
    let (tx, rx) = async_channel::unbounded();
    let _guard = crate::rt::rt().enter();
    let e = net::Engine::start(cfg, id, devices::trusted(), tx);
    println!("IDENTITY {} saved={saved}", e.device_id());
    crate::rt::rt().block_on(async move { main(e, rx).await })
}

async fn main(e: Arc<net::Engine>, rx: async_channel::Receiver<Event>) -> i32 {
    let auto = hook_os!("LINKCTRL_TEST_AUTO_ACCEPT").is_some();
    let e2 = e.clone();
    let h = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _g = h.enter();
        for l in std::io::stdin().lines().map_while(Result::ok) {
            command(&e2, l.trim());
        }
    });
    while let Ok(ev) = rx.recv().await {
        match ev {
            Event::Listening(r) => println!("READY {r:?}"),
            Event::Connected(i, s) => println!("CONNECTED {} {:?} {:?} {} in={} out={}", i.id, i.name, s, i.kind, i.incoming.join(","), i.outgoing.join(",")),
            Event::Disconnected(id) => println!("DISCONNECTED {id}"),
            Event::PairRequest { id, key } => {
                println!("PAIR-REQUEST {id} key={key}");
                if auto {
                    e.accept_pair(&id);
                }
            }
            Event::Paired(i) => {
                println!("PAIRED {} {:?} key-was={}", i.id, i.name, net::tls::fingerprint(&i.cert));
                let (ip, port) = (i.addr.ip().to_string(), i.tcp_port);
                devices::update(&i.id, |k| {
                    k.start_pairing();
                    k.name = i.name.clone();
                    k.kind = i.kind.clone();
                    k.cert = crate::data::keys::b64(&i.cert);
                    k.last_ip = ip;
                    k.tcp_port = port;
                    k.paired_at = net::now_secs();
                });
            }
            Event::PairFailed { id, reason } => println!("PAIR-FAILED {id} {reason:?}"),
            Event::Unpaired(id) => {
                println!("UNPAIRED {id}");
                devices::dropped(&id);
            }
            Event::Packet { id, packet, payload } => {
                let pl = match payload {
                    Some(Payload::Bytes(b)) => format!("bytes:{}", b.len()),
                    Some(Payload::File(f)) => format!("file:{}", f.display()),
                    None => "-".into(),
                };
                println!("PACKET {id} {} {} payload={pl}", packet.kind, serde_json::Value::Object(packet.body));
            }
            Event::Transfer(t) => {
                if t.state != net::TransferState::Running || t.done == 0 {
                    println!("TRANSFER {} {} {} {}/{} {:?} {}/{}", t.id, if t.incoming { "in" } else { "out" }, t.name, t.done, t.size, t.state, t.index, t.count);
                }
            }
            Event::CertificateMismatch(id) => println!("CERT-MISMATCH {id}"),
        }
    }
    0
}

fn command(e: &Arc<net::Engine>, l: &str) {
    let mut parts = l.splitn(3, ' ');
    let cmd = parts.next().unwrap_or("");
    let a = parts.next().unwrap_or("").to_string();
    let rest = parts.next().unwrap_or("").to_string();
    match cmd {
        "announce" if a.is_empty() => e.announce(),
        "announce" => {
            if let Ok(ip) = a.parse() {
                e.announce_to(ip)
            }
        }
        "devices" => {
            for (i, s) in e.devices() {
                println!("DEVICE {} {:?} {:?} {}", i.id, i.name, s, i.addr);
            }
        }
        "pair" => println!("PAIR-KEY {:?}", e.request_pair(&a)),
        "accept" => println!("ACCEPTED {}", e.accept_pair(&a)),
        "reject" => e.cancel_pair(&a),
        "unpair" => e.unpair(&a),
        "key" => println!("KEY {:?}", e.verification_key(&a)),
        "ping" => {
            let body = if rest.is_empty() { json!({}) } else { json!({"message": rest}) };
            println!("SENT {}", e.send(&a, Packet::new("kdeconnect.ping", body)));
        }
        "send" => {
            let (kind, body) = rest.split_once(' ').unwrap_or((rest.as_str(), "{}"));
            let body: serde_json::Value = serde_json::from_str(body).unwrap_or(json!({}));
            println!("SENT {}", e.send(&a, Packet::new(kind, body)));
        }
        "share" => {
            let files = rest.split(' ').filter(|s| !s.is_empty()).map(std::path::PathBuf::from).collect();
            println!("SHARING {}", e.share_files(&a, files, json!({})));
        }
        "quit" => std::process::exit(0),
        "" => {}
        _ => println!("UNKNOWN {l}"),
    }
}
