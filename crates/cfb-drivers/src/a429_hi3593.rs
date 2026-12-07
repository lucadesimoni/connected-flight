// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! ARINC 429 receiver: Holt HI-3593 over SPI (receive only).
//!
//! The HI-3593 has two ARINC 429 receivers (and one transmitter, which the
//! CFB never uses: the box is receive-only, docs/16). Each chip on its own
//! SPI chip select gives two channels; chip `n` provides channels `2n` and
//! `2n+1`. Words are returned exactly as the chip delivers them; label bit
//! order is handled by the decoder (`[arinc429] label_reversed`).
//!
//! The chip logic works against the small [`SpiTransfer`] trait, so it is
//! tested with an emulated chip; [`SpidevBus`] is the Linux `spidev`
//! implementation.
//!
//! **Register map:** the opcodes and bits below follow the Holt HI-3593
//! datasheet. Check them against the datasheet revision of the parts
//! bought; [`Hi3593::self_test`] writes and reads back the receiver control
//! registers, so a wrong map or wiring fails at start, before any data is
//! trusted (verify-hardware / bench test, docs/10).

use std::io;

/// One SPI transaction with chip select held: send `tx`, return the bytes
/// clocked in at the same time (same length as `tx`).
pub trait SpiTransfer {
    fn transfer(&mut self, tx: &[u8]) -> io::Result<Vec<u8>>;
}

/// HI-3593 SPI opcodes (datasheet "SPI instruction set").
pub mod op {
    pub const MASTER_RESET: u8 = 0x04;
    pub const WRITE_RX1_CONTROL: u8 = 0x10;
    pub const WRITE_RX2_CONTROL: u8 = 0x24;
    pub const WRITE_ACLK_DIV: u8 = 0x38;
    pub const READ_RX1_STATUS: u8 = 0x90;
    pub const READ_RX1_CONTROL: u8 = 0x94;
    pub const READ_RX1_FIFO: u8 = 0xA0;
    pub const READ_RX2_STATUS: u8 = 0xB0;
    pub const READ_RX2_CONTROL: u8 = 0xB4;
    pub const READ_RX2_FIFO: u8 = 0xC0;
}

/// Receiver control register: bit 0 RATE (1 = low speed 12.5 kbit/s).
/// Label recognition, priority labels and bit flips stay off: every word
/// is accepted, the decoder filters by the label table.
pub const RX_CTRL_RATE_LOW: u8 = 0x01;
/// Receiver status register: bit 0 = receive FIFO empty.
pub const RX_STATUS_FIFO_EMPTY: u8 = 0x01;
/// Receive FIFO depth (words). A poll reads at most this many per receiver.
pub const FIFO_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// 100 kbit/s
    High,
    /// 12.5 kbit/s
    Low,
}

impl std::str::FromStr for Speed {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "high" => Ok(Speed::High),
            "low" => Ok(Speed::Low),
            o => Err(format!("ARINC 429 speed '{o}': use high or low")),
        }
    }
}

/// One HI-3593 (two receive channels).
pub struct Hi3593<S: SpiTransfer> {
    spi: S,
    /// Channel number of receiver 1; receiver 2 is `first_channel + 1`.
    pub first_channel: u8,
    /// Words read so far, per receiver.
    pub words: [u64; 2],
    /// Polls that found a full FIFO (words may have been lost: the poll
    /// interval is too long for the bus load).
    pub fifo_full_events: u64,
}

