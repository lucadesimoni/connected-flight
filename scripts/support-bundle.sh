#!/bin/sh
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# cfb-support-bundle: everything needed to analyse a test or a problem, in
# one archive. Logs of this and the previous boots, status snapshot,
# configuration WITHOUT secrets (keys, tokens, WireGuard private keys are
# left out), versions, hardware check, radio and network state.
#
#   sudo cfb-support-bundle [--since "2 days ago"] [--out DIR]
#
# Prints the archive path and its SHA-256 (quote it with the test report).
set -u
SINCE="7 days ago"; OUT=/data/cfb/support
while [ $# -gt 0 ]; do
  case "$1" in
    --since) SINCE=$2; shift 2;;
    --out) OUT=$2; shift 2;;
    *) echo "usage: $0 [--since TIME] [--out DIR]"; exit 2;;
  esac
done
[ "$(id -u)" = 0 ] || echo "note: not root; some logs and files will be missing"
HOST=$(hostname 2>/dev/null || echo box)
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
NAME=cfb-support-$HOST-$STAMP
W=$(mktemp -d)
D=$W/$NAME
mkdir -p "$D/logs" "$D/config" "$OUT"
run() { f=$1; shift; { echo "\$ $*"; "$@" 2>&1; } > "$D/$f" 2>&1 || true; }
have() { command -v "$1" >/dev/null 2>&1; }

# versions and identity
{
  echo "created_utc: $STAMP"
  echo "host: $HOST"
  echo "mode: $(cat /etc/cfb/mode 2>/dev/null || echo unknown)"
  /usr/local/bin/cfbd --version 2>&1
  cat /usr/local/share/cfb/VERSION 2>/dev/null
  echo "kernel: $(uname -a)"
  echo "model: $(tr -d '\0' < /proc/device-tree/model 2>/dev/null || echo n/a)"
  echo "serial: $(tr -d '\0' < /proc/device-tree/serial-number 2>/dev/null || echo n/a)"
  echo "os: $(. /etc/os-release 2>/dev/null; echo "${PRETTY_NAME:-n/a}")"
  echo "uptime: $(cut -d' ' -f1 /proc/uptime) s"
  for b in /usr/local/bin/cfb*; do [ -f "$b" ] && sha256sum "$b"; done
} > "$D/version.txt" 2>&1

# logs
if have journalctl; then
  for u in cfbd cfb-demo cfb-maint cfb-ground-local cfb-mark-good ModemManager NetworkManager; do
    journalctl -u "$u" --since "$SINCE" --no-pager -o short-iso > "$D/logs/$u.log" 2>&1 || true
    [ -s "$D/logs/$u.log" ] && grep -q . "$D/logs/$u.log" || rm -f "$D/logs/$u.log"
  done
  journalctl --list-boots --no-pager > "$D/logs/boots.txt" 2>&1 || true
  journalctl -k -b 0 --no-pager -o short-iso > "$D/logs/kernel.log" 2>&1 || true
  journalctl -p warning --since "$SINCE" --no-pager -o short-iso > "$D/logs/warnings.log" 2>&1 || true
fi
[ -f /var/lib/cfb-ground/rx.log ] && tail -n 5000 /var/lib/cfb-ground/rx.log > "$D/logs/ground-rx.log"
for f in /data/cfb/test-reports/*; do [ -f "$f" ] && { mkdir -p "$D/test-reports"; cp "$f" "$D/test-reports/"; }; done

# state
cp /run/cfb/status.json "$D/status.json" 2>/dev/null
cp /run/cfb/discretes "$D/discretes.txt" 2>/dev/null
run systemctl.txt systemctl --no-pager status cfbd cfb-demo cfb-maint cfb-ground-local
have vcgencmd && run power-thermal.txt sh -c 'vcgencmd get_throttled; vcgencmd measure_temp; vcgencmd measure_volts; vcgencmd get_config usb_max_current_enable'
have cfb-verify-hardware && [ "$(cat /etc/cfb/mode 2>/dev/null)" != demo ] && run verify-hardware.txt cfb-verify-hardware
have nmcli && run radios.txt sh -c 'nmcli radio; nmcli -t device; nmcli -t connection show --active'
have mmcli && run modem.txt mmcli -m any
have wg && run wireguard.txt sh -c 'wg show all | grep -v "private key"'
run network.txt sh -c 'ip -br addr; ip rule; for t in 101 102 103 104; do echo "table $t:"; ip route show table $t; done'
run disk.txt df -h / /data
ls -la /data/cfb > "$D/data-dir.txt" 2>&1

# configuration without secrets
for f in /etc/cfb/*.toml /etc/cfb/*.env /etc/cfb/mode /etc/cfb/discretes.default /etc/cfb/apps/*.toml; do
  [ -f "$f" ] && cp "$f" "$D/config/"
done
for f in /etc/cfb/*.sig /etc/cfb/apps/*.sig; do [ -f "$f" ] && sha256sum "$f" >> "$D/config/signatures.sha256"; done
echo "left out: /etc/cfb/maint.token, /etc/cfb/*.key, /etc/cfb-ground/*.token, /etc/wireguard/*" > "$D/config/SECRETS-NOT-INCLUDED.txt"

tar -czf "$OUT/$NAME.tar.gz" -C "$W" "$NAME"
rm -rf "$W"
SUM=$(sha256sum "$OUT/$NAME.tar.gz" | cut -d' ' -f1)
echo "$OUT/$NAME.tar.gz"
echo "sha256 $SUM"
