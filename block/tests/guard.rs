// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The write guard (ADR-0096): every partition is writable with no allow-list; a write outside a partition, across two, into a
//! partition that is never written or into one kept for the running system is refused with a typed error, and nothing reaches the
//! device when it is refused.

mod common;

use common::*;
use rb_block::{BlockDevice, BlockError, DiskOp, GptError, GuardedDisk, MemDisk, Refusal};

const SECTOR: usize = 512;

fn sector_of(byte: u8) -> Vec<u8> {
    vec![byte; SECTOR]
}

fn guarded() -> GuardedDisk<MemDisk> {
    let (disk, error) = GuardedDisk::open(fixture_disk());
    assert_eq!(error, None, "the fixture table is good");
    disk
}

/// The fixture with partition `slot` kept for the running system.
fn keeping(slot: u8) -> GuardedDisk<MemDisk> {
    let mut disk = guarded();
    disk.set_kept(vec![guid_of(slot)]);
    disk
}

fn refused(result: Result<(), BlockError>) -> Refusal {
    match result {
        Err(BlockError::WriteRefused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn writes_reached_the_device(disk: &GuardedDisk<MemDisk>) -> bool {
    disk.device()
        .ops()
        .iter()
        .any(|op| matches!(op, DiskOp::Write { .. }))
}

#[test]
fn reads_are_always_allowed() {
    let mut disk = guarded();
    let mut buf = sector_of(0);
    disk.read(0, &mut buf).expect("the first sector");
    disk.read(150, &mut buf).expect("a Fedora partition");
    assert_eq!(buf[200], 150);
    let mut two = vec![0u8; 2 * SECTOR];
    disk.read(SECTORS - 2, &mut two)
        .expect("the end of the disk");
}

#[test]
fn every_partition_is_writable_with_no_list_and_only_inside_it() {
    let mut disk = guarded();
    // Fedora's boot, its root, RB-DATA and Scratch: every partition, the dev NUC's like any other (ADR-0096).
    for (lba, byte) in [
        (34u64, 0x01u8),
        (199, 0x02),
        (200, 0x03),
        (300, 0x11),
        (499, 0x22),
        (500, 0x44),
        (799, 0x55),
    ] {
        disk.write(lba, &sector_of(byte)).expect("a partition");
        assert_eq!(
            disk.device().bytes()[lba as usize * SECTOR],
            byte,
            "block {lba}"
        );
    }
    disk.write(350, &vec![0x33; 4 * SECTOR]).expect("inside");
    assert_eq!(disk.device().bytes()[352 * SECTOR + 9], 0x33);
    // The neighbors did not change.
    assert_eq!(disk.device().bytes()[298 * SECTOR + 200], 298u64 as u8);
    assert_eq!(disk.device().bytes()[501 * SECTOR + 200], 501u64 as u8);
    for p in &disk.table().partitions {
        assert!(disk.is_writable(p), "{}", p.name);
    }
}

#[test]
fn a_kept_partition_is_refused_with_its_number_and_the_others_are_not() {
    let mut disk = keeping(3);
    for lba in [300u64, 400, 499] {
        assert_eq!(
            refused(disk.write(lba, &sector_of(0xee))),
            Refusal::Kept { partition: 3 },
            "block {lba}"
        );
    }
    assert!(
        !writes_reached_the_device(&disk),
        "no refused write reached the device"
    );
    disk.write(500, &sector_of(0x44))
        .expect("another partition is the person's");
    let data = disk.table().get(3).cloned().expect("slot 3");
    assert!(disk.is_kept(&data) && !disk.is_writable(&data));
    // Its owner opens it by taking it off the list.
    disk.set_kept(Vec::new());
    disk.write(300, &sector_of(0x11)).expect("opened");
    assert!(disk.kept().is_empty());
}

#[test]
fn a_whole_disk_write_that_overlaps_a_kept_partition_is_refused() {
    let mut disk = keeping(4);
    // Starts in a writable partition, runs into the kept one after it.
    let why = refused(disk.write(490, &vec![0xee; 20 * SECTOR]));
    assert_eq!(why, Refusal::Kept { partition: 4 });
    // The whole disk, from block 0, touches it too.
    let whole = vec![0xee; SECTORS as usize * SECTOR];
    assert!(matches!(
        refused(disk.write(0, &whole)),
        Refusal::Kept { .. }
    ));
    assert!(!writes_reached_the_device(&disk));
    assert_eq!(
        disk.device().bytes()[510 * SECTOR + 200],
        510u64 as u8,
        "untouched"
    );
}

#[test]
fn the_table_and_the_gaps_are_not_writable() {
    let mut disk = guarded();
    for lba in [0u64, 1, 2, 33, 800, 900, SECTORS - 1] {
        assert_eq!(
            refused(disk.write(lba, &sector_of(0xee))),
            Refusal::Unpartitioned,
            "block {lba}"
        );
    }
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn a_write_running_out_of_a_partition_into_a_gap_straddles() {
    let mut disk = guarded();
    // Partition 4 ends at 799; 800 is a gap.
    assert_eq!(
        refused(disk.write(798, &vec![0xee; 4 * SECTOR])),
        Refusal::Straddles
    );
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn two_writable_partitions_do_not_make_a_write_across_them_legal() {
    let mut disk = guarded();
    // 299 is the last block of partition 2, 300 the first of partition 3.
    assert_eq!(
        refused(disk.write(299, &vec![0xee; 2 * SECTOR])),
        Refusal::Straddles
    );
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn a_kept_guid_that_matches_nothing_keeps_nothing() {
    let mut disk = guarded();
    disk.set_kept(vec![guid_of(77)]);
    for p in &disk.table().partitions {
        assert!(disk.is_writable(p), "{}", p.name);
    }
    disk.write(300, &sector_of(1)).expect("writable");
}

#[test]
fn a_disk_with_a_damaged_table_is_read_only() {
    let mut raw = fixture_disk();
    raw.bytes_mut()[512 + 50] ^= 1;
    let (mut disk, error) = GuardedDisk::open(raw);
    assert_eq!(error, Some(GptError::HeaderCrc));
    assert!(disk.table().partitions.is_empty());
    assert_eq!(
        refused(disk.write(300, &sector_of(1))),
        Refusal::Unpartitioned
    );
    let mut buf = sector_of(0);
    disk.read(300, &mut buf).expect("still readable");
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn bad_lengths_and_out_of_range_writes_are_typed_errors() {
    let mut disk = guarded();
    assert_eq!(disk.write(300, &[]), Err(BlockError::BadLength));
    assert_eq!(disk.write(300, &[0u8; 100]), Err(BlockError::BadLength));
    assert_eq!(
        disk.write(SECTORS, &sector_of(1)),
        Err(BlockError::OutOfRange)
    );
    assert_eq!(
        disk.write(u64::MAX, &sector_of(1)),
        Err(BlockError::OutOfRange)
    );
    let mut buf = sector_of(0);
    assert_eq!(disk.read(SECTORS, &mut buf), Err(BlockError::OutOfRange));
    assert_eq!(disk.read(u64::MAX, &mut buf), Err(BlockError::OutOfRange));
}

#[test]
fn a_partition_view_is_bounded_and_counts_from_its_first_block() {
    let mut disk = guarded();
    {
        let mut view = disk.partition(3).expect("slot 3");
        assert_eq!(view.sector_count(), 200);
        assert_eq!(view.first_lba(), 300);
        let mut buf = sector_of(0);
        view.read(0, &mut buf).expect("first");
        assert_eq!(buf[300], 300u64 as u8);
        view.read(199, &mut buf).expect("last");
        assert_eq!(buf[300], 499u64 as u8);
        assert_eq!(view.read(200, &mut buf), Err(BlockError::OutOfRange));
        assert_eq!(view.read(u64::MAX, &mut buf), Err(BlockError::OutOfRange));
        view.write(0, &sector_of(0x5a)).expect("allowed");
        assert_eq!(
            view.write(199, &vec![0x5a; 2 * SECTOR]),
            Err(BlockError::OutOfRange),
            "the view stops at its edge even where the next partition is also writable"
        );
    }
    assert_eq!(disk.device().bytes()[300 * SECTOR], 0x5a);
    assert_eq!(disk.device().bytes()[500 * SECTOR + 200], 500u64 as u8);
    assert!(matches!(
        disk.partition(9),
        Err(BlockError::NoSuchPartition)
    ));
}

#[test]
fn a_view_of_a_kept_partition_reads_but_does_not_write() {
    let mut disk = keeping(1);
    {
        let mut view = disk.partition(1).expect("slot 1");
        let mut buf = sector_of(0);
        view.read(0, &mut buf).expect("readable");
        assert_eq!(
            refused(view.write(0, &sector_of(0xee))),
            Refusal::Kept { partition: 1 }
        );
        assert_eq!(
            view.check_write(0, 1),
            Err(BlockError::WriteRefused(Refusal::Kept { partition: 1 }))
        );
    }
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn check_write_answers_without_writing() {
    let disk = guarded();
    assert_eq!(disk.check_write(300, 200), Ok(()));
    assert!(disk.check_write(299, 2).is_err());
    assert_eq!(disk.check_write(0, 0), Err(BlockError::BadLength));
    assert!(!writes_reached_the_device(&disk));
}

#[test]
fn a_boxed_dyn_device_is_guarded_the_same_way() {
    let boxed: Box<dyn BlockDevice> = Box::new(fixture_disk());
    let (mut disk, error) = GuardedDisk::open(boxed);
    assert_eq!(error, None);
    disk.set_kept(vec![guid_of(1)]);
    assert!(disk.write(300, &sector_of(1)).is_ok());
    assert!(disk.write(100, &sector_of(1)).is_err());
    assert!(disk.write(0, &sector_of(1)).is_err());
}

// --- The installer's grant: writes inside the granted runs, and nowhere else ---

#[test]
fn a_grant_writes_inside_its_runs_even_where_the_guard_says_no() {
    let mut disk = guarded();
    assert_eq!(
        refused(disk.write(0, &sector_of(1))),
        Refusal::Unpartitioned,
        "the table is not written outside a grant"
    );
    {
        let mut granted = disk.granted(&[(0, 0)]);
        granted
            .write(0, &sector_of(5))
            .expect("the table, inside the run");
    }
    {
        let mut granted = disk.granted(&[(40, 43)]);
        granted.write(40, &sector_of(7)).expect("inside the run");
        granted
            .write(42, &vec![8u8; 2 * SECTOR])
            .expect("the end of the run");
        let mut back = sector_of(0);
        granted.read(41, &mut back).expect("reads are open");
    }
    let mut back = sector_of(0);
    disk.read(40, &mut back).expect("reads");
    assert_eq!(back[0], 7);
}

#[test]
fn a_grant_refuses_every_write_outside_its_runs_and_nothing_reaches_the_device() {
    let mut disk = guarded();
    let before = disk.device().ops().len();
    {
        let mut granted = disk.granted(&[(40, 43), (100, 100)]);
        for (lba, sectors) in [
            (39u64, 1usize),
            (44, 1),
            (43, 2),
            (41, 5),
            (0, 1),
            (101, 1),
            (u64::MAX, 1),
        ] {
            let result = granted.write(lba, &vec![9u8; sectors * SECTOR]);
            assert_eq!(
                result,
                Err(BlockError::WriteRefused(Refusal::OutsideGrant)),
                "{lba} {sectors}"
            );
        }
        assert_eq!(
            granted.check_write(44, 1),
            Err(BlockError::WriteRefused(Refusal::OutsideGrant))
        );
        assert_eq!(granted.write(40, &[]), Err(BlockError::BadLength));
        // A write that would span two runs is not inside one.
        assert!(granted.write(43, &vec![1u8; 2 * SECTOR]).is_err());
    }
    assert_eq!(
        disk.device().ops().len(),
        before,
        "a refused write never reaches the device"
    );
}

#[test]
fn a_grant_for_no_runs_writes_nothing() {
    let mut disk = guarded();
    let mut granted = disk.granted(&[]);
    assert_eq!(
        granted.write(40, &sector_of(1)),
        Err(BlockError::WriteRefused(Refusal::OutsideGrant))
    );
}

// Audit 2026-10-26 kernel L7: the registry hands out a copy of a disk per call (the installer one per sector); a copy shares the table
// snapshot instead of copying the partition table and the kept list each time, and keeps the rules it was made with.
#[test]
fn a_copy_shares_the_table_and_keeps_its_own_rules() {
    let original = guarded();
    let copy = original.clone();
    assert!(copy.shares_table_with(&original), "the table was copied");
    let mut original = original;
    original.set_kept(vec![guid_of(3)]);
    let data = copy
        .table()
        .partitions
        .iter()
        .find(|p| p.name == "RB-DATA")
        .cloned()
        .expect("the fixture's RB-DATA");
    assert!(
        copy.is_writable(&data),
        "the copy keeps the rules it was made with"
    );
    assert!(!original.is_writable(&data), "the original keeps it now");
}

/// A device that refuses writes (a stick whose driver cannot write, a write-protected medium) is refused in the layer itself, with
/// its own reason (kernel-unit 2026-11-07: after the allow-list went, such a stick took writes the device would never keep).
#[test]
fn a_read_only_device_refuses_every_write_and_says_so() {
    let mut disk = guarded();
    disk.set_read_only_device();
    assert_eq!(
        refused(disk.write(300, &sector_of(1))),
        Refusal::ReadOnlyDevice
    );
    assert!(!writes_reached_the_device(&disk));
    let p = disk.table().partitions[0].clone();
    assert!(!disk.is_writable(&p));
    let mut buf = sector_of(0);
    disk.read(300, &mut buf).expect("reads stay open");
}
