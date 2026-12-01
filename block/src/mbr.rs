// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The partition tables sticks and cards have that are not a GPT: the classic **MBR** (four primary entries) and the
//! **no table at all** layout where one file system fills the whole device (a "superfloppy", what most sticks and every
//! camera card are formatted as; FAT and exFAT by their boot sector, ext2/3/4 and btrfs by their superblock).
//!
//! Both are turned into the same [`Table`] a GPT gives, so the write guard, the partition views and the mount path need no
//! special case. What a GPT carries and these do not is made up from what the disk does hold:
//!
//! - **The unique GUID** of an MBR partition is `"RBMBR"`, the disk signature (4 bytes), the first block (4 bytes) and
//!   zeros: it follows the partition by where it is on the disk, not by the order of the entries,
//!   so a table whose entries are reordered keeps the same ids. A whole-device volume's is `"RBFLAT"`, the volume's serial
//!   number (4 bytes) and its size in blocks (6 bytes).
//! - **The type GUID** is the MBR type byte in byte 0 and zeros after; the attributes are the status byte.
//!
//! Not done: logical drives inside an extended partition (an extended entry is skipped, like the protective entry of a GPT
//! disk), and CHS addressing (only the LBA fields are read). A table that lies (an entry outside the disk, two entries
//! sharing blocks) is **refused as a whole**, like a damaged GPT: the disk then has no partitions and is read-only.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::device::BlockDevice;
use crate::gpt::{Guid, Partition, Table};

/// Which kind of table a [`Table`] was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableKind {
    /// No table was read (a disk whose table was refused, or a made-up empty one).
    #[default]
    None,
    /// A GUID Partition Table.
    Gpt,
    /// A classic MBR.
    Mbr,
    /// No table: one volume fills the device.
    Whole,
}

impl TableKind {
    /// A word for the person.
    pub const fn word(self) -> &'static str {
        match self {
            Self::None => "no table",
            Self::Gpt => "GPT",
            Self::Mbr => "MBR",
            Self::Whole => "no partition table (one volume fills the device)",
        }
    }
}

/// The MBR types that are not file systems: empty, the protective entry of a GPT disk and the EFI System entry some tools
/// write, and the three kinds of extended partition (their logical drives are not read).
const SKIPPED: [u8; 6] = [0x00, 0xEE, 0xEF, 0x05, 0x0F, 0x85];

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// The GUID an MBR partition is known by.
pub fn mbr_guid(signature: u32, first: u32) -> Guid {
    let mut g = [0u8; 16];
    g[..5].copy_from_slice(b"RBMBR");
    g[5..9].copy_from_slice(&signature.to_le_bytes());
    g[9..13].copy_from_slice(&first.to_le_bytes());
    g
}

/// The GUID a whole-device volume is known by.
pub fn flat_guid(serial: u32, sectors: u64) -> Guid {
    let mut g = [0u8; 16];
    g[..6].copy_from_slice(b"RBFLAT");
    g[6..10].copy_from_slice(&serial.to_le_bytes());
    g[10..16].copy_from_slice(&sectors.to_le_bytes()[..6]);
    g
}

fn first_sector<D: BlockDevice + ?Sized>(dev: &mut D) -> Option<Vec<u8>> {
    let size = dev.sector_size() as usize;
    if !(512..=4096).contains(&size) || !size.is_power_of_two() {
        return None;
    }
    let mut sector = vec![0u8; size];
    dev.read(0, &mut sector).ok()?;
    (sector[510] == 0x55 && sector[511] == 0xAA).then_some(sector)
}

/// The MBR of `dev`, if block 0 holds one with at least one usable entry and nothing wrong.
pub fn read_mbr<D: BlockDevice + ?Sized>(dev: &mut D) -> Option<Table> {
    let sector = first_sector(dev)?;
    let total = dev.sector_count();
    let signature = le32(&sector, 440);
    let mut partitions: Vec<Partition> = Vec::new();
    for slot in 0..4usize {
        let entry = &sector[446 + 16 * slot..446 + 16 * (slot + 1)];
        let (status, kind) = (entry[0], entry[4]);
        let (first, count) = (le32(entry, 8), le32(entry, 12));
        if status != 0 && status != 0x80 {
            return None;
        }
        if SKIPPED.contains(&kind) || count == 0 {
            continue;
        }
        let (first, last) = (u64::from(first), u64::from(first) + u64::from(count) - 1);
        // (Block 0 is the table; an entry that starts there, leaves the disk or shares blocks with another is a lie.)
        if first < 1
            || last >= total
            || partitions
                .iter()
                .any(|p| first <= p.last && p.first <= last)
        {
            return None;
        }
        let mut type_guid = [0u8; 16];
        type_guid[0] = kind;
        partitions.push(Partition {
            index: slot as u32 + 1,
            type_guid,
            guid: mbr_guid(signature, first as u32),
            first,
            last,
            attributes: u64::from(status),
            name: String::new(),
        });
    }
    if partitions.is_empty() {
        return None;
    }
    let mut disk_guid = [0u8; 16];
    disk_guid[..4].copy_from_slice(&signature.to_le_bytes());
    Some(Table {
        disk_guid,
        partitions,
        kind: TableKind::Mbr,
    })
}

