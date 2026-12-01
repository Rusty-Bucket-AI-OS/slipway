// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mending a partition table that a power cut left half written.
//!
//! [`crate::apply`] writes the **backup** table first and the primary last (entries, then header). A cut at any point leaves one of three
//! states: the primary table is whole and old (the backup is not yet, or is whole and new but unused), the primary is whole and new, or the
//! primary's entries and header disagree (cut between the two) while the backup is whole and new. The last is the only one a reader
//! reports as damaged; [`repair_primary`] rebuilds the primary from the backup. It writes the primary table's own sectors and nothing else,
//! and only when the backup passes every check the primary gets.

use rb_block::{BlockDevice, Table};

use crate::error::ApplyError;
use crate::gptwrite;

/// What [`repair_primary`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repair {
    /// The primary table reads fine: nothing was written.
    Healthy,
    /// The primary was damaged and the backup was whole: the primary was rebuilt from it.
    Repaired,
}

/// Rebuilds a damaged primary table from the backup at the end of the disk.
///
/// # Errors
/// [`ApplyError::Stale`] when there is no table to mend (none at all, or both copies are damaged): nothing is written then.
/// [`ApplyError::Disk`] when the disk fails, [`ApplyError::Verify`] when the mended table does not read back.
pub fn repair_primary<D: BlockDevice + ?Sized>(dev: &mut D) -> Result<Repair, ApplyError> {
    match Table::read(dev) {
        Ok(_) => return Ok(Repair::Healthy),
        Err(e) if e.is_absent() => {
            return Err(ApplyError::Stale("the disk has no partition table to mend"));
        }
        Err(_) => {}
    }
    let backup = Table::read_backup(dev).map_err(|_| {
        ApplyError::Stale("the partition table is damaged and so is its backup copy")
    })?;
    let (ss, total) = (dev.sector_size(), dev.sector_count());
    // (AUD-2026-11-15-163: only a backup of the standard shape is copied; the rebuild would change any other.)
    check_backup_shape(dev, total)?;
    let entries: alloc::vec::Vec<gptwrite::Entry> = backup
        .partitions
        .iter()
        .map(|p| gptwrite::Entry {
            slot: p.index,
            type_guid: p.type_guid,
            guid: p.guid,
            first: p.first,
            last: p.last,
            attributes: p.attributes,
            name: p.name.clone(),
        })
        .collect();
    let image = gptwrite::build(ss, total, &backup.disk_guid, &entries)
        .ok_or(ApplyError::Geometry("the disk is too small"))?;
    dev.write(2, &image.primary_entries)?;
    // The entries must be durable before the header that vouches for them (a cache may reorder).
    dev.flush()?;
    dev.write(1, &image.primary_header)?;
    dev.flush()?;
    match Table::read(dev) {
        Ok(back) if back == backup => Ok(Repair::Repaired),
        _ => Err(ApplyError::Verify(
            "the mended table does not match the backup",
        )),
    }
}

fn u32_at(s: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([s[at], s[at + 1], s[at + 2], s[at + 3]])
}

/// The backup header's entry count and size are the ones [`gptwrite::build`] writes (128 of 128 bytes): any other shape would be
/// changed by the rebuild, so it is refused in words.
fn check_backup_shape<D: BlockDevice + ?Sized>(dev: &mut D, total: u64) -> Result<(), ApplyError> {
    let mut sector = alloc::vec![0u8; dev.sector_size() as usize];
    dev.read(total - 1, &mut sector)?;
    if u32_at(&sector, 80) as usize != gptwrite::ENTRIES
        || u32_at(&sector, 84) as usize != gptwrite::ENTRY_SIZE
    {
        return Err(ApplyError::Geometry(
            "the backup copy of the partition table has an unusual shape",
        ));
    }
    Ok(())
}
