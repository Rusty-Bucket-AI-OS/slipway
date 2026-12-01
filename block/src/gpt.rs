// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The GUID Partition Table: the header at block 1 and the entry array it points to, read from the
//! primary copy only and **fully validated**: the header and entry-array CRC-32s, the header's own
//! location, the usable range, every entry's bounds, overlaps and repeated GUIDs. A table that fails
//! any check is refused as a whole (the disk is then read-only: it has no partition to write).
//!
//! The block layer reads the primary copy only; a damaged primary is reported, not repaired. The installer, which is the one program that
//! writes tables, can ask for the backup copy at the end of the disk ([`Table::read_backup`]) to repair a primary that a power cut left
//! half written.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::crc::crc32;
use crate::device::{BlockDevice, check_range};
use crate::error::GptError;
use crate::mbr::{TableKind, read_mbr, read_whole};

/// The most entries read (the usual table has 128).
pub const MAX_ENTRIES: u32 = 128;

/// The most bytes in one entry (the usual size is 128).
pub const MAX_ENTRY_SIZE: u32 = 512;

/// A GUID as its 16 bytes lie on the disk.
pub type Guid = [u8; 16];

/// One partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    /// The slot number in the entry array, counted from 1.
    pub index: u32,
    /// The partition type GUID.
    pub type_guid: Guid,
    /// The unique GUID of this partition.
    pub guid: Guid,
    /// First sector.
    pub first: u64,
    /// Last sector (inclusive).
    pub last: u64,
    /// The attribute flags.
    pub attributes: u64,
    /// The partition's name (UTF-16 on the disk).
    pub name: String,
}

impl Partition {
    /// How many sectors the partition has.
    pub fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }
}

/// The partitions of a disk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    /// The disk's GUID.
    pub disk_guid: Guid,
    /// The used entries, in slot order.
    pub partitions: Vec<Partition>,
    /// Which kind of table this was read from.
    pub kind: TableKind,
}

/// The header fields the entry reader needs.
struct Header {
    first_usable: u64,
    last_usable: u64,
    disk_guid: Guid,
    entries_lba: u64,
    count: u32,
    entry_size: u32,
    entries_crc: u32,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le64(b: &[u8], at: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(v)
}

fn guid_at(b: &[u8], at: usize) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(&b[at..at + 16]);
    g
}

/// A GUID from its usual text form (`c5161d4a-545e-43b1-86ad-c56a73471d20`) as its 16 bytes lie on the disk. For constants: a malformed text
/// stops the build.
pub const fn guid_from_text(text: &str) -> Guid {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => panic!("a GUID has hex digits only"),
        }
    }
    let t = text.as_bytes();
    assert!(t.len() == 36, "a GUID text is 36 characters");
    // The text positions of the 16 bytes, in the order they are written in the text; the first three groups are little-endian on the disk.
    const AT: [usize; 16] = [0, 2, 4, 6, 9, 11, 14, 16, 19, 21, 24, 26, 28, 30, 32, 34];
    const PUT: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut g = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        g[PUT[i]] = nibble(t[AT[i]]) << 4 | nibble(t[AT[i] + 1]);
        i += 1;
    }
    g
}

/// The usual text form of a GUID (the first three fields are little-endian on the disk).
pub fn guid_string(g: &Guid) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        u32::from_le_bytes([g[0], g[1], g[2], g[3]]),
        u16::from_le_bytes([g[4], g[5]]),
        u16::from_le_bytes([g[6], g[7]]),
        g[8],
        g[9],
        g[10],
        g[11],
        g[12],
        g[13],
        g[14],
        g[15]
    )
}

fn parse_header(b: &[u8], total: u64, my_lba: u64) -> Result<Header, GptError> {
    if b.len() < 92 || &b[0..8] != b"EFI PART" {
        return Err(GptError::NoSignature);
    }
    let size = le32(b, 12) as usize;
    if size < 92 || size > b.len() {
        return Err(GptError::BadHeaderSize);
    }
    let mut copy = b[..size].to_vec();
    copy[16..20].fill(0);
    if crc32(&copy) != le32(b, 16) {
        return Err(GptError::HeaderCrc);
    }
    if le64(b, 24) != my_lba {
        return Err(GptError::BadHeaderLocation);
    }
    let h = Header {
        first_usable: le64(b, 40),
        last_usable: le64(b, 48),
        disk_guid: guid_at(b, 56),
        entries_lba: le64(b, 72),
        count: le32(b, 80),
        entry_size: le32(b, 84),
        entries_crc: le32(b, 88),
    };
    if h.first_usable < 2 || h.first_usable > h.last_usable || h.last_usable >= total {
        return Err(GptError::BadUsableRange);
    }
    let size_ok =
        h.entry_size >= 128 && h.entry_size <= MAX_ENTRY_SIZE && h.entry_size.is_power_of_two();
    if h.count == 0 || h.count > MAX_ENTRIES || !size_ok || h.entries_lba < 2 {
        return Err(GptError::BadEntryGeometry);
    }
    Ok(h)
}

