#!/bin/sh
# Installs LinkCtrl on the phone. Run it in this folder:
#
#   sh install.sh                      LinkCtrl for you (no root)
#   sudo sh install.sh --open-port N   also let other devices reach port N through the firewall
#   sudo sh install.sh --close-port    undo --open-port
#
# LinkCtrl itself always runs as you, never as root. postmarketOS' firewall already opens LocalSend's
# default port 53317 (UDP and TCP, /etc/nftables.d/50_localsend.nft), so the root part is only
# needed if you change the port in LinkCtrl's settings. It writes /etc/nftables.d/60_linkctrl.nft
# and reloads nftables; nothing else.
# Needs: gtk4.0 libadwaita gnome-keyring
set -eu
cd "$(dirname "$0")"
U=${SUDO_USER:-$(id -un)}
RULE=/etc/nftables.d/60_linkctrl.nft

reload_fw() {
    if command -v systemctl >/dev/null 2>&1 && systemctl is-active -q nftables; then systemctl reload nftables || systemctl restart nftables
    elif command -v rc-service >/dev/null 2>&1; then rc-service nftables reload
    else nft -f /etc/nftables.nft; fi
}

case "${1:-}" in
--open-port)
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    P=${2:-}
    case $P in ''|*[!0-9]*) echo "Usage: sudo sh install.sh --open-port PORT" >&2; exit 2 ;; esac
    printf '#!/usr/sbin/nft -f\n# LinkCtrl (LocalSend) on a custom port, written by LinkCtrl'"'"'s install.sh\ntable inet filter {\n\tchain input {\n\t\tudp dport %s accept comment "linkctrl discovery"\n\t\ttcp dport %s accept comment "linkctrl file transfer"\n\t}\n}\n' "$P" "$P" > "$RULE"
    chmod 644 "$RULE"
    reload_fw
    echo "Port $P is open for LinkCtrl (UDP and TCP). Undo with: sudo sh install.sh --close-port"
    exit 0 ;;
--close-port)
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    rm -f "$RULE"
    reload_fw
    echo "LinkCtrl's firewall rule removed."
    exit 0 ;;
esac

as_user() {
    if [ "$(id -u)" = 0 ]; then su "$U" -s /bin/sh -c "$1"; else sh -c "$1"; fi
}
as_user "set -e
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  install -m 755 '$PWD/linkctrl' ~/.local/bin/linkctrl.new && mv ~/.local/bin/linkctrl.new ~/.local/bin/linkctrl
  sed \"s#^Exec=linkctrl#Exec=\$HOME/.local/bin/linkctrl#\" '$PWD/com.vknxworks.LinkCtrl.desktop' > ~/.local/share/applications/com.vknxworks.LinkCtrl.desktop
  sed \"s#^Exec=linkctrl#Exec=\$HOME/.local/bin/linkctrl#\" '$PWD/com.vknxworks.LinkCtrl.Send.desktop' > ~/.local/share/applications/com.vknxworks.LinkCtrl.Send.desktop
  install -m 644 '$PWD/com.vknxworks.LinkCtrl.png' ~/.local/share/icons/hicolor/256x256/apps/
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  update-desktop-database -q ~/.local/share/applications 2>/dev/null || true"
echo "LinkCtrl installed. Open it from the app grid."
echo "Receiving in the background is off; turn it on in LinkCtrl > Settings > Background."