/// A file system's boot sector at block 0 with no partition table: FAT (the `FAT` words at 54 or 82) or exFAT (`EXFAT   ` at
/// 3), a jump instruction first and a sane sector size. Returns the volume's serial number.
fn boot_serial(sector: &[u8]) -> Option<u32> {
    if !matches!(sector[0], 0xEB | 0xE9) {
        return None;
    }
    if &sector[3..11] == b"EXFAT   " {
        return Some(le32(sector, 100));
    }
    let bytes_per_sector = u16::from_le_bytes([sector[11], sector[12]]);
    let per_cluster = sector[13];
    if !(512..=4096).contains(&bytes_per_sector)
        || !bytes_per_sector.is_power_of_two()
        || per_cluster == 0
        || !per_cluster.is_power_of_two()
    {
        return None;
    }
    if &sector[82..85] == b"FAT" {
        Some(le32(sector, 67))
    } else if &sector[54..57] == b"FAT" {
        Some(le32(sector, 39))
    } else {
        None
    }
}

/// Fills `buf` from byte `at` of `dev` (whole sectors through a bounce buffer); `None` when it is past the end or unreadable.
fn read_bytes<D: BlockDevice + ?Sized>(dev: &mut D, at: u64, buf: &mut [u8]) -> Option<()> {
    let size = u64::from(dev.sector_size());
    if !(512..=4096).contains(&size) || !size.is_power_of_two() || buf.is_empty() {
        return None;
    }
    let end = at.checked_add(buf.len() as u64)?;
    if end > dev.sector_count().checked_mul(size)? {
        return None;
    }
    let (first, last) = (at / size, (end - 1) / size);
    let mut bounce = vec![0u8; ((last - first + 1) * size) as usize];
    dev.read(first, &mut bounce).ok()?;
    let from = (at - first * size) as usize;
    buf.copy_from_slice(&bounce[from..from + buf.len()]);
    Some(())
}

/// Where ext4's superblock is (byte 1024) and the fields that tell a real one from two stray bytes.
const EXT4_SUPER: u64 = 1024;
/// Where btrfs's superblock is (byte 64 KiB).
const BTRFS_SUPER: u64 = 0x10000;

/// An ext2/3/4 superblock at byte 1024 with no partition table: the magic `0xEF53`, a nonzero inode and block count and a block size
/// shift the format allows. Returns a serial made from the volume's UUID. A Linux file system has no boot sector, so this is the only
/// way to tell a whole-device one from a blank disk.
fn ext4_serial<D: BlockDevice + ?Sized>(dev: &mut D) -> Option<u32> {
    let mut sb = [0u8; 0x78];
    read_bytes(dev, EXT4_SUPER, &mut sb)?;
    let (inodes, blocks, shift) = (le32(&sb, 0), le32(&sb, 4), le32(&sb, 0x18));
    let magic = u16::from_le_bytes([sb[0x38], sb[0x39]]);
    (magic == 0xEF53 && inodes != 0 && blocks != 0 && shift <= 6).then(|| le32(&sb, 0x68))
}

/// A btrfs superblock at byte 64 KiB with no partition table: the magic `_BHRfS_M`. Returns a serial made from the file system id.
fn btrfs_serial<D: BlockDevice + ?Sized>(dev: &mut D) -> Option<u32> {
    let mut sb = [0u8; 0x48];
    read_bytes(dev, BTRFS_SUPER, &mut sb)?;
    (&sb[0x40..0x48] == b"_BHRfS_M").then(|| le32(&sb, 0x20))
}

/// A table of one partition covering the whole device, if block 0 is a file system's boot sector (FAT, exFAT) or the device holds an
/// ext2/3/4 or btrfs superblock where those formats keep it.
pub fn read_whole<D: BlockDevice + ?Sized>(dev: &mut D) -> Option<Table> {
    let total = dev.sector_count();
    if total == 0 {
        return None;
    }
    let serial = first_sector(dev)
        .and_then(|sector| boot_serial(&sector))
        .or_else(|| ext4_serial(dev))
        .or_else(|| btrfs_serial(dev))?;
    Some(Table {
        disk_guid: [0u8; 16],
        partitions: vec![Partition {
            index: 1,
            type_guid: [0u8; 16],
            guid: flat_guid(serial, total),
            first: 0,
            last: total - 1,
            attributes: 0,
            name: String::new(),
        }],
        kind: TableKind::Whole,
    })
}
