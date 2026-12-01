// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a person is told about a disk whose table was not accepted: a disk with no GPT (a legacy MBR
//! or nothing at all) is not the same as a GPT that is damaged, and neither is "unreadable".

mod common;

use common::*;
use rb_block::{BlockError, GptError, MemDisk, Table};

/// Writes a classic MBR: the 0x55AA signature and one partition entry of `kind` covering the disk.
fn put_mbr(disk: &mut MemDisk, kind: u8) {
    let b = disk.bytes_mut();
    b[446 + 4] = kind;
    b[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    b[446 + 12..446 + 16].copy_from_slice(&(SECTORS as u32 - 1).to_le_bytes());
    b[510] = 0x55;
    b[511] = 0xaa;
}

fn why(disk: &mut MemDisk) -> (GptError, String) {
    let error = Table::read(disk).expect_err("no table is accepted");
    let text = error.explain();
    (error, text)
}

#[test]
fn a_blank_disk_has_no_gpt() {
    let mut disk = MemDisk::new(512, SECTORS);
    let (error, text) = why(&mut disk);
    assert!(error.is_absent());
    assert_eq!(text, "no GPT (legacy MBR or unpartitioned)");
}

#[test]
fn an_mbr_only_disk_has_no_gpt() {
    let mut disk = MemDisk::new(512, SECTORS);
    put_mbr(&mut disk, 0x83);
    let (error, text) = why(&mut disk);
    assert!(error.is_absent());
    assert!(text.starts_with("no GPT"), "{text}");
    assert!(!text.contains("damaged"), "{text}");
}

#[test]
fn a_protective_mbr_with_a_valid_gpt_parses() {
    let mut disk = fixture_disk();
    put_mbr(&mut disk, 0xee);
    let table = Table::read(&mut disk).expect("a protective MBR does not hide the GPT");
    assert_eq!(table.partitions.len(), 4);
}

#[test]
fn a_bad_header_crc_is_damage_not_absence() {
    let mut disk = fixture_disk();
    put_mbr(&mut disk, 0xee);
    disk.bytes_mut()[512 + 16] ^= 0xff;
    let (error, text) = why(&mut disk);
    assert_eq!(error, GptError::HeaderCrc);
    assert!(!error.is_absent());
    assert!(text.starts_with("GPT damaged:"), "{text}");
    assert!(text.contains("CRC"), "{text}");
}

#[test]
fn a_bad_entry_array_crc_names_the_entries() {
    let mut disk = fixture_disk();
    disk.bytes_mut()[1024 + 40] ^= 0x01;
    let (error, text) = why(&mut disk);
    assert_eq!(error, GptError::EntriesCrc);
    assert!(text.starts_with("GPT damaged:"), "{text}");
    assert!(text.contains("entry array"), "{text}");
}

#[test]
fn a_truncated_disk_is_told_apart_from_a_damaged_table() {
    // Cut after the table: the header promises blocks that are not there.
    let full = fixture_disk();
    let mut cut = MemDisk::new(512, 20);
    let n = 20 * 512;
    cut.bytes_mut().copy_from_slice(&full.bytes()[..n]);
    let (error, text) = why(&mut cut);
    assert!(!error.is_absent());
    assert!(text.starts_with("GPT damaged:"), "{text}");

    // Too small to hold any table at all.
    let mut tiny = MemDisk::new(512, 3);
    let (error, text) = why(&mut tiny);
    assert_eq!(error, GptError::ShortDisk);
    assert_eq!(text, "disk too small for a partition table");
}

#[test]
fn every_error_has_a_specific_line_never_a_vague_one() {
    let all = [
        GptError::BadSectorSize,
        GptError::ShortDisk,
        GptError::Read(BlockError::OutOfRange),
        GptError::NoSignature,
        GptError::BadHeaderSize,
        GptError::HeaderCrc,
        GptError::BadHeaderLocation,
        GptError::BadUsableRange,
        GptError::BadEntryGeometry,
        GptError::EntryArrayOutOfDisk,
        GptError::EntryArrayInsideUsable,
        GptError::EntriesCrc,
        GptError::EntryInverted { index: 2 },
        GptError::EntryOutsideUsable { index: 3 },
        GptError::Overlap { a: 1, b: 2 },
        GptError::DuplicateGuid { index: 4 },
    ];
    for error in all {
        let text = error.explain();
        assert!(!text.contains("unreadable"), "{error:?}: {text}");
        assert!(text.len() > 10, "{error:?}: {text}");
        if !error.is_absent() && !matches!(error, GptError::ShortDisk | GptError::BadSectorSize) {
            assert!(
                text.starts_with("GPT damaged:") || text.starts_with("partition table"),
                "{error:?}: {text}"
            );
        }
    }
}
