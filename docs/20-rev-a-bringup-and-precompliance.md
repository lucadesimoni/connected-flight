# 20 – Rev A Bring-up, EMI and Thermal Pre-compliance

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

The path from the blueprint (docs/19) to a board that has run the
production drivers on real chips and has seen a spectrum analyser and a
climatic chamber, **before** the formal DO-160G campaign. External
requests (ICDs, quotes, DOA and test lab) are in docs/21.

Status December 2026: nothing below has been built or measured. The
tools exist in the repository and run against simulated chips in CI;
their first real run is step 2 of section 3.

---

## 1. Order of work and gates

| Gate | Done when | Evidence |
|---|---|---|
| G1 Schematic freeze | Every ◐ in docs/19 resolved or accepted with a reason (section 2); design review held | Review record, schematic rev A PDF, BOM rev A |
| G2 Layout review | EMI layout rules (section 2.3) checked; DFM by the PCB house | Layout review record, Gerbers |
| G3 Bring-up | All steps of section 3 PASS on 2 boards | `cfb-bringup` / `cfb-verify-hardware` logs |
| G4 EMI pre-scan | Section 4: conducted and radiated scans with ≥ 6 dB margin to the Category M line, transmitters off and on | Scan plots, setup photos |
| G5 Thermal pre-test | Section 5: cold start, hot operating, soak without throttling | `cfb-thermal-soak` CSV, thermocouple log |
| G6 Rev B freeze | Findings of G3–G5 fixed | Change list rev A → B |
| G7 Formal DO-160G | At an accredited lab on the production-equivalent unit (docs/21 §5) | Lab report = qualification evidence for the OEM's DO |

Two boards of rev A are the minimum: one stays on the bench for software,
one goes through EMI and the chamber.

## 2. Schematic freeze (G1)

### 2.1 ◐ items: research status (December 2026)

Checked against the manufacturers' published data; links in docs/19 §14
and below. "Confirm" items need the current PDF revision open at the
design review, nothing more.

| docs/19 item | Finding | Status |
|---|---|---|
| U1 LM74700-Q1 ideal diode | 3.2–65 V operating, 3.9 V start-up, −65 V reverse rating, 80 µA Iq (TI SNOSD17G); LM74700D-Q1 is the newer SOIC-8 variant with higher absolute maximum | ✔ |
| U6/U7 TPS62130A-Q1 | 3–17 V in, 0.9–6 V out, 3 A, −40…+125 °C junction, AEC-Q100, QFN 3 × 3 (TI SLVSCC2E); order code TPS62130AQRGTRQ1 is the "A" part | ✔ (switching ≈ 2.5 MHz: include in the EMI frequency plan, section 4.3) |
| U8 TPS3431-Q1 timeout | t_WD(ms) = 77.4 × C_CWD(nF) + 55 (TPS3431 datasheet, Equation 1; CWD 100 pF–1 µF, C0G recommended). For ≈ 10 s: **130 nF C0G** → 10.1 s; E12 fallback 120 nF → 9.3 s | ◐ confirm the Q1 equation (SNVSB67A) at review |
| U10 NEO-F10N temperature | −40…+85 °C operating and storage (u-blox product summary, distributor data) | ✔ |
| Eaton HV1020-2R7106-R | Exact part page not found; family and sibling HV1030-2R7106-R: −40…+65 °C, extended to +85 °C with linear derating to 2.3 V | ◐ part; ✔ rating class. At 4 × 2.7 V the bank is **not** derated: keep it ≤ 65 °C (section 5) |
| U21 ADuM141E | 150 Mbps, 13 ns max propagation at 5 V, AEC-Q100, 125 °C max; do not confuse with ADuM141ES (aerospace variant, different insulation rating) | ✔ / minimum temperature ◐ |
| ISO1212 discrete inputs | Dual channel, −40…+125 °C, 2.5 kVrms, 9–300 V inputs with external resistors (TI SLLSEY7G, Feb 2025) | ✔ |
| U24 ISO1410 | Half-duplex isolated RS-485, 500 kbps, 5 kVrms (TI SLLSF22H); DE tied low keeps the driver off | ✔ / temperature range ◐ |
| U22 MCP2518FD listen-only | Listen-only is a hardware operating mode (passive: no ACK, no error frames, no transmitted bits); Linux selects it with `ip link set can0 type can bitrate … listen-only on` (mcp251xfd driver) | ✔ function; test in section 3 step 9 |
| Intel I210-IT | Industrial-temperature grade of the I210 family (I210-AT is 0–70 °C); field reports of packet loss near 70 °C ambient / 85 °C case without a heat path | ◐ heat path: thermal pad to the lid, measure in section 5 |
| X20 ACLK oscillator | Any 1.000 MHz CMOS oscillator inside ±0.1 % (HI-35990 requirement); a ±50 ppm part has 20 × margin | ✔ requirement; part ◐ |
| CM5 order code CM5104032 and connector 10164227-1001A1RLF | Confirm against the Raspberry Pi CM5 datasheet ordering table and the CM5 IO Board design files at review | ◐ |
| J2/J3 D38999 inserts, TNC bulkheads, M12 | Only the connector supplier's drawings settle these (docs/21 §3 RFQ) | ◐ until quoted |
| Mass ≈ 0.8 kg | From CAD | ◐ |

