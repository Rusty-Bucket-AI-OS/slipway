// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The installer's text on the bus: disks, sizes, the protected list and plans survive the trip, and a plan that lies is refused.

mod common;

use common::layouts::*;
use installplan::wire::{
    decode_disk, decode_environment, encode_disk, encode_protection, encode_settings,
};
use installplan::wireplan::{decode_plan, encode_plan};
use installplan::{
    Availability, Counter, Disk, Machine, NoResize, Plan, Planner, Protection, Settings,
};

fn trip(disk: &Disk) -> Disk {
    // (Pages of 600 bytes, so the paging is exercised on the way.)
    let mut text = String::new();
    let mut from = 0;
    loop {
        let (page, next) = encode_disk(disk, from, 600);
        assert!(page.len() <= 600 || from == 0, "a page fits its budget");
        text.push_str(&page);
        match next {
            Some(n) => {
                assert!(n > from, "every page makes progress");
                from = n;
            }
            None => break,
        }
    }
    decode_disk(&text).expect("reads back")
}

fn ready_plans(machine: &Machine, protection: &Protection, settings: &Settings) -> Vec<Plan> {
    let planner = Planner::new(machine, settings, protection, &NoResize);
    planner
        .offers()
        .into_iter()
        .filter(|o| o.availability == Availability::Ready)
        .map(|o| {
            planner
                .plan(&o, None, &mut Counter::default())
                .expect("a ready offer plans")
        })
        .collect()
}

#[test]
fn every_disk_the_tests_have_survives_the_trip_with_its_partitions_in_pages() {
    for d in [
        nuc(),
        windows_laptop(0),
        linux_laptop(),
        dual_boot(),
        empty_disk(),
        small_nuc(),
    ] {
        assert_eq!(trip(&d), d, "{}", d.id);
    }
}

#[test]
fn a_damaged_and_an_unrecognized_table_keep_their_words() {
    for layout in [
        installplan::disk::Layout::Damaged(String::from(
            "GPT damaged: header checksum (CRC) mismatch",
        )),
        installplan::disk::Layout::Unrecognized,
    ] {
        let d = Disk {
            layout,
            ..empty_disk()
        };
        assert_eq!(trip(&d), d);
    }
}

#[test]
fn every_ready_plan_of_every_layout_survives_the_trip_exactly() {
    let settings = Settings::default();
    let mut checked = 0;
    for (disk, protection) in [
        (nuc(), nuc_protection()),
        (windows_laptop(40), Protection::default()),
        (linux_laptop(), Protection::default()),
        (dual_boot(), Protection::default()),
        (empty_disk(), Protection::default()),
    ] {
        let machine = Machine {
            disks: vec![disk.clone()],
        };
        for plan in ready_plans(&machine, &protection, &settings) {
            let lines = encode_plan(&plan);
            let back = decode_plan(&lines, &[trip(&disk)], &protection).expect("decodes");
            assert_eq!(back, plan, "{}", plan.to_text());
            checked += 1;
        }
    }
    assert!(checked >= 8, "plans were checked ({checked})");
}

#[test]
fn the_environment_survives_the_trip_and_a_list_too_long_for_the_frame_locks_everything() {
    let settings = Settings::default();
    let protection =
        Protection::from_parts(&[[1; 16], [2; 16]], &[[3; 16], [4; 16], [5; 16]], false)
            .expect("fits");
    let text = format!(
        "{}{}",
        encode_settings(&settings),
        encode_protection(&protection, 3000)
    );
    assert_eq!(
        decode_environment(&text).expect("reads"),
        (settings.clone(), protection)
    );
    let long = Protection::from_parts(
        &[[1; 16]],
        &(0..60u8).map(|i| [i; 16]).collect::<Vec<_>>(),
        false,
    )
    .expect("fits");
    let text = format!(
        "{}{}",
        encode_settings(&settings),
        encode_protection(&long, 500)
    );
    let (_, locked) = decode_environment(&text).expect("reads");
    assert!(
        locked.is_locked(),
        "what cannot be said in a frame is protected"
    );
}

#[test]
fn forced_failure_a_plan_that_lies_about_where_a_partition_is_is_refused() {
    let machine = nuc_machine();
    let protection = nuc_protection();
    let plan = ready_plans(&machine, &protection, &Settings::default())
        .into_iter()
        .find(|p| p.has_irreversible())
        .expect("replace windows");
    let mut lines = encode_plan(&plan);
    // The first erase step's partition, claimed to end one sector later.
    let at = lines
        .iter()
        .position(|l| l.contains("\terase\t") || l.contains("\tdelete\t"))
        .expect("an erase");
    let parts: Vec<String> = lines[at].split('\t').map(String::from).collect();
    let mut f = parts.clone();
    let last = f.len() - 1;
    let mut r: Vec<String> = f[last].split(':').map(String::from).collect();
    let end: u64 = r[2]
        .split(';')
        .next()
        .expect("last")
        .parse()
        .expect("number");
    r[2] = (end + 1).to_string();
    f[last] = r.join(":");
    lines[at] = f.join("\t");
    let why = decode_plan(&lines, &[nuc()], &protection).unwrap_err();
    assert!(why.contains("somewhere else"), "{why}");
}

