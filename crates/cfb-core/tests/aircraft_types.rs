// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Aircraft type profiles and example configurations (docs/07): each must
//! load, and each edge app package must be fully supported by the
//! installation it is meant for (CFB-HLR-086). Launch types: Pilatus
//! PC-12 NG/NGX, PC-12 PRO, PC-24.

use cfb_core::config::Config;
use cfb_core::edge::AppPackage;

/// (profile, app packages for it). Adding a type = one line here plus the
/// files in config/types/ and config/apps/<app>/.
const PROFILES: &[(&str, &str, &[&str])] = &[
    ("pilatus-pc12-ng-ngx", include_str!("../../../config/types/pilatus-pc12-ng-ngx.toml"), &[PC12]),
    ("pilatus-pc12-pro", include_str!("../../../config/types/pilatus-pc12-pro.toml"), &[PC12]),
    ("pilatus-pc24", include_str!("../../../config/types/pilatus-pc24.toml"), &[PC24]),
    ("turboprop-example", include_str!("../../../config/cfb-turboprop-example.toml"), &[TURBOPROP]),
    ("jet-example", include_str!("../../../config/cfb-jet-example.toml"), &[JET]),
];
const PC12: &str = include_str!("../../../config/apps/pc12/pc12-ops.toml");
const PC24: &str = include_str!("../../../config/apps/pc24/pc24-ops.toml");
const TURBOPROP: &str = include_str!("../../../config/apps/turboprop/turboprop-ops.toml");
const JET: &str = include_str!("../../../config/apps/jet/jet-ops.toml");

#[test]
fn every_type_profile_supports_its_edge_apps() {
    for (name, cfg, apps) in PROFILES {
        let c = Config::from_toml(cfg).unwrap_or_else(|e| panic!("{name}: {}", e.0));
        let avail = c.edge_params();
        for a in *apps {
            let p = AppPackage::parse(a.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(p.missing_params(&avail), Vec::<String>::new(), "{name} / {}", p.app.id);
        }
    }
}

#[test]
fn pilatus_launch_types_share_one_pc12_app_and_split_pc24_engines() {
    let pc12: Vec<Config> =
        ["pilatus-pc12-ng-ngx", "pilatus-pc12-pro"].iter().map(|n| Config::from_toml(PROFILES.iter().find(|p| p.0 == *n).unwrap().1).unwrap()).collect();
    // Same parameter set on every PC-12 variant: one app package fits all.
    assert_eq!(pc12[0].edge_params(), pc12[1].edge_params());
    let pc24 = Config::from_toml(PROFILES.iter().find(|p| p.0 == "pilatus-pc24").unwrap().1).unwrap();
    for e in ["1", "2"] {
        assert!(pc24.edge_params().contains(&format!("itt_{e}")));
    }
    // The two engines come from different receiver inputs.
    let ch = |p: &str| pc24.arinc429.labels.iter().find(|l| l.param == p).and_then(|l| l.channel);
    assert_ne!(ch("itt_1"), ch("itt_2"));
}

#[test]
fn missing_parameters_are_reported() {
    // The PC-24 app on a PC-12: engine-suffixed parameters are missing.
    let pc12 = Config::from_toml(PROFILES[0].1).unwrap();
    let p = AppPackage::parse(PC24.as_bytes()).unwrap();
    let m = p.missing_params(&pc12.edge_params());
    assert!(m.contains(&"itt_1".to_string()) && m.contains(&"n1_2".to_string()), "{m:?}");
    // Own-sensor parameters need the module: no IMU fitted -> nz_max missing.
    let no_imu = PROFILES[0].1.replace("imu      = true", "imu      = false");
    assert_ne!(no_imu, PROFILES[0].1);
    let c = Config::from_toml(&no_imu).unwrap();
    assert!(AppPackage::parse(PC12.as_bytes()).unwrap().missing_params(&c.edge_params()).contains(&"nz_max".to_string()));
}
