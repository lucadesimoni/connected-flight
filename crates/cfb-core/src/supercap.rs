// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Supercapacitor hold-up health (integrated unit, docs/19 §4): converts
//! the LTC3350 telemetry to physical values and decides what to report to
//! maintenance. Pure logic; the I²C driver is `cfb-drivers::ltc3350`.
//!
//! **Source:** Analog Devices LTC3350 data sheet Rev. D, "Capacitance and
//! ESR Measurement", "Die Temperature Sensor" and the register
//! descriptions (scaling per LSB).
//!
//! The hold-up bank is what gives the box its clean shutdown on power loss
//! (CFB-HLR-026). Capacitance falls and ESR rises as EDLCs age;
//! a weak bank shortens the hold-up time long before anything else fails,
//! so it is a maintenance item, not a flight item (CFB-HLR-136).

use serde::{Deserialize, Serialize};

/// Raw register values (16 bit each) as read from the LTC3350.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Raw {
    /// num_caps (0x1A): capacitors configured minus one.
    pub num_caps: u16,
    /// chrg_status (0x1B).
    pub chrg_status: u16,
    /// mon_status (0x1C).
    pub mon_status: u16,
    /// meas_cap (0x1E), meas_esr (0x1F).
    pub meas_cap: u16,
    pub meas_esr: u16,
    /// meas_vcap1..4 (0x20–0x23).
    pub meas_vcap_n: [u16; 4],
    /// meas_vin (0x25), meas_vcap (0x26), meas_vout (0x27).
    pub meas_vin: u16,
    pub meas_vcap: u16,
    pub meas_vout: u16,
    /// meas_dtemp (0x2A).
    pub meas_dtemp: u16,
}

/// mon_status bits.
pub mod mon {
    pub const CAPESR_ACTIVE: u16 = 1 << 0;
    pub const CAP_DONE: u16 = 1 << 3;
    pub const ESR_DONE: u16 = 1 << 4;
    pub const CAP_FAILED: u16 = 1 << 5;
    pub const ESR_FAILED: u16 = 1 << 6;
    pub const POWER_FAILED: u16 = 1 << 8;
}

/// chrg_status bits.
pub mod chrg {
    pub const STEPUP: u16 = 1 << 1;
    pub const CAPPG: u16 = 1 << 5;
    pub const PFO: u16 = 1 << 11;
}

/// Board values and limits (`[supercap]` in cfb.toml).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SupercapConfig {
    /// I²C bus device, e.g. "/dev/i2c-1" (address fixed at 0x09).
    pub i2c: String,
    /// Resistor ratio RT / RTST of the board (capacitance scale).
    pub rt_over_rtst: f64,
    /// Charge current sense resistor RSNSC in ohms (ESR scale).
    pub rsnsc_ohm: f64,
    /// `ctl_cap_scale`: true for small stacks (3.36 µF per LSB instead of 336 µF).
    #[serde(default)]
    pub cap_scale_small: bool,
    /// Capacitors in series (1–4), must match the CAP_SLCT strapping.
    #[serde(default = "default_cells")]
    pub cells: u8,
    /// Nominal stack capacitance in farads (e.g. 4 × 10 F in series = 2.5 F).
    pub nominal_f: f64,
    /// Report when the measured capacitance is below this share of nominal.
    #[serde(default = "default_min_cap_pct")]
    pub min_cap_pct: f64,
    /// Report when the measured ESR is above this (ohms).
    pub max_esr_ohm: f64,
    /// Capacitance/ESR measurement period in seconds (multiple of 10, at
    /// most 655 350 s). The test discharges the stack by 200 mV.
    #[serde(default = "default_period")]
    pub test_period_s: u32,
}

fn default_cells() -> u8 {
    4
}

fn default_min_cap_pct() -> f64 {
    80.0
}

fn default_period() -> u32 {
    86_400
}

