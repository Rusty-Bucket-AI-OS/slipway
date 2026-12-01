// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Discard (TRIM) and the health log through the block layer (decision 567): the trait's defaults say "no discard" and "no log";
//! the guard judges every range of a discard as it judges a write and sends nothing when one is refused; a partition view shifts
//! and bounds; the write-back cache writes its pending sectors out before a discard that overlaps them and forgets the sectors it
//! discards.

mod common;

use common::*;
use rb_block::{BlockDevice, BlockError, DiskOp, GuardedDisk, MemDisk, Refusal, WriteBackCache};

const SECTOR: usize = 512;

/// A device with only the required calls: what a driver with no TRIM and no health log looks like.
struct Bare;

impl BlockDevice for Bare {
    fn sector_size(&self) -> u32 {
        512
    }

    fn sector_count(&self) -> u64 {
        8
    }

    fn read(&mut self, _lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        buf.fill(0);
        Ok(())
    }

    fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// The fixture disk, taking discards, behind the guard.
fn trimming() -> GuardedDisk<MemDisk> {
    let mut disk = fixture_disk();
    disk.set_discard(true);
    let (disk, error) = GuardedDisk::open(disk);
    assert_eq!(error, None, "the fixture table is good");
    disk
}

fn discards(ops: &[DiskOp]) -> Vec<(u64, u64)> {
    ops.iter()
        .filter_map(|op| match op {
            DiskOp::Discard { lba, sectors } => Some((*lba, *sectors)),
            _ => None,
        })
        .collect()
}

fn refusal(result: Result<u64, BlockError>) -> Refusal {
    match result {
        Err(BlockError::WriteRefused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn the_defaults_are_no_discard_and_no_health_log() {
    let mut bare = Bare;
    assert_eq!(bare.discard(&[(0, 4)]), Ok(0));
    assert_eq!(bare.health_log(), None);
    let mut boxed: Box<dyn BlockDevice> = Box::new(Bare);
    assert_eq!(
        boxed.discard(&[(0, 4)]),
        Ok(0),
        "a box forwards the default"
    );
    assert_eq!(boxed.health_log(), None);
}

#[test]
fn a_disk_without_trim_is_left_alone_quietly() {
    let (mut disk, _) = GuardedDisk::open(fixture_disk());
    assert_eq!(disk.discard(&[(310, 10)]), Ok(0));
    assert!(discards(disk.device().ops()).is_empty());
    let byte = 310 * SECTOR + 200;
    assert_eq!(
        disk.device().bytes()[byte],
        310u64 as u8,
        "nothing was lost"
    );
}

#[test]
fn a_discard_inside_one_partition_reaches_the_drive() {
    let mut disk = trimming();
    assert_eq!(disk.discard(&[(310, 10), (40, 5)]), Ok(15));
    assert_eq!(discards(disk.device().ops()), vec![(310, 10), (40, 5)]);
    assert_eq!(disk.device().bytes()[315 * SECTOR + 200], 0);
    assert_eq!(
        disk.device().bytes()[320 * SECTOR + 200],
        320u64 as u8,
        "only the range"
    );
}

#[test]
fn the_guard_refuses_a_discard_outside_a_partition_and_sends_nothing() {
    let mut disk = trimming();
    // The table and the gap before the first partition.
    assert_eq!(refusal(disk.discard(&[(0, 10)])), Refusal::Unpartitioned);
    // Across two partitions.
    assert_eq!(refusal(disk.discard(&[(290, 20)])), Refusal::Straddles);
    // One good range does not carry a bad one: the whole call is refused.
    assert_eq!(
        refusal(disk.discard(&[(310, 4), (900, 4)])),
        Refusal::Unpartitioned
    );
    assert_eq!(disk.discard(&[(1020, 10)]), Err(BlockError::OutOfRange));
    assert!(
        discards(disk.device().ops()).is_empty(),
        "nothing reached the drive"
    );
}

#[test]
fn the_guard_refuses_a_discard_of_a_kept_partition() {
    let mut disk = trimming();
    disk.set_kept(vec![guid_of(3)]);
    assert_eq!(
        refusal(disk.discard(&[(310, 4)])),
        Refusal::Kept { partition: 3 }
    );
    assert!(discards(disk.device().ops()).is_empty());
}

#[test]
fn a_partition_view_bounds_and_shifts_a_discard() {
    let mut disk = trimming();
    let mut view = disk.partition(3).expect("RB-DATA");
    assert_eq!(view.discard(&[(10, 5)]), Ok(5));
    assert_eq!(
        view.discard(&[(195, 10)]),
        Err(BlockError::OutOfRange),
        "past the partition's end"
    );
    assert_eq!(discards(disk.device().ops()), vec![(310, 5)]);
}

#[test]
fn a_grant_refuses_a_discard_outside_its_runs() {
    let mut disk = trimming();
    let mut granted = disk.granted(&[(300, 399)]);
    assert_eq!(
        refusal(granted.discard(&[(390, 20)])),
        Refusal::OutsideGrant
    );
    assert_eq!(granted.discard(&[(300, 100)]), Ok(100));
    assert_eq!(discards(disk.device().ops()), vec![(300, 100)]);
}

#[test]
fn the_cache_writes_pending_sectors_out_before_an_overlapping_discard() {
    let mut cache = WriteBackCache::new(trimming(), 64);
    cache.write(312, &vec![0xAB; SECTOR]).expect("held");
    cache.write(600, &vec![0xCD; SECTOR]).expect("held");
    assert_eq!(cache.dirty(), 2);
    assert_eq!(cache.discard(&[(310, 10)]), Ok(10));
    let ops: Vec<DiskOp> = cache.device().device().ops().to_vec();
    let write = ops.iter().position(|op| {
        *op == DiskOp::Write {
            lba: 312,
            sectors: 1,
        }
    });
    let discard = ops.iter().position(|op| {
        *op == DiskOp::Discard {
            lba: 310,
            sectors: 10,
        }
    });
    assert!(
        write.expect("written") < discard.expect("discarded"),
        "{ops:?}"
    );
    assert_eq!(
        cache.dirty(),
        0,
        "every pending write went out first, in order"
    );
    // The discarded sector is not served from the cache any more: it reads as the drive has it.
    let mut buf = vec![0xFF; SECTOR];
    cache.read(312, &mut buf).expect("read");
    assert!(buf.iter().all(|&b| b == 0), "the stale copy was dropped");
    let mut kept = vec![0u8; SECTOR];
    cache.read(600, &mut kept).expect("read");
    assert!(
        kept.iter().all(|&b| b == 0xCD),
        "a sector outside the range keeps its data"
    );
}

#[test]
fn a_discard_elsewhere_leaves_pending_writes_pending() {
    let mut cache = WriteBackCache::new(trimming(), 64);
    cache.write(600, &vec![0xCD; SECTOR]).expect("held");
    assert_eq!(cache.discard(&[(310, 10)]), Ok(10));
    assert_eq!(
        cache.dirty(),
        1,
        "no flush for a discard that does not overlap"
    );
}

#[test]
fn the_cache_refuses_a_discard_the_guard_refuses_before_writing_anything() {
    let mut cache = WriteBackCache::new(trimming(), 64);
    cache.write(312, &vec![0xAB; SECTOR]).expect("held");
    let refused = cache.discard(&[(312, 1), (0, 10)]);
    assert_eq!(
        refused,
        Err(BlockError::WriteRefused(Refusal::Unpartitioned))
    );
    assert_eq!(cache.dirty(), 1, "nothing moved");
    let ops = cache.device().device().ops();
    assert!(
        !ops.iter()
            .any(|op| matches!(op, DiskOp::Write { .. } | DiskOp::Discard { .. }))
    );
}

#[test]
fn the_health_log_passes_through_every_layer() {
    let mut disk = fixture_disk();
    disk.set_health(Some(vec![7u8; 512]));
    let (guarded, _) = GuardedDisk::open(disk);
    let mut cache: Box<dyn BlockDevice> = Box::new(WriteBackCache::new(guarded, 8));
    assert_eq!(cache.health_log().map(|log| log.len()), Some(512));
}