impl<S: SpiTransfer> Hi3593<S> {
    pub fn new(spi: S, first_channel: u8) -> Self {
        Hi3593 { spi, first_channel, words: [0; 2], fifo_full_events: 0 }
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

    /// Reset and configure both receivers. `aclk_div`: raw value for the
    /// ACLK division register, if the board's clock needs it (datasheet:
    /// the receivers need 1 MHz internally).
    pub fn init(&mut self, speed: [Speed; 2], aclk_div: Option<u8>) -> io::Result<()> {
        self.cmd(op::MASTER_RESET, &[], 0)?;
        if let Some(d) = aclk_div {
            self.cmd(op::WRITE_ACLK_DIV, &[d], 0)?;
        }
        let ctrl = |s: Speed| if s == Speed::Low { RX_CTRL_RATE_LOW } else { 0 };
        self.cmd(op::WRITE_RX1_CONTROL, &[ctrl(speed[0])], 0)?;
        self.cmd(op::WRITE_RX2_CONTROL, &[ctrl(speed[1])], 0)?;
        self.self_test(speed)
    }

    /// Read back both control registers. Fails if no chip answers (all ones
    /// or all zeros where a different value was written), on a wiring fault
    /// or a register map that does not match the part.
    pub fn self_test(&mut self, speed: [Speed; 2]) -> io::Result<()> {
        for (i, (op_read, s)) in [(op::READ_RX1_CONTROL, speed[0]), (op::READ_RX2_CONTROL, speed[1])].into_iter().enumerate() {
            let want = if s == Speed::Low { RX_CTRL_RATE_LOW } else { 0 };
            let got = self.cmd(op_read, &[], 1)?[0];
            if got != want {
                return Err(io::Error::other(format!(
                    "HI-3593 receiver {} control register reads 0x{got:02x}, wrote 0x{want:02x}: chip missing, wiring or register map wrong",
                    i + 1
                )));
            }
        }
        Ok(())
    }

    /// Drain both receive FIFOs: `(channel, word)` in arrival order per
    /// receiver. Bounded to `FIFO_DEPTH` words per receiver per call.
    pub fn poll(&mut self) -> io::Result<Vec<(u8, u32)>> {
        let mut out = Vec::new();
        for (rx, (status_op, fifo_op)) in [(op::READ_RX1_STATUS, op::READ_RX1_FIFO), (op::READ_RX2_STATUS, op::READ_RX2_FIFO)].into_iter().enumerate() {
            let mut first = true;
            for _ in 0..FIFO_DEPTH {
                let status = self.cmd(status_op, &[], 1)?[0];
                if first && status & 0x04 != 0 {
                    self.fifo_full_events += 1; // bit 2: FIFO full
                }
                first = false;
                if status & RX_STATUS_FIFO_EMPTY != 0 {
                    break;
                }
                let b = self.cmd(fifo_op, &[], 4)?;
                out.push((self.first_channel + rx as u8, u32::from_be_bytes([b[0], b[1], b[2], b[3]])));
                self.words[rx] += 1;
            }
        }
        Ok(out)
    }
}

/// Linux `spidev` device (`/dev/spidevB.C`), SPI mode 0.
pub struct SpidevBus(spidev::Spidev);

impl SpidevBus {
    /// `max_hz`: SPI clock; the HI-3593 accepts up to 10 MHz, a few MHz
    /// keeps margin on longer board traces.
    pub fn open(path: &str, max_hz: u32) -> io::Result<Self> {
        let mut d = spidev::Spidev::open(path)?;
        d.configure(&spidev::SpidevOptions::new().bits_per_word(8).max_speed_hz(max_hz).mode(spidev::SpiModeFlags::SPI_MODE_0).build())?;
        Ok(SpidevBus(d))
    }
}

impl SpiTransfer for SpidevBus {
    fn transfer(&mut self, tx: &[u8]) -> io::Result<Vec<u8>> {
        let mut rx = vec![0u8; tx.len()];
        {
            let mut t = spidev::SpidevTransfer::read_write(tx, &mut rx);
            self.0.transfer(&mut t)?;
        }
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Emulated HI-3593: the register behaviour the driver relies on.
    #[derive(Default)]
    struct FakeChip {
        ctrl: [u8; 2],
        fifo: [VecDeque<u32>; 2],
        absent: bool,
        log: Vec<u8>,
    }

    impl SpiTransfer for FakeChip {
        fn transfer(&mut self, tx: &[u8]) -> io::Result<Vec<u8>> {
            let mut rx = vec![0u8; tx.len()];
            if self.absent {
                return Ok(vec![0xFF; tx.len()]); // floating MISO
            }
            self.log.push(tx[0]);
            let status = |f: &VecDeque<u32>| (if f.is_empty() { RX_STATUS_FIFO_EMPTY } else { 0 }) | if f.len() >= FIFO_DEPTH { 0x04 } else { 0 };
            match tx[0] {
                op::MASTER_RESET => *self = FakeChip { fifo: Default::default(), log: std::mem::take(&mut self.log), ..Default::default() },
                op::WRITE_RX1_CONTROL => self.ctrl[0] = tx[1],
                op::WRITE_RX2_CONTROL => self.ctrl[1] = tx[1],
                op::WRITE_ACLK_DIV => {}
                op::READ_RX1_CONTROL => rx[1] = self.ctrl[0],
                op::READ_RX2_CONTROL => rx[1] = self.ctrl[1],
                op::READ_RX1_STATUS => rx[1] = status(&self.fifo[0]),
                op::READ_RX2_STATUS => rx[1] = status(&self.fifo[1]),
                op::READ_RX1_FIFO | op::READ_RX2_FIFO => {
                    let i = usize::from(tx[0] == op::READ_RX2_FIFO);
                    let w = self.fifo[i].pop_front().unwrap_or(0);
                    rx[1..5].copy_from_slice(&w.to_be_bytes());
                }
                o => return Err(io::Error::other(format!("unexpected opcode 0x{o:02x}"))),
            }
            Ok(rx)
        }
    }

    #[test]
    fn hi3593_init_sets_speed_and_passes_self_test() {
        let mut c = Hi3593::new(FakeChip::default(), 0);
        c.init([Speed::Low, Speed::High], Some(0x10)).unwrap();
        assert_eq!(c.spi.ctrl, [RX_CTRL_RATE_LOW, 0]);
        assert_eq!(c.spi.log[0], op::MASTER_RESET, "reset first");
        assert!(c.spi.log.contains(&op::WRITE_ACLK_DIV));
    }

    #[test]
    fn hi3593_missing_chip_fails_self_test() {
        let mut c = Hi3593::new(FakeChip { absent: true, ..Default::default() }, 0);
        let e = c.init([Speed::High; 2], None).unwrap_err().to_string();
        assert!(e.contains("0xff"), "{e}");
    }

    #[test]
    fn hi3593_poll_drains_both_receivers_in_order_with_channel_numbers() {
        let mut c = Hi3593::new(FakeChip::default(), 2);
        c.init([Speed::High; 2], None).unwrap();
        c.spi.fifo[0].extend([0x6000_0a41, 0x6000_0b41]);
        c.spi.fifo[1].push_back(0xe000_0a41);
        let w = c.poll().unwrap();
        assert_eq!(w, vec![(2, 0x6000_0a41), (2, 0x6000_0b41), (3, 0xe000_0a41)]);
        assert_eq!(c.words, [2, 1]);
        assert!(c.poll().unwrap().is_empty(), "FIFOs empty after the drain");
    }

    #[test]
    fn hi3593_poll_is_bounded_and_counts_full_fifo() {
        let mut c = Hi3593::new(FakeChip::default(), 0);
        c.init([Speed::High; 2], None).unwrap();
        c.spi.fifo[0].extend((0..40u32).map(|i| 0x6000_0000 | i));
        let w = c.poll().unwrap();
        assert_eq!(w.len(), FIFO_DEPTH, "at most one FIFO depth per receiver per poll");
        assert_eq!(c.fifo_full_events, 1);
        assert_eq!(c.poll().unwrap().len(), 8, "rest on the next poll");
    }

    #[test]
    fn speed_parses() {
        assert_eq!("low".parse::<Speed>(), Ok(Speed::Low));
        assert!("fast".parse::<Speed>().is_err());
    }
}
