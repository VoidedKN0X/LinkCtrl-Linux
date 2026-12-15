#!/bin/sh
# Builds the phone release tarball: LinkCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (linkctrl, icon, desktop entry, LICENSE, install.sh). "Share to LinkCtrl" is written by the app when turned on.
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release
R=target/release-pkg/LinkCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/linkctrl "$R/"
cp data/com.vknxworks.LinkCtrl.desktop data/com.vknxworks.LinkCtrl.metainfo.xml data/icons/com.vknxworks.LinkCtrl.png LICENSE "$R/"
cp scripts/install.sh "$R/install.sh"
chmod +x "$R/install.sh" "$R/linkctrl"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
