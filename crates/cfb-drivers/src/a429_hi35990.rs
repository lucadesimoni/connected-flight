// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! ARINC 429 receiver: Holt HI-35990 octal receiver over SPI (production
//! part of the integrated unit, docs/19 §6.2). Also fits the HI-35960/70/80
//! and their drop-in predecessors HI-3596/97/98/99: same instruction set.
//!
//! The HI-35990 has **no transmitter output** (ordering table: digital
//! transmitter "N"; TX1/TX0 pins absent). Its internal transmit register
//! only feeds the receivers in loopback self-test, which this driver uses
//! as the start-up built-in test.
//!
//! **Source:** Holt DS35980 Rev. New (08/2022), Table 2 (instructions),
//! Table 3 (control register), Table 4 (status register), Table 5 (bit
//! mapping), Table 12 (SPI timing: SCK period ≥ 130 ns). Data are clocked
//! in on the rising SCK edge, MSB first; SPI mode 0.
//!
//! Points that matter for the design:
//! * The receive FIFO holds only **4 words** per channel. The driver
//!   therefore loads the configured labels into the chip's label memory
//!   (up to 16 per channel), so only wanted words reach the FIFO.
//! * Control registers are **not initialised** at power-up and master reset
//!   does not clear them: every channel is written at start; unused
//!   channels are held in reset (CR3), as the datasheet recommends.
//! * Writing a control register clears that channel's FIFO **and label
//!   memory**: labels are always loaded after the control register.
//! * Words are delivered in the `cfb-core` [`Word`](cfb_core::arinc429::Word)
//!   order with CR9 = 1 (ARINC bit n at bit n−1): `[arinc429]
//!   label_reversed = false`. The 32nd bit is passed through unchanged
//!   (CR4 = 0); the decoder checks parity.

use crate::a429_hi3593::{Speed, SpiTransfer};
use std::io;
use std::time::Duration;

/// Instruction op codes (lower nibble; the upper nibble is the channel 1–8
/// for channel-specific instructions). DS35980 Table 2.
pub mod op {
    pub const LOAD_LABELS: u8 = 0x1;
    pub const READ_LABELS: u8 = 0x2;
    pub const READ_FIFO: u8 = 0x3;
    pub const WRITE_CONTROL: u8 = 0x4;
    pub const READ_CONTROL: u8 = 0x5;
    pub const READ_STATUS: u8 = 0x06;
    pub const MASTER_RESET: u8 = 0x07;
    pub const TEST_WORD_HIGH: u8 = 0x08;
    pub const TEST_WORD_LOW: u8 = 0x09;
}

/// Control register bits (DS35980 Table 3).
pub mod cr {
    /// 1 = low speed (ACLK/80), 0 = high speed (ACLK/10).
    pub const RATE_LOW: u16 = 1 << 0;
    /// Label recognition enabled.
    pub const LABEL_REC: u16 = 1 << 2;
    /// Hold the receiver in reset (channel disabled).
    pub const RESET: u16 = 1 << 3;
    /// 1 = normal operation, 0 = loopback from the transmit register.
    pub const NORMAL: u16 = 1 << 5;
    /// 1 = label bit order as received (gives the `Word` bit order).
    pub const LABEL_ORDER: u16 = 1 << 9;
}

pub const CHANNELS: usize = 8;
/// Receive FIFO depth per channel (words).
pub const FIFO_DEPTH: usize = 4;
/// Label memory entries per channel.
pub const LABEL_SLOTS: usize = 16;

/// Per-channel set-up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSetup {
    pub speed: Speed,
    /// Labels to accept (natural value, e.g. 0o310). `None` = all labels.
    /// At most [`LABEL_SLOTS`]; [`label_filter`] builds it from the config.
    pub labels: Option<Vec<u8>>,
}

