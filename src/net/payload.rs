// SPDX-License-Identifier: GPL-3.0-only
//! Payloads: files, notification icons, album art. The sender listens on a port from 1739–1764 and
//! puts it in the packet's payloadTransferInfo; the receiver connects, both check each other's
//! (pinned) certificate in a normal TLS handshake, and the bytes follow.

use std::net::{SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::packet::Packet;
use super::{Engine, Event, Payload, Transfer, TransferState, tls};

/// Payloads kept in memory (icons, album art, clipboard images) may be at most this big.
const MAX_IN_MEMORY: i64 = 16 * 1024 * 1024;
const SHARE: &str = "kdeconnect.share.request";

pub enum Source {
    File(PathBuf),
    Bytes(Arc<Vec<u8>>),
}

/// A free name in `dir` for `name`: "photo.jpg", then "photo (1).jpg", …
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if c == '/' || c == '\0' { '_' } else { c }).collect();
    let clean = clean.trim_start_matches('.').trim();
    let clean = if clean.is_empty() { "file".to_string() } else { clean.to_string() };
    let p = dir.join(&clean);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match clean.rfind('.') {
        Some(i) if i > 0 => (clean[..i].to_string(), clean[i..].to_string()),
        _ => (clean.clone(), String::new()),
    };
    for n in 1.. {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}

/// Why a transfer failed, in plain words. (The series' words say "the server": here it's a device.)
fn reason(err: &anyhow::Error) -> String {
    let why = crate::plain::cause(&format!("{err:#}"));
    if why == crate::i18n::t("The server didn't answer") {
        crate::i18n::t("The other device didn't answer").into()
    } else if why == crate::i18n::t("The server refused the connection") {
        crate::i18n::t("The other device refused the connection").into()
    } else {
        why
    }
}

async fn connect_tls(e: &Engine, device: &str, addr: SocketAddr) -> anyhow::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(addr)).await??;
    super::link::keepalive(&tcp);
    let cfg = tls::client_config(&e.identity)?;
    let s = tokio::time::timeout(Duration::from_secs(10), tokio_rustls::TlsConnector::from(cfg).connect(tls::server_name(device), tcp)).await??;
    let cert = s.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.to_vec());
    if cert.is_none() || cert != e.trusted_cert(device) {
        anyhow::bail!("{}", crate::i18n::t("The other device's certificate isn't the one it was paired with"));
    }
    Ok(s)
}

/// A packet with a payload arrived from a paired device: fetch the payload, then hand both over.
pub fn receive(e: Arc<Engine>, device: String, p: Packet) {
    crate::rt::rt().spawn(async move {
        let Some(info) = e.info(&device) else { return };
        let Some(port) = p.payload_port else { return };
        let size = p.payload_size.unwrap_or(-1);
        let addr = SocketAddr::new(info.addr.ip(), port);
        if p.kind == SHARE {
            download_file(&e, &device, addr, p, size).await;
            return;
        }
        if size > MAX_IN_MEMORY {
            e.emit(Event::Packet { id: device, packet: p, payload: None });
            return;
        }
        let bytes = async {
            let mut s = connect_tls(&e, &device, addr).await.ok()?;
            let mut buf = Vec::with_capacity(size.max(0) as usize);
            let limit = if size >= 0 { size as u64 } else { MAX_IN_MEMORY as u64 };
            tokio::time::timeout(Duration::from_secs(60), (&mut s).take(limit).read_to_end(&mut buf)).await.ok()?.ok()?;
            if size >= 0 && buf.len() as i64 != size {
                return None;
            }
            Some(buf)
        }
        .await;
        e.emit(Event::Packet { id: device, packet: p, payload: bytes.map(Payload::Bytes) });
    });
}