#[test]
fn forced_failure_a_plan_that_names_a_protected_partition_is_refused_whatever_it_says() {
    let machine = nuc_machine();
    let weak = Protection::default();
    // A plan made with no protection at all erases Fedora; the kernel decodes it against the real list.
    let plan = ready_plans(&machine, &weak, &Settings::default())
        .into_iter()
        .find(|p| p.setup == installplan::SetupKind::WholeDisk)
        .expect("whole disk");
    let lines = encode_plan(&plan);
    let why = decode_plan(&lines, &[nuc()], &nuc_protection()).unwrap_err();
    assert!(why.contains("protected") || why.contains("cannot"), "{why}");
}

#[test]
fn forced_failure_plans_that_do_not_read_are_refused_not_guessed() {
    let protection = nuc_protection();
    let plan = ready_plans(&nuc_machine(), &protection, &Settings::default())
        .pop()
        .or_else(|| {
            ready_plans(
                &Machine {
                    disks: vec![empty_disk()],
                },
                &Protection::default(),
                &Settings::default(),
            )
            .pop()
        })
        .expect("a plan");
    let good = encode_plan(&plan);
    let disks = [nuc(), empty_disk()];
    assert!(decode_plan(&[], &disks, &protection).is_err());
    let mut no_disk = good.clone();
    no_disk[0] = no_disk[0].replace(&plan.disk_id, "nvme9");
    assert!(
        decode_plan(&no_disk, &disks, &protection)
            .unwrap_err()
            .contains("no disk")
    );
    let mut junk = good.clone();
    junk.push(String::from("step\tr\tx\tlaunch\tmissiles"));
    assert!(decode_plan(&junk, &disks, &protection).is_err());
    let mut bad_number = good;
    bad_number[0] = bad_number[0].replace(&plan.rb_bytes.to_string(), "many");
    assert!(decode_plan(&bad_number, &disks, &protection).is_err());
}

