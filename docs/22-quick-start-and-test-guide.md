# 22 – Quick Start and Test Guide

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

From an empty SD card to a running, tested box in about 15 minutes. One
command installs a verified release; a guided test run checks it and
writes a report. Four modes, from "no hardware at all" to the full bench:

| Mode | You need | What runs | Tests |
|---|---|---|---|
| **demo** | Raspberry Pi 5 (or any 64-bit Linux PC / VM) | Simulated PC-12 flight → the real `cfbd` → ground service and dashboards on the same machine | `cfb-test` suite D (13 tests, all automatic) |
| **standalone** | Pi 5 + GNSS receiver (docs/14) | Real sensors, ground service on the Pi; no server, no WireGuard | suite S (13 tests) |
| **bench** | Pi 5 + GNSS + 4G modem + a small server | Wi-Fi + 4G through WireGuard to your ground server | suite T (docs/10) |
| **portable** | bench + portable kit (IMU, baro, switch, UPS) | as bench, plus kit sensors | suite T incl. T17–T24 |

The integrated unit (CFB-HW-100) is brought up with suite B
(`cfb-test --suite bringup`, docs/20 §3).

Demo and standalone use **simulated or uncertified data**: they test the
software chain and the hardware basics, not avionics, not the aircraft.

## 1. Prepare the Pi (all modes)

1. Raspberry Pi Imager → **Raspberry Pi OS Lite (64-bit)**. In the
   settings: host name (e.g. `cfb-01`), user and password, SSH on,
   Wi-Fi only if you will not use the radio-inhibit tests (bench mode
   switches Wi-Fi off in "flight": use Ethernet for SSH there).
2. Boot, then `ssh <user>@cfb-01.local`.
3. `sudo apt update && sudo apt full-upgrade -y`, reboot.

## 2. Demo mode: everything without hardware

```sh
curl -fsSL https://raw.githubusercontent.com/lucadesimoni/connected-flight/main/scripts/get-cfb.sh | sudo sh -s -- --mode demo
```

The script downloads the latest release for the CPU (aarch64 or x86_64),
checks it against `SHA256SUMS` (and the signed build provenance if the
GitHub CLI is logged in), unpacks it to `/opt/cfb/<version>` and installs.
At the end it prints the two addresses:

| Page | Address | Shows |
|---|---|---|
| Box status page | `http://<box>:8080/` | Phase, position and its source, altitude, engine, status lights, faults, links, queue, edge apps, OTA, update gate, **last 40 events**; JSON at `/status.json`; maintenance mode and install confirm (token) |
| Ground dashboard | `http://<box>:8090/?token=…` | The box on a map, every message received, edge events, files |

A demo flight takes 35 minutes: 2 min parked, engine start, taxi,
take-off from Buochs (LSZC), climb to FL115, cruise with a scripted ITT
exceedance, descent, landing, shutdown; then it repeats. Watch it:

```sh
journalctl -fu cfb-demo          # the box's own log, live
echo CFB_DEMO_SPEED=10 | sudo tee /etc/cfb/demo.env && sudo systemctl restart cfb-demo   # 10x faster
```

What you should see: `phase OnGround` → link enabled → position
messages at the ground; `Airborne` → Wi-Fi link **inhibited**, messages
queue; `EXC ITT_HIGH START/END` from the edge app; `LANDING` → link
enabled, the queued flight data arrives at the ground; `SUM` flight
summary.

Then run the guided test (about 35 minutes at speed 1, 5 at speed 10):

```sh
sudo cfb-test
```

## 3. Standalone mode: real sensors, no server

Connect the GNSS receiver (docs/14 §2: UART on GPIO14/15, 38400 baud) and
put the antenna where it sees the sky.

```sh
curl -fsSL https://raw.githubusercontent.com/lucadesimoni/connected-flight/main/scripts/get-cfb.sh | sudo sh -s -- --mode standalone
sudo cfb-verify-hardware        # every FAIL line says what to check
sudo cfb-test
```

The discretes start as "unknown" (`/run/cfb/discretes`); `cfb-test` sets
"on ground" (test S5) and "airborne" (test S7) itself and restores them.
By hand:

