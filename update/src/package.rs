// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The signed update package: an envelope around a manifest.
//!
//! ```text
//! rb-update-package 1
//! key rusty-bucket-release-1
//! signature <128 lowercase hex digits: Ed25519 over the domain tag and the manifest bytes>
//!
//! <the manifest, exactly as signed>
//! ```
//!
//! The signature covers the manifest **bytes** (after a domain tag, so it cannot be mistaken for a
//! signature of anything else), never a re-written copy. [`Package::open`] checks it with
//! `verify_strict` against the **pinned** keys (compiled in; release signing keys never live on the
//! device, [ADR-0010](../../docs/adr/0010-signed-updates.md)) and only then reads the manifest. The
//! envelope names the key to use; a name that is not pinned is refused, and no other key is tried. The
//! manifest must then name the edition and architecture the keys are pinned for ([`crate::target`]),
//! checked before its sequence is read.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ed25519_dalek::{Signature, VerifyingKey};

use crate::error::UpdateError;
use crate::manifest::{MAX_MANIFEST, Manifest};
use crate::target::Target;

const MAGIC: &str = "rb-update-package 1";
/// The tag in front of the manifest bytes in what is signed.
pub const SIGNED_TAG: &[u8] = b"rb-update-manifest-signature-v1\0";
/// The most keys that can be pinned.
pub const MAX_KEYS: usize = 8;
/// The largest envelope header (everything before the manifest).
const MAX_HEADER: usize = 512;

/// A key the OS trusts for updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedKey {
    /// Its name (`a-z`, `0-9`, `.`, `_`, `-`, at most 32 characters).
    pub name: String,
    /// The 32 bytes of the Ed25519 public key.
    pub public: [u8; 32],
}

/// The keys compiled into the OS, and the [`Target`] (this build's edition and architecture) they accept releases for:
/// one key signs every edition's releases, so a signature alone does not say a release is for this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedKeys {
    keys: Vec<PinnedKey>,
    target: Target,
}

impl PinnedKeys {
    /// The pinned list for releases of `target`: at most [`MAX_KEYS`], unique well-formed names.
    pub fn new(keys: Vec<PinnedKey>, target: Target) -> Option<Self> {
        let unique = keys
            .iter()
            .enumerate()
            .all(|(i, k)| keys[..i].iter().all(|o| o.name != k.name));
        let named = keys.iter().all(|k| key_name_ok(&k.name));
        (keys.len() <= MAX_KEYS && unique && named).then_some(Self { keys, target })
    }

    /// The edition and architecture a release must name to open.
    pub fn target(&self) -> &Target {
        &self.target
    }

    fn get(&self, name: &str) -> Option<&PinnedKey> {
        self.keys.iter().find(|k| k.name == name)
    }
}

fn key_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '.' | '_' | '-'))
}

/// A package whose signature verified and whose manifest was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// The name of the pinned key that signed it.
    pub key: String,
    /// The manifest.
    pub manifest: Manifest,
}

fn unhex64(text: &str) -> Option<[u8; 64]> {
    if text.len() != 128 {
        return None;
    }
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 64];
    for (i, pair) in text.as_bytes().chunks(2).enumerate() {
        out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

/// Checks an envelope (`magic` line, `key` line, `signature` line, a blank line, the body) against
/// the pinned keys and returns the key's name and the body, which is only then safe to read.
pub(crate) fn open_envelope<'a>(
    bytes: &'a [u8],
    magic: &str,
    tag: &[u8],
    max_body: usize,
    keys: &PinnedKeys,
) -> Result<(String, &'a [u8]), UpdateError> {
    if bytes.len() > MAX_HEADER + max_body {
        return Err(UpdateError::TooLarge);
    }
    let split = bytes
        .windows(2)
        .position(|w| w == b"\n\n")
        .ok_or(UpdateError::BadLine(1, "a blank line after the header"))?;
    if split > MAX_HEADER {
        return Err(UpdateError::TooLarge);
    }
    let header = core::str::from_utf8(&bytes[..split]).map_err(|_| UpdateError::NotText)?;
    let body = &bytes[split + 2..];
    let mut lines = header.split('\n');
    if lines.next() != Some(magic) {
        return Err(UpdateError::BadHeader);
    }
    let key = lines
        .next()
        .and_then(|l| l.strip_prefix("key "))
        .ok_or(UpdateError::BadLine(2, "key name"))?;
    let sig = lines
        .next()
        .and_then(|l| l.strip_prefix("signature "))
        .ok_or(UpdateError::BadLine(3, "signature"))?;
    if lines.next().is_some() {
        return Err(UpdateError::BadLine(4, "the end of the header"));
    }
    let pinned = keys
        .get(key)
        .ok_or_else(|| UpdateError::UnknownKey(key.to_string()))?;
    let sig = unhex64(sig).ok_or(UpdateError::BadSignature)?;
    let public = VerifyingKey::from_bytes(&pinned.public).map_err(|_| UpdateError::BadSignature)?;
    let mut signed = Vec::with_capacity(tag.len() + body.len());
    signed.extend_from_slice(tag);
    signed.extend_from_slice(body);
    public
        .verify_strict(&signed, &Signature::from_bytes(&sig))
        .map_err(|_| UpdateError::BadSignature)?;
    Ok((key.to_string(), body))
}

