// SPDX-License-Identifier: GPL-3.0-only
//! The window, what the UI keeps (devices, transfers, what paired devices told us), and what
//! happens with the engine's events, with the window open or closed (background mode: notifications).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::devices;
use crate::i18n::{f, t};
use crate::net::{self, DeviceInfo, Engine, Event, PairFailure, PairState, Transfer, TransferState};
use crate::plugins;

/// What changed, for the screens that show it.
#[derive(Clone, Debug, PartialEq)]
pub enum Changed {
    Devices,
    Device(String),
    Media(String),
    Commands(String),
    Volume(String),
    Transfers,
    Listening,
    Prefs,
}

/// A device as the screens show it: paired ones from the saved list, others while connected.
#[derive(Clone, Debug)]
pub struct Dev {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub paired: bool,
    pub connected: bool,
    pub pair: PairState,
    pub key: Option<String>,
    /// (charge in %, charging)
    pub battery: Option<(i64, bool)>,
    pub addr: String,
    pub info: Option<DeviceInfo>,
}

impl Dev {
    pub fn icon(&self) -> &'static str {
        kind_icon(&self.kind)
    }
    /// The device is connected, paired and takes `kind` packets.
    pub fn can(&self, kind: &str) -> bool {
        self.connected && self.paired && self.info.as_ref().is_some_and(|i| i.accepts(kind))
    }
}

/// "Desktop", "Laptop", … in the phone's language.
pub fn kind_name(kind: &str) -> &'static str {
    use crate::i18n::t;
    match kind {
        "phone" | "smartphone" => t("Phone"),
        "tablet" => t("Tablet"),
        "laptop" => t("Laptop"),
        "tv" => t("TV"),
        _ => t("Desktop"),
    }
}

pub fn kind_icon(kind: &str) -> &'static str {
    match kind {
        "phone" | "smartphone" => "phone-symbolic",
        "tablet" => "tablet-symbolic",
        "laptop" => "computer-symbolic",
        "tv" => "video-display-symbolic",
        _ => "computer-symbolic",
    }
}

type Listener = dyn Fn(&Changed) -> bool;

#[derive(Clone)]
pub struct Window(Rc<Inner>);

