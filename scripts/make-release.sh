#!/bin/sh
# Builds the phone release tarball: LinkCtrl-Linux-<version>-aarch64-alpine.tar.gz
# (linkctrl, icon, desktop entries, install.sh).
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sh scripts/build-phone.sh --release
R=target/release-pkg/LinkCtrl-Linux-$V-aarch64-alpine
rm -rf "$R"; mkdir -p "$R"
cp target/aarch64-unknown-linux-musl/release/linkctrl "$R/"
cp data/com.vknxworks.LinkCtrl.desktop data/icons/com.vknxworks.LinkCtrl.png LICENSE "$R/"
python3 -I - "$R/com.vknxworks.LinkCtrl.Share.desktop" <<'PY'
import re, sys
src = open("src/data/integration.rs").read()
types = re.search(r'const TYPES: &str = "([^"]*)"', src).group(1)
body = re.search(r'format!\(\s*"(\[Desktop Entry\][^"]*)"', src).group(1)
body = body.replace("\\n", "\n").replace("{exe}", "linkctrl").replace("{TYPES}", types)
open(sys.argv[1], "w").write(body)
PY
cp scripts/install.sh "$R/install.sh"
chmod +x "$R/install.sh" "$R/linkctrl"
tar -czf "$R.tar.gz" -C target/release-pkg "$(basename "$R")"
sha256sum "$R.tar.gz" | sed 's# .*/#  #' > "$R.tar.gz.sha256"
echo "$R.tar.gz"
