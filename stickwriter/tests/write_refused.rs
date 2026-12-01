// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What stops a write: the checks before anything is written, a stick that reads back wrong, write-protected or pulled
//! out, and the person's cancel; and the progress reports.

mod disk_common;

use std::cell::Cell;

use disk_common::{Left, SS, judge, new_image, old_image, stick_with};
use stickwriter::DiskError;
use stickwriter::fake::{FakeDisk, Op};
use stickwriter::progress::{Progress, Stage};
use stickwriter::write::{WriteError, WriteOptions, check_fits, write_image};

fn no_writes(disk: &FakeDisk) -> bool {
    !disk.ops().iter().any(|op| matches!(op, Op::Write { .. }))
}

fn write_bytes(disk: &mut FakeDisk, image: &[u8]) -> Result<(), WriteError> {
    let options = WriteOptions {
        chunk_bytes: 64 << 10,
        identity: None,
    };
    write_image(disk, &mut &image[..], &options, &mut |_| {}, &|| false)
}

#[test]
fn a_stick_smaller_than_the_image_is_refused_before_any_write() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, img.sectors() - 1);
    let e = write_bytes(&mut disk, &img.bytes).expect_err("too small");
    assert_eq!(
        e,
        WriteError::TooSmall {
            need: img.bytes.len() as u64,
            have: (img.sectors() - 1) * SS as u64
        }
    );
    assert!(disk.ops().is_empty(), "nothing touched: {:?}", disk.ops());
    assert!(
        e.to_string()
            .starts_with("the stick is too small: it has 3.1 MB")
    );
}

#[test]
fn a_stick_with_4096_byte_sectors_is_refused() {
    let img = new_image();
    let mut disk = FakeDisk::new(4096, img.sectors());
    let e = write_bytes(&mut disk, &img.bytes).expect_err("4K sectors");
    assert_eq!(e, WriteError::SectorSize { disk: 4096 });
    assert!(disk.ops().is_empty());
    assert_eq!(check_fits(1 << 20, 4096, 512), Ok(()));
    assert!(matches!(
        check_fits(1 << 20, 2047, 512),
        Err(WriteError::TooSmall { .. })
    ));
}

#[test]
fn an_image_with_a_damaged_table_is_refused_before_any_write() {
    let mut img = new_image();
    img.bytes[2 * SS + 40] ^= 1; // the first entry's sectors: the entry CRC no longer matches
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    let e = write_bytes(&mut disk, &img.bytes).expect_err("bad table");
    assert!(
        matches!(&e, WriteError::BadImage(why) if why.contains("checksum")),
        "{e}"
    );
    assert!(no_writes(&disk));
}

#[test]
fn an_image_without_the_hybrid_mbr_is_refused_before_any_write() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    let mut no_sig = img.bytes.clone();
    no_sig[510] = 0;
    let mut no_protective = img.bytes.clone();
    no_protective[446 + 4] = 0x07;
    let mut wrong_esp = img.bytes.clone();
    wrong_esp[462 + 12] ^= 1;
    for bad in [&no_sig, &no_protective, &wrong_esp] {
        let e = write_bytes(&mut disk, bad).expect_err("no hybrid MBR");
        assert!(
            matches!(&e, WriteError::BadImage(why) if why.contains("MBR")),
            "{e}"
        );
        assert!(no_writes(&disk));
    }
}

#[test]
fn a_short_image_file_is_a_read_failure_not_a_bad_image() {
    struct Failing;
    impl stickwriter::ImageSource for Failing {
        fn len(&self) -> u64 {
            3 << 20
        }
        fn read_at(&mut self, _: u64, _: &mut [u8]) -> std::io::Result<()> {
            Err(std::io::Error::other("the network share went away"))
        }
    }
    let mut disk = FakeDisk::new(SS as u32, 8192);
    let options = WriteOptions::default();
    let e =
        write_image(&mut disk, &mut Failing, &options, &mut |_| {}, &|| false).expect_err("fails");
    assert!(
        matches!(&e, WriteError::Image(why) if why.contains("went away")),
        "{e}"
    );
}

#[test]
fn a_sector_that_reads_back_wrong_is_reported_with_its_place() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    disk.corrupt_writes_at(5000);
    let e = write_bytes(&mut disk, &img.bytes).expect_err("mismatch");
    assert_eq!(e, WriteError::Mismatch { lba: 5000 });
    assert_eq!(
        judge(disk.durable_bytes(), &[&img]),
        Ok(Left::Blank),
        "no table was written"
    );
}

#[test]
fn a_write_protected_stick_is_reported_in_words() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    disk.write_protected = true;
    let e = write_bytes(&mut disk, &img.bytes).expect_err("protected");
    assert_eq!(e, WriteError::Disk(DiskError::WriteProtected));
    assert!(e.to_string().contains("write-protected"));
}

#[test]
fn a_stick_pulled_out_mid_write_is_reported_as_gone() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    disk.unplug_after_writes(10);
    let e = write_bytes(&mut disk, &img.bytes).expect_err("gone");
    assert_eq!(e, WriteError::Disk(DiskError::Gone));
}

#[test]
fn a_cancel_mid_body_stops_and_leaves_the_old_stick_plainly_blank() {
    let img = new_image();
    let mut disk = stick_with(&old_image(), 2 * img.sectors());
    let asked = Cell::new(0);
    let cancelled = || {
        asked.set(asked.get() + 1);
        asked.get() > 5
    };
    let options = WriteOptions {
        chunk_bytes: 64 << 10,
        identity: None,
    };
    let e = write_image(
        &mut disk,
        &mut img.bytes.as_slice(),
        &options,
        &mut |_| {},
        &cancelled,
    );
    assert_eq!(e, Err(WriteError::Cancelled));
    let writes = disk
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Write { .. }))
        .count();
    assert_eq!(writes, 3 + 5, "the clearing writes and five chunks");
    assert_eq!(judge(disk.bytes(), &[&img]), Ok(Left::Blank));
}

#[test]
fn progress_comes_stage_by_stage_and_ends_at_each_total() {
    let img = new_image();
    let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
    let mut seen: Vec<Progress> = Vec::new();
    let options = WriteOptions {
        chunk_bytes: 64 << 10,
        identity: None,
    };
    write_image(
        &mut disk,
        &mut img.bytes.as_slice(),
        &options,
        &mut |p| seen.push(p),
        &|| false,
    )
    .expect("written");
    let order = [
        Stage::Clearing,
        Stage::Writing,
        Stage::Verifying,
        Stage::Finishing,
    ];
    let mut stages: Vec<Stage> = seen.iter().map(|p| p.stage).collect();
    stages.dedup();
    assert_eq!(stages, order);
    for stage in order {
        let reports: Vec<&Progress> = seen.iter().filter(|p| p.stage == stage).collect();
        assert_eq!(reports[0].done, 0, "{stage:?} starts at 0");
        assert!(
            reports
                .windows(2)
                .all(|w| w[0].done <= w[1].done && w[0].total == w[1].total)
        );
        let last = reports[reports.len() - 1];
        assert_eq!(last.done, last.total, "{stage:?} ends at its total");
        assert!(last.total > 0);
    }
    let body = seen
        .iter()
        .find(|p| p.stage == Stage::Writing)
        .map(|p| p.total);
    assert_eq!(
        body,
        Some((6144 - 34 - 33) * SS as u64),
        "sectors 34 through the last usable"
    );
}
