// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A plan is data: ordered steps in plain English, each marked reversible or not, plus how the
//! person must confirm it. Lighthouse shows [`Step::text`] as it is.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::Run;
use crate::error::PlanError;
use crate::offer::SetupKind;
use crate::protect::{Cleared, Protection};

/// What a new partition is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Rusty Bucket's own EFI partition.
    Esp,
    /// Rusty Bucket's data (BucketFS).
    Data,
}

/// A partition the plan puts in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPart {
    /// What it is for.
    pub role: Role,
    /// First sector.
    pub first: u64,
    /// Last sector.
    pub last: u64,
    /// Its new unique GUID.
    pub guid: Guid,
    /// Its type GUID.
    pub type_guid: Guid,
    /// Its name in the table.
    pub name: String,
}

impl NewPart {
    /// The range.
    pub fn run(&self) -> Run {
        Run {
            first: self.first,
            last: self.last,
        }
    }

    /// How many sectors.
    pub fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }
}

/// What one step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepKind {
    /// Drop every partition of the disk and start a new table.
    EraseTable(Vec<Cleared>),
    /// Remove a partition from the table.
    Delete(Cleared),
    /// Make a partition end sooner; its file system is shrunk first by a resize backend.
    Shrink {
        /// The partition.
        target: Cleared,
        /// Its new last sector.
        new_last: u64,
    },
    /// Add a partition in free space.
    Create(NewPart),
    /// Give an existing partition's space to Rusty Bucket (same place, new identity).
    Reuse {
        /// The partition being replaced.
        target: Cleared,
        /// What takes its place.
        part: NewPart,
    },
    /// Put a file system on a new partition (carried out by the installer, not the table writer).
    Format(Role),
    /// Copy Rusty Bucket onto its partitions.
    CopySystem,
    /// Tell the computer's firmware how to start Rusty Bucket.
    BootEntry,
}

/// One line of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What it does.
    pub kind: StepKind,
    /// The sentence a person reads.
    pub text: String,
    /// Whether it can be undone afterwards.
    pub reversible: bool,
}

/// How the person confirms a plan. Either way it is one click on the last confirmation (decision 441, item 26: no typed phrase).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Nothing is lost: one click.
    Click,
    /// Something cannot be undone (`erases`: data is erased; else a change that cannot be taken back): a clear warning in the warning
    /// color on the plan and in the last confirmation, then the click.
    Warning {
        /// Whether a step erases data (a table, a partition, a partition used again).
        erases: bool,
    },
}

impl Confirm {
    /// The warning the person reads before the click, if the plan cannot be undone.
    pub fn warning(self, disk_id: &str) -> Option<String> {
        match self {
            Self::Click => None,
            Self::Warning { erases: true } => Some(format!(
                "This erases what is on {disk_id}: the steps marked \"cannot be undone\" destroy what they name, and it cannot be brought back."
            )),
            Self::Warning { erases: false } => Some(format!(
                "This changes {disk_id} in a way that cannot be taken back: read the steps marked \"cannot be undone\"."
            )),
        }
    }
}

/// An install plan for one disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Which setup it came from.
    pub setup: SetupKind,
    /// The disk's id.
    pub disk_id: String,
    /// The disk's model, for the screen.
    pub disk_model: String,
    /// The disk's GUID, if it had a table (a plan is stale if the table's GUID differs).
    pub disk_guid: Option<Guid>,
    /// The GUID the table is written with: the disk's own, or a new one for a disk with no table.
    pub table_guid: Guid,
    /// Bytes Rusty Bucket gets in all (EFI and data).
    pub rb_bytes: u64,
    /// The steps, in order.
    pub steps: Vec<Step>,
    /// How to confirm.
    pub confirm: Confirm,
}

