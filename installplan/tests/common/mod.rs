// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test fixtures: layouts described once as a list of partitions and gaps, turned into the planner's
//! model (for plans at real sizes) and into an in-memory disk image (for scaled-down apply tests).

#![allow(dead_code)]

use installplan::disk::{Content, Disk, EfiOwner, Layout, Part};
use installplan::ids;
use installplan::{NoProbe, Probe};
use rb_block::{BlockDevice, Guid, MemDisk};

pub mod layouts;

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;
pub const SECTOR: u64 = 512;

/// What a partition holds, for building both the model and the image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    EspWindows,
    EspLinux,
    Msr,
    Ntfs,
    Recovery,
    Ext4,
    Btrfs,
    Swap,
}

impl K {
    pub fn type_guid(self) -> Guid {
        match self {
            Self::EspWindows | Self::EspLinux => ids::ESP,
            Self::Msr => ids::MS_RESERVED,
            Self::Ntfs => ids::MS_BASIC_DATA,
            Self::Recovery => ids::WIN_RECOVERY,
            Self::Ext4 | Self::Btrfs => ids::LINUX_FS,
            Self::Swap => ids::LINUX_SWAP,
        }
    }

    pub fn content(self) -> Content {
        match self {
            Self::EspWindows => Content::Efi(EfiOwner::Windows),
            Self::EspLinux => Content::Efi(EfiOwner::Linux),
            Self::Msr => Content::MsReserved,
            Self::Ntfs => Content::WindowsNtfs,
            Self::Recovery => Content::WindowsRecovery,
            Self::Ext4 => Content::LinuxExt4,
            Self::Btrfs => Content::LinuxBtrfs,
            Self::Swap => Content::LinuxSwap,
        }
    }
}

