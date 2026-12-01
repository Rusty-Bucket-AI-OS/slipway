// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The write guard, enforced in the layer itself.
//!
//! A [`GuardedDisk`] owns a disk and its partition table. **Reads are always allowed. A write is allowed when it lies wholly inside
//! one partition** (ADR-0096: every partition is the person's, with no allow-list), except a partition that is never written
//! ([`crate::lab`]: an install stick's `RB-PROVISIONS`) and one **kept** for the running system ([`GuardedDisk::set_kept`]: its own
//! boot partition, the boot stick's own log partition), which only its owner opens. Everything else is a typed
//! [`BlockError::WriteRefused`]: a write to the partition table or a gap, a write that leaves the partition it starts in, and any write
//! to a disk whose table could not be read (it has no partitions, so nothing matches). Those catch a bug, not a person: a file system
//! writes inside its partition, and only an install's confirmed grant ([`GuardedDisk::granted`]) writes a table.
//!
//! A [`PartitionView`] is a window onto one partition: block 0 is the partition's first block, every
//! access is bounded by the partition, and its writes go through the same guard (a view is not a way
//! around it).

use alloc::sync::Arc;

use crate::device::{BlockDevice, check_range, sectors_of};
use crate::error::{BlockError, GptError, Refusal};
use crate::gpt::{Guid, Partition, Table};

/// A disk with its partitions and its guard. Cloning is cheap: the table, the kept partitions and the protected slots are shared
/// snapshots (`Arc`), and the device is shared if it is a shared handle (the kernel's registry hands out such copies once per call, the
/// installer's once per sector, so device I/O needs no lock of the registry's; audit 2026-10-26, kernel L7). A copy keeps the kept list it
/// was made with: a change afterwards ([`Self::set_kept`] on the registry's own copy) does not reach a write already in flight on a copy.
#[derive(Clone)]
pub struct GuardedDisk<D: BlockDevice> {
    inner: D,
    table: Arc<Table>,
    /// The partitions kept for the running system, by unique GUID ([`Self::set_kept`]).
    kept: Arc<[Guid]>,
    /// Slots that are never written (an install stick's `RB-PROVISIONS`: [`crate::lab`]).
    protected: Arc<[u32]>,
    /// The device refuses writes (write-protected, or a driver that cannot write): every write is refused ([`Self::set_read_only_device`]).
    read_only_device: bool,
}

impl<D: BlockDevice> GuardedDisk<D> {
    /// A guarded disk with a known table: every partition writable but the never-written ones, nothing kept.
    pub fn new(inner: D, table: Table) -> Self {
        let protected = crate::lab::always_protected_slots(&table);
        Self {
            inner,
            table: Arc::new(table),
            kept: Arc::from(alloc::vec::Vec::new()),
            protected: protected.into(),
            read_only_device: false,
        }
    }

    /// Reads the disk's partition table (GPT, else MBR, else one volume on the whole device: [`Table::probe`]) and guards the disk. If the table cannot be read or fails a check the
    /// disk is still returned, with **no partitions** (so nothing on it can be written), together with the reason.
    pub fn open(mut inner: D) -> (Self, Option<GptError>) {
        match Table::probe(&mut inner) {
            Ok(table) => (Self::new(inner, table), None),
            Err(error) => (Self::new(inner, Table::empty()), Some(error)),
        }
    }

    /// The device refuses writes (ADR-0096 keeps that no): from now on every partition write is refused with [`Refusal::ReadOnlyDevice`].
    pub fn set_read_only_device(&mut self) {
        self.read_only_device = true;
    }

    /// The slots that are never written on this disk.
    pub fn protected_slots(&self) -> &[u32] {
        &self.protected
    }

    /// Whether `partition` is never written ([`crate::lab::always_protected_slots`]).
    pub fn is_protected(&self, partition: &Partition) -> bool {
        self.protected.contains(&partition.index)
    }

    /// Replaces the partitions **kept for the running system** (by unique GUID): a write to one is refused with [`Refusal::Kept`]. The
    /// kernel keeps its own boot partition and the boot stick's own log partition, and lets their owner (Drydock, the log writer) open
    /// one by taking it off this list while it writes. Every other partition stays writable (ADR-0096).
    pub fn set_kept(&mut self, kept: alloc::vec::Vec<Guid>) {
        self.kept = Arc::from(kept);
    }

