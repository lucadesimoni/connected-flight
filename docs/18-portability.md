# 18 – Portability: Hardware Platforms and Aircraft Types

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

The CFB must outlive any single board, modem or aircraft programme
(docs/12). This document says what is portable, what is tied to a
platform, and how to move to another one.

## 1. Two axes

| Axis | What changes | Where it lives | How to add one |
|---|---|---|---|
| **Aircraft type** | Modules fitted, ARINC 429 label table, phase speeds, links, edge apps | `config/types/<type>.toml`, `config/apps/<app>/` | docs/07 section 7; checked by `cfbd --check` and `crates/cfb-core/tests/aircraft_types.rs` |
| **Hardware platform (board)** | Device tree, pin plan, kernel options, boot / A-B update backend, sensor addresses | `os/boards/<board>/`, a Yocto BSP layer, the board's `io.env` | Section 3 below |

Nothing in the Rust code depends on either. One software part number
covers every type and every supported board.

## 2. What the software needs from a platform

All interfaces are standard Linux; none is Raspberry Pi specific.

| Need | Linux interface | Used by | Configured in |
|---|---|---|---|
| CPU | 64-bit Arm (aarch64) or x86_64, ≥ 1 core free for `cfbd` | everything | – (CI builds both) |
| Memory | < 64 MB for the box software (measured < 5 MB, docs/17) | `cfbd` | systemd `MemoryMax` |
| Accelerometer, barometer | IIO sysfs (`/sys/bus/iio/devices`) | `cfb-io` | `CFB_IMU_IIO`, `CFB_BARO_IIO` (device name) |
| GNSS | serial tty, NMEA 0183 | `cfb-io` | `--gnss DEV`, baud via `stty` |
| Discretes (WoW, engine, maintenance, radio switch, power fail) | any command printing 0/1, normally `gpioget` (libgpiod 2.x) | `cfb-io` | `CFB_GPIO="wow=gpioget -c <chip> <line>;..."`, `CFB_INVERT` |
| Status LEDs | LED class (`/sys/class/leds`) | `cfbd` | `[status_leds]` in `cfb.toml` |
| Network bearers | interfaces + `operstate` in `/sys/class/net`, WireGuard, policy routing | `cfb-drivers::link_udp` | `[transport.bearers.*]`, `scripts/make-wg.sh` |
| Software RF inhibit | any command (normally `nmcli radio ...`) | `cfbd` | `[rf.wifi]`, `[rf.cellular]` commands in `cfb.toml` |
| Iridium SBD | serial tty (AT commands) | `cfb-drivers::link_sbd` | `[sbd]` in `cfb.toml` |
| ARINC 429 receiver | `a429=` tokens on the `cfb-io` line (any adapter) | `cfbd` | adapter process; docs/16 |
| OTA | `curl` (no shell), RAUC A/B | `cfbd::ota_exec` | `[ota]`, `os/rauc/system.conf` |
| Services | systemd (watchdog, hardening) | all | `os/systemd/` |

The hardware RF interlock (WoW cuts the cellular modem's power or
enable line) is a carrier-board function on every platform, not software.

## 3. Porting to another board

The reference platform is the Raspberry Pi 5 (bench, portable kit) and
Compute Module 5 (integrated unit, docs/14). Everything board-specific is in
`os/boards/rpi5/`:

| File | Purpose | Equivalent on a new board |
|---|---|---|
| `os/boards/rpi5/cfb-portable-overlay.dts` | Device-tree overlay: IMU and barometer on I²C | The board's overlay or base device tree with the same sensors |
| `os/boards/rpi5/config.txt.snippet` | Pi firmware settings: I²C, UART, LEDs, USB current | The board's boot configuration |
| `os/boards/rpi5/io.env.portable-kit` | GPIO chip and line numbers, sensor names | Same keys, the new board's lines |
| `os/boards/cm5-hw100/config.txt.snippet` | Integrated unit (CM5 on the base carrier): UARTs, SPI, CAN, PPS, LEDs, `cell_enable` and watchdog lines; draft until carrier rev A (docs/19 §5) | The board's boot configuration |
| `os/yocto/` (`meta-raspberrypi` based) | Image, kernel options, A/B partitions | A BSP layer for the board; keep `meta-cfb` recipes unchanged |

Steps:

1. Create `os/boards/<board>/` with the device tree, boot configuration
   and `io.env` for the board.
2. Check the kernel has the drivers: IIO for the sensors, the UART, GPIO
   character device, WireGuard, the modem (QMI/MBIM). The kernel config
   fragment in `os/yocto/meta-cfb/recipes-kernel/linux/files/cfb-sensors.cfg`
   lists what the reference kit needs.
3. Choose the RAUC bootloader backend for the board (U-Boot, EFI, or a
   custom backend) and adjust `os/rauc/system.conf` and the partition
   layout; keep the slot names.
4. Build the release binaries for the target (`cargo build --release
   --target <triple>`, or natively; CI builds x86_64 and aarch64).
5. Run `scripts/verify-hardware.sh` (sensors, GNSS, modem, Iridium, GPIO,
   LEDs, tunnels), then the bench tests (docs/10) and the load test
   (`scripts/loadtest.sh`, docs/17).
6. Record the board in the hardware part number and the SCI; a new board
   is a new hardware part number with the same software part number.

## 4. Rules that keep it portable

* No board or aircraft name in Rust code; platform details only through
  configuration and the `cfb-io` line (docs/12 section 1).
* Device names, GPIO lines, commands and addresses are configuration, not
  constants.
* New platform-specific files go under `os/boards/<board>/`; new type
  profiles under `config/types/`.
* `scripts/check.sh` runs `scripts/doccheck.py`, which fails on a broken
  file reference, an undocumented numbered doc, or a type profile without
  a compatibility test.
