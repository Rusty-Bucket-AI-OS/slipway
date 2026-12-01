// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The write-back cache: reads and writes stay coherent, a flush writes in ascending order and
//! then flushes the device, and a write the guard refuses is never held.

mod common;

use common::*;
use rb_block::{BlockDevice, BlockError, DiskOp, GuardedDisk, MemDisk, Refusal, WriteBackCache};

const SECTOR: usize = 512;

fn sector_of(byte: u8) -> Vec<u8> {
    vec![byte; SECTOR]
}

fn device_writes(ops: &[DiskOp]) -> Vec<DiskOp> {
    ops.iter()
        .copied()
        .filter(|op| !matches!(op, DiskOp::Read { .. }))
        .collect()
}

#[test]
fn a_second_read_is_served_from_the_cache() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    let mut buf = vec![0u8; 3 * SECTOR];
    cache.read(300, &mut buf).expect("miss");
    let reads = cache.device().ops().len();
    assert_eq!(reads, 1, "three missing sectors are one device read");
    let mut again = vec![0u8; 3 * SECTOR];
    cache.read(300, &mut again).expect("hit");
    assert_eq!(cache.device().ops().len(), reads, "no device traffic");
    assert_eq!(buf, again);
    assert_eq!(buf[SECTOR + 200], 301u64 as u8);
}

#[test]
fn a_partly_cached_read_fetches_only_the_gaps_and_returns_the_right_bytes() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    let mut one = sector_of(0);
    cache.read(302, &mut one).expect("warm one in the middle");
    let mut buf = vec![0u8; 5 * SECTOR];
    cache.read(300, &mut buf).expect("mixed");
    for i in 0..5usize {
        assert_eq!(buf[i * SECTOR + 200], (300 + i) as u8, "sector {i}");
    }
    let reads: Vec<DiskOp> = cache.device().ops().to_vec();
    assert_eq!(
        reads,
        vec![
            DiskOp::Read {
                lba: 302,
                sectors: 1
            },
            DiskOp::Read {
                lba: 300,
                sectors: 2
            },
            DiskOp::Read {
                lba: 303,
                sectors: 2
            },
        ]
    );
}

#[test]
fn a_write_is_held_visible_to_reads_and_reaches_the_device_on_flush() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    cache.write(320, &sector_of(0x77)).expect("held");
    assert_eq!(cache.dirty(), 1);
    assert!(
        device_writes(cache.device().ops()).is_empty(),
        "nothing written yet"
    );
    let mut buf = sector_of(0);
    cache.read(320, &mut buf).expect("read back");
    assert_eq!(buf, sector_of(0x77), "the cache is coherent");
    assert_eq!(
        cache.device().bytes()[320 * SECTOR + 200],
        320u64 as u8,
        "disk unchanged"
    );
    cache.flush().expect("flush");
    assert_eq!(cache.dirty(), 0);
    assert_eq!(cache.device().bytes()[320 * SECTOR + 200], 0x77);
}

#[test]
fn an_overwrite_replaces_the_held_sector() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    cache.write(320, &vec![1u8; 2 * SECTOR]).expect("first");
    cache.write(321, &sector_of(2)).expect("second");
    assert_eq!(cache.dirty(), 2);
    let mut buf = vec![0u8; 2 * SECTOR];
    cache.read(320, &mut buf).expect("read");
    assert_eq!((buf[0], buf[SECTOR]), (1, 2));
}

#[test]
fn flush_writes_in_ascending_order_coalesces_runs_then_flushes_the_device() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    for lba in [305u64, 301, 302, 400, 300] {
        cache.write(lba, &sector_of(lba as u8)).expect("held");
    }
    cache.flush().expect("flush");
    assert_eq!(
        device_writes(cache.device().ops()),
        vec![
            DiskOp::Write {
                lba: 300,
                sectors: 3
            },
            DiskOp::Write {
                lba: 305,
                sectors: 1
            },
            DiskOp::Write {
                lba: 400,
                sectors: 1
            },
            DiskOp::Flush,
        ]
    );
    assert_eq!(cache.device().bytes()[302 * SECTOR], 302u64 as u8);
}

#[test]
fn a_flush_with_nothing_dirty_still_flushes_the_device_once() {
    let mut cache = WriteBackCache::new(fixture_disk(), 8);
    cache.flush().expect("flush");
    assert_eq!(device_writes(cache.device().ops()), vec![DiskOp::Flush]);
}

#[test]
fn a_failed_write_keeps_the_sectors_dirty_and_a_retry_succeeds() {
    let mut raw = fixture_disk();
    raw.fail_writes_at(Some(302));
    let mut cache = WriteBackCache::new(raw, 64);
    for lba in [300u64, 301, 302, 305] {
        cache.write(lba, &sector_of(0x44)).expect("held");
    }
    assert_eq!(
        cache.flush(),
        Err(BlockError::Device("injected write failure"))
    );
    assert_eq!(cache.dirty(), 4, "nothing is lost");
    assert_eq!(cache.device().bytes()[305 * SECTOR + 200], 305u64 as u8);
    // The cache has no handle to un-fail the device, so rebuild around the same bytes.
    let mut healed = MemDisk::new(512, SECTORS);
    healed.bytes_mut().copy_from_slice(cache.device().bytes());
    let mut again = WriteBackCache::new(healed, 64);
    again.write(302, &sector_of(0x44)).expect("held");
    again.flush().expect("flush");
    assert_eq!(again.device().bytes()[302 * SECTOR + 3], 0x44);
}

