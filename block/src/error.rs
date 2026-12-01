// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The block layer's typed errors. Nothing here panics.

use core::fmt;

/// Why a write was refused by the layer (never by the device).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The device itself is read-only (a virtio-blk disk with the read-only feature).
    ReadOnlyDevice,
    /// The write lands in no partition: the partition table itself, a gap, or a disk whose table
    /// could not be read. Only partitions are written (the table only by an install's grant).
    Unpartitioned,
    /// The write touches a partition kept for the running system (its own boot partition, the boot stick's own log partition and save area), which
    /// only its owner writes. `partition` is its GPT slot number (counted from 1).
    Kept {
        /// The partition's slot number in the table.
        partition: u32,
    },
    /// The write touches a partition that is never written (an install stick's `RB-PROVISIONS`, [`crate::lab`]).
    Protected {
        /// The partition's slot number in the table.
        partition: u32,
    },
    /// The write starts in a partition but leaves it (it spans two partitions, or runs into a gap).
    Straddles,
    /// The write is outside the sector runs an install was granted (see [`crate::GuardedDisk::granted`]).
    OutsideGrant,
    /// The partition table was already written once in this install (decision 419: the table is written once, after the person confirms
    /// the plan, then read back).
    TableWrittenOnce,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnlyDevice => f.write_str("the device is read-only"),
            Self::Unpartitioned => f.write_str(
                "the blocks are in no partition (the table, a gap, or an unreadable table)",
            ),
            Self::Kept { partition } => write!(
                f,
                "partition {partition} is the running system's own (its boot partition, or the stick's log partition): only the system itself writes it"
            ),
            Self::Protected { partition } => write!(
                f,
                "partition {partition} is protected (an install stick's RB-PROVISIONS partition is never written)"
            ),
            Self::Straddles => f.write_str("the write leaves the partition it starts in"),
            Self::OutsideGrant => {
                f.write_str("the write is outside the blocks the install was granted")
            }
            Self::TableWrittenOnce => f.write_str(
                "the partition table was already written once in this install; it is written once, then read back",
            ),
        }
    }
}

/// What can go wrong with a block access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockError {
    /// The blocks are outside the device or partition.
    OutOfRange,
    /// The buffer is empty or not a whole number of sectors.
    BadLength,
    /// The layer refused the write (see [`Refusal`]).
    WriteRefused(Refusal),
    /// There is no such partition.
    NoSuchPartition,
    /// The device failed.
    Device(&'static str),
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange => f.write_str("outside the device"),
            Self::BadLength => f.write_str("not a whole number of sectors"),
            Self::WriteRefused(why) => write!(f, "write refused: {why}"),
            Self::NoSuchPartition => f.write_str("no such partition"),
            Self::Device(what) => write!(f, "device error: {what}"),
        }
    }
}

/// Why a GUID Partition Table was not accepted. A disk with such a table is read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GptError {
    /// The sector size is not a power of two of at least 512.
    BadSectorSize,
    /// The disk is too small to hold a table.
    ShortDisk,
    /// A block could not be read.
    Read(BlockError),
    /// The header block has no `EFI PART` signature.
    NoSignature,
    /// The header size field is out of range.
    BadHeaderSize,
    /// The header's CRC-32 does not match.
    HeaderCrc,
    /// The header does not say it is at block 1.
    BadHeaderLocation,
    /// The first and last usable blocks are inverted or outside the disk.
    BadUsableRange,
    /// The entry count, entry size or entry array location is out of range.
    BadEntryGeometry,
    /// The entry array runs past the end of the disk.
    EntryArrayOutOfDisk,
    /// The entry array lies inside the usable range: a write to a partition there would rewrite the
    /// partition table itself.
    EntryArrayInsideUsable,
    /// The entry array's CRC-32 does not match.
    EntriesCrc,
    /// An entry's last block is before its first.
    EntryInverted {
        /// The entry's slot number (from 1).
        index: u32,
    },
    /// An entry lies outside the header's usable range.
    EntryOutsideUsable {
        /// The entry's slot number (from 1).
        index: u32,
    },
    /// Two entries share blocks.
    Overlap {
        /// The earlier entry's slot number.
        a: u32,
        /// The later entry's slot number.
        b: u32,
    },
    /// Two entries have the same unique GUID.
    DuplicateGuid {
        /// The later entry's slot number.
        index: u32,
    },
}

