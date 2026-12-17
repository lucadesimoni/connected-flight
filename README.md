# Connected Flight Box (CFB)

**© 2026 Outthinkx by Luca De Simoni. All rights reserved.** Proprietary
software, **not open source**. The code is publicly visible for viewing
only; no licence to use, copy, modify or install it is granted without a
written agreement with Outthinkx. See
[LICENSE](LICENSE) and [NOTICE.md](NOTICE.md). Licensing: outthinkx@gmail.com

A low-power connectivity unit for **EASA CS-23 aeroplanes** (Level 1–4). It
sends data **in flight over satcom** and **on ground over LTE/5G or Wi-Fi**,
and is designed to be installed as a **minor change** with **DAL D
field-loadable software**.

* **Launch types:** Pilatus **PC-12 NG / NGX**, **PC-12 PRO** and **PC-24**,
  each with a complete type profile, edge app and compatibility check
  ([docs/07](docs/07-aircraft-installation.md)). The same box and software
  fit any CS-23 type through a type profile.
* **Platform:** any 64-bit Linux board with standard interfaces; reference
  hardware **Raspberry Pi 5** (bench, portable kit) and **Compute Module 5**
  (integrated unit) ([docs/18](docs/18-portability.md)).

* **Modular:** a base unit (CM5, power, discretes, Wi-Fi) plus plug-in
  modules:
  * **ARINC 429** receiver (2 or 4 channels, receive only);
  * **reference sensors** (own GNSS and accelerometer);
  * **4G or 5G** cellular;
  * optional **satcom** (Iridium, LEO).

  One software build adapts to whichever modules are fitted.
* **Aircraft data plus own reference:** position, speed and altitude come
  from the aircraft over ARINC 429. When that source is lost, the box's own
  GNSS takes over, and while both work they are cross-checked. The
  accelerometer detects a running engine from vibration and flags hard
  landings and turbulence for maintenance.
* **Live in flight, the rest on ground:** Starlink/LEO and Iridium in flight,
  5G and Wi-Fi on ground. UDP runs inside one WireGuard tunnel per bearer,
  and the ground acks every frame end to end.
* **Edge apps:** signed, sandboxed rule packages run on board:
  exceedances, engine trend, flight summary. They send results instead of
  raw data.
* **Safety by hardware:** receive-only, isolated avionics interfaces, and a
  WoW-driven hardware interlock that holds the cellular modem off in flight.
  Because of that, software updates stay low-risk and cheap to approve.
* **Low data cost:** a 30-byte binary position report (JSON would be ~150 B),
  priority queues, and a per-flight satcom byte budget. Bulk data waits for a
  free ground link and uploads automatically after landing.
* **Small:** one ~600 KB Rust binary, no async runtime, <64 MB memory cap,
  ~4–6 W for the whole box.
* **Safe OTA updates:**
  * The ground announces a package; the box downloads it on ground (and,
    if configured, in flight over Starlink) and verifies it.
  * RAUC A/B slots, an Ed25519-signed manifest, and an Approved Software
    Configuration Index (ASCI).
  * It installs only when parked, engine off and confirmed by a technician.
    The reboot waits until it is safe, and rollback is automatic.
* **One software for all CS-23 types:** the aircraft-specific values are in a
  signed type profile; `cfbd --check` proves a profile provides every
  parameter its edge apps read.

> **Status:** engineering prototype. The core logic is tested and the
> certification strategy is documented. Still to do: hardware qualification
> and the approval itself. See *Status* below.

## Try it

On a Raspberry Pi 5 (or any Debian/Ubuntu machine), no aircraft hardware needed:

```sh
curl -fsSL https://raw.githubusercontent.com/lucadesimoni/connected-flight/main/scripts/get-cfb.sh | sudo sh
sudo cfb-test
```

This installs the latest release in demo mode (a synthetic PC-12 flight
every 35 minutes), the box page on port 8080 and the ground dashboard on
port 8090. Details and the other modes: [docs/22](docs/22-quick-start-and-test-guide.md).

## Documentation

Index with reading paths per role, conventions and glossary:
[docs/README.md](docs/README.md).

