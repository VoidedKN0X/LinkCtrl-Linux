// SPDX-License-Identifier: GPL-3.0-only
//! The KDE Connect engine (protocol version 8), on Tokio:
//! - discovery: identity packets over UDP (port 1716) to the network's broadcast addresses and to
//!   addresses you added; a device that hears one opens a TCP connection to the announcer's port
//!   (1716–1764);
//! - links: the opener sends a short identity line, the connection turns into TLS (the opener is the
//!   TLS server), then both send their full identity inside TLS;
//! - pairing: kdeconnect.pair with a timestamp, the 8-character verification key on both screens,
//!   and the peer's certificate pinned once paired;
//! - payloads (files, icons, album art): the sender listens on a port from 1739–1764 and names it in
//!   the packet; the receiver connects with TLS and reads the bytes.
//!
//! Everything that isn't the network (what a ping or a clipboard packet does on the phone) happens
//! on the GTK side: the engine hands paired devices' packets over as [`Event::Packet`].

pub mod discovery;
pub mod iface;
pub mod link;
pub mod packet;
pub mod payload;
pub mod tls;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::sync::mpsc;

pub use packet::Packet;
use tls::Identity;

/// How long a pairing request waits for an answer (as KDE Connect: 30 s).
const PAIR_TIMEOUT: Duration = Duration::from_secs(30);
/// A pair request's timestamp may be this far off our clock (as KDE Connect: 30 min).
const PAIR_CLOCK_SKEW: i64 = 1800;

#[derive(Clone, Debug)]
pub struct Config {
    pub name: String,
    /// phone, tablet, desktop, laptop or tv.
    pub kind: String,
    pub bind: Ipv4Addr,
    /// The UDP port we listen on for announcements (1716).
    pub udp_port: u16,
    /// The UDP port others listen on (1716; test instances talk to each other on their own ports).
    pub peer_udp_port: u16,
    pub tcp_ports: (u16, u16),
    pub payload_ports: (u16, u16),
    /// Announce to the broadcast addresses of the phone's networks.
    pub broadcast: bool,
    /// Announce to these addresses too (devices you added by address, paired devices' last address).
    pub targets: Vec<Ipv4Addr>,
    pub incoming: Vec<String>,
    pub outgoing: Vec<String>,
    /// Where shared files go.
    pub download_dir: PathBuf,
    /// Test instances: accept announcements from 127.0.0.1 (real ones ignore loopback, as KDE Connect).
    pub allow_loopback: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub protocol: i64,
    pub incoming: Vec<String>,
    pub outgoing: Vec<String>,
    pub cert: Vec<u8>,
    pub addr: SocketAddr,
    /// The TCP port it listens on (from its announcement), for reconnecting by address.
    pub tcp_port: u16,
}

