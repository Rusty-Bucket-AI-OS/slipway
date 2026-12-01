// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! *Wipe and install* over an earlier install (task t2-boot-1gib): two partitions next to each other are laid out again in their
//! combined space with the current boot partition size, in the same two table slots; every other partition and entry stays
//! byte-identical; partitions apart stay where they were and the plan says the boot partition cannot hold two slots; a space too small
//! is refused before anything is written; a plan whose new partitions reach outside the old ones' space is refused by its own check.
//! The two real shapes: an RB-EFI of 200 MB then RB-DATA beside another system (the owner's NUC), and the lab shape (an RB-EFI of
//! 512 MiB then RB-DATA to the end, seven foreign partitions in front).

mod common;

use common::image;
use installplan::disk::{Content, EfiOwner, Layout, Part};
use installplan::reinstall::{two_slots_bytes, two_slots_note};
use installplan::step::{Role, StepKind};
use installplan::units::human;
use installplan::{
    Availability, Counter, Disk, Machine, NoResize, Plan, PlanError, Planner, Protection, Settings,
    SetupKind, apply, ids,
};

const MIB: u64 = 2048;
const GIB: u64 = 1024 * MIB;
const SECTORS: u64 = 1_000_215_216;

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

fn rb_efi(index: u32, first: u64, len: u64) -> Part {
    part(
        index,
        "RB-EFI",
        ids::ESP,
        first,
        len,
        Content::Efi(EfiOwner::RustyBucket),
    )
}

fn rb_data(index: u32, first: u64, len: u64) -> Part {
    part(
        index,
        "RB-DATA",
        ids::RB_DATA,
        first,
        len,
        Content::RustyBucketData,
    )
}

fn gpt(sectors: u64, partitions: Vec<Part>) -> Disk {
    Disk {
        id: "nvme0".into(),
        model: "Test disk".into(),
        sector_size: 512,
        sectors,
        layout: Layout::Gpt {
            disk_guid: [0xd3; 16],
            partitions,
        },
    }
}

/// The lab shape (`reinstall_scope.rs`): the other system's EFI, 1 GiB, 250 GiB, four small test partitions, RB-EFI 512 MiB,
/// RB-DATA to the end.
fn lab() -> Disk {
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
    parts.push(rb_efi(8, at, 512 * MIB));
    parts.push(rb_data(9, at + 512 * MIB, SECTORS - 34 - (at + 512 * MIB)));
    gpt(SECTORS, parts)
}

/// The owner's NUC shape: Fedora's EFI, /boot and root, RB-EFI of 200 MB (the first install's), RB-DATA, then the Scratch partition
/// after it (so RB-DATA does not reach the end).
fn nuc() -> Disk {
    let efi = 200 * 1000 * 1000 / 512;
    let first = MIB + 600 * MIB + GIB + 300 * GIB;
    gpt(
        SECTORS,
        vec![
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
                300 * GIB,
                Content::Unknown,
            ),
            rb_efi(5, first, efi),
            rb_data(6, first + efi, 100 * GIB),
            part(
                8,
                "Scratch",
                ids::LINUX_FS,
                first + efi + 100 * GIB,
                60 * GIB,
                Content::Unknown,
            ),
        ],
    )
}

fn plan_of(disk: &Disk, kind: SetupKind, settings: &Settings) -> Result<Plan, PlanError> {
    let machine = Machine {
        disks: vec![disk.clone()],
    };
    let protection = Protection::default();
    let planner = Planner::new(&machine, settings, &protection, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == kind)
        .expect("offered");
    match &offer.availability {
        Availability::Ready => planner.plan(&offer, None, &mut Counter::default()),
        Availability::Unavailable(why) => Err(PlanError::Unavailable(why.clone())),
        other => panic!("{kind:?}: {other:?}"),
    }
}

/// The new partitions of `plan`, by role, as (slot of the partition they replace, first, last).
fn remade(plan: &Plan) -> Vec<(Role, u32, u64, u64)> {
    plan.steps
        .iter()
        .filter_map(|s| match &s.kind {
            StepKind::Reuse { target, part } => {
                Some((part.role, target.index, part.first, part.last))
            }
            _ => None,
        })
        .collect()
}

fn span(d: &Disk, name: &str) -> (u64, u64) {
    let p = d
        .partitions()
        .iter()
        .find(|p| p.name == name)
        .expect("there");
    (p.first, p.last)
}

