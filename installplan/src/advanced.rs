// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Advanced mode: a plan from the person's own partition choices. Only the partitions they pick are
//! touched, and a protected partition is refused even if it is picked.

use alloc::format;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Disk, Layout, Part, Run, type_guid_of};
use crate::error::PlanError;
use crate::ids::{GuidSource, RB_DATA_NAME, RB_EFI_NAME};
use crate::offer::SetupKind;
use crate::place::{align_sectors, create_step, finishing_steps, place, sectors_aligned, step};
use crate::planner::Planner;
use crate::protect::Cleared;
use crate::step::{NewPart, Plan, Role, StepKind};
use crate::units::human;

/// Where Rusty Bucket's EFI partition comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EspChoice {
    /// A new one in free space.
    New,
    /// An existing partition, erased and used (it must be big enough to start the computer).
    Reuse(Guid),
}

/// Where Rusty Bucket's data goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataChoice {
    /// A new partition in free space (after the erasures below).
    New {
        /// How much; `None` is all of the stretch.
        bytes: Option<u64>,
        /// A sector inside the stretch to use; `None` is the largest.
        at: Option<u64>,
    },
    /// An existing partition, erased and used.
    Reuse(Guid),
}

/// The person's choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedChoices {
    /// Partitions to erase, by unique GUID.
    pub erase: Vec<Guid>,
    /// The EFI partition.
    pub esp: EspChoice,
    /// The data partition.
    pub data: DataChoice,
}

struct Picks<'a> {
    disk: &'a Disk,
    seen: Vec<Guid>,
}

impl<'a> Picks<'a> {
    fn find(&mut self, guid: &Guid) -> Result<&'a Part, PlanError> {
        if self.seen.contains(guid) {
            return Err(PlanError::PickedTwice(*guid));
        }
        self.seen.push(*guid);
        self.disk
            .partitions()
            .iter()
            .find(|p| p.guid == *guid)
            .ok_or(PlanError::NoSuchPartition(*guid))
    }
}

