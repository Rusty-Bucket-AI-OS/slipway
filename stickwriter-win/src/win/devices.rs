// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Listing the disks**: each `\\.\PhysicalDriveN` (N from 0 to 63) opened for queries only, its number, bus, removable
//! flag, names, size and sector size; the letters of its volumes; and whether the Windows volume is on it. The filter
//! itself (`crate::devices`) is portable.

use std::collections::HashMap;

use windows_sys::Win32::System::Ioctl::{
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_GET_LENGTH_INFO,
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

use crate::devices::{Bus, DiskInfo};
use crate::errors;
use crate::identity::DiskIdentity;
use crate::parse;
use crate::win::handle::Handle;
use crate::win::volume;

/// How many disk numbers are tried.
const MAX_DISKS: u32 = 64;

/// The `\\.\PhysicalDriveN` path of disk `n`.
pub fn disk_path(n: u32) -> String {
    format!("\\\\.\\PhysicalDrive{n}")
}

/// `STORAGE_PROPERTY_QUERY { StorageDeviceProperty, PropertyStandardQuery }` as bytes (both zero, plus padding).
const DEVICE_PROPERTY_QUERY: [u8; 12] = [0; 12];

/// Room for a `DRIVE_LAYOUT_INFORMATION_EX` with 128 partitions (48 bytes, then 144 per partition).
const LAYOUT_BYTES: usize = 48 + 128 * 144;

/// What a disk handle says about itself.
pub struct Queried {
    /// Its number.
    pub number: u32,
    /// The device descriptor.
    pub descriptor: parse::DeviceDescriptor,
    /// The size in bytes.
    pub size_bytes: u64,
    /// Bytes per sector.
    pub sector_size: u32,
    /// Its partition layout mark (`None` when Windows would not say).
    pub layout: Option<String>,
}

impl Queried {
    /// The identity checked before writing.
    pub fn identity(&self) -> DiskIdentity {
        DiskIdentity {
            number: self.number,
            vendor: self.descriptor.vendor.clone(),
            product: self.descriptor.product.clone(),
            serial: self.descriptor.serial.clone(),
            size_bytes: self.size_bytes,
            layout: self.layout.clone(),
        }
    }
}

/// Asks an open disk handle for its number, descriptor, size and sector size.
///
/// # Errors
/// Windows' error number.
pub fn query(handle: &Handle) -> Result<Queried, u32> {
    let number = handle.query(
        IOCTL_STORAGE_GET_DEVICE_NUMBER,
        &[],
        12,
        parse::device_number,
    )?;
    let descriptor = handle.query(
        IOCTL_STORAGE_QUERY_PROPERTY,
        &DEVICE_PROPERTY_QUERY,
        1024,
        parse::device_descriptor,
    )?;
    let size_bytes = handle.query(IOCTL_DISK_GET_LENGTH_INFO, &[], 8, parse::length_info)?;
    let sector_size = handle
        .query(
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            &[],
            256,
            parse::sector_size,
        )
        .unwrap_or(512);
    let layout = handle
        .query(
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            &[],
            LAYOUT_BYTES,
            parse::drive_layout,
        )
        .ok();
    Ok(Queried {
        number,
        descriptor,
        size_bytes,
        sector_size,
        layout,
    })
}

/// The disk numbers the Windows volume lies on.
fn windows_disks() -> Vec<u32> {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer is valid for its length in UTF-16 units.
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return Vec::new();
    }
    let dir = String::from_utf16_lossy(&buf[..len]);
    match parse::drive_letter(&dir.chars().take(2).collect::<String>()) {
        Some(letter) => volume::disks_of(&format!("\\\\.\\{letter}:")),
        None => Vec::new(),
    }
}

/// Every disk Windows has, with letters and the Windows flag.
///
/// # Errors
/// A plain sentence when no disk could be queried at all (usually missing administrator rights).
pub fn list() -> Result<Vec<DiskInfo>, String> {
    let letters: HashMap<u32, Vec<char>> = volume::letters_by_disk();
    let windows = windows_disks();
    let mut disks = Vec::new();
    let mut refused = None;
    for n in 0..MAX_DISKS {
        let handle = match Handle::open(&disk_path(n), 0, 0) {
            Ok(h) => h,
            Err(errors::FILE_NOT_FOUND | errors::PATH_NOT_FOUND) => continue,
            Err(code) => {
                refused = Some(code);
                continue;
            }
        };
        let Ok(q) = query(&handle) else { continue };
        disks.push(DiskInfo {
            number: q.number,
            bus: Bus::from_storage_bus_type(q.descriptor.bus_type),
            removable: q.descriptor.removable,
            vendor: q.descriptor.vendor,
            product: q.descriptor.product,
            serial: q.descriptor.serial,
            size_bytes: q.size_bytes,
            sector_size: q.sector_size,
            layout: q.layout,
            letters: letters.get(&q.number).cloned().unwrap_or_default(),
            // A Windows volume that couldn't be found is treated as on every disk: list nothing rather than guess.
            holds_windows: windows.is_empty() || windows.contains(&q.number),
        });
    }
    match (disks.is_empty(), refused) {
        (true, Some(code)) => Err(format!(
            "Windows would not list the disks: {}",
            errors::words(code)
        )),
        _ => Ok(disks),
    }
}
