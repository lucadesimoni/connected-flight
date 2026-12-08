// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! LTC3350 supercapacitor backup controller over I²C/SMBus (integrated
//! unit, docs/19 §4). Reads the telemetry for `cfb-core::supercap` and
//! schedules the capacitance/ESR test.
//!
//! **Source:** Analog Devices LTC3350 data sheet Rev. D: 7-bit address
//! 0b0001001, SMBus read word / write word, 16-bit registers on an 8-bit
//! sub-address ("Register Map", "Register Descriptions").

use cfb_core::supercap::Raw;
use std::io;

pub const ADDRESS: u16 = 0b000_1001;

/// Register sub-addresses (data sheet register map).
pub mod reg {
    pub const CAP_ESR_PER: u8 = 0x04;
    pub const CTL_REG: u8 = 0x17;
    pub const NUM_CAPS: u8 = 0x1A;
    pub const CHRG_STATUS: u8 = 0x1B;
    pub const MON_STATUS: u8 = 0x1C;
    pub const MEAS_CAP: u8 = 0x1E;
    pub const MEAS_ESR: u8 = 0x1F;
    pub const MEAS_VCAP1: u8 = 0x20;
    pub const MEAS_VIN: u8 = 0x25;
    pub const MEAS_VCAP: u8 = 0x26;
    pub const MEAS_VOUT: u8 = 0x27;
    pub const MEAS_DTEMP: u8 = 0x2A;
}

/// ctl_reg bits.
pub mod ctl {
    pub const STRT_CAPESR: u16 = 1 << 0;
    pub const CAP_SCALE: u16 = 1 << 3;
}

/// SMBus word access (read word / write word, command code = register).
pub trait SmbusWord {
    fn read_word(&mut self, reg: u8) -> io::Result<u16>;
    fn write_word(&mut self, reg: u8, v: u16) -> io::Result<()>;
}

pub struct Ltc3350<B: SmbusWord> {
    bus: B,
}

impl<B: SmbusWord> Ltc3350<B> {
    pub fn new(bus: B) -> Self {
        Self { bus }
    }

    /// Set the measurement period and scale, start a first measurement, and
    /// read both back (a missing chip or wrong address fails here).
    pub fn init(&mut self, cap_esr_per: u16, cap_scale_small: bool) -> io::Result<()> {
        self.bus.write_word(reg::CAP_ESR_PER, cap_esr_per)?;
        let scale = if cap_scale_small { ctl::CAP_SCALE } else { 0 };
        self.bus.write_word(reg::CTL_REG, scale | ctl::STRT_CAPESR)?;
        let per = self.bus.read_word(reg::CAP_ESR_PER)?;
        // ctl_strt_capesr clears itself once the cycle begins: compare scale only.
        let c = self.bus.read_word(reg::CTL_REG)? & ctl::CAP_SCALE;
        if per != cap_esr_per || c != scale {
            return Err(io::Error::other(format!("LTC3350 read-back cap_esr_per 0x{per:04x} ctl 0x{c:04x}: chip missing or wrong address")));
        }
        Ok(())
    }

    pub fn read(&mut self) -> io::Result<Raw> {
        let mut r = Raw {
            num_caps: self.bus.read_word(reg::NUM_CAPS)?,
            chrg_status: self.bus.read_word(reg::CHRG_STATUS)?,
            mon_status: self.bus.read_word(reg::MON_STATUS)?,
            meas_cap: self.bus.read_word(reg::MEAS_CAP)?,
            meas_esr: self.bus.read_word(reg::MEAS_ESR)?,
            meas_vin: self.bus.read_word(reg::MEAS_VIN)?,
            meas_vcap: self.bus.read_word(reg::MEAS_VCAP)?,
            meas_vout: self.bus.read_word(reg::MEAS_VOUT)?,
            meas_dtemp: self.bus.read_word(reg::MEAS_DTEMP)?,
            ..Default::default()
        };
        for i in 0..4 {
            r.meas_vcap_n[i] = self.bus.read_word(reg::MEAS_VCAP1 + i as u8)?;
        }
        Ok(r)
    }
}

/// Linux `/dev/i2c-N` (i2c-dev) at the LTC3350 address.
pub struct LinuxSmbus(i2cdev::linux::LinuxI2CDevice);

impl LinuxSmbus {
    pub fn open(dev: &str) -> io::Result<Self> {
        i2cdev::linux::LinuxI2CDevice::new(dev, ADDRESS).map(LinuxSmbus).map_err(io::Error::other)
    }
}

impl SmbusWord for LinuxSmbus {
    fn read_word(&mut self, reg: u8) -> io::Result<u16> {
        use i2cdev::core::I2CDevice;
        self.0.smbus_read_word_data(reg).map_err(io::Error::other)
    }
    fn write_word(&mut self, reg: u8, v: u16) -> io::Result<()> {
        use i2cdev::core::I2CDevice;
        self.0.smbus_write_word_data(reg, v).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Fake {
        regs: BTreeMap<u8, u16>,
        absent: bool,
    }
    impl SmbusWord for Fake {
        fn read_word(&mut self, r: u8) -> io::Result<u16> {
            if self.absent {
                return Err(io::Error::other("NACK"));
            }
            Ok(*self.regs.get(&r).unwrap_or(&0))
        }
        fn write_word(&mut self, r: u8, v: u16) -> io::Result<()> {
            if self.absent {
                return Err(io::Error::other("NACK"));
            }
            // The controller clears ctl_strt_capesr when the cycle begins.
            self.regs.insert(r, if r == reg::CTL_REG { v & !ctl::STRT_CAPESR } else { v });
            Ok(())
        }
    }

    #[test]
    fn ltc3350_init_schedules_test_and_reads_registers() {
        let mut d = Ltc3350::new(Fake::default());
        d.init(8640, false).unwrap();
        assert_eq!(d.bus.regs[&reg::CAP_ESR_PER], 8640);
        d.bus.regs.extend([(reg::NUM_CAPS, 3), (reg::MEAS_CAP, 7440), (reg::MEAS_VCAP1 + 3, 14714), (reg::MEAS_DTEMP, 9871)]);
        let r = d.read().unwrap();
        assert_eq!((r.num_caps, r.meas_cap, r.meas_vcap_n[3], r.meas_dtemp), (3, 7440, 14714, 9871));
        assert!(Ltc3350::new(Fake { absent: true, ..Default::default() }).init(8640, false).is_err());
    }
}
