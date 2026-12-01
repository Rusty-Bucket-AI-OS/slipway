// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The signed envelope around an index (the remembered index that refuses an old or substituted one is [`super::IndexTrust`]).

use alloc::string::String;
use alloc::vec::Vec;

use super::{Index, MAX_INDEX, index_sha256};
use crate::error::UpdateError;
use crate::package::{PinnedKeys, assemble_envelope, open_envelope, sign_envelope, signing_input};

const ENVELOPE: &str = "rb-update-index-package 1";
/// The tag in front of the index bytes in what is signed (not the manifest's, so neither signature can
/// stand in for the other).
pub const INDEX_TAG: &[u8] = b"rb-update-index-signature-v1\0";

/// An index whose signature verified and whose text was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIndex {
    /// The name of the pinned key that signed it.
    pub key: String,
    /// The index.
    pub index: Index,
    /// The SHA-256 of the signed bytes as received (what [`super::IndexTrust`] pins).
    pub sha256: [u8; 32],
}

impl SignedIndex {
    /// Opens a signed index like a package: pinned key, signature first, then the text, whose edition and
    /// architecture must be the pinned keys' target before its `index-sequence` is read (so another edition's
    /// index never reaches [`super::IndexTrust`]).
    pub fn open(bytes: &[u8], keys: &PinnedKeys) -> Result<Self, UpdateError> {
        let (key, body) = open_envelope(bytes, ENVELOPE, INDEX_TAG, MAX_INDEX, keys)?;
        Ok(Self {
            key,
            index: Index::parse_for(body, keys.target())?,
            sha256: index_sha256(bytes),
        })
    }

    /// Wraps `index` (the exact bytes) in an envelope (the tests; the release tool signs through
    /// [`Self::signing_input`] and [`Self::assemble`]).
    pub fn sign(index: &[u8], key_name: &str, seed: &[u8; 32]) -> Vec<u8> {
        sign_envelope(index, ENVELOPE, INDEX_TAG, key_name, seed)
    }

    /// The bytes a signature must cover for `index`: [`INDEX_TAG`], then the index bytes. A release tool
    /// whose key lives in a token signs this and hands the signature to [`Self::assemble`].
    pub fn signing_input(index: &[u8]) -> Vec<u8> {
        signing_input(index, INDEX_TAG)
    }

    /// Wraps `index` and a `signature` made over [`Self::signing_input`] in an envelope for `key_name`.
    /// Nothing is checked here: [`Self::open`] is what checks it, and a release tool opens what it made.
    pub fn assemble(index: &[u8], key_name: &str, signature: &[u8; 64]) -> Vec<u8> {
        assemble_envelope(index, ENVELOPE, key_name, signature)
    }
}
