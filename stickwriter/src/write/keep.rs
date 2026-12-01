// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **An appliance stick written again** (AUD-2026-11-15-195). A stick in appliance mode has its own data partition
//! (`RB-STICKDATA`, the person's encrypted system) after the image's partitions. A stick has no update slots, so a newer release
//! goes on by writing the stick again; a write that drops that partition from the table loses the system without a word. So
//! before anything is written the stick's own table is read: its data partition is **kept** in the new table, slot, GUID and
//! sectors unchanged, when it lies wholly past the new image's body; when the body would cover it the write is refused
//! ([`WriteError::ApplianceData`]) and nothing is written. Started from the stick again, **Appliance mode** with the same
//! password opens the kept data (the kernel's "chosen again" path).

use installplan::gptwrite::Entry;
use rb_block::Table;

use super::WriteError;
use crate::disk::Disk;
use crate::gpt::adapter::DiskDevice;

/// The GPT name of an appliance stick's data partition (`trymode::appliance::DATA_PARTITION`).
pub const DATA_PARTITION: &str = "RB-STICKDATA";

/// The stick's data partition to keep (none when the stick has no readable table or no such partition), checked against the new
/// image's `body_last` sector and its `image` table (a slot the image uses moves to the first free one).
///
/// # Errors
/// [`WriteError::ApplianceData`] when the body would cover it.
pub(crate) fn kept<D: Disk + ?Sized>(
    disk: &mut D,
    body_last: u64,
    image: &Table,
) -> Result<Vec<Entry>, WriteError> {
    let Ok(table) = Table::read(&mut DiskDevice::new(disk)) else {
        return Ok(Vec::new());
    };
    let Some(p) = table.partitions.iter().find(|p| p.name == DATA_PARTITION) else {
        return Ok(Vec::new());
    };
    if p.first <= body_last {
        return Err(WriteError::ApplianceData);
    }
    let used = |slot: u32| image.partitions.iter().any(|q| q.index == slot);
    let slot = if used(p.index) {
        (1..=installplan::gptwrite::ENTRIES as u32)
            .find(|s| !used(*s))
            .ok_or(WriteError::ApplianceData)?
    } else {
        p.index
    };
    Ok(vec![Entry {
        slot,
        type_guid: p.type_guid,
        guid: p.guid,
        first: p.first,
        last: p.last,
        attributes: p.attributes,
        name: p.name.clone(),
    }])
}
