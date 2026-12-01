// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A disk in memory that can lose power**, for the tests (feature `fake`).
//!
//! Writes go to a volatile cache until [`flush`](Disk::flush): reads see them, but only flushed writes are durable. A cut
//! ([`FakeDisk::cut_after_writes`], [`FakeDisk::cut_after_sectors`]) makes the disk lose power at a chosen write: from then
//! on every call fails with [`DiskError::PowerLoss`], and [`FakeDisk::durable_bytes`] is what a person would find on the
//! stick: the flushed state plus the unflushed writes the chosen [`Fate`] keeps. Switches make it write-protected,
//! unplugged, or silently wrong at one sector, and every call is logged ([`Op`]).

use crate::disk::{Disk, DiskError};

/// What happens to the writes not yet flushed when the power goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// All of them are kept, in order, up to the cut (a disk that writes in order; the cut write torn where it was cut).
    Prefix,
    /// None of them are kept.
    None,
    /// Each sector of each unflushed write is kept or lost at random, from this seed (a disk that reorders freely).
    Random(u64),
}

/// One call made to the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// A read of `sectors` sectors at `lba`.
    Read {
        /// The first sector.
        lba: u64,
        /// How many sectors.
        sectors: u64,
    },
    /// A write of `sectors` sectors at `lba`.
    Write {
        /// The first sector.
        lba: u64,
        /// How many sectors.
        sectors: u64,
    },
    /// A flush.
    Flush,
}

/// When the power goes.
#[derive(Debug, Clone, Copy)]
enum Cut {
    /// After this many more write calls succeed (the next one reaches the cache, then the power goes).
    Writes(u64),
    /// After this many more sectors are written (the write that crosses it is torn).
    Sectors(u64),
}

/// The in-memory disk.
#[derive(Debug, Clone)]
pub struct FakeDisk {
    sector_size: u32,
    current: Vec<u8>,
    durable: Vec<u8>,
    pending: Vec<(u64, Vec<u8>)>,
    cut: Option<Cut>,
    fate: Fate,
    dead: bool,
    unplug_after: Option<u64>,
    corrupt: Option<u64>,
    ops: Vec<Op>,
    /// The stick's lock switch: writes fail with [`DiskError::WriteProtected`].
    pub write_protected: bool,
    /// The stick is gone: every call fails with [`DiskError::Gone`].
    pub unplugged: bool,
}

impl FakeDisk {
    /// A blank (all zero) disk of `count` sectors of `sector_size` bytes.
    pub fn new(sector_size: u32, count: u64) -> Self {
        let len = usize::try_from(count * u64::from(sector_size)).unwrap_or(usize::MAX);
        Self::from_bytes(sector_size, vec![0; len])
    }

    /// A disk holding `bytes` (a whole number of sectors), all of it durable.
    pub fn from_bytes(sector_size: u32, bytes: Vec<u8>) -> Self {
        Self {
            sector_size,
            durable: bytes.clone(),
            current: bytes,
            pending: Vec::new(),
            cut: None,
            fate: Fate::Prefix,
            dead: false,
            unplug_after: None,
            corrupt: None,
            ops: Vec::new(),
            write_protected: false,
            unplugged: false,
        }
    }

    /// The power goes during write call number `n + 1` (counted from now): `n` more writes succeed, and that one reaches the
    /// cache whole (whether it survives is the fate's) before the call fails.
    pub fn cut_after_writes(&mut self, n: u64, fate: Fate) {
        self.cut = Some(Cut::Writes(n));
        self.fate = fate;
    }

    /// The power goes once `n` more sectors are written; the write that crosses it lands torn (its first sectors only).
    pub fn cut_after_sectors(&mut self, n: u64, fate: Fate) {
        self.cut = Some(Cut::Sectors(n));
        self.fate = fate;
    }

    /// The stick is pulled out during write call number `n + 1` (counted from now).
    pub fn unplug_after_writes(&mut self, n: u64) {
        self.unplug_after = Some(n);
    }

    /// Writes to sector `lba` land with one byte changed, and nothing says so.
    pub fn corrupt_writes_at(&mut self, lba: u64) {
        self.corrupt = Some(lba);
    }

    /// Whether the power went.
    pub fn lost_power(&self) -> bool {
        self.dead
    }