impl Planner<'_> {
    /// A plan from the person's own choices on `disk_id`.
    ///
    /// # Errors
    /// An unknown, repeated or protected partition, a reused partition that is too small, or no
    /// free stretch big enough.
    pub fn advanced(
        &self,
        disk_id: &str,
        choices: &AdvancedChoices,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        let disk = self.machine.disk(disk_id).ok_or(PlanError::NoSuchDisk)?;
        if let Layout::Damaged(why) = &disk.layout {
            return Err(PlanError::DamagedTable(why.clone()));
        }
        if matches!(disk.layout, Layout::CutShort { .. }) {
            return Err(PlanError::DamagedTable(format!(
                "{} Repair it from the backup first.",
                crate::disk::CUT_SHORT
            )));
        }
        if !matches!(disk.layout, Layout::Gpt { .. }) {
            return Err(PlanError::Unavailable(
                "This disk has no partition table yet. Use the whole disk instead.".into(),
            ));
        }
        let ss = disk.sector_size;
        let mut picks = Picks {
            disk,
            seen: Vec::new(),
        };
        let mut steps = Vec::new();
        let mut gone: Vec<Guid> = Vec::new();
        for g in &choices.erase {
            let p = picks.find(g)?;
            let cleared = self.protection.clear_picked(p)?;
            steps.push(step(
                StepKind::Delete(cleared),
                format!(
                    "Erase partition {} \"{}\" ({}, {}). This cannot be undone.",
                    p.index,
                    p.name,
                    human(p.sectors() * u64::from(ss)),
                    p.content.label()
                ),
                false,
            ));
            gone.push(p.guid);
        }
        let mut reused: Vec<(Role, &Part, Cleared)> = Vec::new();
        if let EspChoice::Reuse(g) = &choices.esp {
            let p = picks.find(g)?;
            if p.sectors() * u64::from(ss) < self.settings.min_esp_bytes {
                return Err(PlanError::EspTooSmall);
            }
            reused.push((Role::Esp, p, self.protection.clear_picked(p)?));
        }
        if let DataChoice::Reuse(g) = &choices.data {
            let p = picks.find(g)?;
            if p.sectors() * u64::from(ss) < self.settings.min_data_bytes {
                return Err(PlanError::NoRoom);
            }
            reused.push((Role::Data, p, self.protection.clear_picked(p)?));
        }
        let mut made: Vec<NewPart> = Vec::new();
        for (role, p, cleared) in reused {
            let part = NewPart {
                role,
                first: p.first,
                last: p.last,
                guid: guids.next_guid(),
                type_guid: type_guid_of(role == Role::Esp),
                name: if role == Role::Esp {
                    RB_EFI_NAME
                } else {
                    RB_DATA_NAME
                }
                .into(),
            };
            steps.push(step(
                StepKind::Reuse {
                    target: cleared,
                    part: part.clone(),
                },
                format!(
                    "Erase partition {} \"{}\" ({}) and use it as {}. This cannot be undone.",
                    p.index,
                    p.name,
                    human(p.sectors() * u64::from(ss)),
                    part.name
                ),
                false,
            ));
            made.push(part);
        }
        made.extend(self.carve_new(disk, &gone, &made, choices, guids)?);
        made.sort_by_key(|p| p.role == Role::Data);
        let reused_parts: Vec<NewPart> = steps
            .iter()
            .filter_map(|s| match &s.kind {
                StepKind::Reuse { part, .. } => Some(part.clone()),
                _ => None,
            })
            .collect();
        for p in made.iter().filter(|p| !reused_parts.contains(p)) {
            steps.push(create_step(p, ss));
        }
        steps.extend(finishing_steps());
        let rb: u64 = made.iter().map(|p| p.sectors() * u64::from(ss)).sum();
        let plan = self.finish(disk, SetupKind::Advanced, rb, steps, None);
        plan.check(self.protection)?;
        Ok(plan)
    }

    /// The new partitions in free space, after `gone` is erased and `kept` is spoken for.
    fn carve_new(
        &self,
        disk: &Disk,
        gone: &[Guid],
        kept: &[NewPart],
        choices: &AdvancedChoices,
        guids: &mut dyn GuidSource,
    ) -> Result<Vec<NewPart>, PlanError> {
        let want_esp = choices.esp == EspChoice::New;
        let want_data = matches!(choices.data, DataChoice::New { .. });
        if !want_esp && !want_data {
            return Ok(Vec::new());
        }
        let ss = disk.sector_size;
        let align = align_sectors(self.settings, ss);
        let mut after = disk.clone();
        if let Layout::Gpt { partitions, .. } = &mut after.layout {
            partitions.retain(|p| !gone.contains(&p.guid));
        }
        let runs: Vec<Run> = after
            .free_runs(align)
            .into_iter()
            .filter(|r| !kept.iter().any(|k| k.first <= r.last && r.first <= k.last))
            .collect();
        let (bytes, at) = match &choices.data {
            DataChoice::New { bytes, at } => (*bytes, *at),
            DataChoice::Reuse(_) => (None, None),
        };
        let run = match at {
            Some(sector) => runs.iter().find(|r| r.first <= sector && sector <= r.last),
            None => runs.iter().max_by_key(|r| r.sectors()),
        }
        .copied()
        .ok_or(PlanError::NoRoom)?;
        if want_esp && want_data {
            let total = bytes.map(|b| {
                sectors_aligned(b, ss, align) + sectors_aligned(self.settings.esp_bytes, ss, align)
            });
            let (esp, data) = place(run, total, ss, self.settings, guids)?;
            return Ok(Vec::from([esp, data]));
        }
        // One of the two: carve it from the start of the stretch.
        let (role, len) = if want_esp {
            (
                Role::Esp,
                sectors_aligned(self.settings.esp_bytes, ss, align).max(align),
            )
        } else {
            let all = run.sectors() / align * align;
            (
                Role::Data,
                bytes
                    .map_or(all, |b| sectors_aligned(b, ss, align))
                    .min(all),
            )
        };
        let least = if role == Role::Esp {
            len
        } else {
            sectors_aligned(self.settings.min_data_bytes, ss, align)
        };
        if len < least || len == 0 || run.sectors() < len {
            return Err(PlanError::NoRoom);
        }
        Ok(Vec::from([NewPart {
            role,
            first: run.first,
            last: run.first + len - 1,
            guid: guids.next_guid(),
            type_guid: type_guid_of(role == Role::Esp),
            name: if role == Role::Esp {
                RB_EFI_NAME
            } else {
                RB_DATA_NAME
            }
            .into(),
        }]))
    }
}
