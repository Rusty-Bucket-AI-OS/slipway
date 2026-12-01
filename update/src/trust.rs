// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Downgrade and replay refusal. A valid signature only says a package is *genuine*, not that it is
//! *newer*: an attacker can send an old, genuine package (with a known bug) again. So the OS keeps
//! two things from what it has installed, and refuses anything that does not move forward.

use crate::error::UpdateError;
use crate::manifest::Manifest;
use crate::version::OsVersion;

/// What the machine remembers about its updates. It lives in the A/B state record
/// (task P10-2) so that it survives a power cut and a rollback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trust {
    /// The version that is installed and committed.
    pub installed: OsVersion,
    /// The highest `sequence` ever committed. A rollback of the *slot* never lowers it, so a
    /// package at or below it is refused even when the machine is running an older build.
    pub high_water: u64,
}

impl Trust {
    /// Whether `manifest` may be installed: its version is not lower than the installed one
    /// ([`UpdateError::Downgrade`]), its sequence is higher than anything committed before
    /// ([`UpdateError::Replay`]), and the installed version is not older than the release's floor, the oldest version it
    /// migrates from ([`UpdateError::NeedsFrom`]).
    pub fn check(&self, manifest: &Manifest) -> Result<(), UpdateError> {
        if manifest.os_version < self.installed {
            return Err(UpdateError::Downgrade);
        }
        if manifest.sequence <= self.high_water {
            return Err(UpdateError::Replay);
        }
        // (A release that no longer carries the migrations from what is installed: AUD-2026-11-15-176.)
        if let Some(from) = manifest.from
            && self.installed < from
        {
            return Err(UpdateError::NeedsFrom(from));
        }
        Ok(())
    }

    /// The state after `manifest` is committed (never lower than before).
    pub fn committed(&self, manifest: &Manifest) -> Self {
        self.committed_to(manifest.os_version, manifest.sequence)
    }

    /// The state after `version`, installed from `sequence`, is committed.
    pub fn committed_to(&self, version: OsVersion, sequence: u64) -> Self {
        Self {
            installed: version.max(self.installed),
            high_water: sequence.max(self.high_water),
        }
    }
}
