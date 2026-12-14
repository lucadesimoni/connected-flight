# 21 – External Requests: Avionics Data, Quotes, DOA and Test Lab

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

Everything the project needs from outside companies, written so it can
be sent: what to ask, to whom, and what a usable answer contains.
Sending, signing NDAs and choosing partners is the owner's step; no
request below has been sent. Technical background: docs/19 (parts),
docs/20 (bring-up and pre-compliance), docs/08 (avionics data access),
docs/15 (OEM route).

---

## 1. Overview

| # | Request | To | Unblocks | Section |
|---|---|---|---|---|
| R1 | ARINC 429 output data (labels) for PC-12 NG/NGX, PC-12 PRO, PC-24 | Pilatus (customer support / engineering); through Pilatus: Honeywell, Garmin | Real labels in `config/types/` instead of placeholders | 2 |
| R2 | HI-35990PSTF-40 price and lead time | Holt Integrated Circuits or its distributor | BOM item 15, schedule of rev A | 3.1 |
| R3 | Iridium 9603N / Certus 9770 and airtime | Iridium value-added reseller (VAR) / service provider | Satcom module and running cost | 3.2 |
| R4 | EG25-G (LGA) / RM520N-GL | Quectel distributor | Cellular module | 3.3 |
| R5 | D38999 receptacles, inserts, contacts, mating plugs | Connector distributor (Amphenol, Souriau, ITT Cannon or Glenair line) | J1/J2/J3 drawings, BOM item 26 | 3.4 |
| R6 | CM5 availability commitment | Raspberry Pi (industrial sales) | AMC 20-152A obsolescence argument | 3.5 |
| R7 | Design organisation partner for the STC | EASA Part 21J DOA | Certification | 4 |
| R8 | DO-160G qualification quote | Accredited environmental / EMC lab | G7 of docs/20 | 5 |

General rules for every request: no source code and no internal
documents leave without an NDA; quote part numbers exactly; ask for
answers in writing; keep the answers with the BOM (they are procurement
evidence for the POA holder).

## 2. R1 – Avionics data request (Pilatus)

### 2.1 Why Pilatus

The labels the box needs are defined by the avionics suppliers (Honeywell
for the Primus Apex of the PC-12 NG/NGX and the ACE of the PC-24, Garmin
for the G3000 PRIME of the PC-12 PRO) and by the **aircraft-level
installation**: which LRU drives which bus, which outputs are enabled,
the speed of each bus. Only the type certificate holder has the
installation data for all three. The ICDs are proprietary; expect an NDA
and a data licence (docs/08). The CFB is receive-only (no transmit
hardware, docs/19 HW-01), which is the first thing to state.

### 2.2 Parameters requested

Current profiles (`config/types/pilatus-pc12-ng-ngx.toml`,
`config/types/pilatus-pc12-pro.toml`, `config/types/pilatus-pc24.toml`)
use these parameters; the labels shown are common GAMA / ARINC 429
assignments or placeholders, **not** Pilatus data.

| Parameter (profile name) | PC-12 NG/NGX, PC-12 PRO | PC-24 | Placeholder label | Wanted rate |
|---|---|---|---|---|
| latitude, longitude | ✔ | ✔ | 310, 311 | ≥ 1 Hz |
| ground_speed, track | ✔ | ✔ | 312, 313 | ≥ 1 Hz |
| pressure_altitude, altitude_rate | ✔ | ✔ | 203, 212 | ≥ 2 Hz |
| oat | ✔ | ✔ | 213 | ≥ 1 Hz |
| torque, itt, ng, np | ✔ | – | 346, 345, 344, 343 | ≥ 2 Hz |
| n1, n2, itt per engine (_1/_2) | – | ✔ | 346, 344, 345 | ≥ 2 Hz |
| fuel_flow, oil_pressure, oil_temp (per engine on PC-24) | ✔ | ✔ | 244, 317, 316 | ≥ 1 Hz |

Useful additions if available (not yet in the profiles): weight-on-wheels
or air/ground status word, UTC time/date, true airspeed, indicated
airspeed, engine cycle / start counters, exceedance flags from the
engine monitoring.

### 2.3 What a usable answer contains (per parameter)

1. Source LRU and output bus; connector and pins on that LRU or at an
   existing aircraft-side tie point where a receive-only tap is allowed.
2. Bus speed (high 100 kbit/s or low 12.5 kbit/s); whether the bus
   already has the maximum number of receivers.
3. Label (octal) and SDI use.
4. Encoding: BNR / BCD / discrete; sign convention; range; resolution or
   number of significant bits; units.
5. SSM meaning (normal operation, no computed data, functional test,
   failure warning).
6. Update rate.
7. Applicability: serial-number range, avionics software / configuration
   level, options (e.g. which outputs need an LRU configuration change);
   for the PC-24, whether a value exists only on ASCB and would need an
   ARINC 429 output configured.
8. Any parameter Pilatus will not release, so the profile is built
   without it.

The profiles take this directly: `label`, `channel`, `format`, `range`,
`sig_bits` per `[[arinc429.labels]]`.