impl SupercapConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.rt_over_rtst > 0.0 && self.rsnsc_ohm > 0.0 && self.nominal_f > 0.0 && self.max_esr_ohm > 0.0) {
            return Err("supercap: rt_over_rtst, rsnsc_ohm, nominal_f and max_esr_ohm must be > 0".into());
        }
        if !(1..=4).contains(&self.cells) {
            return Err("supercap.cells must be 1..4".into());
        }
        if !(0.0..=100.0).contains(&self.min_cap_pct) {
            return Err("supercap.min_cap_pct must be 0..100".into());
        }
        if !self.test_period_s.is_multiple_of(10) || self.test_period_s / 10 > u16::MAX as u32 {
            return Err("supercap.test_period_s must be a multiple of 10 and at most 655350".into());
        }
        Ok(())
    }

    /// Value for the cap_esr_per register (10 s per LSB).
    pub fn cap_esr_per(&self) -> u16 {
        (self.test_period_s / 10) as u16
    }
}

/// Converted values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Reading {
    pub caps: u8,
    pub vin_v: f64,
    pub vout_v: f64,
    pub vcap_v: f64,
    pub cell_v: [f64; 4],
    pub die_c: f64,
    /// Last completed measurement; `None` until one has completed.
    pub cap_f: Option<f64>,
    pub esr_ohm: Option<f64>,
    pub cap_failed: bool,
    pub esr_failed: bool,
    /// Running from the bank (backup mode) or input below the PFI threshold.
    pub on_backup: bool,
    pub cap_power_good: bool,
}

/// Scale factors from the data sheet register descriptions.
pub const VCELL_V_PER_LSB: f64 = 183.5e-6;
pub const VIN_VOUT_V_PER_LSB: f64 = 2.21e-3;
pub const VCAP_V_PER_LSB: f64 = 1.476e-3;

pub fn convert(raw: &Raw, c: &SupercapConfig) -> Reading {
    let cap_lsb = if c.cap_scale_small { 3.36e-6 } else { 336e-6 };
    Reading {
        caps: (raw.num_caps & 0b11) as u8 + 1,
        vin_v: raw.meas_vin as f64 * VIN_VOUT_V_PER_LSB,
        vout_v: raw.meas_vout as f64 * VIN_VOUT_V_PER_LSB,
        vcap_v: raw.meas_vcap as f64 * VCAP_V_PER_LSB,
        cell_v: raw.meas_vcap_n.map(|v| v as f64 * VCELL_V_PER_LSB),
        die_c: 0.028 * raw.meas_dtemp as f64 - 251.4,
        cap_f: (raw.mon_status & mon::CAP_DONE != 0).then_some(c.rt_over_rtst * cap_lsb * raw.meas_cap as f64),
        esr_ohm: (raw.mon_status & mon::ESR_DONE != 0).then_some(c.rsnsc_ohm / 64.0 * raw.meas_esr as f64),
        cap_failed: raw.mon_status & mon::CAP_FAILED != 0,
        esr_failed: raw.mon_status & mon::ESR_FAILED != 0,
        on_backup: raw.chrg_status & (chrg::STEPUP | chrg::PFO) != 0,
        cap_power_good: raw.chrg_status & chrg::CAPPG != 0,
    }
}

