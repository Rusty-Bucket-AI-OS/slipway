// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Each written stick its own identity** (AUD-2026-11-15-191). Every image carries the same disk and partition GUIDs, and the
//! kernel knows the stick it started from by its disk GUID: two sticks written from one image cannot be told apart. The writer
//! gives each stick new GUIDs (what `sgdisk -G` does), the disk's and every partition's, made from a fresh seed; the partition
//! types, places and names stay as the image has them.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use rb_block::Guid;
use sha2::{Digest, Sha256};

/// A seed for one stick's GUIDs, from the operating system's randomness (each `RandomState` is keyed from it) mixed with the time.
pub fn fresh_seed() -> [u8; 32] {
    let mut sha = Sha256::new();
    for i in 0u64..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        sha.update(h.finish().to_le_bytes());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    sha.update(now.to_le_bytes());
    sha.finalize().into()
}

/// GUID number `n` of the stick whose seed is `seed` (0 is the disk's; a partition's is its slot): a random (version 4) GUID, as it
/// lies on a disk.
pub fn guid(seed: &[u8; 32], n: u32) -> Guid {
    let mut sha = Sha256::new();
    sha.update(seed);
    sha.update(n.to_le_bytes());
    let digest = sha.finalize();
    let mut g = [0u8; 16];
    g.copy_from_slice(&digest[..16]);
    // The version (4) in the high nibble of the third field (little-endian on disk), the RFC 4122 variant in the fourth.
    g[7] = (g[7] & 0x0f) | 0x40;
    g[8] = (g[8] & 0x3f) | 0x80;
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_seeds_give_two_identities_and_one_seed_the_same() {
        let (a, b) = (fresh_seed(), fresh_seed());
        assert_ne!(a, b, "two sticks never share an identity");
        assert_eq!(guid(&a, 0), guid(&a, 0));
        assert_ne!(guid(&a, 0), guid(&a, 1));
        assert_ne!(guid(&a, 0), guid(&b, 0));
        let g = guid(&a, 3);
        assert_eq!(g[7] >> 4, 4, "version 4");
        assert_eq!(g[8] >> 6, 0b10, "RFC 4122 variant");
    }
}
