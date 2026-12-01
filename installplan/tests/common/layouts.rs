// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The named layouts: the dev NUC's real table (hardware.md, probed 2026-10-05), a Windows-only
//! laptop, a Linux-only laptop, a dual-boot machine, and an empty disk, at real sizes; and the dev
//! NUC scaled down to fit a small image.

#![allow(dead_code)]

use installplan::disk::Disk;
use installplan::{Machine, Protection};
use rb_block::Guid;

use super::{GIB, Item, K, MIB, blank_disk, disk, guid_of};

const fn mib(n: u64) -> u64 {
    n * MIB / 512
}

const fn gib(n: u64) -> u64 {
    n * GIB / 512
}

/// GUID seeds of the dev NUC's partitions.
pub const NUC_FEDORA_ESP: u8 = 0x11;
pub const NUC_FEDORA_BOOT: u8 = 0x12;
pub const NUC_FEDORA_ROOT: u8 = 0x13;
pub const NUC_WIN_ESP: u8 = 0x14;
pub const NUC_MSR: u8 = 0x15;
pub const NUC_WIN: u8 = 0x16;
pub const NUC_RECOVERY: u8 = 0x17;
pub const NUC_SCRATCH: u8 = 0x18;

/// The dev NUC's 2 TB WD NVMe, as probed. Sizes are the table in hardware.md; names and the used
/// space are stand-ins (the table gives neither). The 513 MiB left at the end is real: the sizes
/// fill the disk.
pub fn nuc() -> Disk {
    disk(
        "nvme0",
        "WD NVMe 2 TB",
        3_907_029_168,
        2048,
        &[
            Item::P(
                "EFI System Partition",
                K::EspLinux,
                mib(600),
                None,
                NUC_FEDORA_ESP,
            ),
            Item::P(
                "fedora-boot",
                K::Ext4,
                mib(1024),
                Some(300 * MIB),
                NUC_FEDORA_BOOT,
            ),
            Item::P(
                "fedora-root",
                K::Ext4,
                gib(930),
                Some(310 * GIB),
                NUC_FEDORA_ROOT,
            ),
            Item::P(
                "EFI System Partition",
                K::EspWindows,
                mib(200),
                None,
                NUC_WIN_ESP,
            ),
            Item::P("Microsoft reserved", K::Msr, mib(16), None, NUC_MSR),
            Item::P(
                "Basic data partition",
                K::Ntfs,
                gib(186),
                Some(90 * GIB),
                NUC_WIN,
            ),
            Item::P(
                "Windows recovery",
                K::Recovery,
                mib(735),
                None,
                NUC_RECOVERY,
            ),
            Item::P("Scratch", K::Ext4, gib(744), Some(300 * GIB), NUC_SCRATCH),
        ],
    )
}

pub fn nuc_machine() -> Machine {
    Machine {
        disks: alloc_vec(nuc()),
    }
}

fn alloc_vec(d: Disk) -> Vec<Disk> {
    vec![d]
}

/// The dev NUC's protected partitions: Fedora (p1 to p3) and Scratch (p8), by GUID.
pub fn nuc_guids() -> Vec<Guid> {
    [
        NUC_FEDORA_ESP,
        NUC_FEDORA_BOOT,
        NUC_FEDORA_ROOT,
        NUC_SCRATCH,
    ]
    .map(guid_of)
    .to_vec()
}

pub fn nuc_protection() -> Protection {
    Protection::new(&nuc_guids()).expect("four GUIDs fit")
}

/// A 512 GB laptop that only has Windows: boot, reserved, C:, recovery, and no free space.
pub fn windows_laptop(free_gib: u64) -> Disk {
    disk(
        "nvme0",
        "Laptop SSD 512 GB",
        1_000_215_216,
        2048,
        &[
            Item::P("EFI System Partition", K::EspWindows, mib(260), None, 0x21),
            Item::P("Microsoft reserved", K::Msr, mib(16), None, 0x22),
            Item::P(
                "Basic data partition",
                K::Ntfs,
                gib(475 - free_gib),
                Some(180 * GIB),
                0x23,
            ),
            Item::P("Windows recovery", K::Recovery, gib(1), None, 0x24),
            Item::Gap(gib(free_gib)),
        ],
    )
}

/// A laptop that only has Linux: boot, ext4 root, swap, and some free space.
pub fn linux_laptop() -> Disk {
    disk(
        "nvme0",
        "Laptop SSD 512 GB",
        1_000_215_216,
        2048,
        &[
            Item::P("EFI System Partition", K::EspLinux, mib(512), None, 0x31),
            Item::P("root", K::Ext4, gib(400), Some(90 * GIB), 0x32),
            Item::P("swap", K::Swap, gib(16), None, 0x33),
            Item::Gap(gib(40)),
        ],
    )
}

/// Windows and Linux side by side, with a gap after both.
pub fn dual_boot() -> Disk {
    disk(
        "nvme0",
        "Laptop SSD 1 TB",
        2_000_409_264,
        2048,
        &[
            Item::P("EFI System Partition", K::EspWindows, mib(260), None, 0x41),
            Item::P("Microsoft reserved", K::Msr, mib(16), None, 0x42),
            Item::P(
                "Basic data partition",
                K::Ntfs,
                gib(300),
                Some(120 * GIB),
                0x43,
            ),
            Item::P("Windows recovery", K::Recovery, gib(1), None, 0x44),
            Item::P("boot", K::Ext4, gib(1), Some(300 * MIB), 0x45),
            Item::P("root", K::Btrfs, gib(300), Some(80 * GIB), 0x46),
            Item::Gap(gib(150)),
        ],
    )
}

pub fn empty_disk() -> Disk {
    blank_disk("sda", "Empty SSD 256 GB", 500_118_192)
}

/// The dev NUC scaled to a 64 MiB image: the same eight partitions in the same order, each a
/// few MiB, and a small tail.
pub fn small_nuc() -> Disk {
    disk(
        "nvme0",
        "Scaled NUC",
        131_072,
        64,
        &[
            Item::P(
                "EFI System Partition",
                K::EspLinux,
                2048,
                None,
                NUC_FEDORA_ESP,
            ),
            Item::P("fedora-boot", K::Ext4, 4096, Some(MIB), NUC_FEDORA_BOOT),
            Item::P(
                "fedora-root",
                K::Ext4,
                40_960,
                Some(8 * MIB),
                NUC_FEDORA_ROOT,
            ),
            Item::P(
                "EFI System Partition",
                K::EspWindows,
                2048,
                None,
                NUC_WIN_ESP,
            ),
            Item::P("Microsoft reserved", K::Msr, 256, None, NUC_MSR),
            Item::P(
                "Basic data partition",
                K::Ntfs,
                32_768,
                Some(4 * MIB),
                NUC_WIN,
            ),
            Item::P("Windows recovery", K::Recovery, 1536, None, NUC_RECOVERY),
            Item::P("Scratch", K::Ext4, 40_960, Some(8 * MIB), NUC_SCRATCH),
        ],
    )
}

/// Settings for the scaled disk: 4 KiB alignment and megabyte-sized partitions.
pub fn small_settings() -> installplan::Settings {
    installplan::Settings {
        headroom_min_bytes: MIB,
        headroom_percent: 20,
        esp_bytes: MIB,
        min_esp_bytes: MIB / 2,
        min_data_bytes: 4 * MIB,
        align_bytes: 4096,
    }
}
