#!/bin/bash
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# cfb-test: guided test run. Walks through the tests for the installed mode,
# checks automatically what can be checked, asks the tester for the rest
# (pass / fail / skip + note) and writes a signed-off report.
#
#   sudo cfb-test                 # suite for the installed mode (/etc/cfb/mode)
#   sudo cfb-test --suite demo|standalone|bench|bringup
#   sudo cfb-test --auto          # automatic checks only, no questions
#   sudo cfb-test --only D5,D8    # selected tests
#   cfb-test --list               # list the tests of the suite
#
# Report: /data/cfb/test-reports/<host>-<suite>-<UTC>.md and its SHA-256.
# The test plan behind it: docs/22 (demo, standalone), docs/10 (bench,
# portable), docs/20 §3 (bring-up of the integrated unit).
set -u
SUITE=$(cat /etc/cfb/mode 2>/dev/null || echo demo)
[ "$SUITE" = portable ] && SUITE=bench
AUTO=0; ONLY=""; LIST=0
while [ $# -gt 0 ]; do
  case "$1" in
    --suite) SUITE=$2; shift 2;;
    --auto) AUTO=1; shift;;
    --only) ONLY=",$2,"; shift 2;;
    --list) LIST=1; shift;;
    *) sed -n '5,17p' "$0"; exit 2;;
  esac
done
STATUS=/run/cfb/status.json
UNIT=cfbd; [ "$(cat /etc/cfb/mode 2>/dev/null)" = demo ] && UNIT=cfb-demo
MAINT=$(sed -n 's/^CFB_MAINT_LISTEN=//p' /etc/cfb/maint.env 2>/dev/null); MAINT=${MAINT:-127.0.0.1:8080}; MAINT=${MAINT/0.0.0.0/127.0.0.1}
G='\033[32m'; R='\033[31m'; Y='\033[33m'; B='\033[1m'; N='\033[0m'

