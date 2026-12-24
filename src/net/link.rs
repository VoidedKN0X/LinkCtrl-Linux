// SPDX-License-Identifier: GPL-3.0-only
//! Opening and accepting links: the identity line, TLS (roles reversed: the opener is the TLS
//! server), the identity exchange inside TLS, the checks, then reading packets until it closes.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_rustls::TlsStream;

use super::packet::{self, Packet, valid_device_id};
use super::{DeviceInfo, Engine, Event, tls};

const MAX_IDENTITY: u64 = 8192;
const MAX_PACKET: u64 = 32 * 1024 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(10);

/// TCP keepalive as KDE Connect sets it: first probe after 30 s, every 10 s, 3 tries; give up on
/// unacknowledged data after 60 s.
pub fn keepalive(s: &TcpStream) {
    let sock = socket2::SockRef::from(s);
    let ka = socket2::TcpKeepalive::new().with_time(Duration::from_secs(30)).with_interval(Duration::from_secs(10)).with_retries(3);
    let _ = sock.set_tcp_keepalive(&ka);
    let _ = sock.set_nodelay(true);
    let _ = sock.set_tcp_user_timeout(Some(Duration::from_secs(60)));
}

/// Reads one line of at most `max` bytes (without the newline). None at the end or when too long.
async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(r: &mut R, max: u64, buf: &mut Vec<u8>) -> Option<()> {
    buf.clear();
    let n = r.take(max).read_until(b'\n', buf).await.ok()?;
    if n == 0 || buf.last() != Some(&b'\n') {
        return None;
    }
    buf.pop();
    Some(())
}

fn peer_cert(s: &TlsStream<TcpStream>) -> Option<Vec<u8>> {
    let certs = match s {
        TlsStream::Client(c) => c.get_ref().1.peer_certificates(),
        TlsStream::Server(c) => c.get_ref().1.peer_certificates(),
    };
    certs.and_then(|c| c.first()).map(|c| c.to_vec())
}

/// We heard of a device (UDP or mDNS): connect to it, unless we're already linked.
pub async fn connect_out(e: Arc<Engine>, ip: IpAddr, port: u16, id: String, protocol: i64) {
    if e.held() || protocol < packet::PROTOCOL_VERSION || !valid_device_id(&id) || id == e.device_id() {
        return;
    }
    if e.connected(&id) || e.rate_limited(&id) {
        return;
    }
    let addr = SocketAddr::new(ip, port);
    let Ok(Ok(tcp)) = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr)).await else {
        // Couldn't reach it: ask it to connect to us instead (as KDE Connect does).
        if let IpAddr::V4(v4) = ip {
            super::discovery::announce(&e, Some(v4)).await;
        }
        return;
    };
    keepalive(&tcp);
    let r = tokio::time::timeout(HANDSHAKE, async {
        let mut tcp = tcp;
        tcp.write_all(&e.connection_packet(&id).to_line()).await.ok()?;
        let cfg = tls::server_config(&e.identity).ok()?;
        let s = tokio_rustls::TlsAcceptor::from(cfg).accept(tcp).await.ok()?;
        Some(TlsStream::Server(s))
    })
    .await;
    if let Ok(Some(s)) = r {
        finish(e, s, addr, id, port, true).await;
    }
}

/// Someone connected to our TCP port: read its identity line, then TLS as the client.
pub async fn accept(e: Arc<Engine>, tcp: TcpStream, addr: SocketAddr) {
    keepalive(&tcp);
    let r = tokio::time::timeout(HANDSHAKE, async {
        let mut br = BufReader::new(tcp);
        let mut line = vec![];
        read_line(&mut br, MAX_IDENTITY, &mut line).await?;
        let p = Packet::parse(&line)?;
        if p.kind != packet::IDENTITY {
            return None;
        }
        let id = p.string("deviceId");
        if !valid_device_id(&id) || id == e.device_id() {
            return None;
        }
        if let Some(t) = p.str("targetDeviceId").filter(|t| !t.is_empty()) {
            if t != e.device_id() {
                return None;
            }
        }
        if p.int("protocolVersion").unwrap_or(0) < packet::PROTOCOL_VERSION {
            return None;
        }
        let port = p.int("tcpPort").and_then(|n| u16::try_from(n).ok()).unwrap_or(1716);
        // Nothing may follow the identity line before TLS starts.
        if !br.buffer().is_empty() {
            return None;
        }
        let tcp = br.into_inner();
        let cfg = tls::client_config(&e.identity).ok()?;
        let s = tokio_rustls::TlsConnector::from(cfg).connect(tls::server_name(&id), tcp).await.ok()?;
        Some((TlsStream::Client(s), id, port))
    })
    .await;
    if let Ok(Some((s, id, port))) = r {
        finish(e, s, addr, id, port, false).await;
    }
}

