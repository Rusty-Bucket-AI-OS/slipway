// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Putting Rusty Bucket's two partitions (EFI, then data) into a stretch of free sectors, and the
//! plain-English steps that go with them.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::disk::{Run, type_guid_of};
use crate::error::PlanError;
use crate::ids::{GuidSource, RB_DATA_NAME, RB_EFI_NAME};
use crate::settings::Settings;
use crate::step::{NewPart, Role, Step, StepKind};
use crate::units::human;

/// Sectors in `bytes`, rounded down to a multiple of `align`.
pub fn sectors_aligned(bytes: u64, sector_size: u32, align: u64) -> u64 {
    let s = bytes / u64::from(sector_size);
    s / align.max(1) * align.max(1)
}

/// Sectors per alignment unit.
pub fn align_sectors(settings: &Settings, sector_size: u32) -> u64 {
    (settings.align_bytes / u64::from(sector_size)).max(1)
}

/// The EFI partition and the data partition inside `run` (which starts and ends on the alignment).
/// `rb_sectors` is the total for both (`None` is the whole run).
///
/// # Errors
/// [`PlanError::NoRoom`] if the run cannot hold the EFI partition and the least data allowed.
pub fn place(
    run: Run,
    rb_sectors: Option<u64>,
    sector_size: u32,
    settings: &Settings,
    guids: &mut dyn GuidSource,
) -> Result<(NewPart, NewPart), PlanError> {
    let align = align_sectors(settings, sector_size);
    let esp_len = sectors_aligned(settings.esp_bytes, sector_size, align).max(align);
    let min_data = sectors_aligned(settings.min_data_bytes, sector_size, align);
    let total = rb_sectors
        .unwrap_or_else(|| run.sectors())
        .min(run.sectors());
    let total = total / align * align;
    if total < esp_len + min_data {
        return Err(PlanError::NoRoom);
    }
    let esp = NewPart {
        role: Role::Esp,
        first: run.first,
        last: run.first + esp_len - 1,
        guid: guids.next_guid(),
        type_guid: type_guid_of(true),
        name: RB_EFI_NAME.into(),
    };
    let data = NewPart {
        role: Role::Data,
        first: esp.last + 1,
        last: run.first + total - 1,
        guid: guids.next_guid(),
        type_guid: type_guid_of(false),
        name: RB_DATA_NAME.into(),
    };
    Ok((esp, data))
}

/// The step that adds one new partition.
pub fn create_step(p: &NewPart, sector_size: u32) -> Step {
    let size = human(p.sectors() * u64::from(sector_size));
    let text = match p.role {
        Role::Esp => format!("Add a {size} boot partition named {RB_EFI_NAME}."),
        Role::Data => {
            format!("Add a {size} partition named {RB_DATA_NAME} for Rusty Bucket and your files.")
        }
    };
    step(StepKind::Create(p.clone()), text, true)
}

/// The steps after the partitions exist: file systems, the copy, and the start-up entry.
pub fn finishing_steps() -> Vec<Step> {
    vec![
        step(
            StepKind::Format(Role::Esp),
            format!("Prepare {RB_EFI_NAME} so the computer can start from it."),
            true,
        ),
        step(
            StepKind::Format(Role::Data),
            format!("Prepare {RB_DATA_NAME} to hold Rusty Bucket."),
            true,
        ),
        step(
            StepKind::CopySystem,
            "Copy Rusty Bucket onto its new partitions.".into(),
            true,
        ),
        step(
            StepKind::BootEntry,
            "Check that the computer can start from Rusty Bucket's boot partition.".into(),
            true,
        ),
    ]
}

/// The steps that create the two partitions and finish the install, in the order they run.
pub fn create_and_install(esp: &NewPart, data: &NewPart, sector_size: u32) -> Vec<Step> {
    let mut steps = vec![
        create_step(esp, sector_size),
        create_step(data, sector_size),
    ];
    steps.extend(finishing_steps());
    steps
}

/// A step.
pub fn step(kind: StepKind, text: String, reversible: bool) -> Step {
    Step {
        kind,
        text,
        reversible,
    }
}