impl DeviceInfo {
    /// The device takes packets of this type (it lists it as incoming).
    pub fn accepts(&self, kind: &str) -> bool {
        self.incoming.iter().any(|c| c == kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairState {
    NotPaired,
    /// We asked; waiting for the other device.
    Requested,
    /// The other device asked; waiting for you.
    RequestedByPeer,
    Paired,
}

#[derive(Clone, Debug)]
pub enum Payload {
    Bytes(Vec<u8>),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferState {
    Running,
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Transfer {
    pub id: String,
    pub device: String,
    pub incoming: bool,
    pub name: String,
    #[cfg_attr(not(feature = "testhooks"), allow(dead_code))]
    pub size: i64,
    pub done: u64,
    pub state: TransferState,
    pub path: Option<PathBuf>,
    /// This file is number `index` (from 1) of `count` in the batch.
    pub index: u32,
    pub count: u32,
}

#[derive(Debug)]
pub enum Event {
    /// The TCP listener: the port, or why it couldn't listen.
    Listening(Result<u16, String>),
    /// A device connected (or its details changed).
    Connected(DeviceInfo, PairState),
    Disconnected(String),
    /// Someone wants to pair; show `key` and ask.
    PairRequest { id: String, key: String },
    Paired(DeviceInfo),
    /// Pairing didn't happen: declined, cancelled, timed out or clocks too far apart.
    PairFailed { id: String, reason: PairFailure },
    Unpaired(String),
    /// A packet from a paired device, with its payload when it came with one.
    Packet { id: String, packet: Packet, payload: Option<Payload> },
    Transfer(Transfer),
    /// A device showed a different certificate than the one pinned when pairing.
    CertificateMismatch(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PairFailure {
    Declined,
    Cancelled,
    TimedOut,
    ClockSkew,
    Unreachable,
}

pub(crate) struct Peer {
    pub info: DeviceInfo,
    pub tx: mpsc::UnboundedSender<Vec<u8>>,
    pub link: u64,
    pub opened_by_me: bool,
    pub since: Instant,
    pub pair: PairState,
    pub pair_ts: i64,
    pub pair_gen: u64,
}

/// This device's identity. Until the keyring has given the saved one, a stand-in that is never shown
/// to another device: the network part only starts with the real one ([Engine::go_on]).
pub struct Mine {
    known: OnceLock<Identity>,
    stand_in: Identity,
}

impl std::ops::Deref for Mine {
    type Target = Identity;
    fn deref(&self) -> &Identity {
        self.known.get().unwrap_or(&self.stand_in)
    }
}

pub struct Engine {
    pub identity: Mine,
    cfg: Mutex<Config>,
    tx: async_channel::Sender<Event>,
    pub(crate) peers: Mutex<HashMap<String, Peer>>,
    /// Paired devices' pinned certificates.
    trusted: Mutex<HashMap<String, Vec<u8>>>,
    tcp_port: Mutex<u16>,
    next: AtomicU64,
    pub(crate) udp: Mutex<Option<Arc<tokio::net::UdpSocket>>>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    /// Last connection attempt per device and per address (KDE Connect's 500 ms rate limit).
    recent: Mutex<HashMap<String, Instant>>,
    pub(crate) transfers_cancel: Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
    /// Tests: waits this long right after a packet went out, and right after a pairing packet's state was
    /// looked up, so that whatever can come in between does.
    #[cfg(test)]
    pub(crate) pause: Mutex<Pause>,
}

#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Pause {
    pub after_send: Duration,
    pub after_look: Duration,
}

type Peers = HashMap<String, Peer>;

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

/// The running engine (there is one per process).
pub fn engine() -> Option<Arc<Engine>> {
    ENGINE.get().cloned()
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Engine {
    /// Starts listening and announcing. `trusted`: paired devices and their certificates.
    pub fn start(cfg: Config, identity: Identity, trusted: HashMap<String, Vec<u8>>, tx: async_channel::Sender<Event>) -> Arc<Engine> {
        let e = Self::hold(cfg, identity.clone(), trusted, tx);
        e.go_on(identity);
        e
    }

    /// An engine that does nothing on the network until [Engine::go_on].
    pub fn hold(cfg: Config, stand_in: Identity, trusted: HashMap<String, Vec<u8>>, tx: async_channel::Sender<Event>) -> Arc<Engine> {
        let e = Arc::new(Engine {
            identity: Mine { known: OnceLock::new(), stand_in },
            cfg: Mutex::new(cfg),
            tx,
            peers: Mutex::new(HashMap::new()),
            trusted: Mutex::new(trusted),
            tcp_port: Mutex::new(0),
            next: AtomicU64::new(1),
            udp: Mutex::new(None),
            tasks: Mutex::new(vec![]),
            recent: Mutex::new(HashMap::new()),
            transfers_cancel: Mutex::new(HashMap::new()),
            #[cfg(test)]
            pause: Mutex::default(),
        });
        let _ = ENGINE.set(e.clone());
        e
    }

    /// This device's identity is there: starts listening and announcing.
    pub fn go_on(self: &Arc<Self>, identity: Identity) {
        if self.identity.known.set(identity).is_ok() {
            let e2 = self.clone();
            crate::rt::rt().spawn(async move { discovery::start(e2).await });
        }
    }

    /// Still waiting for this device's identity.
    pub fn held(&self) -> bool {
        self.identity.known.get().is_none()
    }

    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }

    /// New name, capabilities or announce targets. Connected devices get the new identity when
    /// they next connect; announcing again tells everyone now.
    pub fn set_config(&self, c: Config) {
        *self.cfg.lock().unwrap() = c;
    }

    pub fn tcp_port(&self) -> u16 {
        *self.tcp_port.lock().unwrap()
    }

    pub(crate) fn set_tcp_port(&self, p: u16) {
        *self.tcp_port.lock().unwrap() = p;
    }

    pub(crate) fn add_task(&self, t: tokio::task::JoinHandle<()>) {
        self.tasks.lock().unwrap().push(t);
    }

    pub(crate) fn emit(&self, ev: Event) {
        let _ = self.tx.try_send(ev);
    }

    pub(crate) fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    pub fn device_id(&self) -> &str {
        &self.identity.device_id
    }

    pub fn is_trusted(&self, id: &str) -> bool {
        self.trusted.lock().unwrap().contains_key(id)
    }

    pub(crate) fn trusted_cert(&self, id: &str) -> Option<Vec<u8>> {
        self.trusted.lock().unwrap().get(id).cloned()
    }

    /// True when a connection to `key` (a device ID or address) was tried in the last 500 ms.
    pub(crate) fn rate_limited(&self, key: &str) -> bool {
        let mut r = self.recent.lock().unwrap();
        let now = Instant::now();
        r.retain(|_, t| now.duration_since(*t) < Duration::from_millis(500));
        if r.contains_key(key) || r.len() > 1024 {
            return true;
        }
        r.insert(key.to_string(), now);
        false
    }

    /// Our identity packet (inside TLS, and on the wire for older devices).
    pub(crate) fn identity_packet(&self) -> Packet {
        let c = self.config();
        Packet::new(
            packet::IDENTITY,
            json!({
                "deviceId": self.identity.device_id,
                "deviceName": c.name,
                "deviceType": c.kind,
                "protocolVersion": packet::PROTOCOL_VERSION,
                "incomingCapabilities": c.incoming,
                "outgoingCapabilities": c.outgoing,
                "tcpPort": self.tcp_port(),
            }),
        )
    }

    /// The announcement: who we are and where to connect.
    pub(crate) fn discovery_packet(&self) -> Packet {
        let c = self.config();
        Packet::new(
            packet::IDENTITY,
            json!({
                "deviceId": self.identity.device_id,
                "deviceName": c.name,
                "deviceType": c.kind,
                "protocolVersion": packet::PROTOCOL_VERSION,
                "tcpPort": self.tcp_port(),
            }),
        )
    }

    /// What the opener of a connection sends before TLS: our ID, and which device we mean to reach.
    pub(crate) fn connection_packet(&self, target: &str) -> Packet {
        let c = self.config();
        Packet::new(
            packet::IDENTITY,
            json!({
                "deviceId": self.identity.device_id,
                "deviceName": c.name,
                "deviceType": c.kind,
                "protocolVersion": packet::PROTOCOL_VERSION,
                "tcpPort": self.tcp_port(),
                "targetDeviceId": target,
                "targetProtocolVersion": packet::PROTOCOL_VERSION,
            }),
        )
    }

    // ---------------------------------------------------------------- links

    /// A link finished its handshake. Returns false when it should be closed (an older link wins).
    pub(crate) fn register(&self, info: DeviceInfo, tx: mpsc::UnboundedSender<Vec<u8>>, link: u64, opened_by_me: bool) -> bool {
        let state = {
            let mut peers = self.peers.lock().unwrap();
            let paired = self.is_trusted(&info.id);
            let state = if paired { PairState::Paired } else { PairState::NotPaired };
            if let Some(old) = peers.get(&info.id) {
                // Two links at once (both sides heard each other): both ends keep the one opened by
                // the device with the smaller ID, so they agree. Otherwise the newer link wins.
                if old.since.elapsed() < Duration::from_secs(3) && !old.tx.is_closed() {
                    let me_smaller = self.identity.device_id.as_str() < info.id.as_str();
                    let keep_old = old.opened_by_me == me_smaller;
                    if keep_old {
                        return false;
                    }
                }
            }
            let (pair, pair_ts, pair_gen) = peers.get(&info.id).map(|o| (o.pair, o.pair_ts, o.pair_gen)).unwrap_or((state, 0, 0));
            let pair = if paired { PairState::Paired } else if pair == PairState::Paired { PairState::NotPaired } else { pair };
            peers.insert(info.id.clone(), Peer { info: info.clone(), tx, link, opened_by_me, since: Instant::now(), pair, pair_ts, pair_gen });
            state
        };
        self.emit(Event::Connected(info, state));
        true
    }

    pub(crate) fn unregister(&self, id: &str, link: u64) {
        let gone = {
            let mut peers = self.peers.lock().unwrap();
            if peers.get(id).is_some_and(|p| p.link == link) {
                peers.remove(id);
                true
            } else {
                false
            }
        };
        if gone {
            self.emit(Event::Disconnected(id.to_string()));
        }
    }

    pub fn connected(&self, id: &str) -> bool {
        self.peers.lock().unwrap().get(id).is_some_and(|p| !p.tx.is_closed())
    }

    pub fn info(&self, id: &str) -> Option<DeviceInfo> {
        self.peers.lock().unwrap().get(id).map(|p| p.info.clone())
    }

    pub fn pair_state(&self, id: &str) -> PairState {
        if let Some(p) = self.peers.lock().unwrap().get(id) {
            return p.pair;
        }
        if self.is_trusted(id) { PairState::Paired } else { PairState::NotPaired }
    }

    /// Everyone connected now: (details, pairing state).
    #[cfg(feature = "testhooks")]
    pub fn devices(&self) -> Vec<(DeviceInfo, PairState)> {
        self.peers.lock().unwrap().values().map(|p| (p.info.clone(), p.pair)).collect()
    }

    /// Sends a packet over the device's link. False when it isn't connected.
    pub fn send_raw(&self, id: &str, p: &Packet) -> bool {
        self.send_in(&self.peers.lock().unwrap(), id, p)
    }

    /// The same with the devices' lock held (it only puts the packet in the link's queue).
    fn send_in(&self, peers: &Peers, id: &str, p: &Packet) -> bool {
        let sent = peers.get(id).is_some_and(|peer| peer.tx.send(p.to_line()).is_ok());
        #[cfg(test)]
        self.pause(|p| p.after_send);
        sent
    }

    /// Sends a packet to a paired device (only paired devices get anything but pairing packets).
    pub fn send(&self, id: &str, p: Packet) -> bool {
        if !self.is_trusted(id) {
            return false;
        }
        self.send_raw(id, &p)
    }

    /// Announces this device again (after a network change, or when you pull to refresh).
    pub fn announce(self: &Arc<Self>) {
        let e = self.clone();
        crate::rt::rt().spawn(async move { discovery::announce(&e, None).await });
    }

    /// Announces this device to one address (a device you added by address).
    pub fn announce_to(self: &Arc<Self>, ip: Ipv4Addr) {
        let e = self.clone();
        crate::rt::rt().spawn(async move { discovery::announce(&e, Some(ip)).await });
    }

    /// Connects to a device we heard of another way (mDNS): its address, TCP port and ID.
    pub fn discovered(self: &Arc<Self>, ip: IpAddr, port: u16, id: String, protocol: i64) {
        let e = self.clone();
        crate::rt::rt().spawn(async move { link::connect_out(e, ip, port, id, protocol).await });
    }

    pub fn shutdown(&self) {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
        self.peers.lock().unwrap().clear();
    }

    // ---------------------------------------------------------------- pairing

    #[cfg(test)]
    fn pause(&self, which: impl Fn(&Pause) -> Duration) {
        let d = which(&self.pause.lock().unwrap());
        // (block_in_place: the runtime's other tasks go on elsewhere meanwhile.)
        tokio::task::block_in_place(|| std::thread::sleep(d));
    }

    pub fn verification_key(&self, id: &str) -> Option<String> {
        self.key_in(&self.peers.lock().unwrap(), id)
    }

    // Every step below changes our own state, sends the packet and tells the app (its queue) with the
    // devices' lock held, as one step: the other device can react the moment the packet arrives, and must
    // then find the new state here. (Lock order: peers, then trusted.)

    fn set_pair(peers: &mut Peers, id: &str, state: PairState, ts: Option<i64>) -> Option<u64> {
        let p = peers.get_mut(id)?;
        p.pair = state;
        if let Some(t) = ts {
            p.pair_ts = t;
        }
        p.pair_gen += 1;
        Some(p.pair_gen)
    }

    /// [Engine::pair_state] with the lock held.
    fn state_in(&self, peers: &Peers, id: &str) -> PairState {
        match peers.get(id) {
            Some(p) => p.pair,
            None if self.is_trusted(id) => PairState::Paired,
            None => PairState::NotPaired,
        }
    }

    fn key_in(&self, peers: &Peers, id: &str) -> Option<String> {
        let p = peers.get(id)?;
        if !matches!(p.pair, PairState::Requested | PairState::RequestedByPeer) {
            return None;
        }
        Some(tls::verification_key(&self.identity.cert_der, &p.info.cert, p.pair_ts))
    }

    fn pair_timer(self: &Arc<Self>, id: &str, generation: u64) {
        let (e, id) = (self.clone(), id.to_string());
        crate::rt::rt().spawn(async move {
            tokio::time::sleep(PAIR_TIMEOUT).await;
            e.pair_timed_out(&id, generation);
        });
    }

    /// Nobody answered the request `generation` in time (when it's still the one that waits).
    pub(crate) fn pair_timed_out(&self, id: &str, generation: u64) {
        let mut peers = self.peers.lock().unwrap();
        if peers.get(id).is_some_and(|p| p.pair_gen == generation && matches!(p.pair, PairState::Requested | PairState::RequestedByPeer)) {
            Self::set_pair(&mut peers, id, PairState::NotPaired, None);
            self.send_in(&peers, id, &Packet::new(packet::PAIR, json!({"pair": false})));
            self.emit(Event::PairFailed { id: id.to_string(), reason: PairFailure::TimedOut });
        }
    }

    /// Asks the device to pair. Its answer comes as [`Event::Paired`] or [`Event::PairFailed`].
    pub fn request_pair(self: &Arc<Self>, id: &str) -> Option<String> {
        let mut peers = self.peers.lock().unwrap();
        match self.state_in(&peers, id) {
            PairState::Paired => return None,
            PairState::RequestedByPeer => {
                self.accept_in(&mut peers, id);
                return None;
            }
            _ => {}
        }
        let ts = now_secs();
        let g = Self::set_pair(&mut peers, id, PairState::Requested, Some(ts));
        let Some(g) = g.filter(|_| self.send_in(&peers, id, &Packet::new(packet::PAIR, json!({"pair": true, "timestamp": ts})))) else {
            Self::set_pair(&mut peers, id, PairState::NotPaired, None);
            self.emit(Event::PairFailed { id: id.to_string(), reason: PairFailure::Unreachable });
            return None;
        };
        self.pair_timer(id, g);
        self.key_in(&peers, id)
    }

    pub fn accept_pair(&self, id: &str) -> bool {
        let mut peers = self.peers.lock().unwrap();
        self.state_in(&peers, id) == PairState::RequestedByPeer && self.accept_in(&mut peers, id)
    }

    fn accept_in(&self, peers: &mut Peers, id: &str) -> bool {
        if !self.send_in(peers, id, &Packet::new(packet::PAIR, json!({"pair": true}))) {
            Self::set_pair(peers, id, PairState::NotPaired, None);
            self.emit(Event::PairFailed { id: id.to_string(), reason: PairFailure::Unreachable });
            return false;
        }
        self.paired(peers, id);
        true
    }

    /// Declines a request, or stops waiting for an answer to ours.
    pub fn cancel_pair(&self, id: &str) {
        let mut peers = self.peers.lock().unwrap();
        if matches!(self.state_in(&peers, id), PairState::Requested | PairState::RequestedByPeer) {
            Self::set_pair(&mut peers, id, PairState::NotPaired, None);
            self.send_in(&peers, id, &Packet::new(packet::PAIR, json!({"pair": false})));
        }
    }

    /// Forgets the device (and tells it, when it's connected).
    pub fn unpair(&self, id: &str) {
        let mut peers = self.peers.lock().unwrap();
        self.trusted.lock().unwrap().remove(id);
        Self::set_pair(&mut peers, id, PairState::NotPaired, None);
        self.send_in(&peers, id, &Packet::new(packet::PAIR, json!({"pair": false})));
        self.emit(Event::Unpaired(id.to_string()));
    }

    fn paired(&self, peers: &mut Peers, id: &str) {
        Self::set_pair(peers, id, PairState::Paired, None);
        let Some(info) = peers.get(id).map(|p| p.info.clone()) else { return };
        self.trusted.lock().unwrap().insert(id.to_string(), info.cert.clone());
        self.emit(Event::Paired(info));
    }

    fn pair_packet(self: &Arc<Self>, id: &str, p: &Packet) {
        let mut peers = self.peers.lock().unwrap();
        let state = self.state_in(&peers, id);
        #[cfg(test)]
        self.pause(|p| p.after_look);
        if p.bool("pair") {
            match state {
                PairState::Requested => self.paired(&mut peers, id),
                PairState::RequestedByPeer => {}
                PairState::Paired | PairState::NotPaired => {
                    // Accepts carry no timestamp; a request while paired means the other side forgot us.
                    if state == PairState::Paired {
                        if !p.has("timestamp") {
                            return;
                        }
                        self.trusted.lock().unwrap().remove(id);
                        self.emit(Event::Unpaired(id.to_string()));
                    }
                    let Some(ts) = p.int("timestamp") else { return };
                    if (ts - now_secs()).abs() > PAIR_CLOCK_SKEW {
                        Self::set_pair(&mut peers, id, PairState::NotPaired, None);
                        self.emit(Event::PairFailed { id: id.to_string(), reason: PairFailure::ClockSkew });
                        return;
                    }
                    if let Some(g) = Self::set_pair(&mut peers, id, PairState::RequestedByPeer, Some(ts)) {
                        self.pair_timer(id, g);
                        let key = self.key_in(&peers, id).unwrap_or_default();
                        self.emit(Event::PairRequest { id: id.to_string(), key });
                    }
                }
            }
        } else {
            let event = match state {
                PairState::NotPaired => return,
                PairState::Requested => Event::PairFailed { id: id.to_string(), reason: PairFailure::Declined },
                PairState::RequestedByPeer => Event::PairFailed { id: id.to_string(), reason: PairFailure::Cancelled },
                PairState::Paired => {
                    self.trusted.lock().unwrap().remove(id);
                    Event::Unpaired(id.to_string())
                }
            };
            Self::set_pair(&mut peers, id, PairState::NotPaired, None);
            self.emit(event);
        }
    }

    /// A packet arrived on a link.
    pub(crate) fn incoming(self: &Arc<Self>, id: &str, p: Packet) {
        if p.kind == packet::PAIR {
            self.pair_packet(id, &p);
            return;
        }
        if p.kind == packet::IDENTITY {
            return;
        }
        {
            // With the lock: a pairing step that is under way (accepting) is finished first.
            let peers = self.peers.lock().unwrap();
            if !self.is_trusted(id) {
                // As KDE Connect: tell a device that thinks it's paired with us that it isn't.
                self.send_in(&peers, id, &Packet::new(packet::PAIR, json!({"pair": false})));
                return;
            }
        }
        if p.payload_port.is_some() {
            payload::receive(self.clone(), id.to_string(), p);
        } else {
            self.emit(Event::Packet { id: id.to_string(), packet: p, payload: None });
        }
    }

    // ---------------------------------------------------------------- sending payloads

    /// Sends files one after another, each in a share packet (`extra` is added to every packet,
    /// e.g. {"open": true}). Progress comes as [`Event::Transfer`]; returns the batch's ID.
    pub fn share_files(self: &Arc<Self>, id: &str, files: Vec<PathBuf>, extra: serde_json::Value) -> String {
        let batch = format!("out-{}", self.next_id());
        let e = self.clone();
        let (id, b) = (id.to_string(), batch.clone());
        crate::rt::rt().spawn(async move { payload::share(e, id, b, files, extra).await });
        batch
    }

    /// Sends a packet with bytes as its payload (an icon, album art).
    pub fn send_with_bytes(self: &Arc<Self>, id: &str, p: Packet, bytes: Vec<u8>) {
        if !self.is_trusted(id) {
            return;
        }
        let e = self.clone();
        let id = id.to_string();
        crate::rt::rt().spawn(async move {
            let _ = payload::send_one(&e, &id, p, payload::Source::Bytes(Arc::new(bytes)), None).await;
        });
    }

    /// Stops a running transfer (sending or receiving).
    pub fn cancel_transfer(&self, transfer: &str) {
        if let Some(tx) = self.transfers_cancel.lock().unwrap().get(transfer) {
            let _ = tx.send(true);
        }
    }
}

#[cfg(test)]
mod tests;
