// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the planner knows about a machine's disks: sizes, partition tables, and what each partition
//! holds. A `Disk` is plain data; [`crate::scan`] fills it in from a `BlockDevice`, and tests build
//! it directly.

use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::ids;

/// Whose boot files an EFI partition holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EfiOwner {
    /// Windows' boot manager.
    Windows,
    /// A Linux boot loader.
    Linux,
    /// Rusty Bucket's own.
    RustyBucket,
    /// Not looked at, or not recognized. Such a partition is never erased by a one-click setup.
    Unknown,
}

/// What a partition holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// An EFI System Partition.
    Efi(EfiOwner),
    /// Windows' NTFS volume.
    WindowsNtfs,
    /// Windows recovery.
    WindowsRecovery,
    /// Microsoft reserved.
    MsReserved,
    /// A Linux ext4 volume.
    LinuxExt4,
    /// A Linux btrfs volume.
    LinuxBtrfs,
    /// Linux data in another file system (xfs, f2fs, ...).
    LinuxOther,
    /// Linux swap.
    LinuxSwap,
    /// Rusty Bucket's data (BucketFS).
    RustyBucketData,
    /// A Rusty Bucket data partition no finished install left (AUD-2026-11-15-147): no vault in its header, or no vault and no
    /// first-boot file in its BucketFS ([`crate::Probe::rb_data_finished`]). Only "Wipe and install" is offered on it.
    RustyBucketUnfinished,
    /// Something else, or unreadable.
    Unknown,
}

impl Content {
    /// Part of a Windows install.
    pub const fn is_windows(self) -> bool {
        matches!(
            self,
            Self::WindowsNtfs | Self::WindowsRecovery | Self::MsReserved
        )
    }

    /// Part of a Linux install.
    pub const fn is_linux(self) -> bool {
        matches!(
            self,
            Self::LinuxExt4 | Self::LinuxBtrfs | Self::LinuxOther | Self::LinuxSwap
        )
    }

    /// A Rusty Bucket data partition, finished or not.
    pub const fn is_rusty_bucket_data(self) -> bool {
        matches!(self, Self::RustyBucketData | Self::RustyBucketUnfinished)
    }

    /// A short name for a person.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Efi(EfiOwner::Windows) => "Windows boot partition",
            Self::Efi(EfiOwner::Linux) => "Linux boot partition",
            Self::Efi(EfiOwner::RustyBucket) => "Rusty Bucket boot partition",
            Self::Efi(EfiOwner::Unknown) => "boot partition",
            Self::WindowsNtfs => "Windows",
            Self::WindowsRecovery => "Windows recovery",
            Self::MsReserved => "Windows reserved space",
            Self::LinuxExt4 => "Linux (ext4)",
            Self::LinuxBtrfs => "Linux (btrfs)",
            Self::LinuxOther => "Linux",
            Self::LinuxSwap => "Linux swap",
            Self::RustyBucketData => "Rusty Bucket",
            Self::RustyBucketUnfinished => "Rusty Bucket (an install that did not finish)",
            Self::Unknown => "unknown data",
        }
    }
}

/// A stretch of sectors, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// First sector.
    pub first: u64,
    /// Last sector.
    pub last: u64,
}

impl Run {
    /// How many sectors.
    pub const fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }
}

/// One partition, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Slot in the table, counted from 1.
    pub index: u32,
    /// Partition type GUID.
    pub type_guid: Guid,
    /// Unique GUID.
    pub guid: Guid,
    /// First sector.
    pub first: u64,
    /// Last sector (included).
    pub last: u64,
    /// The name in the table.
    pub name: String,
    /// What it holds.
    pub content: Content,
    /// Bytes in use, when the file system could be read; `None` is treated as full.
    pub used_bytes: Option<u64>,
}

impl Part {
    /// How many sectors.
    pub fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }

    /// The range.
    pub fn run(&self) -> Run {
        Run {
            first: self.first,
            last: self.last,
        }
    }
}