### 2.4 Verification on the aircraft

With Pilatus' permission, on a ground run or bench: `cfb-io` records the
buses and `cfb-a429-survey` lists every label, SDI, rate, SSM and value
range seen, and compares it with the profile ("configured but not seen",
"seen but not configured"). That is the evidence that the profile
matches the aircraft, not a replacement for the ICD.

### 2.5 Request text (draft)

> Subject: Connected Flight Box – request for ARINC 429 output data,
> PC-12 NG/NGX, PC-12 PRO, PC-24
>
> Dear Sir or Madam,
>
> Outthinkx develops the Connected Flight Box (CFB), a receive-only data
> and connectivity unit for CS-23 aircraft (DAL D, field-loadable,
> ARINC 429 receive only with no transmit hardware, own GNSS/IMU,
> Wi-Fi, 4G/5G, Iridium). We intend to offer it to Pilatus as a
> factory or service-bulletin option for the PC-12 NG/NGX, PC-12 PRO
> and PC-24, certified through a Part 21J design organisation.
>
> To configure the unit for each type we need the ARINC 429 output data
> of the existing avionics for about 15 parameters (position, ground
> speed, track, pressure altitude, vertical speed, OAT and engine
> parameters). For each parameter we ask for the source LRU and bus,
> bus speed, label, SDI, encoding, range and resolution, SSM meaning,
> update rate and applicability. The detailed list is attached.
>
> We are ready to sign an NDA and a data licence, and to present the
> unit and its certification concept to your engineering team.
>
> Kind regards,
> Luca De Simoni, Outthinkx

Attach: the table of 2.2, the list of 2.3, the docs/01 overview (no
source code).

## 3. Quotes (RFQ texts)

Common block for every RFQ (paste under each request):

> Quantities: 10 (prototypes, 2027), 50 (pilot series), 200 per year
> (series, from 2028). Please quote unit price per quantity break, MOQ,
> lead time, packaging, Incoterms. Please confirm: temperature grade and
> exact ordering code; lifecycle status and your PCN / EOL notification
> policy; export classification (ECCN / HS); certificate of conformance
> with lot / date-code traceability (aerospace end use, EASA Part 21
> production).

### 3.1 R2 – Holt Integrated Circuits

> HI-35990PSTF-40 (octal ARINC 429 receiver, SPI, 24-pin wide SOIC,
> −55 °C to +125 °C, external 40 kΩ input resistors). Alternative
> HI-35990PSIF-40 (−40 °C to +85 °C). Also: 10 samples for rev A
> (Q1 2027); evaluation board if available; access to the
> application notes on lightning protection of the inputs (AN-300
> series); confirmation that the current data sheet is DS35980 Rev.
> New 08/2022 or later revision.

### 3.2 R3 – Iridium VAR / service provider

> Transceivers: Iridium 9603N (SBD) and Iridium Certus 9770 (Certus 100
> IP). Developer kits for both. Airtime: SBD and Certus 100 plans for
> aircraft (approx. 50 units in the first year, each sending a few kB per
> flight hour in SBD; Certus 100 for selected customers), activation
> fees, minimum terms, pooled plans, data-only. Please also state the
> terms for embedding the transceiver in an aircraft product
> (value-added manufacturer / VAM agreement), certification support,
> and the aviation antenna you recommend (we plan a TSO-C159 antenna).

### 3.3 R4 – Quectel distributor

> Quectel EG25-G in LGA package (not Mini PCIe) and RM520N-GL (M.2).
> Please confirm the industrial / extended temperature range and the
> lifetime commitment of each; EU (RED) and other approvals held; the
> hardware design guide and reference design under NDA; and whether a
> variant without GNSS is available. Samples: 5 each.

### 3.4 R5 – Connector distributor (D38999 series III)

> Box receptacles (jam-nut or wall-mount, as advised): D38999/20WC35PN
> (shell 13, 22 × size-22D) and D38999/20WD35PN (shell 15, 37 ×
> size-22D); maintenance Ethernet D38999/20WB98SN or an M12 X-coded
> receptacle with cap. Matching plugs (D38999/26…) for the harness kit,
> crimp contacts and sealing plugs, dust caps, backshells; 4 × TNC
> bulkhead with pigtail. Please send insert arrangement drawings, the
> exact part numbers of your recommended manufacturer, and the crimp
> tool / insertion tool part numbers. Finish: W (olive drab cadmium) or a
> RoHS-compliant alternative you recommend for aircraft use.

### 3.5 R6 – Raspberry Pi (industrial)

> We are designing the Raspberry Pi Compute Module 5 (CM5104032: 4 GB,
> 32 GB eMMC, wireless) into an aircraft product with a 15–20 year
> support life. Please state: the committed production period of this
> CM5 variant; last-time-buy and PCN process; whether an
> extended-temperature (−40 °C) CM5 is planned; volume pricing for 50 /
> 200 / 1 000 per year; long-term supply options (approved design
> partner, buffer stock, conformal coating at the factory).

Contact through raspberrypi.com (industrial / "for industry" pages) or an
approved reseller; Raspberry Pi publishes an obsolescence statement per
product, which goes into the AMC 20-152A file.

