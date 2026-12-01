// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The block layer (Phase 5, task 5.0): disks as [`BlockDevice`]s, the GUID Partition Table, and the
//! write guard **in the layer itself**: a write lands wholly inside one partition, never in the table or a gap, and never in a
//! partition that is never written or kept for the running system. There is no allow-list (ADR-0096): every other partition is
//! writable.
//!
//! It is pure: a disk is whatever implements [`BlockDevice`] (the virtio-blk driver, later NVMe), and
//! the tests run against a RAM disk ([`MemDisk`]). Details: `docs/developer/drivers/block-layer.md`.
//!
//! - [`device`]: the trait and the range checks every implementation shares.
//! - [`gpt`]: reading and validating the partition table (CRCs, overlaps, bounds).
//! - [`mbr`]: the classic MBR and the no-table layout, as the same kind of table.
//! - [`policy`]: a drive's identity and the remembered list of disks to mount by themselves (decision 414); [`lab`]: the partitions
//!   that are never written.
//! - [`claims`]: who writes a partition or a disk now (one writer per volume).
//! - [`guarded`]: [`GuardedDisk`], which refuses every write the guard does not let through, and
//!   [`PartitionView`], which bounds every access to one partition.
//! - [`cache`]: a write-back cache that checks a write when it is made and flushes in order.
//! - [`volname`]: readable names for volumes with no label; [`bootpart`]: another system's boot partition (decision 565).
//! - [`hibernate`]: the signature a hibernated Linux leaves on its swap partition (its volumes stay read-only).
//! - [`mem`]: [`MemDisk`], the RAM disk for tests.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod bootpart;
pub mod cache;
pub mod claims;
pub mod crc;
pub mod device;
pub mod error;
pub mod gpt;
pub mod guarded;
pub mod hibernate;
pub mod lab;
pub mod mbr;
pub mod mem;
pub mod policy;
pub mod volname;

pub use cache::WriteBackCache;
pub use device::BlockDevice;
pub use error::{BlockError, GptError, Refusal};
pub use gpt::{Guid, Partition, Table};
pub use guarded::{Granted, GuardedDisk, PartitionView};
pub use mbr::TableKind;
pub use mem::{DiskOp, MemDisk};
