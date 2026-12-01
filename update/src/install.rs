// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installing an update into the inactive slot, and asking for the trial boot.

use crate::device::{SlotDevice, Source};
use crate::error::UpdateError;
use crate::install_delta::Mode;
use crate::manifest::Manifest;
use crate::slot::{Phase, Slot, SlotRecord, SlotStatus};
use crate::state::StateStore;
use crate::stream::PackageVerifier;
use crate::updater::{SlotError, Updater};

/// The size of the buffer the components are copied and read back through (on the heap: too big for a kernel stack). Big pieces
/// mean few requests to the slots' disk: a 4 KiB buffer made a slot's install hundreds of thousands of them (Fable audit of
/// `cargo xtask drydock updates`, 2026-11-08).
pub const CHUNK: usize = 64 * 1024;

impl<S: StateStore, D: SlotDevice> Updater<S, D> {
    /// How each component of the last install was obtained.
    pub fn last_modes(&self) -> &[(alloc::string::String, Mode)] {
        &self.modes
    }

    /// Installs the update described by `manifest` (already opened with
    /// [`crate::package::Package::open`]) into the inactive slot, taking the bytes from `source`.
    ///
    /// Refuses a downgrade or a replay first. Then: saves "installing", streams every component
    /// through its size and hash check into the slot, reads the whole slot back and checks the hashes
    /// again (so a write that did not stick is caught), and saves "staged". On any failure the target
    /// is discarded (best effort; a power cut leaves "installing", which the next boot discards) and the
    /// active slot has not been touched. Returns the slot that holds the update.
    pub fn install(
        &mut self,
        manifest: &Manifest,
        source: &mut dyn Source,
    ) -> Result<Slot, SlotError> {
        self.ready()?;
        // (An armed trial that never started is replaced: AUD-2026-11-15-179, `cancel`.)
        if self.state.phase == Phase::Trial && self.state.boot_count > 0 {
            return Err(SlotError::WrongPhase("a trial is in progress"));
        }
        self.state.trust.check(manifest)?;
        let target = self.state.active.other();
        let total: u64 = manifest.components.iter().map(|c| c.size).sum();
        if total > self.device.capacity(target) {
            return Err(SlotError::TooBig);
        }
        let record = SlotRecord {
            status: SlotStatus::Writing,
            version: manifest.os_version,
            sequence: manifest.sequence,
        };
        self.transition(|s| {
            s.phase = Phase::Installing;
            s.target = target;
            s.boot_count = 0;
            s.slots[target.index()] = record;
        })?;
        match self.write_and_verify(manifest, target, source) {
            Ok(()) => {
                self.transition(|s| {
                    s.phase = Phase::Staged;
                    s.slots[target.index()].status = SlotStatus::Written;
                })?;
                Ok(target)
            }
            Err(e) => {
                if !e.is_power_loss() {
                    let _ = self.discard_target();
                }
                Err(e)
            }
        }
    }

    fn write_and_verify(
        &mut self,
        manifest: &Manifest,
        target: Slot,
        source: &mut dyn Source,
    ) -> Result<(), SlotError> {
        let mut buf = alloc::vec![0u8; CHUNK];
        let mut verifier = PackageVerifier::new(manifest);
        let mut offset = 0u64;
        self.modes.clear();
        for c in &manifest.components {
            let mut mode = Mode::Full;
            if let Some(d) = manifest.delta_for(&c.name) {
                match self.apply_delta(target, offset, c, d, source) {
                    Ok(()) => {
                        verifier.mark_done(&c.name)?;
                        self.modes.push((c.name.clone(), Mode::Delta));
                        offset += c.size;
                        continue;
                    }
                    // The power going out is not a reason to try something else.
                    Err(e) if e.is_power_loss() => return Err(e),
                    // Anything else about a delta (missing, damaged, for another base): the full
                    // image is the fallback, and it overwrites whatever the attempt wrote.
                    Err(_) => mode = Mode::FullAfterDelta,
                }
            }
            self.modes.push((c.name.clone(), mode));
            let mut stream = verifier.begin(&c.name)?;
            loop {
                let n = source.read(&c.name, &mut buf).map_err(SlotError::Source)?;
                if n == 0 {
                    break;
                }
                let chunk = buf
                    .get(..n)
                    .ok_or(SlotError::Source(crate::device::SourceError::Read))?;
                stream.update(chunk)?;
                self.device.write(target, offset, chunk)?;
                offset += n as u64;
            }
            stream.finish()?;
        }
        verifier.finish()?;
        self.read_back(manifest, target)
    }

    /// Reads the slot back and checks every component's size and hash again.
    fn read_back(&mut self, manifest: &Manifest, target: Slot) -> Result<(), SlotError> {
        let mut buf = alloc::vec![0u8; CHUNK];
        let mut verifier = PackageVerifier::new(manifest);
        let mut offset = 0u64;
        for c in &manifest.components {
            let mut stream = verifier.begin(&c.name)?;
            let mut left = c.size;
            while left > 0 {
                let n = usize::try_from(left).map_or(CHUNK, |l| l.min(CHUNK));
                let chunk = buf
                    .get_mut(..n)
                    .ok_or(SlotError::Update(UpdateError::TooLong))?;
                self.device.read(target, offset, chunk)?;
                stream.update(chunk)?;
                offset += n as u64;
                left -= n as u64;
            }
            stream.finish()?;
        }
        verifier.finish()?;
        Ok(())
    }

    /// Forgets the target slot's contents (an install that failed): saves "empty" and "idle".
    pub(crate) fn discard_target(&mut self) -> Result<(), SlotError> {
        let target = self.state.target;
        self.transition(|s| {
            s.phase = Phase::Idle;
            s.boot_count = 0;
            s.slots[target.index()] = SlotRecord::EMPTY;
        })
    }

    /// Asks for the new image to be tried at the next boots. The image must be staged.
    pub fn arm_trial(&mut self) -> Result<(), SlotError> {
        self.ready()?;
        if self.state.phase != Phase::Staged {
            return Err(SlotError::WrongPhase("no staged image to try"));
        }
        self.transition(|s| {
            s.phase = Phase::Trial;
            s.boot_count = 0;
        })
    }

    /// Gives up the staged image in one save (a swap in place that failed its watch: install audit M1): its slot is marked bad
    /// and nothing is in progress. A power cut leaves either the staged state (which never boots) or this one, never a trial.
    pub fn give_up_staged(&mut self) -> Result<Slot, SlotError> {
        self.ready()?;
        if self.state.phase != Phase::Staged {
            return Err(SlotError::WrongPhase("no staged image to give up"));
        }
        let target = self.state.target;
        self.transition(|s| {
            s.phase = Phase::Idle;
            s.boot_count = 0;
            s.slots[target.index()].status = SlotStatus::Bad;
        })?;
        Ok(target)
    }
}
