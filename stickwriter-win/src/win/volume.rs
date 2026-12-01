// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The stick's volumes**: every volume Windows has (lettered or not), the disks each lies on, and their letters; and,
//! for the write, every volume of the stick locked and dismounted, the handles held until the write ends, so Windows
//! can't write to it meanwhile (and keeps its "format the disk" pop-ups away).

use std::collections::HashMap;

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumeNameForVolumeMountPointW,
    GetVolumePathNameW, GetVolumePathNamesForVolumeNameW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
};
use windows_sys::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME};
use windows_sys::Win32::System::Threading::Sleep;

use crate::errors;
use crate::parse;
use crate::win::handle::{Handle, wide};

/// How many times a lock is tried, and the wait between tries (another program may let go of the volume).
const LOCK_TRIES: u32 = 5;
const LOCK_WAIT_MS: u32 = 500;

/// Every volume's name (`\\?\Volume{…}\`).
fn volume_names() -> Vec<String> {
    let mut names = Vec::new();
    let mut buf = [0u16; 64];
    // SAFETY: the buffer is valid for its length in UTF-16 units.
    let find = unsafe { FindFirstVolumeW(buf.as_mut_ptr(), buf.len() as u32) };
    if find == INVALID_HANDLE_VALUE {
        return names;
    }
    loop {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        names.push(String::from_utf16_lossy(&buf[..end]));
        // SAFETY: `find` is the open search handle and the buffer is valid for its length.
        if unsafe { FindNextVolumeW(find, buf.as_mut_ptr(), buf.len() as u32) } == 0 {
            break;
        }
    }
    // SAFETY: `find` is open and closed once here.
    unsafe { FindVolumeClose(find) };
    names
}

/// The device path of a volume name (its trailing backslash removed, as `CreateFileW` wants for the volume itself).
fn device_path(name: &str) -> String {
    name.trim_end_matches('\\').to_string()
}

/// The disks the volume at `path` (`\\?\Volume{…}` or `\\.\C:`) lies on (empty when it can't be asked: no media, an
/// optical drive).
pub fn disks_of(path: &str) -> Vec<u32> {
    let Ok(handle) = Handle::open(path, 0, 0) else {
        return Vec::new();
    };
    handle
        .query(
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            &[],
            8 + 24 * 16,
            parse::extent_disks,
        )
        .unwrap_or_default()
}

/// The disks the volume holding the file at `path` lies on (empty when it can't be told).
pub fn disks_of_file(path: &std::path::Path) -> Vec<u32> {
    let wpath = wide(&path.to_string_lossy());
    let mut mount = [0u16; 1024];
    // SAFETY: `wpath` is NUL-terminated and the buffer is valid for its length.
    if unsafe { GetVolumePathNameW(wpath.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) } == 0 {
        return Vec::new();
    }
    let mut name = [0u16; 64];
    // SAFETY: `mount` was NUL-terminated by the call above and the buffer is valid for its length.
    if unsafe {
        GetVolumeNameForVolumeMountPointW(mount.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    } == 0
    {
        return Vec::new();
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    disks_of(&device_path(&String::from_utf16_lossy(&name[..end])))
}

/// The drive letters of a volume name.
fn letters_of(name: &str) -> Vec<char> {
    let wname = wide(name);
    let mut buf = [0u16; 512];
    let mut needed = 0u32;
    // SAFETY: `wname` is NUL-terminated, the buffer is valid for its length, `needed` is a valid out pointer.
    let ok = unsafe {
        GetVolumePathNamesForVolumeNameW(
            wname.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    parse::multi_sz(&buf)
        .iter()
        .filter_map(|p| parse::drive_letter(p))
        .collect()
}

/// Every disk's volume letters.
pub fn letters_by_disk() -> HashMap<u32, Vec<char>> {
    let mut map: HashMap<u32, Vec<char>> = HashMap::new();
    for name in volume_names() {
        let letters = letters_of(&name);
        for disk in disks_of(&device_path(&name)) {
            map.entry(disk).or_default().extend(letters.iter().copied());
        }
    }
    map
}

/// The volumes of a disk, locked and dismounted; unlocked when dropped (closing the handles).
pub struct Locked {
    _handles: Vec<Handle>,
}

/// Locks and dismounts every volume on `disk`.
///
/// # Errors
/// A plain sentence naming the volume that could not be locked; nothing has been written then.
pub fn lock_disk(disk: u32) -> Result<Locked, String> {
    let mut handles = Vec::new();
    for name in volume_names() {
        let path = device_path(&name);
        if !disks_of(&path).contains(&disk) {
            continue;
        }
        let shown = letters_of(&name).first().map_or_else(
            || "a volume without a letter".to_string(),
            |l| format!("{l}:"),
        );
        let handle = Handle::open(&path, GENERIC_READ | GENERIC_WRITE, 0).map_err(|code| {
            format!(
                "Windows would not open the stick's volume {shown}: {}",
                errors::words(code)
            )
        })?;
        lock(&handle).map_err(|code| {
            format!(
                "Windows would not let go of the stick's volume {shown}: {}",
                errors::words(code)
            )
        })?;
        // A dismount failure after a lock is harmless: the lock alone keeps every other writer out.
        let _ = handle.ioctl(FSCTL_DISMOUNT_VOLUME, &[], &mut []);
        handles.push(handle);
    }
    Ok(Locked { _handles: handles })
}

fn lock(handle: &Handle) -> Result<(), u32> {
    let mut last = 0;
    for attempt in 0..LOCK_TRIES {
        match handle.ioctl(FSCTL_LOCK_VOLUME, &[], &mut []) {
            Ok(_) => return Ok(()),
            Err(code) => last = code,
        }
        if attempt + 1 < LOCK_TRIES {
            // SAFETY: Sleep only suspends this (worker) thread.
            unsafe { Sleep(LOCK_WAIT_MS) };
        }
    }
    Err(last)
}