## 4. R7 – Design organisation (EASA Part 21J)

### 4.1 Options

| Option | What | Note |
|---|---|---|
| Pilatus | The TC holder has its own DOA | Best route for a factory option or service bulletin; needs Pilatus as customer first (R1) |
| **QCM Design** (Switzerland) | EASA.21J.509; minor and major STCs for avionics; connectivity work listed (Wi-Fi on Global Express; Gogo Galileo HDX antenna STC approved 2025) | Closest in topic and location: [qcm.ch/doa](https://www.qcm.ch/doa/) |
| IAC | Part 21J DOA, minor and major STCs, avionics/IFE integration | [iac.aero](https://iac.aero/services/engineering-part-21j) |
| GA-ATS | EASA.21J.038 | General-aviation focus: [certificate](https://www.ga-ats.com/fileadmin/ATS/Downloads/EASA_Part_21J_GA-ATS.pdf) |
| CAE Part 21 design | Part 21 design services | [cae.com](https://www.cae.com/civil-aviation/aviation-services/aircraft-technical-support-services/part-21-design/) |

Before shortlisting: check each candidate's **terms of approval** (scope
of the DOA: aircraft categories, disciplines such as avionics / EMC /
software) in the EASA list of approved design organisations, and ask for
their privileges on the three Pilatus types. FOCA (Switzerland)
oversees the Swiss-registered fleet but the DOA itself is an EASA
approval.

### 4.2 What to ask a DOA

1. Classification (minor or major change) for the CFB on PC-12 NG/NGX,
   PC-12 PRO and PC-24, and their experience with comparable
   connectivity installations on these types.
2. Whether they accept the CFB data package as delivered (docs/15:
   PSAC/SDP/SVP/SCMP/SQAP drafts in `docs/cert`, HLR trace,
   DO-160G plan) and what they need in addition.
3. The DO-160G categories they would agree for the installation zone
   (docs/02 §4) and their preferred test lab.
4. Cost and time for the first STC; fixed price or time and material;
   whether a shared STC / licence model with the box supplier is
   possible.
5. Who holds the STC (them or us) and what that means for later types.

## 5. R8 – DO-160G test laboratory

### 5.1 Candidates

| Lab | What is published | Check |
|---|---|---|
| Applus+ Laboratories | RTCA DO-160 testing for aircraft equipment; network in the US and Europe including Germany; large chambers and shakers ([appluslaboratories.com](https://www.appluslaboratories.com/global/en/what-we-do/service-sheet/rtca-do-160-testing)) | Which site does Sections 4–8, 15–22, 25; ISO/IEC 17025 scope |
| IABG (Taufkirchen, Germany) | Aerospace environmental test centre ([en.wikipedia.org/wiki/IABG](https://en.wikipedia.org/wiki/IABG)) | Whether DO-160 is in its accredited scope |
| Megalab (US) | DO-160 environmental testing, ISO/IEC 17025 accredited by A2LA ([megalabinc.com](https://megalabinc.com/services/environmental-testing/do-160-testing/)) | Reference / fallback |
| Swiss labs | No Swiss DO-160 lab found in the search | Search the SAS directory (sas.admin.ch) for ISO/IEC 17025 scopes naming DO-160 / ED-14 |
| German labs | – | Search the DAkkS database (dakks.de) for DO-160 / ED-14 scopes |

The DOA partner's preferred lab usually wins: its reports are already
accepted by them.

### 5.2 Request text (draft)

> We request a quotation for DO-160G / ED-14G qualification of an
> avionics unit (≈ 0.8 kg, 180 × 120 × 50 mm, 28 V DC, ≈ 4–6 W typical,
> ≈ 15 W peak, ≈ 25 W peak with the Certus satcom option; three internal transmitters:
> LTE/5G, Wi-Fi, Iridium). Sections and categories (to be confirmed with
> our DOA): 4 (A2/B2), 5 (B), 6 (A), 7 (B), 8 (S, curve M), 15 (Z),
> 16 (A or Z), 17 (A), 18 (Z), 19 (ZC), 20 (T/R), 21 (M), 22 (if
> required), 25 (A). Please quote per section, with the earliest dates,
> pre-compliance (engineering) sessions for Section 21 separately, and
> state your ISO/IEC 17025 accreditation scope.

(Sections and categories from docs/02 §4. Size and power figures:
docs/19 §9 and §4.)

## 6. Owner actions (cannot be done from the repository)

| Action | Needs |
|---|---|
| Send R1 to Pilatus, sign NDA / data licence | Owner's contact at Pilatus; company signature |
| Send R2–R6 | Supplier accounts (Holt, ADI data sheets also need registration for some documents), company details |
| Choose DOA (R7), lab (R8) | Meetings, quotes compared |
| Buy DO-160G / ED-14G | RTCA or EUROCAE purchase (limit lines for docs/20 §4) |
| Build rev A | PCB house, assembly, parts from the quotes |
| Repository visibility | The repository is public; make it private before sending any NDA-protected data into it |
