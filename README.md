# LinkCtrl for Linux phones

LinkCtrl connects your Linux phone (postmarketOS / Phosh, aarch64 Alpine) with your computer and other
devices. It is a native Rust + GTK4/libadwaita implementation of the **KDE Connect protocol (version 8)**,
so it pairs with KDE Connect on Linux, Windows and macOS, GSConnect (GNOME), Valent and the KDE Connect
apps on Android and iOS. It replaces the Android KDE Connect app in the VKNXWorks "Ctrl" series, in the
Ctrl Tonal look (seed colour rose #FB7185).

LinkCtrl is not made by or affiliated with KDE.

## Features

**Connection and pairing**
- Finds devices by UDP broadcast on port 1716 and by mDNS (`_kdeconnect._udp` through Avahi, as KDE
  Connect 24.08+), and announces itself the same ways; devices can also be added by IP address.
- TCP links on 1716–1764 with TLS 1.2/1.3: a self-signed certificate (P-256, CN = device ID) made on first
  start, its private key encrypted with a key kept in the keyring.
- Pairing both ways (request, accept, reject, cancel, unpair) with the 8-character verification key both
  screens show, a 30-second timeout and the clock check; the other device's certificate is pinned once
  paired (a different certificate later is refused and reported).
- Encryption info: both SHA-256 certificate fingerprints on the device screen.

**Plugins** (each can be turned off for all devices in Settings, or per device on its screen)
- **Battery**: this phone's charge and charging state (UPower) to paired devices, theirs on the device
  screen, a notification when theirs runs low.
- **Ping**: both ways, with an optional message.
- **Clipboard**: both ways, including the newest-wins exchange on connecting. In the background through
  wl-clipboard (Phosh's data-control protocol).
- **Notifications**: this phone's notifications go to paired devices from the apps you allow (allow-list;
  every app starts off), with or without their text; dismissing on either side dismisses on the other.
  Paired devices' notifications show on the phone with their icon, action buttons and a reply field when
  the other side offers one.
- **Share**: send files (several at once, with progress and cancel), text and links; receive files (saved
  in Downloads/LinkCtrl, or a folder you choose; opened when the sender asks), text (to the clipboard) and
  links (a notification with Open, or opened right away). "Share to LinkCtrl" in other apps' share and
  "Open with" menus, and `linkctrl --share FILE…`.
- **Find my phone**: paired devices ring the phone (feedbackd's incoming-call feedback, also in silent
  mode) until you tap "Found it"; ring the other device from here.
- **Run commands**: run the commands set up on the computer; set up commands on the phone for the
  computer to run.
- **Remote input**: the phone as touchpad (move, tap, two-finger tap for right click, three for middle,
  two-finger scroll, hold to drag) and keyboard (typed text, special keys, Ctrl/Alt/Shift/Super).
- **Presenter**: next/previous slide, start/stop the slideshow, zoom, and the laser pointer.
- **Media control**: the computer's players (album art, title, artist, play/pause, previous/next, seek,
  volume, player choice) on the Remote tab; and this phone's MPRIS players for the computer to control,
  with live updates and album art.
- **System volume**: the computer's audio outputs (volume, mute, which one is used); and this phone's
  outputs (PipeWire, through pactl) for the computer.
- **Messages (SMS)**: the conversations Phosh's Chatty keeps (read only) for KDE Connect SMS on the
  computer, new messages pushed as they arrive; messages written on the computer are sent through
  ModemManager. Without Chatty, messages arriving at the modem are passed on.
- **Calls**: ringing, talking and missed calls (ModemManager) to paired devices with the contact's name;
  "mute" on the computer silences the ringer until the call ends.
- **Contacts**: the address book (GNOME Contacts / evolution-data-server, read only) for names in the
  computer's messages and call notifications.
- **Mobile network**: signal strength and network type (ModemManager) for the computer's tray.
- **Browse files** (off by default): KDE Connect's "Browse this device" mounts the phone with sshfs and
  its own key. Android runs an SSH server inside the app for this; postmarketOS already runs OpenSSH
  with its built-in SFTP server, so when you turn this on LinkCtrl lets each paired computer's key into
  `~/.ssh/authorized_keys`, limited to SFTP (`restrict,command="internal-sftp"`, marked
  `linkctrl:<device ID>`), and takes it out again when you turn it off or unpair.

**The app**
- Devices, Remote and Settings on the floating tab bar; a screen per device; You (this phone's identity,
  certificate fingerprint, received files, About).
