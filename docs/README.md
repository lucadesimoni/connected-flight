# Connected Flight Box – Documentation

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

## Documents

| # | Document | Content | Main reader |
|---|---|---|---|
| 01 | [System overview](01-system-overview.md) | Purpose, context, design principles | everyone |
| 02 | [Certification strategy](02-certification-basis.md) | Approval route, CS-23 compliance matrix, FHA, DAL D, DO-160G, security | DO |
| 03 | [Hardware](03-hardware.md) | Pi 5 vs CM5, carrier block diagram, RF interlock, power budget | DO, PO |
| 04 | [Software architecture](04-software-architecture.md) | Stack, HLR table traced to tests, phase logic, data efficiency | DO, developers |
| 05 | [Update process](05-update-process.md) | Release, signing, ASCI, OTA, A/B rollback, records | DO, CAMO |
| 06 | [Edge apps](06-edge-apps.md) | In-box computing: containment argument, rule packages, release | DO, operators |
| 07 | [Aircraft installation and type profiles](07-aircraft-installation.md) | Aircraft classes, launch types (PC-12 NG/NGX, PC-12 PRO, PC-24) with compatibility matrix, data access, antennas, adding a type | DO, OEM |
| 08 | [Avionics data access](08-avionics-data-access.md) | Honeywell, Garmin and other avionics: data paths, maintenance ports, legal limits, competitors | DO, business |
| 09 | [Ownership and commercialisation](09-ownership-and-commercialisation.md) | IP protection, trademarks, business models, company setup | business |
| 10 | [Bench and portable test](10-bench-and-portable-test.md) | Pi 5 bench setup and test procedures T1–T31 | test |
| 11 | [Hardware components](11-hardware-components.md) | Parts for the portable and the integrated unit | PO |
| 12 | [Architecture and long-term support](12-architecture-and-extension.md) | Layers, extension points, compatibility rules, quality gates | developers |
| 13 | [Security and robustness review](13-security-review.md) | Attack surface, findings, accepted risks | DO |
| 14 | [Portable kit parts (verified)](14-portable-kit-bom.md) | Exact parts, compatibility evidence, pin plan, integration path | PO, test |
| 15 | [OEM route](15-oem-certification-and-production.md) | Certification by the OEM's DO, production by its PO, deliverables | OEM |
| 16 | [Interface control (ICD)](16-interface-control.md) | Electrical, RF, data and software interfaces | DO, PO |
| 17 | [Load test](17-load-test.md) | Bus, edge and burst load test: method, results, rerun | DO, test |
| 18 | [Portability](18-portability.md) | Hardware platforms and aircraft types: what is portable, how to port | developers, OEM |
| 19 | [Hardware blueprint](19-hardware-blueprint.md) | Exact build specification of the integrated unit: parts, power tree, pin plan, pinouts, BOM, qualification | hardware, OEM, procurement |
| 20 | [Rev A bring-up and pre-compliance](20-rev-a-bringup-and-precompliance.md) | Schematic freeze, bring-up steps with `cfb-bringup`, EMI (DO-160G Sec. 21) and thermal pre-tests | hardware, test |
| 21 | [External requests](21-external-requests.md) | Avionics data request to Pilatus, RFQ texts, DOA and DO-160G lab shortlist | business, procurement, DO |
| 22 | [Quick start and test guide](22-quick-start-and-test-guide.md) | One-line install per mode, dashboards, logs, support bundle, guided tests | everyone, tester |
| – | [Certification plans (drafts)](cert/README.md) | FHA, PSAC, SDP, SVP, SCMP, SQAP | DO |

## Reading paths

* **Aircraft OEM (DO / PO):** 01 → 15 → 07 → 02 → 16 → cert/ → 04 → 17.
* **Installer / avionics engineer:** 07 → 16 → 08 → 10.
* **Operator / CAMO:** 01 → 06 → 05.
* **Developer:** 12 → 04 → 18 → 06 → 10; then `scripts/check.sh`.

## Conventions

* Documents are numbered; the first line is `# NN – Title`, the second the
  copyright line. References are written docs/NN (section N).
* Requirements are `CFB-HLR-nnn` (docs/04), each traced to tests; the trace
  matrix is built by `scripts/evidence.py`.
* Part numbers: software `CFB-SW-nnnn`, hardware `CFB-HW-nnn`, edge apps
  `CFB-APP-nnnn` (01xx generic examples, 02xx launch types).
* Values marked EXAMPLE or PLACEHOLDER (labels, limits, addresses) are not
  data for an aircraft; they are replaced from approved sources.
* `scripts/doccheck.py` (run by `scripts/check.sh` and CI) checks links,
  file references, numbering and this index.

## Glossary

| Term | Meaning |
|---|---|
| AML | Approved Model List: the types an STC applies to |
| ASCI | Approved Software Configuration Index: the signed list of software and app parts allowed on the box |
| Bearer | One physical link (Wi-Fi, cellular, Starlink, Iridium), each with its own WireGuard tunnel |
| CFB | Connected Flight Box |
| DAL | Development Assurance Level (D for the CFB) |
| DO / DOA | Design Organisation (Approval), EASA Part 21 Subpart J |
| Edge app | Signed rule package (exceedance, trend, summary) run on board |
| HLR | High-level requirement (docs/04) |
| ICD | Interface Control Document (docs/16 for the box; the avionics ICD for label data) |
| Launch types | Pilatus PC-12 NG/NGX, PC-12 PRO, PC-24 (docs/07 section 2) |
| PO / POA | Production Organisation (Approval), EASA Part 21 Subpart G |
| SCI | Software Configuration Index (`scripts/sci.py`) |
| SDI | Source/Destination Identifier, bits 9–10 of an ARINC 429 word |
| Type profile | The `cfb.toml` for every aircraft of one type (`config/types/`) |
| WoW | Weight on wheels |
