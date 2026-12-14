// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! cfb-bringup - first power-up of a CFB-HW-100 carrier board (rev A):
//! runs the production drivers against the real chips, one item at a time,
//! and prints PASS / WARN / FAIL per check (docs/20 §2).
//!
//! ```text
//! cfb-bringup hi35990 [--dev /dev/spidev0.0] [--low] [--seconds 10] [--expect 0,1]
//! cfb-bringup ltc3350 [--config /etc/cfb/cfb.toml]
//! cfb-bringup cell    [--led /sys/class/leds/cfb-cell-enable]
//! cfb-bringup watchdog [--led /sys/class/leds/cfb-wdt] [--seconds 30] [--starve]
//! cfb-bringup eeprom  [--dir /sys/bus/i2c/devices]
//! ```
//!
//! Stop `cfbd` and `cfb-io` first (`systemctl stop cfbd cfb-io`): they own
//! the same SPI, I²C and LED devices. Exit status 0 = no FAIL.

use cfb_core::config::Config;
use cfb_core::supercap;
use cfb_drivers::a429_hi3593::{Speed, SpidevBus};
use cfb_drivers::a429_hi35990::{self, ChannelSetup, Hi35990};
use cfb_drivers::hw_out::{CellEnable, WatchdogKick};
use cfb_drivers::led::SysfsLed;
use cfb_drivers::ltc3350::{LinuxSmbus, Ltc3350};
use cfb_drivers::module_eeprom;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Report {
    fail: u32,
    warn: u32,
}

impl Report {
    fn pass(&mut self, m: impl AsRef<str>) {
        println!("  PASS {}", m.as_ref());
    }
    fn warn(&mut self, m: impl AsRef<str>) {
        self.warn += 1;
        println!("  WARN {}", m.as_ref());
    }
    fn fail(&mut self, m: impl AsRef<str>) {
        self.fail += 1;
        println!("  FAIL {}", m.as_ref());
    }
}

fn usage() -> ! {
    eprintln!("usage: cfb-bringup hi35990|ltc3350|cell|watchdog|eeprom [options]   (see the file header or docs/20 §2)");
    std::process::exit(2);
}

/// `--key value` options after the subcommand; `--flag` alone maps to "".
fn opts(args: &[String]) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let k = args[i].strip_prefix("--").unwrap_or_else(|| usage()).to_string();
        match args.get(i + 1).filter(|a| !a.starts_with("--")) {
            Some(val) => {
                v.push((k, val.clone()));
                i += 2;
            }
            None => {
                v.push((k, String::new()));
                i += 1;
            }
        }
    }
    v
}

fn get<'a>(o: &'a [(String, String)], k: &str, default: &'a str) -> &'a str {
    o.iter().find(|(a, _)| a == k).map_or(default, |(_, v)| v.as_str())
}

fn has(o: &[(String, String)], k: &str) -> bool {
    o.iter().any(|(a, _)| a == k)
}

fn secs(o: &[(String, String)], default: &str) -> u64 {
    get(o, "seconds", default).parse().unwrap_or_else(|_| usage())
}