# ---- helpers for automatic checks -------------------------------------------
st() { python3 -c 'import json,sys
try:
  d=json.load(open(sys.argv[1]))
except Exception:
  sys.exit(1)
v=d
for k in sys.argv[2].split("."):
  v=v[int(k)] if isinstance(v,list) else v.get(k)
print(json.dumps(v) if isinstance(v,(list,dict)) else v)' "$STATUS" "$1" 2>/dev/null; }
is() { [ "$(st "$1")" = "$2" ]; }
le() { [ "$(st "$1")" -le "$2" ] 2>/dev/null; }
grew() { [ "$(wc -l < "$1" 2>/dev/null || echo 0)" -gt "$2" ]; }
restarted() { [ "$(systemctl show -p NRestarts --value "$UNIT")" -gt "$1" ]; }
fresh() { local u; u=$(st unix_time) || return 1; [ $(( $(date +%s) - u )) -le 5 ]; }
# wait_for SECONDS COMMAND...: retry every 2 s
wait_for() { local n=$1; shift; local end=$(( $(date +%s) + n )); while ! "$@" >/dev/null 2>&1; do [ "$(date +%s)" -ge "$end" ] && return 1; sleep 2; done; }
seen() { journalctl -u "$UNIT" -b --no-pager -o cat 2>/dev/null | grep -q -- "$1"; }
mtoken() { cat /etc/cfb/maint.token 2>/dev/null; }
vtoken() { cat /etc/cfb-ground/view.token 2>/dev/null; }
links_inhibited() { [ "$(st links | python3 -c 'import json,sys; print(all(not l["permitted"] for l in json.load(sys.stdin) if l["kind"] in ("Wifi","Cellular")))')" = True ]; }
speed() { sed -n 's/^CFB_DEMO_SPEED=//p' /etc/cfb/demo.env 2>/dev/null | grep . || echo 1; }

# ---- test definitions: id | title | how (shown to the tester) | auto check (function, empty = manual)
declare -a T
t() { T+=("$1|$2|$3|$4"); }

suite_demo() {
  t D1 "Services running" "cfb-demo, cfb-maint and cfb-ground-local are active" chk_services_demo
  t D2 "Status snapshot is live" "/run/cfb/status.json is rewritten every second" chk_fresh
  t D3 "Aircraft data decoded" "Position source = Aircraft (ARINC 429 from the demo), position plausible" chk_arinc
  t D4 "Edge app loaded and signed" "pc12-ops 1.0.0 running (signature and ASCI verified)" chk_edge
  t D5 "Delivery to the ground" "Messages arrive in the ground service (rx.log grows) on the ground" chk_delivery
  t D6 "Box status page" "Open http://<box>:8080/ in a browser: phase, lights, links, events" chk_maint_page
  t D7 "Ground dashboard" "Open http://<box>:8090/?token=… : the box on the map, message list" chk_ground_page
  t D8 "Take-off: phase and radio inhibit" "Waits for 'Airborne' (≈ 6 min at speed 1); Wi-Fi link must be inhibited in the air" chk_airborne
  t D9 "Edge exceedance in flight" "Waits for the scripted ITT exceedance in cruise (≈ 17 min at speed 1)" chk_exceedance
  t D10 "Landing: queue uploads" "Waits for the landing (≈ 30 min at speed 1); queued flight data goes to the ground afterwards" chk_landing
  t D11 "Maintenance mode with token" "Wrong token rejected; right token switches maintenance mode on and off" chk_maint_mode
  t D12 "Watchdog restart" "cfbd is frozen (SIGSTOP); systemd must restart the service within 30 s" chk_watchdog
  t D13 "Support bundle" "cfb-support-bundle creates an archive" chk_bundle
}

suite_standalone() {
  t S1 "Services running" "cfbd, cfb-maint and cfb-ground-local are active" chk_services_standalone
  t S2 "Status snapshot is live" "/run/cfb/status.json is rewritten every second" chk_fresh
  t S3 "Hardware check" "cfb-verify-hardware: no FAIL" chk_verify
  t S4 "GNSS fix" "Antenna with sky view. Position source Gnss within 3 min" chk_gnss
  t S5 "On ground → link enabled" "Discretes 'on ground'; phase OnGround after ≈ 20 s, link allowed" chk_on_ground
  t S6 "Delivery to the ground" "Messages arrive in the local ground service" chk_delivery
  t S7 "Flight inhibit" "Discretes set to airborne (wow=0 eng=1): links inhibited within 10 s, then restored" chk_flight_inhibit
  t S8 "Box status page" "http://<box>:8080/ shows phase, position, links, events" chk_maint_page
  t S9 "Ground dashboard" "http://<box>:8090/?token=… shows the box on the map" chk_ground_page
  t S10 "Maintenance mode with token" "Wrong token rejected; right token switches maintenance mode" chk_maint_mode
  t S11 "Watchdog restart" "cfbd frozen; systemd restarts it within 30 s" chk_watchdog
  t S12 "Power cut" "Pull the power for 10 s, boot, run 'cfb-test --only S2,S6': queue restored, delivery continues (docs/10 T10)" ""
  t S13 "Support bundle" "cfb-support-bundle creates an archive" chk_bundle
}

suite_bench() {
  t T2 "GNSS input" "cfb-verify-hardware; position source Gnss outdoors (docs/10 T2)" chk_gnss
  t T3 "Tunnels up" "sudo wg show: recent handshake on wg-wifi and wg-cell" chk_wg
  t T4 "Bearer pinning" "ping -I 10.66.1.2 10.66.0.1 and -I 10.66.2.2; tcpdump per interface (docs/10 T4)" ""
  t T5 "No leak when a bearer dies" "Unplug the modem; ip route show table 102 = unreachable only (docs/10 T5)" ""
  t T6 "Start-up inhibit" "Restart cfbd: radios off at start, on after OnGround ≈ 20 s (docs/10 T6)" ""
  t T7 "Delivery + ack" "On the server: tail /var/lib/cfb-ground/rx.log (docs/10 T7)" ""
  t T8 "Link failover" "Wi-Fi AP off → cellular within 45 s; back on → Wi-Fi (docs/10 T8)" ""
  t T9 "Ground outage" "Stop cfb-ground 5 min: messages queue, all arrive after restart (docs/10 T9)" ""
  t T10 "Power cut" "Pull power, boot: queue restored (docs/10 T10)" ""
  t T11 "Flight inhibit" "wow=0 eng=1: Wi-Fi and WWAN off within 5 s (automatic part below; check nmcli radio too)" chk_flight_inhibit
  t T12 "Inhibit re-assert" "While airborne: nmcli radio wwan on → forced off within 60 s (docs/10 T12)" ""
  t T14 "Watchdog" "cfbd frozen → restart within ~10 s" chk_watchdog
  t T16 "Data usage" "1 h idle on 4G: note bytes/h (docs/10 T16)" ""
  t T17 "IMU live (portable kit)" "imu= samples, z ≈ −1 g flat (docs/10 T17)" ""
  t T19 "Radio switch (portable kit)" "Switch OFF → 4G inhibited, amber LED (docs/10 T19)" ""
  t T20 "Power fail (portable kit)" "Pull UPS input: POWER FAIL, clean power-off after 5 s (docs/10 T20)" ""
  t T25 "Status page" "Maintenance page shows all fields, refreshes (docs/10 T25)" chk_maint_page
  t T26 "Maintenance mode" "Wrong token rejected, right token switches (docs/10 T26)" chk_maint_mode
  t T28 "Page not reachable elsewhere" "From Wi-Fi / 4G / tunnel addresses: connection refused (docs/10 T28)" ""
}

suite_bringup() {
  t B1 "Module ID EEPROMs" "cfb-bringup eeprom (docs/20 §3 step 4)" chk_b_eeprom
  t B2 "HI-35990 loopback self-test" "cfb-bringup hi35990 (docs/20 §3 step 5)" chk_b_hi35990
  t B3 "ARINC words from a generator" "Generator on each input in turn: cfb-bringup hi35990 --expect <ch> (step 6)" ""
  t B4 "LTC3350 supercap controller" "cfb-bringup ltc3350 (step 8)" chk_b_ltc3350
  t B5 "CAN listen-only" "Analyser as the only other node: CFB receives, analyser sees ACK errors (step 9)" ""
  t B6 "Cellular enable + WoW interlock" "cfb-bringup cell; WoW = air keeps the modem off (step 10)" chk_b_cell
  t B7 "External watchdog" "cfb-bringup watchdog --seconds 20 (no reset while kicked); starve test by hand (step 11)" chk_b_wdt
  t B8 "Power interruption" "28 V off 200 ms: no reset; 60 s: orderly shutdown (step 12)" ""
  t B9 "Sensors and radios" "cfb-verify-hardware (steps 13–14)" chk_verify
}

# ---- automatic checks: print one line of evidence, return 0 = pass ---------
chk_services_demo() { systemctl is-active cfb-demo cfb-maint cfb-ground-local | tr '\n' ' '; systemctl -q is-active cfb-demo cfb-maint cfb-ground-local; }
chk_services_standalone() { systemctl is-active cfbd cfb-maint cfb-ground-local | tr '\n' ' '; systemctl -q is-active cfbd cfb-maint cfb-ground-local; }
chk_fresh() { wait_for 10 fresh && echo "status age ≤ 5 s, phase $(st phase)"; }
chk_arinc() { wait_for 60 is pos_source Aircraft || { echo "pos_source=$(st pos_source)"; return 1; }; echo "pos_source=Aircraft at $(st lat), $(st lon)"; }
chk_edge() { local a; a=$(st edge_apps); echo "$a"; echo "$a" | grep -q "running"; }
chk_delivery() { local f=/var/lib/cfb-ground/rx.log a; a=$(wc -l < $f 2>/dev/null || echo 0); wait_for 120 grew $f $a || { echo "rx.log did not grow in 120 s (link: $(st links.0.detail))"; return 1; }; echo "rx.log $(wc -l < $f) lines; last: $(tail -1 $f | cut -c1-90)"; }
chk_maint_page() { local h; h=$(curl -s -m 5 "http://$MAINT/") || { echo "no answer on $MAINT"; return 1; }; echo "$h" | grep -q "Recent events" && echo "page OK on http://$MAINT/ (phase $(st phase))"; }
chk_ground_page() { curl -s -m 5 "http://127.0.0.1:8090/?token=$(vtoken)" | grep -q "fleet" && echo "dashboard OK on :8090"; }
chk_airborne() { local n=$(( 900 / $(speed) + 60 )); wait_for $n is phase Airborne || { echo "not airborne within $n s"; return 1; }; sleep 3; links_inhibited && echo "Airborne, Wi-Fi link inhibited, queue $(st queue_messages) msgs"; }
chk_exceedance() { local n=$(( 1300 / $(speed) + 60 )); wait_for $n seen "EXC ITT_HIGH START" && echo "$(journalctl -u "$UNIT" -b -o cat | grep -m1 'EXC ITT_HIGH START')"; }
chk_landing() { local n=$(( 2100 / $(speed) + 120 )); wait_for $n seen "LANDING touchdown" || { echo "no landing within $n s"; return 1; }; wait_for 180 le queue_messages 2 && echo "landed; queue now $(st queue_messages) msgs (uploaded)"; }
chk_maint_mode() {
  local c; c=$(curl -s -o /dev/null -w '%{http_code}' -m 5 -d "on=1&token=wrong-token" "http://$MAINT/maint")
  [ "$c" = 403 ] || { echo "wrong token gave HTTP $c"; return 1; }
  curl -s -o /dev/null -m 5 -d "on=1&token=$(mtoken)" "http://$MAINT/maint"
  wait_for 10 is maintenance_mode True || { echo "maintenance mode did not switch on"; return 1; }
  curl -s -o /dev/null -m 5 -d "on=0&token=$(mtoken)" "http://$MAINT/maint"
  wait_for 10 is maintenance_mode False && echo "wrong token 403; on → True; off → False"
}
chk_watchdog() {
  local before pid; before=$(systemctl show -p NRestarts --value "$UNIT")
  pid=$(systemctl show -p MainPID --value "$UNIT"); pid=$(pgrep -P "$pid" -x cfbd || pidof cfbd)
  [ -n "$pid" ] || { echo "cfbd not running"; return 1; }
  kill -STOP $pid
  wait_for 40 restarted "$before" || { kill -CONT $pid; echo "no restart within 40 s"; return 1; }
  wait_for 30 fresh && echo "frozen cfbd restarted by the watchdog (restarts $before → $(systemctl show -p NRestarts --value "$UNIT")), status live again"
}
chk_bundle() { local o; o=$(cfb-support-bundle --since "1 hour ago" 2>/dev/null | head -1); [ -f "$o" ] && echo "$o"; }
chk_verify() { local o; o=$(cfb-verify-hardware 2>&1); echo "$o" | tail -1; ! echo "$o" | grep -q "FAIL"; }
chk_gnss() { wait_for 180 is pos_source Gnss && echo "GNSS fix $(st lat), $(st lon)"; }
chk_on_ground() { echo "wow=1 eng=0 maint=0 v=13.0" > /run/cfb/discretes; wait_for 40 is phase OnGround && echo "OnGround, link permitted=$(st links.0.permitted)"; }
chk_flight_inhibit() {
  local old r; old=$(cat /run/cfb/discretes)
  echo "wow=0 eng=1 maint=0 v=13.0" > /run/cfb/discretes
  if wait_for 15 links_inhibited; then echo "links inhibited (phase $(st phase))"; r=0; else echo "links still permitted after 15 s"; r=1; fi
  echo "$old" > /run/cfb/discretes; return $r
}
chk_wg() { wg show 2>/dev/null | grep -q "latest handshake" && wg show | grep -E "interface|latest handshake" | tr '\n' ' '; }
bringup() { systemctl stop cfbd cfb-demo 2>/dev/null; local o; o=$(cfb-bringup "$@" 2>&1); echo "$o" | grep -E "PASS|FAIL|WARN" | tr '\n' ';' | cut -c1-300; echo "$o" | grep -q "== OK"; }
chk_b_eeprom() { bringup eeprom; }
chk_b_hi35990() { bringup hi35990 --seconds 3; }
chk_b_ltc3350() { bringup ltc3350; }
chk_b_cell() { bringup cell; }
chk_b_wdt() { bringup watchdog --seconds 20; }

case "$SUITE" in
  demo) suite_demo;; standalone) suite_standalone;; bench) suite_bench;; bringup) suite_bringup;;
  *) echo "unknown suite $SUITE"; exit 2;;
