// SPDX-License-Identifier: GPL-3.0-only
//! Test instances only (LINKCTRL_TEST=1 with LINKCTRL_TEST_FIFO=PATH): drive the running app from a
//! script, one command per line, as the screens would. Used by scripts/interop-test.sh against
//! KDE Connect in a private network namespace.
//!
//!   page TARGET | tab NAME | back | theme NAME | pair ID | accept ID | unpair ID | ping ID [TEXT] | send ID TYPE JSON
//!   share ID FILE | text ID TEXT | clip TEXT | mpris ID ACTION | mpris-volume ID N | mpris-pos ID MS
//!   run ID KEY | volume ID SINK N | mute ID SINK 0|1 | ring ID | found | quit

use adw::prelude::*;

use crate::plugins;
use crate::ui::window::Window;

pub fn start() {
    if !crate::test_mode() {
        return;
    }
    let Some(path) = std::env::var_os("LINKCTRL_TEST_FIFO") else { return };
    let (tx, rx) = async_channel::unbounded::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead;
        loop {
            let Ok(f) = std::fs::File::open(&path) else { return };
            for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                let _ = tx.send_blocking(l);
            }
        }
    });
    crate::rt::spawn_local(async move {
        while let Ok(l) = rx.recv().await {
            if let Some(w) = Window::current() {
                eprintln!("LINKCTRL-TEST cmd {l}");
                run(&w, l.trim());
            }
        }
    });
}

fn run(w: &Window, l: &str) {
    let mut p = l.splitn(3, ' ');
    let cmd = p.next().unwrap_or("");
    let a = p.next().unwrap_or("").to_string();
    let rest = p.next().unwrap_or("").to_string();
    match cmd {
        "page" => crate::ui::open_target(w, &a),
        "tab" => {
            w.nav().pop_to_tag("home");
            crate::ui::home::select_tab(&a);
            gtk::prelude::GtkWindowExt::set_focus(w.widget(), None::<&gtk::Widget>);
        }
        "back" => w.pop(),
        "theme" => crate::theme::apply(&a),
        "pair" => w.request_pair(&a),
        "accept" => w.accept_pair(&a),
        "unpair" => w.unpair(&a),
        "ping" => {
            plugins::send_ping(w, &a, Some(&rest));
        }
        "send" => {
            let (kind, body) = rest.split_once(' ').unwrap_or((rest.as_str(), "{}"));
            let body = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
            eprintln!("LINKCTRL-TEST sent {}", w.send(&a, crate::net::Packet::new(kind, body)));
        }
        "share" => w.share_files(&a, vec![rest.into()]),
        "text" => {
            plugins::share::send_text(w, &a, &rest);
        }
        "clip" => plugins::clipboard::test_local_change(&format!("{a} {rest}").trim().to_string()),
        "mpris" => plugins::mpris::action(w, &a, &rest),
        "mpris-volume" => plugins::mpris::set_volume(w, &a, rest.parse().unwrap_or(50)),
        "mpris-pos" => plugins::mpris::set_position(w, &a, rest.parse().unwrap_or(0)),
        "run" => {
            let c = w.i().commands.borrow().get(&a).and_then(|l| l.iter().find(|c| c.key == rest).cloned());
            match c {
                Some(c) => plugins::runcommand::run_remote(w, &a, &c),
                None => eprintln!("LINKCTRL-TEST no command {rest}"),
            }
        }
        "volume" | "mute" => {
            let (sink, v) = rest.rsplit_once(' ').unwrap_or((rest.as_str(), "0"));
            if cmd == "volume" {
                plugins::volume::set_volume(w, &a, sink, v.parse().unwrap_or(0));
            } else {
                plugins::volume::set_muted(w, &a, sink, v == "1");
            }
        }
        "ring" => plugins::findmyphone::ring_remote(w, &a),
        "found" => plugins::findmyphone::stop(),
        "state" => {
            for d in w.device_list() {
                eprintln!("LINKCTRL-TEST device {} {:?} paired={} connected={} battery={:?}", d.id, d.name, d.paired, d.connected, d.battery);
            }
            for (id, m) in w.i().media.borrow().iter() {
                eprintln!("LINKCTRL-TEST media {id} players={:?} current={:?} {:?}", m.players, m.current, m.player().map(|p| (&p.title, &p.artist, p.playing, p.pos, p.length, p.volume, p.art.as_ref().map(|a| a.len()))));
            }
            for (id, c) in w.i().commands.borrow().iter() {
                eprintln!("LINKCTRL-TEST commands {id} {:?}", c.iter().map(|c| (&c.key, &c.name)).collect::<Vec<_>>());
            }
            for (id, s) in w.i().sinks.borrow().iter() {
                eprintln!("LINKCTRL-TEST sinks {id} {:?}", s);
            }
        }
        "quit" => {
            w.withdraw_all();
            w.app().quit();
        }
        _ => eprintln!("LINKCTRL-TEST unknown {l}"),
    }
}
