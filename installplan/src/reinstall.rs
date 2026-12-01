// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Installing again over an earlier Rusty Bucket install** (decision 416; before 1.0 an update *is* a re-install, ADR-0058).
//!
//! - *Re-install, keep my data*: the boot partition (`RB-EFI`) is made again in the place it was, with a new identity, formatted and filled with
//!   the new system; the data partition (`RB-DATA`) is **not in the plan at all**: not written, not formatted, hashed before and after like
//!   every partition the plan leaves alone. The vault, the master password, the machine's id and the person's files survive because
//!   nothing touched them. Nothing is asked: no password, no settings (they are already in `/data`).
//! - *Wipe and install*: everything in `RB-DATA` is gone. Two partitions next to each other are laid out again in their combined space with
//!   the current boot partition size, in the same two table slots; two apart are made again where they were ([`crate::relayout`], task
//!   t2-boot-1gib). That cannot be undone, so the plan carries the warning like any other that erases (decision 441: a warning and a
//!   click, no typed words).
//! - A boot partition either re-install keeps that cannot hold two copies of this release is said in the plan, before the person commits
//!   ([`two_slots_note`]): updates would not fit.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::disk::{Content, Disk, Part, type_guid_of};
use crate::error::PlanError;
use crate::ids::{GuidSource, RB_DATA_NAME, RB_EFI_NAME};
use crate::offer::SetupKind;
use crate::place::step;
use crate::planner::Planner;
use crate::step::{Plan, Role, Step, StepKind};
use crate::units::human;

pub use crate::relayout::{two_slots_bytes, two_slots_note};

const NOTHING_TO_REINSTALL: &str = "There is no earlier Rusty Bucket install on this disk (a boot partition named RB-EFI and a data partition named RB-DATA).";

/// Why a re-install is not offered on a disk that holds two earlier installs (or two of either partition): which pair belongs together
/// cannot be told, so nothing is guessed.
pub const MORE_THAN_ONE: &str = "This disk holds more than one Rusty Bucket boot partition (RB-EFI) or data partition (RB-DATA), so which earlier install to put again cannot be told. Nothing is changed: remove the one you do not want first, or choose another setup.";

/// The partitions an earlier install left, as the installer recognizes them: boot partitions **named** `RB-EFI` in the table with the
/// EFI system partition's type and an EFI file system, and data partitions **named** `RB-DATA` with Rusty Bucket's own data type (a
/// finished install's or not). Nothing else on the disk is ever one of them.
fn candidates(disk: &Disk) -> (Vec<&Part>, Vec<&Part>) {
    let parts = disk.partitions();
    let esps = parts
        .iter()
        .filter(|p| {
            p.name == RB_EFI_NAME
                && p.type_guid == type_guid_of(true)
                && matches!(p.content, Content::Efi(_))
        })
        .collect();
    let datas = parts
        .iter()
        .filter(|p| p.name == RB_DATA_NAME && p.content.is_rusty_bucket_data())
        .collect();
    (esps, datas)
}

/// The earlier install's two partitions: exactly one of each.
///
/// # Errors
/// There is none ([`NOTHING_TO_REINSTALL`]), or more than one of either ([`MORE_THAN_ONE`]).
pub(crate) fn earlier(disk: &Disk) -> Result<(&Part, &Part), PlanError> {
    match candidates(disk) {
        (e, d) if e.is_empty() || d.is_empty() => {
            Err(PlanError::Unavailable(String::from(NOTHING_TO_REINSTALL)))
        }
        (e, d) if e.len() > 1 || d.len() > 1 => {
            Err(PlanError::Unavailable(String::from(MORE_THAN_ONE)))
        }
        (e, d) => Ok((e[0], d[0])),
    }
}

/// What the re-install's first step says (AUD-2026-11-15-155): the old system is erased by its first write, so until the new one is
/// copied the computer starts Rusty Bucket only from the stick.
pub const OLD_SYSTEM_GOES: &str = "This erases the Rusty Bucket on the disk at once: until the new one is copied, start Rusty Bucket from the stick.";

/// Why "Re-install, keep my data" is not offered over an install that did not finish (AUD-2026-11-15-147).
pub const UNFINISHED: &str = "The earlier install on this disk did not finish: its data partition holds no vault and no first-start file, so there is nothing to keep. Choose \"Wipe and install\".";

