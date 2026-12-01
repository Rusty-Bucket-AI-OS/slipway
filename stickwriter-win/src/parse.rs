// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The answers of Windows' disk queries, read from bytes**: the Windows layer asks with `DeviceIoControl` into a plain
//! byte buffer and these read it, by the documented x64 layouts, with every offset checked. No pointer casts, and tested on
//! any host.

/// What `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceProperty`) says about a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDescriptor {
    /// Whether it reports removable media.
    pub removable: bool,
    /// Windows' `STORAGE_BUS_TYPE` number.
    pub bus_type: u32,
    /// The vendor, trimmed.
    pub vendor: String,
    /// The product, trimmed.
    pub product: String,
    /// The serial number, trimmed.
    pub serial: String,
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let piece = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(piece.try_into().ok()?))
}

fn i64_at(bytes: &[u8], at: usize) -> Option<i64> {
    let piece = bytes.get(at..at.checked_add(8)?)?;
    Some(i64::from_le_bytes(piece.try_into().ok()?))
}

/// The NUL-terminated text at `offset` (0 means none), trimmed; non-ASCII bytes are dropped.
fn text_at(bytes: &[u8], offset: u32) -> String {
    let Some(start) = usize::try_from(offset).ok().filter(|&o| o != 0) else {
        return String::new();
    };
    let Some(rest) = bytes.get(start..) else {
        return String::new();
    };
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let text: String = rest[..end]
        .iter()
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .map(|&b| char::from(b))
        .collect();
    text.trim().to_string()
}

/// Reads a `STORAGE_DEVICE_DESCRIPTOR` (`None` when it is shorter than its fixed part).
pub fn device_descriptor(bytes: &[u8]) -> Option<DeviceDescriptor> {
    // Version @0, Size @4, DeviceType @8, Modifier @9, RemovableMedia @10, CommandQueueing @11, VendorIdOffset @12,
    // ProductIdOffset @16, ProductRevisionOffset @20, SerialNumberOffset @24, BusType @28, RawPropertiesLength @32.
    let size = usize::try_from(u32_at(bytes, 4)?).ok()?;
    let bytes = bytes.get(..size.min(bytes.len()))?;
    let bus_type = u32_at(bytes, 28)?;
    Some(DeviceDescriptor {
        removable: *bytes.get(10)? != 0,
        bus_type,
        vendor: text_at(bytes, u32_at(bytes, 12)?),
        product: text_at(bytes, u32_at(bytes, 16)?),
        serial: text_at(bytes, u32_at(bytes, 24)?),
    })
}

/// Reads a `STORAGE_DEVICE_NUMBER`: the disk number (`DeviceNumber`, at 4).
pub fn device_number(bytes: &[u8]) -> Option<u32> {
    u32_at(bytes, 4)
}

/// Reads a `GET_LENGTH_INFORMATION`: the length in bytes.
pub fn length_info(bytes: &[u8]) -> Option<u64> {
    u64::try_from(i64_at(bytes, 0)?).ok()
}

/// Reads a `DISK_GEOMETRY_EX`: `BytesPerSector` (in its `DISK_GEOMETRY`, at 20), when it is a usable size.
pub fn sector_size(bytes: &[u8]) -> Option<u32> {
    u32_at(bytes, 20).filter(|s| s.is_power_of_two() && (512..=65536).contains(s))
}

/// Reads a `VOLUME_DISK_EXTENTS`: the disk number of each extent (a count at 0, then 24-byte extents from 8, each with its
/// `DiskNumber` first).
pub fn extent_disks(bytes: &[u8]) -> Option<Vec<u32>> {
    let count = usize::try_from(u32_at(bytes, 0)?).ok()?;
    (0..count)
        .map(|i| u32_at(bytes, 8usize.checked_add(i.checked_mul(24)?)?))
        .collect()
}

/// Reads a `DRIVE_LAYOUT_INFORMATION_EX` into the disk's layout mark: its partition style, its disk signature (MBR) or
/// disk GUID (GPT), and its partition count. Two sticks of one model with no serial number differ here unless both are
/// blank or were written from the same image (`PartitionStyle` @0, `PartitionCount` @4, `Mbr.Signature` or
/// `Gpt.DiskId` @8).
pub fn drive_layout(bytes: &[u8]) -> Option<String> {
    let style = u32_at(bytes, 0)?;
    let count = u32_at(bytes, 4)?;
    match style {
        0 => Some(format!("MBR {:08X}, {count} partitions", u32_at(bytes, 8)?)),
        1 => {
            let id = bytes.get(8..24)?;
            let hex: String = id.iter().map(|b| format!("{b:02X}")).collect();
            Some(format!("GPT {hex}, {count} partitions"))
        }
        2 => Some("blank (no partition table)".to_string()),
        _ => None,
    }
}

/// Splits a buffer of NUL-separated wide strings (ending with an empty one) into strings, as
/// `GetLogicalDriveStringsW` and `GetVolumePathNamesForVolumeNameW` return.
pub fn multi_sz(wide: &[u16]) -> Vec<String> {
    wide.split(|&c| c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The drive letter of a path like `E:\` (`None` for a folder mount point).
pub fn drive_letter(path: &str) -> Option<char> {
    let mut chars = path.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let rest: String = chars.collect();
    (letter.is_ascii_uppercase() && (rest == ":\\" || rest == ":")).then_some(letter)
}

#[cfg(test)]
#[path = "tests/parse.rs"]
mod tests;