/// Maintenance findings for one reading. Empty = healthy.
pub fn assess(r: &Reading, c: &SupercapConfig) -> Vec<String> {
    let mut f = Vec::new();
    if r.caps != c.cells {
        f.push(format!("supercap: controller set for {} capacitors, configured {}", r.caps, c.cells));
    }
    if let Some(cap) = r.cap_f {
        if cap < c.nominal_f * c.min_cap_pct / 100.0 {
            f.push(format!("supercap: capacitance {cap:.2} F below {:.0} % of nominal {:.2} F: replace bank", c.min_cap_pct, c.nominal_f));
        }
    }
    if let Some(esr) = r.esr_ohm {
        if esr > c.max_esr_ohm {
            f.push(format!("supercap: ESR {:.0} mOhm above {:.0} mOhm: replace bank", esr * 1e3, c.max_esr_ohm * 1e3));
        }
    }
    // A failed test during a power interruption is expected (data sheet);
    // only report it with input power present.
    if (r.cap_failed || r.esr_failed) && !r.on_backup {
        f.push(format!("supercap: {} measurement failed with input power present", if r.cap_failed { "capacitance" } else { "ESR" }));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SupercapConfig {
        SupercapConfig {
            i2c: "/dev/i2c-1".into(),
            rt_over_rtst: 1.0,
            rsnsc_ohm: 0.016,
            cap_scale_small: false,
            cells: 4,
            nominal_f: 2.5,
            min_cap_pct: 80.0,
            max_esr_ohm: 0.2,
            test_period_s: 86_400,
        }
    }

    #[test]
    fn ltc3350_scaling_follows_data_sheet() {
        let raw = Raw {
            num_caps: 0b11,
            meas_cap: 7440, // 7440 × 336 µF = 2.4998 F
            meas_esr: 400,  // 0.016 / 64 × 400 = 0.1 Ω
            mon_status: mon::CAP_DONE | mon::ESR_DONE,
            meas_vin: 12670,         // × 2.21 mV = 28.0 V
            meas_vcap: 7317,         // × 1.476 mV = 10.8 V
            meas_vcap_n: [14714; 4], // × 183.5 µV = 2.70 V
            meas_dtemp: 9871,        // 0.028 × 9871 − 251.4 = 24.99 °C
            ..Default::default()
        };
        let r = convert(&raw, &cfg());
        assert_eq!(r.caps, 4);
        assert!((r.cap_f.unwrap() - 2.4998).abs() < 1e-3);
        assert!((r.esr_ohm.unwrap() - 0.1).abs() < 1e-9);
        assert!((r.vin_v - 28.0).abs() < 0.01);
        assert!((r.vcap_v - 10.8).abs() < 0.01);
        assert!((r.cell_v[0] - 2.70).abs() < 0.001);
        assert!((r.die_c - 24.988).abs() < 0.001);
        let small = SupercapConfig { cap_scale_small: true, ..cfg() };
        assert!((convert(&raw, &small).cap_f.unwrap() - 0.024998).abs() < 1e-5);
        assert!(convert(&Raw::default(), &cfg()).cap_f.is_none(), "no value before a completed test");
    }

    #[test]
    fn supercap_assessment_reports_weak_bank_only_with_power() {
        let c = cfg();
        let good = Reading {
            caps: 4,
            vin_v: 28.0,
            vout_v: 27.9,
            vcap_v: 10.8,
            cell_v: [2.7; 4],
            die_c: 30.0,
            cap_f: Some(2.4),
            esr_ohm: Some(0.08),
            cap_failed: false,
            esr_failed: false,
            on_backup: false,
            cap_power_good: true,
        };
        assert!(assess(&good, &c).is_empty());
        let weak = Reading { cap_f: Some(1.8), esr_ohm: Some(0.3), ..good };
        let f = assess(&weak, &c);
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f[0].contains("capacitance 1.80 F"));
        let failed = Reading { cap_failed: true, ..good };
        assert_eq!(assess(&failed, &c).len(), 1);
        assert!(assess(&Reading { on_backup: true, ..failed }, &c).is_empty(), "failure during power loss is expected");
        assert_eq!(assess(&good, &SupercapConfig { cells: 3, ..c.clone() }).len(), 1, "cell count mismatch");
    }

    #[test]
    fn supercap_config_limits() {
        assert!(cfg().validate().is_ok());
        assert_eq!(cfg().cap_esr_per(), 8640);
        assert!(SupercapConfig { test_period_s: 15, ..cfg() }.validate().is_err());
        assert!(SupercapConfig { test_period_s: 655_360, ..cfg() }.validate().is_err());
        assert!(SupercapConfig { rsnsc_ohm: 0.0, ..cfg() }.validate().is_err());
    }
}
