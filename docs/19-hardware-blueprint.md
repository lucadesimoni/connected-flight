# 19 – Hardware Blueprint: Integrated Unit CFB-HW-100

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

This is the build specification for the installed (certifiable) unit: every
board, every active part by manufacturer part number, the power tree with
values, the CM5 pin plan, connector pinouts, antennas, mechanics, the bill
of materials and the qualification path. It supersedes the "example" parts
in docs/03 and docs/11 §B where they differ (section 2 lists the
differences). The portable kit stays in docs/14.

Launch types are the Pilatus PC-12 NG / NGX, PC-12 PRO and PC-24 (docs/07);
all three have 28 V DC systems, pressurised cabins and ARINC 429 sources.
Nothing in the hardware is type-specific; the type profile
(`config/types/`) and the installation drawing are.

**Verification legend.** ✔ = checked against the manufacturer's (or an
authorised distributor's) published data in December 2026, source in
section 14. ◐ = plausible from the data family but **must be confirmed on
the current datasheet revision before schematic freeze**. Nothing here has
been built or measured yet; values are design values.

---

## 1. Top-level hardware requirements

| ID | Requirement | Satisfied by |
|---|---|---|
| HW-01 | No electrical path by which the unit can drive any avionics bus or discrete | Receive-only parts (HI-35990 has **no transmit output**: no TX pins, its internal test register feeds only the receivers in loopback ✔, CAN TXD tied recessive, no RS-232/422 driver fitted), galvanic isolation on every aircraft signal |
| HW-02 | Cellular transmitter off in flight independent of software | 74LVC1G08 AND of `WoW_ground` and `cell_enable` driving the modem's `W_DISABLE#` and `FULL_CARD_POWER_OFF#` |
| HW-03 | 28 V and 14 V DC aircraft systems, DO-160G Sec. 16 (normal, abnormal, surges, dropouts) and Sec. 17 (spikes) | Section 4 power tree |
| HW-04 | Clean shutdown and final queue snapshot on power loss, no lithium cells | 4-cell supercapacitor bank with LTC3350, `PWR_FAIL#` to the CM5 |
| HW-05 | Hang → reset independent of the SoC | External watchdog TPS3431 (timeout type; TPS3430 if a window is wanted ◐) on the CM5 `RUN_PG` / reset, kicked by `cfbd` |
| HW-06 | Modules detected and checked against the installed configuration | 24AA02E48 ID EEPROM per module (record format docs/16 §3) |
| HW-07 | Operating temperature of the installation zone (to be fixed per DO-160G category) | Parts −40 °C rated except the CM5 (−20 °C) → cold-start inhibit and self-heat (section 9.3) |
| HW-08 | Conduction-cooled, no fan; mass ≤ 0.9 kg without antennas | Section 9 |
| HW-09 | Interfaces per docs/16 (J1–J8) | Section 7 |

## 2. Corrections to earlier documents (found by this research)

| Earlier statement | Finding | Change |
|---|---|---|
| ARINC receiver "HI-3593-class, external line driver not fitted" (docs/03, docs/11, docs/16) | The HI-3593 has **two receivers and one transmitter with on-chip line driver and ±5 V converter** ✔. "Receive only" would then rest on not routing the TX pins. | Production uses the **HI-35990**: eight receive channels, **no digital transmitter output** (ordering table "N", TX1/TX0 pins absent) ✔. The HI-3593 stays for the bench (Holt ADK-3593 evaluation board). Both have drivers (`a429_hi3593`, `a429_hi35990`). |
| "Quectel EG25-G … M.2 key-B" (docs/03, docs/11 §B) | EG25-G exists as **LGA** and **Mini PCIe**, not M.2 ✔ | 4G build: **EG25-G LGA soldered** on the cellular module (better under vibration than any socket). 5G build: **RM520N-GL**, M.2 key-B ✔, screwed and staked. |
| CM5 "check the temperature grade" | Standard CM5 is rated **−20 °C to +85 °C** ✔; no −40 °C CM5 variant was published at the time of writing (one exists for the CM4) ✔ | Cold-start inhibit and pre-heat (section 9.3); revisit if an extended-temperature CM5 appears. |
| Barometer as altitude source | All three launch types are **pressurised**: an internal barometer measures **cabin** altitude | Barometer optional; on pressurised types it is recorded as cabin altitude only, never as aircraft altitude. Aircraft altitude comes from the ADC/ADAHRS over ARINC 429 or from GNSS. |
| "MIL-DTL-38999 13-35 shell" for J1 | Insert arrangement 13-35 has **22 size-22D contacts** ✔ | J1 pinout in section 7 uses 12 of 22, 10 spare. |

