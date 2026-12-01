// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A RAM-backed disk for tests. It logs every operation so a test can see what reached the device
//! and in what order, and it can be told to fail writes.

use alloc::vec;
use alloc::vec::Vec;

use crate::device::{BlockDevice, check_range, sectors_of};
use crate::error::BlockError;

/// One operation that reached a [`MemDisk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskOp {
    /// A read.
    Read {
        /// First sector.
        lba: u64,
        /// How many sectors.
        sectors: u64,
    },
    /// A write.
    Write {
        /// First sector.
        lba: u64,
        /// How many sectors.
        sectors: u64,
    },
    /// A flush.
    Flush,
    /// One range of a discard (only on a disk told to take them: [`MemDisk::set_discard`]).
    Discard {
        /// First sector.
        lba: u64,
        /// How many sectors.
        sectors: u64,
    },
}

/// A disk in memory.
#[derive(Debug, Clone)]
pub struct MemDisk {
    sector_size: u32,
    data: Vec<u8>,
    ops: Vec<DiskOp>,
    fail_writes_at: Option<u64>,
    discards: bool,
    health: Option<Vec<u8>>,
}

impl MemDisk {
    /// A zero-filled disk of `sectors` sectors of `sector_size` bytes (a power of two, at least
    /// 512, or the disk is empty).
    pub fn new(sector_size: u32, sectors: u64) -> Self {
        let size = if sector_size >= 512 && sector_size.is_power_of_two() {
            sector_size
        } else {
            512
        };
        Self {
            sector_size: size,
            data: vec![0u8; sectors as usize * size as usize],
            ops: Vec::new(),
            fail_writes_at: None,
            discards: false,
            health: None,
        }
    }

    /// The raw bytes, for tests that compare what was written.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The raw bytes, mutable: for a test to lay a partition table down or to damage one without
    /// going through the block layer.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Every operation so far, oldest first.
    pub fn ops(&self) -> &[DiskOp] {
        &self.ops
    }

    /// Forgets the log.
    pub fn clear_ops(&mut self) {
        self.ops.clear();
    }

    /// Makes any write that includes sector `lba` fail with a device error (`None` stops that).
    pub fn fail_writes_at(&mut self, lba: Option<u64>) {
        self.fail_writes_at = lba;
    }

    /// Makes the disk take discards (it zeroes the sectors and logs each range); off by default, as a disk with no TRIM.
    pub fn set_discard(&mut self, on: bool) {
        self.discards = on;
    }

    /// The health log the disk gives ([`BlockDevice::health_log`]); `None` by default.
    pub fn set_health(&mut self, log: Option<Vec<u8>>) {
        self.health = log;
    }

    fn offset(&self, lba: u64) -> usize {
        lba as usize * self.sector_size as usize
    }
}

impl BlockDevice for MemDisk {
    fn sector_size(&self) -> u32 {
        self.sector_size
    }

    fn sector_count(&self) -> u64 {
        (self.data.len() / self.sector_size as usize) as u64
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        let sectors = sectors_of(self.sector_size, buf.len())?;
        check_range(self.sector_count(), lba, sectors)?;
        let from = self.offset(lba);
        buf.copy_from_slice(&self.data[from..from + buf.len()]);
        self.ops.push(DiskOp::Read { lba, sectors });
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let sectors = sectors_of(self.sector_size, data.len())?;
        check_range(self.sector_count(), lba, sectors)?;
        if let Some(bad) = self.fail_writes_at
            && bad >= lba
            && bad < lba + sectors
        {
            return Err(BlockError::Device("injected write failure"));
        }
        let from = self.offset(lba);
        self.data[from..from + data.len()].copy_from_slice(data);
        self.ops.push(DiskOp::Write { lba, sectors });
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.ops.push(DiskOp::Flush);
        Ok(())
    }

    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        if !self.discards {
            return Ok(0);
        }
        for &(lba, sectors) in ranges {
            check_range(self.sector_count(), lba, sectors)?;
        }
        for &(lba, sectors) in ranges {
            let (from, to) = (self.offset(lba), self.offset(lba + sectors));
            self.data[from..to].fill(0);
            self.ops.push(DiskOp::Discard { lba, sectors });
        }
        Ok(ranges.iter().map(|r| r.1).sum())
    }

    fn health_log(&mut self) -> Option<Vec<u8>> {
        self.health.clone()
    }
}
