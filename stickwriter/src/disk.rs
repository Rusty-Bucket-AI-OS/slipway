// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The disk being written**: what the Windows layer gives the core (a raw `\\.\PhysicalDriveN`), and what the tests fake.
//! Whole sectors only, as a raw disk opened without the cache demands.

use core::fmt;

/// Why a disk access failed, in the cases a person must be told apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskError {
    /// The stick refuses writes (its lock switch, or the stick itself).
    WriteProtected,
    /// The stick went away (unplugged, or another disk now has its number).
    Gone,
    /// The access is outside the disk or not whole sectors (a bug, never the person's doing).
    OutOfRange,
    /// The power went out (only the fake disk says this, in the tests).
    PowerLoss,
    /// Anything else the system reported, in its words.
    Io(String),
}

impl fmt::Display for DiskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WriteProtected => f.write_str("the stick is write-protected"),
            Self::Gone => f.write_str("the stick was removed"),
            Self::OutOfRange => f.write_str("an access outside the stick"),
            Self::PowerLoss => f.write_str("the power went out"),
            Self::Io(what) => write!(f, "the stick reported an error: {what}"),
        }
    }
}

impl std::error::Error for DiskError {}

/// A whole disk, addressed in sectors.
pub trait Disk {
    /// Bytes per sector (512 or 4096).
    fn sector_size(&self) -> u32;
    /// How many sectors the disk has.
    fn sector_count(&self) -> u64;
    /// Reads `buf.len() / sector_size` sectors from `lba`.
    ///
    /// # Errors
    /// The disk's error.
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), DiskError>;
    /// Writes `data.len() / sector_size` sectors at `lba`. Not durable until [`flush`](Self::flush), and not atomic: a cut
    /// may leave any part of it.
    ///
    /// # Errors
    /// The disk's error.
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), DiskError>;
    /// Makes every write so far durable.
    ///
    /// # Errors
    /// The disk's error.
    fn flush(&mut self) -> Result<(), DiskError>;

    /// The disk's size in bytes.
    fn size_bytes(&self) -> u64 {
        self.sector_count() * u64::from(self.sector_size())
    }
}

impl<D: Disk + ?Sized> Disk for &mut D {
    fn sector_size(&self) -> u32 {
        (**self).sector_size()
    }
    fn sector_count(&self) -> u64 {
        (**self).sector_count()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), DiskError> {
        (**self).read(lba, buf)
    }
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), DiskError> {
        (**self).write(lba, data)
    }
    fn flush(&mut self) -> Result<(), DiskError> {
        (**self).flush()
    }
}