## 3. Architecture

```
            ┌──────────────────────────── Enclosure (machined 6061-T6, 180 × 120 × 50 mm) ─────────────────────────────┐
 J1 28 V ──▶│ BASE CARRIER (8-layer, 1.6 mm)                                                                              │
 discretes  │  Power: LM74700-Q1 ▶ LTC4380 ▶ LTC3350 (4 × 10 F) ▶ LM5146-Q1 5 V/6 A ▶ CM5                               │
            │         └▶ LM5146-Q1 #2 12 V/2 A (only with Certus 9770)                                                     │
            │  Discretes: 4 × ISO1212 channels (WoW, ENG, MAINT, SPARE) ── WoW_ground ─┐                                  │
            │  RF interlock: 74LVC1G08 ◀── cell_enable (GPIO23) ◀──────────────────────┘ ──▶ W_DISABLE#, FCPO# to M3     │
            │  CM5 (2 × Amphenol 10164227-1001A1RLF), TPS3431 watchdog, TCA9534 I/O expander, LEDs, annunciator FET       │
            │  Ethernet: CM5 GbE MDI ▶ magnetics ▶ J3 (maintenance) ;  PCIe ▶ I210-IT ▶ magnetics ▶ J4 (LEO terminal)    │
            │                                                                                                              │
            │  B2B slots (Samtec ERM8/ERF8, 0.8 mm, keyed):  M1 ─ M2 ─ M3 ─ M4                                             │
            └──┬────────────────┬──────────────────────┬────────────────────────┬────────────────────────────────────────┘
               │                │                      │                        │
        M1 REFERENCE      M2 AVIONICS RX          M3 CELLULAR              M4 SATCOM
        NEO-F10N GNSS     HI-35990 (8 × A429 RX)  EG25-G LGA (4G)  or      Iridium 9603N (SBD)  or
        ISM330DHCX IMU    MCP2518FD + ISO1042-Q1  RM520N-GL M.2 (5G)       Iridium Certus 9770
        BMP390 (opt.)     ISO1410 RS-422 RX       nano-SIM + MFF2 eSIM     (MMCX / U.FL → J8)
        → J5 GNSS         isolated ±, ADuM digital → J6/J7 cellular
                          isolators, → J2
```

Every module carries a 24AA02E48 on the module I²C bus (I²C0, GPIO0/1) and a
`PRESENT#` pin to the I/O expander. The installed configuration's
`[modules]` and the EEPROM scan (`CFB_MODULE_EEPROMS`) must agree or the
module is disabled (`cfb-core::modules`).

## 4. Power tree (base carrier)

```
J1-A/B 28 V (14 V) ─ F1 ─ TVS1 ─ Q1/Q2 ideal diode ─ Q3 surge stopper ─┬─ VBUS_PROT (9…33 V)
                    (PTC/  SMDJ   LM74700-Q1          LTC4380-2 (28 V   │
                     fuse) 40CA   + 2 × N-FET          clamp)           │
                                                                        ▼
                         LTC3350 backup controller ── 4 × 10 F / 2.7 V EDLC in series (≈ 2.5 F, ≤ 10.8 V)
                                    │ VOUT (holds ≥ 9 V for ≥ 5 s at 10 W)
                                    ├──▶ LM5146-Q1 buck  → 5V0 / 6 A  → CM5, modem (3V8 LDO/buck), USB, logic
                                    ├──▶ LM5146-Q1 buck  → 12V0 / 2 A → Certus 9770 only (DNP otherwise)
                                    └──▶ PGOOD/PFO → PWR_FAIL# (GPIO6, active low)
5V0 ─▶ TPS62130-Q1 → 3V3 / 3 A (isolated-side DC/DC inputs, sensors, logic)  ◐
5V0 ─▶ TPS62130-Q1 → 3V8 / 3 A (EG25-G VBAT, 2 A burst capable)               ◐
```