esac
if [ "$LIST" = 1 ]; then for x in "${T[@]}"; do IFS='|' read -r id ti how fn <<< "$x"; printf '%-4s %-38s %s%s\n' "$id" "$ti" "$how" "${fn:+  [auto]}"; done; exit 0; fi
[ "$(id -u)" = 0 ] || { echo "run as root (sudo cfb-test)"; exit 1; }

HOST=$(hostname); STAMP=$(date -u +%Y%m%dT%H%M%SZ)
DIR=/data/cfb/test-reports; mkdir -p "$DIR"; REP=$DIR/$HOST-$SUITE-$STAMP.md
OPER=${SUDO_USER:-root}
if [ "$AUTO" = 0 ]; then read -r -p "Tester name [$OPER]: " x; OPER=${x:-$OPER}; fi
{
  echo "# CFB test report – suite $SUITE"
  echo
  echo "| Item | Value |"; echo "|---|---|"
  echo "| Date (UTC) | $STAMP |"
  echo "| Tester | $OPER |"
  echo "| Host / board | $HOST / $(tr -d '\0' < /proc/device-tree/model 2>/dev/null || uname -m) |"
  echo "| Board serial | $(tr -d '\0' < /proc/device-tree/serial-number 2>/dev/null || echo n/a) |"
  echo "| Software | $(/usr/local/bin/cfbd --version 2>/dev/null) |"
  echo "| Release | $(head -1 /usr/local/share/cfb/VERSION 2>/dev/null || echo dev build) |"
  echo "| Mode | $(cat /etc/cfb/mode 2>/dev/null) |"
  echo "| Config SHA-256 | $(sha256sum /etc/cfb/cfb.toml 2>/dev/null | cut -c1-16)… |"
  echo
  echo "| Test | Title | Result | Evidence / note |"; echo "|---|---|---|---|"
} > "$REP"

