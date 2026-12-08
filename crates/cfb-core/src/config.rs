// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Box configuration (`/etc/cfb/cfb.toml`).
//!
//! The configuration is part of the installed configuration: aircraft-specific
//! values (registration, which radios are fitted, link budgets) live here,
//! not in the software, so one software part number covers every CS-23 type.
//! The file sits on the read-only root filesystem and changes only through a
//! signed configuration update.

use crate::arinc429::{default_labels, LabelDef};
use crate::imu::{ImuConfig, Mounting};
use crate::link::{LinkKind, LinkPolicy};
use crate::modules::Modules;
use crate::phase::PhaseConfig;
use crate::reference::ReferenceConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub aircraft: Aircraft,
    /// Which hardware modules are fitted.
    pub modules: Modules,
    #[serde(default)]
    pub arinc429: ArincConfig,
    #[serde(default)]
    pub imu: ImuConfig,
    #[serde(default)]
    pub reference: ReferenceConfig,
    #[serde(default)]
    pub phase: PhaseConfig,
    pub links: BTreeMap<LinkKind, LinkPolicy>,
    pub queue: QueueConfig,
    pub reporting: Reporting,
    pub update: UpdateConfig,
    #[serde(default)]
    pub edge: EdgeConfig,
    #[serde(default)]
    pub ota: OtaConfig,
    /// Ground transport over IP bearers. Absent = links driven by cfb-io
    /// status only (no transport in this process).
    #[serde(default)]
    pub transport: Option<TransportConfig>,
    /// Commands that switch each radio on/off (software RF inhibit).
    #[serde(default)]
    pub rf: BTreeMap<LinkKind, RfCommands>,
    /// Physical radio switch (portable unit): links behind it.
    #[serde(default)]
    pub rf_switch: Option<RfSwitchConfig>,
    #[serde(default)]
    pub power: PowerConfig,
    /// Status lights (sysfs LED class paths).
    #[serde(default)]
    pub status_leds: Option<StatusLedConfig>,
    /// Supercapacitor hold-up health (LTC3350, integrated unit).
    #[serde(default)]
    pub supercap: Option<crate::supercap::SupercapConfig>,
    /// Hardware outputs of the integrated unit (docs/19 §5).
    #[serde(default)]
    pub outputs: Option<OutputsConfig>,
    /// Iridium SBD modem (non-IP). Mutually exclusive with an IP bearer
    /// for `iridium` in `[transport]`.
    #[serde(default)]
    pub sbd: Option<SbdConfig>,
    #[serde(default)]
    pub maintenance: MaintenanceConfig,
    /// File upload from an outbox directory (ground links only).
    #[serde(default)]
    pub files: Option<FilesConfig>,
}

/// Files placed in `outbox` (flight data, avionics data logs, QAR copies)
/// are sent to the ground as `FileChunk` frames (`filexfer`), bulk
/// priority, so only over ground links. A queued file is moved to
/// `outbox/sent/`; the queue snapshot keeps its chunks across restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilesConfig {
    pub outbox: String,
    /// Larger files are left in the outbox (default 64 MiB).
    #[serde(default = "default_max_file")]
    pub max_file_bytes: usize,
}

fn default_max_file() -> usize {
    64 * 1024 * 1024
}

/// Status snapshot for the maintenance page (`cfb-maint`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceConfig {
    /// Written once a second (tmpfs). Empty = off.
    pub status_path: String,
}

