#!/bin/sh
# Checks LinkCtrl against the official KDE Connect daemon, plugin by plugin, without touching your
# network, your KDE Connect or your session:
#   - two private network namespaces (user namespaces, no root) joined by a veth pair;
#   - in A: kdeconnectd with its own D-Bus and home, a fake MPRIS player and notification server,
#     PipeWire with null sinks (for the volume plugin);
#   - in B: LinkCtrl (LINKCTRL_TEST=1) on GTK's Broadway backend with its own D-Bus, the same fakes,
#     synthetic SMS and contacts databases; driven through LINKCTRL_TEST_FIFO.
#
#   scripts/interop-test.sh            build, run every check, print PASS/FAIL, clean up
#   KEEP=1 scripts/interop-test.sh     leave everything running (prints how to stop it)
#
# Needs: kdeconnect (kdeconnectd, kdeconnect-cli), gdbus, python3 with PyGObject, gtk4-broadwayd,
# unshare and nsenter, and for the volume checks pipewire, pipewire-pulse and pactl.
set -u
cd "$(dirname "$0")/.."
ROOT=$PWD
cargo build -q --features testhooks || exit 1
W=$(mktemp -d /tmp/linkctrl-interop.XXXXXX)
mkdir -p "$W/kde/run" "$W/lc/run" "$W/lc/fixtures"
chmod 700 "$W/kde/run" "$W/lc/run"
cp target/debug/linkctrl scripts/test/mock_mpris.py scripts/test/mock_notifd.py "$W/"
PASS=0; FAIL=0
ok() { PASS=$((PASS + 1)); echo "PASS  $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL  $1"; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

# ---------------------------------------------------------------- namespaces
unshare -rn sh -c '
  ip link set lo up
  unshare -n sh -c "ip link set lo up; echo \$\$ > '"$W"'/pidB; exec sleep infinity" &
  while [ ! -s '"$W"'/pidB ]; do sleep 0.1; done
  ip link add va type veth peer name vb netns $(cat '"$W"'/pidB)
  ip addr add 10.77.0.1/24 dev va; ip link set va up
  echo $$ > '"$W"'/pidA
  exec sleep infinity' &
for _ in $(seq 50); do [ -s "$W/pidA" ] && break; sleep 0.1; done
inA() { nsenter --preserve-credentials -U -n -t "$(cat "$W/pidA")" "$@"; }
inB() { nsenter --preserve-credentials -U -t "$(cat "$W/pidA")" -n -t "$(cat "$W/pidB")" "$@"; }
inB sh -c 'ip addr add 10.77.0.2/24 dev vb; ip link set vb up'

envA="HOME=$W/kde XDG_CONFIG_HOME=$W/kde/config XDG_DATA_HOME=$W/kde/data XDG_CACHE_HOME=$W/kde/cache XDG_RUNTIME_DIR=$W/kde/run XDG_STATE_HOME=$W/kde/state DBUS_SESSION_BUS_ADDRESS=unix:path=$W/kde/run/bus QT_QPA_PLATFORM=offscreen QT_FORCE_STDERR_LOGGING=1"
envB="HOME=$W/lc XDG_CONFIG_HOME=$W/lc/config XDG_DATA_HOME=$W/lc/data XDG_CACHE_HOME=$W/lc/cache XDG_RUNTIME_DIR=$W/lc/run DBUS_SESSION_BUS_ADDRESS=unix:path=$W/lc/run/bus"
A() { inA env -u DISPLAY -u WAYLAND_DISPLAY -u PULSE_SERVER -u PIPEWIRE_REMOTE $envA "$@"; }
B() { inB env -u DISPLAY -u WAYLAND_DISPLAY -u PULSE_SERVER -u PIPEWIRE_REMOTE $envB "$@"; }

# ---------------------------------------------------------------- A: KDE Connect
A dbus-daemon --session --fork --address="unix:path=$W/kde/run/bus" --print-pid=3 3>"$W/pids-dbusA"
if command -v pipewire-pulse >/dev/null; then
    A sh -c "pipewire >$W/pwA.log 2>&1 & echo \$! >> $W/pids; sleep 1; pipewire-pulse >$W/pwpA.log 2>&1 & echo \$! >> $W/pids; sleep 1
      pactl load-module module-null-sink sink_name=TestSpeakers sink_properties=device.description=Test-Speakers >/dev/null
      pactl load-module module-null-sink sink_name=TestHeadphones sink_properties=device.description=Test-Headphones >/dev/null"
fi
A sh -c "python3 -I $W/mock_mpris.py 'PC Player' >$W/mprisA.log 2>&1 & echo \$! >> $W/pids; python3 -I $W/mock_notifd.py A >$W/notifdA.log 2>&1 & echo \$! >> $W/pids"

# ---------------------------------------------------------------- B: LinkCtrl
python3 -I - "$W/lc/fixtures" <<'PY'
import sqlite3, sys, os
d = sys.argv[1]
db = sqlite3.connect(os.path.join(d, "chatty.db"))
db.executescript("""
CREATE TABLE users (id INTEGER PRIMARY KEY, username TEXT, alias TEXT, avatar_id INTEGER, type INTEGER);
CREATE TABLE accounts (id INTEGER PRIMARY KEY, user_id INTEGER, password TEXT, enabled INTEGER, protocol INTEGER);
CREATE TABLE threads (id INTEGER PRIMARY KEY, name TEXT, alias TEXT, avatar_id INTEGER, account_id INTEGER, type INTEGER, encrypted INTEGER, last_read_id INTEGER, visibility INT);
CREATE TABLE thread_members (id INTEGER PRIMARY KEY, thread_id INTEGER, user_id INTEGER);
CREATE TABLE messages (id INTEGER PRIMARY KEY, uid TEXT, thread_id INTEGER, sender_id INTEGER, user_alias TEXT, body TEXT, body_type INTEGER, direction INTEGER, time INTEGER, status INTEGER, encrypted INTEGER, preview_id INTEGER);
INSERT INTO users VALUES (1,'invalid-0000000000000000',NULL,NULL,1),(2,'+15550100',NULL,NULL,1),(3,'+15550101',NULL,NULL,1);
INSERT INTO accounts VALUES (1,1,NULL,1,1);
INSERT INTO threads VALUES (1,'+15550100',NULL,NULL,1,0,0,2,0),(2,'+15550101',NULL,NULL,1,0,0,0,0);
INSERT INTO thread_members VALUES (1,1,2),(2,2,3);
INSERT INTO messages VALUES (1,'a',1,2,NULL,'Hi there',0,1,1765700000,0,0,NULL),(2,'b',1,NULL,NULL,'Hello back',0,-1,1765700060,0,0,NULL),(3,'c',2,3,NULL,'Lunch tomorrow?',0,1,1765700100,0,0,NULL);
""")
db.commit()
c = sqlite3.connect(os.path.join(d, "contacts.db"))
c.executescript("""
CREATE TABLE folders (folder_id TEXT PRIMARY KEY, version INTEGER);
INSERT INTO folders VALUES ('folder_id', 12);
CREATE TABLE folder_id (uid TEXT PRIMARY KEY, Rev TEXT, vcard TEXT, bdata TEXT);
INSERT INTO folder_id VALUES ('pas-id-1','x','BEGIN:VCARD
VERSION:3.0
UID:pas-id-1
FN:Alex Example
TEL;TYPE=cell:+1 555 0100
REV:2025-01-02T03:04:05Z
END:VCARD',NULL);
""")
c.commit()
PY
mkdir -p "$W/lc/config/linkctrl-test"
echo '{"name": "LinkCtrl test", "notif_apps": {"Test App": true}, "sftp": true}' > "$W/lc/config/linkctrl-test/settings.json"
: > "$W/lc/fixtures/authorized_keys"
mkfifo "$W/gui.in"
B dbus-daemon --session --fork --address="unix:path=$W/lc/run/bus" --print-pid=3 3>"$W/pids-dbusB"
if command -v pipewire-pulse >/dev/null; then
    B sh -c "pipewire >$W/pwB.log 2>&1 & echo \$! >> $W/pids; sleep 1; pipewire-pulse >$W/pwpB.log 2>&1 & echo \$! >> $W/pids; sleep 1
      pactl load-module module-null-sink sink_name=PhoneSpeaker sink_properties=device.description=Phone-Speaker >/dev/null"
fi
B sh -c "python3 -I $W/mock_mpris.py 'Phone Player' >$W/mprisB.log 2>&1 & echo \$! >> $W/pids; python3 -I $W/mock_notifd.py B >$W/notifdB.log 2>&1 & echo \$! >> $W/pids; gtk4-broadwayd :7 >$W/broadway.log 2>&1 & echo \$! >> $W/pids"
sleep 1
B env GDK_BACKEND=broadway BROADWAY_DISPLAY=:7 GSK_RENDERER=cairo LINKCTRL_TEST=1 LINKCTRL_TEST_NETNS=1 LINKCTRL_TEST_PLAIN_KEY=1 \
  LINKCTRL_TEST_UDP_PORT=1716 LINKCTRL_TEST_PEER_UDP_PORT=1716 LINKCTRL_TEST_TCP_PORT=1716 LINKCTRL_TEST_PAYLOAD_PORT=1739 \
  LINKCTRL_TEST_TARGETS=10.77.0.1 LINKCTRL_TEST_DOWNLOADS="$W/lc/Downloads" LINKCTRL_TEST_FIFO="$W/gui.in" LINKCTRL_TEST_NO_MODEM=1 \
  LINKCTRL_TEST_CHATTY_DB="$W/lc/fixtures/chatty.db" LINKCTRL_TEST_CONTACTS_DB="$W/lc/fixtures/contacts.db" LINKCTRL_TEST_AUTHORIZED_KEYS="$W/lc/fixtures/authorized_keys" \
  sh -c "$W/linkctrl >$W/gui.log 2>&1 & echo \$! >> $W/pids"
sleep 6
LC=$(sed -n 's/.*"device_id": "\([0-9a-f]*\)".*/\1/p' "$W/lc/config/linkctrl-test/identity.json")
# A command for LinkCtrl to run on "the computer" (KDE Connect reads it when the device connects).
mkdir -p "$W/kde/config/kdeconnect/$LC/kdeconnect_runcommand"
printf '[General]\ncommands="{\\"cmd1\\":{\\"name\\":\\"Say hello\\",\\"command\\":\\"echo hello > %s/ran.txt\\"}}"\n' "$W/kde" > "$W/kde/config/kdeconnect/$LC/kdeconnect_runcommand/config"
A sh -c "cd $W/kde; QT_LOGGING_RULES='kdeconnect.*.debug=true' kdeconnectd >$W/kded.log 2>&1 & echo \$! >> $W/pids"
sleep 3
A gdbus call --session -d org.kde.kdeconnect -o /modules/kdeconnect -m org.kde.kdeconnect.daemon.setAnnouncedName "Test PC" >/dev/null
PC=$(A kdeconnect-cli --my-id)
sleep 3
cmd() { echo "$1" > "$W/gui.in"; sleep "${2:-1}"; }
kdbus() { A gdbus call --session -d org.kde.kdeconnect "$@"; }
dev=/modules/kdeconnect/devices/$LC

# ---------------------------------------------------------------- checks
check "discovery and TLS link (KDE Connect sees LinkCtrl)" 'A kdeconnect-cli -l | grep -q "LinkCtrl test.*reachable"'
A kdeconnect-cli --pair -d "$LC" >/dev/null; sleep 1
KEY_PC=$(kdbus -o "$dev" -m org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device verificationKey | tr -dc 'A-F0-9')
check "pair request reaches LinkCtrl" 'grep -q "\"type\":\"kdeconnect.pair\"" "$W/gui.log" && [ -n "$KEY_PC" ]'
cmd "accept $PC" 2
check "pairing accepted (both sides paired)" 'A kdeconnect-cli -l | grep -q "paired and reachable"'
sleep 2
check "contacts: KDE Connect stored the synthetic vCard" 'grep -qs "Alex Example" "$W"/kde/data/kpeoplevcard/*/*.vcf'
A kdeconnect-cli --ping-msg "hi phone" -d "$LC" >/dev/null; sleep 1
check "ping from KDE Connect shown as a notification" 'grep -q "hi phone" "$W/notifdB.log"'
cmd "ping $PC hello pc"
check "ping to KDE Connect" 'grep -q "hello pc" "$W/notifdA.log"'
echo "shared file" > "$W/kde/sample.txt"
A kdeconnect-cli --share "$W/kde/sample.txt" -d "$LC" >/dev/null; sleep 2
check "share: file from KDE Connect" 'cmp -s "$W/kde/sample.txt" "$W/lc/Downloads/sample.txt"'
head -c 3000000 /dev/urandom > "$W/lc/big.bin"
cmd "share $PC $W/lc/big.bin" 4
check "share: 3 MB file to KDE Connect" 'cmp -s "$W/lc/big.bin" "$W/kde/Downloads/big.bin"'
A kdeconnect-cli --share https://example.org/page -d "$LC" >/dev/null; sleep 1
check "share: link from KDE Connect" 'grep -q "example.org/page" "$W/notifdB.log"'
cmd "text $PC some text for the computer"
check "share: text to KDE Connect" 'grep -q "some text for the computer" "$W/notifdA.log" "$W/kded.log"'
cmd "clip copied on the phone"
A kdeconnect-cli --send-clipboard -d "$LC" >/dev/null; sleep 1
check "clipboard both ways (round trip through KDE Connect)" 'grep -q "packet kdeconnect.clipboard {\"content\":\"copied on the phone\"}" "$W/gui.log"'
B gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify "Other App" 0 "" "Hidden" "not allowed" '[]' '{}' 5000 >/dev/null
B gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify "Test App" 0 "" "Hello from the phone" "Body <b>text</b>" '[]' '{}' 5000 >/dev/null
sleep 2
N=$(kdbus -o "$dev/notifications" -m org.kde.kdeconnect.device.notifications.activeNotifications | grep -o "'[^']*'" | head -1 | tr -d "'")
check "notifications: allowed app reaches KDE Connect, others don't" '[ -n "$N" ] && kdbus -o "$dev/notifications/$N" -m org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device.notifications.notification title | grep -q "Hello from the phone" && [ "$(kdbus -o "$dev/notifications" -m org.kde.kdeconnect.device.notifications.activeNotifications | grep -o "'"'"'" | wc -l)" = 2 ]'
kdbus -o "$dev/notifications/$N" -m org.kde.kdeconnect.device.notifications.notification.dismiss >/dev/null; sleep 1
check "notifications: dismissed on the computer closes it on the phone" 'grep -q "^CLOSE" "$W/notifdB.log"'
kdbus -o "$dev" -m org.kde.kdeconnect.device.setPluginEnabled kdeconnect_sendnotifications true >/dev/null; sleep 1
A gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify "Mail" 0 "" "New mail" "Meeting moved" '[]' '{}' 5000 >/dev/null; sleep 2
check "notifications: the computer's shown on the phone" 'grep -q "New mail" "$W/notifdB.log"'
cmd "mpris $PC PlayPause"; cmd "mpris-volume $PC 80"; cmd "mpris $PC Next"; cmd "mpris-pos $PC 60000"
check "media: LinkCtrl controls the computer's player" 'grep -q PlayPause "$W/mprisA.log" && grep -q "SET Volume 0.8" "$W/mprisA.log" && grep -q Next "$W/mprisA.log" && grep -q Seek "$W/mprisA.log"'
kdbus -o "$dev/mprisremote" -m org.freedesktop.DBus.Properties.Set org.kde.kdeconnect.device.mprisremote player '<"Phone Player">' >/dev/null
kdbus -o "$dev/mprisremote" -m org.kde.kdeconnect.device.mprisremote.sendAction PlayPause >/dev/null; sleep 2
check "media: the computer controls the phone's player" 'grep -q PlayPause "$W/mprisB.log"'
cmd "send $PC kdeconnect.runcommand.request {\"requestCommandList\":true}" 2
cmd "run $PC cmd1" 2
check "run command on the computer" 'grep -q hello "$W/kde/ran.txt"'
if command -v pactl >/dev/null; then
    cmd "send $PC kdeconnect.systemvolume.request {\"requestSinks\":true}" 2
    cmd "volume $PC TestHeadphones 32768"; cmd "mute $PC TestSpeakers 1" 2
    check "volume: LinkCtrl changes the computer's outputs" 'A pactl list sinks | grep -A8 "Name: TestHeadphones" | grep -q 32768 && A pactl list sinks | grep -A8 "Name: TestSpeakers" | grep -q "Mute: yes"'
    kdbus -o "$dev/remotesystemvolume" -m org.kde.kdeconnect.device.remotesystemvolume.sendVolume PhoneSpeaker 30000 >/dev/null; sleep 2
    check "volume: the computer changes the phone's output" 'B pactl list sinks | grep -q "front-left: 30000"'
fi
cmd "send $PC kdeconnect.mousepad.request {\"dx\":10,\"dy\":5}"
cmd "send $PC kdeconnect.presenter {\"dx\":0.1,\"dy\":0.05}"
check "remote input and presenter delivered (KDE Connect can't act without a display)" 'grep -q "LINKCTRL-TEST sent true" "$W/gui.log"'
cmd "send $PC kdeconnect.battery {\"currentCharge\":42,\"isCharging\":true,\"thresholdEvent\":0}"
check "battery shown by KDE Connect" 'kdbus -o "$dev/battery" -m org.freedesktop.DBus.Properties.Get org.kde.kdeconnect.device.battery charge | grep -q 42'
A kdeconnect-cli --ring -d "$LC" >/dev/null; sleep 1
check "find my phone: ring from KDE Connect" 'grep -q "looking for this phone" "$W/notifdB.log"'
cmd found
kdbus -o "$dev/sms" -m org.kde.kdeconnect.device.sms.requestAllConversations >/dev/null; sleep 2
check "SMS: conversations from Chatty's database" 'kdbus -o "$dev" -m org.kde.kdeconnect.device.conversations.activeConversations | grep -q "Lunch tomorrow"'
python3 -I -c "import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); d.execute(\"INSERT INTO messages VALUES (4,'d',2,3,NULL,'See you at noon',0,1,1765700500,0,0,NULL)\"); d.commit()" "$W/lc/fixtures/chatty.db"; sleep 3
check "SMS: a new message is pushed" 'kdbus -o "$dev" -m org.kde.kdeconnect.device.conversations.activeConversations | grep -q "See you at noon"'
A kdeconnect-cli --send-sms "test reply" --destination +15550100 -d "$LC" >/dev/null; sleep 1
check "SMS: send request arrives (no modem here: the phone reports it)" 'grep -q "Couldn.t send the message" "$W/notifdB.log"'
kdbus -o "$dev/sftp" -m org.kde.kdeconnect.device.sftp.startBrowsing >/dev/null 2>&1; sleep 2
check "browse files: the computer's key is let in for SFTP only" 'grep -q "^restrict,command=\"internal-sftp\" ecdsa-sha2-nistp256 .* linkctrl:$PC$" "$W/lc/fixtures/authorized_keys"'
A kdeconnect-cli --unpair -d "$LC" >/dev/null; sleep 1
check "unpair from KDE Connect: forgotten, key taken out" '! grep -q linkctrl: "$W/lc/fixtures/authorized_keys" && ! grep -q "$PC" "$W/lc/config/linkctrl-test/devices.json"'
cmd "pair $PC" 1
kdbus -o "$dev" -m org.kde.kdeconnect.device.acceptPairing >/dev/null; sleep 1
check "pairing from LinkCtrl, accepted on KDE Connect" 'A kdeconnect-cli -l | grep -q "paired and reachable"'

echo "$PASS passed, $FAIL failed"
if [ -n "${KEEP:-}" ]; then
    echo "Left running in $W. Stop with: kill \$(cat $W/pids $W/pids-dbusA $W/pids-dbusB) \$(cat $W/pidA $W/pidB); rm -rf $W"
    exit "$FAIL"
fi
echo quit > "$W/gui.in" & sleep 1
kill $(cat "$W/pids" "$W/pids-dbusA" "$W/pids-dbusB") 2>/dev/null
kill $(cat "$W/pidA" "$W/pidB") 2>/dev/null
sleep 1
rm -rf "$W"
exit "$FAIL"