    /// What is on the disk for good: the flushed writes, and after a cut what the fate kept.
    pub fn durable_bytes(&self) -> &[u8] {
        &self.durable
    }

    /// What reads see now (unflushed writes included).
    pub fn bytes(&self) -> &[u8] {
        &self.current
    }

    /// Every call made so far.
    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    fn range(&self, lba: u64, len: usize) -> Result<core::ops::Range<usize>, DiskError> {
        let ss = self.sector_size as usize;
        if len == 0 || !len.is_multiple_of(ss) {
            return Err(DiskError::OutOfRange);
        }
        let start = usize::try_from(lba)
            .ok()
            .and_then(|l| l.checked_mul(ss))
            .ok_or(DiskError::OutOfRange)?;
        let end = start.checked_add(len).ok_or(DiskError::OutOfRange)?;
        if end > self.current.len() {
            return Err(DiskError::OutOfRange);
        }
        Ok(start..end)
    }

    fn alive(&self) -> Result<(), DiskError> {
        if self.dead {
            Err(DiskError::PowerLoss)
        } else if self.unplugged {
            Err(DiskError::Gone)
        } else {
            Ok(())
        }
    }

    /// How many sectors of a write of `sectors` land before the power goes, if it goes during this write.
    fn take_cut(&mut self, sectors: u64) -> Option<u64> {
        match self.cut.as_mut()? {
            Cut::Writes(0) => Some(sectors),
            Cut::Writes(n) => {
                *n -= 1;
                None
            }
            Cut::Sectors(n) if *n < sectors => Some(*n),
            Cut::Sectors(n) => {
                *n -= sectors;
                None
            }
        }
    }

    fn lose_power(&mut self) {
        self.dead = true;
        let ss = self.sector_size as usize;
        let mut rng = match self.fate {
            Fate::Random(seed) => seed | 1,
            _ => 1,
        };
        for (lba, data) in core::mem::take(&mut self.pending) {
            let at = lba as usize * ss;
            for (i, sector) in data.chunks(ss).enumerate() {
                let keep = match self.fate {
                    Fate::Prefix => true,
                    Fate::None => false,
                    Fate::Random(_) => {
                        // xorshift64: deterministic from the seed.
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        rng & 1 == 1
                    }
                };
                if keep {
                    self.durable[at + i * ss..at + (i + 1) * ss].copy_from_slice(sector);
                }
            }
        }
        self.current.clone_from(&self.durable);
    }
}

impl Disk for FakeDisk {
    fn sector_size(&self) -> u32 {
        self.sector_size
    }

    fn sector_count(&self) -> u64 {
        (self.current.len() / self.sector_size as usize) as u64
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), DiskError> {
        self.alive()?;
        let r = self.range(lba, buf.len())?;
        self.ops.push(Op::Read {
            lba,
            sectors: (buf.len() / self.sector_size as usize) as u64,
        });
        buf.copy_from_slice(&self.current[r]);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), DiskError> {
        self.alive()?;
        let r = self.range(lba, data.len())?;
        if self.write_protected {
            return Err(DiskError::WriteProtected);
        }
        let sectors = (data.len() / self.sector_size as usize) as u64;
        if let Some(n) = self.unplug_after.as_mut() {
            if *n == 0 {
                self.unplugged = true;
                return Err(DiskError::Gone);
            }
            *n -= 1;
        }
        self.ops.push(Op::Write { lba, sectors });
        let mut data = data.to_vec();
        if let Some(bad) = self.corrupt.filter(|b| (lba..lba + sectors).contains(b)) {
            data[(bad - lba) as usize * self.sector_size as usize] ^= 0x5A;
        }
        let landed = self.take_cut(sectors);
        let keep = landed.unwrap_or(sectors) as usize * self.sector_size as usize;
        self.current[r.start..r.start + keep].copy_from_slice(&data[..keep]);
        if keep > 0 {
            data.truncate(keep);
            self.pending.push((lba, data));
        }
        if landed.is_some() {
            self.lose_power();
            return Err(DiskError::PowerLoss);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.alive()?;
        self.ops.push(Op::Flush);
        let ss = self.sector_size as usize;
        for (lba, data) in core::mem::take(&mut self.pending) {
            let at = lba as usize * ss;
            self.durable[at..at + data.len()].copy_from_slice(&data);
        }
        Ok(())
    }
}
