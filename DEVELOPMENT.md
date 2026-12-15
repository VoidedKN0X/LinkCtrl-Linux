# Developing LinkCtrl for Linux

Notes for building and testing LinkCtrl. For what the app does and how to install it, see
[README.md](README.md).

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

The hooks below exist only in builds with the `testhooks` cargo feature (off by default, never in a
release): `scripts/build-phone.sh --release --features testhooks`, `cargo test --features testhooks`.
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
`LINKCTRL_TEST_FRAMES=12` scrolls the visible list for 4 s after 12 s and prints the frame times
(`CTRL_BLUR=0` turns the blur behind the tab bar off, `CTRL_BLUR_RADIUS=<px>` changes its radius).

`CTRL_FONT_SCALE=1.25` scales every text as the phone's text size setting would (GtkSettings gtk-xft-dpi), for
checking layouts with large text.

`LINKCTRL_TEST_SOAK=<s>` steps through the screens every <s> seconds for long runs (memory, threads, file descriptors; `LINKCTRL_TEST_SOAK_ONLY=a,b` for some of them) and `CTRL_TEST_RELEASE=1` reports whether each closed screen was freed (shared `src/ui/soak.rs` and `src/ui/release.rs`). `LINKCTRL_TEST_FONT=1.25` (or `CTRL_FONT_SCALE=1.25`) makes the text as large as the phone's 1.25 text size and reports what sticks out of the window. `LINKCTRL_TEST_AUTOSTART=1` lets a test instance write its autostart entry (temporary HOME only) and `LINKCTRL_TEST_CLOSE=<s>` closes the window after <s> seconds, for checking "Run in the background" both ways. `LINKCTRL_TEST_SOAK_DEVICE=<id>` adds a paired device's screens to the soak.

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
