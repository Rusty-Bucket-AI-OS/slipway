// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A small write-back cache over any [`BlockDevice`].
//!
//! - **Reads** are served from the cache when the sector is held, else from the device (a run of
//!   missing sectors is one device read) and remembered while there is room.
//! - **Writes** are checked *when they are made* ([`BlockDevice::check_write`]): a write the
//!   guard below would refuse is refused here and never held back, so the cache cannot hold data
//!   for a partition that must not be written. The guard checks again at flush time.
//! - **Flush** writes the dirty sectors in ascending order (contiguous ones as one write, at most
//!   [`MAX_RUN`] sectors), then flushes the device. A sector that fails to write stays dirty, and so
//!   do all after it.
//! - **Discard** is checked like a write, range by range, before anything moves. If a dirty sector lies in a discarded range, every
//!   pending write is flushed first (in order, as at a flush), so the device never sees a write land after the discard that was
//!   meant to come after it. Then every held sector in the ranges is dropped (the device may read anything there now) and the
//!   discard goes down.
//! - It is **not** a barrier between writers: it is for one owner of the device.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::device::{BlockDevice, check_range, sectors_of};
use crate::error::BlockError;

/// The most sectors written to the device in one request when flushing.
pub const MAX_RUN: usize = 128;

struct Slot {
    data: Vec<u8>,
    dirty: bool,
}

/// A write-back cache of up to `capacity` sectors.
pub struct WriteBackCache<D: BlockDevice> {
    inner: D,
    capacity: usize,
    sectors: BTreeMap<u64, Slot>,
}

impl<D: BlockDevice> WriteBackCache<D> {
    /// A cache of `capacity` sectors (at least one) over `inner`.
    pub fn new(inner: D, capacity: usize) -> Self {
        Self {
            inner,
            capacity: capacity.max(1),
            sectors: BTreeMap::new(),
        }
    }

    /// The device below, read-only.
    pub fn device(&self) -> &D {
        &self.inner
    }

    /// How many sectors are held.
    pub fn cached(&self) -> usize {
        self.sectors.len()
    }

    /// How many held sectors are not yet written to the device.
    pub fn dirty(&self) -> usize {
        self.sectors.values().filter(|slot| slot.dirty).count()
    }

    /// Throws away every sector that was not written, and returns how many (after a flush that
    /// cannot succeed, for example because the allow-list changed).
    pub fn discard_dirty(&mut self) -> usize {
        let before = self.sectors.len();
        self.sectors.retain(|_, slot| !slot.dirty);
        before - self.sectors.len()
    }

    fn size(&self) -> usize {
        self.inner.sector_size() as usize
    }

    /// Makes room for one more sector: drops a clean one, or flushes first if all are dirty.
    fn make_room(&mut self) -> Result<(), BlockError> {
        if self.sectors.len() < self.capacity {
            return Ok(());
        }
        let clean = self
            .sectors
            .iter()
            .find(|(_, slot)| !slot.dirty)
            .map(|(lba, _)| *lba);
        if let Some(lba) = clean {
            self.sectors.remove(&lba);
            return Ok(());
        }
        self.flush_dirty()?;
        let first = self.sectors.keys().next().copied();
        if let Some(lba) = first {
            self.sectors.remove(&lba);
        }
        Ok(())
    }

    /// Writes every dirty sector to the device, lowest first.
    fn flush_dirty(&mut self) -> Result<(), BlockError> {
        let dirty: Vec<u64> = self
            .sectors
            .iter()
            .filter(|(_, slot)| slot.dirty)
            .map(|(lba, _)| *lba)
            .collect();
        let mut start = 0;
        while start < dirty.len() {
            let mut end = start + 1;
            while end < dirty.len() && dirty[end] == dirty[end - 1] + 1 && end - start < MAX_RUN {
                end += 1;
            }
            let mut run = Vec::with_capacity((end - start) * self.size());
            for lba in &dirty[start..end] {
                if let Some(slot) = self.sectors.get(lba) {
                    run.extend_from_slice(&slot.data);
                }
            }
            self.inner.write(dirty[start], &run)?;
            for lba in &dirty[start..end] {
                if let Some(slot) = self.sectors.get_mut(lba) {
                    slot.dirty = false;
                }
            }
            start = end;
        }
        Ok(())
    }

    /// Remembers freshly read sectors as clean while there is room.
    fn remember(&mut self, lba: u64, bytes: &[u8]) {
        let size = self.size();
        for (i, chunk) in bytes.chunks_exact(size).enumerate() {
            if self.sectors.len() >= self.capacity {
                break;
            }
            self.sectors.entry(lba + i as u64).or_insert_with(|| Slot {
                data: chunk.to_vec(),
                dirty: false,
            });
        }
    }
}

impl<D: BlockDevice> BlockDevice for WriteBackCache<D> {
    fn sector_size(&self) -> u32 {
        self.inner.sector_size()
    }

    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        let size = self.size();
        let count = sectors_of(self.inner.sector_size(), buf.len())?;
        check_range(self.inner.sector_count(), lba, count)?;
        let mut done = 0u64;
        while done < count {
            let at = lba + done;
            let offset = done as usize * size;
            if let Some(slot) = self.sectors.get(&at) {
                buf[offset..offset + size].copy_from_slice(&slot.data);
                done += 1;
                continue;
            }
            let mut run = 1u64;
            while done + run < count && !self.sectors.contains_key(&(at + run)) {
                run += 1;
            }
            let end = offset + run as usize * size;
            self.inner.read(at, &mut buf[offset..end])?;
            self.remember(at, &buf[offset..end]);
            done += run;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let size = self.size();
        let count = sectors_of(self.inner.sector_size(), data.len())?;
        check_range(self.inner.sector_count(), lba, count)?;
        self.inner.check_write(lba, count)?;
        for (i, chunk) in data.chunks_exact(size).enumerate() {
            let at = lba + i as u64;
            if let Some(slot) = self.sectors.get_mut(&at) {
                slot.data.copy_from_slice(chunk);
                slot.dirty = true;
                continue;
            }
            self.make_room()?;
            self.sectors.insert(
                at,
                Slot {
                    data: chunk.to_vec(),
                    dirty: true,
                },
            );
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.flush_dirty()?;
        self.inner.flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        self.inner.check_write(lba, sectors)
    }

    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        for &(lba, count) in ranges {
            check_range(self.inner.sector_count(), lba, count)?;
            self.inner.check_write(lba, count)?;
        }
        let hit = |at: u64| {
            ranges
                .iter()
                .any(|&(lba, count)| lba <= at && at - lba < count)
        };
        if self.sectors.iter().any(|(at, slot)| slot.dirty && hit(*at)) {
            self.flush_dirty()?;
        }
        self.sectors.retain(|at, _| !hit(*at));
        self.inner.discard(ranges)
    }

    fn health_log(&mut self) -> Option<Vec<u8>> {
        self.inner.health_log()
    }
}
