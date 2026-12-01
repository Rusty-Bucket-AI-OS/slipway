// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The "beside" setups: Rusty Bucket goes into free space, and, only if a resize backend says it can
//! be done safely, into space made by shrinking another system's partition. The slider, its limits,
//! and the plan for a chosen size.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::disk::{Content, Disk, Part, Run, align_run};
use crate::error::PlanError;
use crate::ids::GuidSource;
use crate::offer::SetupKind;
use crate::offer::{Donor, Slider};
use crate::place::{align_sectors, create_and_install, place, sectors_aligned, step};
use crate::planner::Planner;
use crate::step::{Plan, StepKind};
use crate::units::human;

/// Where a shrink would put the space.
struct ShrinkPlan<'a> {
    part: &'a Part,
    donor: Donor,
    /// The free stretch directly after the partition, aligned (may be empty).
    adjacent: Option<Run>,
}

fn is_shrinkable(c: Content) -> bool {
    matches!(
        c,
        Content::WindowsNtfs | Content::LinuxExt4 | Content::LinuxBtrfs | Content::LinuxOther
    )
}

impl Planner<'_> {
    fn largest_free(&self, disk: &Disk) -> Option<Run> {
        let align = align_sectors(self.settings, disk.sector_size);
        disk.free_runs(align).into_iter().max_by_key(Run::sectors)
    }

    /// The partition that would give up the most space, if the backend allows any shrinking.
    fn best_donor<'d>(&self, disk: &'d Disk) -> Option<ShrinkPlan<'d>> {
        let ss = u64::from(disk.sector_size);
        let align = align_sectors(self.settings, disk.sector_size);
        let mut best: Option<(u64, ShrinkPlan<'d>)> = None;
        for p in disk
            .partitions()
            .iter()
            .filter(|p| is_shrinkable(p.content))
        {
            let (Some(used), Some(floor)) = (p.used_bytes, self.resize.shrink_floor(disk, p))
            else {
                continue;
            };
            if self.protection.is_protected(p) {
                continue;
            }
            let size = p.sectors() * ss;
            let keep = self.settings.keep_for(used).max(floor).min(size);
            let keep = keep.div_ceil(align * ss) * align * ss;
            let adjacent = disk
                .free_runs(align)
                .into_iter()
                .find(|r| r.first == p.last + 1);
            let adj_bytes = adjacent.map_or(0, |r| r.sectors() * ss);
            let gap = (size.saturating_sub(keep) + adj_bytes) / (align * ss) * (align * ss);
            if gap == 0 || best.as_ref().is_some_and(|(g, _)| *g >= gap) {
                continue;
            }
            let donor = Donor {
                guid: p.guid,
                name: p.name.clone(),
                content: p.content,
                current_bytes: size,
                used_bytes: used,
                keep_bytes: keep,
                adjacent_free_bytes: adj_bytes,
            };
            best = Some((
                gap,
                ShrinkPlan {
                    part: p,
                    donor,
                    adjacent,
                },
            ));
        }
        best.map(|(_, s)| s)
    }

    /// The slider for a disk, or why there is none.
    pub(crate) fn slider(&self, disk: &Disk) -> Result<Slider, String> {
        let ss = u64::from(disk.sector_size);
        let s = self.settings;
        let align = align_sectors(s, disk.sector_size);
        let step = align * ss;
        let least = sectors_aligned(s.esp_bytes, disk.sector_size, align).max(align) * ss
            + sectors_aligned(s.min_data_bytes, disk.sector_size, align) * ss;
        let free = self.largest_free(disk).map_or(0, |r| r.sectors() * ss);
        let donor = self.best_donor(disk);
        let shrink_max = donor.as_ref().map_or(0, |d| {
            (d.donor.current_bytes - d.donor.keep_bytes + d.donor.adjacent_free_bytes) / step * step
        });
        let max = free.max(shrink_max);
        if max < least {
            return Err(no_room_message(disk, free, least, donor.is_some()));
        }
        let default = if free >= least {
            free
        } else {
            (max / 2).max(least) / step * step
        };
        Ok(Slider {
            min_rb_bytes: least,
            max_rb_bytes: max,
            default_rb_bytes: default.clamp(least, max),
            step_bytes: step,
            free_bytes: free,
            donor: donor.map(|d| d.donor).filter(|_| shrink_max > free),
        })
    }

    /// The plan for a "beside" setup with `rb_bytes` for Rusty Bucket.
    pub(crate) fn beside_plan(
        &self,
        disk: &Disk,
        kind: SetupKind,
        rb_bytes: Option<u64>,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        let slider = self.slider(disk).map_err(PlanError::Unavailable)?;
        let want = rb_bytes.unwrap_or(slider.default_rb_bytes);
        if want < slider.min_rb_bytes || want > slider.max_rb_bytes {
            return Err(PlanError::SizeOutOfRange {
                min: slider.min_rb_bytes,
                max: slider.max_rb_bytes,
            });
        }
        let ss = disk.sector_size;
        let align = align_sectors(self.settings, ss);
        let rb_sectors = sectors_aligned(want, ss, align);
        let mut steps = Vec::new();
        let run = if want <= slider.free_bytes {
            self.largest_free(disk).ok_or(PlanError::NoRoom)?
        } else {
            let shrink = self.best_donor(disk).ok_or(PlanError::NoRoom)?;
            let cleared = self.protection.clear(shrink.part)?;
            let adj = shrink.adjacent.map_or(0, |r| r.sectors());
            let take = rb_sectors.saturating_sub(adj).div_ceil(align) * align;
            let new_last = shrink.part.last - take;
            steps.push(step(
                StepKind::Shrink {
                    target: cleared,
                    new_last,
                },
                format!(
                    "Make {} smaller: {} to {}. Its files are kept; this cannot be undone.",
                    shrink.part.name,
                    human(shrink.donor.current_bytes),
                    human((new_last - shrink.part.first + 1) * u64::from(ss)),
                ),
                false,
            ));
            let end = shrink.adjacent.map_or(shrink.part.last, |r| r.last);
            align_run(
                Run {
                    first: new_last + 1,
                    last: end,
                },
                align,
            )
            .ok_or(PlanError::NoRoom)?
        };
        let (esp, data) = place(run, Some(rb_sectors), ss, self.settings, guids)?;
        steps.extend(create_and_install(&esp, &data, ss));
        Ok(self.finish(disk, kind, rb_sectors * u64::from(ss), steps, None))
    }
}

fn no_room_message(disk: &Disk, free: u64, least: u64, has_donor: bool) -> String {
    let others = if disk.has_windows() && disk.has_linux() {
        "Windows and Linux"
    } else if disk.has_windows() {
        "Windows"
    } else if disk.has_linux() {
        "Linux"
    } else {
        "what is on it"
    };
    let tail = if has_donor {
        "Even after making room, there would not be enough."
    } else {
        "Rusty Bucket cannot make room by shrinking yet. Free some space with the system's own tools, or choose another setup."
    };
    format!(
        "There is not enough free space beside {others}: {} free, and Rusty Bucket needs {}. {tail}",
        human(free),
        human(least)
    )
}