| Ref | Part | Data used | Status |
|---|---|---|---|
| F1 | Littelfuse 0466003.NR (3 A, 1206) or resettable PTC | Board-level protection behind the aircraft CB | ◐ |
| TVS1 | Littelfuse SMDJ40CA (bidirectional, 3000 W) | Clamps DO-160G Sec. 17 spikes ahead of the ideal diode | ◐ |
| U1 | TI **LM74700-Q1** ideal-diode controller + 2 × 60 V N-MOSFET (e.g. Nexperia BUK9Y12-60E) | Reverse-polarity, low drop instead of a Schottky; 3.2–65 V operating, 3.9 V start-up, −65 V reverse ✔ (SNOSD17G) | ✔ / FET ◐ |
| U2 | ADI **LTC4380-2** surge stopper (28 V gate clamp variant) | 4–72 V operation, 8 µA, AEC-Q100, reverse input protection to −60 V ✔ | ✔ |
| U3 | ADI **LTC3350** supercapacitor backup controller, QFN-38 5 × 7 mm | VIN 4.5–35 V, 1–4 caps in series, ≤ 5 V per cap, balancing, I²C health monitor ✔ | ✔ |
| C-bank | 4 × 10 F / 2.7 V EDLC, −40 °C rated (e.g. Eaton HV1020-2R7106-R, ◐) | 0.5 · 2.5 F · (10.8² − 9²) V² ≈ 45 J usable above 9 V → ≥ 4.5 s at 10 W; below 9 V the buck still runs down to 5.5 V input (≈ 108 J total) | ◐ part, ✔ arithmetic |
| U4/U5 | TI **LM5146-Q1** 100 V synchronous buck controller, VQFN-20 | 5.5–100 V input, 0.8–60 V out, AEC-Q100, −40…+125 °C ✔; switching frequency set to 440 kHz (outside 108–137 MHz VHF and L-band harmonics plan, EMI design note) | ✔ part, ◐ frequency plan |
| U6/U7 | TI **TPS62130A-Q1** (3 A step-down) | 3V3 and 3V8 rails; 3–17 V in, 0.9–6 V out, −40…+125 °C junction, AEC-Q100, ≈ 2.5 MHz switching (EMI plan, docs/20 §4.4) ✔ | ✔ |
| U8 | TI **TPS3431-Q1** watchdog | WDI from GPIO20, timeout set by CWD capacitor: t(ms) = 77.4 × C(nF) + 55 → **130 nF C0G ≈ 10.1 s**; RESET → CM5 `RUN_PG` | ◐ (equation from the TPS3431 datasheet; confirm on the Q1 revision) |

**Why the backup sits before the 5 V buck.** The LTC3350 stores energy at
up to 10.8 V instead of 5 V, i.e. more than four times the energy for the
same capacitance, and the same buck keeps regulating while the bank
discharges. Its 35 V input limit is protected by the LTC4380 clamp.

**14 V aircraft.** Same tree; the LTC4380 clamp variant and the UVLO divider
are the only differences (`-1` 12 V variant), selected by BOM option.

**Power budget.** As docs/03: ≈ 4–6 W typical, ≈ 15 W peak (≈ 25 W peak with
Certus 9770 transmitting). At 28 V ≈ 0.2 A typical, 0.6 A peak (0.9 A with
Certus). Aircraft CB 3 A.

## 5. Compute and CM5 pin plan

| Item | Part | Data | Status |
|---|---|---|---|
| Compute | Raspberry Pi **CM5**, wireless, 4 GB RAM, 32 GB eMMC (order code CM5104032) | BCM2712, up to 30 GPIO, up to 5 × UART / I²C / SPI ✔; −20…+85 °C ✔ | ✔ / order code ◐ |
| Board-to-board | 2 × Amphenol BergStak **10164227-1001A1RLF** (100-pos, 0.4 mm, 1.5 mm stack) | Carrier-side receptacles used by CM5 carriers; pins 1–100 / 101–200 ✔ | ✔ (confirm against CM5 IO Board datasheet) |
| Retention | 4 × M2.5 standoffs + screws, thread-locked; module corners staked after inspection | Vibration (DO-160G Sec. 8) | design |
| RTC backup | CM5 `VBAT` from a 0.1 F supercap (no coin cell); time set from GNSS at boot | No lithium in the box (HW-04) | design |

GPIO plan (BCM numbers), as `os/boards/cm5-hw100/config.txt.snippet`. It **keeps the portable kit's assignments** except GPIO23 (radio switch sense on the kit, `cell_enable` output here)
(`os/boards/rpi5/config.txt.snippet`, `os/systemd/io.env`) so configuration
and software carry over unchanged:

| GPIO | Function | Direction | Software |
|---|---|---|---|
| 0 / 1 | I²C0: module ID EEPROMs (24AA02E48 on each module), TCA9534 expander | I²C | `CFB_MODULE_EEPROMS`, `cfb-module-id` |
| 2 / 3 | I²C1: ISM330DHCX 0x6a, BMP390 0x77, LTC3350 0x09 | I²C | IIO (`CFB_IMU_IIO`, `CFB_BARO_IIO`) |
| 4 / 5 | UART2: RS-422 RX (GPIO5 only; GPIO4 TX **not connected**) | in | engine monitor input |
| 6 | `PWR_FAIL#` from LTC3350 (low = input power lost) | in | `pfail` |
| 7 | SPI0 CE1 → MCP2518FD (CAN) | out | `mcp251xfd` kernel driver |
| 8 | SPI0 CE0 → HI-35990 (ARINC 429) | out | `CFB_A429_SPI` |
| 9 / 10 / 11 | SPI0 MISO / MOSI / SCLK (≤ 2 MHz, through ADuM isolator) | – | – |
| 12 / 13 | UART4 TX / RX → Iridium 9603N or Certus 9770 UART_A | out/in | `link_sbd` |
| 14 / 15 | UART0 TX / RX → NEO-F10N | out/in | `CFB_GNSS=/dev/ttyAMA0` |
| 16 | MCP2518FD INT# | in | kernel driver |
| 17 / 27 / 22 | LED green / amber / red | out | `gpio-led` |
| 18 | GNSS time pulse (1PPS) | in | `pps-gpio` overlay |
| 19 | Spare discrete (J1-J) | in | `CFB_GPIO` |
| 20 | Watchdog WDI → TPS3431 | out | open item (section 13) |
| 21 | Annunciator output "CFB FAULT" (via isolated open-drain, J1-L) | out | status |
| 23 | `cell_enable` → 74LVC1G08 input B | out | open item (section 13) |
| 24 | WoW (ground = 1 after isolation) | in | `wow` |
| 25 | Engine running (oil-pressure switch) | in | `eng` |
| 26 | Maintenance mode key | in | `maint` |

TCA9534 (I²C0, 0x20): Iridium `ON/OFF`, Iridium `NET_AVAIL`, modem
`RESET#`, modem `STATUS`, `PRESENT#` of M1–M4. Slow lines only.

USB: CM5 USB 3.0 port 1 → M3 (modem); port 2 → spare (DNP, test point).
PCIe Gen 2 ×1 → Intel **I210-IT** (industrial temperature GbE controller) →
J4 for the LEO terminal, physically separate from the maintenance port J3
(no switch IC; no shared broadcast domain).

## 6. Modules

### 6.1 M1 – Reference sensor (standard)

| Ref | Part | Data | Status |
|---|---|---|---|
| U10 | u-blox **NEO-F10N** (L1/L5), 12.2 × 16.0 mm, NEO pin-compatible | 1 UART, configurable time pulse 0.25 Hz–10 MHz, EXTINT ✔; −40…+85 °C ✔ | ✔ |
| | LNA bias: 5 V via current-limited switch (TI TPS2553, 100 mA) + bias-T; antenna short/open detection to ADC | Active aviation antenna supply | ◐ |
| U11 | ST **ISM330DHCX** 6-axis IMU, ±16 g / ±4000 dps | −40…+105 °C ✔, I²C/SPI | ✔ |
| U12 | Bosch **BMP390** (optional, unpressurised types only; cabin altitude on pressurised types) | Full accuracy 0…+65 °C, operation −40…+85 °C ✔ | ✔ |
| U13 | Microchip **24AA02E48** ID EEPROM | 2 kbit, lower 128 bytes writable (CFBM record), upper half write-protected with EUI-48 ✔ | ✔ |

The IMU sits at the module's centre, the module is screwed to the base
carrier at four points next to the tray mounting bosses; the axis label on
the lid matches `[imu] axes` (docs/07).

### 6.2 M2 – Avionics receive (option)

| Ref | Part | Data | Status |
|---|---|---|---|
| U20 | Holt **HI-35990PSTF-40**: octal ARINC 429 receiver, SPI, 24-pin wide SOIC, −55…+125 °C, `-40` inputs with external 40 kΩ series resistors (for lightning protection circuitry); industrial alternative HI-35990PSIF-40 (−40…+85 °C) | 8 receivers, **4-word FIFO per channel**, 16-label filter per channel, no digital transmitter ✔; 3.3 V or 5 V; SPI mode 0, SCK period ≥ 130 ns; ±30 V common mode ✔ (Holt DS35980 Rev. New, 08/2022); lightning levels per Holt AN-300 ◐ | ✔ |
| | Bench alternative: Holt HI-3593 (2 RX + 1 TX, 3.3 V, on-chip ±5 V, 1 MHz ACLK ±1 %) ✔ on the ADK-3593 board | Existing driver `cfb-drivers::a429_hi3593` | ✔ |
| X20 | 1.000 MHz oscillator, ±50 ppm (ACLK; datasheet: 1 MHz ±0.1 %, 60/40 duty) ✔ | ARINC timing reference | ◐ part |
| U21 | ADI **ADuM141E** (or ADuM3151) digital isolator for SPI + isolated DC/DC (ADI ADuM5020) | Galvanic isolation of the ARINC side (HW-01); ADuM141E: 150 Mbps, AEC-Q100, up to 125 °C ✔ (not the ADuM141ES aerospace variant) | ✔ / ADuM5020 ◐ |
| U22 | Microchip **MCP2518FD** CAN FD controller (SPI) | Listen-only operating mode (passive: no ACK, no error frames), set by the Linux mcp251xfd driver with `listen-only on`; proven by docs/20 §3 step 9 | ✔ |
| U23 | TI **ISO1042-Q1** isolated CAN FD transceiver, SOIC-8 (DWV) | ±70 V bus fault protection, ±30 V common mode, −40…+125 °C ✔; **TXD strapped recessive** on the isolated side | ✔ |
| U24 | TI **ISO1410** isolated RS-422/485 transceiver, driver enable **tied off**, DE pin to GND | Receive only; half-duplex 500 kbps, 5 kVrms ✔ (SLLSF22H) | ✔ / temperature ◐ |
| U25 | 24AA02E48 | Module ID | ✔ |

