// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Alerting: new events that match one of the alert patterns start an
//! operator-supplied program (mail, SMS gateway, chat webhook, pager):
//!
//! ```text
//! <alert-exec> <box> <type> <text>
//! ```
//!
//! No shell is involved; the event text is one argument. A watcher thread
//! polls the database, so every ingest path (UDP, SBD webhook) is covered.
//! Bounded: the same (box, text) at most once per `DEDUP_S`, at most
//! `MAX_PER_MINUTE` alerts per minute (the rest are counted and reported
//! in the next alert that goes out).

use crate::store::Store;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_PATTERNS: &str = "EXC |ADVISORY|EMERGENCY|FAULT|FILE .* discarded";
pub const DEDUP_S: u64 = 600;
pub const MAX_PER_MINUTE: usize = 30;

/// Pattern list: alternatives separated by `|`; `.*` inside an alternative
/// matches anything (enough for event texts, no regex engine needed).
pub fn matches(patterns: &str, text: &str) -> bool {
    patterns.split('|').filter(|p| !p.is_empty()).any(|alt| {
        let mut rest = text;
        let parts: Vec<&str> = alt.split(".*").collect();
        for (i, part) in parts.iter().enumerate() {
            match rest.find(part) {
                Some(pos) if i == 0 || !part.is_empty() => rest = &rest[pos + part.len()..],
                Some(_) => {}
                None => return false,
            }
        }
        true
    })
}

/// Decides which events become alerts (rate limit and dedup).
pub struct Alerter {
    pub patterns: String,
    seen: HashMap<(String, String), Instant>,
    window: (Instant, usize),
    pub suppressed: usize,
}

impl Alerter {
    pub fn new(patterns: &str) -> Self {
        Alerter { patterns: patterns.to_string(), seen: HashMap::new(), window: (Instant::now(), 0), suppressed: 0 }
    }

    /// Should this event alert now? `now` is passed in for tests.
    pub fn decide(&mut self, box_id: &str, text: &str, now: Instant) -> bool {
        if !matches(&self.patterns, text) {
            return false;
        }
        let key = (box_id.to_string(), text.to_string());
        if self.seen.get(&key).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(DEDUP_S)) {
            return false;
        }
        if now.duration_since(self.window.0) >= Duration::from_secs(60) {
            self.window = (now, 0);
        }
        if self.window.1 >= MAX_PER_MINUTE {
            self.suppressed += 1;
            return false;
        }
        self.window.1 += 1;
        self.seen.retain(|_, t| now.duration_since(*t) < Duration::from_secs(DEDUP_S));
        self.seen.insert(key, now);
        true
    }
}

/// Watch for new events and run `exec` for each alert.
pub fn spawn(store: Arc<Mutex<Store>>, exec: String, patterns: String) {
    std::thread::spawn(move || {
        let mut a = Alerter::new(&patterns);
        let mut last = store.lock().unwrap().max_frame_id().unwrap_or(0);
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let rows = store.lock().unwrap().frames_after(last, 500).unwrap_or_default();
            for (id, box_id, ty, body) in rows {
                last = id;
                if !a.decide(&box_id, &body, Instant::now()) {
                    continue;
                }
                let mut text = body.clone();
                if a.suppressed > 0 {
                    text.push_str(&format!(" (+{} alerts suppressed by the rate limit)", a.suppressed));
                    a.suppressed = 0;
                }
                match std::process::Command::new(&exec).args([&box_id, &ty, &text]).stdin(std::process::Stdio::null()).spawn() {
                    // Reap in the background so no zombie is left.
                    Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
                    Err(e) => eprintln!("cfb-ground: alert {exec}: {e}"),
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_patterns_match_event_texts() {
        let p = DEFAULT_PATTERNS;
        assert!(matches(p, "pc12-ops|EXC ITT_HIGH START itt>800.0 val=812.0"));
        assert!(matches(p, "HARD LANDING ADVISORY touchdown nz_max 2.30"));
        assert!(matches(p, "FILE flight-1.bin discarded: SHA-256 mismatch"));
        assert!(!matches(p, "FILE flight-1.bin complete, 262144 bytes"));
        assert!(!matches(p, "LANDING touchdown nz_max 1.44"));
        assert!(matches("a.*c", "xxabyyc") && !matches("a.*c", "cxa"));
    }

    #[test]
    fn alerts_deduplicated_and_rate_limited() {
        let mut a = Alerter::new("EXC ");
        let t0 = Instant::now();
        assert!(a.decide("b1", "EXC X START", t0));
        assert!(!a.decide("b1", "EXC X START", t0 + Duration::from_secs(60)), "same event within 10 min");
        assert!(a.decide("b2", "EXC X START", t0), "other box");
        assert!(a.decide("b1", "EXC X START", t0 + Duration::from_secs(DEDUP_S + 1)), "again after the dedup window");
        assert!(!a.decide("b1", "LANDING", t0), "no match");
        let mut b = Alerter::new("EXC ");
        let n = (0..100).filter(|i| b.decide("b", &format!("EXC {i}"), t0)).count();
        assert_eq!(n, MAX_PER_MINUTE);
        assert_eq!(b.suppressed, 100 - MAX_PER_MINUTE);
        assert!(b.decide("b", "EXC next", t0 + Duration::from_secs(61)), "new minute");
    }
}