/// Whether the disk holds an earlier install (one or more: a disk with two is offered the re-installs, which then say why they cannot
/// be done, [`MORE_THAN_ONE`]).
pub fn has_earlier(disk: &Disk) -> bool {
    let (esps, datas) = candidates(disk);
    !esps.is_empty() && !datas.is_empty()
}

impl Planner<'_> {
    /// The plan for putting Rusty Bucket again over the earlier install on `disk`: keeping `/data` (`keep`) or wiping it.
    pub(crate) fn reinstall_plan(
        &self,
        disk: &Disk,
        keep: bool,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        let (esp, data) = earlier(disk)?;
        // (Keeping a data partition no finished install left would start a system with no `/data`, password or settings.)
        if keep && data.content == Content::RustyBucketUnfinished {
            return Err(PlanError::Unavailable(String::from(UNFINISHED)));
        }
        let ss = u64::from(disk.sector_size);
        let laid = if keep {
            None
        } else {
            Some(crate::relayout::wipe(
                esp,
                data,
                disk.sector_size,
                self.settings,
                guids,
            )?)
        };
        // (Kept where it was, it may be too small for an update's second slot: said before the person commits.)
        let kept_note = match &laid {
            Some(l) if l.relaid => None,
            _ => two_slots_note(esp.sectors() * ss, self.settings),
        };
        let note = kept_note.map(|n| format!(" {n}")).unwrap_or_default();
        let mut steps: Vec<Step> = Vec::new();
        let new_esp = match &laid {
            Some(l) => l.esp.clone(),
            None => crate::relayout::in_place(esp, Role::Esp, guids),
        };
        let esp_words = match &laid {
            Some(l) if l.relaid => format!(
                "Make {RB_EFI_NAME} again as {} (it was {}), in the space of the earlier install's two partitions, for the new system. {OLD_SYSTEM_GOES}",
                human(new_esp.sectors() * ss),
                human(esp.sectors() * ss)
            ),
            _ => format!(
                "Make {RB_EFI_NAME} ({}) again, in the same place, for the new system. {OLD_SYSTEM_GOES}{note}",
                human(esp.sectors() * ss)
            ),
        };
        steps.push(step(
            StepKind::Reuse {
                target: self.protection.clear_picked(esp)?,
                part: new_esp,
            },
            // (The old system is gone at this step's first write, so it cannot be undone: AUD-2026-11-15-155.)
            esp_words,
            false,
        ));
        let mut rb = esp.sectors() * ss;
        if let Some(laid) = laid {
            let data_words = if laid.relaid {
                format!(
                    "Erase {RB_DATA_NAME} ({}) and make it again, empty, as {}. Everything in it is lost. This cannot be undone.",
                    human(data.sectors() * ss),
                    human(laid.data.sectors() * ss)
                )
            } else {
                format!(
                    "Erase {RB_DATA_NAME} ({}) and make it again, empty. Everything in it is lost. This cannot be undone.",
                    human(data.sectors() * ss)
                )
            };
            steps.push(step(
                StepKind::Reuse {
                    target: self.protection.clear_picked(data)?,
                    part: laid.data,
                },
                data_words,
                false,
            ));
            rb += data.sectors() * ss;
            steps.push(step(
                StepKind::Format(Role::Esp),
                format!("Prepare {RB_EFI_NAME} so the computer can start from it."),
                true,
            ));
            steps.push(step(
                StepKind::Format(Role::Data),
                format!("Prepare {RB_DATA_NAME} to hold Rusty Bucket."),
                true,
            ));
            steps.push(step(
                StepKind::CopySystem,
                "Copy Rusty Bucket onto its partitions.".into(),
                true,
            ));
        } else {
            steps.push(step(
                StepKind::Format(Role::Esp),
                format!("Prepare {RB_EFI_NAME} so the computer can start from it."),
                true,
            ));
            steps.push(step(
                StepKind::CopySystem,
                format!("Copy the new Rusty Bucket onto {RB_EFI_NAME}. Your files and settings in {RB_DATA_NAME} are not touched."),
                true,
            ));
        }
        steps.push(step(
            StepKind::BootEntry,
            "Check that the computer can start from Rusty Bucket's boot partition.".into(),
            true,
        ));
        let kind = if keep {
            SetupKind::ReinstallKeep
        } else {
            SetupKind::ReinstallWipe
        };
        let plan = self.finish(disk, kind, rb, steps, None);
        plan.check(self.protection)?;
        Ok(plan)
    }
}
