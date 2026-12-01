// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one interface every disk driver implements, and the range checks every implementation shares.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::error::BlockError;

/// A disk: an array of equal sectors, read and written whole.
///
/// Buffers are a whole number of sectors (never empty); `lba` counts sectors from the start of
/// this device (a [`crate::PartitionView`] counts from its partition's start).
pub trait BlockDevice {
    /// Bytes per sector (a power of two, at least 512).
    fn sector_size(&self) -> u32;

    /// How many sectors the device has.
    fn sector_count(&self) -> u64;

    /// Reads `buf.len() / sector_size` sectors starting at `lba`.
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError>;

    /// Writes `data.len() / sector_size` sectors starting at `lba`.
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError>;

    /// Makes every completed write durable.
    fn flush(&mut self) -> Result<(), BlockError>;

    /// Whether a write of `sectors` sectors at `lba` would be accepted, without writing. A
    /// guarded device answers with its policy; a plain device accepts anything in range. The
    /// write-back cache asks this when a write is *made*, so a refused write is never held back
    /// to fail at flush time.
    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, sectors)
    }

    /// Tells the device the sectors of `ranges` (first LBA, sectors) hold nothing worth keeping (TRIM, Dataset Management
    /// Deallocate, UNMAP), and returns how many sectors were discarded. **A discard loses data as surely as a write**, so every
    /// layer that judges a write judges each range of a discard the same way, and refuses the whole call if one range is refused.
    /// After a discard the sectors read as anything (often zeros): only free space is ever discarded.
    ///
    /// The default is a device with no discard: nothing is sent and the answer is `Ok(0)`.
    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        let _ = ranges;
        Ok(0)
    }

    /// The drive's own health report: an NVMe drive's SMART / Health Information log (512 bytes, log page 2). `None` when the
    /// device keeps none or could not give it (the default: a stick, a virtual disk).
    fn health_log(&mut self) -> Option<Vec<u8>> {
        None
    }
}

impl<T: BlockDevice + ?Sized> BlockDevice for Box<T> {
    fn sector_size(&self) -> u32 {
        (**self).sector_size()
    }

    fn sector_count(&self) -> u64 {
        (**self).sector_count()
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        (**self).read(lba, buf)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        (**self).write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        (**self).flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        (**self).check_write(lba, sectors)
    }

    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        (**self).discard(ranges)
    }

    fn health_log(&mut self) -> Option<Vec<u8>> {
        (**self).health_log()
    }
}

/// A borrowed device is a device (a reader that only looks at a disk the registry owns).
impl<T: BlockDevice + ?Sized> BlockDevice for &mut T {
    fn sector_size(&self) -> u32 {
        (**self).sector_size()
    }

    fn sector_count(&self) -> u64 {
        (**self).sector_count()
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        (**self).read(lba, buf)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        (**self).write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        (**self).flush()
    }

    fn check_write(&self, lba: u64, sectors: u64) -> Result<(), BlockError> {
        (**self).check_write(lba, sectors)
    }

    fn discard(&mut self, ranges: &[(u64, u64)]) -> Result<u64, BlockError> {
        (**self).discard(ranges)
    }

    fn health_log(&mut self) -> Option<Vec<u8>> {
        (**self).health_log()
    }
}

/// How many sectors a buffer of `len` bytes is, if it is a non-empty whole number of them.
pub fn sectors_of(sector_size: u32, len: usize) -> Result<u64, BlockError> {
    let size = sector_size as usize;
    if size == 0 || len == 0 || !len.is_multiple_of(size) {
        return Err(BlockError::BadLength);
    }
    Ok((len / size) as u64)
}

/// Checks that `count` sectors from `lba` lie inside a device of `total` sectors.
pub fn check_range(total: u64, lba: u64, count: u64) -> Result<(), BlockError> {
    match lba.checked_add(count) {
        Some(end) if end <= total => Ok(()),
        _ => Err(BlockError::OutOfRange),
    }
}
