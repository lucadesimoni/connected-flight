#!/usr/bin/env bash
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# cfb-thermal-soak: logs the box's thermal state once per interval as CSV,
# while the chamber profile runs (docs/20 §4). Optionally puts the worst-case
# software load on the CPU with cfb-loadgen (docs/17) at the same time.
#
#   sudo cfb-thermal-soak [--minutes 240] [--interval 10] [--load] [--out FILE]
#
# Columns: utc, uptime_s, soc_c (thermal_zone0), throttled (vcgencmd hex:
# bit 1 = arm frequency capped, bit 2 = throttled, bit 3 = soft temp limit;
# bits 17-19 = the same since boot), arm_mhz, load1, modem_c (Quectel
# AT+QTEMP via CFB_MODEM_AT, optional), supercap_die_c (cfb-bringup ltc3350,
# optional, needs cfbd stopped).
# Exit status 1 if the SoC ever throttled (bit 2 or 18) during the run.
set -u
MIN=240; IV=10; LOAD=0; OUT=thermal-$(date -u +%Y%m%dT%H%M%SZ).csv
while [ $# -gt 0 ]; do
  case "$1" in
    --minutes) MIN=$2; shift 2;;
    --interval) IV=$2; shift 2;;
    --load) LOAD=1; shift;;
    --out) OUT=$2; shift 2;;
    *) echo "usage: $0 [--minutes N] [--interval S] [--load] [--out FILE]"; exit 2;;
  esac
done
have() { command -v "$1" >/dev/null 2>&1; }
LG=""
if [ "$LOAD" = 1 ]; then
  W=$(mktemp -d)
  BIN=$(dirname "$(command -v cfbd 2>/dev/null || echo target/release/cfbd)")
  "$BIN/cfb-loadgen" setup --dir "$W" --labels 64 --channels 4 --rules 128 >/dev/null 2>&1 || { echo "cfb-loadgen not found next to cfbd"; exit 2; }
  ( "$BIN/cfb-loadgen" run --config "$W/loadtest.toml" --seconds $((MIN*60*20)) --words-per-sec 11000 --imu-hz 100 --pace-ms 50 2>/dev/null \
    | "$BIN/cfbd" --config "$W/loadtest.toml" >/dev/null 2>&1 ) &
  LG=$!
  trap 'kill $LG 2>/dev/null; pkill -f "$W/loadtest.toml" 2>/dev/null' EXIT
fi
modem_c() {
  # Quectel AT+QTEMP answers e.g. +QTEMP:"soc-thermal","41"
  [ -n "${CFB_MODEM_AT:-}" ] && [ -c "$CFB_MODEM_AT" ] || { echo; return; }
  exec 3<>"$CFB_MODEM_AT" || { echo; return; }
  printf 'AT+QTEMP\r' >&3
  timeout 2 head -c 400 <&3 | grep -o '"[0-9-]*"' | tr -d '"' | sort -n | tail -1
  exec 3<&-
}
echo "utc,uptime_s,soc_c,throttled,arm_mhz,load1,modem_c,supercap_die_c" > "$OUT"
END=$(( $(date +%s) + MIN*60 )); WORST=0
while [ "$(date +%s)" -lt "$END" ]; do
  SOC=$(awk '{printf "%.1f", $1/1000}' /sys/class/thermal/thermal_zone0/temp 2>/dev/null)
  THR=""; MHZ=""
  if have vcgencmd; then
    THR=$(vcgencmd get_throttled | cut -d= -f2)
    MHZ=$(vcgencmd measure_clock arm | awk -F= '{printf "%d", $2/1000000}')
    [ $(( THR & 0x40004 )) -ne 0 ] && WORST=1
  fi
  SC=""
  if have cfb-bringup && ! systemctl is-active -q cfbd 2>/dev/null; then
    SC=$(cfb-bringup ltc3350 2>/dev/null | grep -o 'die temperature [-0-9.]*' | awk '{print $3}')
  fi
  echo "$(date -u +%FT%TZ),$(cut -d' ' -f1 /proc/uptime),$SOC,$THR,$MHZ,$(cut -d' ' -f1 /proc/loadavg),$(modem_c),$SC" >> "$OUT"
  sleep "$IV"
done
echo "$OUT: $(($(wc -l < "$OUT") - 1)) samples, max SoC $(cut -d, -f3 "$OUT" | tail -n +2 | sort -n | tail -1) °C"
if [ "$WORST" = 1 ]; then echo "FAIL: SoC throttled during the run (get_throttled bit 2/18)"; exit 1; fi
echo "PASS: no thermal throttling"
