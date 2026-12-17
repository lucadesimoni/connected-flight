#!/bin/sh
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# Install the CFB on a Raspberry Pi 5 (Raspberry Pi OS 64-bit, Bookworm or
# Trixie). Demo mode also runs on any 64-bit Debian / Ubuntu machine.
# Run as root from the repository root (after `cargo build --release`) or
# from an unpacked release archive (binaries in bin/). Idempotent; existing
# /etc/cfb files are kept. The one-command way is scripts/get-cfb.sh.
#
#   sudo scripts/install-box.sh [--mode demo|standalone|bench|portable]
#
#   demo        no hardware: a simulated PC-12 flight, ground service and
#               dashboards on this machine (docs/22 §2)
#   standalone  real GNSS (and IMU) on the Pi, ground service on the Pi,
#               no VPS, no WireGuard (docs/22 §3)
#   bench       Wi-Fi + 4G to your ground server through WireGuard (docs/10)
#   portable    bench + portable kit sensors, switch, UPS (docs/10 §3.1, docs/14)
set -eu
[ "$(id -u)" = 0 ] || { echo "run as root (sudo)" >&2; exit 1; }
cd "$(dirname "$0")/.."
MODE=${CFB_KIT:-bench}
[ "${1:-}" = "--mode" ] && MODE=${2:?--mode needs a value}
case "$MODE" in demo|standalone|bench|portable) ;; *) echo "unknown mode $MODE" >&2; exit 2;; esac
if [ -x bin/cfbd ]; then BIN=bin; elif [ -x target/release/cfbd ]; then BIN=target/release; else
  echo "no binaries: run from a release archive (bin/) or build first: cargo build --release" >&2; exit 1
fi
say() { printf '\n== %s\n' "$*"; }

say "packages ($MODE)"
PKGS="curl"
case "$MODE" in
  bench|portable) PKGS="$PKGS network-manager modemmanager wireguard-tools gpiod device-tree-compiler";;
  standalone) PKGS="$PKGS gpiod device-tree-compiler";;
esac
if command -v apt-get >/dev/null; then
  DEBIAN_FRONTEND=noninteractive apt-get install -y -q $PKGS >/dev/null || echo "warning: apt-get failed; install manually: $PKGS"
fi

if [ "$MODE" = portable ] && [ -d /boot/firmware/overlays ] && command -v dtc >/dev/null; then
  # Sensor overlay; enable it in config.txt (os/boards/rpi5/config.txt.snippet)
  dtc -@ -I dts -O dtb -o /boot/firmware/overlays/cfb-portable.dtbo os/boards/rpi5/cfb-portable-overlay.dts
fi

say "user, binaries, tools"
id cfb >/dev/null 2>&1 || useradd --system --home /nonexistent --shell /usr/sbin/nologin cfb
getent group gpio >/dev/null || groupadd --system gpio
usermod -aG dialout,gpio cfb
for b in cfbd cfb-io cfb-maint cfb-release cfb-ground cfb-demo cfb-bringup cfb-module-id cfb-a429-survey cfb-replay cfb-loadgen; do
  [ -f "$BIN/$b" ] && install -m 755 "$BIN/$b" /usr/local/bin/
done
install -m 755 scripts/verify-hardware.sh /usr/local/bin/cfb-verify-hardware
install -m 755 scripts/thermal-soak.sh /usr/local/bin/cfb-thermal-soak
install -m 755 scripts/support-bundle.sh /usr/local/bin/cfb-support-bundle
install -m 755 scripts/cfb-test.sh /usr/local/bin/cfb-test
install -d -m 755 /usr/local/share/cfb
cp -r config /usr/local/share/cfb/
[ -f VERSION ] && install -m 644 VERSION /usr/local/share/cfb/VERSION

say "configuration (/etc/cfb, existing files kept)"
install -d -m 755 /etc/cfb /etc/cfb/apps
if [ ! -f /etc/cfb/cfb.toml ]; then
  case "$MODE" in
    demo) install -m 644 config/cfb-demo.toml /etc/cfb/cfb.toml;;
    standalone) install -m 644 config/cfb-standalone-pi5.toml /etc/cfb/cfb.toml;;
    portable) install -m 644 config/cfb-portable-pi5.toml /etc/cfb/cfb.toml;;
    *) install -m 644 config/cfb-bench-pi5.toml /etc/cfb/cfb.toml;;
  esac
else
  echo "kept /etc/cfb/cfb.toml (delete it to get the $MODE default)"
fi
if [ ! -f /etc/cfb/io.env ]; then
  if [ "$MODE" = portable ]; then install -m 644 os/boards/rpi5/io.env.portable-kit /etc/cfb/io.env
  else install -m 644 os/systemd/io.env /etc/cfb/io.env; fi
  [ "$MODE" = standalone ] && sed -i 's/^CFB_HW=.*/CFB_HW=base,gnss,wifi/' /etc/cfb/io.env
fi
echo "$MODE" > /etc/cfb/mode
[ -f /etc/cfb/discretes.default ] || install -m 644 os/systemd/discretes.default /etc/cfb/discretes.default
if [ "$MODE" = demo ] || [ "$MODE" = standalone ]; then
  # Test set-ups: maintenance page on the LAN (bench, portable and the
  # aircraft bind it to the maintenance Ethernet address only, docs/13).
  [ -f /etc/cfb/maint.env ] || printf 'CFB_MAINT_LISTEN=0.0.0.0:8080\n' > /etc/cfb/maint.env
else
  [ -f /etc/cfb/maint.env ] || install -m 644 os/systemd/maint.env /etc/cfb/maint.env