/// One item of a layout, in disk order.
#[derive(Clone, Copy)]
pub enum Item {
    /// A partition: name, kind, size in sectors, bytes used (if known), GUID seed.
    P(&'static str, K, u64, Option<u64>, u8),
    /// Unallocated sectors.
    Gap(u64),
}

/// The dev NUC's real partition GUIDs (decision 286): Fedora's EFI, /boot and root, and Scratch.
pub const NUC_REAL: [(u8, &str); 4] = [
    (0x11, "c5161d4a-545e-43b1-86ad-c56a73471d20"),
    (0x12, "2539c31d-5792-4905-b4b1-ba600bd0bf1a"),
    (0x13, "1c45d64c-0710-4fde-8a7f-394c62906e18"),
    (0x18, "17a4daaf-779c-43a6-897c-37d77f046191"),
];

/// A partition's unique GUID from its seed: the NUC's four protected partitions have their real
/// GUIDs; every other seed repeats into a made-up one.
pub fn guid_of(seed: u8) -> Guid {
    match NUC_REAL.iter().find(|(s, _)| *s == seed) {
        Some((_, text)) => installplan::ids::guid(text),
        None => [seed; 16],
    }
}

/// The planner's model of a disk laid out from sector `start`.
pub fn disk(id: &str, model: &str, total: u64, start: u64, items: &[Item]) -> Disk {
    let mut at = start;
    let mut partitions = Vec::new();
    for item in items {
        match *item {
            Item::Gap(n) => at += n,
            Item::P(name, kind, sectors, used, seed) => {
                partitions.push(Part {
                    index: partitions.len() as u32 + 1,
                    type_guid: kind.type_guid(),
                    guid: guid_of(seed),
                    first: at,
                    last: at + sectors - 1,
                    name: name.into(),
                    content: kind.content(),
                    used_bytes: used,
                });
                at += sectors;
            }
        }
    }
    assert!(at <= total - 34, "the layout fits the disk");
    Disk {
        id: id.into(),
        model: model.into(),
        sector_size: 512,
        sectors: total,
        layout: Layout::Gpt {
            disk_guid: [0xd1; 16],
            partitions,
        },
    }
}

pub fn blank_disk(id: &str, model: &str, total: u64) -> Disk {
    Disk {
        id: id.into(),
        model: model.into(),
        sector_size: 512,
        sectors: total,
        layout: Layout::Empty,
    }
}

/// A deterministic byte for a place on a disk (so "byte-identical" means something).
pub fn pattern(seed: u8, lba: u64, i: usize) -> u8 {
    let mut x = (u64::from(seed) << 40) ^ (lba << 8) ^ i as u64 ^ 0x9e37_79b9_7f4a_7c15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 29;
    x as u8
}

/// An image of `disk`: its table written by the planner's own table writer and every partition
/// filled with a pattern, plus the bytes that name a file system.
pub fn image(disk: &Disk) -> MemDisk {
    let mut img = MemDisk::new(512, disk.sectors);
    let Layout::Gpt {
        disk_guid,
        partitions,
    } = &disk.layout
    else {
        return img;
    };
    for p in partitions {
        let seed = p.guid[0];
        for lba in p.first..=p.last {
            let at = lba as usize * 512;
            let sector = &mut img.bytes_mut()[at..at + 512];
            sector.fill(pattern(seed, lba, 8));
            for (i, byte) in sector.iter_mut().take(8).enumerate() {
                *byte = pattern(seed, lba, i);
            }
        }
        let at = p.first as usize * 512;
        let b = img.bytes_mut();
        match p.content {
            Content::WindowsNtfs => b[at + 3..at + 11].copy_from_slice(b"NTFS    "),
            Content::LinuxExt4 => b[at + 1080..at + 1082].copy_from_slice(&[0x53, 0xef]),
            Content::LinuxBtrfs => b[at + 65600..at + 65608].copy_from_slice(b"_BHRfS_M"),
            _ => {}
        }
    }
    let entries: Vec<installplan::gptwrite::Entry> = partitions
        .iter()
        .map(|p| installplan::gptwrite::Entry {
            slot: p.index,
            type_guid: p.type_guid,
            guid: p.guid,
            first: p.first,
            last: p.last,
            attributes: 0,
            name: p.name.clone(),
        })
        .collect();
    let t = installplan::gptwrite::build(512, disk.sectors, disk_guid, &entries)
        .expect("the disk is big enough");
    let b = img.bytes_mut();
    b[512..1024].copy_from_slice(&t.primary_header);
    b[1024..1024 + t.primary_entries.len()].copy_from_slice(&t.primary_entries);
    img
}

/// Answers a probe from the model, so a scan of the image can be compared with it.
pub struct ModelProbe(pub Vec<Part>);

impl Probe for ModelProbe {
    fn used_bytes(&mut self, _d: &mut dyn BlockDevice, p: &Part) -> Option<u64> {
        self.0
            .iter()
            .find(|m| m.guid == p.guid)
            .and_then(|m| m.used_bytes)
    }
    fn efi_owner(&mut self, _d: &mut dyn BlockDevice, p: &Part) -> EfiOwner {
        match self.0.iter().find(|m| m.guid == p.guid).map(|m| m.content) {
            Some(Content::Efi(o)) => o,
            _ => EfiOwner::Unknown,
        }
    }
}

pub fn no_probe() -> NoProbe {
    NoProbe
}

/// Compares golden text, or rewrites it when `UPDATE_GOLDEN=1`.
pub fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.txt"));
    if std::env::var("UPDATE_GOLDEN").is_ok_and(|v| v == "1") {
        std::fs::write(&path, text).expect("write the golden file");
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden file {}", path.display()));
    assert_eq!(
        text, want,
        "golden {name} differs (run with UPDATE_GOLDEN=1 to rewrite after review)"
    );
}

/// Converts the model's partitions to the block layer's (what `resulting` takes).
pub fn block_parts(d: &Disk) -> Vec<rb_block::Partition> {
    d.partitions()
        .iter()
        .map(|p| rb_block::Partition {
            index: p.index,
            type_guid: p.type_guid,
            guid: p.guid,
            first: p.first,
            last: p.last,
            attributes: 0,
            name: p.name.clone(),
        })
        .collect()
}

/// What a sound plan satisfies, whatever made it: nothing protected is changed, every changed
/// partition exists as the plan says, the result fits the disk without overlaps, every partition not
/// changed is still there unchanged, and a shrunk system keeps its used space plus headroom.
pub fn assert_sound(
    d: &Disk,
    plan: &installplan::Plan,
    prot: &installplan::Protection,
    s: &installplan::Settings,
) {
    plan.check(prot).expect("the plan passes its own check");
    let changed = plan.changed();
    for c in &changed {
        assert!(
            !prot.contains(&c.guid),
            "a protected partition is in the plan"
        );
        assert!(
            d.partitions()
                .iter()
                .any(|p| p.guid == c.guid && p.first == c.first && p.last == c.last)
        );
    }
    let after = installplan::resulting(plan, &block_parts(d), d.sector_size, d.sectors)
        .expect("the plan fits the disk");
    for p in d.partitions() {
        if !changed.iter().any(|c| c.guid == p.guid) {
            assert!(
                after
                    .iter()
                    .any(|e| e.guid == p.guid && e.first == p.first && e.last == p.last),
                "an untouched partition moved or vanished"
            );
        }
    }
    for step in &plan.steps {
        if let installplan::StepKind::Shrink { target, new_last } = &step.kind {
            let part = d
                .partitions()
                .iter()
                .find(|p| p.guid == target.guid)
                .expect("the shrunk partition exists");
            let used = part
                .used_bytes
                .expect("only partitions with known use are shrunk");
            let bytes = (new_last - part.first + 1) * u64::from(d.sector_size);
            assert!(
                bytes
                    >= s.keep_for(used)
                        .min(part.sectors() * u64::from(d.sector_size)),
                "shrunk below used space plus headroom"
            );
        }
    }
}