/// Label filter for one channel from the configured labels (natural label
/// values, `channel` 0-based). `None` (accept all) when no label applies or
/// more than 16 do: the chip can hold only 16.
pub fn label_filter(defs: &[(Option<u8>, u16)], channel: u8) -> Option<Vec<u8>> {
    let mut v: Vec<u8> = defs.iter().filter(|(c, l)| c.is_none_or(|c| c == channel) && *l <= 0o377).map(|(_, l)| *l as u8).collect();
    v.sort_unstable();
    v.dedup();
    (!v.is_empty() && v.len() <= LABEL_SLOTS).then_some(v)
}

/// Label of the loopback test word. Not symmetric under bit reversal, so a
/// wrong bit-order assumption fails the test.
pub const TEST_LABEL: u8 = 0o376;
/// Loopback test word (Word order): test label, 0101… data pattern so a
/// stuck or swapped bit shows.
pub const TEST_WORD: u32 = 0x5555_5500 | TEST_LABEL.reverse_bits() as u32;

pub struct Hi35990<S: SpiTransfer> {
    spi: S,
    /// Channel number (0-based) of receiver 1.
    pub first_channel: u8,
    setup: [Option<ChannelSetup>; CHANNELS],
    pub words: [u64; CHANNELS],
    /// Polls that found a channel's FIFO full (words may have been lost).
    pub fifo_full_events: u64,
    /// Wait for the loopback word to arrive; injected so tests do not sleep.
    sleep: fn(Duration),
}

impl<S: SpiTransfer> Hi35990<S> {
    pub fn new(spi: S, first_channel: u8) -> Self {
        Self { spi, first_channel, setup: Default::default(), words: [0; CHANNELS], fifo_full_events: 0, sleep: std::thread::sleep }
    }

    #[cfg(test)]
    fn with_sleep(mut self, f: fn(Duration)) -> Self {
        self.sleep = f;
        self
    }

    fn cmd(&mut self, opcode: u8, data: &[u8], read: usize) -> io::Result<Vec<u8>> {
        let mut tx = Vec::with_capacity(1 + data.len() + read);
        tx.push(opcode);
        tx.extend_from_slice(data);
        tx.resize(1 + data.len() + read, 0);
        let rx = self.spi.transfer(&tx)?;
        if rx.len() != tx.len() {
            return Err(io::Error::other("SPI transfer returned a short buffer"));
        }
        Ok(rx[1 + data.len()..].to_vec())
    }

    fn ch_op(rx: usize, op: u8) -> u8 {
        ((rx as u8 + 1) << 4) | op
    }

    fn control_value(s: &ChannelSetup, loopback: bool) -> u16 {
        let mut v = cr::LABEL_ORDER;
        if s.speed == Speed::Low {
            v |= cr::RATE_LOW;
        }
        if s.labels.is_some() {
            v |= cr::LABEL_REC;
        }
        if !loopback {
            v |= cr::NORMAL;
        }
        v
    }

    fn write_control(&mut self, rx: usize, v: u16) -> io::Result<()> {
        self.cmd(Self::ch_op(rx, op::WRITE_CONTROL), &v.to_be_bytes(), 0)?;
        let got = u16::from_be_bytes(self.cmd(Self::ch_op(rx, op::READ_CONTROL), &[], 2)?.try_into().unwrap());
        // CR10..CR15 read back as 0.
        if got != v & 0x03FF {
            return Err(io::Error::other(format!(
                "HI-35990 receiver {} control register reads 0x{got:04x}, wrote 0x{v:04x}: chip missing or wiring fault",
                rx + 1
            )));
        }
        Ok(())
    }

    /// Load the label memory (16 bytes; padded with duplicates, as the
    /// datasheet requires) and read it back.
    fn load_labels(&mut self, rx: usize, labels: &[u8]) -> io::Result<()> {
        let mut mem = [labels[0]; LABEL_SLOTS];
        mem[..labels.len()].copy_from_slice(labels);
        self.cmd(Self::ch_op(rx, op::LOAD_LABELS), &mem, 0)?;
        let got = self.cmd(Self::ch_op(rx, op::READ_LABELS), &[], LABEL_SLOTS)?;
        if got != mem {
            return Err(io::Error::other(format!("HI-35990 receiver {} label memory read-back differs", rx + 1)));
        }
        Ok(())
    }

