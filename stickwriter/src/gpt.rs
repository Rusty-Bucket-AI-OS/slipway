// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The partition tables of a stick**: the image's table moved to the stick's real end (what `sgdisk -e` does), and a check
//! of a written stick as strict as `sgdisk -v`, its hybrid MBR included.
//!
//! Nothing here parses or builds a table on its own. Tables are **read and validated by the block layer's reader**
//! (`rb_block::Table::read` and `read_backup`, every CRC and bound checked) through [`adapter`], which makes a [`Disk`] or
//! an image look like a block device; the moved table is **built by the installer's builder**
//! (`installplan::gptwrite::build`, 128 entries of 128 bytes at the standard places), keeping every entry's type, place and
//! name; the disk GUID and the partition GUIDs are the stick's own ([`identity`], AUD-2026-11-15-191) when a seed is given.
//! [`header`] reads the few header fields the block layer does not expose (the alternate header's place, the usable range,
//! where the entries lie), read-only.
//!
//! The hybrid MBR (the image builder's `xtask/src/image/hybrid.rs`: a protective `0xEE` entry from block 1 to the block
//! before the ESP, then the active `0xEF` ESP) covers only the start of the disk, so it is right on a stick of any size:
//! it is copied from the image unchanged, and [`mbr`] checks it.

pub mod adapter;
mod check;
pub(crate) mod header;
pub mod identity;
pub mod mbr;
mod relocate;

pub use check::check_disk;
pub use relocate::{relocate, relocate_keeping};

use crate::disk::Disk;

/// The sector size the release image is made for.
pub const SECTOR: u32 = 512;

/// Sectors one standard table's entry array takes on 512-byte sectors (128 entries of 128 bytes).
pub const TABLE_SECTORS: u64 = 32;

/// The first sector after the primary table (MBR, header, entries): where the image's body starts.
pub const BODY_START: u64 = 2 + TABLE_SECTORS;

/// Reads `count` sectors from `lba` of `disk`.
pub(crate) fn read_sectors<D: Disk + ?Sized>(
    disk: &mut D,
    lba: u64,
    count: u64,
) -> Result<Vec<u8>, crate::disk::DiskError> {
    let len = usize::try_from(count * u64::from(disk.sector_size()))
        .map_err(|_| crate::disk::DiskError::OutOfRange)?;
    let mut buf = vec![0u8; len];
    disk.read(lba, &mut buf)?;
    Ok(buf)
}
