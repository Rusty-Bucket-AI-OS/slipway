// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest's signed floor (AUD-2026-11-15-176): an **optional** `from-at-least MAJOR.MINOR.PATCH` line right after
//! `sequence`, the oldest installed version the release migrates from. It is read by its key, not by the format's version:
//! manifest version 3 (with the `edition` and `arch` lines of AUD-2026-11-15-175) holds it as an optional line, and a release
//! that needs no floor leaves it out.

use alloc::string::String;
use core::str::Split;

use crate::error::UpdateError;
use crate::version::OsVersion;

/// The line's key.
pub const KEY: &str = "from-at-least ";

/// Takes the floor line from `lines` when it is the next one (line number `n`), and leaves `lines` as it was when it is not.
///
/// # Errors
/// The line is there but its version is not `MAJOR.MINOR.PATCH`.
pub(crate) fn read(
    lines: &mut Split<'_, char>,
    n: usize,
) -> Result<Option<OsVersion>, UpdateError> {
    let mut ahead = lines.clone();
    let Some(rest) = ahead.next().and_then(|l| l.strip_prefix(KEY)) else {
        return Ok(None);
    };
    let from =
        OsVersion::parse(rest).ok_or(UpdateError::BadLine(n, "from-at-least major.minor.patch"))?;
    *lines = ahead;
    Ok(Some(from))
}

/// The floor's line with its newline, or nothing when there is no floor.
pub(crate) fn line(from: Option<OsVersion>) -> String {
    from.map_or_else(String::new, |v| alloc::format!("{KEY}{v}\n"))
}
