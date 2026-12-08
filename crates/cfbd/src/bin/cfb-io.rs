// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! cfb-io - I/O adapter for the bench / portable unit.
//!
//! Writes one line per second in the cfbd input format to stdout:
//!
//!   cfb-io --gnss /dev/ttyACM0 --discretes /run/cfb/discretes \
//!          --hw base,gnss,imu,baro,wifi,cellular_4g \
//!          --imu-iio ism330dhcx --baro-iio bmp | cfbd ...
//!
//! Sources (each optional, each a driver in `cfb-drivers`):
//! * GNSS: NMEA RMC/GGA from a serial/USB device (`nmea_serial`);
//! * IMU: accelerometer via Linux IIO at `--imu-rate` Hz (`iio::IioAccel`),
//!   sent as `imu=x,y,z;...` (g, sensor axes);
//! * barometer via Linux IIO (`iio::IioPressure`), sent as `baro=<hPa>`;
//! * discretes `wow eng maint v rfsw pfail` from a file and/or GPIO
//!   commands (`discretes`);
//! * ARINC 429 over SPI, sent as `a429=ch:hex,...` (last token):
//!   `--a429-chip hi3593` (bench, default): `--a429-spi DEV[,DEV]`, chip n
//!   gives channels 2n and 2n+1 (`a429_hi3593`);
//!   `--a429-chip hi35990` (integrated unit): one octal receiver, channels
//!   0..`[modules.arinc429] channels`, label filter in the chip from the
//!   `[[arinc429.labels]]` of `--config` (`a429_hi35990`);
//! * module IDs from the ID EEPROMs (`module_eeprom`), `--module-eeproms
//!   [DIR]`: replaces `--hw` with what is actually fitted.
//!
//! Settings also from the environment, for systemd:
//! `CFB_GPIO="wow=gpioget -c gpiochip0 17;rfsw=…"`, `CFB_INVERT="rfsw"`,
//! `CFB_IMU_IIO`, `CFB_BARO_IIO`, `CFB_A429_SPI`, `CFB_A429_SPEED`,
//! `CFB_A429_CHIP`, `CFB_CONFIG`,
//! `CFB_MODULE_EEPROMS`.
//!
//! Links are not reported here: cfbd's link drivers measure them.

