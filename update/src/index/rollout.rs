// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Who a release reaches: the machine asking (personal, or in a fleet wave), its deterministic rollout
//! [`bucket`], and what it is offered.

use alloc::string::ToString;

use sha2::{Digest, Sha256};

use super::Release;
use crate::trust::Trust;
use crate::version::OsVersion;

/// The machine asking: its id and, for a machine in a fleet, its wave (1 is the canary group; assigned
/// at enrollment). Wave 0 counts as wave 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Machine<'a> {
    /// Its stable id (hashed into the rollout [`bucket`]).
    pub id: &'a [u8],
    /// Its fleet wave, or none for a personal machine.
    pub wave: Option<u8>,
}

impl<'a> Machine<'a> {
    /// A personal machine: the percentage rollout decides.
    pub fn personal(id: &'a [u8]) -> Self {
        Self { id, wave: None }
    }

    /// A fleet machine in `wave`: the open waves decide.
    pub fn fleet(id: &'a [u8], wave: u8) -> Self {
        Self {
            id,
            wave: Some(wave),
        }
    }
}

/// What a machine is offered: the release, and the channel it was found on (its own or a more stable
/// one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer<'a> {
    /// The channel the release was found on.
    pub channel: &'a str,
    /// The release.
    pub release: &'a Release,
}

/// A machine's number for a release, from 0 to 99: the first 8 bytes of the SHA-256 of a tag, the
/// channel, the release sequence and the machine id, as a number, modulo 100.
pub fn bucket(machine_id: &[u8], channel: &str, sequence: u64) -> u8 {
    let mut h = Sha256::new();
    h.update(b"rb-update-rollout-v1\0");
    h.update(channel.as_bytes());
    h.update(b"\0");
    h.update(sequence.to_string().as_bytes());
    h.update(b"\0");
    h.update(machine_id);
    let d = h.finalize();
    let n = u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]);
    (n % 100) as u8
}

/// A floor this machine read from a release's signed manifest (AUD-2026-11-15-176, second review): the release sequence, and
/// its manifest's `from-at-least` (`None`: any installed version).
pub type ManifestFloor = (u64, Option<OsVersion>);

impl Release {
    /// Whether the machine's installed version (`trust`) is at or above this release's floor (AUD-2026-11-15-176); a
    /// release with no floor is met by any.
    pub fn floor_met(&self, trust: &Trust) -> bool {
        self.floor_met_read(trust, &[])
    }

    /// This release's floor: the one its signed manifest names when the machine has read it (`read`; the manifest is the
    /// authority, since the install checks it: `Trust::check`), else its index line's.
    pub fn floor(&self, read: &[ManifestFloor]) -> Option<OsVersion> {
        read.iter()
            .find(|(sequence, _)| *sequence == self.sequence)
            .map_or(self.from, |(_, from)| *from)
    }

    /// [`Release::floor_met`], with the floors read from signed manifests ([`Release::floor`]).
    pub fn floor_met_read(&self, trust: &Trust, read: &[ManifestFloor]) -> bool {
        self.floor(read).is_none_or(|from| trust.installed >= from)
    }

    /// Whether this release's rollout on `channel` reaches `machine` (pausing aside): its wave is open,
    /// or, with no wave, its [`bucket`] is below the percentage.
    pub fn reaches(&self, channel: &str, machine: &Machine<'_>) -> bool {
        match machine.wave {
            Some(w) => w.max(1) <= self.waves,
            None => bucket(machine.id, channel, self.sequence) < self.percent,
        }
    }
}
