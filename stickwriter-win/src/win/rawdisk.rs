// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The raw stick**: `\\.\PhysicalDriveN` opened unbuffered and write-through, as the core's [`Disk`]. Right after
//! opening, the handle itself is asked which disk it is and compared with what the person picked; a write-protected
//! stick is refused in words. Transfers go through a sector-aligned bounce buffer, as unbuffered I/O demands.

use std::ptr;

use stickwriter::{Disk, DiskError};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BEGIN, FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH, FlushFileBuffers, ReadFile,
    SetFilePointerEx, WriteFile,
};
use windows_sys::Win32::System::Ioctl::{IOCTL_DISK_IS_WRITABLE, IOCTL_DISK_UPDATE_PROPERTIES};

use crate::errors::{self, disk_error};
use crate::identity::{DiskIdentity, same_disk};
use crate::win::devices::{disk_path, query};
use crate::win::handle::{Handle, last_error};

/// The bounce buffer's size: the core's chunk (4 MiB) in one transfer.
const BOUNCE: usize = 4 << 20;
/// The alignment of the bounce buffer (covers 512- and 4096-byte sectors).
const ALIGN: usize = 4096;

/// The raw stick, open for writing.
pub struct RawDisk {
    handle: Handle,
    sector_size: u32,
    sector_count: u64,
    bounce: Vec<u8>,
    offset: usize,
}

impl RawDisk {
    /// Opens disk `chosen.number` and checks it is still the stick the person picked, and that it takes writes.
    ///
    /// # Errors
    /// A plain sentence; nothing has been written.
    pub fn open(chosen: &DiskIdentity) -> Result<Self, String> {
        let flags = FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH;
        let handle = Handle::open(
            &disk_path(chosen.number),
            GENERIC_READ | GENERIC_WRITE,
            flags,
        )
        .map_err(|code| format!("the stick could not be opened: {}", errors::words(code)))?;
        let now = query(&handle).map_err(|code| {
            format!(
                "the stick could not be asked what it is: {}",
                errors::words(code)
            )
        })?;
        same_disk(chosen, &now.identity()).map_err(|changed| changed.to_string())?;
        if let Err(code) = handle.ioctl(IOCTL_DISK_IS_WRITABLE, &[], &mut []) {
            return Err(match code {
                errors::WRITE_PROTECT => {
                    "the stick is write-protected: slide its lock switch off (or use another stick); nothing was written"
                        .to_string()
                }
                other => format!("the stick refuses writes: {}", errors::words(other)),
            });
        }
        let bounce = vec![0u8; BOUNCE + ALIGN];
        let offset = bounce.as_ptr().align_offset(ALIGN).min(ALIGN);
        Ok(Self {
            handle,
            sector_size: now.sector_size,
            sector_count: now.size_bytes / u64::from(now.sector_size),
            bounce,
            offset,
        })
    }

    /// Tells Windows to read the new partition table (after the write).
    pub fn update_properties(&self) {
        let _ = self
            .handle
            .ioctl(IOCTL_DISK_UPDATE_PROPERTIES, &[], &mut []);
    }

    fn check(&self, lba: u64, len: usize) -> Result<(), DiskError> {
        let ss = self.sector_size as usize;
        let sectors = (len / ss) as u64;
        if !len.is_multiple_of(ss)
            || lba
                .checked_add(sectors)
                .is_none_or(|end| end > self.sector_count)
        {
            return Err(DiskError::OutOfRange);
        }
        Ok(())
    }

    fn seek(&self, byte: u64) -> Result<(), DiskError> {
        let at = i64::try_from(byte).map_err(|_| DiskError::OutOfRange)?;
        // SAFETY: the handle is open; no new-position out pointer is asked for.
        if unsafe { SetFilePointerEx(self.handle.raw(), at, ptr::null_mut(), FILE_BEGIN) } == 0 {
            return Err(disk_error(last_error()));
        }
        Ok(())
    }

    fn bounce(&mut self, len: usize) -> &mut [u8] {
        &mut self.bounce[self.offset..self.offset + len]
    }
}

impl Disk for RawDisk {
    fn sector_size(&self) -> u32 {
        self.sector_size
    }

    fn sector_count(&self) -> u64 {
        self.sector_count
    }

    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), DiskError> {
        self.check(lba, buf.len())?;
        let ss = u64::from(self.sector_size);
        for (i, piece) in buf.chunks_mut(BOUNCE).enumerate() {
            self.seek(lba * ss + (i * BOUNCE) as u64)?;
            let len = piece.len();
            let handle = self.handle.raw();
            let bounce = self.bounce(len);
            let mut got = 0u32;
            // SAFETY: `bounce` is valid and aligned for `len` bytes (len ≤ 4 MiB fits u32); the call is synchronous.
            let ok = unsafe {
                ReadFile(
                    handle,
                    bounce.as_mut_ptr(),
                    len as u32,
                    &mut got,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(disk_error(last_error()));
            }
            if got as usize != len {
                return Err(DiskError::OutOfRange);
            }
            piece.copy_from_slice(bounce);
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), DiskError> {
        self.check(lba, data.len())?;
        let ss = u64::from(self.sector_size);
        for (i, piece) in data.chunks(BOUNCE).enumerate() {
            self.seek(lba * ss + (i * BOUNCE) as u64)?;
            let len = piece.len();
            let handle = self.handle.raw();
            let bounce = self.bounce(len);
            bounce.copy_from_slice(piece);
            let mut put = 0u32;
            // SAFETY: `bounce` is valid and aligned for `len` bytes (len ≤ 4 MiB fits u32); the call is synchronous.
            let ok = unsafe {
                WriteFile(
                    handle,
                    bounce.as_ptr(),
                    len as u32,
                    &mut put,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(disk_error(last_error()));
            }
            if put as usize != len {
                return Err(DiskError::OutOfRange);
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        // SAFETY: the handle is open.
        if unsafe { FlushFileBuffers(self.handle.raw()) } == 0 {
            return Err(disk_error(last_error()));
        }
        Ok(())
    }
}
