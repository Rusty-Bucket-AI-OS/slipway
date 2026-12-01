// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading a disk: what is "empty" (AUD-2026-11-15-145) and what is Linux (AUD-2026-11-15-161).

mod common;

use common::{MIB, SECTOR};
use installplan::disk::{Content, Layout, Part};
use installplan::{Protection, ids, read_disk};
use rb_block::MemDisk;

const SECTORS: u64 = 64 * MIB / SECTOR;

fn scanned(img: &mut MemDisk) -> Layout {
    read_disk("vdb", "test", img, &mut common::no_probe()).layout
}

#[test]
fn a_blank_disk_is_empty() {
    let mut img = MemDisk::new(512, SECTORS);
    assert_eq!(scanned(&mut img), Layout::Empty);
}

#[test]
fn a_file_system_on_the_whole_disk_is_not_empty() {
    // Each made straight on the disk, with zeros in its first two sectors.
    let marks: [(usize, &[u8]); 6] = [
        (1080, &[0x53, 0xef]),
        (65536 + 64, b"_BHRfS_M"),
        (4096, &[0xfc, 0x4e, 0x2b, 0xa9]),
        (512 + 24, b"LVM2 001"),
        (128 * 1024, &[0x0c, 0xb1, 0xba, 0x00, 0, 0, 0, 0]),
        (4086, b"SWAPSPACE2"),
    ];
    for (at, bytes) in marks {
        let mut img = MemDisk::new(512, SECTORS);
        img.bytes_mut()[at..at + bytes.len()].copy_from_slice(bytes);
        assert_eq!(scanned(&mut img), Layout::Unrecognized, "a mark at {at}");
    }
    // An md 1.0 member keeps its superblock 8 KiB from the end.
    let mut img = MemDisk::new(512, SECTORS);
    let at = (SECTORS * SECTOR - 8192) as usize;
    img.bytes_mut()[at..at + 4].copy_from_slice(&[0xfc, 0x4e, 0x2b, 0xa9]);
    assert_eq!(scanned(&mut img), Layout::Unrecognized);
}

#[test]
fn a_zeroed_first_table_with_a_whole_backup_is_not_empty() {
    let entries = [installplan::gptwrite::Entry {
        slot: 1,
        type_guid: ids::LINUX_FS,
        guid: [7; 16],
        first: 2048,
        last: 4095,
        attributes: 0,
        name: "data".into(),
    }];
    let t = installplan::gptwrite::build(512, SECTORS, &[0xd1; 16], &entries).expect("fits");
    let mut img = MemDisk::new(512, SECTORS);
    let b = img.bytes_mut();
    let end = (SECTORS * SECTOR) as usize;
    b[end - 512..end].copy_from_slice(&t.backup_header);
    let entries_at = (t.backup_entries_lba * SECTOR) as usize;
    b[entries_at..entries_at + t.entries.len()].copy_from_slice(&t.entries);
    assert_eq!(scanned(&mut img), Layout::Unrecognized);
}

fn one_partition(type_guid: rb_block::Guid) -> MemDisk {
    let entries = [installplan::gptwrite::Entry {
        slot: 1,
        type_guid,
        guid: [9; 16],
        first: 2048,
        last: 8191,
        attributes: 0,
        name: "linux".into(),
    }];
    let t = installplan::gptwrite::build(512, SECTORS, &[0xd2; 16], &entries).expect("fits");
    let mut img = MemDisk::new(512, SECTORS);
    let b = img.bytes_mut();
    b[512..1024].copy_from_slice(&t.primary_header);
    b[1024..1024 + t.primary_entries.len()].copy_from_slice(&t.primary_entries);
    img
}

#[test]
fn every_linux_partition_type_is_linux_and_protected_by_default() {
    for type_guid in ids::LINUX_OTHER_TYPES {
        let mut img = one_partition(type_guid);
        let disk = read_disk("vdb", "test", &mut img, &mut common::no_probe());
        let part: &Part = &disk.partitions()[0];
        assert_eq!(part.content, Content::LinuxOther, "{type_guid:02x?}");
        let protection = Protection::default().by_default(core::slice::from_ref(&disk));
        assert!(protection.is_protected(part), "{type_guid:02x?}");
    }
    // An ext4 volume in a /home partition is still seen as ext4.
    let mut img = one_partition(ids::LINUX_OTHER_TYPES[3]);
    img.bytes_mut()[2048 * 512 + 1080..2048 * 512 + 1082].copy_from_slice(&[0x53, 0xef]);
    let disk = read_disk("vdb", "test", &mut img, &mut common::no_probe());
    assert_eq!(disk.partitions()[0].content, Content::LinuxExt4);
}
