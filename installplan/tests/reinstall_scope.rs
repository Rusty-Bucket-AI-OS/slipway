// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the re-installs touch on a disk shaped like the lab machine's (close-out 4.7): an earlier install (RB-EFI, RB-DATA) beside
//! another system's partitions and small test partitions, with no free space. "Wipe and install" remakes exactly RB-EFI and RB-DATA;
//! "Re-install, keep my data" exactly RB-EFI; nothing else is named by any step. Two earlier installs: neither is offered as ready,
//! and both say why.

use installplan::disk::{Content, EfiOwner, Layout, Part};
use installplan::reinstall::MORE_THAN_ONE;
use installplan::step::StepKind;
use installplan::{
    Availability, Counter, Disk, Machine, NoResize, Planner, Protection, Settings, SetupKind, ids,
};

const MIB: u64 = 2048;
const GIB: u64 = 1024 * MIB;

fn part(
    index: u32,
    name: &str,
    type_guid: [u8; 16],
    first: u64,
    len: u64,
    content: Content,
) -> Part {
    Part {
        index,
        type_guid,
        guid: [index as u8 + 0x40; 16],
        first,
        last: first + len - 1,
        name: name.into(),
        content,
        used_bytes: None,
    }
}

/// The lab machine's disk as RB Strategist described it (2026-11-22): 1000215216 sectors of 512 bytes, the other system's EFI (600 MiB),
/// 1 GiB and 250 GiB partitions, four small test partitions, the earlier install's RB-EFI (512 MiB) and RB-DATA (the rest).
fn lab_disk(second_install: bool) -> Disk {
    let mut parts = vec![
        part(
            1,
            "EFI System",
            ids::ESP,
            MIB,
            600 * MIB,
            Content::Efi(EfiOwner::Linux),
        ),
        part(2, "boot", ids::LINUX_FS, 601 * MIB, GIB, Content::Unknown),
        part(
            3,
            "root",
            ids::LINUX_FS,
            601 * MIB + GIB,
            250 * GIB,
            Content::Unknown,
        ),
    ];
    let mut at = 601 * MIB + 251 * GIB;
    for i in 0..4 {
        parts.push(part(
            4 + i,
            &format!("test{i}"),
            ids::LINUX_FS,
            at,
            64 * MIB,
            Content::Unknown,
        ));
        at += 64 * MIB;
    }
    parts.push(part(
        8,
        "RB-EFI",
        ids::ESP,
        at,
        512 * MIB,
        Content::Efi(EfiOwner::RustyBucket),
    ));
    at += 512 * MIB;
    let data = if second_install {
        60 * GIB
    } else {
        1_000_215_216 - 34 - at
    };
    parts.push(part(
        9,
        "RB-DATA",
        ids::RB_DATA,
        at,
        data,
        Content::RustyBucketData,
    ));
    if second_install {
        at += data;
        parts.push(part(
            10,
            "RB-EFI",
            ids::ESP,
            at,
            512 * MIB,
            Content::Efi(EfiOwner::RustyBucket),
        ));
        at += 512 * MIB;
        parts.push(part(
            11,
            "RB-DATA",
            ids::RB_DATA,
            at,
            60 * GIB,
            Content::RustyBucketData,
        ));
    }
    Disk {
        id: "nvme0".into(),
        model: "Lab disk".into(),
        sector_size: 512,
        sectors: 1_000_215_216,
        layout: Layout::Gpt {
            disk_guid: [0xd2; 16],
            partitions: parts,
        },
    }
}

/// The table slots each step of `kind`'s plan names (erases, remakes, shrinks or deletes).
fn touched(disk: &Disk, kind: SetupKind) -> Vec<u32> {
    let machine = Machine {
        disks: vec![disk.clone()],
    };
    let (settings, protection) = (Settings::default(), Protection::default());
    let planner = Planner::new(&machine, &settings, &protection, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == kind)
        .expect("offered");
    assert_eq!(offer.availability, Availability::Ready, "{kind:?}");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    let mut slots = Vec::new();
    for step in &plan.steps {
        match &step.kind {
            StepKind::Reuse { target, .. }
            | StepKind::Delete(target)
            | StepKind::Shrink { target, .. } => {
                slots.push(target.index);
            }
            StepKind::EraseTable(all) => slots.extend(all.iter().map(|c| c.index)),
            StepKind::Create(_) => panic!("{kind:?} adds a partition"),
            StepKind::Format(_) | StepKind::CopySystem | StepKind::BootEntry => {}
        }
    }
    slots
}

#[test]
fn wipe_and_install_remakes_only_the_earlier_installs_two_partitions() {
    let disk = lab_disk(false);
    assert_eq!(disk.bytes(), 512_110_190_592);
    assert_eq!(
        touched(&disk, SetupKind::ReinstallWipe),
        [8, 9],
        "RB-EFI and RB-DATA only"
    );
    assert_eq!(
        touched(&disk, SetupKind::ReinstallKeep),
        [8],
        "RB-EFI only: RB-DATA is not in the plan"
    );
}

/// 💥 Two earlier installs on one disk: which pair to put again cannot be told, so neither re-install is ready, and each says why.
#[test]
fn two_earlier_installs_are_never_guessed_between() {
    let disk = lab_disk(true);
    let machine = Machine { disks: vec![disk] };
    let (settings, protection) = (Settings::default(), Protection::default());
    let planner = Planner::new(&machine, &settings, &protection, &NoResize);
    for kind in [SetupKind::ReinstallWipe, SetupKind::ReinstallKeep] {
        let offer = planner
            .offers()
            .into_iter()
            .find(|o| o.kind == kind)
            .expect("still listed");
        assert_eq!(
            offer.availability,
            Availability::Unavailable(MORE_THAN_ONE.into()),
            "{kind:?}"
        );
    }
}

/// A partition merely named RB-DATA with another type is not the earlier install's: there is nothing to put again.
#[test]
fn a_partition_named_rb_data_with_another_type_is_not_an_earlier_install() {
    let mut disk = lab_disk(false);
    if let Layout::Gpt { partitions, .. } = &mut disk.layout {
        let data = partitions
            .iter_mut()
            .find(|p| p.name == "RB-DATA")
            .expect("there");
        data.type_guid = ids::LINUX_FS;
        data.content = Content::Unknown;
    }
    assert!(!installplan::reinstall::has_earlier(&disk));
}
