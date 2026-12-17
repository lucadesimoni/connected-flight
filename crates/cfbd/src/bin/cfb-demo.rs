// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! cfb-demo - a complete box without hardware: writes the `cfb-io` line
//! stream of a realistic flight (parked, engine start, taxi, take-off,
//! climb, cruise, descent, landing, shutdown) in real time, for the
//! installed configuration. Pipe it into `cfbd` instead of `cfb-io`:
//!
//! ```text
//! cfb-demo --config /etc/cfb/cfb.toml [--speed 10] [--once] [--discretes /run/cfb/discretes] | cfbd --config /etc/cfb/cfb.toml
//! ```
//!
//! * GNSS (RMC/GGA) if `modules.gnss`, IMU vibration if `modules.imu`,
//!   barometer if `modules.baro`, ARINC 429 words for every BNR label of
//!   `[[arinc429.labels]]` (values chosen from the parameter name), the
//!   weight-on-wheels and engine discretes, module IDs at start.
//! * `--speed N` compresses time N times (one line still means one second
//!   of flight time); `--once` stops after one flight instead of looping.
//! * `--discretes FILE`: the `maint` key of the discretes file is passed
//!   through, so maintenance mode works from the maintenance page.
//!
//! In cruise, ITT goes to 830 °C for 12 s (a scripted exceedance for the
//! edge app). The flight starts and ends at Buochs (LSZC). Simulated data only: it
//! tests the software chain, not sensors or avionics.

use cfb_core::arinc429::{Format, Ssm, Word};
use cfb_core::gnss::make_rmc_gga;
use cfb_core::Config;
use std::io::Write;
use std::time::Duration;

/// Flight plan segments: (end time s, name). Durations are flight time.
const PLAN: [(u64, &str); 10] = [
    (120, "parked"),
    (180, "engine start"),
    (300, "taxi out"),
    (330, "take-off roll"),
    (730, "climb"),
    (1330, "cruise"),
    (1730, "descent"),
    (1790, "landing roll"),
    (1910, "taxi in"),
    (2100, "shutdown"),
];
const LSZC: (f64, f64, f64) = (46.9744, 8.3969, 1475.0);

/// State of the aircraft at flight time `t` (s since the cycle started).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    pub wow: bool,
    pub engine: bool,
    pub gs_kt: f64,
    pub alt_ft: f64,
    pub vs_fpm: f64,
    /// Engine power 0..1 (idle ≈ 0.4).
    pub power: f64,
    /// Scripted ITT exceedance in cruise (shows the edge app at work).
    pub itt_spike: bool,
}

pub fn phase_name(t: u64) -> &'static str {
    PLAN.iter().find(|(end, _)| t < *end).map_or("shutdown", |p| p.1)
}

pub fn state(t: u64) -> State {
    let f = t as f64;
    let ramp = |a: f64, b: f64, t0: f64, t1: f64| a + (b - a) * ((f - t0) / (t1 - t0)).clamp(0.0, 1.0);
    let itt_spike = (1000..1012).contains(&t);
    let s = |wow, engine, gs, alt, vs, power| State { wow, engine, gs_kt: gs, alt_ft: alt, vs_fpm: vs, power, itt_spike };
    let elev = LSZC.2;
    match phase_name(t) {
        "parked" => s(true, false, 0.0, elev, 0.0, 0.0),
        "engine start" => s(true, true, 0.0, elev, 0.0, 0.4),
        "taxi out" => s(true, true, 12.0, elev, 0.0, 0.45),
        "take-off roll" => s(true, true, ramp(12.0, 100.0, 300.0, 330.0), elev, 0.0, 1.0),
        "climb" => s(false, true, ramp(110.0, 200.0, 330.0, 730.0), ramp(elev, 11_500.0, 330.0, 730.0), 1500.0, 0.95),
        "cruise" => s(false, true, 270.0, 11_500.0, 0.0, 0.8),
        "descent" => s(false, true, ramp(250.0, 110.0, 1330.0, 1730.0), ramp(11_500.0, elev, 1330.0, 1730.0), -1500.0, 0.5),
        "landing roll" => s(true, true, ramp(90.0, 12.0, 1730.0, 1790.0), elev, 0.0, 0.45),
        "taxi in" => s(true, true, 12.0, elev, 0.0, 0.42),
        _ => s(true, f < 1970.0, 0.0, elev, 0.0, if f < 1970.0 { 0.4 } else { 0.0 }),
    }
}

