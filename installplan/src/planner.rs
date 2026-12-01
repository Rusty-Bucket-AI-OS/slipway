// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The planner: from the machine's disks to the one-click offers, and from an offer (and a slider
//! position) to a plan. Offers are made by trying the plan, so what is offered always matches what
//! can be planned, and a refusal always has its reason.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Disk, Layout};
use crate::error::PlanError;
use crate::ids::{Counter, GuidSource};
use crate::offer::{Availability, Machine, Offer, SetupKind};
use crate::protect::Protection;
use crate::resize::ResizeBackend;
use crate::settings::Settings;
use crate::step::{Plan, Step};
use crate::units::human;

/// Plans installs for a machine.
pub struct Planner<'a> {
    /// The disks.
    pub machine: &'a Machine,
    /// Sizes and margins.
    pub settings: &'a Settings,
    /// The partitions that are never touched.
    pub protection: &'a Protection,
    /// Whatever can shrink another system's partition (today: nothing).
    pub resize: &'a dyn ResizeBackend,
}

impl<'a> Planner<'a> {
    /// A planner.
    pub fn new(
        machine: &'a Machine,
        settings: &'a Settings,
        protection: &'a Protection,
        resize: &'a dyn ResizeBackend,
    ) -> Self {
        Self {
            machine,
            settings,
            protection,
            resize,
        }
    }

    /// Every one-click setup for every disk, available or not (an unavailable one says why).
    pub fn offers(&self) -> Vec<Offer> {
        self.machine
            .disks
            .iter()
            .flat_map(|d| self.disk_offers(d))
            .collect()
    }

    fn disk_offers(&self, disk: &Disk) -> Vec<Offer> {
        let mut kinds = Vec::new();
        if crate::reinstall::has_earlier(disk) {
            kinds.push(SetupKind::ReinstallKeep);
            kinds.push(SetupKind::ReinstallWipe);
        }
        let has = (disk.has_windows(), disk.has_linux());
        match has {
            (true, true) => kinds.push(SetupKind::BesideBoth),
            (true, false) => kinds.push(SetupKind::BesideWindows),
            (false, true) => kinds.push(SetupKind::BesideLinux),
            (false, false) if !disk.partitions().is_empty() => kinds.push(SetupKind::BesideOther),
            _ => {}
        }
        if disk.has_windows() {
            kinds.push(SetupKind::ReplaceWindows);
        }
        kinds.push(SetupKind::WholeDisk);
        kinds.into_iter().map(|k| self.offer(disk, k)).collect()
    }