use cfb_drivers::a429_hi3593::{Hi3593, Speed, SpidevBus};
use cfb_drivers::a429_hi35990::{self, ChannelSetup, Hi35990};
use cfb_drivers::{discretes, iio, module_eeprom, nmea_serial};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() {
    let mut gnss = None;
    let mut disc_file = "/run/cfb/discretes".to_string();
    let mut hw = None;
    let mut gpio: Vec<(String, String)> = Vec::new();
    let mut invert: Vec<String> = Vec::new();
    let mut imu_name = std::env::var("CFB_IMU_IIO").ok().filter(|s| !s.is_empty());
    let mut baro_name = std::env::var("CFB_BARO_IIO").ok().filter(|s| !s.is_empty());
    let mut imu_rate: u32 = 100;
    let mut iio_root = iio::SYSFS_IIO.to_string();
    let env = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
    let mut a429_spi = env("CFB_A429_SPI");
    let mut a429_speed = env("CFB_A429_SPEED").unwrap_or_else(|| "high".into());
    let mut a429_aclk: Option<u8> = None;
    let mut a429_poll_ms: u64 = 5;
    let mut a429_chip = env("CFB_A429_CHIP").unwrap_or_else(|| "hi3593".into());
    let mut config = env("CFB_CONFIG").unwrap_or_else(|| "/etc/cfb/cfb.toml".into());
    let mut eeproms = env("CFB_MODULE_EEPROMS");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--gnss" => gnss = args.next().filter(|s| !s.is_empty()),
            "--discretes" => disc_file = args.next().unwrap_or(disc_file),
            "--hw" => hw = args.next(),
            "--gpio" => gpio.extend(args.next().map(|s| discretes::parse_gpio_env(&s)).unwrap_or_default()),
            "--invert" => invert.extend(args.next()),
            "--imu-iio" => imu_name = args.next(),
            "--baro-iio" => baro_name = args.next(),
            "--imu-rate" => imu_rate = args.next().and_then(|s| s.parse().ok()).unwrap_or(imu_rate),
            "--iio-root" => iio_root = args.next().unwrap_or(iio_root),
            "--a429-spi" => a429_spi = args.next(),
            "--a429-speed" => a429_speed = args.next().unwrap_or(a429_speed),
            "--a429-aclk-div" => a429_aclk = args.next().and_then(|s| s.parse().ok()),
            "--a429-chip" => a429_chip = args.next().unwrap_or(a429_chip),
            "--config" => config = args.next().unwrap_or(config),
            "--a429-poll-ms" => a429_poll_ms = args.next().and_then(|s| s.parse().ok()).unwrap_or(a429_poll_ms),
            "--module-eeproms" => eeproms = Some(args.next().unwrap_or_else(|| module_eeprom::SYSFS_I2C.into())),
            _ => {
                eprintln!(
                    "usage: cfb-io [--gnss DEV] [--discretes FILE] [--hw IDS | --module-eeproms DIR] [--gpio KEY=CMD;...] [--invert KEY]... \
                     [--imu-iio NAME] [--imu-rate HZ] [--baro-iio NAME] [--iio-root DIR] \
                     [--a429-chip hi3593|hi35990] [--config FILE] [--a429-spi DEV[,DEV]] [--a429-speed high|low] [--a429-aclk-div N] [--a429-poll-ms MS]"
                );
                std::process::exit(2);
            }
        }
    }
    if let Ok(g) = std::env::var("CFB_GPIO") {
        gpio.extend(discretes::parse_gpio_env(&g));
    }
    if let Ok(i) = std::env::var("CFB_INVERT") {
        invert.extend(i.split_whitespace().map(String::from));
    }

    // Module IDs from the EEPROMs replace a static --hw list.
    if let Some(dir) = &eeproms {
        let found = module_eeprom::scan(Path::new(dir));
        for f in &found {
            if let Err(e) = &f.record {
                eprintln!("cfb-io: {}: {e}", f.path.display());
            }
        }
        hw = Some(module_eeprom::detected_ids(&found).join(","));
    }

    let a429 = Arc::new(Mutex::new(Vec::new()));
    if let Some(devs) = &a429_spi {
        match a429_speed.parse::<Speed>() {
            Ok(speed) => {
                let devs: Vec<String> = devs.split(',').map(String::from).collect();
                match a429_chip.as_str() {
                    "hi3593" => spawn_a429(A429Kind::Hi3593 { aclk: a429_aclk }, devs, speed, a429_poll_ms, a429.clone()),
                    "hi35990" => {
                        let setup = Box::new(hi35990_setup(&config, speed));
                        spawn_a429(A429Kind::Hi35990 { setup }, devs, speed, a429_poll_ms.min(2), a429.clone())
                    }
                    o => eprintln!("cfb-io: --a429-chip {o}: use hi3593 or hi35990"),
                }
            }
            Err(e) => eprintln!("cfb-io: {e}"),
        }
    }

    let nmea = Arc::new(Mutex::new(Vec::new()));
    if let Some(dev) = gnss {
        nmea_serial::spawn_reader(dev, nmea.clone());
    }
    let imu = Arc::new(Mutex::new(Vec::new()));
    if let Some(name) = &imu_name {
        match iio::find_device(Path::new(&iio_root), name).map(|d| iio::IioAccel::open(&d, imu_rate)) {
            Some(Ok(a)) => a.spawn(imu_rate, imu.clone()),
            Some(Err(e)) => eprintln!("cfb-io: IMU '{name}': {e}"),
            None => eprintln!("cfb-io: IMU '{name}' not found under {iio_root}"),
        }
    }
    let baro = baro_name.as_ref().and_then(|name| {
        let d = iio::find_device(Path::new(&iio_root), name);
        if d.is_none() {
            eprintln!("cfb-io: barometer '{name}' not found under {iio_root}");
        }
        d.map(|d| iio::IioPressure::open(&d))
    });

    let start = Instant::now();
    let mut stdout = std::io::stdout().lock();
    let mut first = true;
    for tick in 0u64.. {
        let d = discretes::read(&disc_file, &gpio, &invert);
        let mut line = format!("t={tick}");
        for k in discretes::KEYS {
            line.push_str(&format!(" {k}={}", d.get(k).map(String::as_str).unwrap_or("-")));
        }
        if let Some(b) = &baro {
            if let Ok(p) = b.read_hpa() {
                line.push_str(&format!(" baro={p:.2}"));
            }
        }
        for s in nmea.lock().unwrap().drain(..) {
            line.push_str(" nmea=");
            line.push_str(&s);
        }
        if first {
            if let Some(h) = &hw {
                line.push_str(&format!(" hw={h}"));
            }
            first = false;
        }
        // Bulk tokens last (cfbd input.rs order rule): IMU, then ARINC.
        let samples: Vec<[f32; 3]> = imu.lock().unwrap().drain(..).collect();
        if !samples.is_empty() {
            let v: Vec<String> = samples.iter().map(|s| format!("{:.4},{:.4},{:.4}", s[0], s[1], s[2])).collect();
            line.push_str(" imu=");
            line.push_str(&v.join(";"));
        }
        let words: Vec<(u8, u32)> = std::mem::take(&mut *a429.lock().unwrap());
        if !words.is_empty() {
            line.push_str(" a429=");
            let v: Vec<String> = words.iter().map(|(c, w)| format!("{c}:{w:08x}")).collect();
            line.push_str(&v.join(","));
        }
        if writeln!(stdout, "{line}").and_then(|_| stdout.flush()).is_err() {
            return; // cfbd went away; systemd restarts the pipeline
        }
        let next = start + Duration::from_secs(tick + 1);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

/// Most ARINC words kept per line: above the physical maximum of four
/// high-speed buses (~11 100 words/s), below the cfbd line limit.
const MAX_A429_PER_LINE: usize = 16_000;

/// Channel set-up of the octal receiver from the installed configuration:
/// channels 0..n from `[modules.arinc429]` (all eight without a readable
/// config), label filter per channel from `[[arinc429.labels]]`.
fn hi35990_setup(config: &str, speed: Speed) -> [Option<ChannelSetup>; a429_hi35990::CHANNELS] {
    let cfg = std::fs::read_to_string(config).map_err(|e| e.to_string()).and_then(|s| cfb_core::config::Config::from_toml(&s).map_err(|e| e.to_string()));
    let (n, defs) = match &cfg {
        Ok(c) => (
            c.modules.arinc429.as_ref().map_or(a429_hi35990::CHANNELS, |a| a.channels as usize),
            c.arinc429.labels.iter().filter_map(|d| u16::from_str_radix(&d.label, 8).ok().map(|l| (d.channel, l))).collect::<Vec<_>>(),
        ),
        Err(e) => {
            eprintln!("cfb-io: {config}: {e}; HI-35990: all 8 channels, no label filter");
            (a429_hi35990::CHANNELS, Vec::new())
        }
    };
    std::array::from_fn(|i| (i < n).then(|| ChannelSetup { speed, labels: a429_hi35990::label_filter(&defs, i as u8) }))
}

enum A429Kind {
    Hi3593 { aclk: Option<u8> },
    Hi35990 { setup: Box<[Option<ChannelSetup>; a429_hi35990::CHANNELS]> },
}

enum A429Chip {
    Hi3593(Hi3593<SpidevBus>),
    Hi35990(Box<Hi35990<SpidevBus>>),
}

impl A429Chip {
    fn poll(&mut self) -> std::io::Result<Vec<(u8, u32)>> {
        match self {
            A429Chip::Hi3593(c) => c.poll(),
            A429Chip::Hi35990(c) => c.poll(),
        }
    }
    fn first_channel(&self) -> u8 {
        match self {
            A429Chip::Hi3593(c) => c.first_channel,
            A429Chip::Hi35990(c) => c.first_channel,
        }
    }
    fn fifo_full_events(&self) -> u64 {
        match self {
            A429Chip::Hi3593(c) => c.fifo_full_events,
            A429Chip::Hi35990(c) => c.fifo_full_events,
        }
    }
}

/// Reader thread: initialise every receiver chip (each passes its start-up
/// self-test), then poll the FIFOs. Any failure stops ARINC input (no
/// `a429=` token): cfbd then sees the aircraft data as lost and falls back
/// to the own sensors. The HI-35990 has 4-word FIFOs: polled every ≤ 2 ms.
fn spawn_a429(kind: A429Kind, devs: Vec<String>, speed: Speed, poll_ms: u64, out: Arc<Mutex<Vec<(u8, u32)>>>) {
    std::thread::spawn(move || {
        let mut chips = Vec::new();
        let mut next_ch = 0u8;
        for d in &devs {
            let r = SpidevBus::open(d, 2_000_000).and_then(|bus| match &kind {
                A429Kind::Hi3593 { aclk } => {
                    let mut c = Hi3593::new(bus, next_ch);
                    c.init([speed; 2], *aclk).map(|_| A429Chip::Hi3593(c))
                }
                A429Kind::Hi35990 { setup } => {
                    let mut c = Hi35990::new(bus, next_ch);
                    c.init((**setup).clone()).map(|_| A429Chip::Hi35990(Box::new(c)))
                }
            });
            match r {
                Ok(c) => {
                    next_ch += match c {
                        A429Chip::Hi3593(_) => 2,
                        A429Chip::Hi35990(_) => a429_hi35990::CHANNELS as u8,
                    };
                    chips.push(c)
                }
                Err(e) => {
                    eprintln!("cfb-io: ARINC 429 receiver {d}: {e}; ARINC input off");
                    return;
                }
            }
        }
        eprintln!("cfb-io: ARINC 429: {} receiver chip(s), channels 0..{next_ch}", chips.len());
        let (mut dropped, mut last_report) = (0u64, Instant::now());
        loop {
            for c in chips.iter_mut() {
                match c.poll() {
                    Ok(w) => {
                        let mut buf = out.lock().unwrap();
                        let room = MAX_A429_PER_LINE.saturating_sub(buf.len());
                        dropped += w.len().saturating_sub(room) as u64;
                        buf.extend(w.into_iter().take(room));
                    }
                    Err(e) => {
                        eprintln!("cfb-io: ARINC 429 receiver channel {}: {e}; ARINC input off", c.first_channel());
                        return;
                    }
                }
            }
            if last_report.elapsed() >= Duration::from_secs(60) {
                let full: u64 = chips.iter().map(|c| c.fifo_full_events()).sum();
                if dropped > 0 || full > 0 {
                    eprintln!("cfb-io: ARINC 429: {dropped} word(s) over the line limit, {full} full-FIFO poll(s) (poll faster)");
                }
                last_report = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(poll_ms));
        }
    });
}
