// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The remembered index** ([`IndexTrust`]): the highest index sequence this machine took and the SHA-256 of that index's
//! signed bytes as received, so an old index cannot be sent again and another index cannot pass under the number already taken
//! (RB Strategist, 2026-11-24: defense in depth behind the release tool's ledger, which never signs a number twice).
//!
//! The saved file (`/data/.system/drydock/index-trust`), version 2:
//!
//! ```text
//! rb-update-index-trust 2
//! index-sequence 42
//! index-sha256 <64 lowercase hex, or none>
//! ```
//!
//! **Migration** (ADR-0082): version 1 held the sequence only (`rb-update-index-trust 1\nindex-sequence 42\n`). It reads as that
//! sequence with no pin: the first index seen at that sequence is taken and its hash pinned then (there is no way to know which
//! index the earlier release took). The previous release reads only version 1, so a start that may still be rolled back keeps
//! writing it ([`IndexTrust::to_previous_bytes`]) until it is kept; the kernel chooses (`kernel/src/drydock/channel.rs`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest, Sha256};

use super::SignedIndex;
use crate::error::UpdateError;
use crate::manifest::{hex, number, unhex32};

/// The format version this build writes.
pub const TRUST_VERSION: u32 = 2;
const PREFIX: &str = "rb-update-index-trust ";
const V1: &str = "rb-update-index-trust 1\nindex-sequence ";
const V2: &str = "rb-update-index-trust 2\nindex-sequence ";
const SHA: &str = "index-sha256 ";
/// How many hex digits a short hash shows.
const SHORT: usize = 12;

/// The newest index this machine took: its sequence and, once known, the hash of its signed bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexTrust {
    /// The highest accepted `index-sequence`.
    pub high_water: u64,
    /// The SHA-256 of the signed index taken at `high_water`, as received (`None`: none taken yet, or a version 1 record).
    pub pin: Option<[u8; 32]>,
}

/// Why an index is refused against what this machine took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexRefused {
    /// Its sequence is below the newest one taken: an old index sent again.
    Older {
        /// The newest sequence taken.
        held: u64,
        /// The offered index's sequence.
        offered: u64,
    },
    /// Its sequence is the one taken, and it is a different index (another hash).
    Different {
        /// The sequence both carry.
        sequence: u64,
        /// The hash of the index taken.
        held: [u8; 32],
        /// The hash of the offered one.
        offered: [u8; 32],
    },
}

/// The SHA-256 of a signed index's bytes as received (what [`IndexTrust`] pins).
pub fn index_sha256(received: &[u8]) -> [u8; 32] {
    Sha256::digest(received).into()
}

/// The short form of a hash for messages and logs: its first 12 hex digits.
pub fn short_sha256(hash: &[u8; 32]) -> String {
    let mut text = hex(hash);
    text.truncate(SHORT);
    text
}

impl IndexTrust {
    /// The one rule every index check goes through: a lower sequence is refused ([`IndexRefused::Older`]); the held sequence is
    /// taken again only when it is the same index by hash ([`IndexRefused::Different`] otherwise; with no pin yet, after the
    /// migration, the first index seen is taken); a higher sequence is taken.
    ///
    /// # Errors
    /// Why the index is refused.
    pub fn check(&self, signed: &SignedIndex) -> Result<(), IndexRefused> {
        let offered = signed.index.sequence;
        if offered < self.high_water {
            return Err(IndexRefused::Older {
                held: self.high_water,
                offered,
            });
        }
        match self.pin {
            Some(held) if offered == self.high_water && held != signed.sha256 => {
                Err(IndexRefused::Different {
                    sequence: offered,
                    held,
                    offered: signed.sha256,
                })
            }
            _ => Ok(()),
        }
    }

    /// The state after `signed` is taken: its sequence and its hash (never lower than before; call it after [`Self::check`]).
    pub fn accepted(&self, signed: &SignedIndex) -> Self {
        if signed.index.sequence < self.high_water {
            return *self;
        }
        Self {
            high_water: signed.index.sequence,
            pin: Some(signed.sha256),
        }
    }

    /// The saved form, version 2.
    pub fn to_bytes(&self) -> Vec<u8> {
        let sha = self
            .pin
            .as_ref()
            .map_or_else(|| String::from("none"), |h| hex(h));
        format!("{V2}{}\n{SHA}{sha}\n", self.high_water).into_bytes()
    }

    /// The saved form version 1, which the previous release reads (the sequence only: the pin is not kept).
    pub fn to_previous_bytes(&self) -> Vec<u8> {
        format!("{V1}{}\n", self.high_water).into_bytes()
    }

    /// Whether `bytes` are a record in the previous form (version 1).
    pub fn is_previous_form(bytes: &[u8]) -> bool {
        bytes.starts_with(V1.as_bytes())
    }

    /// Reads the saved form: version 2, or version 1 (migrated: no pin); strict, and a newer version is refused.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        let text = core::str::from_utf8(bytes).map_err(|_| UpdateError::NotText)?;
        if let Some(rest) = text.strip_prefix(PREFIX) {
            let version = rest
                .split('\n')
                .next()
                .and_then(number)
                .ok_or(UpdateError::BadHeader)?;
            if version != 1 && version != u64::from(TRUST_VERSION) {
                return Err(UpdateError::UnsupportedVersion(
                    u32::try_from(version).unwrap_or(u32::MAX),
                ));
            }
        }
        if let Some(rest) = text.strip_prefix(V1) {
            let n = rest
                .strip_suffix('\n')
                .and_then(number)
                .ok_or(UpdateError::BadHeader)?;
            return Ok(Self {
                high_water: n,
                pin: None,
            });
        }
        let body = text
            .strip_prefix(V2)
            .and_then(|r| r.strip_suffix('\n'))
            .ok_or(UpdateError::BadHeader)?;
        let (n, sha) = body.split_once('\n').ok_or(UpdateError::BadHeader)?;
        let high_water = number(n).ok_or(UpdateError::BadHeader)?;
        let pin = match sha.strip_prefix(SHA).ok_or(UpdateError::BadHeader)? {
            "none" => None,
            h => Some(unhex32(h).ok_or(UpdateError::BadHeader)?),
        };
        Ok(Self { high_water, pin })
    }
}