/// Both sides send their identity inside TLS; then the checks, and the link runs.
async fn finish(e: Arc<Engine>, s: TlsStream<TcpStream>, addr: SocketAddr, id: String, port: u16, opened_by_me: bool) {
    let Some(cert) = peer_cert(&s) else { return };
    // The certificate must be the claimed device's (KDE Connect puts the ID in its common name).
    if tls::common_name(&cert).as_deref() != Some(id.as_str()) {
        return;
    }
    if let Some(pinned) = e.trusted_cert(&id) {
        if pinned != cert {
            e.emit(Event::CertificateMismatch(id));
            return;
        }
    }
    let (rd, mut wr) = tokio::io::split(s);
    let mut br = BufReader::new(rd);
    let ident = tokio::time::timeout(HANDSHAKE, async {
        wr.write_all(&e.identity_packet().to_line()).await.ok()?;
        wr.flush().await.ok()?;
        let mut line = vec![];
        read_line(&mut br, MAX_IDENTITY, &mut line).await?;
        Packet::parse(&line)
    })
    .await;
    let Ok(Some(p)) = ident else { return };
    if p.kind != packet::IDENTITY || p.string("deviceId") != id || p.int("protocolVersion").unwrap_or(0) < packet::PROTOCOL_VERSION {
        return;
    }
    let name = packet::filter_name(&p.string("deviceName"));
    if name.is_empty() {
        return;
    }
    let info = DeviceInfo {
        id: id.clone(),
        name,
        kind: p.str("deviceType").unwrap_or("unknown").to_string(),
        protocol: p.int("protocolVersion").unwrap_or(8),
        incoming: p.strings("incomingCapabilities"),
        outgoing: p.strings("outgoingCapabilities"),
        cert,
        addr,
        tcp_port: p.int("tcpPort").and_then(|n| u16::try_from(n).ok()).unwrap_or(port),
    };
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let link = e.next_id();
    if !e.register(info, tx, link, opened_by_me) {
        return;
    }
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if wr.write_all(&b).await.is_err() || wr.flush().await.is_err() {
                break;
            }
        }
        let _ = wr.shutdown().await;
    });
    let mut line = vec![];
    while read_line(&mut br, MAX_PACKET, &mut line).await.is_some() {
        if crate::test_mode() {
            eprintln!("LINKCTRL-TEST <- {}", String::from_utf8_lossy(&line).chars().take(400).collect::<String>());
        }
        if let Some(p) = Packet::parse(&line) {
            e.incoming(&id, p);
        }
    }
    writer.abort();
    e.unregister(&id, link);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines as they come off a socket: several in one read, one split over reads, a last one cut off.
    #[test]
    fn framing() {
        crate::rt::rt().block_on(async {
            let data: &[u8] = b"{\"type\":\"a\"}\n{\"type\":\"b\",\"body\":{\"t\":\"x\\ny\"}}\n\n{\"type\":\"cut";
            // A reader that hands out 5 bytes at a time.
            let mut br = tokio::io::BufReader::with_capacity(5, data);
            let mut line = vec![];
            assert!(read_line(&mut br, 1024, &mut line).await.is_some());
            assert_eq!(Packet::parse(&line).unwrap().kind, "a");
            assert!(read_line(&mut br, 1024, &mut line).await.is_some());
            let p = Packet::parse(&line).unwrap();
            assert_eq!((p.kind.as_str(), p.str("t")), ("b", Some("x\ny")));
            // An empty line is a line, but no packet.
            assert!(read_line(&mut br, 1024, &mut line).await.is_some());
            assert!(line.is_empty() && Packet::parse(&line).is_none());
            // The end of the stream in the middle of a line: nothing is handed on.
            assert!(read_line(&mut br, 1024, &mut line).await.is_none());

            // A line longer than the limit ends the link instead of filling the memory.
            let long = [b"{\"type\":\"".as_slice(), &[b'x'; 300], b"\"}\n"].concat();
            let mut br = tokio::io::BufReader::new(long.as_slice());
            assert!(read_line(&mut br, 64, &mut line).await.is_none());
            let mut br = tokio::io::BufReader::new(long.as_slice());
            assert!(read_line(&mut br, 1024, &mut line).await.is_some());
        });
    }
}