async fn download_file(e: &Arc<Engine>, device: &str, addr: SocketAddr, p: Packet, size: i64) {
    let dir = e.config().download_dir;
    let name = p.str("filename").unwrap_or("file").rsplit('/').next().unwrap_or("file").to_string();
    let id = format!("in-{}", e.next_id());
    let count = p.int("numberOfFiles").unwrap_or(1).max(1) as u32;
    let mut t = Transfer { id: id.clone(), device: device.to_string(), incoming: true, name: name.clone(), size, done: 0, state: TransferState::Running, path: None, index: 1, count };
    e.emit(Event::Transfer(t.clone()));
    let (cancel_tx, mut cancel) = tokio::sync::watch::channel(false);
    e.transfers_cancel.lock().unwrap().insert(id.clone(), cancel_tx);
    let result: anyhow::Result<PathBuf> = async {
        tokio::fs::create_dir_all(&dir).await?;
        let path = unique_path(&dir, &name);
        let part = path.with_file_name(format!(".{}.part", path.file_name().and_then(|n| n.to_str()).unwrap_or("file")));
        let mut s = connect_tls(e, device, addr).await?;
        let mut f = tokio::fs::File::create(&part).await?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut last = Instant::now();
        let r: anyhow::Result<()> = async {
            loop {
                let n = tokio::select! {
                    r = tokio::time::timeout(Duration::from_secs(60), s.read(&mut buf)) => r??,
                    _ = cancel.changed() => anyhow::bail!("{}", crate::i18n::t("Cancelled")),
                };
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).await?;
                t.done += n as u64;
                if last.elapsed() > Duration::from_millis(250) {
                    last = Instant::now();
                    e.emit(Event::Transfer(t.clone()));
                }
                if size >= 0 && t.done >= size as u64 {
                    break;
                }
            }
            f.flush().await?;
            if size >= 0 && t.done != size as u64 {
                anyhow::bail!("{}", crate::i18n::t("The connection was interrupted"));
            }
            Ok(())
        }
        .await;
        if let Err(err) = r {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(err);
        }
        // Keep the sender's modification time when it gave one.
        tokio::fs::rename(&part, &path).await?;
        if let Some(ms) = p.int("lastModified") {
            if let Ok(file) = std::fs::File::options().write(true).open(&path) {
                let _ = file.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(ms.max(0) as u64));
            }
        }
        Ok(path)
    }
    .await;
    e.transfers_cancel.lock().unwrap().remove(&id);
    match result {
        Ok(path) => {
            t.state = TransferState::Done;
            t.path = Some(path.clone());
            e.emit(Event::Transfer(t));
            e.emit(Event::Packet { id: device.to_string(), packet: p, payload: Some(Payload::File(path)) });
        }
        Err(err) => {
            t.state = TransferState::Failed(reason(&err));
            e.emit(Event::Transfer(t));
        }
    }
}