| Doc | Content |
|---|---|
| [01 System overview](docs/01-system-overview.md) | Purpose, context, design principles |
| [02 Certification strategy](docs/02-certification-basis.md) | Approval route, CS-23 compliance matrix, FHA, DAL D, DO-160G, security |
| [03 Hardware](docs/03-hardware.md) | Pi 5 vs CM5, carrier block diagram, RF interlock, power budget, BOM |
| [04 Software architecture](docs/04-software-architecture.md) | Stack, HLR table with traceability to tests, phase logic, data efficiency |
| [05 Update process](docs/05-update-process.md) | Release, signing, ASCI, OTA download/verify/install, A/B rollback, records |
| [06 Edge apps](docs/06-edge-apps.md) | In-box computing: containment argument, rule packages, release |
| [07 Aircraft installation](docs/07-aircraft-installation.md) | Aircraft classes, launch types PC-12 NG/NGX, PC-12 PRO, PC-24 with compatibility matrix, data access, antennas, adding a type |
| [08 Avionics data access](docs/08-avionics-data-access.md) | Honeywell, Garmin and other avionics: data paths, maintenance ports, QARs, legal limits, competitors |
| [09 Ownership & commercialisation](docs/09-ownership-and-commercialisation.md) | IP protection, employment check, trademarks, business models, company setup |
| [10 Bench & portable test](docs/10-bench-and-portable-test.md) | Pi 5 + Wi-Fi + 4G + WireGuard setup, tests T1–T31, rules for carrying it as a portable device |
| [11 Hardware components](docs/11-hardware-components.md) | Parts for the portable unit and the integrated (certifiable) unit, power, cost, sequence |
| [12 Architecture & long-term support](docs/12-architecture-and-extension.md) | Layers, extension points, compatibility rules, quality gates, release/support model |
| [13 Security & robustness review](docs/13-security-review.md) | Attack surface, findings and fixes, accepted risks, open items |
| [14 Portable kit parts (verified)](docs/14-portable-kit-bom.md) | Exact parts, compatibility evidence, pin plan, power budget, integration path (same chips) |
| [15 OEM route](docs/15-oem-certification-and-production.md) | Certification by the OEM's DO, production by its PO, deliverables, production options, licence/escrow |
| [16 Interface control (ICD)](docs/16-interface-control.md) | Electrical, RF, data and software interfaces of the integrated unit |
| [17 Load test](docs/17-load-test.md) | Bus, edge and burst load test: method, results, findings, rerun on the target |
| [18 Portability](docs/18-portability.md) | Hardware platforms and aircraft types: what is portable, how to port a board or add a type |
| [19 Hardware blueprint](docs/19-hardware-blueprint.md) | Integrated unit build specification: researched part numbers, power tree, CM5 pin plan, connector pinouts, BOM, qualification path |
| [20 Rev A bring-up and pre-compliance](docs/20-rev-a-bringup-and-precompliance.md) | Schematic-freeze checklist, bring-up procedure with `cfb-bringup`, EMI and thermal pre-tests |
| [21 External requests](docs/21-external-requests.md) | Pilatus ARINC data request, RFQ texts, DOA partner and DO-160G lab shortlist |
| [22 Quick start and test guide](docs/22-quick-start-and-test-guide.md) | One-line install (demo, standalone, bench, portable), dashboards, logs, support bundle, guided tests `cfb-test` |
| [cert/](docs/cert/README.md) | Drafts: FHA, PSAC, SDP, SVP, SCMP, SQAP (inputs for the OEM's DO) |

## Repository layout

```
crates/cfb-core     decisions, no I/O (the DAL D part): arinc429, gnss, imu, reference,
                    modules, phase, link, queue, frame, edge, ota, update, status, sbd,
                    datalog, config
crates/cfb-drivers  hardware/network I/O: LinkDriver trait (UDP/WireGuard, Iridium SBD),
                    IIO accelerometer/barometer, NMEA serial, discretes, LEDs
crates/cfbd         daemon (1 Hz loop), OTA executor, simulator; bins:
                      cfb-io          I/O adapter (GNSS, IIO sensors, discretes)
                      cfb-release     signing (keys, manifests, ASCI)
                      cfb-replay      edge apps over existing flight logs, on the ground
                      cfb-a429-survey bench check of an ARINC label table
                      cfb-loadgen     load generator (docs/17)
                      cfb-module-id   program / read / scan module ID EEPROMs
crates/cfb-ground   reference ground service: receiver, SQLite store, web view, SBD webhook
crates/cfb-maint    maintenance page (separate process)
config/types/       aircraft type profiles: launch types Pilatus PC-12 NG/NGX, PC-12 PRO, PC-24
config/apps/        edge app packages: pc12/, pc24/ (launch types), turboprop/, jet/ (examples)
config/*.toml       generic examples: cfb.toml (full build), cfb-minimal.toml (no ARINC),
                    cfb-turboprop-example.toml, cfb-jet-example.toml,
                    cfb-bench-pi5.toml, cfb-portable-pi5.toml (reference hardware)
os/boards/rpi5/     board-specific files of the reference platform (device tree, pins)
os/systemd, os/rauc, os/net, os/udev, os/polkit, os/yocto
                    services, A/B update, networking, image (board-independent)
ground/             ground server installation (WireGuard hub, cfb-ground, OTA HTTP)
scripts/            check.sh (quality gate), doccheck.py, evidence.py, sci.py,
                    loadtest.sh, verify-hardware.sh, installers, make-wg.sh
docs/               engineering and certification documents (index: docs/README.md)
```

## Build and run

```sh
scripts/check.sh                              # the quality gate (same as CI)
cargo test                                    # 156 tests, HLR-traced
cargo run --release --bin cfbd -- --config config/cfb.toml --simulate
cargo run --release --bin cfbd -- --config config/cfb.toml --simulate --hard-landing
cargo run --release --bin cfbd -- --config config/cfb-minimal.toml --simulate
cargo run --release --bin cfbd -- --config config/cfb-turboprop-example.toml --simulate --apps config/apps/turboprop

# launch types: compatibility check, then a simulated flight
cargo run --release --bin cfbd -- --config config/types/pilatus-pc12-ng-ngx.toml --apps config/apps/pc12 --check
cargo run --release --bin cfbd -- --config config/types/pilatus-pc12-pro.toml --apps config/apps/pc12 --simulate
cargo run --release --bin cfbd -- --config config/types/pilatus-pc24.toml --apps config/apps/pc24 --simulate
```

The turboprop example run shows the full chain:

```
[   520s] EDGE tprop-ops|TREND ENG_CRUISE n=121 torque=85.0,itt=720.0,ng=97.0,...
[   605s] EDGE tprop-ops|EXC ITT_HIGH START itt>800.0 val=812.0
[   613s] EDGE tprop-ops|EXC ITT_HIGH END dur=13s peak=812.0
[   700s] OTA download over LeoSat (in flight: download only, install on ground)
[   722s] OTA Verified CFB-SW-0100 0.2.0
[  1811s] EDGE tprop-ops|SUM block=29min flight=25min dist=60NM max_alt=8700ft ...
[  1851s] OTA Installing CFB-SW-0100 0.2.0           <- parked, engine off, confirmed
[  1881s] OTA reboot into new slot (simulated)
LeoSat: 69 frames, 2479 bytes
```

Bench test of the real transport (UDP, acks, uplink):

```sh
cfb-ground --listen 127.0.0.1:7400 --announce-ota
cfbd --config <config with [transport] pointing at 127.0.0.1:7400> < inputs
```

The simulator generates the raw inputs the real I/O service would deliver:
ARINC 429 words, NMEA sentences, 100 Hz accelerometer samples, discretes
and link state. The scripted leg covers parking, taxi, takeoff, cruise with
an ARINC outage and a turbulence encounter, landing, taxi-in, shutdown and
maintenance mode:

```
modules: base, arinc429, gnss, imu, wifi, cellular_5g, iridium
[    10s] REF position=Aircraft engine=OwnImu      <- engine detected from vibration
[   189s] phase OnGround -> Unknown                <- takeoff roll: cellular off
[   201s] phase Unknown -> Airborne
[   902s] REF position=OwnGnss engine=OwnImu      <- ARINC lost: own GNSS takes over
[  1001s] REF position=Aircraft engine=OwnImu
[  1200s] TURBULENCE ADVISORY nz 0.94/2.21 at Some((47.500076, 8.600063)) 8500ft
[  1730s] LANDING touchdown nz_max 1.44
[  1730s] queued flight data file (8 x 32 KiB) for ground upload
[  1860s] update gate: OPEN (ready to load software)
ARINC 429: 10800 words, 0 parity errors, 0 unknown labels
Cellular: 11 frames, 262401 bytes
Iridium: 28 frames, 893 bytes
```

To cross-compile for the Pi (aarch64), use
`cargo build --release --target aarch64-unknown-linux-gnu` with a cross
linker, or build natively on the Pi. CI also builds natively on arm64.

Release signing (development keys only; production keys belong on a token):

```sh
cfb-release keygen release.key            # prints the public key for cfb.toml
cfb-release sign   release.key manifest.toml
cfb-release verify <pubkey-hex> manifest.toml
```

## Status

| Area | State |
|---|---|
| Core logic (phase, links, queue, framing, update gate) | Done, unit-tested |
| Launch type profiles PC-12 NG/NGX, PC-12 PRO, PC-24 + edge apps, `cfbd --check` | Done; checked and simulated in CI. ARINC labels and limits are placeholders until the Pilatus ICD and AFM data |
| Load test (bus maximum, 128 rules, bursts, link outage) | Done on a dev machine (docs/17); rerun on the Pi with `scripts/loadtest.sh` |
| Consistency of docs, links, file references, type-profile tests | Checked automatically (`scripts/doccheck.py`) |
| ARINC 429 decoder, own GNSS (NMEA), IMU processing, reference selection, module checks | Done, unit-tested |
| Daemon loop, simulation, systemd/watchdog, queue persistence | Done |
| Release signing tool | Done |
| `cfb-io` adapters: GNSS UART, IMU and barometer via IIO, discretes via gpiod | Done; tested with fakes, on hardware per docs/10 |
| ARINC 429 receiver driver (Holt HI-3593, SPI) with start-up self-test | Done; tested against an emulated chip; **on hardware: T29–T30** |
| Module ID EEPROMs: record format, reader, production tool `cfb-module-id` | Done; tested with fake sysfs; **on hardware: T31** |
| Iridium Certus | Covered as an IP bearer (terminal on Ethernet, WireGuard tunnel `wg-iri`); no terminal-specific control driver needed |
| Base board and module PCBs | **To do** |
| Air-ground transport (UDP per bearer, acks, retry, link health), reference ground service | Done, tested on localhost |
| Edge app runtime + rule packages (exceedance, trend, summary) | Done, unit-tested |
| OTA state machine + executor (curl, verify, rauc, deferred reboot) | Done; tested in simulation; real RAUC/curl on target to do |
| Bench networking: WireGuard per bearer, policy routing, NetworkManager, RF inhibit commands, cfb-io, installers | Done; chain tested on localhost; **on a real Pi 5: to test (docs/10)** |
| Portable kit software: IMU + barometer (IIO), radio switch, power-fail shutdown, status LEDs, Iridium SBD driver, device-tree/udev files | Done; tested with fake sensors/modem; **on hardware: docs/10 T17–T24** |
| Ground service: SQLite store with dedup, web view with map, JSON API, Iridium SBD webhook | Done; tested end-to-end on localhost |
| Maintenance page (separate process, token-protected actions) | Done; tested end-to-end |
| Security/robustness review (6 findings fixed), robustness test suite | Done (docs/13) |
| Certification evidence in CI (trace matrix, SCI); plan drafts (docs/cert) | Done; plans need the DOA partner |
| RAUC A/B system image (Yocto Scarthgap, os/yocto) | **Written, not yet built** (needs a build machine) |
| Ground service for production: user accounts, retention, alerting, file reassembly | Done (PBKDF2 users with viewer/admin roles, retention, exec alerting, SHA-256-verified file reassembly) |
| Starlink terminal installation approval per type | **To do** (outside the box) |
| Yocto/Buildroot image, secure boot, dm-verity | **To do** (RAUC + units provided) |
| Carrier board, enclosure, DO-160G tests | **To do**; prepared: schematic-freeze checklist, bring-up tool `cfb-bringup`, EMI/thermal pre-test plan and `cfb-thermal-soak` (docs/20) |
| One-line install, demo flight without hardware, dashboards, persistent logs, support bundle, guided tests (`cfb-test`) | Done; demo suite D1–D13 passes in a clean systemd container (docs/22) |
| Pilatus ARINC data, supplier quotes, DOA partner, DO-160G lab | **To do by the owner**; request texts and shortlists ready (docs/21) |
| PSAC / SDP / SVP / SCMP / SQAP, FHA sign-off, approval | **To do** with your DOA |