#[test]
fn a_wipe_on_the_lab_shape_lays_the_two_partitions_out_again_with_a_1_gib_boot_partition() {
    let disk = lab();
    let settings = Settings::default();
    assert_eq!(
        settings.esp_bytes,
        1024 * 1024 * 1024,
        "the default boot partition"
    );
    let plan = plan_of(&disk, SetupKind::ReinstallWipe, &settings).expect("plans");
    let ((efi_first, _), (_, data_last)) = (span(&disk, "RB-EFI"), span(&disk, "RB-DATA"));
    assert_eq!(
        remade(&plan),
        [
            (Role::Esp, 8, efi_first, efi_first + GIB - 1),
            (Role::Data, 9, efi_first + GIB, data_last),
        ],
        "the same two slots, the boot partition at its old start, RB-DATA the rest"
    );
    common::assert_sound(&disk, &plan, &Protection::default(), &settings);
    assert!(
        plan.to_text().contains(&human(1 << 30)),
        "{}",
        plan.to_text()
    );
}

#[test]
fn a_wipe_on_the_nucs_shape_grows_a_200_mb_boot_partition_into_the_data_partitions_space() {
    let disk = nuc();
    let settings = Settings::default();
    let plan = plan_of(&disk, SetupKind::ReinstallWipe, &settings).expect("plans");
    let ((efi_first, _), (_, data_last)) = (span(&disk, "RB-EFI"), span(&disk, "RB-DATA"));
    assert_eq!(
        remade(&plan),
        [
            (Role::Esp, 5, efi_first, efi_first + GIB - 1),
            (Role::Data, 6, efi_first + GIB, data_last),
        ]
    );
    common::assert_sound(&disk, &plan, &Protection::default(), &settings);
}

#[test]
fn a_data_partition_before_the_boot_partition_keeps_that_order() {
    let at = 100 * GIB;
    let disk = gpt(
        SECTORS,
        vec![
            part(
                1,
                "EFI System",
                ids::ESP,
                MIB,
                600 * MIB,
                Content::Efi(EfiOwner::Linux),
            ),
            rb_data(2, at, 40 * GIB),
            rb_efi(3, at + 40 * GIB, 300 * MIB),
        ],
    );
    let plan = plan_of(&disk, SetupKind::ReinstallWipe, &Settings::default()).expect("plans");
    let end = at + 40 * GIB + 300 * MIB - 1;
    assert_eq!(
        remade(&plan),
        [
            (Role::Esp, 3, end + 1 - GIB, end),
            (Role::Data, 2, at, end - GIB),
        ]
    );
}

#[test]
fn partitions_apart_stay_where_they_were_and_the_plan_says_updates_will_not_fit() {
    let mut disk = nuc();
    if let Layout::Gpt { partitions, .. } = &mut disk.layout {
        // (A gap of 1 MiB between them: not next to each other.)
        let data = partitions
            .iter_mut()
            .find(|p| p.name == "RB-DATA")
            .expect("there");
        data.first += MIB;
    }
    let settings = installplan::Settings {
        min_esp_bytes: 148 * 1024 * 1024,
        ..Settings::default()
    };
    let plan = plan_of(&disk, SetupKind::ReinstallWipe, &settings)
        .expect("a wipe that works today still plans");
    let (efi, data) = (span(&disk, "RB-EFI"), span(&disk, "RB-DATA"));
    assert_eq!(
        remade(&plan),
        [
            (Role::Esp, 5, efi.0, efi.1),
            (Role::Data, 6, data.0, data.1)
        ]
    );
    let note = two_slots_note(200 * 1000 * 1000, &settings).expect("200 MB holds one copy only");
    assert!(plan.to_text().contains(&note), "{}", plan.to_text());
    assert!(note.contains("updates will not fit"), "{note}");
}

#[test]
fn keep_my_data_keeps_a_small_boot_partition_and_says_so_before_the_person_commits() {
    let settings = installplan::Settings {
        min_esp_bytes: 148 * 1024 * 1024,
        ..Settings::default()
    };
    assert_eq!(two_slots_bytes(&settings), 312 * 1024 * 1024);
    let small = plan_of(&nuc(), SetupKind::ReinstallKeep, &settings).expect("plans");
    let efi = span(&nuc(), "RB-EFI");
    assert_eq!(
        remade(&small),
        [(Role::Esp, 5, efi.0, efi.1)],
        "the layout is kept"
    );
    assert!(
        small.to_text().contains("updates will not fit"),
        "{}",
        small.to_text()
    );
    assert!(
        small.to_text().contains(&human(312 << 20)),
        "{}",
        small.to_text()
    );
    // The lab's 512 MiB holds two copies: nothing is said.
    let big = plan_of(&lab(), SetupKind::ReinstallKeep, &settings).expect("plans");
    assert!(
        !big.to_text().contains("updates will not fit"),
        "{}",
        big.to_text()
    );
}

