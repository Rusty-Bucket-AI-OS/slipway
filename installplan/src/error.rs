// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The planner's typed errors. Nothing here panics.

use alloc::string::String;
use core::fmt;

use rb_block::{BlockError, Guid};

/// Why a plan was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// No disk with that id.
    NoSuchDisk,
    /// The disk's partition table is damaged, so nothing is planned for it.
    DamagedTable(String),
    /// A partition on the protected list was asked for. `name` is only for the message.
    Protected {
        /// The partition's GUID.
        guid: Guid,
        /// Its slot in the table.
        index: u32,
        /// Its name on the disk.
        name: String,
    },
    /// A partition is protected by default (it holds a Linux file system) and was not picked.
    NotPicked {
        /// Its slot in the table.
        index: u32,
        /// Its name on the disk.
        name: String,
        /// What it holds, in words.
        holds: &'static str,
    },
    /// The disk holds a protected partition, so a plan that erases the whole disk is refused.
    DiskHasProtected {
        /// The protected partition's slot in the table.
        index: u32,
        /// Its name.
        name: String,
    },
    /// No partition with that GUID on the disk.
    NoSuchPartition(Guid),
    /// The same partition was picked twice.
    PickedTwice(Guid),
    /// This setup is not available on this disk (the reason is a sentence for a person).
    Unavailable(String),
    /// The Rusty Bucket size is outside what the slider allows.
    SizeOutOfRange {
        /// The smallest allowed.
        min: u64,
        /// The largest allowed.
        max: u64,
    },
    /// There is no free run of that size.
    NoRoom,
    /// A partition picked to be reused as the EFI partition is too small.
    EspTooSmall,
    /// Nothing for Rusty Bucket's data was chosen.
    NoDataTarget,
    /// The plan has a step that touches a protected partition (checked again before it runs).
    TouchesProtected(Guid),
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchDisk => f.write_str("there is no such disk"),
            Self::DamagedTable(why) => write!(f, "the disk's partition table is damaged: {why}"),
            Self::Protected { index, name, .. } => {
                write!(
                    f,
                    "partition {index} (\"{name}\") is protected and is never changed"
                )
            }
            Self::NotPicked { index, name, holds } => write!(
                f,
                "partition {index} (\"{name}\") holds {holds}, which is protected until you pick it in \"Choose partitions myself\""
            ),
            Self::DiskHasProtected { index, name } => write!(
                f,
                "this disk holds the protected partition {index} (\"{name}\"), so it cannot be erased"
            ),
            Self::NoSuchPartition(_) => f.write_str("there is no such partition on this disk"),
            Self::PickedTwice(_) => f.write_str("a partition was picked twice"),
            Self::Unavailable(why) => f.write_str(why),
            Self::SizeOutOfRange { min, max } => {
                write!(f, "the size must be between {min} and {max} bytes")
            }
            Self::NoRoom => f.write_str("there is no free space big enough"),
            Self::EspTooSmall => f.write_str("that partition is too small to start the computer"),
            Self::NoDataTarget => f.write_str("no place was chosen for Rusty Bucket's data"),
            Self::TouchesProtected(_) => f.write_str("a step touches a protected partition"),
        }
    }
}

/// Why a plan was not carried out on an image or disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// The plan itself touches a protected partition.
    Plan(PlanError),
    /// The disk is not the one the plan was made for (its table changed since).
    Stale(&'static str),
    /// The disk cannot hold a table of the planned shape.
    Geometry(&'static str),
    /// A write would land in a partition the plan does not touch. Nothing was written.
    Forbidden {
        /// First sector of the refused write.
        lba: u64,
    },
    /// The disk does not read back as planned.
    Verify(&'static str),
    /// The disk failed.
    Block(BlockError),
}

impl From<BlockError> for ApplyError {
    fn from(e: BlockError) -> Self {
        Self::Block(e)
    }
}

impl From<PlanError> for ApplyError {
    fn from(e: PlanError) -> Self {
        Self::Plan(e)
    }
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plan(e) => write!(f, "the plan is not safe: {e}"),
            Self::Stale(what) => write!(f, "the disk changed since the plan was made: {what}"),
            Self::Geometry(what) => write!(f, "the partition table cannot be written: {what}"),
            Self::Forbidden { lba } => {
                write!(
                    f,
                    "a write at sector {lba} would touch a partition the plan leaves alone"
                )
            }
            Self::Verify(what) => write!(f, "the disk does not read back as planned: {what}"),
            Self::Block(e) => write!(f, "the disk failed: {e}"),
        }
    }
}
