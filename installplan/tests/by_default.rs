// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Protection by default (decision 286): a partition holding a Linux file system is protected unless the
//! person picks it, and the one-click setups never pick for them. The list of GUIDs (`protect.toml`)
//! stays above any pick.

mod common;

use common::layouts::*;
use common::{assert_sound, guid_of};
use installplan::{
    AdvancedChoices, Content, Counter, DataChoice, EspChoice, Machine, NoResize, PlanError,
    Planner, Protection, Settings, SetupKind, StepKind,
};

fn dual() -> (Machine, Settings, Protection) {
    let m = Machine {
        disks: vec![dual_boot()],
    };
    let p = Protection::default().by_default(&m.disks);
    (m, Settings::default(), p)
}

#[test]
fn only_linux_file_systems_are_protected_by_default() {
    let (m, _, p) = dual();
    for part in m.disks[0].partitions() {
        let linux_fs = matches!(
            part.content,
            Content::LinuxExt4 | Content::LinuxBtrfs | Content::LinuxOther
        );
        assert_eq!(p.is_protected(part), linux_fs, "{}", part.name);
        assert!(!p.is_hard(part), "{}: not on the list", part.name);
    }
    // Swap, and Windows' own partitions, are not in this tier.
    let laptop = Machine {
        disks: vec![linux_laptop()],
    };
    let p = Protection::default().by_default(&laptop.disks);
    let swap = laptop.disks[0]
        .partitions()
        .iter()
        .find(|x| x.content == Content::LinuxSwap)
        .expect("has swap");
    assert!(!p.is_protected(swap));
}

#[test]
fn the_whole_disk_is_refused_until_the_linux_partitions_are_picked() {
    let (m, s, p) = dual();
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let whole = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let err = planner
        .plan(&whole, None, &mut Counter::default())
        .unwrap_err();
    match &err {
        PlanError::NotPicked { index, name, holds } => {
            assert_eq!((*index, name.as_str(), *holds), (5, "boot", "Linux (ext4)"));
        }
        other => panic!("{other:?}"),
    }
    assert!(err.to_string().contains("Choose partitions myself"));
}

#[test]
fn replace_windows_never_lists_a_linux_partition() {
    let (m, s, p) = dual();
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let disk = &m.disks[0];
    for offer in planner.offers() {
        if let Ok(plan) = planner.plan(&offer, None, &mut Counter::default()) {
            assert_sound(disk, &plan, &p, &s);
            for step in &plan.steps {
                if let StepKind::Delete(c) = &step.kind {
                    assert!(
                        !matches!(c.content, Content::LinuxExt4 | Content::LinuxBtrfs),
                        "{:?} erased by {:?}",
                        c.name,
                        offer.kind
                    );
                }
            }
        }
    }
}

#[test]
fn a_tick_in_advanced_mode_picks_a_protected_linux_partition() {
    let (m, s, p) = dual();
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let root = m.disks[0]
        .partitions()
        .iter()
        .find(|x| x.name == "root")
        .expect("has root")
        .guid;
    let choices = AdvancedChoices {
        erase: vec![root],
        esp: EspChoice::New,
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let plan = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .expect("a pick is allowed");
    assert!(
        plan.steps
            .iter()
            .any(|st| matches!(&st.kind, StepKind::Delete(c) if c.guid == root))
    );
    // Nothing the person did not tick is in it.
    let deletes = plan
        .steps
        .iter()
        .filter(|st| matches!(st.kind, StepKind::Delete(_)))
        .count();
    assert_eq!(deletes, 1);
}

#[test]
fn the_list_stays_above_any_pick() {
    // The NUC: Fedora's GUIDs are on the list. Picking one is refused even though it is also a Linux file system.
    let m = Machine { disks: vec![nuc()] };
    let p = nuc_protection().by_default(&m.disks);
    let s = Settings::default();
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_SCRATCH)],
        esp: EspChoice::New,
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let err = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .unwrap_err();
    assert!(
        matches!(err, PlanError::Protected { index: 8, .. }),
        "{err:?}"
    );
    let whole = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let err = planner
        .plan(&whole, None, &mut Counter::default())
        .unwrap_err();
    assert!(
        matches!(err, PlanError::DiskHasProtected { index: 1, .. }),
        "{err:?}"
    );
}

#[test]
fn the_nuc_fixture_has_the_real_guids() {
    assert_eq!(
        installplan::ids::guid_text(&guid_of(NUC_FEDORA_ESP)),
        "c5161d4a-545e-43b1-86ad-c56a73471d20"
    );
    assert_eq!(
        installplan::ids::guid_text(&guid_of(NUC_SCRATCH)),
        "17a4daaf-779c-43a6-897c-37d77f046191"
    );
}