fn decode_name(raw: &[u8]) -> String {
    let units = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|unit| *unit != 0);
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn parse_entries(raw: &[u8], h: &Header) -> Result<Vec<Partition>, GptError> {
    let size = h.entry_size as usize;
    let mut parts: Vec<Partition> = Vec::new();
    for i in 0..h.count as usize {
        let Some(e) = raw.get(i * size..(i + 1) * size) else {
            return Err(GptError::EntryArrayOutOfDisk);
        };
        if e[0..16].iter().all(|b| *b == 0) {
            continue;
        }
        let index = i as u32 + 1;
        let (first, last) = (le64(e, 32), le64(e, 40));
        if first > last {
            return Err(GptError::EntryInverted { index });
        }
        if first < h.first_usable || last > h.last_usable {
            return Err(GptError::EntryOutsideUsable { index });
        }
        let guid = guid_at(e, 16);
        if parts.iter().any(|p| p.guid == guid) {
            return Err(GptError::DuplicateGuid { index });
        }
        if let Some(p) = parts.iter().find(|p| first <= p.last && p.first <= last) {
            return Err(GptError::Overlap {
                a: p.index,
                b: index,
            });
        }
        parts.push(Partition {
            index,
            type_guid: guid_at(e, 0),
            guid,
            first,
            last,
            attributes: le64(e, 48),
            name: decode_name(&e[56..]),
        });
    }
    Ok(parts)
}

impl Table {
    /// A table with no partitions: what a disk without a readable table has.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Reads and validates the primary GPT of `dev`.
    pub fn read<D: BlockDevice + ?Sized>(dev: &mut D) -> Result<Self, GptError> {
        Self::read_header_at(dev, 1)
    }

    /// Reads and validates the **backup** GPT at the end of `dev` (header in the last block), with every check the primary gets.
    pub fn read_backup<D: BlockDevice + ?Sized>(dev: &mut D) -> Result<Self, GptError> {
        let total = dev.sector_count();
        Self::read_header_at(dev, total.saturating_sub(1))
    }

    fn read_header_at<D: BlockDevice + ?Sized>(
        dev: &mut D,
        header_lba: u64,
    ) -> Result<Self, GptError> {
        let sector = dev.sector_size() as usize;
        let total = dev.sector_count();
        // Over 4096 no real disk exists; the buffers below are sized from the device's say-so.
        if !(512..=4096).contains(&sector) || !sector.is_power_of_two() {
            return Err(GptError::BadSectorSize);
        }
        if total < 4 {
            return Err(GptError::ShortDisk);
        }
        let mut block = vec![0u8; sector];
        dev.read(header_lba, &mut block).map_err(GptError::Read)?;
        let h = parse_header(&block, total, header_lba)?;
        let bytes = h.count as usize * h.entry_size as usize;
        let sectors = bytes.div_ceil(sector);
        check_range(total, h.entries_lba, sectors as u64)
            .map_err(|_| GptError::EntryArrayOutOfDisk)?;
        // The table must not lie in the space partitions are given: a partition there could be
        // written to, and a write to it would rewrite the table (AUD-2026-10-12-24).
        let array_end = h.entries_lba.saturating_add(sectors as u64);
        if h.entries_lba <= h.last_usable && array_end > h.first_usable {
            return Err(GptError::EntryArrayInsideUsable);
        }
        let mut raw = vec![0u8; sectors * sector];
        dev.read(h.entries_lba, &mut raw).map_err(GptError::Read)?;
        if crc32(&raw[..bytes]) != h.entries_crc {
            return Err(GptError::EntriesCrc);
        }
        let partitions = parse_entries(&raw[..bytes], &h)?;
        Ok(Self {
            disk_guid: h.disk_guid,
            partitions,
            kind: TableKind::Gpt,
        })
    }

    /// The partitions of `dev` however they are described: the GPT, else (only when the disk has no GPT at all) a classic MBR,
    /// else one volume filling the device. A GPT that is there but damaged is **not** looked past: it is the same error as
    /// [`read`](Self::read) gives, and the disk stays read-only.
    pub fn probe<D: BlockDevice + ?Sized>(dev: &mut D) -> Result<Self, GptError> {
        match Self::read(dev) {
            Err(error) if error.is_absent() => {
                read_mbr(dev).or_else(|| read_whole(dev)).ok_or(error)
            }
            other => other,
        }
    }

    /// The partition in slot `index` (counted from 1).
    pub fn get(&self, index: u32) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.index == index)
    }
}
