// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The two setups that erase things: the whole of a disk, and Windows alone.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::disk::{Content, Disk, EfiOwner, Layout, Part, align_run};
use crate::error::PlanError;
use crate::ids::GuidSource;
use crate::offer::SetupKind;
use crate::place::{align_sectors, create_and_install, place, step};
use crate::planner::Planner;
use crate::step::{Plan, StepKind};
use crate::units::human;

fn names(parts: &[&Part]) -> String {
    let list: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    list.join(", ")
}

impl Planner<'_> {
    /// Erase the whole disk. Refused if any partition on it is protected.
    pub(crate) fn whole_disk_plan(
        &self,
        disk: &Disk,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        if let Some(p) = self.protection.first_protected(disk.partitions()) {
            return Err(if self.protection.is_hard(p) {
                PlanError::DiskHasProtected {
                    index: p.index,
                    name: p.name.clone(),
                }
            } else {
                PlanError::NotPicked {
                    index: p.index,
                    name: p.name.clone(),
                    holds: p.content.label(),
                }
            });
        }
        let ss = disk.sector_size;
        let align = align_sectors(self.settings, ss);
        let usable = disk
            .usable()
            .and_then(|u| align_run(u, align))
            .ok_or_else(|| {
                PlanError::Unavailable("This disk is too small to install on.".into())
            })?;
        let cleared = disk
            .partitions()
            .iter()
            .map(|p| self.protection.clear(p))
            .collect::<Result<Vec<_>, _>>()?;
        let (esp, data) = place(usable, None, ss, self.settings, guids).map_err(|_| {
            PlanError::Unavailable(format!(
                "This disk is too small: Rusty Bucket needs at least {}.",
                human(self.settings.esp_bytes + self.settings.min_data_bytes)
            ))
        })?;
        let fresh = guids.next_guid();
        let size = human(disk.bytes());
        let (text, reversible) = match &disk.layout {
            Layout::Empty => (
                format!(
                    "Set up {} ({size}), which is empty, for Rusty Bucket.",
                    disk.model
                ),
                true,
            ),
            Layout::Unrecognized => (
                format!(
                    "Erase everything on {} ({size}). It has no partition table we can read, so we cannot tell what it holds. This cannot be undone.",
                    disk.model
                ),
                false,
            ),
            _ => {
                let all: Vec<&Part> = disk.partitions().iter().collect();
                (
                    format!(
                        "Erase everything on {} ({size}): {} partition(s), {}. This cannot be undone.",
                        disk.model,
                        all.len(),
                        names(&all)
                    ),
                    all.is_empty(),
                )
            }
        };
        let mut steps = alloc::vec![step(StepKind::EraseTable(cleared), text, reversible)];
        steps.extend(create_and_install(&esp, &data, ss));
        let rb = (esp.sectors() + data.sectors()) * u64::from(ss);
        Ok(self.finish(disk, SetupKind::WholeDisk, rb, steps, Some(fresh)))
    }

    /// The partitions that make up the disk's one Windows install: its system volume (the NTFS one
    /// right after the reserved partition), its recovery and reserved partitions, and the boot
    /// partition **if** it is known to be Windows'. `None` if there is no single clear Windows.
    pub(crate) fn windows_group<'d>(&self, disk: &'d Disk) -> Option<Vec<&'d Part>> {
        let mut sorted: Vec<&Part> = disk.partitions().iter().collect();
        sorted.sort_by_key(|p| p.first);
        let has_msr = sorted.iter().any(|p| p.content == Content::MsReserved);
        let mut system = Vec::new();
        for (i, p) in sorted.iter().enumerate() {
            let after_msr = i > 0 && sorted[i - 1].content == Content::MsReserved;
            if p.content == Content::WindowsNtfs && (after_msr || !has_msr) {
                system.push(*p);
            }
        }
        let [_one] = system.as_slice() else {
            return None;
        };
        let group: Vec<&Part> = sorted
            .into_iter()
            .filter(|p| {
                p.content.is_windows()
                    && (p.content != Content::WindowsNtfs || p.guid == system[0].guid)
                    || p.content == Content::Efi(EfiOwner::Windows)
            })
            .collect();
        Some(group)
    }

    /// Erase Windows and put Rusty Bucket in the largest stretch that frees up.
    pub(crate) fn replace_windows_plan(
        &self,
        disk: &Disk,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        let group = self.windows_group(disk).ok_or_else(|| {
            PlanError::Unavailable(
                "Windows could not be told apart from other data on this disk. Use Advanced to pick partitions yourself.".into(),
            )
        })?;
        let ss = disk.sector_size;
        let mut steps = Vec::new();
        for p in &group {
            let cleared = self.protection.clear(p)?;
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
        }
        let mut freed = disk.clone();
        if let Layout::Gpt { partitions, .. } = &mut freed.layout {
            partitions.retain(|p| !group.iter().any(|g| g.guid == p.guid));
        }
        let align = align_sectors(self.settings, ss);
        let run = freed
            .free_runs(align)
            .into_iter()
            .max_by_key(crate::disk::Run::sectors)
            .ok_or(PlanError::NoRoom)?;
        let (esp, data) = place(run, None, ss, self.settings, guids).map_err(|_| {
            PlanError::Unavailable(format!(
                "Windows does not take enough space to make room: Rusty Bucket needs at least {}.",
                human(self.settings.esp_bytes + self.settings.min_data_bytes)
            ))
        })?;
        steps.extend(create_and_install(&esp, &data, ss));
        let rb = (esp.sectors() + data.sectors()) * u64::from(ss);
        Ok(self.finish(disk, SetupKind::ReplaceWindows, rb, steps, None))
    }
}
