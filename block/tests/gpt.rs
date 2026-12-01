// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The partition table reader against a plain independent writer: the good table, and every way a
//! table can be damaged (CRCs, overlaps, bounds, truncation).

mod common;

use common::*;
use rb_block::crc::crc32;
use rb_block::gpt::guid_string;
use rb_block::{GptError, MemDisk, Table};

#[test]
fn crc32_matches_the_standard_check_value() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn a_sector_size_over_4096_is_refused_before_anything_is_allocated() {
    let mut disk = MemDisk::new(8192, 8);
    assert_eq!(Table::read(&mut disk), Err(GptError::BadSectorSize));
}

#[test]
fn a_good_table_is_read_with_names_guids_and_bounds() {
    let mut disk = fixture_disk();
    let table = Table::read(&mut disk).expect("a good table");
    assert_eq!(table.partitions.len(), 4);
    let data = table.get(3).expect("slot 3");
    assert_eq!(data.name, "RB-DATA");
    assert_eq!((data.first, data.last, data.sectors()), (300, 499, 200));
    assert_eq!(data.guid, guid_of(3));
    assert!(table.get(5).is_none());
    assert_eq!(table.disk_guid, [0xdd; 16]);
}

#[test]
fn guid_text_uses_the_mixed_endian_form() {
    let mut g = [0u8; 16];
    g[0..4].copy_from_slice(&0x0102_0304u32.to_le_bytes());
    g[4..6].copy_from_slice(&0x0506u16.to_le_bytes());
    g[6..8].copy_from_slice(&0x0708u16.to_le_bytes());
    g[8..16].copy_from_slice(&[0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10]);
    assert_eq!(guid_string(&g), "01020304-0506-0708-090a-0b0c0d0e0f10");
}

#[test]
fn unused_slots_are_skipped_and_slot_numbers_are_kept() {
    let mut disk = MemDisk::new(512, SECTORS);
    let mut raw = entries_bytes(&FIXTURE[..1], 128, 128);
    // Move the one entry to slot 7: slots 1..6 stay empty.
    let entry = raw[0..128].to_vec();
    raw[0..128].fill(0);
    raw[6 * 128..7 * 128].copy_from_slice(&entry);
    build_with(&mut disk, &[], Fields::standard(SECTORS));
    // Re-lay with the moved entry and correct CRCs: build_with writes its own entries, so patch
    // the array and fix the two CRCs by hand.
    disk.bytes_mut()[1024..1024 + raw.len()].copy_from_slice(&raw);
    fix_crcs(&mut disk);
    let table = Table::read(&mut disk).expect("a good table");
    assert_eq!(table.partitions.len(), 1);
    assert_eq!(table.partitions[0].index, 7);
}

/// Recomputes the entry-array CRC and then the header CRC after a test patched the bytes.
fn fix_crcs(disk: &mut MemDisk) {
    let entries = crc32(&disk.bytes()[1024..1024 + 128 * 128]);
    let bytes = disk.bytes_mut();
    bytes[512 + 88..512 + 92].copy_from_slice(&entries.to_le_bytes());
    bytes[512 + 16..512 + 20].fill(0);
    let header = crc32(&bytes[512..512 + 92]);
    bytes[512 + 16..512 + 20].copy_from_slice(&header.to_le_bytes());
}

#[test]
fn a_disk_without_a_table_is_refused() {
    let mut disk = MemDisk::new(512, SECTORS);
    assert_eq!(Table::read(&mut disk), Err(GptError::NoSignature));
}

#[test]
fn a_damaged_header_crc_is_refused() {
    let mut disk = fixture_disk();
    disk.bytes_mut()[512 + 50] ^= 1;
    assert_eq!(Table::read(&mut disk), Err(GptError::HeaderCrc));
}

#[test]
fn a_damaged_entry_array_crc_is_refused() {
    let mut disk = fixture_disk();
    // Flip a bit inside a partition name: the header stays valid, the array does not.
    disk.bytes_mut()[1024 + 60] ^= 1;
    assert_eq!(Table::read(&mut disk), Err(GptError::EntriesCrc));
}

