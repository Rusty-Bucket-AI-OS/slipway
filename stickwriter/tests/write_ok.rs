// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A written stick of any size ends with a valid GPT at its real end, the image's hybrid MBR byte for byte, and every
//! partition equal to the image's; `sgdisk -v` agrees when it is installed.

mod disk_common;

use disk_common::{Img, SS, new_image, read_tables, write};
use stickwriter::fake::FakeDisk;
use stickwriter::gpt::check_disk;

fn written(img: &Img, sectors: u64) -> FakeDisk {
    let mut disk = FakeDisk::new(SS as u32, sectors);
    write(&mut disk, img).expect("the image is written");
    FakeDisk::from_bytes(SS as u32, disk.durable_bytes().to_vec())
}

fn assert_good_stick(img: &Img, sectors: u64) {
    let mut disk = written(img, sectors);
    let bytes = disk.durable_bytes().to_vec();
    assert_eq!(check_disk(&mut disk), Ok(()), "{sectors} sectors");
    let (primary, backup) = read_tables(&bytes);
    let (primary, backup) = (
        primary.expect("primary"),
        backup.expect("backup at the end"),
    );
    assert_eq!(primary, backup);
    assert_eq!(primary.disk_guid, img.table.disk_guid);
    assert_eq!(primary.partitions, img.table.partitions);
    let backup_header = &bytes[(sectors as usize - 1) * SS..];
    let entries_lba = u64::from_le_bytes(backup_header[72..80].try_into().expect("8 bytes"));
    assert_eq!(
        entries_lba,
        sectors - 33,
        "the backup entries sit right before its header"
    );
    assert_eq!(
        &bytes[..SS],
        img.sector0(),
        "the hybrid MBR is copied unchanged"
    );
    for p in &img.table.partitions {
        let r = p.first as usize * SS..(p.last as usize + 1) * SS;
        assert!(
            bytes[r.clone()] == img.bytes[r],
            "partition {} differs",
            p.index
        );
    }
    sgdisk_agrees(&bytes, sectors);
}

fn sgdisk_agrees(bytes: &[u8], sectors: u64) {
    let Ok(out) = std::process::Command::new("which").arg("sgdisk").output() else {
        println!("note: `which` is missing; sgdisk check skipped");
        return;
    };
    if !out.status.success() {
        println!("note: sgdisk is not installed; its check is skipped");
        return;
    }
    let path = std::env::temp_dir().join(format!(
        "rb-stickwriter-{}-{sectors}.img",
        std::process::id()
    ));
    std::fs::write(&path, bytes).expect("temp file");
    let out = std::process::Command::new("sgdisk")
        .arg("-v")
        .arg(&path)
        .output();
    let _ = std::fs::remove_file(&path);
    let out = out.expect("sgdisk runs");
    let text = String::from_utf8_lossy(&out.stdout);
    println!("sgdisk -v ({sectors} sectors): {text}");
    assert!(text.contains("No problems found"), "sgdisk -v: {text}");
}

#[test]
fn two_sticks_written_from_one_image_each_get_their_own_identity() {
    // AUD-2026-11-15-191: the kernel knows its own stick by the disk GUID, so no two written sticks may share one.
    let img = new_image();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let mut disk = FakeDisk::new(SS as u32, 2 * img.sectors());
        stickwriter::write::write_image(
            &mut disk,
            &mut img.bytes.as_slice(),
            &stickwriter::write::WriteOptions::default(),
            &mut |_| {},
            &|| false,
        )
        .expect("written");
        let bytes = disk.durable_bytes().to_vec();
        let mut checked = FakeDisk::from_bytes(SS as u32, bytes.clone());
        assert_eq!(check_disk(&mut checked), Ok(()));
        let primary = read_tables(&bytes).0.expect("primary");
        assert_ne!(primary.disk_guid, img.table.disk_guid);
        for (p, i) in primary.partitions.iter().zip(&img.table.partitions) {
            assert_ne!(p.guid, i.guid, "partition {} has its own GUID", p.index);
            assert_eq!(
                (p.type_guid, p.first, p.last, &p.name),
                (i.type_guid, i.first, i.last, &i.name)
            );
        }
        ids.push(primary.disk_guid);
    }
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn a_stick_three_times_the_image_gets_its_table_at_its_real_end() {
    let img = new_image();
    assert_good_stick(&img, 3 * img.sectors());
}

#[test]
fn a_stick_of_an_odd_size_gets_its_table_at_its_real_end() {
    let img = new_image();
    // 3 images and 777 sectors: not a whole number of MiB.
    assert_good_stick(&img, 3 * img.sectors() + 777);
}

#[test]
fn a_stick_exactly_the_images_size_is_written_whole() {
    let img = new_image();
    assert_good_stick(&img, img.sectors());
}

#[test]
fn a_stick_holding_an_older_stick_is_overwritten_cleanly() {
    let img = new_image();
    let old = disk_common::old_image();
    let mut disk = disk_common::stick_with(&old, 2 * img.sectors() + 5);
    write(&mut disk, &img).expect("written over the old stick");
    let bytes = disk.durable_bytes().to_vec();
    assert_eq!(
        disk_common::judge(&bytes, &[&img]),
        Ok(disk_common::Left::Boots)
    );
}