impl Default for MaintenanceConfig {
    fn default() -> Self {
        Self { status_path: "/run/cfb/status.json".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfSwitchConfig {
    /// Links whose hardware the switch powers (e.g. ["cellular"]).
    pub links: Vec<LinkKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerConfig {
    /// After the power-fail input has been active this long: final queue
    /// snapshot and `off_cmd`.
    pub shutdown_after_s: f64,
    pub off_cmd: Vec<String>,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self { shutdown_after_s: 5.0, off_cmd: vec!["systemctl".into(), "poweroff".into()] }
    }
}

/// LED-class paths of the integrated unit's output lines (gpio-led overlay,
/// default off). Absent = not fitted (portable kit).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutputsConfig {
    /// `cell_enable` into the RF interlock AND gate (CFB-HLR-133).
    #[serde(default)]
    pub cell_enable: Option<String>,
    /// External watchdog input, toggled every main-loop pass (CFB-HLR-134).
    #[serde(default)]
    pub watchdog_kick: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusLedConfig {
    pub green: String,
    pub amber: String,
    pub red: String,
    /// Seconds without a valid GNSS position before the GNSS fault shows.
    #[serde(default = "thirty")]
    pub gnss_fault_after_s: f64,
}

fn thirty() -> f64 {
    30.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SbdConfig {
    /// Serial device of the 9602/9603 modem (19200 8N1).
    pub device: String,
    /// Minimum signal bars (0..5) to start a session.
    #[serde(default = "two")]
    pub min_signal: u8,
    /// Message size limit (340 for 9602/9603).
    #[serde(default = "mo_max")]
    pub max_mo: usize,
}

fn two() -> u8 {
    2
}
fn mo_max() -> usize {
    340
}

/// Radio on/off commands, run by cfbd when `LinkManager::tx_permitted`
/// changes, and "off" re-asserted every `reassert_s` while inhibited.
/// Until the hardware WoW interlock exists (e.g. a portable unit) this is
/// what keeps cellular off in flight (CFB-HLR-024).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RfCommands {
    pub on: Vec<String>,
    pub off: Vec<String>,
    #[serde(default = "sixty")]
    pub reassert_s: u64,
}

fn sixty() -> u64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EdgeConfig {
    /// Signed ASCI listing the approved app packages (`<asci>.sig` beside it).
    #[serde(default)]
    pub asci: Option<String>,
    /// Directories with `<app>.toml` + `<app>.toml.sig`.
    #[serde(default)]
    pub app_dirs: Vec<String>,
    #[serde(default)]
    pub limits: crate::edge::Limits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaConfig {
    pub enabled: bool,
    /// Package location: `<base_url>/{asci.toml,manifest.toml,bundle.raucb}` + `.sig`.
    pub base_url: String,
    pub download_dir: String,
    /// In-flight links allowed for *downloading* (never installing), e.g.
    /// ["leo_sat"]. Empty = download on ground only.
    #[serde(default)]
    pub inflight_download_links: Vec<LinkKind>,
    pub retry_s: f64,
}

impl Default for OtaConfig {
    fn default() -> Self {
        Self { enabled: false, base_url: String::new(), download_dir: "/data/updates".into(), inflight_download_links: vec![], retry_s: 300.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportConfig {
    /// Ground service address inside the tunnels, e.g. "10.66.0.1:7400".
    pub ground: String,
    /// Resend an unacked message after this many seconds.
    pub retry_s: u64,
    pub bearers: BTreeMap<LinkKind, BearerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BearerConfig {
    /// Local tunnel address for this bearer, e.g. "10.66.4.2:0". Policy
    /// routing by source address sends the traffic over the right bearer.
    pub local: String,
    /// Tunnel interface, checked for operstate (e.g. "wg-leo").
    #[serde(default)]
    pub iface: Option<String>,
    pub nominal_bps: u32,
    /// Keepalive interval when idle; 0 = none (metered links).
    pub keepalive_s: u64,
    /// Link counts as down after no reply for this long.
    pub down_after_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Aircraft {
    pub registration: String,
    pub icao24: String,
    pub aircraft_type: String,
    /// Electrical system nominal voltage: 14 or 28.
    pub bus_voltage: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArincConfig {
    /// Receiver delivers the label already bit-reversed (natural order).
    #[serde(default)]
    pub label_reversed: bool,
    /// Labels to decode, from the source LRU's ICD.
    #[serde(default = "default_labels")]
    pub labels: Vec<LabelDef>,
}

impl Default for ArincConfig {
    fn default() -> Self {
        Self { label_reversed: false, labels: default_labels() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueConfig {
    pub max_bytes: usize,
    pub snapshot_path: String,
    pub snapshot_interval_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reporting {
    /// Position report interval in flight, seconds.
    pub position_interval_air_s: u64,
    /// Position report interval on ground, seconds (0 = off).
    pub position_interval_ground_s: u64,
    /// Lifetime of a queued position report; older ones are useless.
    pub position_ttl_s: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateConfig {
    pub hw_part_number: String,
    pub min_supply_v: f32,
    /// Hex-encoded Ed25519 public keys of the design organisation.
    pub trusted_keys: Vec<String>,
}

#[derive(Debug)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "config error: {}", self.0)
    }
}

impl Config {
    /// Every parameter edge apps can read on this installation: the box's
    /// own, those of the fitted sensor modules and every ARINC 429 label
    /// parameter (if the ARINC module is fitted). Used by the compatibility
    /// check `cfbd --check` (CFB-HLR-086).
    pub fn edge_params(&self) -> std::collections::BTreeSet<String> {
        use crate::edge::{BARO_PARAMS, BOX_PARAMS, IMU_PARAMS};
        let mut p: std::collections::BTreeSet<String> = BOX_PARAMS.iter().map(|s| s.to_string()).collect();
        if self.modules.imu {
            p.extend(IMU_PARAMS.iter().map(|s| s.to_string()));
        }
        if self.modules.baro {
            p.extend(BARO_PARAMS.iter().map(|s| s.to_string()));
        }
        if self.modules.arinc429.is_some() {
            p.extend(self.arinc429.labels.iter().map(|l| l.param.clone()));
        }
        p
    }

    pub fn from_toml(s: &str) -> Result<Self, ConfigError> {
        let c: Config = toml::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        c.validate()?;
        Ok(c)
    }

    /// Reject configurations that would break a safety rule, so a bad file
    /// can't be loaded at all (CFB-HLR-050).
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(s) = &self.supercap {
            s.validate().map_err(ConfigError)?;
        }
        for k in [LinkKind::Cellular, LinkKind::Wifi] {
            if let Some(p) = self.links.get(&k) {
                if !p.ground_only {
                    return Err(ConfigError(format!("{k:?} must be ground_only")));
                }
            }
        }
        if !(self.aircraft.bus_voltage == 14 || self.aircraft.bus_voltage == 28) {
            return Err(ConfigError("bus_voltage must be 14 or 28".into()));
        }
        if self.phase.ground_speed_kt >= self.phase.airborne_speed_kt {
            return Err(ConfigError("phase.ground_speed_kt must be below airborne_speed_kt".into()));
        }
        self.trusted_verifying_keys()?;
        self.validate_modules()?;
        if let Some(tr) = &self.transport {
            tr.ground.parse::<std::net::SocketAddr>().map_err(|_| ConfigError("transport.ground must be ip:port".into()))?;
            for (k, b) in &tr.bearers {
                if !self.modules.has_link(*k) {
                    return Err(ConfigError(format!("transport bearer {k:?} without its module")));
                }
                b.local.parse::<std::net::SocketAddr>().map_err(|_| ConfigError(format!("bearer {k:?}: bad local address")))?;
            }
        }
        if let Some(sw) = &self.rf_switch {
            for k in &sw.links {
                if !self.modules.has_link(*k) {
                    return Err(ConfigError(format!("rf_switch: {k:?} not fitted")));
                }
            }
        }
        if let Some(sbd) = &self.sbd {
            if !self.modules.has_link(LinkKind::Iridium) {
                return Err(ConfigError("sbd configured but no iridium satcom module".into()));
            }
            if self.transport.as_ref().is_some_and(|t| t.bearers.contains_key(&LinkKind::Iridium)) {
                return Err(ConfigError("iridium: use either [sbd] or an IP bearer, not both".into()));
            }
            if !(20..=340).contains(&sbd.max_mo) || sbd.min_signal > 5 {
                return Err(ConfigError("sbd: max_mo 20..340, min_signal 0..5".into()));
            }
        }
        if self.power.off_cmd.is_empty() {
            return Err(ConfigError("power.off_cmd must not be empty".into()));
        }
        for (k, c) in &self.rf {
            if !self.modules.has_link(*k) {
                return Err(ConfigError(format!("rf commands for {k:?} without its module")));
            }
            if c.on.is_empty() || c.off.is_empty() {
                return Err(ConfigError(format!("rf {k:?}: on and off commands required")));
            }
        }
        for k in &self.ota.inflight_download_links {
            if matches!(self.links.get(k), Some(p) if p.ground_only) {
                return Err(ConfigError(format!("ota: {k:?} is ground-only, cannot be an in-flight download link")));
            }
        }
        if self.reporting.position_interval_air_s == 0 {
            return Err(ConfigError("position_interval_air_s must be > 0".into()));
        }
        Ok(())
    }
}

impl Config {
    /// CFB-HLR-071: every enabled link and every configured input must have
    /// its hardware module fitted.
    fn validate_modules(&self) -> Result<(), ConfigError> {
        self.modules.validate().map_err(ConfigError)?;
        for (k, p) in &self.links {
            if p.enabled && !self.modules.has_link(*k) {
                return Err(ConfigError(format!("link {k:?} enabled but its module is not fitted")));
            }
        }
        if let Some(a) = &self.modules.arinc429 {
            crate::arinc429::Decoder::new(self.arinc429.labels.clone()).map_err(ConfigError)?;
            for l in &self.arinc429.labels {
                if l.channel.is_some_and(|c| c >= a.channels) {
                    return Err(ConfigError(format!("ARINC label {} on channel beyond module", l.label)));
                }
            }
        }
        if self.modules.imu {
            Mounting::parse(&self.imu.axes).map_err(ConfigError)?;
        }
        Ok(())
    }

    /// Parse `update.trusted_keys`. An invalid key is a configuration error,
    /// never silently skipped.
    pub fn trusted_verifying_keys(&self) -> Result<Vec<ed25519_dalek::VerifyingKey>, ConfigError> {
        self.update
            .trusted_keys
            .iter()
            .map(|h| {
                let h = h.trim();
                let bytes: Option<Vec<u8>> = (h.len() == 64).then(|| (0..64).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).ok()).collect()).flatten();
                bytes
                    .and_then(|b| <[u8; 32]>::try_from(b).ok())
                    .and_then(|b| ed25519_dalek::VerifyingKey::from_bytes(&b).ok())
                    .ok_or_else(|| ConfigError(format!("invalid trusted key {h}")))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../config/cfb.toml");
    const MINIMAL: &str = include_str!("../../../config/cfb-minimal.toml");
    const TURBOPROP: &str = include_str!("../../../config/cfb-turboprop-example.toml");

    #[test]
    fn turboprop_example_parses_with_transport_ota_and_edge() {
        let c = Config::from_toml(TURBOPROP).unwrap();
        let tr = c.transport.as_ref().unwrap();
        assert_eq!(tr.bearers.len(), 4);
        assert!(c.ota.enabled && c.ota.inflight_download_links == vec![LinkKind::LeoSat]);
        assert_eq!(c.edge.app_dirs.len(), 2);
    }

    #[test]
    fn inflight_download_over_cellular_rejected() {
        let bad = TURBOPROP.replace("inflight_download_links = [\"leo_sat\"]", "inflight_download_links = [\"cellular\"]");
        assert_ne!(bad, TURBOPROP);
        assert!(Config::from_toml(&bad).unwrap_err().0.contains("ground-only"));
    }

    #[test]
    fn example_app_package_parses() {
        let p = crate::edge::AppPackage::parse(include_bytes!("../../../config/apps/turboprop/turboprop-ops.toml")).unwrap();
        assert_eq!(p.exceedance.len(), 4);
        assert_eq!(p.trend.len(), 1);
    }

    const BENCH: &str = include_str!("../../../config/cfb-bench-pi5.toml");

    #[test]
    fn bench_config_parses_with_rf_and_transport() {
        let c = Config::from_toml(BENCH).unwrap();
        assert!(c.rf.contains_key(&LinkKind::Cellular) && c.rf.contains_key(&LinkKind::Wifi));
        assert_eq!(c.transport.unwrap().bearers.len(), 2);
        assert!(c.modules.satcom.is_empty() && c.modules.arinc429.is_none());
    }

    const PORTABLE: &str = include_str!("../../../config/cfb-portable-pi5.toml");

    #[test]
    fn portable_kit_config_parses() {
        let c = Config::from_toml(PORTABLE).unwrap();
        assert!(c.modules.imu && c.modules.baro);
        assert_eq!(c.rf_switch.unwrap().links, vec![LinkKind::Cellular]);
        assert!(c.status_leds.is_some());
        assert_eq!(c.sbd.unwrap().max_mo, 340);
    }

    #[test]
    fn sbd_without_iridium_module_rejected() {
        let bad = PORTABLE
            .replace("satcom   = [\"iridium\"]", "satcom   = []")
            .replace("[links.iridium]\nenabled             = true", "[links.iridium]\nenabled             = false");
        assert!(Config::from_toml(&bad).unwrap_err().0.contains("sbd"));
    }

    #[test]
    fn minimal_config_parses() {
        let c = Config::from_toml(MINIMAL).unwrap();
        assert!(c.modules.arinc429.is_none());
        assert!(c.modules.satcom.is_empty());
    }

    #[test]
    fn enabled_link_without_module_rejected() {
        let bad = MINIMAL.replacen("[links.cellular]\nenabled = true", "[links.iridium]\nenabled = true", 1);
        assert_ne!(bad, MINIMAL);
        let err = Config::from_toml(&bad).unwrap_err().0;
        assert!(err.contains("not fitted"), "{err}");
    }

    #[test]
    fn example_config_parses() {
        let c = Config::from_toml(EXAMPLE).unwrap();
        assert!(c.links.contains_key(&LinkKind::Iridium));
        assert!(c.links[&LinkKind::Cellular].ground_only);
    }

    #[test]
    fn cellular_in_flight_is_rejected() {
        let bad = EXAMPLE.replacen("[links.cellular]\nenabled = true\nground_only = true", "[links.cellular]\nenabled = true\nground_only = false", 1);
        assert_ne!(bad, EXAMPLE, "test must actually modify the config");
        assert!(Config::from_toml(&bad).is_err());
    }
}
