// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One `release` line (index format version 3):
//!
//! ```text
//! release <version> <sequence> <percent> <waves> <state> <package-sha256> <package-size> [from-at-least <version>]
//! ```
//!
//! The last two fields are optional (AUD-2026-11-15-176): the release's signed floor, the oldest installed version it
//! migrates from (its manifest's `from-at-least` line, which the release tool copies). They are read by their key, as the
//! manifest's floor line is, so a version 3 index without them reads as before (the golden file) and no version 4 is needed.

use alloc::string::String;
use alloc::vec::Vec;

use super::{MAX_WAVES, Release};
use crate::error::UpdateError;
use crate::manifest::{MAX_MANIFEST, hex, number, unhex32};
use crate::version::OsVersion;

const LINE: &str = "release version sequence percent waves state package-sha256 package-size [from-at-least version]";
/// The floor's key in a release line.
const FROM: &str = "from-at-least";

/// Reads the optional floor fields after the size: none, or `from-at-least VERSION`.
fn floor(fields: &[&str], bad: &UpdateError) -> Result<Option<OsVersion>, UpdateError> {
    match fields {
        [] => Ok(None),
        [FROM, from] => OsVersion::parse(from).map(Some).ok_or_else(|| bad.clone()),
        _ => Err(bad.clone()),
    }
}

impl Release {
    /// Reads a release line, line `n`.
    pub(super) fn parse(line: &str, n: usize) -> Result<Self, UpdateError> {
        let bad = UpdateError::BadLine(n, LINE);
        let rest = line.strip_prefix("release ").ok_or_else(|| bad.clone())?;
        let f: Vec<&str> = rest.split(' ').collect();
        let (fields, waves, from) = match f.as_slice() {
            [v, seq, pct, waves, state, sha, size, more @ ..] => {
                let waves = number(waves)
                    .filter(|w| *w <= u64::from(MAX_WAVES))
                    .ok_or_else(|| bad.clone())?;
                (
                    [*v, *seq, *pct, *state, *sha, *size],
                    waves as u8,
                    floor(more, &bad)?,
                )
            }
            _ => return Err(bad),
        };
        let [version, sequence, percent, state, sha, size] = fields;
        let paused = match state {
            "active" => false,
            "paused" => true,
            _ => return Err(bad),
        };
        let version = OsVersion::parse(version).ok_or_else(|| bad.clone())?;
        // (A floor above the release's own version could never be met by the machines it is for.)
        if from.is_some_and(|f| f > version) {
            return Err(UpdateError::BadLine(
                n,
                "from-at-least no newer than the release",
            ));
        }
        Ok(Self {
            version,
            sequence: number(sequence).ok_or_else(|| bad.clone())?,
            percent: number(percent)
                .filter(|p| *p <= 100)
                .ok_or_else(|| bad.clone())? as u8,
            waves,
            paused,
            package_sha256: unhex32(sha).ok_or_else(|| bad.clone())?,
            package_size: number(size)
                .filter(|s| (1..=(MAX_MANIFEST + 512) as u64).contains(s))
                .ok_or(bad)?,
            from,
        })
    }

    /// The line, with its newline (the floor only when the release has one).
    pub(super) fn line(&self) -> String {
        let floor = self
            .from
            .map_or_else(String::new, |f| alloc::format!(" {FROM} {f}"));
        alloc::format!(
            "release {} {} {} {} {} {} {}{floor}\n",
            self.version,
            self.sequence,
            self.percent,
            self.waves,
            if self.paused { "paused" } else { "active" },
            hex(&self.package_sha256),
            self.package_size
        )
    }
}