### 2.2 Review checklist

* Every aircraft-side signal crosses an isolation barrier; no driver
  fitted on any bus (HW-01): HI-35990 has no TX pins; CAN TXD tied
  recessive **and** listen-only; ISO1410 DE to GND; no RS-232 driver.
* `WoW_ground` AND `cell_enable` gate both `W_DISABLE#` and
  `FULL_CARD_POWER_OFF#` (HW-02); `cell_enable` has a pull-down so a
  CM5 in reset means modem off.
* TPS3431 `RESET` → CM5 `RUN_PG`; WDI on GPIO20 with a pull-down; the
  watchdog enable (`SET`/`EN` pin per datasheet) not left floating.
* LTC3350 strapping: CAP_SLCT for 4 cells, RT/RTST and RSNSC values
  written into `[supercap]` of the type profile (rt_over_rtst,
  rsnsc_ohm); PFI threshold above the LM5146 minimum input.
* HI-35990: 40 kΩ series resistors per input (the `-40` part), MR pulled
  inactive, ACLK 1 MHz, SPI ≤ 7.6 MHz (SCK period ≥ 130 ns; the driver
  uses 2 MHz).
* Module ID EEPROM per module on I²C0, write-protect strap set.
* Test points: every rail, ACLK, SPI0 (CS0/CS1, SCK, MOSI, MISO), I²C0,
  WDI, RESET, `cell_enable`, `W_DISABLE#`, PPS.
* Current-limit header or 0 Ω link per rail for bring-up (section 3
  step 1).

### 2.3 EMI layout rules (checked at G2)

Emission is the largest technical risk of this box (fast SoC, LPDDR4X,
PCIe, Ethernet, four DC/DCs, three radios). Rules for layout:

1. Continuous ground plane under every high-speed net; no plane split
   under the CM5 connectors, the I210 or the modem.
2. The 28 V input filter (common-mode choke + X/Y capacitors) sits at
   J1, inside the enclosure, with the shield bonded 360° at the
   connector shell. No unfiltered wire runs across the board.
3. DC/DC hot loops minimal (input caps at the FETs); LM5146 switching
   frequency at 440 kHz and synchronised if two are fitted; TPS62130
   inductors shielded.
4. The 1 MHz ACLK and the 25 MHz I210 clock with series termination,
   short, over ground.
5. Ethernet magnetics and the M12 shield bonded to chassis; Bob Smith
   termination to chassis via HV capacitor.
6. RF coax pigtails from module to bulkhead TNC as short as possible; no
   RF cable over the SoC.
7. Lid with EMI gasket; seam spacing < λ/20 at 6 GHz (≈ 2.5 mm) or a
   continuous gasket.

## 3. Rev A bring-up procedure (G3)

Tools: `cfb-bringup` (`crates/cfbd/src/bin/cfb-bringup.rs`) runs the
**production drivers** against the chips, one item at a time, with
PASS / WARN / FAIL per check and exit status 1 on any FAIL;
`scripts/verify-hardware.sh` (installed as `cfb-verify-hardware`) checks
kernel drivers, serial ports, IIO sensors and radios;
`scripts/install-box.sh` installs both. Stop the services first:
`systemctl stop cfbd cfb-io`.

Bench equipment: lab supply 0–35 V / 5 A with current limit, DMM,
4-channel oscilloscope, ARINC 429 generator (any bench test set or a
second CFB-capable interface), USB-CAN analyser, GNSS antenna with sky
view or repeater, thermocouple logger.