The 4-word FIFO is the design constraint: `cfb-io` polls every 2 ms and loads each channel's configured labels (≤ 16) into the chip, so only wanted words are stored (a channel with more labels accepts all; full-FIFO events are counted and reported).

Channel allocation: ARINC 429 RX 1–8 on J2 (docs/16 lists RX 1–4; the
four additional channels are spare pins on the 15-35 insert). Each input
pair: 0 Ω option, Holt-recommended series resistors per AN-303, TVS
per the lightning waveform set chosen for the installation zone.

### 6.3 M3 – Cellular (standard)

| Ref | Part | Data | Status |
|---|---|---|---|
| U30 | Quectel **EG25-G** LGA (LTE Cat 4, global bands), 29.0 × 32.0 × 2.4 mm | Extended −40…+85 °C; normal operation −35…+75 °C ✔ | ✔ |
| or U31 | Quectel **RM520N-GL** 5G, M.2 key-B 30 × 52 mm, 3.135–4.4 V | Operation −30…+75 °C, extended −40…+85 °C ✔ | ✔ |
| U32 | Nano-SIM holder with lid lock + MFF2 eSIM footprint | Operator profile per customer | design |
| U33 | **74LVC1G08** AND gate (on the base carrier, not on the module) | `W_DISABLE#` = `WoW_ground AND cell_enable`; `FULL_CARD_POWER_OFF#` same net | ✔ (generic logic) |
| U34 | 24AA02E48 | Module ID | ✔ |

RF: two U.FL → internal semi-rigid/low-loss pigtails → TNC bulkheads J6
(main) and J7 (diversity).

### 6.4 M4 – Satcom (option)

| Ref | Part | Data | Status |
|---|---|---|---|
| U40 | **Iridium 9603N** SBD, 31.5 × 29.6 × 8.1 mm, 11.4 g | 5.0 V ±0.5 V, ripple < 40 mV pp, TX peak 1.3 A (design for 1.5 A bursts), −40…+85 °C; user connector Samtec ST4-10-2.50-L-D-P-TR, RF U.FL-R-SMT-1 ✔ | ✔ |
| or U41 | **Iridium Certus 9770** (Certus 100, IP), 140 × 60 × 16 mm, 185 g | 12 V ±2.5 V, 1.5 A max, four UARTs (A: command, B: data), 50-pin header, MMCX RF, needs external passive antenna and RF protection on the host ✔ | ✔ |
| | Hold-up for TX bursts: 2 × 470 µF polymer on the 5 V satcom rail | 9603N burst droop limit | ◐ |
| U42 | 24AA02E48 | Module ID | ✔ |

## 7. External connectors

All circular connectors are **MIL-DTL-38999 Series III**, wall-mount
receptacles, crimp contacts, on the box face; mating plugs are in the
harness kit. Exact part numbers ◐ against the connector supplier's current
catalogue; the arrangements are from the MIL specification.

| Ref | Part (box side) | Arrangement | Use |
|---|---|---|---|
| J1 | **D38999/20WC35PN** ✔ | Shell 13, insert 13-35, 22 × size-22D pins ✔ | Power, discretes, annunciator |
| J2 | D38999/20WD35PN ◐ | Shell 15, insert 15-35, 37 × size-22D | ARINC 429 RX 1–8, RS-422 RX, RS-232 RX, CAN |
| J3 | D38999/20WB98SN ◐ or M12 X-coded with cap | – | Maintenance Ethernet (covered, keyed) |
| J4 | M12 X-coded | – | LEO terminal Ethernet (option) |
| J5 | TNC female bulkhead | 50 Ω | GNSS (5 V bias out) |
| J6 / J7 | TNC female bulkhead | 50 Ω | Cellular main / diversity |
| J8 | TNC female bulkhead | 50 Ω | Iridium |