impl GptError {
    /// Whether the disk simply has no GUID Partition Table (a legacy MBR disk, or one with no table
    /// at all), as opposed to having one that is damaged. A protective MBR followed by a GPT is not
    /// this case: the reader looks at block 1 and ignores block 0.
    pub const fn is_absent(&self) -> bool {
        matches!(self, Self::NoSignature)
    }

    /// One line for a person, accurate about which case it is: "no GPT (legacy MBR or
    /// unpartitioned)" for a disk with no table, "GPT damaged: reason" for a table that failed a
    /// check, and a plain statement when the disk cannot hold or be read for a table at all.
    pub fn explain(&self) -> alloc::string::String {
        use alloc::format;
        match self {
            Self::NoSignature => "no GPT (legacy MBR or unpartitioned)".into(),
            Self::ShortDisk => "disk too small for a partition table".into(),
            Self::BadSectorSize => "unusable sector size, no partition table read".into(),
            Self::Read(e) => format!("partition table could not be read: {e}"),
            Self::BadHeaderSize => "GPT damaged: header size out of range".into(),
            Self::HeaderCrc => "GPT damaged: header checksum (CRC) mismatch".into(),
            Self::BadHeaderLocation => "GPT damaged: header is not at block 1".into(),
            Self::BadUsableRange => "GPT damaged: usable range is wrong".into(),
            Self::BadEntryGeometry => "GPT damaged: entry count or size out of range".into(),
            Self::EntryArrayOutOfDisk => {
                "GPT damaged: entry array runs past the end of the disk (truncated?)".into()
            }
            Self::EntryArrayInsideUsable => {
                "GPT damaged: the entry array lies inside the usable range".into()
            }
            Self::EntriesCrc => "GPT damaged: entry array checksum (CRC) mismatch".into(),
            Self::EntryInverted { index } => {
                format!("GPT damaged: entry {index} ends before it starts")
            }
            Self::EntryOutsideUsable { index } => {
                format!("GPT damaged: entry {index} lies outside the usable range")
            }
            Self::Overlap { a, b } => format!("GPT damaged: entries {a} and {b} overlap"),
            Self::DuplicateGuid { index } => format!("GPT damaged: entry {index} repeats a GUID"),
        }
    }
}

impl fmt::Display for GptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadSectorSize => f.write_str("unusable sector size"),
            Self::ShortDisk => f.write_str("disk too small for a GPT"),
            Self::Read(e) => write!(f, "cannot read the table: {e}"),
            Self::NoSignature => f.write_str("no GPT signature"),
            Self::BadHeaderSize => f.write_str("GPT header size out of range"),
            Self::HeaderCrc => f.write_str("GPT header CRC mismatch"),
            Self::BadHeaderLocation => f.write_str("GPT header is not at block 1"),
            Self::BadUsableRange => f.write_str("GPT usable range is wrong"),
            Self::BadEntryGeometry => f.write_str("GPT entry count or size out of range"),
            Self::EntryArrayOutOfDisk => f.write_str("GPT entry array runs past the disk"),
            Self::EntryArrayInsideUsable => {
                f.write_str("GPT entry array lies inside the usable range")
            }
            Self::EntriesCrc => f.write_str("GPT entry array CRC mismatch"),
            Self::EntryInverted { index } => write!(f, "GPT entry {index} ends before it starts"),
            Self::EntryOutsideUsable { index } => {
                write!(f, "GPT entry {index} lies outside the usable range")
            }
            Self::Overlap { a, b } => write!(f, "GPT entries {a} and {b} overlap"),
            Self::DuplicateGuid { index } => write!(f, "GPT entry {index} repeats a GUID"),
        }
    }
}
