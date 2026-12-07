# 07 – Aircraft Installation and Type Profiles

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

> Planning notes only. Every statement about an aircraft must be checked
> against its TCDS, its wiring and ICD data and the TC holder. Nothing here
> is approved data.

The CFB is one product for all CS-23 aeroplanes. Hardware and software are
the same on every type; what changes per type is a **type profile** (a
configuration file) and the **edge app packages** for its engines. The
**launch types** are the Pilatus **PC-12 NG / NGX**, **PC-12 PRO** and
**PC-24**: they come first and are fully supported (section 2).

## 1. Aircraft classes

| | Piston single / twin | Single turboprop | Twin turboprop | Light jet |
|---|---|---|---|---|
| CS-23 Amdt 5 level (typical) | 1–2 | 2–3 | 3–4 | 3–4 (commuter: 4) |
| AC 23.1309-1E class | I–II | II–III | III | III–IV |
| DAL for the CFB (failure Minor) | **D** | **D** | **D** | **D** (Minor is D in every class) |
| Electrical | 14 V or 28 V | 28 V | 28 V | 28 V |
| Live aircraft data | Often none on ARINC 429: use the box's own GNSS / IMU / barometer, plus the avionics' data log on the ground | ARINC 429 from the integrated avionics (nav, air data, engine) | Same, engines on separate buses or SDI | Same, often more data only on the avionics network |
| Engine parameters (edge apps) | `rpm`, `map`, `egt`, `cht`, `fuel_flow` | `torque`, `itt`, `ng`, `np`, `fuel_flow`, `oil_*` | as single, suffix `_1` / `_2` | `n1`, `n2`, `itt`, `fuel_flow`, `oil_*`, suffix `_1` / `_2` |
| Starting configuration | `config/cfb-minimal.toml` | `config/cfb-turboprop-example.toml` | turboprop example with a second engine bus | `config/cfb-jet-example.toml` |
| Typical satcom | Iridium | Iridium; Starlink where an installation exists | Starlink + Iridium | Starlink + Iridium |

The architecture is the same in every class: receive-only data
interfaces, a hardware RF interlock, a non-essential bus, outputs to the
ground only. What differs is the installation, the certification basis and
the data.

## 2. Launch types: Pilatus PC-12 and PC-24

| | PC-12 NG / NGX | PC-12 PRO | PC-24 |
|---|---|---|---|
| Category | Single-engine pressurised turboprop | Single-engine pressurised turboprop | Twin-engine light jet, commuter category |
| CS-23 Amdt 5 equivalent / AC 23.1309 class | ~Level 3 / Class III | ~Level 3 / Class III | Level 4 / Class IV |
| Avionics | Honeywell Primus Apex | Garmin G3000 PRIME | Pilatus ACE (based on Honeywell Primus Epic) |
| Engine | P&WC PT6A-67P (NG) / PT6E-67XP (NGX, digital EEC) | P&WC PT6E-67XP | 2 × Williams FJ44-4A |
| Type profile | `config/types/pilatus-pc12-ng-ngx.toml` | `config/types/pilatus-pc12-pro.toml` | `config/types/pilatus-pc24.toml` |
| Edge app | `config/apps/pc12/` (CFB-APP-0201) | `config/apps/pc12/` (the same package) | `config/apps/pc24/` (CFB-APP-0202) |

Verify the avionics and engine standard per serial number and
modification status; this table is the public baseline.

### 2.1 Compatibility matrix

"Done" means shown in this repository by test or simulation. "Needs" lists
what only the TC holder or the installation can give.