**J1 pinout** (13-35; contact letters per MIL-DTL-38999 13-35 arrangement):

| Pin | Signal | Notes |
|---|---|---|
| A | +28 V / +14 V in | 22D contact rated 5 A; 3 A CB in the aircraft |
| B | +28 V / +14 V in | paralleled with A |
| C, D | Power return | |
| E | Chassis / shield | Bonded to the enclosure at the connector |
| F | WoW (ground = on ground) | ISO1212 channel 1, strap for 28 V/open |
| G | Engine running | ISO1212 channel 2 |
| H | Maintenance key | ISO1212 channel 3 |
| J | Spare discrete | ISO1212 channel 4 |
| K | Discrete return | Isolated |
| L | Annunciator "CFB FAULT" | Isolated open-drain, 28 V / 100 mA, to a dedicated lamp only |
| M | Annunciator return | |
| N–Z (10) | Spare | Not connected |

**J2 pinout** (15-35, 37 contacts): A429 RX1–RX8 A/B (16), shields via
backshell; RS-422 RX ± (2); RS-232 RX + GND (2); CAN H / L / GND (3);
isolated ground (1); 13 spare. Detailed letter assignment on drawing
CFB-HW-100-ICD-J2 (to be drawn with the connector supplier's insert map).

Discrete input parts: TI **ISO1212** isolated 24 V digital input receivers
(current-limited, 2 channels each, 2 ICs) ◐; strap per input selects
ground/open or 28 V/open.

## 8. Antennas (per installation, not in the box)

| Function | Part (example, approved) | Approval data | Status |
|---|---|---|---|
| GNSS + Iridium (one antenna) | **Sensor Systems S67-1575-160** (GPS WAAS LPV active + passive Iridium) | TSO-C159d and TSO-C190, Iridium compatible equipment ✔ | ✔ |
| Iridium (alternative) | **Thales Comant CI 490-501-1** (Iridium TNC + non-WAAS GPS BNC, ARINC 743A footprint) | TSO-C159d, DO-160G ✔ | ✔ |
| Cellular | **Comant CI 150-301** blade, TNC | TSO-C74d and DO-160G for the transponder function; cellular bands 700–2700 MHz covered, VSWR ≤ 2.8:1 ✔ | ✔ — cellular use is a **non-TSO function**: needs installation-level EMC/intermod analysis |
| Cellular + Iridium (alternative) | Sensor Systems S65-5366-738 (dual Iridium / LTE 700–2700 MHz) | TSO-C159d, DO-160D/G ✔ | ✔ / connector type ◐ |
| Wi-Fi (ground only) | Internal antenna behind a composite panel, or the CM5 U.FL to a bulkhead | – | per installation |

On PC-12 / PC-24 the existing GNSS antennas belong to the certified
navigation installation; the CFB uses **its own** antenna (S67-1575-160
covers GNSS and Iridium with one hole in the top fuselage). A splitter on a
navigation antenna is not proposed.

## 9. Mechanics and thermal

### 9.1 Enclosure

* Machined 6061-T6 aluminium, chromate conversion coat (MIL-DTL-5541
  Class 3) inside for bonding, paint outside; 180 × 120 × 50 mm envelope
  (docs/16).
* Lid with conductive gasket (EMI); all connectors on one face; bonding
  stud.
* Board stack: base carrier on six bosses; modules on 8–10 mm board-to-board
  connectors with two screws each, staked after inspection.
* Mass estimate: enclosure 420 g, boards and parts 220 g, connectors 120 g,
  supercaps 40 g → **≈ 0.80 kg** (Certus 9770 build: ≈ 1.0 kg). ◐ by CAD.

### 9.2 Cooling

Conduction only: CM5 SoC → 1.5 mm gap pad (≥ 6 W/m·K) → aluminium pedestal
in the lid; modem and buck controllers to the base plate; base plate to the
tray. Design point: 6 W continuous with the CPU capped (`arm_freq=1500` in
`config.txt`) at the zone's upper operating temperature; throttling at
80 °C must not be reached in steady state (thermal test, docs/10).

### 9.3 Cold start (CM5 −20 °C)

An NTC on the base carrier is read by the LTC3350's ADC path or a
comparator. Below −20 °C the CM5 is held in reset (`RUN_PG`) and a 5 W
heater (PTC heater element on the CM5 pedestal, switched by a FET) warms the
module; release at −15 °C with hysteresis. Expected delay from −40 °C:
several minutes ◐. Acceptable because the function is non-essential; the
AFMS says "may take up to N minutes to start in cold soak".

### 9.4 Mounting

Tray with four hold-down points, sized for the emergency landing load
factors of CS 23.2270 / ASTM F3083 for the box mass; compass safe distance
from the DO-160G Sec. 15 test on the placard.

## 10. Bill of materials (per unit, small series 10–50)

Prices are planning estimates (EUR, December 2026), not quotes.

| # | Item | MPN | Qty | ≈ EUR |
|---|---|---|---|---|
| 1 | Compute Module 5, 4 GB / 32 GB, wireless | CM5104032 | 1 | 95 |
| 2 | CM5 board-to-board receptacle | Amphenol 10164227-1001A1RLF | 2 | 6 |
| 3 | Ideal-diode controller + 2 FET | LM74700QDBVRQ1 ◐ + BUK9Y12-60E ◐ | 1 + 2 | 5 |
| 4 | Surge stopper | LTC4380-2 ◐ (ordering code) | 1 | 6 |
| 5 | Supercap backup controller | LTC3350EUHF#PBF ✔ | 1 | 14 |
| 6 | EDLC 10 F / 2.7 V, −40 °C | Eaton HV1020-2R7106-R ◐ | 4 | 12 |
| 7 | Buck controller (5 V; 12 V option) | LM5146QRGYRQ1 ◐ | 1–2 | 8 |
| 8 | 3 A step-down (3V3, 3V8) | TPS62130AQRGTRQ1 ✔ | 2 | 5 |
| 9 | Watchdog | TPS3431SDRBRQ1 ◐ | 1 | 2 |
| 10 | Isolated digital inputs | ISO1212DBQR ✔ (−40…+125 °C) | 2 | 8 |
| 11 | AND gate (RF interlock) | SN74LVC1G08DBVR | 1 | 0.3 |
| 12 | I/O expander | TCA9534PWR | 1 | 1 |
| 13 | GbE controller (LEO port) | Intel I210-IT ◐ (heat path, docs/20 §2.1) | 1 | 12 |
| 14 | GNSS | u-blox NEO-F10N | 1 | 25 |
| 15 | IMU | ST ISM330DHCXTR | 1 | 8 |
| 16 | Barometer (optional) | Bosch BMP390 | 0–1 | 4 |
| 17 | ARINC 429 octal receiver | Holt HI-35990PSTF-40 ✔ | 1 | 60 |
| 18 | Digital isolator + isolated DC/DC | ADuM141E ◐ + ADuM5020 ◐ | 1 + 1 | 12 |
| 19 | CAN FD controller + isolated transceiver | MCP2518FD-H/SL ◐ + ISO1042BQDWVRQ1 ◐ | 1 + 1 | 9 |
| 20 | Isolated RS-422 receiver | ISO1410DWR ◐ | 1 | 6 |
| 21 | LTE Cat 4 (4G build) | Quectel EG25-G LGA | 1 | 45 |
| 22 | 5G (5G build) | Quectel RM520N-GL | (1) | (180) |
| 23 | Iridium SBD (satcom build) | Iridium 9603N | (1) | (230) |
| 24 | Iridium Certus 100 (satcom IP build) | Iridium Certus 9770 | (1) | (≈ 1 500 ◐) |
| 25 | Module ID EEPROM | 24AA02E48T-I/OT | 4 | 2 |
| 26 | Circular connectors (box side) | D38999/20WC35PN, D38999/20WD35PN ◐ | 1 + 1 | 180 |
| 27 | M12 X-coded receptacles | ◐ | 1–2 | 40 |
| 28 | TNC bulkheads + pigtails | ◐ | 4 | 80 |
| 29 | PCBs: base 8-layer, 4 modules 4–6-layer, IPC-6012 Class 3 | – | 5 | 250 |
| 30 | Enclosure, lid, gasket, tray, hardware | – | 1 | 350 |
| 31 | Passives, oscillator, TVS, assembly (IPC-A-610 Class 3), conformal coat | – | – | 400 |
| | **Unit, base + M1 + M2 + M3 (4G)** | | | **≈ 1 650** |
| | + 9603N satcom build | | | ≈ + 260 |

Antennas per aircraft (section 8): ≈ 2 500–5 000 EUR depending on choice.

## 11. Launch-type notes

| | PC-12 NG / NGX | PC-12 PRO | PC-24 |
|---|---|---|---|
| Supply | 28 V DC | 28 V DC | 28 V DC |
| Cabin | pressurised → barometer not an altitude source | same | same |
| ARINC source (docs/07, docs/08) | Primus Apex | G3000 PRIME | ACE (Primus Epic family) |
| Channels expected | 2–4 low/high speed | 2–4 | 2–4 (much data on ASCB, not tapped) |
| Labels | `config/types/*.toml`, placeholders until the Pilatus / avionics ICD is received | same | same |

The bus count and loading per bus come from the Pilatus wiring data; the
eight HI-35990 channels give margin for all three types with one module.

## 12. Qualification and verification path

1. **Rev A boards** (base + M1 + M3) on the bench: power tree against
   DO-160G Sec. 16/17 waveforms with a programmable supply; hold-up time
   measured (target ≥ 5 s at 10 W); interlock truth table (4 states) with
   a spectrum analyser on the modem port.
2. **Pre-compliance EMI scan** (DO-160G Sec. 21, Cat M) at rev A, because
   emissions from the SoC and the bucks are the main risk.
3. **Rev B** with M2 on an ARINC 429 bench (simulated source, then the
   OEM's avionics bench) and M4.
4. **Thermal**: cold soak −40 °C with heater release, hot operating at the
   zone limit, 6 W continuous.
5. **DO-160G qualification** of the complete unit at an accredited lab:
   Sec. 4, 5, 7, 8, 15, 16, 17, 18, 19, 20, 21, 22, 25 as selected in
   docs/02 §4.
6. **AMC 20-152A** COTS argument for the CM5 and the modules (DAL D),
   service experience and obsolescence plan; Approved Vendor List.

## 13. Open items created by this blueprint

| # | Item | Type |
|---|---|---|
| 1 | ~~Driver for the HI-35990~~ **done**: `cfb-drivers::a429_hi35990` from Holt DS35980, loopback self-test at start, label filter loaded from the configuration, CFB-HLR-135 | software |
| 2 | ~~Drive `cell_enable` (GPIO23) from `cfbd` link state~~ **done**: `[outputs] cell_enable`, `cfb-drivers::hw_out`, CFB-HLR-133 | software |
| 3 | ~~External watchdog kick (GPIO20) from `cfbd`'s main loop~~ **done**: `[outputs] watchdog_kick`, CFB-HLR-134 | software |
| 4 | ~~Read LTC3350 capacitor health~~ **done**: `cfb-drivers::ltc3350` + `cfb-core::supercap` from the LTC3350 data sheet Rev. D, `[supercap]` in cfb.toml, CFB-HLR-136 | software |
| 5 | Confirm every ◐ value against the current datasheet revision; freeze the schematic. **Research status and freeze checklist: docs/20 §2**; bring-up procedure and tool `cfb-bringup`: docs/20 §3 | hardware |
| 6 | Connector insert maps and contact part numbers with the connector supplier; J2 drawing | hardware |
| 7 | Request quotes: Holt (HI-35990, lead time), Iridium VAR (9603N / 9770 and airtime), Quectel distributor, connector distributor, Raspberry Pi (CM5 commitment). **RFQ texts ready: docs/21 §3** (not sent) | procurement |

## 14. Sources (checked December 2026)

* Raspberry Pi CM5 product brief and datasheet (temperature, interfaces):
  pip-assets.raspberrypi.com, category 944; Compute Module hardware
  documentation, raspberrypi.com/documentation/computers/compute-module.html
* CM5 extended temperature: only the CM4 −40 °C variant announced
  (raspberrypi.com/news/new-extended-temperature-range-for-compute-module-4/;
  The Register, 2025-03-05)
* Amphenol 10164227-1001A1RLF on CM5 carriers: distributor listings (RS,
  LCSC) and community CM5 carrier schematics
* Holt HI-3593: holtic.com/hi-3593; HI-3596/97/98/99:
  holtic.com/hi-3596-hi-3597-hi-3598-hi-3599; HI-35960/70/80/90:
  holtic.com/octal-arinc-429-receiver; ARINC 429 product selection guide
  (AN-300, AN-301, AN-303 references)
* Quectel EG25-G and EG25-G Mini PCIe product pages and specifications;
  RM520N series 5G specification V1.3
* u-blox NEO-F10N data sheet UBX-23002117 and product summary
* Iridium 9603 / 9603N product page and developer's guide v2.2; Iridium
  Certus 9770 product page and hardware manual
* ADI LTC3350 and LTC4380 product pages and data sheets; TI LM5146-Q1 and
  ISO1042-Q1 product pages
* ST ISM330DHCX product page (DS13012); Bosch BMP390 product page;
  Microchip 24AA02E48 product page
* D38999/20WC35PN distributor data (RS, datasheets.com)
* Antennas: Sensor Systems S67-1575-160 and S65-5366-738 data sheets;
  Thales Comant CI 490-501-1 and CI 150-301 data (Aircraft Spruce, Comant)
