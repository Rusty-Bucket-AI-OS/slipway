// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading a disk into the planner's model, with `rb-block`: the validated GUID Partition Table,
//! then what each partition holds, from its type GUID and the few bytes that name a file system.
//! Reads only; nothing is ever written here.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use rb_block::{BlockDevice, Table};

use crate::disk::{Content, Disk, EfiOwner, Layout, Part};
use crate::ids;

/// What only a file system driver can say. The installer fills this in with the real drivers; the
/// default answers "don't know", which the planner treats as full and as not Windows'.
pub trait Probe {
    /// Bytes in use on the volume, if it can be read.
    fn used_bytes(&mut self, _dev: &mut dyn BlockDevice, _part: &Part) -> Option<u64> {
        None
    }

    /// Whose boot files an EFI partition holds.
    fn efi_owner(&mut self, _dev: &mut dyn BlockDevice, _part: &Part) -> EfiOwner {
        EfiOwner::Unknown
    }

    /// Whether a Rusty Bucket data partition (`RB-DATA`) is one a finished install left (AUD-2026-11-15-147): an encrypted volume
    /// whose header holds a well-formed vault, or a plain BucketFS holding the vault or the first-boot file. One that is not is
    /// [`Content::RustyBucketUnfinished`], and "Re-install, keep my data" is not offered on it. A probe that cannot look inside
    /// (the census, `NoProbe`) answers yes: only the installer's own probe decides what it offers.
    fn rb_data_finished(&mut self, _dev: &mut dyn BlockDevice, _part: &Part) -> bool {
        true
    }
}

/// A probe that knows nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoProbe;

impl Probe for NoProbe {}

/// `len` bytes at `offset` inside the partition starting at `first`, or `None` if they are not
/// inside the partition or cannot be read.
fn peek(
    dev: &mut dyn BlockDevice,
    first: u64,
    sectors: u64,
    offset: u64,
    len: u64,
) -> Option<Vec<u8>> {
    let ss = u64::from(dev.sector_size());
    let from = offset / ss;
    let to = (offset + len).div_ceil(ss);
    if to > sectors {
        return None;
    }
    let mut buf = vec![0u8; ((to - from) * ss) as usize];
    dev.read(first + from, &mut buf).ok()?;
    let at = (offset - from * ss) as usize;
    Some(buf[at..at + len as usize].to_vec())
}

fn is_ntfs(dev: &mut dyn BlockDevice, first: u64, sectors: u64) -> bool {
    peek(dev, first, sectors, 3, 8).is_some_and(|b| b == b"NTFS    ")
}

fn linux_kind(dev: &mut dyn BlockDevice, first: u64, sectors: u64) -> Content {
    if peek(dev, first, sectors, 1080, 2).is_some_and(|b| b == [0x53, 0xef]) {
        Content::LinuxExt4
    } else if peek(dev, first, sectors, 65536 + 64, 8).is_some_and(|b| b == b"_BHRfS_M") {
        Content::LinuxBtrfs
    } else {
        Content::LinuxOther
    }
}

fn classify(dev: &mut dyn BlockDevice, probe: &mut dyn Probe, p: &rb_block::Partition) -> Part {
    let sectors = p.last - p.first + 1;
    let t = p.type_guid;
    let mut part = Part {
        index: p.index,
        type_guid: t,
        guid: p.guid,
        first: p.first,
        last: p.last,
        name: p.name.clone(),
        content: Content::Unknown,
        used_bytes: None,
    };
    part.content = if t == ids::ESP {
        Content::Efi(probe.efi_owner(dev, &part))
    } else if t == ids::MS_BASIC_DATA {
        if is_ntfs(dev, p.first, sectors) {
            Content::WindowsNtfs
        } else {
            Content::Unknown
        }
    } else if t == ids::MS_RESERVED {
        Content::MsReserved
    } else if t == ids::WIN_RECOVERY {
        Content::WindowsRecovery
    } else if t == ids::LINUX_FS || ids::LINUX_OTHER_TYPES.contains(&t) {
        linux_kind(dev, p.first, sectors)
    } else if t == ids::LINUX_SWAP {
        Content::LinuxSwap
    } else if t == ids::RB_DATA {
        if probe.rb_data_finished(dev, &part) {
            Content::RustyBucketData
        } else {
            Content::RustyBucketUnfinished
        }
    } else {
        Content::Unknown
    };
    if matches!(
        part.content,
        Content::WindowsNtfs | Content::LinuxExt4 | Content::LinuxBtrfs
    ) {
        part.used_bytes = probe.used_bytes(dev, &part);
    }
    part
}

fn first_sectors_blank(dev: &mut dyn BlockDevice) -> bool {
    let ss = dev.sector_size() as usize;
    let n = dev.sector_count().min(2) as usize;
    let mut buf = vec![0u8; ss * n.max(1)];
    n > 0 && dev.read(0, &mut buf).is_ok() && buf.iter().all(|b| *b == 0)
}

/// Reads one disk. A table that fails any of the block layer's checks is `Damaged` (with the
/// reason in plain words), never guessed at.
pub fn read_disk(id: &str, model: &str, dev: &mut dyn BlockDevice, probe: &mut dyn Probe) -> Disk {
    // A primary table a power cut left damaged, with the backup at the end of the disk whole, is read as the backup says and marked `CutShort`:
    // the person sees the partitions that are really there and is offered the repair of the primary from the backup before anything is planned.
    let (table, from_backup) = match Table::read(dev) {
        Err(e) if !e.is_absent() => match Table::read_backup(dev) {
            Ok(backup) => (Ok(backup), true),
            Err(_) => (Err(e), false),
        },
        other => (other, false),
    };
    let layout = match table {
        Ok(table) => {
            let partitions = table
                .partitions
                .iter()
                .map(|p| classify(dev, probe, p))
                .collect();
            if from_backup {
                Layout::CutShort {
                    disk_guid: table.disk_guid,
                    partitions,
                }
            } else {
                Layout::Gpt {
                    disk_guid: table.disk_guid,
                    partitions,
                }
            }
        }
        // Empty only when the first sectors are blank, no backup table is at the end and nothing is written straight on the disk
        // (AUD-2026-11-15-145): an ext4 or btrfs volume made on the whole disk, or a table whose primary was zeroed, is not empty.
        Err(e) if e.is_absent() => {
            if first_sectors_blank(dev)
                && Table::read_backup(dev).is_err()
                && crate::signature::found(dev).is_none()
            {
                Layout::Empty
            } else {
                Layout::Unrecognized
            }
        }
        Err(e) => Layout::Damaged(e.explain()),
    };
    Disk {
        id: String::from(id),
        model: String::from(model),
        sector_size: dev.sector_size(),
        sectors: dev.sector_count(),
        layout,
    }
}
