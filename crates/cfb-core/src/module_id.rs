// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Module identification record, stored in the I²C ID EEPROM of every CFB
//! module (base board and plug-in modules, docs/03 and docs/16).
//!
//! Layout. The whole record is at most `MAX_RECORD` = 128 bytes, so it fits
//! the writable lower half of a 24AA02E48 (the upper half holds the
//! factory EUI-48 and is write-protected, docs/11):
//!
//! ```text
//! offset 0  "CFBM"             magic
//!        4  1                  format version
//!        5  n (u8)             payload length
//!        6  payload (n bytes)  ASCII lines "key=value\n"
//!     6+n  CRC-16/CCITT-FALSE  over bytes 0..6+n, big-endian
//! ```
//!
//! Keys: `id` (module ID as in `Modules::expected_ids`, required), `pn`
//! (part number, required), `sn` (serial number, required), `rev`
//! (hardware revision, required); further keys are kept and ignored, so
//! the format can grow without a new version. Text payload: readable with
//! `hexdump -C` in the field. The production organisation programs it with
//! `cfb-module-id` (docs/15).

use std::collections::BTreeMap;

pub const MAGIC: &[u8; 4] = b"CFBM";
pub const VERSION: u8 = 1;
/// Largest record written: the writable half of a 24AA02E48.
pub const MAX_RECORD: usize = 128;
/// Largest record read: header 6 + payload 255 + CRC 2 (a format reader
/// accepts any length the header can express).
pub const MAX_LEN: usize = 6 + 255 + 2;
pub const REQUIRED: [&str; 4] = ["id", "pn", "sn", "rev"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleId {
    pub fields: BTreeMap<String, String>,
}

impl ModuleId {
    pub fn id(&self) -> &str {
        &self.fields["id"]
    }

    /// Build from key/value pairs; checks the required keys and the
    /// allowed characters (printable ASCII, no '=' in keys, no newlines).
    pub fn new(pairs: &[(&str, &str)]) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        for (k, v) in pairs {
            let ok = |s: &str| s.bytes().all(|b| (0x20..0x7f).contains(&b));
            if k.is_empty() || k.contains('=') || !ok(k) || !ok(v) {
                return Err(format!("invalid field '{k}={v}'"));
            }
            fields.insert(k.to_string(), v.to_string());
        }
        for r in REQUIRED {
            if fields.get(r).is_none_or(|v| v.is_empty()) {
                return Err(format!("required field '{r}' missing"));
            }
        }
        Ok(ModuleId { fields })
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let payload: String = self.fields.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        if 6 + payload.len() + 2 > MAX_RECORD {
            return Err(format!("record {} bytes, max {MAX_RECORD} (EEPROM writable area)", 6 + payload.len() + 2));
        }
        let mut b = Vec::with_capacity(payload.len() + 8);
        b.extend_from_slice(MAGIC);
        b.push(VERSION);
        b.push(payload.len() as u8);
        b.extend_from_slice(payload.as_bytes());
        b.extend_from_slice(&crc16(&b).to_be_bytes());
        Ok(b)
    }

    /// Decode an EEPROM image (may be longer than the record: the rest of
    /// the EEPROM is ignored). Every error is reported, never panics.
    pub fn decode(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 8 || &raw[..4] != MAGIC {
            return Err("no CFB module record (magic missing; blank or foreign EEPROM)".into());
        }
        if raw[4] != VERSION {
            return Err(format!("module record version {} not supported", raw[4]));
        }
        let n = raw[5] as usize;
        if raw.len() < 6 + n + 2 {
            return Err("module record truncated".into());
        }
        let crc = u16::from_be_bytes([raw[6 + n], raw[7 + n]]);
        if crc != crc16(&raw[..6 + n]) {
            return Err("module record CRC error".into());
        }
        let text = std::str::from_utf8(&raw[6..6 + n]).map_err(|_| "module record not ASCII".to_string())?;
        let pairs: Vec<(&str, &str)> = text.lines().filter(|l| !l.is_empty()).map(|l| l.split_once('=').unwrap_or((l, ""))).collect();
        ModuleId::new(&pairs)
    }
}

/// CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ModuleId {
        ModuleId::new(&[("id", "arinc429"), ("pn", "CFB-MOD-201"), ("sn", "000123"), ("rev", "B"), ("ch", "4")]).unwrap()
    }

    #[test]
    fn crc16_check_value() {
        assert_eq!(crc16(b"123456789"), 0x29B1); // CRC-16/CCITT-FALSE check value
    }

    #[test]
    fn module_record_roundtrip_in_a_blank_eeprom() {
        let rec = sample().encode().unwrap();
        let mut eeprom = vec![0xFF; 256];
        eeprom[..rec.len()].copy_from_slice(&rec);
        let m = ModuleId::decode(&eeprom).unwrap();
        assert_eq!(m, sample());
        assert_eq!(m.id(), "arinc429");
        assert_eq!(m.fields["ch"], "4", "extra keys kept");
    }

    #[test]
    fn module_record_errors_are_reported_not_panics() {
        let rec = sample().encode().unwrap();
        assert!(ModuleId::decode(&[0xFF; 256]).unwrap_err().contains("magic"));
        let mut bad = rec.clone();
        bad[10] ^= 1;
        assert!(ModuleId::decode(&bad).unwrap_err().contains("CRC"));
        assert!(ModuleId::decode(&rec[..rec.len() - 3]).unwrap_err().contains("truncated"));
        let mut v2 = rec.clone();
        v2[4] = 2;
        assert!(ModuleId::decode(&v2).unwrap_err().contains("version"));
        for n in 0..rec.len() {
            let _ = ModuleId::decode(&rec[..n]); // never panics on a short read
        }
        assert!(ModuleId::new(&[("id", "x"), ("pn", "y"), ("sn", "z")]).unwrap_err().contains("rev"));
        assert!(ModuleId::new(&[("id", "a\nb"), ("pn", "y"), ("sn", "z"), ("rev", "A")]).is_err());
        let long = "x".repeat(120);
        let big = ModuleId::new(&[("id", "base"), ("pn", "p"), ("sn", "s"), ("rev", "A"), ("note", &long)]).unwrap();
        assert!(big.encode().unwrap_err().contains("max 128"), "must fit the writable EEPROM area");
    }
}