#[test]
fn overlapping_entries_are_refused_even_with_good_crcs() {
    let mut disk = MemDisk::new(512, SECTORS);
    let parts = [
        Spec {
            first: 34,
            last: 300,
            name: "a",
            seed: 1,
        },
        Spec {
            first: 300,
            last: 400,
            name: "b",
            seed: 2,
        },
    ];
    build(&mut disk, &parts);
    assert_eq!(
        Table::read(&mut disk),
        Err(GptError::Overlap { a: 1, b: 2 })
    );
}

#[test]
fn a_repeated_guid_is_refused() {
    let mut disk = MemDisk::new(512, SECTORS);
    let parts = [
        Spec {
            first: 34,
            last: 100,
            name: "a",
            seed: 9,
        },
        Spec {
            first: 101,
            last: 200,
            name: "b",
            seed: 9,
        },
    ];
    build(&mut disk, &parts);
    assert_eq!(
        Table::read(&mut disk),
        Err(GptError::DuplicateGuid { index: 2 })
    );
}

#[test]
fn entries_outside_the_usable_range_or_inverted_are_refused() {
    let mut disk = MemDisk::new(512, SECTORS);
    build(
        &mut disk,
        &[Spec {
            first: 10,
            last: 100,
            name: "low",
            seed: 1,
        }],
    );
    assert_eq!(
        Table::read(&mut disk),
        Err(GptError::EntryOutsideUsable { index: 1 })
    );
    build(
        &mut disk,
        &[Spec {
            first: 34,
            last: SECTORS,
            name: "high",
            seed: 1,
        }],
    );
    assert_eq!(
        Table::read(&mut disk),
        Err(GptError::EntryOutsideUsable { index: 1 })
    );
    build(
        &mut disk,
        &[Spec {
            first: 200,
            last: 100,
            name: "flip",
            seed: 1,
        }],
    );
    assert_eq!(
        Table::read(&mut disk),
        Err(GptError::EntryInverted { index: 1 })
    );
}

#[test]
fn a_header_that_lies_about_itself_is_refused() {
    let mut disk = MemDisk::new(512, SECTORS);
    let std = Fields::standard(SECTORS);
    let cases: [(Fields, GptError); 6] = [
        (Fields { my_lba: 2, ..std }, GptError::BadHeaderLocation),
        (
            Fields {
                header_size: 40,
                ..std
            },
            GptError::BadHeaderSize,
        ),
        (
            Fields {
                first_usable: 1,
                ..std
            },
            GptError::BadUsableRange,
        ),
        (
            Fields {
                last_usable: SECTORS,
                ..std
            },
            GptError::BadUsableRange,
        ),
        (Fields { count: 129, ..std }, GptError::BadEntryGeometry),
        (
            Fields {
                entry_size: 100,
                ..std
            },
            GptError::BadEntryGeometry,
        ),
    ];
    for (fields, expected) in cases {
        build_with(&mut disk, &FIXTURE, fields);
        assert_eq!(Table::read(&mut disk), Err(expected), "{expected}");
    }
}

#[test]
fn a_header_size_is_checked_against_the_sector() {
    let mut disk = MemDisk::new(512, SECTORS);
    let f = Fields {
        header_size: 600,
        ..Fields::standard(SECTORS)
    };
    build_with(&mut disk, &FIXTURE, f);
    assert_eq!(Table::read(&mut disk), Err(GptError::BadHeaderSize));
}

#[test]
fn an_entry_array_running_past_the_disk_is_refused() {
    let mut disk = MemDisk::new(512, SECTORS);
    let f = Fields {
        entries_lba: SECTORS - 4,
        ..Fields::standard(SECTORS)
    };
    // The array (32 sectors) cannot be laid down there, so lay it low and lie in the header.
    build_with(&mut disk, &FIXTURE, Fields::standard(SECTORS));
    let bytes = disk.bytes_mut();
    bytes[512 + 72..512 + 80].copy_from_slice(&f.entries_lba.to_le_bytes());
    bytes[512 + 16..512 + 20].fill(0);
    let header = crc32(&bytes[512..512 + 92]);
    bytes[512 + 16..512 + 20].copy_from_slice(&header.to_le_bytes());
    assert_eq!(Table::read(&mut disk), Err(GptError::EntryArrayOutOfDisk));
}

