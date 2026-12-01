// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building the bytes of a standard GUID Partition Table (128 entries of 128 bytes, at both ends of
//! the disk). Pure: it returns sectors to write; [`crate::apply`] decides whether they may be written.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use rb_block::Guid;
use rb_block::crc::crc32;

/// Entries in the table.
pub const ENTRIES: usize = 128;
/// Bytes in one entry.
pub const ENTRY_SIZE: usize = 128;

/// One partition entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Slot, counted from 1.
    pub slot: u32,
    /// Type GUID.
    pub type_guid: Guid,
    /// Unique GUID.
    pub guid: Guid,
    /// First sector.
    pub first: u64,
    /// Last sector.
    pub last: u64,
    /// Attribute flags.
    pub attributes: u64,
    /// Name (at most 36 UTF-16 units are kept).
    pub name: String,
}

/// Sectors one table takes.
pub fn table_sectors(sector_size: u32) -> u64 {
    (ENTRIES * ENTRY_SIZE).div_ceil(sector_size as usize) as u64
}

/// The sectors of a whole table, ready to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableImage {
    /// Sector 1.
    pub primary_header: Vec<u8>,
    /// Sector 2 on.
    pub primary_entries: Vec<u8>,
    /// The last sector.
    pub backup_header: Vec<u8>,
    /// Where the backup entries start.
    pub backup_entries_lba: u64,
    /// The backup entries (the same bytes as the primary's).
    pub entries: Vec<u8>,
}

fn entries_bytes(sector_size: u32, entries: &[Entry]) -> Vec<u8> {
    let mut raw = vec![0u8; table_sectors(sector_size) as usize * sector_size as usize];
    for e in entries {
        let at = (e.slot as usize - 1) * ENTRY_SIZE;
        let b = &mut raw[at..at + ENTRY_SIZE];
        b[0..16].copy_from_slice(&e.type_guid);
        b[16..32].copy_from_slice(&e.guid);
        b[32..40].copy_from_slice(&e.first.to_le_bytes());
        b[40..48].copy_from_slice(&e.last.to_le_bytes());
        b[48..56].copy_from_slice(&e.attributes.to_le_bytes());
        for (j, unit) in e.name.encode_utf16().take(36).enumerate() {
            b[56 + 2 * j..58 + 2 * j].copy_from_slice(&unit.to_le_bytes());
        }
    }
    raw
}

#[allow(clippy::too_many_arguments)]
fn header(
    ss: u32,
    my: u64,
    alt: u64,
    usable: (u64, u64),
    disk: &Guid,
    entries_lba: u64,
    crc: u32,
) -> Vec<u8> {
    let mut h = vec![0u8; ss as usize];
    h[0..8].copy_from_slice(b"EFI PART");
    h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    h[12..16].copy_from_slice(&92u32.to_le_bytes());
    h[24..32].copy_from_slice(&my.to_le_bytes());
    h[32..40].copy_from_slice(&alt.to_le_bytes());
    h[40..48].copy_from_slice(&usable.0.to_le_bytes());
    h[48..56].copy_from_slice(&usable.1.to_le_bytes());
    h[56..72].copy_from_slice(disk);
    h[72..80].copy_from_slice(&entries_lba.to_le_bytes());
    h[80..84].copy_from_slice(&(ENTRIES as u32).to_le_bytes());
    h[84..88].copy_from_slice(&(ENTRY_SIZE as u32).to_le_bytes());
    h[88..92].copy_from_slice(&crc.to_le_bytes());
    let header_crc = crc32(&h[..92]);
    h[16..20].copy_from_slice(&header_crc.to_le_bytes());
    h
}

/// The table for a disk of `total` sectors holding `entries`. `None` if the disk is too small.
pub fn build(sector_size: u32, total: u64, disk: &Guid, entries: &[Entry]) -> Option<TableImage> {
    let t = table_sectors(sector_size);
    let usable = (2 + t, total.checked_sub(2 + t)?);
    if usable.0 > usable.1
        || entries
            .iter()
            .any(|e| e.slot == 0 || e.slot as usize > ENTRIES)
    {
        return None;
    }
    let raw = entries_bytes(sector_size, entries);
    let crc = crc32(&raw[..ENTRIES * ENTRY_SIZE]);
    let backup_lba = total - 1 - t;
    Some(TableImage {
        primary_header: header(sector_size, 1, total - 1, usable, disk, 2, crc),
        primary_entries: raw.clone(),
        backup_header: header(sector_size, total - 1, 1, usable, disk, backup_lba, crc),
        backup_entries_lba: backup_lba,
        entries: raw,
    })
}

/// A protective MBR for a disk of `total` sectors (one partition of type 0xEE covering the disk).
pub fn protective_mbr(sector_size: u32, total: u64) -> Vec<u8> {
    protective_mbr_over(&[], sector_size, total)
}

/// [`protective_mbr`] written over the sector 0 a disk already has (`old`, empty for none): its boot code and disk signature (the
/// first 446 bytes) are kept, and the four partition entries are made one protective entry again, so a hybrid MBR's old entries
/// (our own stick layout has one) never point at partitions the new table no longer has (AUD-2026-11-15-158).
pub fn protective_mbr_over(old: &[u8], sector_size: u32, total: u64) -> Vec<u8> {
    let mut s = vec![0u8; sector_size as usize];
    if old.len() == s.len() {
        s[..446].copy_from_slice(&old[..446]);
    }
    let fresh = protective_entries(sector_size, total);
    s[446..].copy_from_slice(&fresh[446..]);
    s
}

fn protective_entries(sector_size: u32, total: u64) -> Vec<u8> {
    let mut s = vec![0u8; sector_size as usize];
    s[446] = 0;
    s[447..450].copy_from_slice(&[0x00, 0x02, 0x00]);
    s[450] = 0xee;
    s[451..454].copy_from_slice(&[0xff, 0xff, 0xff]);
    s[454..458].copy_from_slice(&1u32.to_le_bytes());
    let size = u32::try_from(total - 1).unwrap_or(u32::MAX);
    s[458..462].copy_from_slice(&size.to_le_bytes());
    s[510] = 0x55;
    s[511] = 0xaa;
    s
}
