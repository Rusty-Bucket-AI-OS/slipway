// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam for shrinking another system's partition, the riskiest step in the whole OS. No backend
//! exists yet (it will be that file system's own proven tool in the driver VM, or our own resize code
//! once it has passed its power-cut tests), so today's plans use free space or a whole disk.

use crate::disk::{Disk, Part};

/// Something that can say whether it can shrink a partition safely.
pub trait ResizeBackend {
    /// The smallest size in bytes this backend can safely shrink `part` to, or `None` if it cannot
    /// (or will not) shrink it at all. The planner never goes below this **or** below the
    /// partition's used space plus headroom, whichever is larger.
    fn shrink_floor(&self, disk: &Disk, part: &Part) -> Option<u64>;
}

/// The backend that exists today: it can shrink nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoResize;

impl ResizeBackend for NoResize {
    fn shrink_floor(&self, _disk: &Disk, _part: &Part) -> Option<u64> {
        None
    }
}
