// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mending a primary table a power cut left half written, and recognizing a plan whose table is already on the disk.

use installplan::ApplyError;
use installplan::gptwrite::{self, Entry};
use installplan::recover::{Repair, repair_primary};
use rb_block::{BlockDevice, MemDisk, Table};

const SECTORS: u64 = 4096;

fn entry(slot: u32, seed: u8, first: u64, last: u64, name: &str) -> Entry {
    Entry {
        slot,
        type_guid: [0xaa; 16],
        guid: [seed; 16],
        first,
        last,
        attributes: 0,
        name: name.into(),
    }
}

/// A disk with a whole table at both ends.
fn disk() -> MemDisk {
    let mut d = MemDisk::new(512, SECTORS);
    let entries = [
        entry(1, 1, 100, 999, "one"),
        entry(3, 3, 1000, 1999, "three"),
    ];
    let t = gptwrite::build(512, SECTORS, &[0xd1; 16], &entries).expect("fits");
    d.write(1, &t.primary_header).expect("writes");
    d.write(2, &t.primary_entries).expect("writes");
    d.write(t.backup_entries_lba, &t.entries).expect("writes");
    d.write(SECTORS - 1, &t.backup_header).expect("writes");
    d
}

#[test]
fn the_backup_reads_like_the_primary() {
    let mut d = disk();
    assert_eq!(Table::read_backup(&mut d), Table::read(&mut d));
}

#[test]
fn a_healthy_table_is_left_alone() {
    let mut d = disk();
    let before = d.bytes_mut().to_vec();
    assert_eq!(repair_primary(&mut d), Ok(Repair::Healthy));
    assert_eq!(d.bytes_mut(), &before[..], "nothing was written");
}

#[test]
fn a_primary_whose_entries_changed_under_its_header_is_rebuilt_from_the_backup() {
    let mut d = disk();
    let want = Table::read(&mut d).expect("whole");
    // The cut: the primary's entries are the new ones, its header is still the old one (here: the entries are damaged).
    d.write(2, &vec![0x5a; 16 * 1024]).expect("writes");
    assert!(Table::read(&mut d).is_err());
    assert_eq!(repair_primary(&mut d), Ok(Repair::Repaired));
    assert_eq!(Table::read(&mut d), Ok(want));
}

// 💥 AUD-2026-11-15-163: a backup of another shape (here 64 entries) is not rebuilt as 128: refused in words, nothing written.
#[test]
fn forced_failure_a_backup_of_another_shape_is_not_copied_over_the_primary() {
    let mut d = disk();
    d.write(2, &vec![0x5a; 16 * 1024]).expect("writes");
    let last = (SECTORS - 1) as usize * 512;
    {
        let bytes = d.bytes_mut();
        let lba = u64::from_le_bytes(bytes[last + 72..last + 80].try_into().unwrap()) as usize;
        let entries_crc = rb_block::crc::crc32(&bytes[lba * 512..lba * 512 + 64 * 128]);
        let header = &mut bytes[last..last + 512];
        header[80..84].copy_from_slice(&64u32.to_le_bytes());
        header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
        header[16..20].fill(0);
        let size = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
        let crc = rb_block::crc::crc32(&header[..size]);
        header[16..20].copy_from_slice(&crc.to_le_bytes());
    }
    let before = d.bytes_mut().to_vec();
    assert!(matches!(
        repair_primary(&mut d),
        Err(ApplyError::Geometry(why)) if why.contains("unusual shape")
    ));
    assert_eq!(d.bytes_mut(), &before[..], "nothing was written");
}

#[test]
fn a_disk_with_no_table_has_nothing_to_mend_and_nothing_is_written() {
    let mut d = MemDisk::new(512, SECTORS);
    assert!(matches!(repair_primary(&mut d), Err(ApplyError::Stale(_))));
    assert!(d.bytes_mut().iter().all(|b| *b == 0));
}

#[test]
fn when_both_copies_are_damaged_nothing_is_written() {
    let mut d = disk();
    d.write(2, &vec![0x5a; 16 * 1024]).expect("writes");
    d.write(SECTORS - 1 - 32, &vec![0x5a; 16 * 1024])
        .expect("writes");
    let before = d.bytes_mut().to_vec();
    assert!(matches!(repair_primary(&mut d), Err(ApplyError::Stale(_))));
    assert_eq!(d.bytes_mut(), &before[..]);
}
