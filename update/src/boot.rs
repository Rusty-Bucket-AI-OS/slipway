// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The boot stage's side: which slot to boot, and what the running system reports.

use crate::device::SlotDevice;
use crate::slot::{Phase, Slot, SlotStatus};
use crate::state::StateStore;
use crate::trust::Trust;
use crate::updater::{SlotError, Updater};

/// What the boot stage found and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// An install was cut off (a power cut, a crash): its slot was discarded.
    InstallDiscarded,
    /// The new build used up its trial boots without reporting a pass: it was marked bad.
    TrialExhausted,
}

/// What to boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boot {
    /// The slot to boot.
    pub slot: Slot,
    /// Whether this is a trial of a new image (the system must run its self-tests and report).
    pub trial: bool,
    /// What had to be put right first, if anything.
    pub recovered: Option<Recovery>,
}

/// What a self-test report came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The new image passed: it is now the active slot, and the old one is kept as the fallback.
    Committed,
    /// The new image failed: it was marked bad. Reboot to return to the previous slot.
    RolledBack,
}

impl<S: StateStore, D: SlotDevice> Updater<S, D> {
    /// The boot stage calls this at every boot, after `open`. It puts right what a cut-off update left
    /// behind and says which slot to boot. For a trial it **saves the incremented boot counter
    /// before returning**, so the count is exact even if the trial crashes at once.
    pub fn on_boot(&mut self) -> Result<Boot, SlotError> {
        self.ready()?;
        let active = self.state.active;
        let target = self.state.target;
        match self.state.phase {
            Phase::Idle | Phase::Staged => Ok(Boot {
                slot: active,
                trial: false,
                recovered: None,
            }),
            Phase::Installing => {
                self.discard_target()?;
                Ok(Boot {
                    slot: active,
                    trial: false,
                    recovered: Some(Recovery::InstallDiscarded),
                })
            }
            Phase::Trial if self.state.boot_count >= self.state.max_boots => {
                self.mark_target_bad()?;
                Ok(Boot {
                    slot: active,
                    trial: false,
                    recovered: Some(Recovery::TrialExhausted),
                })
            }
            Phase::Trial => {
                self.transition(|s| s.boot_count += 1)?;
                Ok(Boot {
                    slot: target,
                    trial: true,
                    recovered: None,
                })
            }
        }
    }

    fn mark_target_bad(&mut self) -> Result<(), SlotError> {
        let target = self.state.target;
        self.transition(|s| {
            s.phase = Phase::Idle;
            s.boot_count = 0;
            s.slots[target.index()].status = SlotStatus::Bad;
        })
    }

    /// The running system reports its self-tests. `running` is the slot it booted from. Only a trial
    /// of that very slot can be reported on. A pass commits (one save: the target becomes active, the
    /// old active slot stays good as the fallback, and the downgrade and replay counters move
    /// forward); a failure marks the image bad.
    pub fn report_selftests(&mut self, running: Slot, passed: bool) -> Result<Verdict, SlotError> {
        self.ready()?;
        if self.state.phase != Phase::Trial || running != self.state.target {
            return Err(SlotError::WrongPhase("no trial of this slot is running"));
        }
        if !passed {
            self.mark_target_bad()?;
            return Ok(Verdict::RolledBack);
        }
        let target = self.state.target;
        let record = self.state.slots[target.index()];
        self.transition(|s| {
            s.active = target;
            s.target = target.other();
            s.slots[target.index()].status = SlotStatus::Good;
            s.phase = Phase::Idle;
            s.boot_count = 0;
            s.trust = s.trust.committed_to(record.version, record.sequence);
        })?;
        Ok(Verdict::Committed)
    }

    /// Goes back to the previous version after a commit (the First Mate's `rollback_update`): the
    /// previous slot becomes active and the one that was active **stays good**, as the fallback and
    /// the version to go back to (AUD-2026-11-15-180: marking it bad left no fallback at all, and the
    /// version could never come back, since its package is a replay). Needs no update in progress and
    /// a previous slot that is good. The replay counter is **not** lowered, so the package that was
    /// rolled back cannot be installed again; a second revert is the way back to it.
    pub fn revert(&mut self) -> Result<Slot, SlotError> {
        self.ready()?;
        let previous = self.state.active.other();
        let idle = matches!(self.state.phase, Phase::Idle);
        if !idle || self.state.record(previous).status != SlotStatus::Good {
            return Err(SlotError::WrongPhase("nothing to go back to"));
        }
        let (old, kept) = (self.state.active, self.state.record(previous).version);
        self.transition(|s| {
            s.active = previous;
            s.target = old;
            s.trust = Trust {
                installed: kept,
                high_water: s.trust.high_water,
            };
        })?;
        Ok(previous)
    }
}
