// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! MBR tables and whole-device volumes, read into the same table a GPT gives, and guarded the same way.

mod common;

use common::*;
use rb_block::mbr::{flat_guid, mbr_guid};
use rb_block::{BlockDevice, BlockError, GuardedDisk, MemDisk, Refusal, TableKind};

/// One MBR entry: status, type, first block, block count.
struct Entry(u8, u8, u32, u32);

fn put_mbr(disk: &mut MemDisk, signature: u32, entries: &[Entry]) {
    let b = disk.bytes_mut();
    b[440..444].copy_from_slice(&signature.to_le_bytes());
    for (i, e) in entries.iter().enumerate() {
        let at = 446 + 16 * i;
        b[at] = e.0;
        b[at + 4] = e.1;
        b[at + 8..at + 12].copy_from_slice(&e.2.to_le_bytes());
        b[at + 12..at + 16].copy_from_slice(&e.3.to_le_bytes());
    }
    b[510] = 0x55;
    b[511] = 0xaa;
}

fn two_partitions() -> MemDisk {
    let mut disk = MemDisk::new(512, SECTORS);
    put_mbr(
        &mut disk,
        0xdead_beef,
        &[Entry(0x80, 0x0c, 64, 400), Entry(0, 0x07, 500, 300)],
    );
    disk
}

#[test]
fn an_mbr_with_two_partitions_reads_as_a_table() {
    let (disk, error) = GuardedDisk::open(two_partitions());
    assert_eq!(error, None);
    let table = disk.table();
    assert_eq!(table.kind, TableKind::Mbr);
    assert_eq!(table.partitions.len(), 2);
    let (a, b) = (&table.partitions[0], &table.partitions[1]);
    assert_eq!((a.index, a.first, a.last), (1, 64, 463));
    assert_eq!((b.index, b.first, b.last), (2, 500, 799));
    assert_eq!(a.type_guid[0], 0x0c);
    assert_eq!(a.guid, mbr_guid(0xdead_beef, 64));
    assert_ne!(a.guid, b.guid);
}

#[test]
fn an_mbr_partition_keeps_its_id_when_the_entries_are_reordered() {
    let mut swapped = MemDisk::new(512, SECTORS);
    put_mbr(
        &mut swapped,
        0xdead_beef,
        &[Entry(0, 0x07, 500, 300), Entry(0x80, 0x0c, 64, 400)],
    );
    let (first, _) = GuardedDisk::open(two_partitions());
    let (second, _) = GuardedDisk::open(swapped);
    let by_start = |d: &GuardedDisk<MemDisk>, start: u64| {
        d.table()
            .partitions
            .iter()
            .find(|p| p.first == start)
            .map(|p| (p.guid, p.index))
    };
    let (g1, i1) = by_start(&first, 64).expect("there");
    let (g2, i2) = by_start(&second, 64).expect("there");
    assert_ne!(i1, i2, "the slot moved");
    assert_eq!(g1, g2, "the id did not");
}

#[test]
fn an_mbr_disks_partitions_are_writable_and_a_kept_one_by_its_made_up_guid_is_not() {
    let (mut disk, _) = GuardedDisk::open(two_partitions());
    let sector = vec![7u8; 512];
    disk.write(100, &sector).expect("inside partition 1");
    disk.write(520, &sector).expect("inside partition 2");
    disk.set_kept(vec![mbr_guid(0xdead_beef, 64)]);
    assert_eq!(
        disk.write(100, &sector),
        Err(BlockError::WriteRefused(Refusal::Kept { partition: 1 }))
    );
    disk.write(520, &sector).expect("the other one is not kept");
    // The table itself, and the gap between the partitions, are nobody's.
    assert_eq!(
        disk.write(0, &sector),
        Err(BlockError::WriteRefused(Refusal::Unpartitioned))
    );
    assert_eq!(
        disk.write(470, &sector),
        Err(BlockError::WriteRefused(Refusal::Unpartitioned))
    );
}