    fn offer(&self, disk: &Disk, kind: SetupKind) -> Offer {
        let trial = self.plan_for_disk(disk, kind, None, &mut Counter::default());
        let availability = match &trial {
            Ok(_) => Availability::Ready,
            Err(e @ (PlanError::Protected { .. } | PlanError::DiskHasProtected { .. })) => {
                Availability::Refused(e.to_string())
            }
            Err(e) => Availability::Unavailable(e.to_string()),
        };
        let (title, summary) = self.words(disk, kind);
        let slider = matches!(
            kind,
            SetupKind::BesideWindows
                | SetupKind::BesideLinux
                | SetupKind::BesideBoth
                | SetupKind::BesideOther
        )
        .then(|| self.slider(disk).ok())
        .flatten();
        let erases = match kind {
            SetupKind::WholeDisk => disk.partitions().iter().map(|p| p.name.clone()).collect(),
            SetupKind::ReinstallWipe => ["RB-EFI", "RB-DATA"].map(String::from).to_vec(),
            SetupKind::ReplaceWindows => self
                .windows_group(disk)
                .map(|g| g.iter().map(|p| p.name.clone()).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        Offer {
            kind,
            disk: disk.id.clone(),
            title,
            summary,
            availability,
            slider,
            erases,
        }
    }

    fn words(&self, disk: &Disk, kind: SetupKind) -> (String, String) {
        let disk_name = format!("{} ({})", disk.model, human(disk.bytes()));
        match kind {
            SetupKind::BesideWindows => (
                "Install beside Windows".into(),
                format!(
                    "Keep Windows exactly as it is and add Rusty Bucket next to it on {disk_name}."
                ),
            ),
            SetupKind::BesideLinux => (
                "Install beside Linux".into(),
                format!(
                    "Keep Linux exactly as it is and add Rusty Bucket next to it on {disk_name}."
                ),
            ),
            SetupKind::BesideBoth => (
                "Install beside Windows and Linux".into(),
                format!(
                    "Keep both systems as they are and add Rusty Bucket next to them on {disk_name}."
                ),
            ),
            SetupKind::BesideOther => (
                "Install beside what is on the disk".into(),
                format!("Keep everything now on {disk_name} and add Rusty Bucket in free space."),
            ),
            SetupKind::ReplaceWindows => (
                "Replace Windows".into(),
                format!(
                    "Erase Windows and use its space for Rusty Bucket on {disk_name}. Your other systems stay."
                ),
            ),
            SetupKind::WholeDisk => (
                "Use the whole disk".into(),
                format!("Erase everything on {disk_name} and give all of it to Rusty Bucket."),
            ),
            SetupKind::Advanced => ("Choose partitions myself".into(), String::new()),
            SetupKind::ReinstallKeep => (
                "Re-install, keep my data".into(),
                format!(
                    "Put the new Rusty Bucket on its boot partition on {disk_name} and leave everything in its data partition exactly as it is: your files, settings and password stay."
                ),
            ),
            SetupKind::ReinstallWipe => (
                "Wipe and install".into(),
                format!(
                    "Erase the earlier Rusty Bucket on {disk_name}, data included, and install again from nothing."
                ),
            ),
        }
    }

    /// The plan for `offer`. `rb_bytes` is the slider's position for the "beside" setups (`None`
    /// is the slider's default); the other setups ignore it.
    ///
    /// # Errors
    /// Why the setup cannot be planned (a protected partition, no room, a size off the slider).
    pub fn plan(
        &self,
        offer: &Offer,
        rb_bytes: Option<u64>,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        let disk = self
            .machine
            .disk(&offer.disk)
            .ok_or(PlanError::NoSuchDisk)?;
        self.plan_for_disk(disk, offer.kind, rb_bytes, guids)
    }

    fn plan_for_disk(
        &self,
        disk: &Disk,
        kind: SetupKind,
        rb_bytes: Option<u64>,
        guids: &mut dyn GuidSource,
    ) -> Result<Plan, PlanError> {
        if let Layout::Damaged(why) = &disk.layout {
            return Err(PlanError::DamagedTable(why.clone()));
        }
        if matches!(disk.layout, Layout::CutShort { .. }) {
            return Err(PlanError::DamagedTable(format!(
                "{} Repair it from the backup first.",
                crate::disk::CUT_SHORT
            )));
        }
        let plan = match kind {
            SetupKind::WholeDisk => self.whole_disk_plan(disk, guids)?,
            SetupKind::ReplaceWindows => self.replace_windows_plan(disk, guids)?,
            SetupKind::ReinstallKeep => self.reinstall_plan(disk, true, guids)?,
            SetupKind::ReinstallWipe => self.reinstall_plan(disk, false, guids)?,
            SetupKind::Advanced => {
                return Err(PlanError::Unavailable(
                    "Advanced plans come from choices".into(),
                ));
            }
            beside => self.beside_plan(disk, beside, rb_bytes, guids)?,
        };
        plan.check(self.protection)?;
        Ok(plan)
    }

    pub(crate) fn finish(
        &self,
        disk: &Disk,
        kind: SetupKind,
        rb_bytes: u64,
        steps: Vec<Step>,
        fresh_guid: Option<Guid>,
    ) -> Plan {
        let guid = match &disk.layout {
            Layout::Gpt { disk_guid, .. } => Some(*disk_guid),
            _ => None,
        };
        Plan::build(
            kind,
            &disk.id,
            &disk.model,
            guid,
            fresh_guid,
            rb_bytes,
            steps,
        )
    }
}