| Step | Action | Pass criterion |
|---|---|---|
| 0 | Visual, then resistance of every rail to ground with the board unpowered | No short; values match the reference board |
| 1 | 28 V at 100 mA limit, rails linked one by one | 5V0, 3V3, 3V8 within ±3 %; input current as calculated without CM5 |
| 2 | Reverse polarity −28 V for 10 s; then 36 V for 1 s | No damage, no current (LM74700); surge stopper limits |
| 3 | CM5 fitted, boot from eMMC with the CFB image | Boots; `cfb-verify-hardware` platform section PASS |
| 4 | `cfb-bringup eeprom` | Every module EEPROM listed; blank parts programmed with `cfb-module-id write` and read back |
| 5 | `cfb-bringup hi35990 --dev /dev/spidev0.0` | Master reset, control registers, **loopback test word on all 8 receivers** PASS |
| 6 | ARINC generator on each input in turn, 100 kbit/s then 12.5 kbit/s (`--low`), `--expect <ch>` | Words and labels on the right channel only; no full-FIFO warning at four buses at maximum rate |
| 7 | Generator on all four high-speed inputs at maximum rate, `cfb-io` + `cfb-a429-survey` | 0 parity errors, rates as generated |
| 8 | `cfb-bringup ltc3350` with `[supercap]` filled in | Read-back of cap_esr_per; VIN, die temperature plausible; after the first test (minutes) capacitance and ESR within the bank's data, no finding |
| 9 | CAN: USB-CAN analyser is the **only** other node and sends frames | CFB receives them (`candump`), **analyser reports ACK errors** = CFB does not acknowledge (listen-only and HW-01 proven) |
| 10 | `cfb-bringup cell`; measure modem rail and `W_DISABLE#`; then WoW input to "air" | Rail follows `cell_enable`; with WoW = air the modem stays off whatever `cell_enable` says (HW-02) |
| 11 | `cfb-bringup watchdog --seconds 30 --starve` | No reset while kicked; reset within ≈ 10 s after the last kick |
| 12 | Power interruption: 28 V off for 200 ms, then off for 60 s | 200 ms: no reset, no data loss; 60 s: orderly shutdown on the bank, queue intact after restart |
| 13 | GNSS, PPS, IMU, barometer: `cfb-verify-hardware` | Fix, PPS edges on GPIO18, IIO devices present and plausible |
| 14 | Radios one at a time, then all: Wi-Fi AP, 4G/5G, Iridium | Attach / register; Iridium SBD test message delivered to `cfb-ground` |
| 15 | End-to-end: `cfbd` with the type profile, `scripts/loadtest.sh` | Load-test criteria of docs/17 met on the CM5 |

Record per step: board serial, date, operator, tool output (redirect to
a file), measured values. Any FAIL becomes a rev B change or a recorded
deviation.

## 4. EMI pre-compliance (G4)

### 4.1 Target

DO-160G Section 21, **Category M** (docs/02 §4): conducted emissions on
power and interconnecting cables, radiated emissions from the unit and
its cabling. From the published summaries of Section 21:

* conducted emissions: current probe on each power lead and cable
  bundle, **5 cm** from the unit, **150 kHz – 152 MHz**;
* radiated emissions: **100 MHz – 6 GHz**, linearly polarised antenna,
  anechoic (semi-anechoic) or reverberation chamber;
* resolution bandwidth for Category M/H notches: 100 kHz from
  400–960 MHz, 1 MHz from 960 MHz–6 GHz; a low-noise preamplifier is
  recommended in the notches instead of narrow bandwidths.

The limit lines themselves are in the RTCA / EUROCAE text (DO-160G /
ED-14G), which must be bought (rtca.org, eurocae.net); copy the
Category M lines into the analyser as limit tables. Pre-compliance
target: **≥ 6 dB margin** everywhere, ≥ 10 dB in the receiver notches.

### 4.2 Setup (rented or in-house)

* Ground-plane bench (copper or aluminium), unit bonded to it as in the
  installation, interconnecting cables run along the plane 5 cm above it
  (DO-160G test set-up; confirm lengths and heights in the purchased
  text).
* Two LISNs (DO-160 style 5 µH) on +28 V and return; power from a
  battery or linear supply to keep the supply's own noise out.
* Spectrum analyser or EMI receiver to 6 GHz with peak / quasi-peak /
  average detectors, preamplifier, current probe (10 kHz–200 MHz),
  biconical / log-periodic and horn antennas (or a pre-compliance
  antenna set), near-field probe set for debugging.
* Ambient scan first with the unit off: everything above the ambient is
  the unit.

### 4.3 Operating modes scanned

1. Idle, all radios off (only SoC, RAM, DC/DCs, Ethernet link up).
2. Worst-case software load: `cfb-thermal-soak --load` (runs
   `cfb-loadgen` into `cfbd`: maximum ARINC rate, all edge rules).
3. Each transmitter on in turn (4G/5G, Wi-Fi, Iridium): Section 21
   addresses unwanted emissions; the in-band transmit signal itself is
   excluded and handled by the radio's own approval and the aircraft
   EMI test (4.5).
