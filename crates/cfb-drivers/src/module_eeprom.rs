// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Module ID EEPROMs via the Linux `at24` driver: each EEPROM appears as a
//! file `/sys/bus/i2c/devices/<bus>-<addr>/eeprom` once the device tree (or
//! `new_device`) declares it. Reads every EEPROM below a directory and
//! decodes the CFB module record (`cfb_core::module_id`).

use cfb_core::module_id::{ModuleId, MAX_LEN};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Standard sysfs location of I²C devices.
pub const SYSFS_I2C: &str = "/sys/bus/i2c/devices";

/// One EEPROM found: its path and the decoded record or why it failed.
pub struct Found {
    pub path: PathBuf,
    pub record: Result<ModuleId, String>,
}

/// Read every `<root>/*/eeprom`, sorted by path. EEPROMs without a CFB
/// record (other devices' EEPROMs) are returned with an error, so the
/// caller decides what to report.
pub fn scan(root: &Path) -> Vec<Found> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path().join("eeprom")).filter(|p| p.is_file()).collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let mut buf = Vec::with_capacity(MAX_LEN);
            let record = std::fs::File::open(&path)
                .and_then(|f| f.take(MAX_LEN as u64).read_to_end(&mut buf))
                .map_err(|e| e.to_string())
                .and_then(|_| ModuleId::decode(&buf));
            Found { path, record }
        })
        .collect()
}

/// Module IDs of all valid records, in path order, without duplicates.
pub fn detected_ids(found: &[Found]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for f in found {
        if let Ok(r) = &f.record {
            if !ids.iter().any(|i| i == r.id()) {
                ids.push(r.id().to_string());
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_reads_records_and_reports_foreign_eeproms() {
        let root = std::env::temp_dir().join(format!("cfb-eeprom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |dev: &str, data: &[u8]| {
            std::fs::create_dir_all(root.join(dev)).unwrap();
            std::fs::write(root.join(dev).join("eeprom"), data).unwrap();
        };
        let rec = |id: &str| ModuleId::new(&[("id", id), ("pn", "CFB-MOD-1"), ("sn", "1"), ("rev", "A")]).unwrap().encode().unwrap();
        let mut base = rec("base");
        base.resize(256, 0xFF);
        put("1-0050", &base);
        put("1-0051", &rec("arinc429"));
        put("1-0052", &[0xFF; 256]); // blank
        put("1-0053", &rec("arinc429")); // second ARINC module: one ID
        std::fs::create_dir_all(root.join("1-0060")).unwrap(); // device without eeprom
        let f = scan(&root);
        assert_eq!(f.len(), 4);
        assert_eq!(detected_ids(&f), vec!["base", "arinc429"]);
        assert!(f[2].record.as_ref().unwrap_err().contains("magic"));
        assert!(scan(&root.join("missing")).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