    /// The partitions kept for the running system.
    pub fn kept(&self) -> &[Guid] {
        &self.kept
    }

    /// Whether `partition` is kept for the running system ([`Self::set_kept`]).
    pub fn is_kept(&self, partition: &Partition) -> bool {
        self.kept.contains(&partition.guid)
    }

    /// Whether `other` shares this disk's table snapshot (a cheap copy of it, [`Clone`]).
    pub fn shares_table_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.table, &other.table)
    }

    /// The partitions.
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// The underlying device, read-only (for tests and diagnostics; there is no way to write
    /// through it).
    pub fn device(&self) -> &D {
        &self.inner
    }

    /// Whether `partition` may be written.
    pub fn is_writable(&self, partition: &Partition) -> bool {
        !self.read_only_device && !self.is_protected(partition) && !self.is_kept(partition)
    }

    /// **For the installer only.** A view of the whole disk whose writes are allowed inside `runs` (sector ranges, both
    /// ends included) and nowhere else: the installer writes the partition table and partitions that do not exist yet, which no
    /// partition-bounded write can reach. Reads are open. This is a window for one install, not a rule. Whoever calls it must
    /// already have checked that the runs are exactly what the person confirmed (the kernel does, before it hands out a grant).
    pub fn granted(&mut self, runs: &[(u64, u64)]) -> Granted<'_, D> {
        // The partitions that are never written (an install stick's RB-PROVISIONS) are refused inside any run too, so a plan that reaches
        // one fails at its first write, not later and not by luck.
        let protected = self
            .table
            .partitions
            .iter()
            .filter(|p| self.protected.contains(&p.index))
            .map(|p| (p.index, p.first, p.last))
            .collect();
        Granted {
            inner: &mut self.inner,
            runs: runs.to_vec(),
            protected,
        }
    }

    /// A window onto the partition in slot `index` (counted from 1).
    pub fn partition(&mut self, index: u32) -> Result<PartitionView<'_, D>, BlockError> {
        let (first, sectors) = match self.table.get(index) {
            Some(p) => (p.first, p.sectors()),
            None => return Err(BlockError::NoSuchPartition),
        };
        Ok(PartitionView {
            disk: self,
            first,
            sectors,
        })
    }

    /// The policy: may `count` sectors at `lba` be written?
    fn judge(&self, lba: u64, count: u64) -> Result<(), BlockError> {
        sectors_of_count(count)?;
        check_range(self.inner.sector_count(), lba, count)?;
        if self.read_only_device {
            return Err(BlockError::WriteRefused(Refusal::ReadOnlyDevice));
        }
        let end = lba + count;
        let mut touched = false;
        let mut contained = false;
        for p in &self.table.partitions {
            if lba <= p.last && p.first < end {
                touched = true;
                if self.is_protected(p) {
                    return Err(BlockError::WriteRefused(Refusal::Protected {
                        partition: p.index,
                    }));
                }
                if self.is_kept(p) {
                    return Err(BlockError::WriteRefused(Refusal::Kept {
                        partition: p.index,
                    }));
                }
                if p.first <= lba && end - 1 <= p.last {
                    contained = true;
                }
            }
        }
        if !touched {
            return Err(BlockError::WriteRefused(Refusal::Unpartitioned));
        }
        if !contained {
            return Err(BlockError::WriteRefused(Refusal::Straddles));
        }
        Ok(())
    }
}

fn sectors_of_count(count: u64) -> Result<(), BlockError> {
    if count == 0 {
        Err(BlockError::BadLength)
    } else {
        Ok(())
    }
}

impl<D: BlockDevice> BlockDevice for GuardedDisk<D> {
    fn sector_size(&self) -> u32 {
        self.inner.sector_size()
    }

    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buf)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let count = sectors_of(self.inner.sector_size(), data.len())?;
        self.judge(lba, count)?;
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        self.judge(lba, sectors)?;
        self.inner.check_write(lba, sectors)
    }

    /// Judged exactly as a write, range by range, **before anything is sent**: one refused range refuses the whole call.
    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        if ranges.is_empty() {
            return Ok(0);
        }
        for &(lba, count) in ranges {
            self.judge(lba, count)?;
        }
        self.inner.discard(ranges)
    }

    fn health_log(&mut self) -> Option<alloc::vec::Vec<u8>> {
        self.inner.health_log()
    }
}

