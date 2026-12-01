// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AUD-2026-11-15-195: an appliance stick written again keeps its data partition (the person's system) when it lies past the
//! new image, and a write that would cover it is refused before anything is written.

mod disk_common;

use disk_common::{SS, new_image, put_table, read_tables, write};
use installplan::gptwrite::Entry;
use stickwriter::fake::{FakeDisk, Op};
use stickwriter::write::{DATA_PARTITION, WriteError};

const STICK: u64 = 20_000;

/// A stick of [`STICK`] sectors already holding an image's two partitions and an appliance data partition from `first` to the
/// table's end, its bytes a pattern.
fn appliance_stick(first: u64) -> FakeDisk {
    let mut bytes = vec![0u8; STICK as usize * SS];
    let data = Entry {
        slot: 3,
        type_guid: [0x42; 16],
        guid: [0x77; 16],
        first,
        last: STICK - 40,
        attributes: 0,
        name: DATA_PARTITION.into(),
    };
    let esp = Entry {
        slot: 1,
        type_guid: [1; 16],
        guid: [2; 16],
        first: 2048,
        last: 4095,
        attributes: 0,
        name: "EFI System".into(),
    };
    for (i, b) in bytes[first as usize * SS..(STICK as usize - 40) * SS]
        .iter_mut()
        .enumerate()
    {
        *b = (i % 251) as u8;
    }
    put_table(&mut bytes, &[9; 16], &[esp, data]);
    FakeDisk::from_bytes(SS as u32, bytes)
}

#[test]
fn an_appliance_sticks_data_partition_past_the_image_is_kept_as_it_was() {
    let img = new_image();
    let mut disk = appliance_stick(10_000);
    let before = disk.bytes()[10_000 * SS..(STICK as usize - 40) * SS].to_vec();
    write(&mut disk, &img).expect("written");
    let (primary, backup) = read_tables(disk.durable_bytes());
    let primary = primary.expect("the primary reads");
    assert_eq!(Some(&primary), backup.as_ref(), "both tables agree");
    let kept = primary
        .partitions
        .iter()
        .find(|p| p.name == DATA_PARTITION)
        .expect("the data partition is still in the table");
    assert_eq!(
        (kept.guid, kept.first, kept.last, kept.type_guid),
        ([0x77; 16], 10_000, STICK - 40, [0x42; 16])
    );
    assert_ne!(kept.index, 1);
    assert_ne!(kept.index, 2, "a slot the image uses is not taken");
    assert_eq!(
        &disk.durable_bytes()[10_000 * SS..(STICK as usize - 40) * SS],
        &before[..],
        "the person's data is untouched"
    );
}

#[test]
fn a_write_that_would_cover_the_data_partition_is_refused_before_any_write() {
    let img = new_image();
    let mut disk = appliance_stick(5_000);
    let e = write(&mut disk, &img).expect_err("refused");
    assert_eq!(e, WriteError::ApplianceData);
    assert!(
        !disk.ops().iter().any(|op| matches!(op, Op::Write { .. })),
        "nothing written: {:?}",
        disk.ops()
    );
    assert!(
        e.to_string().contains("appliance mode") && e.to_string().contains("nothing was written")
    );
}
