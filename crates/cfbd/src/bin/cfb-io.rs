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
//! * ARINC 429 from Holt HI-3593 receivers over SPI (`a429_hi3593`),
//!   `--a429-spi /dev/spidev0.0[,/dev/spidev0.1]`: chip n gives channels
//!   2n and 2n+1; sent as `a429=ch:hex,...` (last token);
//! * module IDs from the ID EEPROMs (`module_eeprom`), `--module-eeproms
//!   [DIR]`: replaces `--hw` with what is actually fitted.
//!
//! Settings also from the environment, for systemd:
//! `CFB_GPIO="wow=gpioget -c gpiochip0 17;rfsw=…"`, `CFB_INVERT="rfsw"`,
//! `CFB_IMU_IIO`, `CFB_BARO_IIO`, `CFB_A429_SPI`, `CFB_A429_SPEED`,
//! `CFB_MODULE_EEPROMS`.
//!
//! Links are not reported here: cfbd's link drivers measure them.

use cfb_drivers::a429_hi3593::{Hi3593, Speed, SpidevBus};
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
            "--a429-poll-ms" => a429_poll_ms = args.next().and_then(|s| s.parse().ok()).unwrap_or(a429_poll_ms),
            "--module-eeproms" => eeproms = Some(args.next().unwrap_or_else(|| module_eeprom::SYSFS_I2C.into())),
            _ => {
                eprintln!(
                    "usage: cfb-io [--gnss DEV] [--discretes FILE] [--hw IDS | --module-eeproms DIR] [--gpio KEY=CMD;...] [--invert KEY]... \
                     [--imu-iio NAME] [--imu-rate HZ] [--baro-iio NAME] [--iio-root DIR] \
                     [--a429-spi DEV[,DEV]] [--a429-speed high|low] [--a429-aclk-div N] [--a429-poll-ms MS]"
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
            Ok(speed) => spawn_a429(devs.split(',').map(String::from).collect(), speed, a429_aclk, a429_poll_ms, a429.clone()),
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

/// Reader thread: initialise every HI-3593, then poll the FIFOs. Any
/// failure stops ARINC input (no `a429=` token): cfbd then sees the
/// aircraft data as lost and falls back to the own sensors.
fn spawn_a429(devs: Vec<String>, speed: Speed, aclk: Option<u8>, poll_ms: u64, out: Arc<Mutex<Vec<(u8, u32)>>>) {
    std::thread::spawn(move || {
        let mut chips = Vec::new();
        for (i, d) in devs.iter().enumerate() {
            let r = SpidevBus::open(d, 2_000_000).and_then(|bus| {
                let mut c = Hi3593::new(bus, 2 * i as u8);
                c.init([speed; 2], aclk).map(|_| c)
            });
            match r {
                Ok(c) => chips.push(c),
                Err(e) => {
                    eprintln!("cfb-io: ARINC 429 receiver {d}: {e}; ARINC input off");
                    return;
                }
            }
        }
        eprintln!("cfb-io: ARINC 429: {} receiver chip(s), channels 0..{}", chips.len(), 2 * chips.len());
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
                        eprintln!("cfb-io: ARINC 429 receiver channel {}: {e}; ARINC input off", c.first_channel);
                        return;
                    }
                }
            }
            if last_report.elapsed() >= Duration::from_secs(60) {
                let full: u64 = chips.iter().map(|c| c.fifo_full_events).sum();
                if dropped > 0 || full > 0 {
                    eprintln!("cfb-io: ARINC 429: {dropped} word(s) over the line limit, {full} full-FIFO poll(s) (poll faster)");
                }
                last_report = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(poll_ms));
        }
    });
}
