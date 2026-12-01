// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Block-level deltas between two versions of a component, as a **versioned** binary format
//! ([ADR-0048](../../docs/adr/0048-every-saved-format-versioned.md)), and the builder that makes one.
//!
//! ```text
//! 0   "RBDL"   4  version (u16, 1)   6  zero (u16)   8  block size (u32)
//! 12  new length (u64)   20  base length (u64)   28  operation count (u32)
//! 32  operations, each: tag u8, then
//!       1 Copy:  first base block (u32), number of blocks (u32)   (a whole block each; the base's
//!                 last block may be short)
//!       2 Data:  length (u32), then that many bytes
//! ```
//!
//! Integers are little-endian. The delta says how to build the new component from the old one; it
//! carries no trust of its own. [`crate::patch::Patcher`] checks every block it produces against the
//! block map, which the signed manifest vouches for ([`crate::delta_entry`]).
//!
//! [`diff`] is the builder (the release tool and the tests): it matches each block of the new
//! component with a block of the old one by SHA-256 and copies those, sending only the others. It
//! finds blocks that stayed where they are or moved by whole blocks, not bytes that shifted inside a
//! block, which is the usual shape of a changed executable's unchanged parts.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use sha2::{Digest, Sha256};

/// The size of the header.
pub const HEADER_LEN: usize = 32;
/// The format version this build writes and reads.
pub const VERSION: u16 = 1;
pub(crate) const MAGIC: [u8; 4] = *b"RBDL";
/// Operation tag: copy whole blocks of the old component.
pub const OP_COPY: u8 = 1;
/// Operation tag: bytes follow.
pub const OP_DATA: u8 = 2;

/// A delta and the block map to go with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    /// The delta file (`<name>.delta`).
    pub delta: Vec<u8>,
    /// The block map of the new component (`<name>.blocks`): the SHA-256 of every block.
    pub blocks: Vec<u8>,
}

fn blocks_of(data: &[u8], block: usize) -> impl Iterator<Item = &[u8]> {
    data.chunks(block)
}

/// The block map of `data`: the SHA-256 of each block of `block` bytes (the last may be short).
pub fn block_map(data: &[u8], block: usize) -> Vec<u8> {
    blocks_of(data, block).flat_map(Sha256::digest).collect()
}

/// Builds the delta that turns `base` into `new` in blocks of `block` bytes (a power of two from 512
/// to 1 MiB; anything else is a bug in the caller and gives an empty delta).
pub fn diff(base: &[u8], new: &[u8], block: usize) -> Built {
    let blocks = block_map(new, block);
    if !block.is_power_of_two() || !(512..=1 << 20).contains(&block) || new.is_empty() {
        return Built {
            delta: Vec::new(),
            blocks,
        };
    }
    // Where each distinct base block first appears.
    let mut index: BTreeMap<(usize, [u8; 32]), u32> = BTreeMap::new();
    for (i, b) in blocks_of(base, block).enumerate() {
        index
            .entry((b.len(), Sha256::digest(b).into()))
            .or_insert(i as u32);
    }
    enum Op<'a> {
        Copy(u32, u32),
        Data(&'a [u8]),
    }
    let mut ops: Vec<Op<'_>> = Vec::new();
    let mut at = 0;
    for b in blocks_of(new, block) {
        let hit = index.get(&(b.len(), Sha256::digest(b).into())).copied();
        match (hit, ops.last_mut()) {
            (Some(i), Some(Op::Copy(start, n))) if *start + *n == i => *n += 1,
            (Some(i), _) => ops.push(Op::Copy(i, 1)),
            (None, Some(Op::Data(d))) => {
                // Extend the data run (it is a slice of `new`, so just widen it).
                let from = at - d.len();
                *d = &new[from..at + b.len()];
            }
            (None, _) => ops.push(Op::Data(b)),
        }
        at += b.len();
    }
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&(block as u32).to_le_bytes());
    out.extend_from_slice(&(new.len() as u64).to_le_bytes());
    out.extend_from_slice(&(base.len() as u64).to_le_bytes());
    out.extend_from_slice(&(ops.len() as u32).to_le_bytes());
    for op in &ops {
        match op {
            Op::Copy(start, n) => {
                out.push(OP_COPY);
                out.extend_from_slice(&start.to_le_bytes());
                out.extend_from_slice(&n.to_le_bytes());
            }
            Op::Data(d) => {
                out.push(OP_DATA);
                out.extend_from_slice(&(d.len() as u32).to_le_bytes());
                out.extend_from_slice(d);
            }
        }
    }
    Built { delta: out, blocks }
}