- Background mode (`--background`, started at login when on): stays connected with the window closed.
  It wakes only for network events: no polling timers (the clipboard, volume and notification watchers
  wait on their sockets).
- App lock with a PIN (PBKDF2) and fingerprint (fprintd); theme System/Light/Dark/Black, "Colour from
  wallpaper" (on by default), Reduce transparency; settings backup and restore (JSON).
- English, Dutch, French and German.
- `.desktop` actions: Send files, Touchpad, Presenter, Media remote (`linkctrl --page NAME`).

## Install

On the phone (postmarketOS edge, Phosh):

```
sudo apk add gtk4.0 libadwaita gnome-keyring wl-clipboard sqlite-libs
tar xzf LinkCtrl-Linux-1.0.0-aarch64-alpine.tar.gz
cd LinkCtrl-Linux-1.0.0-aarch64-alpine
sh install.sh
sudo sh install.sh --open-ports
```

postmarketOS' firewall drops everything it wasn't told to let in, and it has no rule for KDE Connect.
`sudo sh install.sh --open-ports` (once) writes `/etc/nftables.d/60_linkctrl.nft`, which lets UDP and TCP
1714–1764 in, and reloads nftables; `--close-ports` removes it. LinkCtrl never changes the firewall by
itself; the Devices tab tells you when the rule is missing.

Everything else LinkCtrl uses is already on a postmarketOS Phosh phone: GTK 4, libadwaita,
gnome-keyring, feedbackd, fprintd, ModemManager, Chatty, evolution-data-server, Avahi, PipeWire
(`pactl` from pulseaudio-utils), wl-clipboard and sqlite-libs.

## Build

Cross-compiled on a PC for aarch64 musl (never on the phone):

```
scripts/make-sysroot.sh          # once: the Alpine aarch64 sysroot
scripts/build-phone.sh --release
scripts/make-release.sh          # the tarball in target/release-pkg/
PHONE=user@phone scripts/install-phone.sh
```

`cargo build` and `cargo test` on the PC for checks. Translations: `python3 -I scripts/i18n.py table .
<kdeconnect-android>/src/main/res` (KDE Connect's own translations where the English matches, then
`data/i18n/manual-*.json`). The icon: `python3 -I scripts/make-icon.py data/icons/com.vknxworks.LinkCtrl.png`.

## Testing

`LINKCTRL_TEST=1` starts a separate instance: app ID `com.vknxworks.LinkCtrl.Test`, its own settings
(`~/.config/linkctrl-test`), keyring items, ports (`LINKCTRL_TEST_UDP_PORT`, `_PEER_UDP_PORT`,
`_TCP_PORT`, `_PAYLOAD_PORT`), name (`_NAME`) and download folder (`_DOWNLOADS`), bound to 127.0.0.1 and
announcing only to `LINKCTRL_TEST_TARGETS` (unless `LINKCTRL_TEST_NETNS=1` says it runs in a private
network namespace). It never reads the real messages or contacts (only `LINKCTRL_TEST_CHATTY_DB` /
`_CONTACTS_DB`), never uses mDNS and rings with a short tick. `linkctrl --headless` runs the engine
alone, driven from stdin; `LINKCTRL_TEST_FIFO` drives the running app from a script.
`LINKCTRL_TAB=devices|remote|settings` and `LINKCTRL_PAGE=device:ID|touchpad:ID|presenter:ID|…` open
screens directly. `scripts/interop-test.sh` runs the official KDE Connect daemon in a private network
namespace and checks every plugin against it.

## Licence

GPL-3.0-only.

## Not possible on Phosh

- **Replying to the phone's notifications from the computer, and their action buttons**: Linux
  notifications have no reply field, and only the app that posted a notification can act on its
  buttons, so the computer gets the notification and can dismiss it, but not answer it. Notification
  icons aren't sent either.
- **Telling when you dismiss a computer's notification on the phone**: GTK apps aren't told when a
  notification they posted is swiped away, so it stays on the computer until it goes away there.
- **MMS**: picture messages are kept by Chatty and sent through mmsd; LinkCtrl passes on text messages
  only and can't send attachments.
- **The phone's own input from the computer** (KDE Connect's "remote input" the other way round, and
  "remote keyboard"): Phosh has no way for an app to inject touches or keys into other apps.
- **Muting the ringer** works by switching feedbackd to silent for the rest of the call; apps that play
  ringtones themselves aren't affected.
