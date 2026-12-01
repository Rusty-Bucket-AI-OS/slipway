// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Canceling an update that waits** (AUD-2026-11-15-179). A release installed and staged, or armed for a trial that has not
//! started yet (no trial boot counted), can be canceled in one save: nothing is in progress afterwards and its slot is empty again
//! (it was never tried, so it is neither a fallback nor a failure). The same release, or a newer one, may then be installed; an
//! install also replaces such a release directly ([`Updater::install`] takes an armed trial whose boot count is 0). A trial that
//! has started (the boot stage counted a boot) is never canceled here: its self-tests decide, or the stage gives it up.

use crate::device::SlotDevice;
use crate::slot::{Phase, Slot, SlotRecord};
use crate::state::StateStore;
use crate::updater::{SlotError, Updater};

impl<S: StateStore, D: SlotDevice> Updater<S, D> {
    /// Whether a release waits that was never started: staged, or armed with no trial boot counted.
    pub fn waiting_unstarted(&self) -> bool {
        match self.state.phase {
            Phase::Staged => true,
            Phase::Trial => self.state.boot_count == 0,
            Phase::Idle | Phase::Installing => false,
        }
    }

    /// Cancels the release that waits (staged, or armed and never started), in one save: the phase goes back to idle and the
    /// slot's record is emptied. A power cut leaves the waiting release or the canceled state. Returns the slot it was in.
    pub fn cancel_waiting(&mut self) -> Result<Slot, SlotError> {
        self.ready()?;
        if !self.waiting_unstarted() {
            return Err(SlotError::WrongPhase(
                "no update waits that has not started",
            ));
        }
        let target = self.state.target;
        self.transition(|s| {
            s.phase = Phase::Idle;
            s.boot_count = 0;
            s.slots[target.index()] = SlotRecord::EMPTY;
        })?;
        Ok(target)
    }
}