/// HI-35990: master reset, loopback self-test on all eight receivers
/// (CFB-HLR-135), then listen on the bus and list what arrives.
fn hi35990(o: &[(String, String)], r: &mut Report) {
    let dev = get(o, "dev", "/dev/spidev0.0");
    let speed = if has(o, "low") { Speed::Low } else { Speed::High };
    let setup = std::array::from_fn(|_| Some(ChannelSetup { speed, labels: None }));
    let mut chip = match SpidevBus::open(dev, 2_000_000) {
        Ok(bus) => Hi35990::new(bus, 0),
        Err(e) => return r.fail(format!("{dev}: {e} (spi0 overlay, chip select, wiring)")),
    };
    match chip.init(setup) {
        Ok(()) => r.pass(format!("{dev}: master reset, control registers and loopback test word {:#010x} on all 8 receivers", a429_hi35990::TEST_WORD)),
        Err(e) => return r.fail(format!("{dev}: {e} (no chip, SPI mode, ACLK 1 MHz, MR line, bit order)")),
    }
    let n = secs(o, "10");
    println!("  listening {n} s on 8 channels ({speed:?} speed) ...");
    let mut seen: [BTreeSet<u8>; a429_hi35990::CHANNELS] = Default::default();
    let mut first: [Option<u32>; a429_hi35990::CHANNELS] = [None; a429_hi35990::CHANNELS];
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(n) {
        match chip.poll() {
            Ok(w) => {
                for (ch, raw) in w {
                    let ch = ch as usize;
                    seen[ch].insert((raw as u8).reverse_bits());
                    first[ch].get_or_insert(raw);
                }
            }
            Err(e) => return r.fail(format!("poll: {e}")),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for ch in 0..a429_hi35990::CHANNELS {
        let labels: Vec<String> = seen[ch].iter().map(|l| format!("{l:03o}")).collect();
        println!(
            "    ch {ch}: {:>7} words, labels [{}]{}",
            chip.words[ch],
            labels.join(" "),
            first[ch].map_or(String::new(), |w| format!(", first {w:#010x}"))
        );
    }
    if chip.fifo_full_events > 0 {
        r.warn(format!("{} poll(s) found a full FIFO: words were lost (poll faster or filter labels)", chip.fifo_full_events));
    }
    for ch in get(o, "expect", "").split(',').filter(|s| !s.is_empty()) {
        match ch.parse::<usize>().ok().filter(|c| *c < a429_hi35990::CHANNELS) {
            Some(c) if chip.words[c] > 0 => r.pass(format!("ch {c}: {} words received", chip.words[c])),
            Some(c) => r.fail(format!("ch {c}: no words (wiring A/B, speed setting, generator on?)")),
            None => usage(),
        }
    }
}

/// LTC3350: write and read back the measurement period, read every
/// telemetry register, convert and assess like cfbd does (CFB-HLR-136).
fn ltc3350(o: &[(String, String)], r: &mut Report) {
    let path = get(o, "config", "/etc/cfb/cfb.toml");
    let cfg = match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|s| Config::from_toml(&s).map_err(|e| e.to_string())) {
        Ok(c) => c,
        Err(e) => return r.fail(format!("{path}: {e}")),
    };
    let Some(c) = cfg.supercap else { return r.fail(format!("{path}: no [supercap] section")) };
    let mut d = match LinuxSmbus::open(&c.i2c).map(Ltc3350::new) {
        Ok(d) => d,
        Err(e) => return r.fail(format!("{}: {e}", c.i2c)),
    };
    match d.init(c.cap_esr_per(), c.cap_scale_small) {
        Ok(()) => r.pass(format!("{} addr 0x09: cap_esr_per = {} written and read back, measurement started", c.i2c, c.cap_esr_per())),
        Err(e) => return r.fail(format!("{} addr 0x09: {e} (no ACK: SDA/SCL, pull-ups, LTC3350 VIN)", c.i2c)),
    }
    let raw = match d.read() {
        Ok(raw) => raw,
        Err(e) => return r.fail(format!("telemetry read: {e}")),
    };
    println!("    raw {raw:?}");
    let v = supercap::convert(&raw, &c);
    println!("    {}", serde_json::to_string(&v).unwrap_or_default());
    if (5.2..=35.0).contains(&v.vin_v) {
        r.pass(format!("VIN {:.2} V within the controller's 5.2–35 V", v.vin_v));
    } else {
        r.fail(format!("VIN {:.2} V outside 5.2–35 V (scaling or supply)", v.vin_v));
    }
    if (-40.0..=125.0).contains(&v.die_c) {
        r.pass(format!("die temperature {:.1} °C plausible", v.die_c));
    } else {
        r.fail(format!("die temperature {:.1} °C implausible (register read wrong)", v.die_c));
    }
    let findings = supercap::assess(&v, &c);
    if findings.is_empty() {
        r.pass("assessment: no findings (capacitance/ESR appear after the first test completes, ~minutes)");
    }
    for f in findings {
        r.warn(f);
    }
}

/// cell_enable (HW-08 / CFB-HLR-133): drive the line on and off and read the
/// LED-class brightness back. The modem rail must follow (measure it).
fn cell(o: &[(String, String)], r: &mut Report) {
    let dir = get(o, "led", "/sys/class/leds/cfb-cell-enable");
    let mut c = match CellEnable::new(SysfsLed::new(dir)) {
        Ok(c) => c,
        Err(e) => return r.fail(format!("{dir}: {e} (gpio-led overlay cfb-cell-enable, GPIO23)")),
    };
    let readback = || std::fs::read_to_string(Path::new(dir).join("brightness")).map(|s| s.trim() != "0").unwrap_or(false);
    for (want, wait) in [(true, 3), (false, 1)] {
        let res = c.update(want);
        std::thread::sleep(Duration::from_secs(wait));
        match res {
            Ok(()) if readback() == want => {
                r.pass(format!("cell_enable {}: read back; check modem rail is {}", if want { "high" } else { "low" }, if want { "on (3.8 V)" } else { "off" }))
            }
            Ok(()) => r.fail(format!("cell_enable {want}: brightness read back differs")),
            Err(e) => r.fail(format!("cell_enable {want}: {e}")),
        }
    }
}

/// External watchdog (HW-05 / CFB-HLR-134): kick for a while; with
/// `--starve` stop kicking - the TPS3431 must then reset the CM5.
fn watchdog(o: &[(String, String)], r: &mut Report) {
    let dir = get(o, "led", "/sys/class/leds/cfb-wdt");
    let mut k = WatchdogKick::new(SysfsLed::new(dir));
    let n = secs(o, "30");
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(n) {
        if let Err(e) = k.kick() {
            return r.fail(format!("{dir}: {e} (gpio-led overlay cfb-wdt, GPIO20)"));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    r.pass(format!("kicked {n} s at 1 Hz without a reset"));
    if has(o, "starve") {
        println!("  kicks stopped: the board must reset within the TPS3431 timeout (≈ 10 s, docs/19 U8).");
        std::thread::sleep(Duration::from_secs(60));
        r.fail("still running 60 s after the last kick: watchdog not wired to RUN_PG, or CWD wrong");
    }
}

fn eeprom(o: &[(String, String)], r: &mut Report) {
    let dir = get(o, "dir", module_eeprom::SYSFS_I2C);
    let found = module_eeprom::scan(Path::new(dir));
    if found.is_empty() {
        return r.fail(format!("{dir}: no EEPROM (at24 overlay on i2c0, address straps)"));
    }
    for f in found {
        match f.record {
            Ok(m) => r.pass(format!("{}: module {} {:?}", f.path.display(), m.id(), m.fields)),
            Err(e) => r.warn(format!("{}: {e} (blank part: program it with cfb-module-id)", f.path.display())),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let o = opts(&args[1..]);
    let mut r = Report::default();
    println!("== {cmd}");
    match cmd.as_str() {
        "hi35990" => hi35990(&o, &mut r),
        "ltc3350" => ltc3350(&o, &mut r),
        "cell" => cell(&o, &mut r),
        "watchdog" => watchdog(&o, &mut r),
        "eeprom" => eeprom(&o, &mut r),
        _ => usage(),
    }
    println!("== {}: {} FAIL, {} WARN", if r.fail == 0 { "OK" } else { "NOT OK" }, r.fail, r.warn);
    std::process::exit(i32::from(r.fail > 0));
}
