// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The A/B slots and the boot state: which slot boots, which is being installed or tried, and the
//! anti-rollback counters. [`BootState`] is what `state` saves, one small record, so every
//! transition is a single atomic write.

use crate::trust::Trust;
use crate::version::OsVersion;

/// One of the two system slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Slot A.
    A,
    /// Slot B.
    B,
}

impl Slot {
    /// The other slot.
    pub const fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }

    /// 0 for A, 1 for B.
    pub const fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
        }
    }
}

/// What is known about a slot's contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotStatus {
    /// Nothing usable (never written, or a failed install was discarded).
    Empty,
    /// An install is writing to it. Its contents are partial.
    Writing,
    /// A complete image whose hashes were verified after writing, not yet proven by a boot.
    Written,
    /// Proven: it booted and passed its self-tests (or is the factory image).
    Good,
    /// A trial of it failed. Never booted again.
    Bad,
}

/// A slot's record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotRecord {
    /// What is known about it.
    pub status: SlotStatus,
    /// The OS version in it (meaningful unless `Empty`).
    pub version: OsVersion,
    /// The manifest `sequence` it was installed from.
    pub sequence: u64,
}

impl SlotRecord {
    /// An unused slot.
    pub const EMPTY: Self = Self {
        status: SlotStatus::Empty,
        version: OsVersion {
            major: 0,
            minor: 0,
            patch: 0,
        },
        sequence: 0,
    };
}

/// Where an update is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nothing in progress.
    Idle,
    /// Writing to the target slot.
    Installing,
    /// The target slot holds a verified image; no trial has been asked for yet.
    Staged,
    /// The next boots try the target slot.
    Trial,
}

/// The whole boot state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootState {
    /// How many times it has been saved (picks the newer of the two copies).
    pub generation: u64,
    /// The slot that boots by default. Always `Good`.
    pub active: Slot,
    /// The two slots' records, indexed by [`Slot::index`].
    pub slots: [SlotRecord; 2],
    /// Where an update is.
    pub phase: Phase,
    /// The slot being installed or tried (meaningful unless `Idle`; always the inactive one).
    pub target: Slot,
    /// Trial boots started so far.
    pub boot_count: u8,
    /// The most trial boots allowed before the trial counts as failed (1 to 8).
    pub max_boots: u8,
    /// The downgrade and replay counters.
    pub trust: Trust,
}

/// The default boot-counter limit.
pub const DEFAULT_MAX_BOOTS: u8 = 3;

impl BootState {
    /// The state of a freshly installed machine: `slot` holds `version` (installed from
    /// `sequence`) and is good.
    pub fn factory(slot: Slot, version: OsVersion, sequence: u64) -> Self {
        let mut slots = [SlotRecord::EMPTY; 2];
        slots[slot.index()] = SlotRecord {
            status: SlotStatus::Good,
            version,
            sequence,
        };
        Self {
            generation: 0,
            active: slot,
            slots,
            phase: Phase::Idle,
            target: slot.other(),
            boot_count: 0,
            max_boots: DEFAULT_MAX_BOOTS,
            trust: Trust {
                installed: version,
                high_water: sequence,
            },
        }
    }

    /// The record of `slot`.
    pub const fn record(&self, slot: Slot) -> &SlotRecord {
        &self.slots[slot.index()]
    }

    /// The release that was tried on this machine and did not pass (AUD-2026-11-15-174): the inactive slot marked bad and never
    /// committed (its sequence is above the highest committed). A version the person went back from (`revert`) was committed, so it
    /// is not one. `None` while an update is in progress.
    pub fn failed_here(&self) -> Option<SlotRecord> {
        let other = *self.record(self.active.other());
        (self.phase == Phase::Idle
            && other.status == SlotStatus::Bad
            && other.sequence > self.trust.high_water)
            .then_some(other)
    }

    /// Whether the fields fit together: the active slot is good, the target is the inactive slot and
    /// has the status its phase needs, the counters are in range and the trust counters agree with
    /// the active slot (the installed version is its version, and the highest sequence is at least
    /// its sequence).
    pub fn is_consistent(&self) -> bool {
        let active = self.record(self.active);
        let target = self.record(self.target);
        let phase_ok = match self.phase {
            Phase::Idle => true,
            Phase::Installing => target.status == SlotStatus::Writing,
            Phase::Staged | Phase::Trial => target.status == SlotStatus::Written,
        };
        let boots_ok = (1..=8).contains(&self.max_boots)
            && self.boot_count <= self.max_boots
            && (self.phase == Phase::Trial || self.boot_count == 0);
        active.status == SlotStatus::Good
            && self.target == self.active.other()
            && phase_ok
            && boots_ok
            && self.trust.installed == active.version
            && self.trust.high_water >= active.sequence
    }
}