/// The partition table of a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    /// Nothing on it: the first sectors are all zeros.
    Empty,
    /// No GUID Partition Table, but not empty (an old MBR disk, or something else). It may hold
    /// data we cannot see, so erasing it is treated as a loss.
    Unrecognized,
    /// A GUID Partition Table.
    Gpt {
        /// The disk's GUID.
        disk_guid: Guid,
        /// The partitions, in slot order.
        partitions: Vec<Part>,
    },
    /// A table that failed its checks: nothing is planned for the disk (the sentence says why).
    Damaged(String),
    /// The primary table is damaged but its backup copy at the end of the disk is intact (a power cut during an earlier table write). The
    /// partitions are the backup's. Nothing is planned until the person has the primary rebuilt from the backup ([`CUT_SHORT`]).
    CutShort {
        /// The disk's GUID.
        disk_guid: Guid,
        /// The partitions, as the backup lists them.
        partitions: Vec<Part>,
    },
}

/// What the installer says about a disk in the [`Layout::CutShort`] state.
/// (It names no cause it cannot know, and points at the list drawn, which is the backup's: AUD-2026-11-15-163.)
pub const CUT_SHORT: &str = "The first copy of this disk's partition table is damaged. The backup copy at the end of the disk is whole and lists the partitions shown here; Repair copies it over the first copy.";

/// One disk of the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// A stable name the plan refers to (`nvme0`).
    pub id: String,
    /// What the disk calls itself.
    pub model: String,
    /// Bytes per sector.
    pub sector_size: u32,
    /// Sectors on the disk.
    pub sectors: u64,
    /// The table.
    pub layout: Layout,
}

/// Sectors one 128-entry table takes.
fn table_sectors(sector_size: u32) -> u64 {
    (128u64 * 128).div_ceil(u64::from(sector_size))
}

impl Disk {
    /// The sectors partitions may use (the standard 128-entry table at both ends), or `None` if the
    /// disk is too small to hold a table.
    pub fn usable(&self) -> Option<Run> {
        let t = table_sectors(self.sector_size);
        let first = 2 + t;
        let last = self.sectors.checked_sub(2 + t)?;
        (first <= last).then_some(Run { first, last })
    }

    /// The partitions (none for a disk without a readable table).
    pub fn partitions(&self) -> &[Part] {
        match &self.layout {
            Layout::Gpt { partitions, .. } | Layout::CutShort { partitions, .. } => partitions,
            _ => &[],
        }
    }

    /// Size in bytes.
    pub fn bytes(&self) -> u64 {
        self.sectors.saturating_mul(u64::from(self.sector_size))
    }

    /// The unused stretches, in order, shrunk inward to `align` sectors at both ends. Empty for a
    /// disk with a damaged table.
    pub fn free_runs(&self, align: u64) -> Vec<Run> {
        let (Some(usable), false) = (
            self.usable(),
            matches!(self.layout, Layout::Damaged(_) | Layout::CutShort { .. }),
        ) else {
            return Vec::new();
        };
        let mut taken: Vec<Run> = self.partitions().iter().map(Part::run).collect();
        taken.sort_by_key(|r| r.first);
        let mut gaps = Vec::new();
        let mut next = usable.first;
        for r in taken {
            if r.first > next {
                gaps.push(Run {
                    first: next,
                    last: r.first - 1,
                });
            }
            next = next.max(r.last.saturating_add(1));
        }
        if next <= usable.last {
            gaps.push(Run {
                first: next,
                last: usable.last,
            });
        }
        gaps.into_iter()
            .filter_map(|g| align_run(g, align))
            .collect()
    }

    /// Whether any partition holds a Windows install.
    pub fn has_windows(&self) -> bool {
        self.partitions()
            .iter()
            .any(|p| p.content == Content::WindowsNtfs)
    }

    /// Whether any partition holds a Linux install.
    pub fn has_linux(&self) -> bool {
        self.partitions().iter().any(|p| p.content.is_linux())
    }

    /// Whether Rusty Bucket's own data is already here.
    pub fn has_rusty_bucket(&self) -> bool {
        self.partitions()
            .iter()
            .any(|p| p.content.is_rusty_bucket_data())
    }
}

/// `run` moved inward so it starts and ends on multiples of `align` sectors (an end is the last
/// sector of an aligned block). `None` if nothing is left.
pub fn align_run(run: Run, align: u64) -> Option<Run> {
    let align = align.max(1);
    let first = run.first.div_ceil(align).checked_mul(align)?;
    let end = run.last.saturating_add(1) / align * align;
    (end > first).then(|| Run {
        first,
        last: end - 1,
    })
}

/// The type GUID a new partition of this kind gets.
pub fn type_guid_of(esp: bool) -> Guid {
    if esp { ids::ESP } else { ids::RB_DATA }
}