/// Track over ground: runway 06 out, a left circle in cruise, back to 24.
fn track(t: u64) -> f64 {
    match phase_name(t) {
        "cruise" => (60.0 - (t - 730) as f64 * 0.6).rem_euclid(360.0),
        "descent" | "landing roll" | "taxi in" => 240.0,
        _ => 60.0,
    }
}

/// Engineering value for an ARINC parameter name (suffix _1/_2 = engine).
pub fn param_value(param: &str, st: &State, lat: f64, lon: f64, trk: f64) -> Option<f64> {
    let base = param.strip_suffix("_1").or_else(|| param.strip_suffix("_2")).unwrap_or(param);
    let p = st.power;
    let isa = 15.0 - 1.98 * st.alt_ft / 1000.0;
    Some(match base {
        "latitude" => lat,
        "longitude" => lon,
        "ground_speed" => st.gs_kt,
        "track" => {
            if trk > 180.0 {
                trk - 360.0
            } else {
                trk
            }
        }
        "pressure_altitude" => st.alt_ft,
        "altitude_rate" => st.vs_fpm,
        "oat" => isa,
        "torque" => 100.0 * p,
        "itt" if st.itt_spike => 830.0,
        "itt" => {
            if st.engine {
                450.0 + 350.0 * p
            } else {
                isa.max(15.0)
            }
        }
        "ng" | "n1" | "n2" | "np" => {
            if st.engine {
                55.0 + 45.0 * p
            } else {
                0.0
            }
        }
        "fuel_flow" => {
            if st.engine {
                60.0 + 340.0 * p
            } else {
                0.0
            }
        }
        "oil_pressure" => {
            if st.engine {
                60.0 + 40.0 * p
            } else {
                0.0
            }
        }
        "oil_temp" => {
            if st.engine {
                55.0 + 30.0 * p
            } else {
                20.0
            }
        }
        _ => return None,
    })
}

