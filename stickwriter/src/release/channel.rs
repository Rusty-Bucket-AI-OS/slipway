// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Which release a new stick gets**: the newest release (the highest sequence) of the `stable` channel in the signed
//! index ([`rb_update::index::SignedIndex`]) that isn't paused. As the update client does, a release paused on any channel
//! counts as paused.
//!
//! The rollout percentage and the fleet waves are ignored: they decide which installed machines are offered a release, and
//! a new stick isn't a machine in a rollout. So a stable release at 10 % is already what every new stick gets.
//! Other channels (`beta`) are never used.
//!
//! QUESTION for RB Strategist: should a new stick wait for a stable release to reach 100 % (or all waves) before the stick
//! writer offers it, so a release still being rolled out isn't spread on sticks too? Today it doesn't wait.

use rb_update::index::SignedIndex;
use rb_update::package::PinnedKeys;
use rb_update::version::OsVersion;

use super::ReleaseError;

/// The channel a new stick comes from.
pub const STABLE: &str = "stable";

/// A release in the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReleaseRef {
    /// Its OS version.
    pub version: OsVersion,
    /// Its release sequence (the manifest's).
    pub sequence: u64,
}

/// The newest active `stable` release in the signed `index`, checked against `keys`.
///
/// # Errors
/// The update client's refusal of the index, or [`ReleaseError::NoStableRelease`].
pub fn latest_stable(index: &[u8], keys: &PinnedKeys) -> Result<ReleaseRef, ReleaseError> {
    let signed = SignedIndex::open(index, keys)?;
    let index = &signed.index;
    let stable = index.channel(STABLE).ok_or(ReleaseError::NoStableRelease)?;
    stable
        .releases
        .iter()
        .filter(|r| !index.is_paused(r.sequence))
        .max_by_key(|r| r.sequence)
        .map(|r| ReleaseRef {
            version: r.version,
            sequence: r.sequence,
        })
        .ok_or(ReleaseError::NoStableRelease)
}
