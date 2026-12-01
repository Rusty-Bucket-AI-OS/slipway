// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The A/B update state machine.
//!
//! ```text
//!            install                arm_trial               on_boot (count + 1, then boot the target)
//!  Idle ──────────────> Staged ─────────────────> Trial ──────────────────────────────────────┐
//!   ^  (writes the inactive slot,    (a verified image)    │  ^                               │
//!   │   verifies it by reading back)                       │  └── boot again, up to max_boots ┘
//!   │                                                      │
//!   │  report_selftests(pass) ── commit: the target is active, the old slot is kept as the fallback
//!   └─ report_selftests(fail), or max_boots used up, or a power cut while Installing ── rollback
//! ```
//!
//! - **Only the inactive slot is ever written.** The active slot is never touched by an install, so
//!   there is always a good slot to fall back to.
//! - **Every transition is one atomic save** of the [`BootState`] record ([`crate::state`]); the
//!   device writes between transitions only touch a slot the state says is incomplete.
//! - **The boot counter is saved before the trial boots**, so a new build that crashes before it
//!   can say anything is tried at most `max_boots` times, then abandoned.
//! - After **any** error from a save, the on-disk state may differ from this object's: the updater is
//!   poisoned and every call fails until the state is read again with [`Updater::open`] (which is
//!   what a reboot does).

use crate::device::{DeviceError, SlotDevice, SourceError};
use crate::error::{StateError, UpdateError};
use crate::slot::BootState;
use crate::state::{self, StateStore, StoreError};

/// Why an update step failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotError {
    /// Saving or loading the boot state failed.
    Store(StoreError),
    /// Reading or writing a slot failed.
    Device(DeviceError),
    /// The update source failed.
    Source(SourceError),
    /// The package did not pass its checks (a hash, a size, downgrade or replay).
    Update(UpdateError),
    /// The step does not apply in the state the machine is in.
    WrongPhase(&'static str),
    /// No valid boot state on disk (a blank or destroyed state area).
    NoState,
    /// A delta was refused (an install falls back to the full image on this).
    Patch(crate::patch::PatchError),
    /// The image does not fit in a slot.
    TooBig,
    /// An earlier save failed; read the state again with `Updater::open`.
    Poisoned,
    /// The state to save was inconsistent (a bug in this crate).
    Inconsistent,
    /// The record on disk was refused (kept for completeness; `open` skips bad copies).
    State(StateError),
}

impl From<StoreError> for SlotError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<DeviceError> for SlotError {
    fn from(e: DeviceError) -> Self {
        Self::Device(e)
    }
}

impl From<UpdateError> for SlotError {
    fn from(e: UpdateError) -> Self {
        Self::Update(e)
    }
}

impl SlotError {
    /// Whether this is the power going out (a test's cut), not a failure to report.
    pub fn is_power_loss(&self) -> bool {
        matches!(
            self,
            Self::Store(StoreError::PowerLoss) | Self::Device(DeviceError::PowerLoss)
        )
    }

    /// Whether the system asked the slot writer to stop (it is shutting down): not a failure of the update.
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Device(DeviceError::Stopped))
    }
}

/// The state machine over a state store and the slots' storage.
pub struct Updater<S: StateStore, D: SlotDevice> {
    pub(crate) store: S,
    pub(crate) device: D,
    pub(crate) state: BootState,
    pub(crate) poisoned: bool,
    pub(crate) modes: alloc::vec::Vec<(alloc::string::String, crate::install_delta::Mode)>,
}

impl<S: StateStore, D: SlotDevice> Updater<S, D> {
    /// Writes the first state of a new machine (`factory`, generation 0) and opens it.
    pub fn format(mut store: S, device: D, factory: BootState) -> Result<Self, SlotError> {
        if !factory.is_consistent() {
            return Err(SlotError::Inconsistent);
        }
        state::save(&mut store, &factory)?;
        Ok(Self {
            store,
            device,
            state: factory,
            poisoned: false,
            modes: alloc::vec::Vec::new(),
        })
    }

    /// Reads the state from disk (the newer valid copy). This is what every boot does first.
    pub fn open(mut store: S, device: D) -> Result<Self, SlotError> {
        let state = state::load(&mut store)?.ok_or(SlotError::NoState)?;
        Ok(Self {
            store,
            device,
            state,
            poisoned: false,
            modes: alloc::vec::Vec::new(),
        })
    }

    /// The current state.
    pub const fn state(&self) -> &BootState {
        &self.state
    }

    /// Gives back the store and the device (a reboot, in tests).
    pub fn into_parts(self) -> (S, D) {
        (self.store, self.device)
    }

    /// The slot device, for the code that boots from it.
    pub fn device_mut(&mut self) -> &mut D {
        &mut self.device
    }

    pub(crate) fn ready(&self) -> Result<(), SlotError> {
        if self.poisoned {
            Err(SlotError::Poisoned)
        } else {
            Ok(())
        }
    }

    /// Changes the state with `change` and saves it as the next generation. If the save fails the
    /// updater is poisoned and the old state stays here.
    pub(crate) fn transition(
        &mut self,
        change: impl FnOnce(&mut BootState),
    ) -> Result<(), SlotError> {
        self.ready()?;
        let mut next = self.state;
        change(&mut next);
        next.generation += 1;
        if !next.is_consistent() {
            return Err(SlotError::Inconsistent);
        }
        if let Err(e) = state::save(&mut self.store, &next) {
            self.poisoned = true;
            return Err(e.into());
        }
        self.state = next;
        Ok(())
    }
}