/// 💥 Two partitions next to each other but too small together: refused before anything is written, saying what to do.
#[test]
fn a_combined_space_too_small_for_the_boot_partition_and_the_least_data_is_refused() {
    let at = 100 * GIB;
    let disk = gpt(
        SECTORS,
        vec![
            part(
                1,
                "EFI System",
                ids::ESP,
                MIB,
                600 * MIB,
                Content::Efi(EfiOwner::Linux),
            ),
            rb_efi(2, at, 200 * MIB),
            rb_data(3, at + 200 * MIB, 10 * GIB),
            part(
                4,
                "after",
                ids::LINUX_FS,
                at + 200 * MIB + 10 * GIB,
                GIB,
                Content::Unknown,
            ),
        ],
    );
    let why = match plan_of(&disk, SetupKind::ReinstallWipe, &Settings::default()) {
        Err(PlanError::Unavailable(why)) => why,
        other => panic!("{other:?}"),
    };
    assert!(why.contains("Nothing is changed"), "{why}");
    assert!(why.contains("Re-install, keep my data"), "{why}");
    assert!(why.contains(&human(17 << 30)), "{why}");
}

/// The lab shape scaled down to 1 GiB (the image is in memory), with sizes to match: a 64 MiB boot partition, 128 MiB of data at
/// least; the earlier RB-EFI is 16 MiB, RB-DATA the rest, seven foreign partitions in front.
fn small_lab() -> (Disk, Settings) {
    let sectors = GIB;
    let mut parts = vec![part(
        1,
        "EFI System",
        ids::ESP,
        MIB,
        32 * MIB,
        Content::Efi(EfiOwner::Linux),
    )];
    let mut at = 33 * MIB;
    for i in 0..6 {
        parts.push(part(
            2 + i,
            &format!("other{i}"),
            ids::LINUX_FS,
            at,
            16 * MIB,
            Content::Unknown,
        ));
        at += 16 * MIB;
    }
    parts.push(rb_efi(8, at, 16 * MIB));
    parts.push(rb_data(9, at + 16 * MIB, sectors - 34 - (at + 16 * MIB)));
    let settings = Settings {
        esp_bytes: 64 * 1024 * 1024,
        min_esp_bytes: 8 * 1024 * 1024,
        min_data_bytes: 128 * 1024 * 1024,
        ..Settings::default()
    };
    (gpt(sectors, parts), settings)
}

/// 💥 Applied to an image of the (scaled) lab shape: every sector outside the two old partitions and the table is unchanged, and
/// every foreign table entry is byte-identical.
#[test]
fn applying_the_wipe_writes_nothing_outside_the_two_old_partitions() {
    let (disk, settings) = small_lab();
    let plan = plan_of(&disk, SetupKind::ReinstallWipe, &settings).expect("plans");
    let (lo, hi) = (span(&disk, "RB-EFI").0, span(&disk, "RB-DATA").1);
    assert_eq!(remade(&plan)[0], (Role::Esp, 8, lo, lo + 64 * MIB - 1));
    let mut img = image(&disk);
    let before = img.bytes().to_vec();
    apply(&mut img, &plan, &Protection::default()).expect("applies");
    let after = img.bytes();
    let table = 2 + 32;
    for lba in table..disk.sectors - table {
        if (lo..=hi).contains(&lba) {
            continue;
        }
        let at = lba as usize * 512;
        assert_eq!(
            &after[at..at + 512],
            &before[at..at + 512],
            "sector {lba} changed"
        );
    }
    let read = rb_block::Table::read(&mut img).expect("the table reads back");
    for p in disk
        .partitions()
        .iter()
        .filter(|p| !p.name.starts_with("RB-"))
    {
        assert!(
            read.partitions.iter().any(|e| e.index == p.index
                && e.guid == p.guid
                && e.first == p.first
                && e.last == p.last
                && e.name == p.name
                && e.type_guid == p.type_guid),
            "{} changed in the table",
            p.name
        );
    }
}

/// 💥 A plan whose new boot partition reaches one sector past the old ones' space (a forged or broken plan) is refused by its own
/// check, before anything is written.
#[test]
fn a_reinstall_plan_reaching_outside_the_old_partitions_is_refused() {
    let (disk, settings) = small_lab();
    let mut plan = plan_of(&disk, SetupKind::ReinstallWipe, &settings).expect("plans");
    for step in &mut plan.steps {
        if let StepKind::Reuse { part, .. } = &mut step.kind
            && part.role == Role::Data
        {
            part.last += 1;
        }
    }
    let mut img = image(&disk);
    let before = img.bytes().to_vec();
    assert!(plan.check(&Protection::default()).is_err());
    assert!(apply(&mut img, &plan, &Protection::default()).is_err());
    assert_eq!(img.bytes(), &before[..], "nothing was written");
}