#[test]
fn a_protective_entry_and_extended_partitions_are_not_partitions() {
    let mut disk = MemDisk::new(512, SECTORS);
    put_mbr(
        &mut disk,
        1,
        &[
            Entry(0, 0xee, 1, 1000),
            Entry(0, 0x05, 100, 200),
            Entry(0, 0x83, 400, 100),
        ],
    );
    let (guarded, error) = GuardedDisk::open(disk);
    assert_eq!(error, None);
    assert_eq!(guarded.table().partitions.len(), 1);
    assert_eq!(guarded.table().partitions[0].index, 3);
}

#[test]
fn a_table_that_lies_is_refused_as_a_whole() {
    let lies: [(&str, Vec<Entry>); 4] = [
        ("past the end", vec![Entry(0, 0x0c, 64, 10_000)]),
        ("starts at the table", vec![Entry(0, 0x0c, 0, 100)]),
        (
            "overlap",
            vec![Entry(0, 0x0c, 64, 100), Entry(0, 0x0c, 100, 100)],
        ),
        (
            "a status byte that is nothing",
            vec![Entry(0x42, 0x0c, 64, 100)],
        ),
    ];
    for (what, entries) in lies {
        let mut disk = MemDisk::new(512, SECTORS);
        put_mbr(&mut disk, 1, &entries);
        let (guarded, error) = GuardedDisk::open(disk);
        assert!(error.is_some_and(|e| e.is_absent()), "{what}");
        assert!(guarded.table().partitions.is_empty(), "{what}");
    }
}

#[test]
fn an_mbr_with_no_entries_and_a_disk_without_the_signature_have_no_table() {
    let mut disk = MemDisk::new(512, SECTORS);
    put_mbr(&mut disk, 1, &[]);
    let (guarded, error) = GuardedDisk::open(disk);
    assert!(error.is_some_and(|e| e.is_absent()));
    assert!(guarded.table().partitions.is_empty());
    let mut disk = two_partitions();
    disk.bytes_mut()[511] = 0;
    assert!(GuardedDisk::open(disk).1.is_some());
}

#[test]
fn a_damaged_gpt_is_not_looked_past_to_an_mbr() {
    let mut disk = fixture_disk();
    put_mbr(&mut disk, 1, &[Entry(0, 0x83, 100, 100)]);
    disk.bytes_mut()[512 + 16] ^= 0xff;
    let (guarded, error) = GuardedDisk::open(disk);
    assert!(error.is_some_and(|e| !e.is_absent()), "damage stays damage");
    assert!(guarded.table().partitions.is_empty());
}

fn fat_boot(disk: &mut MemDisk, label_at: usize, serial_at: usize, serial: u32) {
    let b = disk.bytes_mut();
    b[0] = 0xEB;
    b[11..13].copy_from_slice(&512u16.to_le_bytes());
    b[13] = 4;
    b[label_at..label_at + 3].copy_from_slice(b"FAT");
    b[serial_at..serial_at + 4].copy_from_slice(&serial.to_le_bytes());
    b[510] = 0x55;
    b[511] = 0xaa;
}

#[test]
fn a_volume_that_fills_the_device_is_one_partition() {
    for (label_at, serial_at) in [(54usize, 39usize), (82, 67)] {
        let mut disk = MemDisk::new(512, SECTORS);
        fat_boot(&mut disk, label_at, serial_at, 0x1234_abcd);
        let (guarded, error) = GuardedDisk::open(disk);
        assert_eq!(error, None);
        let table = guarded.table();
        assert_eq!(table.kind, TableKind::Whole);
        assert_eq!(table.partitions.len(), 1);
        let p = &table.partitions[0];
        assert_eq!((p.index, p.first, p.last), (1, 0, SECTORS - 1));
        assert_eq!(p.guid, flat_guid(0x1234_abcd, SECTORS));
    }
    let mut exfat = MemDisk::new(512, SECTORS);
    exfat.bytes_mut()[0] = 0xEB;
    exfat.bytes_mut()[3..11].copy_from_slice(b"EXFAT   ");
    exfat.bytes_mut()[100..104].copy_from_slice(&9u32.to_le_bytes());
    exfat.bytes_mut()[510] = 0x55;
    exfat.bytes_mut()[511] = 0xaa;
    let (guarded, _) = GuardedDisk::open(exfat);
    assert_eq!(guarded.table().partitions[0].guid, flat_guid(9, SECTORS));
}

