# Changelog

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](LICENSE).</sub>

One section per source baseline (git tag `vX.Y.Z`, docs/cert/SCMP.md).
The release workflow (`.github/workflows/release.yml`) refuses a tag
without its section here. Versions 0.x are **development baselines**:
not approved software, not for installation on an aircraft.

## [0.2.0] – 2026-12-17

Test and installation baseline: everything needed to install the box
with one command and test it, with or without hardware (docs/22).

* **One-line install** `scripts/get-cfb.sh`: downloads the release for
  the machine's architecture, checks SHA256SUMS (and the build
  attestation if `gh` is logged in), unpacks to `/opt/cfb/<tag>` and runs
  `install-box.sh`. Modes `demo` (no hardware), `standalone` (Pi 5 with
  GNSS/Wi-Fi only, local ground service), `bench` and `portable`
  (docs/10). Release archives are now installable (`scripts/package.sh`:
  binaries, config, OS files, ground units, scripts, guide, SCI,
  VERSION).
* **Demo flight** `cfb-demo`: a real-time synthetic PC-12 flight
  (parked, taxi, take-off, climb, cruise with a scripted ITT exceedance,
  descent, landing) through `cfbd` and the real edge app, signed with a
  key generated on the box.
* **Dashboards**: box status page shows the 40 most recent events and
  CPU per tick; local ground dashboard (`cfb-ground-local`) in demo and
  standalone mode.
* **Logging**: persistent journal with size and retention limits;
  `cfb-support-bundle` collects logs, status, versions and hashes,
  configuration without secrets and network state into one archive.
* **Guided tests** `cfb-test`: suites demo (D1–D13), standalone,
  bench (T2–T28) and bring-up, automatic where possible, prompts for
  manual steps, and a Markdown report with tester, board, serial,
  software version and config hash plus its SHA-256.
* `cfbd --version` reports the commit it was built from.
* Status and limitations: development baseline, not approved, not for
  installation on an aircraft.

## [0.1.1] – 2026-12-17

Release-process baseline; the software and documentation are the same as
0.1.0 apart from the items below. Supersedes 0.1.0 as the current
release (0.1.0 was published as a pre-release and stays available
unchanged, for traceability).

* Release workflow: releases are created from `release/x.y` branches,
  the workflow tags after the full gate passed; full releases by
  default, pre-release only for suffixed versions (docs/cert/SCMP.md §6).
* Status and limitations: as 0.1.0. Development baseline, not approved,
  not for installation on an aircraft.

## [0.1.0] – 2026-12-14

First tagged development baseline of the Connected Flight Box software
and documentation (software part CFB-SW-0100, hardware CFB-HW-100 rev A
in design).

**Status.** Development baseline. Not approved, not for installation on
an aircraft. Every requirement verified in simulation / emulated
hardware only; hardware verification is pending (docs/10, docs/20).

**Requirements and evidence.** 57 high-level requirements
(CFB-HLR-010 … CFB-HLR-136, docs/04), each traced to tests; 185 traced
tests pass. The release carries the trace matrix and the Software
Configuration Index (commit, toolchain 1.97.0, every dependency with
checksum, SHA-256 of every binary and configuration/OS file) per
architecture.

**Contents.**

* `cfbd`: flight-phase logic, link selection and RF interlock, store and
  forward queue, edge apps (signed rule packages), OTA state machine with
  update gate, cellular enable and external watchdog outputs, supercap
  health (LTC3350), maintenance status.
* `cfb-io`: GNSS, IMU and barometer (IIO), discretes, ARINC 429 receive
  (Holt HI-3593 and octal HI-35990, start-up loopback self-test, label
  filter from the configuration).
* Tools: `cfb-release` (signing), `cfb-replay`, `cfb-a429-survey`,
  `cfb-loadgen`, `cfb-module-id`, `cfb-bringup` (rev A carrier
  bring-up), `cfb-maint` (maintenance page), `cfb-ground` (ground
  service).
* Aircraft type profiles: Pilatus PC-12 NG/NGX, PC-12 PRO, PC-24
  (ARINC labels are placeholders until the Pilatus data, docs/21).
* Documentation docs/01–21 and certification plan drafts (docs/cert):
  hardware blueprint, bring-up and pre-compliance plan, external
  request package.

**Known limitations.** Not run on the integrated hardware (does not
exist yet); RAUC/Yocto image not built; release signing keys are
development keys; tag created by the release workflow, not GPG-signed (provenance is the Sigstore build
attestation of the release workflow); plans are drafts pending the DOA.