P=0; F=0; S=0
printf "${B}CFB guided test – suite %s – %d tests${N}\n" "$SUITE" "${#T[@]}"
for x in "${T[@]}"; do
  IFS='|' read -r id ti how fn <<< "$x"
  [ -n "$ONLY" ] && [[ "$ONLY" != *",$id,"* ]] && continue
  printf "\n${B}%s  %s${N}\n    %s\n" "$id" "$ti" "$how"
  res=""; ev=""
  if [ -n "$fn" ]; then
    printf "    checking ...\r"
    out=$($fn 2>&1); rc=$?
    ev=$(printf '%s' "$out" | tr '\n' ' ' | sed 's/|/\//g' | cut -c1-400)
    if [ "$rc" = 0 ]; then res=PASS; else res=FAIL; fi
  fi
  if [ -n "$res" ]; then
    [ "$res" = PASS ] && printf "    ${G}PASS${N} %s\n" "$ev" || printf "    ${R}FAIL${N} %s\n" "$ev"
  fi
  if [ "$AUTO" = 0 ]; then
    if [ -z "$res" ]; then
      while :; do read -r -p "    result [p]ass [f]ail [s]kip: " a; case "$a" in p) res=PASS; break;; f) res=FAIL; break;; s) res=SKIP; break;; esac; done
    fi
    read -r -p "    note (Enter = none): " note
    [ -n "$note" ] && ev="${ev:+$ev; }${note//|//}"
  elif [ -z "$res" ]; then res=SKIP; ev="manual test (run without --auto)"; fi
  case "$res" in PASS) P=$((P+1));; FAIL) F=$((F+1));; *) S=$((S+1));; esac
  echo "| $id | $ti | **$res** | ${ev:-–} |" >> "$REP"
done
{
  echo
  echo "Result: $P pass, $F fail, $S skipped."
  echo
  echo "Support bundle for this run: \`sudo cfb-support-bundle\` (quote its SHA-256 here)."
} >> "$REP"
SUM=$(sha256sum "$REP" | cut -d' ' -f1)
printf "\n${B}%d pass, %d fail, %d skipped${N}\nReport: %s\nSHA-256: %s\n" $P $F $S "$REP" "$SUM"
[ "$F" = 0 ]