| Item | PC-12 NG / NGX | PC-12 PRO | PC-24 | Evidence / what is needed |
|---|---|---|---|---|
| Software build | Done | Done | Done | Same part number for all types and classes |
| Type profile loads and validates | Done | Done | Done | `every_type_profile_supports_its_edge_apps` |
| Every edge-app parameter is provided | Done | Done | Done | `cfbd --check` (CFB-HLR-086), in CI |
| One app package for all PC-12 variants | Done | Done | n/a | `pilatus_launch_types_share_one_pc12_app_and_split_pc24_engines` |
| Two engines on separate receiver inputs | n/a | n/a | Done | Same test; `channel = 2` / `3` |
| Full flight simulated with the profile | Done | Done | Done | `scripts/check.sh` (simulation of every profile) |
| 28 V DC supply | Compatible | Compatible | Compatible | Input range per docs/16; CB and load-shed bus from the wiring data |
| ARINC 429 label numbers | **Needs** ICD | **Needs** Garmin 429 output configuration | **Needs** ICD | Profiles carry PLACEHOLDER labels; `cfb-a429-survey` checks the real table on the bench |
| Data only on the avionics network (ASCB / Garmin network) | Check | Check | Check | Needs an LRU 429 output configured, or no use of that parameter |
| Weight-on-wheels and engine-running discretes | **Needs** wiring data | **Needs** wiring data | **Needs** wiring data | Isolated discrete inputs (docs/16); without them the box stays fail-restrictive (in-flight behaviour) |
| Antenna positions, Starlink terminal | **Needs** installation data | **Needs** installation data | **Needs** installation data | Section 5; existing approved terminals first |
| Maintenance network (Apex NIC1/NIC2, Epic / Garmin maintenance ports) | Not connected | Not connected | Not connected | By design (docs/08 section 6) |
| Environment (DO-160G categories) | **Needs** zone | **Needs** zone | **Needs** zone | Section 6 |
| Edge app limits (ITT, torque, Ng, N1, oil) | **Needs** AFM / engine manual | **Needs** AFM / engine manual | **Needs** AFM / engine manual | Apps carry PLACEHOLDER limits |

### 2.2 Per launch type

* **PC-12 NG / NGX.** Integrated Primus Apex avionics. The NGX engine
  (PT6E-67XP) has a digital EEC and its own engine data path (P&WC); the
  CFB does not replace that, it adds live and edge functions. Never
  connect to the Apex maintenance panel (NIC1/NIC2): docs/08 section 2.
* **PC-12 PRO.** Garmin G3000 PRIME. ARINC 429 outputs come from the
  Garmin system's configured 429 channels; the labels are in the Garmin
  installation data and the aircraft configuration. Parameter names in
  the profile are the same as on the NG/NGX, so the same app package runs.
* **PC-24.** ACE (Primus Epic family). Much of the data is on ASCB; the
  CFB needs a 429 output configured on an LRU for anything not already on
  429. Each engine's data on its own receiver input, parameter suffix
  `_1` (left) and `_2` (right).

Check what each aircraft already has (engine data downlinks, a factory
connectivity option, Iridium for voice/data). The CFB can carry existing
data sets or use an existing approved satcom terminal over Ethernet or
serial, instead of adding a second one.

## 3. Certification basis

* Most types in service were not certified to CS-23 Amdt 5. The basis is
  in each TCDS (FAR 23 / JAR-23 / CS-23 with special conditions; for
  example, the PC-12 goes back to FAR 23 / JAR-23 and the PC-24 was
  certified to CS-23 commuter with special conditions).
* A change is assessed under **21.A.101 (changed product rule)**: normally
  the aircraft's existing basis for the areas the change touches, plus any
  later requirements the agency decides must apply. The compliance matrix
  in `docs/02-certification-basis.md` (CS 23.2xxx terms) is mapped to the
  corresponding paragraphs of the type's basis (e.g. 23.1301, 23.1309,
  23.1351, 23.1431, 23.1529).
* **Classification:** expect **minor** for a cabin or avionics-bay box
  using existing data buses and an existing approved antenna. New fuselage
  penetrations in the pressure vessel (Starlink, Iridium, cellular
  antennas) push towards **major / STC**, more so on a jet.
* **Route:**
  * the TC holder (DOA + POA, docs/15): a design change or a factory or
    retrofit option. This is the shortest path, and the data access and
    ICDs are in-house;
  * a third party: an STC, with an Approved Model List per type and the
    data access agreed with the TC holder and the avionics OEM.

## 4. Data access (the critical item)

| Need | Source | Note |
|---|---|---|
| Which ARINC 429 buses carry nav, air data and engine data, and where they can be tapped | TC holder / avionics OEM wiring diagrams and ICDs | Proprietary. Without them, no installation |
| Label table (numbers, SDI, BNR/BCD, range, resolution, rate) | Same ICD | Goes into `[[arinc429.labels]]` of the type profile; every label in the profiles and examples is a **placeholder** until then |
| Spare receiver capacity on each bus (≤ 20 receivers per transmitter) | LRU installation manuals | Check every tapped bus |
| Data only on the avionics network (ASCB, Garmin network), not on 429 | Avionics OEM | Needs a 429 output configured on an LRU, or a new receive module. The modular design allows that, but it is a larger change |
| Engine data rights | Engine OEM, TC holder | Trend and exceedance use may be covered by existing engine programmes |