fi
token() { head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \n'; }
if [ ! -f /etc/cfb/maint.token ]; then
  token > /etc/cfb/maint.token
  chown root:cfb /etc/cfb/maint.token && chmod 640 /etc/cfb/maint.token
fi

if [ "$MODE" = demo ] && [ ! -f /etc/cfb/demo-release.key ]; then
  say "demo: per-box signing key, signed PC-12 edge app"
  # Live mode loads only signed edge apps listed in a signed ASCI. A key of
  # this box only (never a release key) signs the demo app.
  PUB=$(/usr/local/bin/cfb-release keygen /etc/cfb/demo-release.key | grep -o '[0-9a-f]\{64\}' | head -1)
  chmod 600 /etc/cfb/demo-release.key
  install -m 644 config/apps/pc12/pc12-ops.toml /etc/cfb/apps/
  printf 'issue = 1\n[[entries]]\npart_number = "CFB-APP-0201"\nversion = "1.0.0"\nhw_part_number = "CFB-HW-DEMO"\n' > /etc/cfb/apps-asci.toml
  /usr/local/bin/cfb-release sign /etc/cfb/demo-release.key /etc/cfb/apps/pc12-ops.toml >/dev/null
  /usr/local/bin/cfb-release sign /etc/cfb/demo-release.key /etc/cfb/apps-asci.toml >/dev/null
  sed -i "s/789b1d55d02a7f1b13c7616635f496013fd40e6bd6da55f1d57dcfeb73149932/$PUB/" /etc/cfb/cfb.toml
  chmod 644 /etc/cfb/apps/*.sig /etc/cfb/apps-asci.toml*
fi

say "systemd, journald, udev, polkit"
install -m 644 os/systemd/cfb.tmpfiles.conf /etc/tmpfiles.d/cfb.conf
install -m 644 os/systemd/cfbd.service os/systemd/cfb-mark-good.service os/systemd/cfb-maint.service os/systemd/cfb-demo.service /etc/systemd/system/
install -d -m 755 /etc/systemd/journald.conf.d
install -m 644 os/systemd/journald-cfb.conf /etc/systemd/journald.conf.d/cfb.conf
install -d -m 755 /etc/polkit-1/rules.d
install -m 644 os/polkit/50-cfb.rules /etc/polkit-1/rules.d/
install -m 644 os/udev/90-cfb.rules /etc/udev/rules.d/
udevadm control --reload 2>/dev/null || true
systemd-tmpfiles --create /etc/tmpfiles.d/cfb.conf
systemctl restart systemd-journald || true
systemctl daemon-reload

if [ "$MODE" = demo ] || [ "$MODE" = standalone ]; then
  say "ground service on this machine"
  install -d -m 755 /etc/cfb-ground
  for t in view webhook; do
    [ -f /etc/cfb-ground/$t.token ] || { token > /etc/cfb-ground/$t.token; chmod 644 /etc/cfb-ground/$t.token; }
  done
  install -m 644 ground/cfb-ground-local.service /etc/systemd/system/
  systemctl daemon-reload
  systemctl enable --now cfb-ground-local.service
fi

if [ "$MODE" = bench ] || [ "$MODE" = portable ]; then
  for t in wifi cell; do
    if [ -f /etc/wireguard/wg-$t.conf ]; then
      chmod 600 /etc/wireguard/wg-$t.conf
      systemctl enable --now wg-quick@wg-$t
    else
      echo "note: /etc/wireguard/wg-$t.conf missing (scripts/make-wg.sh, docs/10 §2)"
    fi
  done
fi

say "start"
if [ "$MODE" = demo ]; then
  systemctl disable --now cfbd.service 2>/dev/null || true
  systemctl enable --now cfb-demo.service cfb-maint.service
else
  systemctl disable --now cfb-demo.service 2>/dev/null || true
  systemctl enable cfbd.service cfb-maint.service
  if [ "$MODE" = standalone ]; then systemctl restart cfbd.service cfb-maint.service; fi
fi

IP=$(hostname -I 2>/dev/null | awk '{print $1}'); IP=${IP:-127.0.0.1}
LISTEN=$(sed -n 's/^CFB_MAINT_LISTEN=//p' /etc/cfb/maint.env); MPORT=${LISTEN##*:}; MHOST=${LISTEN%:*}
[ "$MHOST" = 0.0.0.0 ] && MHOST=$IP
say "installed: mode $MODE, $(/usr/local/bin/cfbd --version 2>/dev/null || cat /usr/local/share/cfb/VERSION 2>/dev/null || echo dev)"
echo "  Box status page   http://$MHOST:$MPORT/   (maintenance token: sudo cat /etc/cfb/maint.token)"
if [ "$MODE" = demo ] || [ "$MODE" = standalone ]; then
  echo "  Ground dashboard  http://$IP:8090/?token=$(cat /etc/cfb-ground/view.token)"
fi
echo "  Live log          journalctl -fu $( [ "$MODE" = demo ] && echo cfb-demo || echo cfbd )"
echo "  Guided tests      sudo cfb-test        Support bundle  sudo cfb-support-bundle"
case "$MODE" in
  demo) echo "  A demo flight takes 35 min (faster: echo CFB_DEMO_SPEED=10 | sudo tee /etc/cfb/demo.env; sudo systemctl restart cfb-demo)";;
  standalone) echo "  Check /etc/cfb/io.env (GNSS port), then: sudo cfb-verify-hardware";;
  *) echo "  Next: os/net/setup-networkmanager.sh, edit /etc/cfb/io.env, then: sudo systemctl start cfbd (docs/10 §2)";;
esac