impl Plan {
    /// Builds a plan; the confirmation follows from the steps: any step that cannot be undone
    /// brings the warning.
    pub(crate) fn build(
        setup: SetupKind,
        disk_id: &str,
        disk_model: &str,
        disk_guid: Option<Guid>,
        fresh_guid: Option<Guid>,
        rb_bytes: u64,
        steps: Vec<Step>,
    ) -> Self {
        let irreversible = steps.iter().any(|s| !s.reversible);
        let erases = steps.iter().any(|s| {
            matches!(
                s.kind,
                StepKind::EraseTable(_) | StepKind::Delete(_) | StepKind::Reuse { .. }
            )
        });
        let confirm = if irreversible {
            Confirm::Warning { erases }
        } else {
            Confirm::Click
        };
        Self {
            setup,
            disk_id: disk_id.into(),
            disk_model: disk_model.into(),
            disk_guid,
            table_guid: disk_guid.or(fresh_guid).unwrap_or([0; 16]),
            rb_bytes,
            steps,
            confirm,
        }
    }

    /// Whether this plan leaves the data partition of an earlier install alone (*Re-install, keep my data*): no password, no settings, no
    /// vault and no first-boot file are written, because the ones in `/data` stay.
    pub fn keeps_data(&self) -> bool {
        self.setup == SetupKind::ReinstallKeep
    }

    /// Every partition the plan changes (erased, resized or reused).
    pub fn changed(&self) -> Vec<&Cleared> {
        let mut out = Vec::new();
        for s in &self.steps {
            match &s.kind {
                StepKind::EraseTable(all) => out.extend(all.iter()),
                StepKind::Delete(c) => out.push(c),
                StepKind::Shrink { target, .. } | StepKind::Reuse { target, .. } => {
                    out.push(target);
                }
                _ => {}
            }
        }
        out
    }

    /// Every partition the plan adds.
    pub fn created(&self) -> Vec<&NewPart> {
        self.steps
            .iter()
            .filter_map(|s| match &s.kind {
                StepKind::Create(p) | StepKind::Reuse { part: p, .. } => Some(p),
                _ => None,
            })
            .collect()
    }

    /// Whether any step cannot be undone.
    pub fn has_irreversible(&self) -> bool {
        self.steps.iter().any(|s| !s.reversible)
    }

    /// The last check before anything runs: no step touches a protected partition, and the new
    /// partitions do not overlap each other.
    ///
    /// # Errors
    /// [`PlanError::TouchesProtected`] or [`PlanError::NoRoom`].
    pub fn check(&self, protection: &Protection) -> Result<(), PlanError> {
        if let Some(c) = self
            .changed()
            .into_iter()
            .find(|c| protection.contains(&c.guid))
        {
            return Err(PlanError::TouchesProtected(c.guid));
        }
        let made = self.created();
        for (i, a) in made.iter().enumerate() {
            let bad_range = a.first > a.last;
            if bad_range
                || made[i + 1..]
                    .iter()
                    .any(|b| a.first <= b.last && b.first <= a.last)
            {
                return Err(PlanError::NoRoom);
            }
        }
        if matches!(
            self.setup,
            SetupKind::ReinstallKeep | SetupKind::ReinstallWipe
        ) && !self.stays_inside_the_old_partitions()
        {
            return Err(PlanError::Unavailable(String::from(OUTSIDE_THE_OLD)));
        }
        Ok(())
    }

    /// Whether every partition a re-install makes lies inside the space the earlier install's partitions had (the runs of the
    /// partitions it reuses, two next to each other counting as one run: task t2-boot-1gib), and it makes nothing else. Then the apply
    /// step's writes, which go only to the new partitions and the table, stay inside that space too.
    fn stays_inside_the_old_partitions(&self) -> bool {
        let mut runs: Vec<(u64, u64)> = self.changed().iter().map(|c| (c.first, c.last)).collect();
        runs.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (first, last) in runs {
            match merged.last_mut() {
                Some(prev) if prev.1.checked_add(1) == Some(first) => prev.1 = last,
                _ => merged.push((first, last)),
            }
        }
        let creates = self
            .steps
            .iter()
            .any(|s| matches!(s.kind, StepKind::Create(_)));
        !creates
            && self.created().iter().all(|p| {
                merged
                    .iter()
                    .any(|&(first, last)| first <= p.first && p.last <= last)
            })
    }
}

/// Why a re-install's plan is refused when a partition it makes reaches outside the earlier install's two partitions.
pub const OUTSIDE_THE_OLD: &str = "This re-install's plan would put a partition outside the space of the earlier install's two partitions.      Nothing is changed.";