#[test]
fn discard_drops_the_unwritten_sectors_only() {
    let mut cache = WriteBackCache::new(fixture_disk(), 64);
    let mut buf = sector_of(0);
    cache.read(10, &mut buf).expect("a clean sector");
    cache.write(320, &sector_of(9)).expect("held");
    assert_eq!(cache.discard_dirty(), 1);
    assert_eq!(cache.dirty(), 0);
    assert_eq!(cache.cached(), 1);
    cache.read(320, &mut buf).expect("read");
    assert_eq!(buf[200], 320u64 as u8, "the dropped write is gone");
}

#[test]
fn a_small_cache_flushes_to_make_room_and_loses_nothing() {
    let mut cache = WriteBackCache::new(fixture_disk(), 4);
    for lba in 300..312u64 {
        cache
            .write(lba, &sector_of(lba as u8 ^ 0x80))
            .expect("held");
        assert!(cache.cached() <= 4);
    }
    let mut buf = vec![0u8; 12 * SECTOR];
    cache.read(300, &mut buf).expect("read all");
    for i in 0..12usize {
        assert_eq!(buf[i * SECTOR], (300 + i) as u8 ^ 0x80, "sector {i}");
    }
    cache.flush().expect("flush");
    for i in 0..12usize {
        assert_eq!(
            cache.device().bytes()[(300 + i) * SECTOR],
            (300 + i) as u8 ^ 0x80
        );
    }
}

#[test]
fn clean_sectors_are_dropped_before_dirty_ones_are_flushed() {
    let mut cache = WriteBackCache::new(fixture_disk(), 2);
    let mut buf = sector_of(0);
    cache.read(10, &mut buf).expect("clean one");
    cache.write(320, &sector_of(1)).expect("dirty one");
    cache
        .write(321, &sector_of(2))
        .expect("evicts the clean one");
    assert!(
        device_writes(cache.device().ops()).is_empty(),
        "no write was needed to make room"
    );
    assert_eq!(cache.dirty(), 2);
}

#[test]
fn bad_arguments_are_typed_errors() {
    let mut cache = WriteBackCache::new(fixture_disk(), 8);
    assert_eq!(cache.write(0, &[]), Err(BlockError::BadLength));
    assert_eq!(cache.write(0, &[1u8; 10]), Err(BlockError::BadLength));
    assert_eq!(
        cache.write(SECTORS, &sector_of(1)),
        Err(BlockError::OutOfRange)
    );
    let mut buf = sector_of(0);
    assert_eq!(cache.read(SECTORS, &mut buf), Err(BlockError::OutOfRange));
    assert_eq!(cache.dirty(), 0);
}

fn guarded_cache() -> WriteBackCache<GuardedDisk<MemDisk>> {
    let (mut disk, error) = GuardedDisk::open(fixture_disk());
    assert_eq!(error, None);
    // (Every partition but the kept ones is writable: keep all but RB-DATA, slot 3, so the guard has something to refuse.)
    disk.set_kept(vec![guid_of(1), guid_of(2), guid_of(4)]);
    WriteBackCache::new(disk, 64)
}

#[test]
fn the_cache_never_holds_a_write_the_guard_refuses() {
    let mut cache = guarded_cache();
    for lba in [34u64, 250, 500, 0] {
        let result = cache.write(lba, &sector_of(0xee));
        assert!(
            matches!(result, Err(BlockError::WriteRefused(_))),
            "block {lba}: {result:?}"
        );
    }
    assert_eq!(
        cache.write(490, &vec![0xee; 20 * SECTOR]),
        Err(BlockError::WriteRefused(Refusal::Kept { partition: 4 }))
    );
    assert_eq!(cache.dirty(), 0, "nothing was held");
    assert_eq!(cache.cached(), 0);
    cache.flush().expect("flush");
    let ops = device_writes(cache.device().device().ops());
    assert_eq!(ops, vec![DiskOp::Flush], "no write reached the disk");
}

#[test]
fn the_cache_passes_writable_writes_through_the_guard_on_flush() {
    let mut cache = guarded_cache();
    cache.write(301, &sector_of(0x31)).expect("allowed");
    cache.write(300, &sector_of(0x30)).expect("allowed");
    cache.flush().expect("flush");
    assert_eq!(
        device_writes(cache.device().device().ops()),
        vec![
            DiskOp::Write {
                lba: 300,
                sectors: 2
            },
            DiskOp::Flush
        ]
    );
    let bytes = cache.device().device().bytes();
    assert_eq!((bytes[300 * SECTOR], bytes[301 * SECTOR]), (0x30, 0x31));
}
