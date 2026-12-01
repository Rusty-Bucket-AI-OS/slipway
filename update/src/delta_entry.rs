// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `delta` lines of a version 2 manifest: how to build one component of the new image from the
//! same component of the version that is installed, block by block.
//!
//! ```text
//! delta kernel 4096 0 5000 <base sha256> 812 <delta sha256> <blockmap sha256>
//! ```
//!
//! The fields after the component name are the block size, where the old component starts in the
//! active slot and how long it is, the SHA-256 of the old component (so a delta is only used on exactly
//! the image it was made for), the size and SHA-256 of the delta file (`<name>.delta`), and the SHA-256
//! of the block map (`<name>.blocks`: the SHA-256 of every block of the new component, 32 bytes each).
//! All of them are covered by the manifest's signature, so every block that is written can be checked
//! against signed data.

use alloc::string::{String, ToString};

use crate::error::UpdateError;
use crate::manifest::{Component, hex, number, unhex32};

/// The smallest block size.
pub const MIN_BLOCK: u32 = 512;
/// The largest block size.
pub const MAX_BLOCK: u32 = 1 << 20;
/// The largest delta file.
pub const MAX_DELTA_SIZE: u64 = 1 << 32;

/// A delta for one component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeltaEntry {
    /// The component it builds.
    pub component: String,
    /// The block size (a power of two from [`MIN_BLOCK`] to [`MAX_BLOCK`]).
    pub block_size: u32,
    /// Where the old component starts in the active slot.
    pub base_offset: u64,
    /// The old component's size.
    pub base_size: u64,
    /// The old component's SHA-256.
    pub base_sha256: [u8; 32],
    /// The delta file's size.
    pub delta_size: u64,
    /// The delta file's SHA-256.
    pub delta_sha256: [u8; 32],
    /// The block map's SHA-256.
    pub blocks_sha256: [u8; 32],
}

impl DeltaEntry {
    /// The size of the block map for a component of `size` bytes: 32 bytes per block.
    pub fn blocks_len(&self, size: u64) -> u64 {
        size.div_ceil(u64::from(self.block_size)) * 32
    }

    /// Reads one `delta` line (without its newline) for the components already read.
    pub(crate) fn parse(
        line: &str,
        n: usize,
        components: &[Component],
    ) -> Result<Self, UpdateError> {
        let bad = UpdateError::BadLine(
            n,
            "delta name block base-offset base-size base-sha delta-size delta-sha blocks-sha",
        );
        let rest = line.strip_prefix("delta ").ok_or_else(|| bad.clone())?;
        let f: alloc::vec::Vec<&str> = rest.split(' ').collect();
        let [
            name,
            block,
            offset,
            base_size,
            base_sha,
            delta_size,
            delta_sha,
            blocks_sha,
        ] = f[..]
        else {
            return Err(bad);
        };
        let component = components
            .iter()
            .find(|c| c.name == name)
            .ok_or_else(|| bad.clone())?;
        let block_size = number(block)
            .and_then(|b| u32::try_from(b).ok())
            .filter(|b| b.is_power_of_two() && (MIN_BLOCK..=MAX_BLOCK).contains(b))
            .ok_or_else(|| bad.clone())?;
        let entry = Self {
            component: name.to_string(),
            block_size,
            base_offset: number(offset).ok_or_else(|| bad.clone())?,
            base_size: number(base_size)
                .filter(|s| *s >= 1)
                .ok_or_else(|| bad.clone())?,
            base_sha256: unhex32(base_sha).ok_or_else(|| bad.clone())?,
            delta_size: number(delta_size)
                .filter(|s| (1..=MAX_DELTA_SIZE).contains(s))
                .ok_or_else(|| bad.clone())?,
            delta_sha256: unhex32(delta_sha).ok_or_else(|| bad.clone())?,
            blocks_sha256: unhex32(blocks_sha).ok_or_else(|| bad.clone())?,
        };
        if entry.base_offset.checked_add(entry.base_size).is_none()
            || entry.blocks_len(component.size) > u64::from(u32::MAX)
        {
            return Err(bad);
        }
        Ok(entry)
    }

    pub(crate) fn write(&self) -> String {
        alloc::format!(
            "delta {} {} {} {} {} {} {} {}\n",
            self.component,
            self.block_size,
            self.base_offset,
            self.base_size,
            hex(&self.base_sha256),
            self.delta_size,
            hex(&self.delta_sha256),
            hex(&self.blocks_sha256)
        )
    }
}