/// Listens on a free payload port, sends `p` naming it, and serves the payload to the device once.
pub async fn send_one(e: &Arc<Engine>, device: &str, mut p: Packet, src: Source, mut progress: Option<&mut Transfer>) -> anyhow::Result<()> {
    let c = e.config();
    let size: u64 = match &src {
        Source::File(f) => tokio::fs::metadata(f).await?.len(),
        Source::Bytes(b) => b.len() as u64,
    };
    let mut listener = None;
    for port in c.payload_ports.0..=c.payload_ports.1 {
        if let Ok(l) = TcpListener::bind(SocketAddr::V4(SocketAddrV4::new(c.bind, port))).await {
            listener = Some((l, port));
            break;
        }
    }
    let (listener, port) = listener.ok_or_else(|| anyhow::anyhow!("{}", crate::i18n::t("No free port for the transfer")))?;
    p.payload_size = Some(size as i64);
    p.payload_port = Some(port);
    if !e.send(device, p) {
        anyhow::bail!("{}", crate::i18n::t("The device isn't connected"));
    }
    let (tcp, _) = tokio::time::timeout(Duration::from_secs(30), listener.accept()).await.map_err(|_| anyhow::anyhow!("{}", crate::i18n::t("The other device didn't fetch the file")))??;
    drop(listener);
    super::link::keepalive(&tcp);
    let cfg = tls::server_config(&e.identity)?;
    let mut s = tokio::time::timeout(Duration::from_secs(10), tokio_rustls::TlsAcceptor::from(cfg).accept(tcp)).await??;
    let cert = s.get_ref().1.peer_certificates().and_then(|c| c.first()).map(|c| c.to_vec());
    if cert.is_none() || cert != e.trusted_cert(device) {
        anyhow::bail!("{}", crate::i18n::t("The other device's certificate isn't the one it was paired with"));
    }
    let cancel = progress.as_ref().and_then(|t| e.transfers_cancel.lock().unwrap().get(&t.id).map(|x| x.subscribe()));
    match src {
        Source::Bytes(b) => s.write_all(&b).await?,
        Source::File(path) => {
            let mut f = tokio::fs::File::open(&path).await?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut last = Instant::now();
            loop {
                if cancel.as_ref().is_some_and(|c| *c.borrow()) {
                    anyhow::bail!("{}", crate::i18n::t("Cancelled"));
                }
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                tokio::time::timeout(Duration::from_secs(60), s.write_all(&buf[..n])).await??;
                if let Some(t) = progress.as_deref_mut() {
                    t.done += n as u64;
                    if last.elapsed() > Duration::from_millis(250) {
                        last = Instant::now();
                        e.emit(Event::Transfer(t.clone()));
                    }
                }
            }
        }
    }
    s.flush().await?;
    let _ = s.shutdown().await;
    Ok(())
}

/// Sends files one by one as share packets.
pub async fn share(e: Arc<Engine>, device: String, batch: String, files: Vec<PathBuf>, extra: serde_json::Value) {
    let total: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    let count = files.len() as u32;
    let (cancel_tx, _) = tokio::sync::watch::channel(false);
    e.transfers_cancel.lock().unwrap().insert(batch.clone(), cancel_tx);
    for (i, f) in files.iter().enumerate() {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
        let meta = std::fs::metadata(f).ok();
        let ms = |t: Option<std::time::SystemTime>| t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
        let mut body = json!({
            "filename": name,
            "numberOfFiles": count,
            "totalPayloadSize": total,
        });
        if let Some(m) = ms(meta.as_ref().and_then(|m| m.modified().ok())) {
            body["lastModified"] = json!(m);
        }
        if let Some(m) = ms(meta.as_ref().and_then(|m| m.created().ok())) {
            body["creationTime"] = json!(m);
        }
        if let (Some(o), Some(x)) = (body.as_object_mut(), extra.as_object()) {
            for (k, v) in x {
                o.insert(k.clone(), v.clone());
            }
        }
        let mut t = Transfer { id: batch.clone(), device: device.clone(), incoming: false, name, size: meta.map(|m| m.len() as i64).unwrap_or(0), done: 0, state: TransferState::Running, path: Some(f.clone()), index: i as u32 + 1, count };
        e.emit(Event::Transfer(t.clone()));
        let p = Packet::new(SHARE, body);
        match send_one(&e, &device, p, Source::File(f.clone()), Some(&mut t)).await {
            Ok(()) => {
                t.state = TransferState::Done;
                e.emit(Event::Transfer(t));
            }
            Err(err) => {
                t.state = TransferState::Failed(reason(&err));
                e.emit(Event::Transfer(t));
                break;
            }
        }
    }
    e.transfers_cancel.lock().unwrap().remove(&batch);
}

#[cfg(test)]
mod name_tests {
    use super::unique_path;

    /// File names from another device can't leave the download folder or hide as dot files.
    #[test]
    fn hostile_names_stay_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("linkctrl-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["../../.bashrc", "/etc/passwd", "..", ".", "", "a\0b", "....hidden", " ", "日本語 🙂.txt", "x/../../y"] {
            let p = unique_path(&dir, n);
            assert_eq!(p.parent(), Some(dir.as_path()), "{n:?} -> {p:?}");
            assert!(!p.file_name().unwrap().to_string_lossy().starts_with('.'), "{n:?} -> {p:?}");
        }
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (1).txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