    fn status(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.cmd(op::READ_STATUS, &[], 2)?.try_into().unwrap()))
    }

    fn read_fifo(&mut self, rx: usize) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.cmd(Self::ch_op(rx, op::READ_FIFO), &[], 4)?.try_into().unwrap()))
    }

    /// Configure all eight receivers. `setup[i] = None` holds receiver i in
    /// reset. Each used receiver then passes the loopback test: the test
    /// word sent through the transmit register must arrive in its FIFO
    /// bit-exact (this also proves the label filter and the bit order).
    pub fn init(&mut self, setup: [Option<ChannelSetup>; CHANNELS]) -> io::Result<()> {
        for s in setup.iter().flatten() {
            if let Some(l) = &s.labels {
                if l.is_empty() || l.len() > LABEL_SLOTS {
                    return Err(io::Error::other("label filter must hold 1 to 16 labels"));
                }
            }
        }
        self.cmd(op::MASTER_RESET, &[], 0)?;
        for (rx, s) in setup.iter().enumerate() {
            match s {
                None => self.write_control(rx, cr::RESET | cr::NORMAL)?,
                Some(s) => self.loopback_test(rx, s)?,
            }
        }
        // Normal operation; labels after the control register (the write
        // clears the label memory).
        for (rx, s) in setup.iter().enumerate() {
            if let Some(s) = s {
                self.write_control(rx, Self::control_value(s, false))?;
                if let Some(l) = &s.labels {
                    self.load_labels(rx, &l.clone())?;
                }
            }
        }
        self.setup = setup;
        Ok(())
    }

    fn loopback_test(&mut self, rx: usize, s: &ChannelSetup) -> io::Result<()> {
        // In loopback with the channel's own filter plus the test label.
        let filter = s.labels.as_ref().map(|l| {
            let mut v = l.clone();
            if v.len() < LABEL_SLOTS && !v.contains(&TEST_LABEL) {
                v.push(TEST_LABEL);
            }
            v
        });
        let ls = ChannelSetup { speed: s.speed, labels: filter.clone() };
        self.write_control(rx, Self::control_value(&ls, true))?;
        if let Some(l) = &filter {
            self.load_labels(rx, l)?;
        }
        // The first bit shifted in is the first bit sent (ARINC bit 1).
        let test_op = if s.speed == Speed::Low { op::TEST_WORD_LOW } else { op::TEST_WORD_HIGH };
        self.cmd(test_op, &TEST_WORD.reverse_bits().to_be_bytes(), 0)?;
        // 36 bit times plus margin: 0.5 ms high speed, 3 ms low speed.
        let wait = if s.speed == Speed::Low { 6 } else { 1 };
        for _ in 0..5 {
            (self.sleep)(Duration::from_millis(wait));
            if self.status()? & (1 << rx) == 0 {
                let got = self.read_fifo(rx)?;
                if got != TEST_WORD {
                    return Err(io::Error::other(format!(
                        "HI-35990 receiver {} loopback word 0x{got:08x}, expected 0x{TEST_WORD:08x}: bit order or wiring fault",
                        rx + 1
                    )));
                }
                return Ok(());
            }
        }
        if filter.as_ref().is_some_and(|f| !f.contains(&TEST_LABEL)) {
            // 16 labels configured, no room for the test label: the filter
            // rejected the test word. Accept, the control read-back passed.
            return Ok(());
        }
        Err(io::Error::other(format!("HI-35990 receiver {}: loopback word not received", rx + 1)))
    }

    /// Drain all receive FIFOs: `(channel, word)`, bounded to the FIFO depth
    /// per channel per call.
    pub fn poll(&mut self) -> io::Result<Vec<(u8, u32)>> {
        let mut out = Vec::new();
        let st = self.status()?;
        if st >> 8 != 0 {
            self.fifo_full_events += (st >> 8).count_ones() as u64;
        }
        for rx in 0..CHANNELS {
            if self.setup[rx].is_none() {
                continue;
            }
            let mut empty = st & (1 << rx) != 0;
            for _ in 0..FIFO_DEPTH {
                if empty {
                    break;
                }
                let w = self.read_fifo(rx)?;
                out.push((self.first_channel + rx as u8, w));
                self.words[rx] += 1;
                empty = self.status()? & (1 << rx) != 0;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Emulated HI-35990 following DS35980 Tables 2–5.
    #[derive(Default)]
    struct Chip {
        control: [u16; CHANNELS],
        labels: [[u8; LABEL_SLOTS]; CHANNELS],
        fifo: [VecDeque<u32>; CHANNELS],
        /// Simulated bus words per channel (Word order), delivered on poll.
        bus: [Vec<u32>; CHANNELS],
        dead: bool,
        /// Swap the label byte order on delivery (wrong CR9 assumption).
        wrong_order: bool,
    }

    impl Chip {
        fn deliver(&mut self, rx: usize, w: u32) {
            let c = self.control[rx];
            if c & cr::RESET != 0 {
                return;
            }
            let label = ((w & 0xFF) as u8).reverse_bits();
            if c & cr::LABEL_REC != 0 && !self.labels[rx].contains(&label) {
                return;
            }
            let w = if self.wrong_order || c & cr::LABEL_ORDER == 0 { (w & !0xFF) | ((w & 0xFF) as u8).reverse_bits() as u32 } else { w };
            if self.fifo[rx].len() == FIFO_DEPTH {
                self.fifo[rx].pop_back();
            }
            self.fifo[rx].push_back(w);
        }
    }

    impl SpiTransfer for Chip {
        fn transfer(&mut self, tx: &[u8]) -> io::Result<Vec<u8>> {
            let mut rx = vec![0u8; tx.len()];
            if self.dead {
                return Ok(vec![0xFF; tx.len()]);
            }
            let (ch, opc) = ((tx[0] >> 4) as usize, tx[0] & 0x0F);
            let i = ch.wrapping_sub(1);
            match opc {
                op::LOAD_LABELS => self.labels[i].copy_from_slice(&tx[1..17]),
                op::READ_LABELS => rx[1..17].copy_from_slice(&self.labels[i]),
                op::READ_FIFO => {
                    let w = self.fifo[i].pop_front().unwrap_or(0);
                    rx[1..5].copy_from_slice(&w.to_be_bytes());
                }
                op::WRITE_CONTROL => {
                    self.control[i] = u16::from_be_bytes([tx[1], tx[2]]);
                    self.fifo[i].clear();
                    self.labels[i] = [0; LABEL_SLOTS];
                }
                op::READ_CONTROL => rx[1..3].copy_from_slice(&(self.control[i] & 0x03FF).to_be_bytes()),
                op::READ_STATUS => {
                    for c in 0..CHANNELS {
                        for w in std::mem::take(&mut self.bus[c]) {
                            if self.control[c] & cr::NORMAL != 0 {
                                self.deliver(c, w);
                            }
                        }
                    }
                    let mut s = 0u16;
                    for c in 0..CHANNELS {
                        if self.fifo[c].is_empty() {
                            s |= 1 << c;
                        }
                        if self.fifo[c].len() == FIFO_DEPTH {
                            s |= 1 << (c + 8);
                        }
                    }
                    rx[1..3].copy_from_slice(&s.to_be_bytes());
                }
                op::MASTER_RESET => self.fifo.iter_mut().for_each(|f| f.clear()),
                op::TEST_WORD_HIGH | op::TEST_WORD_LOW if ch == 0 => {
                    let w = u32::from_be_bytes([tx[1], tx[2], tx[3], tx[4]]).reverse_bits();
                    let low = opc == op::TEST_WORD_LOW;
                    for c in 0..CHANNELS {
                        if self.control[c] & cr::NORMAL == 0 && (self.control[c] & cr::RATE_LOW != 0) == low {
                            self.deliver(c, w);
                        }
                    }
                }
                _ => {}
            }
            Ok(rx)
        }
    }

    fn word(label: u16, data: u32) -> u32 {
        ((label as u8).reverse_bits() as u32) | (data << 8)
    }

    fn no_sleep(_: Duration) {}

    fn setup(labels: Option<Vec<u8>>) -> [Option<ChannelSetup>; CHANNELS] {
        let mut s: [Option<ChannelSetup>; CHANNELS] = Default::default();
        s[0] = Some(ChannelSetup { speed: Speed::High, labels: labels.clone() });
        s[1] = Some(ChannelSetup { speed: Speed::Low, labels });
        s
    }

    #[test]
    fn hi35990_init_passes_loopback_and_holds_unused_channels_in_reset() {
        let mut d = Hi35990::new(Chip::default(), 0).with_sleep(no_sleep);
        d.init(setup(Some(vec![0o310, 0o311]))).unwrap();
        let c = &d.spi;
        assert_eq!(c.control[0], cr::LABEL_ORDER | cr::LABEL_REC | cr::NORMAL);
        assert_eq!(c.control[1], cr::LABEL_ORDER | cr::LABEL_REC | cr::NORMAL | cr::RATE_LOW);
        assert!(c.control[2..].iter().all(|v| v & cr::RESET != 0), "unused channels held in reset");
        assert_eq!(&c.labels[0][..3], &[0o310, 0o311, 0o310], "labels loaded after control, padded with duplicates");
        assert!(c.fifo.iter().all(|f| f.is_empty()), "test word not left in a FIFO");
    }

    #[test]
    fn hi35990_missing_chip_or_wrong_bit_order_fails_init() {
        let mut d = Hi35990::new(Chip { dead: true, ..Default::default() }, 0).with_sleep(no_sleep);
        assert!(d.init(setup(None)).unwrap_err().to_string().contains("control register"));
        let mut d = Hi35990::new(Chip { wrong_order: true, ..Default::default() }, 0).with_sleep(no_sleep);
        assert!(d.init(setup(None)).unwrap_err().to_string().contains("bit order"));
    }

    #[test]
    fn hi35990_poll_filters_labels_and_numbers_channels() {
        let mut d = Hi35990::new(Chip::default(), 0).with_sleep(no_sleep);
        d.init(setup(Some(vec![0o310]))).unwrap();
        d.spi.bus[0] = vec![word(0o310, 1), word(0o203, 2), word(0o310, 3)];
        d.spi.bus[1] = vec![word(0o310, 4)];
        d.spi.bus[5] = vec![word(0o310, 9)]; // channel in reset
        let got = d.poll().unwrap();
        assert_eq!(got, vec![(0, word(0o310, 1)), (0, word(0o310, 3)), (1, word(0o310, 4))]);
        assert_eq!(cfb_core::arinc429::Word::from_raw(got[0].1, false).label(), 0o310, "Word order, label_reversed = false");
    }

    #[test]
    fn hi35990_full_fifo_counted_and_poll_bounded() {
        let mut d = Hi35990::new(Chip::default(), 0).with_sleep(no_sleep);
        d.init(setup(None)).unwrap();
        d.spi.bus[0] = (0..6).map(|i| word(0o310, i)).collect();
        let got = d.poll().unwrap();
        assert_eq!(got.len(), FIFO_DEPTH);
        assert_eq!(d.fifo_full_events, 1);
    }

    #[test]
    fn label_filter_per_channel_and_limit() {
        let defs = vec![(None, 0o310), (Some(1), 0o203), (Some(0), 0o311), (None, 0o310)];
        assert_eq!(label_filter(&defs, 0), Some(vec![0o310, 0o311]));
        assert_eq!(label_filter(&defs, 1), Some(vec![0o203, 0o310]));
        let many: Vec<_> = (0..17).map(|l| (None, l)).collect();
        assert_eq!(label_filter(&many, 0), None, "more than 16: accept all");
        assert_eq!(label_filter(&[], 0), None);
    }
}
