// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `check_disk`, the `sgdisk -v` equivalent: each problem it looks for is reported in words.

mod disk_common;

use disk_common::{Img, SS, new_image, put_table, write};
use installplan::gptwrite::Entry;
use stickwriter::fake::FakeDisk;
use stickwriter::gpt::check_disk;

fn good_stick(img: &Img, sectors: u64) -> Vec<u8> {
    let mut disk = FakeDisk::new(SS as u32, sectors);
    write(&mut disk, img).expect("written");
    disk.durable_bytes().to_vec()
}

fn problems(bytes: Vec<u8>) -> Vec<String> {
    let mut disk = FakeDisk::from_bytes(SS as u32, bytes);
    match check_disk(&mut disk) {
        Ok(()) => Vec::new(),
        Err(p) => p,
    }
}

fn reports(bytes: Vec<u8>, words: &str) {
    let found = problems(bytes);
    assert!(
        found.iter().any(|p| p.contains(words)),
        "expected {words:?} in {found:?}"
    );
}

fn entries_of(img: &Img) -> Vec<Entry> {
    img.table
        .partitions
        .iter()
        .map(|p| Entry {
            slot: p.index,
            type_guid: p.type_guid,
            guid: p.guid,
            first: p.first,
            last: p.last,
            attributes: p.attributes,
            name: p.name.clone(),
        })
        .collect()
}

#[test]
fn a_good_stick_has_no_problems() {
    let img = new_image();
    assert!(problems(good_stick(&img, 2 * img.sectors() + 1)).is_empty());
}

#[test]
fn a_missing_backup_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    let len = bytes.len();
    bytes[len - SS..].fill(0);
    reports(bytes, "The backup partition table");
}

#[test]
fn a_backup_left_at_the_images_end_on_a_bigger_stick_is_reported() {
    let img = new_image();
    let mut bytes = vec![0u8; 3 * img.bytes.len()];
    bytes[..img.bytes.len()].copy_from_slice(&img.bytes);
    let found = problems(bytes);
    assert!(
        found
            .iter()
            .any(|p| p.contains("The backup partition table")),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|p| p.contains("says the backup is at block 6143")),
        "{found:?}"
    );
}

#[test]
fn tables_that_list_different_partitions_are_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    let mut other = entries_of(&img);
    other[1].name = "RB-OTHER".into();
    // A whole valid table with the other entries, then the primary put back: only the backup differs.
    let primary = bytes[SS..34 * SS].to_vec();
    put_table(&mut bytes, &img.table.disk_guid, &other);
    bytes[SS..34 * SS].copy_from_slice(&primary);
    reports(bytes, "list different partitions");
}

#[test]
fn an_mbr_without_the_protective_entry_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    bytes[446 + 4] = 0x07;
    reports(bytes, "no protective entry (type 0xEE) starting at block 1");
}

#[test]
fn an_mbr_without_its_signature_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    bytes[511] = 0;
    reports(bytes, "no boot signature");
}

#[test]
fn a_bootable_protective_entry_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    bytes[446] = 0x80;
    reports(bytes, "protective entry is marked bootable");
}

#[test]
fn an_esp_entry_not_matching_partition_1_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    bytes[462 + 12] ^= 1; // the ESP entry's sector count
    reports(bytes, "does not cover exactly GPT partition 1");
}

#[test]
fn an_mbr_entry_matching_no_partition_is_reported() {
    let img = new_image();
    let mut bytes = good_stick(&img, 2 * img.sectors());
    bytes.copy_within(462..478, 478);
    bytes[478 + 4] = 0x83;
    bytes[478 + 8] ^= 1; // starts one sector off
    reports(bytes, "which is no GPT partition's exact range");
}

#[test]
fn an_mbr_entry_past_the_disk_is_reported() {
    let img = new_image();
    let sectors = img.sectors();
    let mut bytes = good_stick(&img, sectors);
    bytes[478] = 0;
    bytes[478 + 4] = 0x83;
    bytes[478 + 8..478 + 12].copy_from_slice(&((sectors as u32) - 10).to_le_bytes());
    bytes[478 + 12..478 + 16].copy_from_slice(&20u32.to_le_bytes());
    reports(bytes, "runs past the end of the disk");
}