How each avionics family exposes data, and the legal limits: docs/08.

## 5. Antennas and links

| Link | Installation | Note |
|---|---|---|
| **Starlink (LEO)** | Approved aviation terminal and antenna for the type; the CFB connects by Ethernet (satcom module) | The terminal needs its own installation approval: check whether one exists for the type before planning. Largest single item of the change (structure, drag, power) |
| **Iridium Certus / SBD** | Top-fuselage antenna, or an existing Iridium antenna through a splitter or second port if approved | Global backup, all latitudes |
| **4G/5G** | Blade or conformal antenna; ground use only (hardware interlock) | Can share a fairing; check intermodulation with VHF and GNSS |
| **Wi-Fi** | Small cabin or belly antenna, ground use; optional cabin AP for an EFB | PED tolerance / EMI flight test |
| **Own GNSS** | Separate top antenna preferred | A splitter on the aircraft GNSS antenna needs an approved type and a GNSS performance check |

Over IP bearers (Starlink, Certus, cellular, Wi-Fi) the CFB runs one
WireGuard tunnel per bearer to the operator's ground service, with
end-to-end acks (`crates/cfb-drivers/src/link_udp.rs`). Link health is
measured from what actually gets through, so obstructions and handovers
are handled automatically.

## 6. Environmental and electrical

| Item | Piston / turboprop (e.g. PC-12) | Jet (e.g. PC-24) |
|---|---|---|
| DO-160G temperature / altitude | Cabin or avionics-bay category of the zone; unpressurised aircraft need the altitude category to the ceiling | Avionics bay cooling and the decompression case (box must survive, need not work) |
| HIRF / lightning | Non-essential: no adverse effect on other systems; external antennas and wiring add exposure, DO-160 Sec. 20/21/22 as required | Higher HIRF environment levels expected, full Sec. 22 for antenna cables |
| Emissions (Sec. 21) | Cat M minimum | Cat M; check against GNSS, VHF, ADS-B, TCAS receivers |
| Electrical | 14 V or 28 V DC, non-essential bus, own CB, load-shed | 28 V DC, non-essential bus, own CB, load-shed |
| Load | ~0.2–0.6 A at 28 V plus a satcom terminal's own power | Same |
| Weight | Box ~0.8 kg + antennas + terminal | Same |

## 7. Type profiles: adding an aircraft type

A type profile is a complete `cfb.toml` for every aircraft of one type;
per aircraft only `[aircraft]` (registration, ICAO address) and the keys
change. To add a type:

1. Copy the nearest starting point (section 1, or a launch-type profile)
   to `config/types/<maker>-<type>.toml`; fill in the modules fitted, the
   label table from the ICD, the phase speeds from the AFM, link
   policies and transport addresses.
2. Use the common parameter names (section 1; multi-engine: suffix `_1`,
   `_2`, ...). Then existing app packages run unchanged, and new ones are
   written once per engine family.
3. Run `cfbd --config <profile> --apps <app dir> --check`: every parameter
   every app reads must be provided (CFB-HLR-086).
4. Run `cfbd --config <profile> --apps <app dir> --simulate`: the scripted
   flight exercises the label table, the apps and the links.
5. Add the profile and its apps to `crates/cfb-core/tests/aircraft_types.rs`
   and to `scripts/check.sh` (the consistency check reports a profile that
   is missing there).
6. On the bench with the real avionics: `cfb-a429-survey` checks the label
   table against the live buses (docs/10).

## 8. Suggested sequence per type

1. Data agreement and ICDs with the TC holder / avionics OEM.
2. Type profile and edge apps from the ICD; `--check` and simulation pass.
3. Bench: CFB on the avionics test bench with the real buses; this
   validates the label table and the bus loading.
4. Pre-application meeting with the authority (classification, basis,
   satcom terminal approval status).
5. Prototype installation on one aircraft: EMI ground test, flight test
   (all links, phase logic, no interference).
6. DO-160 qualification of the production unit (CM5 build, docs/14).
7. Approval, ICA, AFM supplement; series fit with OTA from day one.

For the launch types this sequence runs with Pilatus as TC holder and,
ideally, as the DOA/POA (docs/15).
