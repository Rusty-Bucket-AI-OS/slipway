// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test fixtures: a disk with a GUID Partition Table laid down by an independent, deliberately
//! plain writer, so the reader is checked against something that is not itself.

#![allow(dead_code)]

use rb_block::MemDisk;
use rb_block::crc::crc32;

/// The disk used by most tests: 1024 sectors of 512 bytes.
pub const SECTORS: u64 = 1024;

/// One partition to lay down.
#[derive(Clone, Copy)]
pub struct Spec {
    pub first: u64,
    pub last: u64,
    pub name: &'static str,
    /// The unique GUID is 16 copies of this (nonzero).
    pub seed: u8,
}

/// The header fields a test may damage.
#[derive(Clone, Copy)]
pub struct Fields {
    pub my_lba: u64,
    pub first_usable: u64,
    pub last_usable: u64,
    pub entries_lba: u64,
    pub count: u32,
    pub entry_size: u32,
    pub header_size: u32,
}

impl Fields {
    pub fn standard(total: u64) -> Self {
        Self {
            my_lba: 1,
            first_usable: 34,
            last_usable: total - 34,
            entries_lba: 2,
            count: 128,
            entry_size: 128,
            header_size: 92,
        }
    }
}

/// Stands in for a Fedora root, boot, the Rusty Bucket data partition and a scratch partition.
pub const FIXTURE: [Spec; 4] = [
    Spec {
        first: 34,
        last: 199,
        name: "fedora-root",
        seed: 1,
    },
    Spec {
        first: 200,
        last: 299,
        name: "fedora-boot",
        seed: 2,
    },
    Spec {
        first: 300,
        last: 499,
        name: "RB-DATA",
        seed: 3,
    },
    Spec {
        first: 500,
        last: 799,
        name: "scratch",
        seed: 4,
    },
];

pub fn guid_of(seed: u8) -> [u8; 16] {
    [seed; 16]
}

pub fn entries_bytes(parts: &[Spec], count: u32, entry_size: u32) -> Vec<u8> {
    let size = entry_size as usize;
    let mut raw = vec![0u8; count as usize * size];
    for (i, p) in parts.iter().enumerate() {
        let e = &mut raw[i * size..(i + 1) * size];
        e[0..16].copy_from_slice(&[0xaa; 16]);
        e[16..32].copy_from_slice(&guid_of(p.seed));
        e[32..40].copy_from_slice(&p.first.to_le_bytes());
        e[40..48].copy_from_slice(&p.last.to_le_bytes());
        for (j, unit) in p.name.encode_utf16().enumerate() {
            e[56 + 2 * j..58 + 2 * j].copy_from_slice(&unit.to_le_bytes());
        }
    }
    raw
}

/// Lays down a table with these header fields. Both CRCs are correct.
pub fn build_with(disk: &mut MemDisk, parts: &[Spec], f: Fields) {
    let raw = entries_bytes(parts, f.count, f.entry_size);
    let at = f.entries_lba as usize * 512;
    disk.bytes_mut()[at..at + raw.len()].copy_from_slice(&raw);
    // The fields are always written; a header size below 92 or above the sector lies about it.
    let mut h = vec![0u8; (f.header_size as usize).max(92)];
    h[0..8].copy_from_slice(b"EFI PART");
    h[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    h[12..16].copy_from_slice(&f.header_size.to_le_bytes());
    h[24..32].copy_from_slice(&f.my_lba.to_le_bytes());
    h[40..48].copy_from_slice(&f.first_usable.to_le_bytes());
    h[48..56].copy_from_slice(&f.last_usable.to_le_bytes());
    h[56..72].copy_from_slice(&[0xdd; 16]);
    h[72..80].copy_from_slice(&f.entries_lba.to_le_bytes());
    h[80..84].copy_from_slice(&f.count.to_le_bytes());
    h[84..88].copy_from_slice(&f.entry_size.to_le_bytes());
    h[88..92].copy_from_slice(&crc32(&raw).to_le_bytes());
    let crc = crc32(&h[..f.header_size as usize]);
    h[16..20].copy_from_slice(&crc.to_le_bytes());
    let block = &mut disk.bytes_mut()[512..1024];
    block.fill(0);
    let keep = h.len().min(512);
    block[..keep].copy_from_slice(&h[..keep]);
}

pub fn build(disk: &mut MemDisk, parts: &[Spec]) {
    build_with(disk, parts, Fields::standard(SECTORS));
}

/// The standard disk with the fixture table. Every data sector holds a recognizable byte: the
/// low byte of its number.
pub fn fixture_disk() -> MemDisk {
    let mut disk = MemDisk::new(512, SECTORS);
    for lba in 0..SECTORS as usize {
        disk.bytes_mut()[lba * 512 + 100..(lba + 1) * 512].fill(lba as u8);
    }
    build(&mut disk, &FIXTURE);
    disk
}
