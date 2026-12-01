// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checking the components as they stream in: the hash is computed on the way through, the size is
//! enforced as bytes arrive, and nothing is trusted until a component's [`ComponentStream::finish`]
//! says so. The caller writes each chunk to the inactive slot as it goes; the data in the slot
//! counts as **unverified until `finish` returns `Ok`**, and the update as a whole counts only
//! when [`PackageVerifier::finish`] returns `Ok`.
//!
//! Components must arrive in the manifest's order, each exactly once.

use sha2::{Digest, Sha256};

use crate::error::UpdateError;
use crate::manifest::{Component, Manifest};

/// Compares two digests without stopping at the first difference.
pub fn digests_equal(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Walks a verified manifest's components.
#[derive(Debug)]
pub struct PackageVerifier<'a> {
    manifest: &'a Manifest,
    done: usize,
}

impl<'a> PackageVerifier<'a> {
    /// A verifier for `manifest` (from [`crate::package::Package::open`]).
    pub const fn new(manifest: &'a Manifest) -> Self {
        Self { manifest, done: 0 }
    }

    /// The component that must come next, or none when all are done.
    pub fn next_component(&self) -> Option<&'a Component> {
        self.manifest.components.get(self.done)
    }

    /// Starts the next component, which must be called `name`.
    pub fn begin<'v>(&'v mut self, name: &str) -> Result<ComponentStream<'v, 'a>, UpdateError> {
        let component = self
            .next_component()
            .ok_or(UpdateError::UnexpectedComponent)?;
        if component.name != name {
            return Err(UpdateError::UnexpectedComponent);
        }
        Ok(ComponentStream {
            verifier: self,
            component,
            seen: 0,
            hasher: Sha256::new(),
        })
    }

    /// Marks the next component, called \`name\`, as verified by another route (a delta whose output
    /// was checked block by block and as a whole against the manifest's hash).
    pub(crate) fn mark_done(&mut self, name: &str) -> Result<(), UpdateError> {
        match self.next_component() {
            Some(c) if c.name == name => {
                self.done += 1;
                Ok(())
            }
            _ => Err(UpdateError::UnexpectedComponent),
        }
    }

    /// Whether every component has been streamed and verified.
    pub fn finish(self) -> Result<(), UpdateError> {
        if self.done == self.manifest.components.len() {
            Ok(())
        } else {
            Err(UpdateError::Incomplete)
        }
    }
}

/// One component being streamed.
#[derive(Debug)]
pub struct ComponentStream<'v, 'a> {
    verifier: &'v mut PackageVerifier<'a>,
    component: &'a Component,
    seen: u64,
    hasher: Sha256,
}

impl ComponentStream<'_, '_> {
    /// Takes the next bytes. Refuses (without hashing them) any that would go past the size.
    pub fn update(&mut self, chunk: &[u8]) -> Result<(), UpdateError> {
        let total = self
            .seen
            .checked_add(chunk.len() as u64)
            .ok_or(UpdateError::TooLong)?;
        if total > self.component.size {
            return Err(UpdateError::TooLong);
        }
        self.hasher.update(chunk);
        self.seen = total;
        Ok(())
    }

    /// The component ended: the size and the hash must be exactly the manifest's.
    pub fn finish(self) -> Result<(), UpdateError> {
        if self.seen != self.component.size {
            return Err(UpdateError::TooShort);
        }
        let digest: [u8; 32] = self.hasher.finalize().into();
        if !digests_equal(&digest, &self.component.sha256) {
            return Err(UpdateError::HashMismatch);
        }
        self.verifier.done += 1;
        Ok(())
    }
}
