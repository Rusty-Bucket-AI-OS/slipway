// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The typed errors of the update package.

use alloc::string::String;

use crate::version::OsVersion;

/// Why an update package was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// Larger than the limit.
    TooLarge,
    /// Not text where text is required.
    NotText,
    /// Not this format (the first line is wrong).
    BadHeader,
    /// A format version this build does not know. Newer files are refused, never guessed at.
    UnsupportedVersion(u32),
    /// A line is missing, repeated, out of order, unknown or malformed (the line number from 1,
    /// and what was expected).
    BadLine(usize, &'static str),
    /// The release names no edition: a manifest or index of a format version from before the
    /// edition line. It cannot be told apart from another edition's release, so it is refused.
    NoEdition,
    /// The release is another edition's (the word its signed `edition` line names). Checked before
    /// the sequence, so it never moves or blocks this machine's counters.
    WrongEdition(String),
    /// The release is built for another architecture (the word its signed `arch` line names).
    WrongArch(String),
    /// The package names a key that is not pinned.
    UnknownKey(String),
    /// The signature is malformed or does not verify.
    BadSignature,
    /// The new version is lower than the installed one.
    Downgrade,
    /// The sequence number is not newer than the newest one ever installed: an old package sent
    /// again.
    Replay,
    /// A component is not in the manifest, or was already streamed.
    UnexpectedComponent,
    /// A component is longer than the manifest says.
    TooLong,
    /// A component ended shorter than the manifest says.
    TooShort,
    /// A component's hash is not the manifest's.
    HashMismatch,
    /// The package ended with components still missing.
    Incomplete,
    /// The release migrates only from this version or a newer one, and the installed version is older (AUD-2026-11-15-176): the
    /// releases between must be installed first.
    NeedsFrom(OsVersion),
}

/// Why a state record was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    /// The wrong size or magic.
    Malformed,
    /// A version this build does not know.
    UnsupportedVersion(u16),
    /// The checksum does not match (a torn or damaged write).
    BadChecksum,
    /// A field holds a value that cannot be (an unknown slot or status).
    BadField,
}
