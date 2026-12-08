// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Hardware outputs of the integrated unit (docs/19 §5): the software half
//! of the cellular RF interlock (`cell_enable`, GPIO23) and the kick of the
//! external watchdog (TPS3431 WDI, GPIO20).
//!
//! Both lines are Linux LED-class devices from the `gpio-led` overlay with
//! `default-state = "off"`, like the status LEDs, so the GPIO numbers stay
//! in the device tree and a line nobody drives is low:
//!
//! * `cell_enable` low = modem off. The hardware AND with `WoW_ground`
//!   holds the modem off in flight whatever this line says (CFB-HLR-133);
//!   the software line adds the second condition (link permitted).
//! * The watchdog input toggles once per main-loop pass. A hung `cfbd`
//!   stops toggling and the TPS3431 resets the module (CFB-HLR-134).

use crate::led::Indicator;
use std::io;

/// `cell_enable`: high only while cellular transmission is permitted.
pub struct CellEnable<I: Indicator> {
    line: I,
    last_err: bool,
}

impl<I: Indicator> CellEnable<I> {
    /// Drives the line low at once (fail-safe start).
    pub fn new(mut line: I) -> io::Result<Self> {
        line.set(false)?;
        Ok(Self { line, last_err: false })
    }

    /// Sets the line from the link decision. Returns `Err` only on the
    /// first failure of a run of failures (for one event, not one per tick).
    pub fn update(&mut self, permitted: bool) -> Result<(), io::Error> {
        match self.line.set(permitted) {
            Ok(()) => {
                self.last_err = false;
                Ok(())
            }
            Err(e) if !self.last_err => {
                self.last_err = true;
                Err(e)
            }
            Err(_) => Ok(()),
        }
    }
}

/// Toggles the watchdog input on each `kick`.
pub struct WatchdogKick<I: Indicator> {
    line: I,
    level: bool,
}

impl<I: Indicator> WatchdogKick<I> {
    pub fn new(line: I) -> Self {
        Self { line, level: false }
    }

    pub fn kick(&mut self) -> io::Result<()> {
        self.level = !self.level;
        self.line.set(self.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone, Default)]
    struct Fake {
        writes: Rc<RefCell<Vec<bool>>>,
        fail: Rc<RefCell<bool>>,
    }
    impl Indicator for Fake {
        fn set(&mut self, on: bool) -> io::Result<()> {
            if *self.fail.borrow() {
                return Err(io::Error::other("gpio gone"));
            }
            self.writes.borrow_mut().push(on);
            Ok(())
        }
    }

    #[test]
    fn cell_enable_starts_low_follows_permission_and_reports_failure_once() {
        let f = Fake::default();
        let mut c = CellEnable::new(f.clone()).unwrap();
        assert_eq!(*f.writes.borrow(), vec![false], "driven low at start");
        c.update(true).unwrap();
        c.update(false).unwrap();
        assert_eq!(*f.writes.borrow(), vec![false, true, false]);
        *f.fail.borrow_mut() = true;
        assert!(c.update(true).is_err(), "first failure reported");
        assert!(c.update(true).is_ok(), "repeat failures not re-reported");
        *f.fail.borrow_mut() = false;
        c.update(true).unwrap();
        *f.fail.borrow_mut() = true;
        assert!(c.update(false).is_err(), "reported again after recovery");
    }

    #[test]
    fn watchdog_kick_toggles_every_call() {
        let f = Fake::default();
        let mut w = WatchdogKick::new(f.clone());
        for _ in 0..4 {
            w.kick().unwrap();
        }
        assert_eq!(*f.writes.borrow(), vec![true, false, true, false]);
    }
}
