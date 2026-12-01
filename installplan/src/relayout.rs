// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Where a re-install puts the earlier install's two partitions** (task t2-boot-1gib, approved by RB Strategist on 2026-11-24).
//!
//! - *Wipe and install* erases both anyway. When they are **next to each other** (either order), their combined space is laid out
//!   again: `RB-EFI` gets the current boot partition size ([`Settings::esp_bytes`], at least 1 GiB on a real machine), `RB-DATA` the
//!   rest, in the same order and the **same two table slots**, so the other systems' partition numbers (their GRUB entries, their
//!   firmware entries) do not move. Both new ranges lie inside the union of the two old ones, so no write lands outside the space the
//!   two partitions had. A combined space too small for the boot partition and the least data is refused before anything is written.
//! - When they are **not next to each other**, *Wipe and install* puts both back where they were, as before; and a boot partition that
//!   cannot hold two copies of this release is said **before the person commits** ([`two_slots_note`]): the same sentence as
//!   *Re-install, keep my data*, which always keeps the boot partition as it is (the owner's decision: no special handling for older
//!   installs).
//!
//! Before this, *Wipe and install* always remade both at their old first and last sectors, in their old slots.

use alloc::format;
use alloc::string::String;

use crate::disk::Part;
use crate::error::PlanError;
use crate::ids::{GuidSource, RB_DATA_NAME, RB_EFI_NAME};
use crate::place::{align_sectors, sectors_aligned};
use crate::settings::Settings;
use crate::step::{NewPart, Role};
use crate::units::human;

/// The two new partitions of a wipe: the boot partition and the data partition.
pub(crate) struct Laid {
    pub esp: NewPart,
    pub data: NewPart,
    /// Whether they were laid out again (`false`: both where they were).
    pub relaid: bool,
}

fn new_part(p: &Part, role: Role, first: u64, last: u64, guids: &mut dyn GuidSource) -> NewPart {
    NewPart {
        role,
        first,
        last,
        guid: guids.next_guid(),
        type_guid: p.type_guid,
        name: p.name.clone(),
    }
}

/// `p` made again where it was, with a new identity (*Re-install, keep my data*'s boot partition; both of a wipe whose partitions are
/// apart).
pub(crate) fn in_place(p: &Part, role: Role, guids: &mut dyn GuidSource) -> NewPart {
    new_part(p, role, p.first, p.last, guids)
}

/// Whether `a` ends right where `b` starts.
fn touches(a: &Part, b: &Part) -> bool {
    a.last.checked_add(1) == Some(b.first)
}

/// Why a wipe cannot lay the two partitions out again: their space together is too small.
pub(crate) fn too_small(together: u64, esp: u64, data: u64) -> String {
    format!(
        "The earlier install's two partitions take {} together. \"Wipe and install\" lays them out again with a {} boot partition and at \
         least {} for your data, so it needs {}. Nothing is changed. Make room next to them (shrink or remove the partition beside \
         them in another system), or choose \"Re-install, keep my data\", which keeps the partitions as they are.",
        human(together),
        human(esp),
        human(data),
        human(esp + data)
    )
}

/// The two new partitions of *Wipe and install* over the earlier install's `esp` and `data` (module docs).
///
/// # Errors
/// [`PlanError::Unavailable`] when they are next to each other and their space is too small ([`too_small`]).
pub(crate) fn wipe(
    esp: &Part,
    data: &Part,
    sector_size: u32,
    settings: &Settings,
    guids: &mut dyn GuidSource,
) -> Result<Laid, PlanError> {
    let esp_first = touches(esp, data);
    if !esp_first && !touches(data, esp) {
        return Ok(Laid {
            esp: in_place(esp, Role::Esp, guids),
            data: in_place(data, Role::Data, guids),
            relaid: false,
        });
    }
    let ss = u64::from(sector_size);
    let align = align_sectors(settings, sector_size);
    let esp_len = sectors_aligned(settings.esp_bytes, sector_size, align).max(align);
    let min_data = sectors_aligned(settings.min_data_bytes, sector_size, align);
    let (lo, hi) = (esp.first.min(data.first), esp.last.max(data.last));
    let together = hi - lo + 1;
    if together < esp_len + min_data {
        return Err(PlanError::Unavailable(too_small(
            together * ss,
            esp_len * ss,
            min_data * ss,
        )));
    }
    let (e, d) = if esp_first {
        // (The boot partition keeps its start, which the first install aligned; the boundary is a whole number of units after it.)
        ((lo, lo + esp_len - 1), (lo + esp_len, hi))
    } else {
        // (The data partition first: the boot partition is the last `esp_len` sectors, its start rounded down onto the alignment.)
        // (Never before `lo`: `together` holds the boot partition and the least data, so the start is well after it.)
        let start = ((hi + 1 - esp_len) / align * align).max(lo + 1);
        ((start, hi), (lo, start - 1))
    };
    Ok(Laid {
        esp: new_part(esp, Role::Esp, e.0, e.1, guids),
        data: new_part(data, Role::Data, d.0, d.1, guids),
        relaid: true,
    })
}

/// What two copies of this release need on the boot partition: the boot set twice, and the boot stage's copies, the state and the
/// FAT's tables (16 MiB, `drydock::room::budget`). [`Settings::min_esp_bytes`] is one copy of the boot set plus 4 MiB
/// (`plan_settings`), so this is slightly more than the exact need: a partition it calls big enough is.
pub fn two_slots_bytes(settings: &Settings) -> u64 {
    settings
        .min_esp_bytes
        .saturating_mul(2)
        .saturating_add(16 * 1024 * 1024)
}

/// The sentence a re-install's plan carries when the boot partition it keeps (`kept` bytes) cannot hold two copies of this release:
/// an update will not fit. `None` when it can.
pub fn two_slots_note(kept: u64, settings: &Settings) -> Option<String> {
    let need = two_slots_bytes(settings);
    (kept < need).then(|| {
        format!(
            "{RB_EFI_NAME} stays {}: that holds this release once, but an update needs room for two copies ({}), so updates will not \
             fit. \"Wipe and install\" lays the two partitions out again with a {} {RB_EFI_NAME} when they are next to each other \
             (it erases {RB_DATA_NAME}).",
            human(kept),
            human(need),
            human(settings.esp_bytes)
        )
    })
}