/// DW-M3: the typed words follow from what the steps do, not from the flag the window sends.
#[test]
fn forced_failure_a_window_that_calls_every_destructive_step_reversible_still_needs_the_typed_words()
 {
    let protection = nuc_protection();
    let mut checked = 0;
    for plan in ready_plans(&nuc_machine(), &protection, &Settings::default()) {
        let lines: Vec<String> = encode_plan(&plan)
            .into_iter()
            .map(|l| l.replacen("step\tx\t", "step\tr\t", 1))
            .collect();
        let back = decode_plan(&lines, &[nuc()], &protection).expect("reads");
        assert_eq!(back, plan, "the flags the window sent change nothing");
        if plan.has_irreversible() {
            assert!(
                matches!(back.confirm, installplan::Confirm::Warning { .. }),
                "{:?}: a plan that erases carries the warning",
                plan.setup
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "the NUC offers at least one destructive plan");
}

#[test]
fn a_window_that_calls_a_harmless_plan_irreversible_cannot_make_the_kernel_ask_for_more() {
    let protection = Protection::default();
    let machine = Machine {
        disks: vec![empty_disk()],
    };
    for plan in ready_plans(&machine, &protection, &Settings::default()) {
        let lines: Vec<String> = encode_plan(&plan)
            .into_iter()
            .map(|l| l.replacen("step\tr\t", "step\tx\t", 1))
            .collect();
        let back = decode_plan(&lines, &[empty_disk()], &protection).expect("reads");
        assert_eq!(back, plan);
    }
}

/// A disk that holds an earlier install (RB-EFI and RB-DATA) next to a partition of the person's.
fn earlier_install() -> Disk {
    use installplan::disk::{Content, EfiOwner, Layout, Part};
    use installplan::ids;
    let part = |index: u32, name: &str, type_guid, first: u64, last: u64, content| Part {
        index,
        type_guid,
        guid: [index as u8 + 0x60; 16],
        first,
        last,
        name: name.into(),
        content,
        used_bytes: None,
    };
    Disk {
        id: "nvme0".into(),
        model: "Earlier install".into(),
        sector_size: 512,
        sectors: 100_000_000,
        layout: Layout::Gpt {
            disk_guid: [0xd1; 16],
            partitions: vec![
                part(
                    1,
                    "RB-EFI",
                    ids::ESP,
                    2048,
                    1_050_623,
                    Content::Efi(EfiOwner::Linux),
                ),
                part(
                    2,
                    "RB-DATA",
                    installplan::disk::type_guid_of(false),
                    1_050_624,
                    90_000_000,
                    Content::RustyBucketData,
                ),
            ],
        },
    }
}

#[test]
fn the_reinstalls_keep_what_they_need_the_typed_words_for_whatever_the_window_says() {
    let protection = Protection::default();
    let disk = earlier_install();
    let machine = Machine {
        disks: vec![disk.clone()],
    };
    let plans = ready_plans(&machine, &protection, &Settings::default());
    for kind in [
        installplan::SetupKind::ReinstallKeep,
        installplan::SetupKind::ReinstallWipe,
    ] {
        let plan = plans.iter().find(|p| p.setup == kind).expect("offered");
        for flag in ["r", "x"] {
            let lines: Vec<String> = encode_plan(plan)
                .into_iter()
                .map(|l| {
                    l.replacen("step\tr\t", &format!("step\t{flag}\t"), 1)
                        .replacen("step\tx\t", &format!("step\t{flag}\t"), 1)
                })
                .collect();
            let back =
                decode_plan(&lines, std::slice::from_ref(&disk), &protection).expect("reads");
            assert_eq!(&back, plan, "{kind:?} with every step marked {flag}");
        }
    }
}

// 💥 AUD-2026-11-15-147: over an install that did not finish (its data partition holds no vault and no first-start file), "Re-install,
// keep my data" is not offered, and says why; "Wipe and install" still is. The state survives the trip to the window.
#[test]
fn forced_failure_an_unfinished_install_offers_only_wipe_and_install_and_says_why() {
    use installplan::disk::{Content, Layout};
    let mut disk = earlier_install();
    let Layout::Gpt { partitions, .. } = &mut disk.layout else {
        panic!("a table");
    };
    partitions[1].content = Content::RustyBucketUnfinished;
    assert_eq!(trip(&disk), disk);
    let machine = Machine {
        disks: vec![disk.clone()],
    };
    let protection = Protection::default();
    let settings = Settings::default();
    let offers = Planner::new(&machine, &settings, &protection, &NoResize).offers();
    let of = |kind| offers.iter().find(|o| o.kind == kind).expect("listed");
    assert_eq!(
        of(installplan::SetupKind::ReinstallKeep).availability,
        Availability::Unavailable(installplan::reinstall::UNFINISHED.into())
    );
    assert_eq!(
        of(installplan::SetupKind::ReinstallWipe).availability,
        Availability::Ready
    );
    assert!(disk.has_rusty_bucket());
}

// AUD-2026-11-15-155: "Re-install, keep my data" erases the old system at its first write, so that step says so and is not undoable,
// in the plan the planner makes and in the one the kernel rebuilds from the window's lines.
#[test]
fn keeping_the_data_says_the_old_system_is_erased_at_once_and_cannot_be_undone() {
    let disk = earlier_install();
    let machine = Machine {
        disks: vec![disk.clone()],
    };
    let protection = Protection::default();
    let plans = ready_plans(&machine, &protection, &Settings::default());
    let plan = plans
        .iter()
        .find(|p| p.setup == installplan::SetupKind::ReinstallKeep)
        .expect("offered");
    let first = &plan.steps[0];
    assert!(!first.reversible, "{first:?}");
    assert!(first.text.contains(installplan::reinstall::OLD_SYSTEM_GOES));
    assert!(plan.has_irreversible());
    let back =
        decode_plan(&encode_plan(plan), std::slice::from_ref(&disk), &protection).expect("reads");
    assert!(!back.steps[0].reversible);
}

/// A disk whose table a power cut left short keeps its state, its partitions and its sentence on the bus, and no plan is made for it.
#[test]
fn a_cut_short_disk_survives_the_trip_and_is_planned_nothing() {
    let mut disk = nuc();
    let installplan::disk::Layout::Gpt {
        disk_guid,
        partitions,
    } = disk.layout.clone()
    else {
        panic!("the NUC has a table");
    };
    disk.layout = installplan::disk::Layout::CutShort {
        disk_guid,
        partitions,
    };
    let back = trip(&disk);
    assert_eq!(back, disk);
    let machine = Machine { disks: vec![back] };
    let protection = nuc_protection();
    let settings = Settings::default();
    let planner = Planner::new(&machine, &settings, &protection, &NoResize);
    for offer in planner.offers() {
        let why = planner
            .plan(&offer, None, &mut Counter::default())
            .expect_err("nothing is planned on a table that is cut short");
        assert!(
            format!("{why}").contains("Repair it from the backup"),
            "{why}"
        );
    }
}
