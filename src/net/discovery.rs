// SPDX-License-Identifier: GPL-3.0-only
//! Being found and finding others: the UDP port (1716) for announcements, the TCP port (the first
//! free one from 1716 to 1764) for links, and announcing ourselves.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;

use super::packet::{self, Packet};
use super::{Engine, Event, iface, link};

fn udp_socket(bind: Ipv4Addr, port: u16) -> std::io::Result<tokio::net::UdpSocket> {
    let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddr::V4(SocketAddrV4::new(bind, port)).into())?;
    s.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(s.into())
}

pub async fn start(e: Arc<Engine>) {
    let c = e.config();
    // TCP first: the announcement names its port.
    let mut listener = None;
    for port in c.tcp_ports.0..=c.tcp_ports.1 {
        if let Ok(l) = tokio::net::TcpListener::bind(SocketAddr::V4(SocketAddrV4::new(c.bind, port))).await {
            listener = Some((l, port));
            break;
        }
    }
    let Some((listener, port)) = listener else {
        e.emit(Event::Listening(Err(format!("no free port from {} to {}", c.tcp_ports.0, c.tcp_ports.1))));
        return;
    };
    e.set_tcp_port(port);
    e.emit(Event::Listening(Ok(port)));
    {
        let e2 = e.clone();
        e.add_task(tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((tcp, addr)) => {
                        if e2.rate_limited(&addr.ip().to_string()) {
                            continue;
                        }
                        tokio::spawn(link::accept(e2.clone(), tcp, addr));
                    }
                    Err(_) => tokio::time::sleep(std::time::Duration::from_millis(200)).await,
                }
            }
        }));
    }
    match udp_socket(c.bind, c.udp_port) {
        Ok(sock) => {
            let sock = Arc::new(sock);
            *e.udp.lock().unwrap() = Some(sock.clone());
            let e2 = e.clone();
            e.add_task(tokio::spawn(async move { receive(e2, sock).await }));
        }
        Err(err) => eprintln!("linkctrl: can't listen on UDP {}: {err}", c.udp_port),
    }
    announce(&e, None).await;
}

async fn receive(e: Arc<Engine>, sock: Arc<tokio::net::UdpSocket>) {
    let mut buf = vec![0u8; 65536];
    loop {
        let Ok((n, src)) = sock.recv_from(&mut buf).await else {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            continue;
        };
        if src.ip().is_loopback() && !e.config().allow_loopback {
            continue;
        }
        let Some(p) = Packet::parse(&buf[..n]) else { continue };
        if p.kind != packet::IDENTITY {
            continue;
        }
        let id = p.string("deviceId");
        if id == e.device_id() || !packet::valid_device_id(&id) {
            continue;
        }
        let Some(port) = p.int("tcpPort").and_then(|n| u16::try_from(n).ok()) else { continue };
        let protocol = p.int("protocolVersion").unwrap_or(0);
        if e.rate_limited(&src.ip().to_string()) {
            continue;
        }
        tokio::spawn(link::connect_out(e.clone(), src.ip(), port, id, protocol));
    }
}

/// Sends our announcement to the networks' broadcast addresses and the extra addresses, or only
/// to `only`.
pub async fn announce(e: &Arc<Engine>, only: Option<Ipv4Addr>) {
    let c = e.config();
    let sock = e.udp.lock().unwrap().clone();
    let sock = match sock {
        Some(s) => s,
        None => match udp_socket(c.bind, 0) {
            Ok(s) => Arc::new(s),
            Err(_) => return,
        },
    };
    if e.tcp_port() == 0 {
        return;
    }
    let line = e.discovery_packet().to_line();
    let mut to: Vec<Ipv4Addr> = vec![];
    match only {
        Some(ip) => to.push(ip),
        None => {
            if c.broadcast {
                to.push(Ipv4Addr::BROADCAST);
                to.extend(iface::ipv4().iter().map(|i| i.broadcast()));
            }
            to.extend(c.targets.iter().copied());
        }
    }
    to.sort();
    to.dedup();
    for ip in to {
        let _ = sock.send_to(&line, SocketAddr::new(IpAddr::V4(ip), c.peer_udp_port)).await;
    }
}
