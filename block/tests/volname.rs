// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Readable volume names, on the disk layouts of the fourth hardware run (the dev NUC's NVMe and the Skull's two NVMe disks).

use rb_block::gpt::guid_from_text;
use rb_block::volname::{Facts, base_name, disambiguate, disk_kind, plain, size_word};

const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const LINUX_DATA: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
const LINUX_ROOT: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
const LINUX_BOOT: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";
const WINDOWS_DATA: &str = "ebd0a2a2-b9e5-4433-87c0-68b6b72699c7";

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

fn name(type_guid: &str, gpt_name: &str, fs: &str, bytes: u64, source: &str) -> String {
    let guid = guid_from_text(type_guid);
    base_name(&Facts {
        type_guid: &guid,
        gpt_name,
        fs,
        bytes,
        disk_source: source,
    })
}

#[test]
fn the_dev_nuc_disk_gets_readable_names() {
    let nvme = "nvme 01:00.0";
    // vda1: the EFI System Partition, 600 MiB.
    assert_eq!(
        name(ESP, "EFI System Partition", "fat32", 600 * MIB, nvme),
        "efi"
    );
    // vda2 and vda3 are Fedora's /boot and /: ext4, no label, no GPT name, "Linux filesystem data".
    assert_eq!(name(LINUX_DATA, "", "ext4", GIB, nvme), "nvme-ext4-1g");
    assert_eq!(
        name(LINUX_DATA, "", "ext4", 930 * GIB + GIB / 3, nvme),
        "nvme-ext4-930g"
    );
    // vda4: a Windows data partition formatted FAT32 (a generic GPT name says nothing).
    assert_eq!(
        name(
            WINDOWS_DATA,
            "Basic data partition",
            "fat32",
            200 * MIB,
            nvme
        ),
        "nvme-fat32-200m"
    );
}

#[test]
fn the_type_guid_names_the_role_when_there_is_one() {
    let nvme = "nvme 07:00.0";
    assert_eq!(name(LINUX_ROOT, "", "ext4", 250 * GIB, nvme), "linux-root");
    assert_eq!(name(LINUX_BOOT, "", "ext4", GIB, nvme), "linux-boot");
    assert_eq!(name(ESP, "", "fat", 600 * MIB, nvme), "efi");
}

#[test]
fn a_real_partition_name_is_used_and_made_plain() {
    assert_eq!(
        name(LINUX_DATA, "rbtest-ext4", "ext4", 20 * GIB, "nvme 07:00.0"),
        "rbtest-ext4"
    );
    assert_eq!(
        name(
            LINUX_DATA,
            "My Data (old)",
            "exfat",
            GIB,
            "usb-storage 0bc2:2032"
        ),
        "my-data-old"
    );
}

#[test]
fn a_stick_and_a_virtual_disk_are_named_by_their_kind() {
    assert_eq!(
        name(
            WINDOWS_DATA,
            "",
            "exfat",
            3 * GIB + GIB / 2,
            "usb-storage abcd:1234"
        ),
        "usb-exfat-3g"
    );
    assert_eq!(
        name(LINUX_DATA, "", "ext4", 20 * GIB, "virtio-blk 00:04.0"),
        "virtio-ext4-20g"
    );
    assert_eq!(disk_kind("nvme 06:00.0"), "nvme");
    assert_eq!(disk_kind(""), "");
}

#[test]
fn an_mbr_partition_is_told_by_its_type_byte() {
    let mut esp = [0u8; 16];
    esp[0] = 0xef;
    let facts = Facts {
        type_guid: &esp,
        gpt_name: "",
        fs: "fat32",
        bytes: 100 * MIB,
        disk_source: "usb-storage 1:2",
    };
    assert_eq!(base_name(&facts), "efi");
    let mut linux = [0u8; 16];
    linux[0] = 0x83;
    let facts = Facts {
        type_guid: &linux,
        ..facts
    };
    assert_eq!(base_name(&facts), "usb-fat32-100m");
}

#[test]
fn sizes_round_down_into_the_largest_unit() {
    assert_eq!(size_word(0), "1m");
    assert_eq!(size_word(196 * MIB), "196m");
    assert_eq!(size_word(1023 * MIB), "1023m");
    assert_eq!(size_word(GIB), "1g");
    assert_eq!(size_word(2 << 40), "2t");
    assert_eq!(plain("--A  b__c--", 24), "a-b-c");
    assert_eq!(plain("abcdefgh", 3), "abc");
}

#[test]
fn equal_names_are_numbered_by_stable_id_not_by_the_order_found() {
    let bases: Vec<String> = ["efi", "efi", "nvme-ext4-1g", "efi"]
        .map(String::from)
        .to_vec();
    let ids: Vec<String> = ["bbbb@x", "aaaa@x", "cccc@x", "0000@y"]
        .map(String::from)
        .to_vec();
    // The stick (not internal) comes after the internal ones.
    let internal = [true, true, true, false];
    let got = disambiguate(&bases, &ids, &internal);
    assert_eq!(got, ["efi-2", "efi", "nvme-ext4-1g", "efi-3"]);
    // The same partitions listed in the opposite order get the same names.
    let rev = |v: &[String]| v.iter().rev().cloned().collect::<Vec<_>>();
    let flipped = disambiguate(&rev(&bases), &rev(&ids), &[false, true, true, true]);
    assert_eq!(rev(&flipped), got);
}