```sh
echo "wow=1 eng=0 maint=0 v=13.0" | sudo tee /run/cfb/discretes   # on ground
echo "wow=0 eng=1 maint=0 v=13.0" | sudo tee /run/cfb/discretes   # airborne: links inhibited
```

## 4. Bench and portable mode

Needs the WireGuard keys and a ground server: docs/10 §2. Install with
`--mode bench` or `--mode portable`, then follow docs/10 §2.2 from the
`setup-networkmanager.sh` line, and run `sudo cfb-test` (suite T: the
automatic tests run themselves, the others show the docs/10 step and ask
for the result).

## 5. The guided test run (`cfb-test`)

```sh
sudo cfb-test                      # suite of the installed mode
sudo cfb-test --list               # what will be tested
sudo cfb-test --auto               # automatic tests only, no questions (CI, soak)
sudo cfb-test --only D8,D10        # selected tests
sudo cfb-test --suite bringup      # integrated unit, docs/20 §3
```

For each test it shows what is tested, runs the automatic check where
there is one and prints PASS/FAIL with the evidence (values read from the
box), or asks pass / fail / skip for manual steps; a note can be added
to every test. The report goes to `/data/cfb/test-reports/` as Markdown
with date, tester, board serial, software version and commit, release,
mode and configuration hash, one row per test with its evidence, and the
report's SHA-256. Exit status 0 only if nothing failed.

## 6. Logs and the support bundle

| What | Where |
|---|---|
| Box log, live | `journalctl -fu cfbd` (demo: `cfb-demo`) |
| Previous boot (power-cut and watchdog tests) | `journalctl -u cfbd -b -1`; logs are kept across reboots, capped at 200 MB (`os/systemd/journald-cfb.conf`) |
| Status, once per second | `/run/cfb/status.json`, or `http://<box>:8080/status.json` |
| Received on the ground | `/var/lib/cfb-ground/rx.log` (demo / standalone) or on your server |
| Test reports | `/data/cfb/test-reports/` |
| Installed release | `/opt/cfb/current/VERSION` and `INSTALLED` (archive SHA-256, provenance), `cfbd --version` |

When something fails, or to hand a test campaign over:

```sh
sudo cfb-support-bundle            # -> /data/cfb/support/cfb-support-<host>-<UTC>.tar.gz + SHA-256
```

It holds the logs of the last 7 days of every CFB service (and
NetworkManager / ModemManager), kernel log, warnings, status snapshot,
configuration **without** keys and tokens, versions and binary hashes,
power/thermal state, hardware check, radio, modem, WireGuard (no private
keys), routing, disk, and the test reports.

## 7. Updating, switching mode, removing

* **Update:** run the same `get-cfb.sh` line again (optionally
  `--version vX.Y.Z`). Files in `/etc/cfb` are kept.
* **Other mode:** `sudo rm /etc/cfb/cfb.toml /etc/cfb/maint.env` and run
  the line with the new `--mode` (the configuration of the new mode is
  installed only when none exists).
* **Without internet on the Pi:** download the archive and `SHA256SUMS`
  from the release page, copy both to the Pi, then
  `sudo sh get-cfb.sh --file cfb-vX.Y.Z-aarch64-linux.tar.gz --mode demo`.
* **From source** (developers): `cargo build --release`, then
  `sudo scripts/install-box.sh --mode demo` in the repository.
* **Remove:** `sudo systemctl disable --now cfbd cfb-demo cfb-maint cfb-ground-local`,
  then delete `/etc/cfb`, `/etc/cfb-ground`, `/data/cfb`, `/opt/cfb`,
  `/usr/local/bin/cfb*`.

## 8. Notes

* Demo and standalone open the box page (8080) and the ground dashboard
  (8090) on the local network; actions need the maintenance token, the
  dashboard needs the view token. Bench, portable and the aircraft bind
  the box page to the maintenance Ethernet address only (docs/13).
* The demo signs its edge app with a key generated on this box
  (`/etc/cfb/demo-release.key`), never with a release key.
* The repository is public while it is; if it is made private, the
  install line needs a token: `curl … -H "Authorization: Bearer $GH_TOKEN" …/contents/scripts/get-cfb.sh` and
  `GH_TOKEN=… sh -s -- …` (the script then downloads through the API).