pub struct Inner {
    pub app: adw::Application,
    pub win: adw::ApplicationWindow,
    pub nav: adw::NavigationView,
    pub toasts: adw::ToastOverlay,
    pub engine: Arc<Engine>,
    pub devices: RefCell<BTreeMap<String, Dev>>,
    pub transfers: RefCell<HashMap<String, Transfer>>,
    pub listening: RefCell<Option<Result<u16, String>>>,
    pub identity_saved: Cell<bool>,
    /// Weak: each screen keeps its own listener (release::tie), so a closed screen goes with it.
    listeners: RefCell<Vec<std::rc::Weak<Listener>>>,
    /// The device the Remote tab controls.
    pub selected: RefCell<Option<String>>,
    pub media: RefCell<HashMap<String, plugins::mpris::Remote>>,
    pub commands: RefCell<HashMap<String, Vec<plugins::runcommand::RemoteCommand>>>,
    pub sinks: RefCell<HashMap<String, Vec<plugins::volume::Sink>>>,
    /// Pairing requests that came while hidden or locked.
    pub pending_pair: RefCell<Vec<String>>,
    pub shown_pair: RefCell<Option<(String, adw::AlertDialog)>>,
    posted: RefCell<std::collections::HashSet<String>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application, engine: Arc<Engine>, identity_saved: bool) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("LinkCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::cover::install(&win, &toasts);
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::touchtext::install(&win);
        let mut map = BTreeMap::new();
        for k in devices::list() {
            map.insert(k.id.clone(), Dev { id: k.id.clone(), name: k.name.clone(), kind: k.kind.clone(), paired: true, connected: false, pair: PairState::Paired, key: None, battery: None, addr: k.last_ip.clone(), info: None });
        }
        let this = Self(Rc::new(Inner {
            app: app.clone(),
            win,
            nav,
            toasts,
            engine,
            devices: RefCell::new(map),
            transfers: RefCell::new(HashMap::new()),
            listening: RefCell::new(None),
            identity_saved: Cell::new(identity_saved),
            listeners: RefCell::new(vec![]),
            selected: RefCell::new(None),
            media: RefCell::new(HashMap::new()),
            commands: RefCell::new(HashMap::new()),
            sinks: RefCell::new(HashMap::new()),
            pending_pair: RefCell::new(vec![]),
            shown_pair: RefCell::new(None),
            posted: RefCell::new(std::collections::HashSet::new()),
        }));
        // In background mode, closing the window keeps LinkCtrl connected.
        this.0.win.connect_close_request(|w| {
            if crate::data::prefs::load().background {
                w.set_visible(false);
                crate::ui::lock::on_background();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        this.0.win.connect_is_active_notify(|w| {
            if w.is_active() {
                // Back in the app: a locked keyring may ask for its password again.
                crate::data::guard::ask_again();
                crate::ui::lock::on_foreground();
                if let Some(me) = Window::current() {
                    me.show_pending();
                }
            } else {
                crate::ui::lock::on_background();
            }
        });
        crate::ui::release::watch(&this.0.win, &this.0.nav);
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this.0.nav.replace(&[crate::ui::home::page(&this)]);
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn i(&self) -> &Inner {
        &self.0
    }
    pub fn engine(&self) -> Arc<Engine> {
        self.0.engine.clone()
    }
    pub fn app(&self) -> &adw::Application {
        &self.0.app
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    pub fn pop(&self) {
        self.0.nav.pop();
    }
    pub fn present(&self) {
        // Locked before it's on the screen again, not once it is.
        crate::ui::lock::before_showing();
        self.0.win.present();
    }
    pub fn visible(&self) -> bool {
        self.0.win.is_visible()
    }
    pub fn active(&self) -> bool {
        self.0.win.is_visible() && self.0.win.is_active()
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home") {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, text: &str) {
        // A long text wraps instead of being cut off at the edge of the message.
        let toast = adw::Toast::new("");
        // Fewer characters a line when the text is large, or the message is measured wider than the
        // screen, too low for its lines, and the first and last line are cut off.
        let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
        // (But as many as its longest word has, up to 19: a word stays whole where there is room.)
        let chars = text.split_whitespace().map(|w| w.chars().count() as i32).max().unwrap_or(0).min(19).max(chars);
        let label = gtk::Label::builder().label(text).wrap(text.chars().count() as i32 > chars).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
        toast.set_custom_title(Some(&label));
        toast.set_timeout(3);
        self.lift_toasts();
        self.0.toasts.add_toast(toast);
    }

    /// Posts a notification (test instances remember it, to withdraw everything they posted when they quit).
    pub fn notify(&self, id: Option<&str>, n: &gio::Notification) {
        if crate::test_mode() {
            if let Some(id) = id {
                self.0.posted.borrow_mut().insert(id.to_string());
            }
        }
        self.0.app.send_notification(id, n);
    }

    /// Test instances: withdraw every notification they posted.
    pub fn withdraw_all(&self) {
        for id in self.0.posted.take() {
            self.0.app.withdraw_notification(&id);
        }
    }

    /// Calls `f` on every change until it returns false (its widget is gone).
    /// `owner` (its screen) keeps `f`, the list only a weak reference, so `f` holding the screen's
    /// widgets doesn't keep a closed screen alive.
    pub fn subscribe(&self, owner: &impl IsA<gtk::Widget>, f: impl Fn(&Changed) -> bool + 'static) {
        let f: Rc<Listener> = Rc::new(f);
        self.0.listeners.borrow_mut().push(crate::ui::release::tie(owner, f));
    }

    pub fn changed(&self, c: Changed) {
        let list = self.0.listeners.take();
        let keep: Vec<_> = list.into_iter().filter(|w| w.upgrade().is_some_and(|f| f(&c))).collect();
        let mut l = self.0.listeners.borrow_mut();
        let added = std::mem::take(&mut *l);
        *l = keep;
        l.extend(added);
    }

    pub fn locked(&self) -> bool {
        crate::data::lock::enabled() && !crate::data::lock::is_open()
    }

    pub fn device(&self, id: &str) -> Option<Dev> {
        self.0.devices.borrow().get(id).cloned()
    }

    /// Paired devices first (connected before offline), then the others, each by name.
    pub fn device_list(&self) -> Vec<Dev> {
        let mut v: Vec<Dev> = self.0.devices.borrow().values().cloned().collect();
        v.sort_by(|a, b| (!a.paired, !a.connected, a.name.to_lowercase()).cmp(&(!b.paired, !b.connected, b.name.to_lowercase())));
        v
    }

    /// Paired devices that are connected now.
    pub fn reachable(&self) -> Vec<Dev> {
        self.device_list().into_iter().filter(|d| d.paired && d.connected).collect()
    }

    /// Sends a packet to a paired device, unless the plugin is turned off for it.
    pub fn send(&self, id: &str, p: net::Packet) -> bool {
        if !plugins::allowed(id, &p.kind) {
            return false;
        }
        self.engine().send(id, p)
    }

    /// Sends to every reachable paired device that takes it and hasn't turned the plugin off.
    pub fn send_all(&self, p: net::Packet) {
        for d in self.reachable() {
            if d.can(&p.kind) {
                self.send(&d.id, p.clone());
            }
        }
    }

    fn set_dev(&self, id: &str, f: impl FnOnce(&mut Dev)) {
        if let Some(d) = self.0.devices.borrow_mut().get_mut(id) {
            f(d);
        }
    }

    // ---------------------------------------------------------------- engine events

    pub fn handle(&self, ev: Event) {
        match ev {
            Event::Listening(r) => {
                self.0.listening.replace(Some(r));
                self.changed(Changed::Listening);
            }
            Event::Connected(info, state) => self.connected(info, state),
            Event::Disconnected(id) => {
                let paired = self.device(&id).is_some_and(|d| d.paired);
                if paired {
                    self.set_dev(&id, |d| {
                        d.connected = false;
                        d.key = None;
                    });
                } else {
                    self.0.devices.borrow_mut().remove(&id);
                }
                self.0.media.borrow_mut().remove(&id);
                self.0.app.withdraw_notification(&format!("pair-{id}"));
                plugins::disconnected(self, &id);
                self.changed(Changed::Devices);
                self.changed(Changed::Device(id.clone()));
                self.changed(Changed::Media(id));
            }
            Event::PairRequest { id, key } => self.pair_request(&id, &key),
            Event::Paired(info) => {
                let id = info.id.clone();
                let (ip, port, name) = (info.addr.ip().to_string(), info.tcp_port, info.name.clone());
                let mut new = false;
                devices::update(&id, |k| {
                    new = k.start_pairing();
                    k.name = info.name.clone();
                    k.kind = info.kind.clone();
                    k.cert = crate::data::keys::b64(&info.cert);
                    k.last_ip = ip;
                    k.tcp_port = port;
                    k.paired_at = net::now_secs();
                    k.last_seen = net::now_secs();
                });
                self.set_dev(&id, |d| {
                    d.paired = true;
                    d.pair = PairState::Paired;
                    d.key = None;
                });
                self.close_pair_dialog(&id);
                self.0.app.withdraw_notification(&format!("pair-{id}"));
                if new {
                    // Said once, at pairing: what is off for this device and where to switch it on.
                    let d = adw::AlertDialog::new(Some(&f("Paired with {name}", &[("name", &name)])), Some(t("Messages, contacts, remote input, running commands and the clipboard are off for this device. Switch on what you want on its page, under \"Plugins\".")));
                    d.add_responses(&[("ok", t("OK"))]);
                    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
                    d.set_default_response(Some("ok"));
                    d.present(Some(self.widget()));
                } else {
                    self.toast(&f("Paired with {name}", &[("name", &name)]));
                }
                self.refresh_config();
                plugins::connected(self, &id);
                self.changed(Changed::Devices);
                self.changed(Changed::Device(id));
            }
            Event::PairFailed { id, reason } => {
                let name = self.device(&id).map(|d| d.name).unwrap_or_default();
                self.set_dev(&id, |d| {
                    d.pair = PairState::NotPaired;
                    d.key = None;
                });
                self.close_pair_dialog(&id);
                self.0.pending_pair.borrow_mut().retain(|x| *x != id);
                self.0.app.withdraw_notification(&format!("pair-{id}"));
                let text = match reason {
                    PairFailure::Declined => f("{name} declined pairing", &[("name", &name)]),
                    PairFailure::Cancelled => f("{name} cancelled pairing", &[("name", &name)]),
                    PairFailure::TimedOut => t("Pairing timed out").to_string(),
                    PairFailure::ClockSkew => t("The clocks of the two devices are too far apart. Check the date and time on both.").to_string(),
                    PairFailure::Unreachable => f("{name} isn't reachable", &[("name", &name)]),
                };
                self.toast(&text);
                self.changed(Changed::Device(id));
                self.changed(Changed::Devices);
            }
            Event::Unpaired(id) => {
                if !devices::dropped(&id) {
                    self.toast(t("A device ended the pairing, but this couldn't be saved. Is this phone's storage full?"));
                }
                plugins::sftp::revoke(self, Some(&id));
                let connected = self.engine().connected(&id);
                if connected {
                    self.set_dev(&id, |d| {
                        d.paired = false;
                        d.pair = PairState::NotPaired;
                    });
                } else {
                    self.0.devices.borrow_mut().remove(&id);
                }
                self.refresh_config();
                plugins::disconnected(self, &id);
                self.changed(Changed::Devices);
                self.changed(Changed::Device(id));
            }
            Event::Packet { id, packet, payload } => plugins::handle(self, &id, packet, payload),
            Event::Transfer(tr) => self.transfer(tr),
            Event::CertificateMismatch(id) => {
                let name = self.device(&id).map(|d| d.name).unwrap_or_else(|| id.clone());
                let n = gio::Notification::new(&f("{name} showed a different certificate", &[("name", &name)]));
                n.set_body(Some(t("LinkCtrl didn't connect. If the other device was reinstalled, unpair it here and pair again; otherwise someone may be pretending to be it.")));
                n.set_default_action("app.activate");
                self.notify(Some(&format!("cert-{id}")), &n);
            }
        }
    }

    /// The engine's settings follow the saved ones (name, capabilities, paired devices' addresses).
    pub fn refresh_config(&self) {
        let p = crate::data::prefs::load();
        self.engine().set_config(crate::data::prefs::engine_config(&p));
    }

    fn connected(&self, info: DeviceInfo, state: PairState) {
        let id = info.id.clone();
        let paired = state == PairState::Paired;
        {
            let mut m = self.0.devices.borrow_mut();
            let d = m.entry(id.clone()).or_insert_with(|| Dev { id: id.clone(), name: info.name.clone(), kind: info.kind.clone(), paired, connected: true, pair: state, key: None, battery: None, addr: String::new(), info: None });
            d.name = info.name.clone();
            d.kind = info.kind.clone();
            d.connected = true;
            d.paired = paired;
            d.pair = self.0.engine.pair_state(&id);
            d.addr = info.addr.ip().to_string();
            d.info = Some(info.clone());
        }
        if paired {
            let (ip, port) = (info.addr.ip().to_string(), info.tcp_port);
            devices::update(&id, |k| {
                k.name = info.name.clone();
                k.kind = info.kind.clone();
                k.last_ip = ip;
                k.tcp_port = port;
                k.last_seen = net::now_secs();
            });
            plugins::connected(self, &id);
        }
        self.changed(Changed::Devices);
        self.changed(Changed::Device(id));
    }

    // ---------------------------------------------------------------- pairing

    fn pair_request(&self, id: &str, key: &str) {
        self.set_dev(id, |d| {
            d.pair = PairState::RequestedByPeer;
            d.key = Some(key.to_string());
        });
        self.changed(Changed::Device(id.to_string()));
        self.changed(Changed::Devices);
        let name = self.device(id).map(|d| d.name).unwrap_or_default();
        if self.visible() && !self.locked() {
            crate::ui::device::pair_dialog(self, id);
        } else {
            self.0.pending_pair.borrow_mut().push(id.to_string());
        }
        if !self.active() {
            let n = gio::Notification::new(&f("{name} wants to pair", &[("name", &name)]));
            n.set_body(Some(&f("Check that both screens show {key}", &[("key", &key)])));
            n.set_priority(gio::NotificationPriority::High);
            n.set_default_action_and_target_value("app.show-pair", Some(&id.to_variant()));
            n.add_button_with_target_value(t("Reject"), "app.pair-reject", Some(&id.to_variant()));
            n.add_button_with_target_value(t("Open"), "app.show-pair", Some(&id.to_variant()));
            self.notify(Some(&format!("pair-{id}")), &n);
        }
    }

    pub fn close_pair_dialog(&self, id: &str) {
        let shown = self.0.shown_pair.borrow().clone();
        if let Some((sid, d)) = shown {
            if sid == id {
                self.0.shown_pair.replace(None);
                d.close();
            }
        }
    }

    /// Pair requests that came while hidden or locked, shown once the window is back and unlocked.
    pub fn show_pending(&self) {
        if self.locked() {
            return;
        }
        let list = self.0.pending_pair.take();
        for id in list {
            if self.engine().pair_state(&id) == PairState::RequestedByPeer {
                crate::ui::device::pair_dialog(self, &id);
            }
        }
    }

    pub fn accept_pair(&self, id: &str) {
        self.0.app.withdraw_notification(&format!("pair-{id}"));
        self.0.pending_pair.borrow_mut().retain(|x| x != id);
        self.engine().accept_pair(id);
    }

    pub fn reject_pair(&self, id: &str) {
        self.0.app.withdraw_notification(&format!("pair-{id}"));
        self.0.pending_pair.borrow_mut().retain(|x| x != id);
        self.engine().cancel_pair(id);
        self.set_dev(id, |d| {
            d.pair = PairState::NotPaired;
            d.key = None;
        });
        self.changed(Changed::Device(id.to_string()));
    }

    pub fn request_pair(&self, id: &str) {
        let key = self.engine().request_pair(id);
        self.set_dev(id, |d| {
            d.pair = PairState::Requested;
            d.key = key;
        });
        self.changed(Changed::Device(id.to_string()));
        self.changed(Changed::Devices);
    }

    /// Here first: only when that's on disk the other device is told. False: still paired.
    pub fn unpair(&self, id: &str) -> bool {
        if !devices::remove(id) {
            self.toast(t("Still paired: this couldn't be saved. Is this phone's storage full?"));
            return false;
        }
        self.engine().unpair(id);
        true
    }

    // ---------------------------------------------------------------- transfers

    fn transfer(&self, tr: Transfer) {
        let key = format!("{}#{}", tr.id, tr.index);
        let ended = tr.state != TransferState::Running;
        self.0.transfers.borrow_mut().insert(key, tr.clone());
        self.changed(Changed::Transfers);
        let name = self.device(&tr.device).map(|d| d.name).unwrap_or_default();
        let nid = format!("transfer-{}", tr.id);
        if !ended {
            // A notification while files arrive in the background, like Android's progress notification.
            if tr.incoming && tr.done == 0 && !self.active() {
                let n = gio::Notification::new(&f("Receiving from {name}", &[("name", &name)]));
                n.set_body(Some(&if tr.count > 1 { format!("{} ({}/{})", tr.name, tr.index, tr.count) } else { tr.name.clone() }));
                n.add_button_with_target_value(t("Cancel"), "app.cancel-transfer", Some(&tr.id.to_variant()));
                self.notify(Some(&nid), &n);
            }
            return;
        }
        match (&tr.state, tr.incoming) {
            (TransferState::Done, true) => {
                if tr.index < tr.count {
                    return;
                }
                let n = gio::Notification::new(&if tr.count > 1 { f("Received {n} files from {name}", &[("n", &tr.count), ("name", &name)]) } else { f("Received a file from {name}", &[("name", &name)]) });
                n.set_body(Some(&tr.name));
                if let Some(p) = &tr.path {
                    let uri = gio::File::for_path(p).uri();
                    n.set_default_action_and_target_value("app.open-uri", Some(&uri.to_variant()));
                    if let Some(dir) = p.parent() {
                        n.add_button_with_target_value(t("Open folder"), "app.open-uri", Some(&gio::File::for_path(dir).uri().to_variant()));
                    }
                }
                self.notify(Some(&nid), &n);
            }
            (TransferState::Done, false) => {
                if tr.index == tr.count && !self.active() {
                    let n = gio::Notification::new(&f("Sent to {name}", &[("name", &name)]));
                    n.set_body(Some(&tr.name));
                    self.notify(Some(&nid), &n);
                } else if tr.index == tr.count {
                    self.toast(&f("Sent to {name}", &[("name", &name)]));
                }
            }
            // You stopped it yourself: nothing failed.
            (TransferState::Failed(err), _) if err == t("Cancelled") => self.0.app.withdraw_notification(&nid),
            (TransferState::Failed(err), incoming) => {
                let title = if incoming { f("Receiving from {name} failed", &[("name", &name)]) } else { f("Sending to {name} failed", &[("name", &name)]) };
                if self.active() {
                    self.toast(&format!("{title}: {err}"));
                    self.0.app.withdraw_notification(&nid);
                } else {
                    let n = gio::Notification::new(&title);
                    n.set_body(Some(&format!("{} · {err}", tr.name)));
                    self.notify(Some(&nid), &n);
                }
            }
            _ => {}
        }
    }

    /// Sends files to a device and says so.
    pub fn share_files(&self, id: &str, files: Vec<std::path::PathBuf>) {
        if files.is_empty() {
            return;
        }
        let n = files.len();
        self.engine().share_files(id, files, serde_json::json!({}));
        let name = self.device(id).map(|d| d.name).unwrap_or_default();
        self.toast(&if n == 1 { f("Sending a file to {name}", &[("name", &name)]) } else { f("Sending {n} files to {name}", &[("n", &n), ("name", &name)]) });
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    let dir = crate::data::prefs::dir();
    crate::ui::unreadable::tell(win, &[
        (dir.join("settings.json"), t("Settings: some are back to what they were at the start, and reading text messages and contacts and running commands are off. Check them.")),
        (dir.join("devices.json"), t("Paired devices: one may be missing (pair it again), and some may do less than before. Look on each device's page.")),
        (crate::data::lock::lost_file(), t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}