/// AUD-2026-10-12-24: an entry array inside the usable range could be written through a partition.
#[test]
fn an_entry_array_inside_the_usable_range_is_refused() {
    for (entries_lba, first_usable) in [(2u64, 3u64), (2, 33), (40, 34), (100, 34)] {
        let mut disk = MemDisk::new(512, SECTORS);
        let f = Fields {
            first_usable,
            ..Fields::standard(SECTORS)
        };
        build_with(&mut disk, &FIXTURE, f);
        let bytes = disk.bytes_mut();
        bytes[512 + 72..512 + 80].copy_from_slice(&entries_lba.to_le_bytes());
        bytes[512 + 16..512 + 20].fill(0);
        let header = crc32(&bytes[512..512 + 92]);
        bytes[512 + 16..512 + 20].copy_from_slice(&header.to_le_bytes());
        assert_eq!(
            Table::read(&mut disk),
            Err(GptError::EntryArrayInsideUsable),
            "entries at {entries_lba}, usable from {first_usable}"
        );
    }
    // The usual layout (entries at 2, usable from 34) still reads.
    assert!(Table::read(&mut fixture_disk()).is_ok());
}

#[test]
fn a_truncated_disk_is_refused_not_panicked_on() {
    for sectors in [0u64, 1, 2, 3] {
        let mut disk = MemDisk::new(512, sectors);
        assert_eq!(
            Table::read(&mut disk),
            Err(GptError::ShortDisk),
            "{sectors}"
        );
    }
    // A disk cut short after the header: the usable range now lies past the end.
    let mut full = fixture_disk();
    let mut cut = MemDisk::new(512, 300);
    let n = cut.bytes().len();
    cut.bytes_mut().copy_from_slice(&full.bytes_mut()[..n]);
    assert_eq!(Table::read(&mut cut), Err(GptError::BadUsableRange));
}

#[test]
fn utf16_names_decode_and_bad_surrogates_do_not_panic() {
    let mut disk = fixture_disk();
    // Slot 1's name: a lone high surrogate, then "x".
    let name = &mut disk.bytes_mut()[1024 + 56..1024 + 128];
    name.fill(0);
    name[0..2].copy_from_slice(&0xd800u16.to_le_bytes());
    name[2..4].copy_from_slice(&u16::from(b'x').to_le_bytes());
    fix_crcs(&mut disk);
    let table = Table::read(&mut disk).expect("still a valid table");
    assert_eq!(table.partitions[0].name, "\u{fffd}x");
}

#[test]
fn a_4k_sector_disk_reads_too() {
    let mut disk = MemDisk::new(4096, 256);
    // Lay a table by hand at 4 KiB sectors: header at LBA 1, entries at LBA 2.
    let raw = entries_bytes(
        &[Spec {
            first: 10,
            last: 99,
            name: "big",
            seed: 5,
        }],
        128,
        128,
    );
    disk.bytes_mut()[2 * 4096..2 * 4096 + raw.len()].copy_from_slice(&raw);
    let mut h = vec![0u8; 92];
    h[0..8].copy_from_slice(b"EFI PART");
    h[12..16].copy_from_slice(&92u32.to_le_bytes());
    h[24..32].copy_from_slice(&1u64.to_le_bytes());
    h[40..48].copy_from_slice(&6u64.to_le_bytes());
    h[48..56].copy_from_slice(&200u64.to_le_bytes());
    h[72..80].copy_from_slice(&2u64.to_le_bytes());
    h[80..84].copy_from_slice(&128u32.to_le_bytes());
    h[84..88].copy_from_slice(&128u32.to_le_bytes());
    h[88..92].copy_from_slice(&crc32(&raw).to_le_bytes());
    let crc = crc32(&h);
    h[16..20].copy_from_slice(&crc.to_le_bytes());
    disk.bytes_mut()[4096..4096 + 92].copy_from_slice(&h);
    let table = Table::read(&mut disk).expect("a 4K table");
    assert_eq!(table.partitions[0].name, "big");
}