/// Pressure (hPa) at a pressure altitude, ISA.
fn isa_hpa(alt_ft: f64) -> f64 {
    1013.25 * (1.0 - 6.8756e-6 * alt_ft).powf(5.2559)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

fn usage() -> ! {
    eprintln!("usage: cfb-demo --config FILE [--speed N] [--once] [--discretes FILE]");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let val = |k: &str| args.iter().position(|a| a == k).map(|i| args.get(i + 1).cloned().unwrap_or_else(|| usage()));
    let path = val("--config").unwrap_or_else(|| usage());
    let speed: f64 = val("--speed").map_or(1.0, |s| s.parse().unwrap_or_else(|_| usage()));
    let once = args.iter().any(|a| a == "--once");
    let discretes = val("--discretes");
    let cfg = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Config::from_toml(&s).map_err(|e| e.to_string())).unwrap_or_else(|e| {
        eprintln!("cfb-demo: {path}: {e}");
        std::process::exit(1)
    });
    let labels: Vec<_> =
        cfg.arinc429.labels.iter().filter(|l| l.format == Format::Bnr).filter_map(|l| u16::from_str_radix(&l.label, 8).ok().map(|n| (n, l))).collect();
    let m = &cfg.modules;
    eprintln!(
        "cfb-demo: {} at {speed}x, {} ARINC labels, gnss={} imu={} baro={} (simulated data)",
        cfg.aircraft.registration,
        labels.len(),
        m.gnss,
        m.imu,
        m.baro
    );
    let cycle = PLAN[PLAN.len() - 1].0;
    let pace = Duration::from_secs_f64(1.0 / speed.max(0.01));
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let (mut lat, mut lon) = (LSZC.0, LSZC.1);
    let mut out = std::io::stdout().lock();
    let mut last_phase = "";
    for n in 0u64.. {
        let t = n % cycle;
        if once && n > 0 && t == 0 {
            break;
        }
        if t == 0 {
            (lat, lon) = (LSZC.0, LSZC.1);
        }
        let st = state(t);
        let trk = track(t);
        if phase_name(t) != last_phase {
            last_phase = phase_name(t);
            eprintln!("cfb-demo: t={n} {last_phase}");
        }
        lat += st.gs_kt * trk.to_radians().cos() / 3600.0 / 60.0;
        lon += st.gs_kt * trk.to_radians().sin() / 3600.0 / 60.0 / lat.to_radians().cos();
        let maint = discretes.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|s| s.split_whitespace().any(|kv| kv == "maint=1"));
        let mut line = format!("t={n} wow={} eng={} maint={} v=27.8 rfsw=- pfail=0", u8::from(st.wow), u8::from(st.engine), u8::from(maint));
        if n == 0 {
            line.push_str(&format!(" hw={}", m.expected_ids().join(",")));
        }
        if m.baro {
            line.push_str(&format!(" baro={:.2}", isa_hpa(st.alt_ft.min(8000.0))));
        }
        if m.gnss {
            for s in make_rmc_gga(lat, lon, st.gs_kt as f32, trk as f32, st.alt_ft as f32, (36_000 + n) as u32) {
                line.push_str(" nmea=");
                line.push_str(&s);
            }
        }
        if m.imu {
            let a = if st.engine { 0.03 + 0.05 * st.power } else { 0.002 };
            let samples: Vec<String> = (0..100).map(|_| format!("{:.4},{:.4},{:.4}", a * rng.next(), a * rng.next(), -1.0 + a * rng.next())).collect();
            line.push_str(" imu=");
            line.push_str(&samples.join(";"));
        }
        let words: Vec<String> = labels
            .iter()
            .filter_map(|(n, l)| {
                let v = param_value(&l.param, &st, lat, lon, trk)?;
                let w = Word::encode_bnr(*n, l.sdi.unwrap_or(0), v, l.range, l.sig_bits, Ssm::Normal);
                Some(format!("{}:{:08x}", l.channel.unwrap_or(0), w.0))
            })
            .collect();
        if !words.is_empty() {
            line.push_str(" a429=");
            line.push_str(&words.join(","));
        }
        line.push('\n');
        if out.write_all(line.as_bytes()).and_then(|_| out.flush()).is_err() {
            return; // cfbd stopped
        }
        std::thread::sleep(pace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_flight_profile_is_consistent() {
        // On the ground with the wheels down before take-off and after landing,
        // airborne in between, engine off at both ends.
        assert!(state(0).wow && !state(0).engine);
        assert!(state(150).engine && state(150).wow);
        assert!(!state(331).wow && state(331).alt_ft > 1400.0);
        assert_eq!(state(1000).alt_ft, 11_500.0);
        assert!(state(1005).itt_spike && !state(1100).itt_spike);
        assert!(state(1750).wow && state(1750).gs_kt < 90.0);
        assert!(!state(2050).engine && state(2050).gs_kt == 0.0);
        assert_eq!(phase_name(5000), "shutdown");
        // Engine values follow the engine state; unknown names give None.
        let st = state(1000);
        assert!(param_value("torque", &st, 0.0, 0.0, 0.0).unwrap() > 50.0);
        assert!(param_value("n1_2", &st, 0.0, 0.0, 0.0).unwrap() > 90.0);
        assert_eq!(param_value("oil_pressure", &state(0), 0.0, 0.0, 0.0), Some(0.0));
        assert_eq!(param_value("unknown", &st, 0.0, 0.0, 0.0), None);
        assert_eq!(param_value("track", &st, 0.0, 0.0, 270.0), Some(-90.0));
    }
}
