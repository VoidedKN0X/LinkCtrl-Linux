#!/bin/sh
# Installs LinkCtrl on the phone. Run it in this folder:
#
#   sh install.sh                      LinkCtrl for you (no root)
#   sudo sh install.sh --open-ports    also let paired devices through the firewall (once)
#   sudo sh install.sh --close-ports   undo --open-ports
#
# LinkCtrl itself always runs as you, never as root. postmarketOS' firewall drops everything it
# wasn't told to let in, and it has no rule for KDE Connect, so other devices can't reach the
# phone until you open KDE Connect's ports (UDP and TCP 1714-1764). --open-ports writes
# /etc/nftables.d/60_linkctrl.nft and reloads nftables; nothing else. LinkCtrl never changes the
# firewall by itself.
# Needs: gtk4.0 libadwaita gnome-keyring wl-clipboard sqlite-libs (all on postmarketOS Phosh)
set -eu
cd "$(dirname "$0")"
U=${SUDO_USER:-$(id -un)}
RULE=/etc/nftables.d/60_linkctrl.nft

reload_fw() {
    # Check the whole rule set with the new file first: a file nft can't read makes the reload fail,
    # and the restart after it would flush the firewall and leave it empty (also at every boot).
    if command -v nft >/dev/null 2>&1 && [ -f /etc/nftables.nft ] && ! nft -c -f /etc/nftables.nft >/dev/null; then
        rm -f "$RULE"
        echo "nftables refused the rule set with this file; the firewall was not reloaded." >&2
        exit 1
    fi
    if command -v systemctl >/dev/null 2>&1 && systemctl is-active -q nftables; then systemctl reload nftables || systemctl restart nftables
    elif command -v rc-service >/dev/null 2>&1; then rc-service nftables reload
    else nft -f /etc/nftables.nft; fi
}

case "${1:-}" in
--open-ports)
    [ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
    printf '#!/usr/sbin/nft -f\n# KDE Connect (LinkCtrl), written by LinkCtrl'"'"'s install.sh\ntable inet filter {\n\tchain input {\n\t\tudp dport 1714-1764 accept comment "kdeconnect discovery"\n\t\ttcp dport 1714-1764 accept comment "kdeconnect links and transfers"\n\t}\n}\n' > "$RULE"
    chmod 644 "$RULE"
    reload_fw
    echo "KDE Connect's ports (UDP and TCP 1714-1764) are open. Undo with: sudo sh install.sh --close-ports"
    exit 0 ;;
--close-ports)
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
  install -m 644 '$PWD/com.vknxworks.LinkCtrl.png' ~/.local/share/icons/hicolor/256x256/apps/
  gtk4-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
  update-desktop-database -q ~/.local/share/applications 2>/dev/null || true"
echo "LinkCtrl installed. Open it from the app grid."
if ! grep -qs -e 1716 -e kdeconnect /etc/nftables.d/* 2>/dev/null; then
    echo "The firewall doesn't let KDE Connect in yet. Once: sudo sh install.sh --open-ports"
fi
echo "Staying connected in the background is off; turn it on in LinkCtrl > Settings > Background."
