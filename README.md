# LinkCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/LinkCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/LinkCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/LinkCtrl-Linux?label=release)](https://github.com/VoidedKN0X/LinkCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

LinkCtrl connects your Linux phone (postmarketOS / Phosh, aarch64 Alpine) with your computer and other
devices. It is a native Rust + GTK4/libadwaita implementation of the **KDE Connect protocol (version 8)**,
so it pairs with KDE Connect on Linux, Windows and macOS, GSConnect (GNOME), Valent and the KDE Connect
apps on Android and iOS. It replaces the Android KDE Connect app in the VKNXWorks "Ctrl" series, in the
Ctrl Tonal look (seed colour rose #FB7185).

LinkCtrl is not made by or affiliated with KDE.

## Screenshots

<p>
  <img src="data/screenshots/1-devices.png" width="200" alt="This phone and its paired computers">
  <img src="data/screenshots/2-device.png" width="200" alt="Send files, text and the clipboard, control media and more">
  <img src="data/screenshots/3-remote.png" width="200" alt="Remote control for the computer">
</p>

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
- **A new pairing starts small**: text messages, contacts, remote input, run commands and the clipboard are
  off for a newly paired device until you turn them on, on its screen.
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
  "Open with" menus (once you turn it on in Settings), and `linkctrl --share FILE…`.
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
- **Short vibrations** when you switch tabs, flip a switch, press a remote button or type your PIN;
  a firmer one when you hold the touchpad to drag, change slides and enter a wrong PIN. They follow
  the phone's own feedback setting (feedbackd): on silent nothing vibrates. The app has no switch of
  its own for them.
- `.desktop` actions: Send files, Touchpad, Presenter, Media remote (`linkctrl --page NAME`).

## Install

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add linkctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

On the phone (postmarketOS edge, Phosh):

```
sudo apk add gtk4.0 libadwaita gnome-keyring wl-clipboard sqlite-libs
tar xzf LinkCtrl-Linux-<version>-aarch64-alpine.tar.gz
cd LinkCtrl-Linux-<version>-aarch64-alpine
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

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum LinkCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify LinkCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/LinkCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

LinkCtrl has no server of its own and no analytics. It only talks to:

- **devices on your own network** that speak KDE Connect; nothing but pairing goes to a device you
  haven't paired

Nothing on the internet is contacted: no account, no cloud, no relay server. The links on the You page
open in your browser, only when you tap them.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/LinkCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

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

## Building

See [DEVELOPMENT.md](DEVELOPMENT.md) for building from source.

## Support the project

LinkCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/LinkCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| **LinkCtrl** (this app) | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only.
