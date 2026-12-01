// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A disk that is a file** (AUD-2026-11-15-196): a Linux block device (`/dev/sdb`) opened by the Linux command
//! (`cargo xtask stick-write`), or an image file in the tests. Whole sectors by offset; [`Disk::flush`] is `fsync`. The
//! caller decides which device may be opened: this only reads and writes it.

use std::fs::File;
use std::os::unix::fs::FileExt;

use crate::disk::{Disk, DiskError};

/// A file read and written as a disk of `sector_size`-byte sectors.
#[derive(Debug)]
pub struct FileDisk {
    file: File,
    sector_size: u32,
    sectors: u64,
}

impl FileDisk {
    /// `file`, `bytes` long, as sectors of `sector_size` (512 or 4096; a last partial sector is left out).
    ///
    /// # Errors
    /// [`DiskError::OutOfRange`] for a sector size that is not 512 or 4096.
    pub fn new(file: File, sector_size: u32, bytes: u64) -> Result<Self, DiskError> {
        if !matches!(sector_size, 512 | 4096) {
            return Err(DiskError::OutOfRange);
        }
        Ok(Self {
            file,
            sector_size,
            sectors: bytes / u64::from(sector_size),
        })
    }

    fn range(&self, lba: u64, len: usize) -> Result<u64, DiskError> {
        let ss = u64::from(self.sector_size);
        let n = len as u64;
        if !n.is_multiple_of(ss) || lba.checked_add(n / ss).is_none_or(|end| end > self.sectors) {
            return Err(DiskError::OutOfRange);
        }
        Ok(lba * ss)
    }
}

fn io(e: &std::io::Error) -> DiskError {
    match e.raw_os_error() {
        // EROFS, EACCES, EPERM: a read-only stick or a lock switch.
        Some(30 | 13 | 1) => DiskError::WriteProtected,
        // ENODEV, ENXIO, ENOMEDIUM: the stick went away.
        Some(19 | 6 | 123) => DiskError::Gone,
        _ => DiskError::Io(e.to_string()),
    }
}

impl Disk for FileDisk {
    fn sector_size(&self) -> u32 {
        self.sector_size
    }

    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), DiskError> {
        let at = self.range(lba, buf.len())?;
        self.file.read_exact_at(buf, at).map_err(|e| io(&e))
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), DiskError> {
        let at = self.range(lba, data.len())?;
        self.file.write_all_at(data, at).map_err(|e| io(&e))
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.file.sync_all().map_err(|e| io(&e))
    }
}
