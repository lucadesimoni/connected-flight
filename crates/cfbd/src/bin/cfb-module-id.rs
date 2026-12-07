// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! cfb-module-id - write and read module ID EEPROM records (production and
//! field check; format in `cfb_core::module_id`).
//!
//! ```text
//! cfb-module-id write --id arinc429 --pn CFB-MOD-201 --sn 000123 --rev B [--set key=value]... -o image.bin
//! cfb-module-id read  /sys/bus/i2c/devices/1-0050/eeprom   (or an image file)
//! cfb-module-id scan  [/sys/bus/i2c/devices]
//! ```
//!
//! Programming the image into the part is the production organisation's
//! step (EEPROM programmer, or `dd` into the at24 sysfs file on a unit
//! with the write-protect line released). After programming, `read`
//! verifies it.

use cfb_core::module_id::ModuleId;
use cfb_drivers::module_eeprom;
use std::path::Path;

fn usage() -> ! {
    eprintln!("usage: cfb-module-id write --id ID --pn PN --sn SN --rev REV [--set K=V]... -o FILE | read FILE | scan [DIR]");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("write") => {
            let mut pairs: Vec<(String, String)> = Vec::new();
            let mut out = None;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                let v = it.next().unwrap_or_else(|| usage()).clone();
                match a.as_str() {
                    "--id" | "--pn" | "--sn" | "--rev" => pairs.push((a[2..].to_string(), v)),
                    "--set" => {
                        let (k, val) = v.split_once('=').unwrap_or_else(|| usage());
                        pairs.push((k.to_string(), val.to_string()));
                    }
                    "-o" => out = Some(v),
                    _ => usage(),
                }
            }
            let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let img = ModuleId::new(&refs).and_then(|m| m.encode()).unwrap_or_else(|e| {
                eprintln!("cfb-module-id: {e}");
                std::process::exit(1)
            });
            let out = out.unwrap_or_else(|| usage());
            std::fs::write(&out, &img).unwrap_or_else(|e| {
                eprintln!("cfb-module-id: {out}: {e}");
                std::process::exit(1)
            });
            println!("{out}: {} bytes", img.len());
        }
        Some("read") => {
            let f = args.get(1).unwrap_or_else(|| usage());
            match std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| ModuleId::decode(&b)) {
                Ok(m) => m.fields.iter().for_each(|(k, v)| println!("{k}={v}")),
                Err(e) => {
                    eprintln!("cfb-module-id: {f}: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("scan") => {
            let dir = args.get(1).map(String::as_str).unwrap_or(module_eeprom::SYSFS_I2C);
            let found = module_eeprom::scan(Path::new(dir));
            for f in &found {
                match &f.record {
                    Ok(m) => println!("{}: {} {} sn {} rev {}", f.path.display(), m.id(), m.fields["pn"], m.fields["sn"], m.fields["rev"]),
                    Err(e) => println!("{}: {e}", f.path.display()),
                }
            }
            println!("modules: {}", module_eeprom::detected_ids(&found).join(","));
        }
        _ => usage(),
    }
}
