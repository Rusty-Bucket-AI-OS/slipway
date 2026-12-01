// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The planner's settings, including the headroom another system always keeps.

use crate::units::{GIB, MIB};

/// Sizes and margins the planner works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Headroom is at least this many bytes ...
    pub headroom_min_bytes: u64,
    /// ... or this percent of the used space, whichever is more.
    pub headroom_percent: u64,
    /// The size of Rusty Bucket's own EFI partition. **1 GiB by default** (task t2-boot-1gib): the installer on a real machine sets it
    /// from the boot set (`kernel/src/installsvc/sizing.rs`, at least 1 GiB, room for two A/B slots of twice the set).
    pub esp_bytes: u64,
    /// The smallest an EFI partition can be and still start the computer.
    pub min_esp_bytes: u64,
    /// The least room Rusty Bucket's data partition may have.
    pub min_data_bytes: u64,
    /// Partitions start and end on multiples of this (1 MiB by default).
    pub align_bytes: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            headroom_min_bytes: 10 * GIB,
            headroom_percent: 20,
            esp_bytes: 1024 * MIB,
            min_esp_bytes: 100 * MIB,
            min_data_bytes: 16 * GIB,
            align_bytes: MIB,
        }
    }
}

impl Settings {
    /// What another system must keep free on top of what it uses: the larger of the minimum and
    /// the percentage of its used space.
    pub fn headroom_for(&self, used: u64) -> u64 {
        let pct = used.saturating_mul(self.headroom_percent) / 100;
        pct.max(self.headroom_min_bytes)
    }

    /// The smallest another system's partition may be shrunk to: used space plus headroom.
    pub fn keep_for(&self, used: u64) -> u64 {
        used.saturating_add(self.headroom_for(used))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headroom_is_the_larger_of_the_floor_and_the_percentage() {
        let s = Settings::default();
        assert_eq!(s.headroom_for(0), 10 * GIB);
        assert_eq!(s.headroom_for(20 * GIB), 10 * GIB);
        assert_eq!(s.headroom_for(100 * GIB), 20 * GIB);
        assert_eq!(s.keep_for(100 * GIB), 120 * GIB);
        assert_eq!(s.keep_for(u64::MAX), u64::MAX);
    }
}
