// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the block layer never writes (an install stick's RB-PROVISIONS), and the end of the lab hard-deny and of the allow-list
//! (decision 441, ADR-0096): a disk laid out like the dev NUC's is written like any other, with nothing to allow first.

mod common;

use common::*;
use rb_block::lab::{self, EFI_SYSTEM};
use rb_block::{BlockDevice, BlockError, GuardedDisk, MemDisk, Refusal};

/// Eight partitions of 100 sectors; partition 1 is an EFI System partition.
fn fedora_like(efi: bool, count: usize) -> MemDisk {
    let specs: Vec<Spec> = (0..count)
        .map(|i| Spec {
            first: 40 + 110 * i as u64,
            last: 40 + 110 * i as u64 + 99,
            name: if i == 7 { "scratch" } else { "part" },
            seed: i as u8 + 1,
        })
        .collect();
    let mut disk = MemDisk::new(512, SECTORS);
    build(&mut disk, &specs);
    if efi {
        // (Entry 1's type GUID, then the entry array's CRC again: rebuild with the type patched in.)
        let mut raw = entries_bytes(&specs, 128, 128);
        raw[0..16].copy_from_slice(&EFI_SYSTEM);
        disk.bytes_mut()[1024..1024 + raw.len()].copy_from_slice(&raw);
        let crc = rb_block::crc::crc32(&raw);
        let b = disk.bytes_mut();
        b[512 + 88..512 + 92].copy_from_slice(&crc.to_le_bytes());
        b[512 + 16..512 + 20].fill(0);
        let header_crc = rb_block::crc::crc32(&b[512..512 + 92]);
        b[512 + 16..512 + 20].copy_from_slice(&header_crc.to_le_bytes());
    }
    disk
}

#[test]
fn a_fedora_like_disk_is_written_like_any_other() {
    let (mut disk, _) = GuardedDisk::open(fedora_like(true, 8));
    assert!(disk.protected_slots().is_empty());
    assert!(disk.kept().is_empty());
    let sector = vec![9u8; 512];
    // Fedora's ESP, /boot, root and Scratch: nothing to allow first (ADR-0096).
    for lba in [50u64, 160, 270, 380, 810] {
        disk.write(lba, &sector)
            .unwrap_or_else(|e| panic!("lba {lba}: {e:?}"));
    }
    disk.partition(1)
        .expect("view")
        .write(0, &sector)
        .expect("through a view too");
}

#[test]
fn an_install_sticks_provisions_partition_is_never_written_on_any_disk() {
    // (The name alone protects it.)
    let specs = [
        Spec {
            first: 40,
            last: 139,
            name: "RB-PROVISIONS",
            seed: 1,
        },
        Spec {
            first: 140,
            last: 239,
            name: "STICK",
            seed: 2,
        },
    ];
    let mut raw = MemDisk::new(512, SECTORS);
    build(&mut raw, &specs);
    let (mut disk, _) = GuardedDisk::open(raw);
    assert_eq!(disk.protected_slots(), &[1]);
    assert_eq!(
        disk.write(50, &[0u8; 512]),
        Err(BlockError::WriteRefused(Refusal::Protected {
            partition: 1
        }))
    );
    disk.write(150, &[0u8; 512])
        .expect("the other partition is writable");
    assert!(!disk.is_writable(&disk.table().get(1).cloned().expect("p1")));
    assert_eq!(rb_block::lab::always_protected_slots(disk.table()), vec![1]);
}

// --- Decision 441: the dev NUC's GUIDs are kept by the installer only. ---

#[test]
fn guids_are_parsed_from_their_text_as_they_lie_on_the_disk() {
    let g = rb_block::gpt::guid_from_text("c12a7328-f81f-11d2-ba4b-00a0c93ec93b");
    assert_eq!(g, EFI_SYSTEM);
    assert_eq!(
        rb_block::gpt::guid_string(&lab::DEV_NUC_PARTITIONS[3]),
        "17a4daaf-779c-43a6-897c-37d77f046191"
    );
}

/// The installer's grant writes what its runs cover; only RB-PROVISIONS stays refused inside a run.
#[test]
fn a_grant_over_a_fedora_like_disk_writes_its_runs() {
    let mut disk = GuardedDisk::open(fedora_like(true, 8)).0;
    let all = [(0u64, SECTORS - 1)];
    let mut granted = disk.granted(&all);
    for lba in [40u64, 150, 260, 40 + 110 * 7 + 5, 2] {
        granted
            .write(lba, &vec![1u8; 512])
            .unwrap_or_else(|e| panic!("lba {lba}: {e:?}"));
    }
}

/// Decision 604: the session partition is `RB-SESSION`; a stick written before the rename is recognized by its basic data type and its
/// old name (the migration's input, relabeled on its next write), and nothing else is.
#[test]
fn the_session_partition_is_rb_session_and_an_old_stick_is_found_by_its_type_and_old_name() {
    assert_eq!(lab::SESSION_NAME, "RB-SESSION");
    assert!(lab::is_session("RB-SESSION", &lab::BASIC_DATA));
    assert!(lab::is_session("RB-SESSION", &[0; 16]));
    assert!(!lab::needs_relabel("RB-SESSION", &lab::BASIC_DATA));
    // The old name, with the type every old stick has: the session partition, to be relabeled.
    assert!(lab::is_session("RB-TRYSAVE", &lab::BASIC_DATA));
    assert!(lab::needs_relabel("RB-TRYSAVE", &lab::BASIC_DATA));
    // 💥 The old name on a partition of another type is not taken for one; nor is any other name.
    assert!(!lab::is_session("RB-TRYSAVE", &EFI_SYSTEM));
    assert!(!lab::needs_relabel("RB-TRYSAVE", &EFI_SYSTEM));
    assert!(!lab::is_session("rb-session", &lab::BASIC_DATA));
    assert!(!lab::is_session("RB-LOGS", &lab::BASIC_DATA));
}