/// A window onto one partition of a [`GuardedDisk`].
pub struct PartitionView<'a, D: BlockDevice> {
    disk: &'a mut GuardedDisk<D>,
    first: u64,
    sectors: u64,
}

impl<D: BlockDevice> PartitionView<'_, D> {
    /// The partition's first sector on the whole disk.
    pub fn first_lba(&self) -> u64 {
        self.first
    }
}

impl<D: BlockDevice> BlockDevice for PartitionView<'_, D> {
    fn sector_size(&self) -> u32 {
        self.disk.sector_size()
    }

    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        let count = sectors_of(self.disk.sector_size(), buf.len())?;
        check_range(self.sectors, lba, count)?;
        self.disk.read(self.first + lba, buf)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let count = sectors_of(self.disk.sector_size(), data.len())?;
        check_range(self.sectors, lba, count)?;
        self.disk.write(self.first + lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        check_range(self.sectors, lba, sectors)?;
        self.disk.check_write(self.first + lba, sectors)
    }

    /// Each range is bounded by the partition, then shifted to the disk and judged by its guard as a write is.
    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        let mut shifted = alloc::vec::Vec::with_capacity(ranges.len());
        for &(lba, count) in ranges {
            check_range(self.sectors, lba, count)?;
            shifted.push((self.first + lba, count));
        }
        self.disk.discard(&shifted)
    }

    fn health_log(&mut self) -> Option<alloc::vec::Vec<u8>> {
        self.disk.health_log()
    }
}

/// A view of a whole disk with writes limited to granted sector runs: see [`GuardedDisk::granted`].
pub struct Granted<'a, D: BlockDevice> {
    inner: &'a mut D,
    runs: alloc::vec::Vec<(u64, u64)>,
    /// (slot, first, last) of the partitions that are never written, inside a run or not.
    protected: alloc::vec::Vec<(u32, u64, u64)>,
}

impl<D: BlockDevice> Granted<'_, D> {
    fn inside(&self, lba: u64, count: u64) -> bool {
        let Some(last) = lba.checked_add(count).and_then(|end| end.checked_sub(1)) else {
            return false;
        };
        count > 0 && self.runs.iter().any(|&(a, b)| a <= lba && last <= b)
    }

    /// The protected partition a write of `count` sectors at `lba` touches, if any.
    fn protected_hit(&self, lba: u64, count: u64) -> Option<u32> {
        let last = lba.saturating_add(count.max(1) - 1);
        self.protected
            .iter()
            .find(|&&(_, a, b)| lba <= b && a <= last)
            .map(|&(slot, _, _)| slot)
    }
}

impl<D: BlockDevice> BlockDevice for Granted<'_, D> {
    fn sector_size(&self) -> u32 {
        self.inner.sector_size()
    }

    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buf)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let count = sectors_of(self.inner.sector_size(), data.len())?;
        if let Some(partition) = self.protected_hit(lba, count) {
            return Err(BlockError::WriteRefused(Refusal::Protected { partition }));
        }
        if !self.inside(lba, count) {
            return Err(BlockError::WriteRefused(Refusal::OutsideGrant));
        }
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        if let Some(partition) = self.protected_hit(lba, sectors) {
            return Err(BlockError::WriteRefused(Refusal::Protected { partition }));
        }
        if !self.inside(lba, sectors) {
            return Err(BlockError::WriteRefused(Refusal::OutsideGrant));
        }
        self.inner.check_write(lba, sectors)
    }

    /// Each range must lie inside the grant and outside the never-written partitions, as a write must.
    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        for &(lba, count) in ranges {
            if let Some(partition) = self.protected_hit(lba, count) {
                return Err(BlockError::WriteRefused(Refusal::Protected { partition }));
            }
            if !self.inside(lba, count) {
                return Err(BlockError::WriteRefused(Refusal::OutsideGrant));
            }
        }
        self.inner.discard(ranges)
    }

    fn health_log(&mut self) -> Option<alloc::vec::Vec<u8>> {
        self.inner.health_log()
    }
}