#[test]
fn a_boot_sector_that_is_not_a_file_system_is_not_taken_for_one() {
    // A boot loader's sector: the signature and a jump, no BPB words.
    let mut disk = MemDisk::new(512, SECTORS);
    disk.bytes_mut()[0] = 0xEB;
    disk.bytes_mut()[510] = 0x55;
    disk.bytes_mut()[511] = 0xaa;
    assert!(GuardedDisk::open(disk).1.is_some());
    // A FAT-looking sector with an impossible cluster size.
    let mut disk = MemDisk::new(512, SECTORS);
    fat_boot(&mut disk, 54, 39, 1);
    disk.bytes_mut()[13] = 3;
    assert!(GuardedDisk::open(disk).1.is_some());
}

/// An ext4 superblock the way `mkfs.ext4` lays it (at byte 1024), with `uuid_head` as the first four bytes of the UUID.
fn ext4_super(disk: &mut MemDisk, uuid_head: u32) {
    let b = &mut disk.bytes_mut()[1024..1024 + 0x78];
    b[0..4].copy_from_slice(&64u32.to_le_bytes());
    b[4..8].copy_from_slice(&256u32.to_le_bytes());
    b[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    b[0x38..0x3a].copy_from_slice(&[0x53, 0xEF]);
    b[0x68..0x6c].copy_from_slice(&uuid_head.to_le_bytes());
}

#[test]
fn an_ext4_or_btrfs_volume_that_fills_the_device_is_one_partition() {
    let mut ext = MemDisk::new(512, SECTORS);
    ext4_super(&mut ext, 0xfeed_0001);
    let (guarded, error) = GuardedDisk::open(ext);
    assert_eq!(error, None);
    let table = guarded.table();
    assert_eq!(table.kind, TableKind::Whole);
    let p = &table.partitions[0];
    assert_eq!((p.index, p.first, p.last), (1, 0, SECTORS - 1));
    assert_eq!(p.guid, flat_guid(0xfeed_0001, SECTORS));

    let mut btrfs = MemDisk::new(512, SECTORS);
    btrfs.bytes_mut()[0x10000 + 0x20..0x10000 + 0x24].copy_from_slice(&7u32.to_le_bytes());
    btrfs.bytes_mut()[0x10000 + 0x40..0x10000 + 0x48].copy_from_slice(b"_BHRfS_M");
    let (guarded, error) = GuardedDisk::open(btrfs);
    assert_eq!(error, None);
    assert_eq!(guarded.table().kind, TableKind::Whole);
    assert_eq!(guarded.table().partitions[0].guid, flat_guid(7, SECTORS));
}

#[test]
fn a_stray_linux_magic_is_not_taken_for_a_volume() {
    // The magic alone (no inodes, blocks or block size), the btrfs magic a byte early, and a disk too small to hold a superblock.
    let mut bare = MemDisk::new(512, SECTORS);
    bare.bytes_mut()[1024 + 0x38..1024 + 0x3a].copy_from_slice(&[0x53, 0xEF]);
    assert!(GuardedDisk::open(bare).1.is_some());
    let mut shift = MemDisk::new(512, SECTORS);
    ext4_super(&mut shift, 1);
    shift.bytes_mut()[1024 + 0x18] = 9;
    assert!(
        GuardedDisk::open(shift).1.is_some(),
        "an impossible block size"
    );
    let mut early = MemDisk::new(512, SECTORS);
    early.bytes_mut()[0x10000 + 0x3f..0x10000 + 0x47].copy_from_slice(b"_BHRfS_M");
    assert!(GuardedDisk::open(early).1.is_some());
    let mut tiny = MemDisk::new(512, 2);
    tiny.bytes_mut()[..1024].fill(0);
    assert!(GuardedDisk::open(tiny).1.is_some());
}

#[test]
fn a_table_beats_a_linux_magic_inside_it() {
    // An MBR disk whose partition holds an ext4 at a place that is not byte 1024 of the disk is still an MBR disk, and an MBR over a
    // stray magic is never read as a whole-device volume.
    let mut disk = two_partitions();
    ext4_super(&mut disk, 5);
    disk.bytes_mut()[510] = 0x55;
    disk.bytes_mut()[511] = 0xaa;
    assert_eq!(GuardedDisk::open(disk).0.table().kind, TableKind::Mbr);
}
