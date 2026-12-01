// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Readable names for volumes that have no label** (`/volumes/NAME`): `efi`, `linux-root`, `nvme-ext4-930g` instead of `d374ad8d0`.
//!
//! The name is made from facts that do not change between boots: the partition type GUID (or the MBR type byte), the GPT name, the file system and
//! the size, and where the disk sits (NVMe, USB, ...). It is pure, so every case runs on the host. A label always wins over this (the caller checks
//! it first). Two partitions that get the same base name are told apart by [`disambiguate`], which orders them by their stable ids and never by the
//! order the disks were found in.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gpt::{Guid, guid_from_text};

const ESP: Guid = guid_from_text("c12a7328-f81f-11d2-ba4b-00a0c93ec93b");
const LINUX_ROOT_X86_64: Guid = guid_from_text("4f68bce3-e8cd-4db1-96e7-fbcaf984b709");
const LINUX_BOOT: Guid = guid_from_text("bc13c2ff-59e6-4262-a352-b275fd6f7172");
const LINUX_HOME: Guid = guid_from_text("933ac7e1-2eb4-4f13-b844-0e14e2aef915");
const LINUX_SRV: Guid = guid_from_text("3b8f8425-20e0-4f3b-907f-1a25a76f98e8");

/// The stable facts about one partition.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    /// The partition type GUID (for an MBR partition: the type byte first, the rest zero).
    pub type_guid: &'a Guid,
    /// The GPT partition name (empty for MBR).
    pub gpt_name: &'a str,
    /// The file system word (`ext4`, `fat32`, `exfat`, `btrfs`).
    pub fs: &'a str,
    /// The partition's size in bytes.
    pub bytes: u64,
    /// Where the disk sits: the driver word of `disks` (`nvme 06:00.0`, `usb-storage 0bc2:2032`, `virtio-blk ...`).
    pub disk_source: &'a str,
}

/// The kind of place a disk sits in, as one plain word.
pub fn disk_kind(source: &str) -> String {
    let first = source.split_whitespace().next().unwrap_or("");
    let word = match first {
        s if s.starts_with("nvme") => "nvme",
        s if s.starts_with("usb") => "usb",
        s if s.starts_with("virtio") => "virtio",
        s if s.starts_with("ahci") || s.starts_with("sata") => "sata",
        s => s,
    };
    plain(word, 12)
}

/// `930g`, `196m`, `2t`: the size in the largest unit that holds at least one (rounded down).
pub fn size_word(bytes: u64) -> String {
    const MIB: u64 = 1 << 20;
    if bytes >= 1 << 40 {
        format!("{}t", bytes >> 40)
    } else if bytes >= 1 << 30 {
        format!("{}g", bytes >> 30)
    } else {
        format!("{}m", (bytes / MIB).max(1))
    }
}

/// Lowercases `text` to letters, digits and single dashes, at most `max` characters.
pub fn plain(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '-'
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
    }
    let cut: String = out.chars().take(max).collect();
    cut.trim_end_matches('-').into()
}

/// Names that say nothing (what formatting tools write into every partition): the type GUID says more.
fn generic(name: &str) -> bool {
    let n = plain(name, 40);
    n.is_empty()
        || matches!(
            n.as_str(),
            "basic-data-partition"
                | "efi-system-partition"
                | "microsoft-basic-data"
                | "microsoft-reserved-partition"
                | "linux-filesystem"
                | "linux-data"
                | "linux"
                | "primary"
                | "efi"
        )
}

/// The MBR type byte, when `guid` is an MBR partition's (the byte first, the rest zero).
fn mbr_type(guid: &Guid) -> Option<u8> {
    (guid[0] != 0 && guid[1..].iter().all(|b| *b == 0)).then_some(guid[0])
}

/// The base name of a partition with no label.
pub fn base_name(f: &Facts<'_>) -> String {
    let mbr = mbr_type(f.type_guid);
    let role = if *f.type_guid == ESP || mbr == Some(0xef) {
        Some("efi")
    } else if *f.type_guid == LINUX_ROOT_X86_64 {
        Some("linux-root")
    } else if *f.type_guid == LINUX_BOOT {
        Some("linux-boot")
    } else if *f.type_guid == LINUX_HOME {
        Some("linux-home")
    } else if *f.type_guid == LINUX_SRV {
        Some("linux-srv")
    } else {
        None
    };
    if let Some(role) = role {
        return role.into();
    }
    if !generic(f.gpt_name) {
        return plain(f.gpt_name, 24);
    }
    let kind = disk_kind(f.disk_source);
    let kind = if kind.is_empty() { "disk".into() } else { kind };
    format!("{kind}-{}-{}", plain(f.fs, 8), size_word(f.bytes))
}

/// Gives each base name in `bases` the suffix that tells equal ones apart: `ids[i]` is the stable id of partition `i` (its GUID and device tag),
/// and `internal[i]` whether it sits on an internal disk. The one that sorts first (internal before removable, then by id) keeps the plain name, the
/// next gets `-2`, then `-3`. The result does not depend on the order of the lists, so it is the same at every boot.
pub fn disambiguate(bases: &[String], ids: &[String], internal: &[bool]) -> Vec<String> {
    let mut out: Vec<String> = bases.to_vec();
    for (i, base) in bases.iter().enumerate() {
        let key = |j: usize| (!internal.get(j).copied().unwrap_or(false), &ids[j]);
        let rank = (0..bases.len())
            .filter(|&j| bases[j] == *base && key(j) < key(i))
            .count();
        if rank > 0 {
            out[i] = format!("{base}-{}", rank + 1);
        }
    }
    out
}