4. Supercap charging (after a power interruption): the LTC3350 step-down
   at full charge current.

### 4.4 Frequencies to watch

| Band | Receiver at risk | Possible source in the box |
|---|---|---|
| 108–118 MHz | VOR / LOC | DC/DC harmonics, SoC clocks, Ethernet |
| 118–137 MHz | VHF COM | same; most-complained band in GA |
| 329–335 MHz | Glideslope | DDR/PCIe spread, USB |
| 960–1215 MHz | DME, transponder 1030/1090 MHz, ADS-B | SoC, LPDDR4X, modem |
| 1164–1189 MHz | GPS L5 / Galileo E5a | LPDDR4X harmonics, USB 3 |
| 1559–1610 MHz | GPS L1 / Galileo E1 | USB 3 (5 Gbit/s spread), HDMI not fitted, eMMC |
| 1616–1626.5 MHz | Iridium (own and aircraft) | same as L1 |
| 2400–2483.5 / 5150–5850 MHz | Wi-Fi (own AP) | – |

Switching frequencies to place: LM5146 at 440 kHz and harmonics; the
TPS62130 at ≈ 2.5 MHz; HI-35990 ACLK 1 MHz; I210 25 MHz; CM5 crystals.
Disable unused interfaces in the device tree (HDMI, unused USB 3 port,
display, camera) — less emission for free.

### 4.5 Intentional transmitters on the aircraft

The box carries transmitters inside the aircraft, so the OEM's DO will
also want an aircraft-level radio-frequency compatibility check (the
ED-130A / DO-307A approach for transmitting PEDs, and a ground EMI test
with every aircraft receiver monitored while each CFB transmitter
transmits). Plan that test into the first installation (docs/07) rather
than the bench.

### 4.6 If it fails

In this order, cheapest first: disable the interface; add or fix ground
stitching at the noisy area; ferrite / common-mode choke on the cable;
input filter values; lid gasket and seam; spread-spectrum on the
SoC/DDR clock where the firmware allows; layout change in rev B.

## 5. Thermal pre-test (G5)

### 5.1 Limits that drive the design

| Part | Limit | Consequence |
|---|---|---|
| CM5 | −20…+85 °C (no −40 °C CM5 published) | Cold start below −20 °C needs the cold-start inhibit and pre-heat of docs/19 §9.3 |
| EDLC bank (Eaton HV) | +65 °C at 2.7 V/cell, +85 °C only derated to 2.3 V | Bank in the coolest corner, away from SoC and modem |
| Quectel EG25-G / RM520N-GL | module's operating range per its hardware design guide | Heat path to the lid |
| Intel I210-IT | industrial; field reports of trouble near 70 °C ambient | Thermal pad to lid |
| HI-35990 (T grade) | −55…+125 °C | Uncritical |

### 5.2 Procedure

Thermocouples on: CM5 SoC shield, modem case, EDLC bank, LTC3350,
LM5146 FETs, I210, enclosure inside air, lid outside. Unit closed, as
installed (mounting tray, no forced air unless the installation has it).

1. **Cold start**: soak unpowered 2 h at −20 °C (then at the target
   minimum of the chosen DO-160G category with the cold-start concept
   active); power on; time to service; `cfb-bringup` items all PASS.
2. **Hot operating**: step to the category's operating high temperature,
   `cfb-thermal-soak --load --minutes 240`, transmitters cycling.
   Pass: no throttling (the script fails on `get_throttled` bits 2/18),
   EDLC ≤ 60 °C (5 °C margin), every part below its limit.
3. **Short-time high** (DO-160G Section 4 short-time operating high):
   same criteria for the specified duration.
4. **Temperature variation** (Section 5 category B): run 2 cycles with
   the soak script running, look for resets and link drops.
5. Repeat step 2 at reduced pressure (Section 4 altitude) if the
   installation zone is unpressurised; in the Pilatus launch types the
   unit sits in the pressurised cabin (docs/19 §11, "Cabin" row).

`cfb-thermal-soak` (`scripts/thermal-soak.sh`) writes a CSV every
interval: SoC temperature, `vcgencmd get_throttled`, ARM clock, load,
modem temperature (Quectel `AT+QTEMP`, if `CFB_MODEM_AT` names the AT
port) and LTC3350 die temperature (while `cfbd` is stopped). Merge it
with the thermocouple logger by UTC time.

## 6. What goes to the OEM

From this document: rev A/B bring-up records, EMI pre-scan plots and
fixes, thermal pre-test data. They are engineering evidence, not
qualification evidence; they make the formal DO-160G run at the
accredited lab (G7) a confirmation instead of a discovery.