/// What is signed for `body`: the domain `tag`, then the body bytes.
pub(crate) fn signing_input(body: &[u8], tag: &[u8]) -> Vec<u8> {
    let mut signed = Vec::with_capacity(tag.len() + body.len());
    signed.extend_from_slice(tag);
    signed.extend_from_slice(body);
    signed
}

/// Puts `body` and an existing `signature` into an envelope for `key_name`.
pub(crate) fn assemble_envelope(
    body: &[u8],
    magic: &str,
    key_name: &str,
    signature: &[u8; 64],
) -> Vec<u8> {
    let mut out = alloc::format!(
        "{magic}\nkey {key_name}\nsignature {}\n\n",
        crate::manifest::hex(signature)
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

/// Wraps `body` in an envelope signed by `seed` (the release tool and the tests; the OS never signs).
pub(crate) fn sign_envelope(
    body: &[u8],
    magic: &str,
    tag: &[u8],
    key_name: &str,
    seed: &[u8; 32],
) -> Vec<u8> {
    use ed25519_dalek::{Signer, SigningKey};
    let signature = SigningKey::from_bytes(seed)
        .sign(&signing_input(body, tag))
        .to_bytes();
    assemble_envelope(body, magic, key_name, &signature)
}

impl Package {
    /// Opens a package: envelope, then key, then signature, then (only then) the manifest, whose edition and
    /// architecture must be the pinned keys' [`Target`] before anything after them is read
    /// ([`UpdateError::WrongEdition`], [`UpdateError::WrongArch`]; [`UpdateError::NoEdition`] for a manifest from before
    /// the edition line).
    pub fn open(bytes: &[u8], keys: &PinnedKeys) -> Result<Self, UpdateError> {
        let (key, manifest) = open_envelope(bytes, MAGIC, SIGNED_TAG, MAX_MANIFEST, keys)?;
        Ok(Self {
            key,
            manifest: Manifest::parse_for(manifest, keys.target())?,
        })
    }

    /// Wraps `manifest` (the exact bytes) in an envelope signed by `seed` (the release tool and
    /// the tests; the OS never signs).
    pub fn sign(manifest: &[u8], key_name: &str, seed: &[u8; 32]) -> Vec<u8> {
        sign_envelope(manifest, MAGIC, SIGNED_TAG, key_name, seed)
    }

    /// The bytes a signature must cover for `manifest`: the domain tag, then the manifest bytes. A release tool whose
    /// key lives in a token or another process signs this and hands the signature to [`Package::assemble`].
    pub fn signing_input(manifest: &[u8]) -> Vec<u8> {
        signing_input(manifest, SIGNED_TAG)
    }

    /// Wraps `manifest` (the exact bytes) and a `signature` made over [`Package::signing_input`] in an envelope for
    /// `key_name`. Nothing is checked here: [`Package::open`] is what checks it, and a release tool must open what it made.
    pub fn assemble(manifest: &[u8], key_name: &str, signature: &[u8; 64]) -> Vec<u8> {
        assemble_envelope(manifest, MAGIC, key_name, signature)
    }

    /// The public key for `seed`.
    pub fn public_key(seed: &[u8; 32]) -> [u8; 32] {
        ed25519_dalek::SigningKey::from_bytes(seed)
            .verifying_key()
            .to_bytes()
    }
}
