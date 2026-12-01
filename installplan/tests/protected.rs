// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dev NUC's Fedora (p1 to p3) and Scratch (p8) partitions are never in any plan, and nothing
//! the person did not pick is touched.

mod common;

use common::layouts::*;
use common::{assert_sound, block_parts, guid_of};
use installplan::{
    AdvancedChoices, ApplyError, Availability, Counter, DataChoice, EspChoice, NoResize, PlanError,
    Planner, Protection, Settings, SetupKind, StepKind, apply,
};
use rb_block::{BlockDevice, DiskOp};

const SEEDS: [u8; 8] = [
    NUC_FEDORA_ESP,
    NUC_FEDORA_BOOT,
    NUC_FEDORA_ROOT,
    NUC_WIN_ESP,
    NUC_MSR,
    NUC_WIN,
    NUC_RECOVERY,
    NUC_SCRATCH,
];

fn is_protected_seed(s: u8) -> bool {
    [
        NUC_FEDORA_ESP,
        NUC_FEDORA_BOOT,
        NUC_FEDORA_ROOT,
        NUC_SCRATCH,
    ]
    .contains(&s)
}

#[test]
fn the_whole_disk_is_refused_by_name_and_by_plan() {
    let (m, s, p) = (nuc_machine(), Settings::default(), nuc_protection());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let whole = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    assert!(
        matches!(whole.availability, Availability::Refused(_)),
        "{:?}",
        whole.availability
    );
    let err = planner
        .plan(&whole, None, &mut Counter::default())
        .unwrap_err();
    assert!(matches!(err, PlanError::DiskHasProtected { .. }), "{err:?}");
}

#[test]
fn no_one_click_plan_touches_fedora_or_scratch() {
    let (m, s, p) = (nuc_machine(), Settings::default(), nuc_protection());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let disk = nuc();
    for offer in planner.offers() {
        if let Ok(plan) = planner.plan(&offer, None, &mut Counter::default()) {
            assert_sound(&disk, &plan, &p, &s);
            for part in disk.partitions().iter().filter(|x| p.is_protected(x)) {
                for new in plan.created() {
                    assert!(
                        new.last < part.first || part.last < new.first,
                        "{} overlaps {}",
                        new.name,
                        part.name
                    );
                }
            }
        }
    }
}

#[test]
fn every_pick_of_partitions_in_advanced_mode_is_safe() {
    let (m, s, p) = (nuc_machine(), Settings::default(), nuc_protection());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let disk = nuc();
    let g = |i: usize| guid_of(SEEDS[i]);
    let mut made = 0;
    for mask in 0u32..256 {
        let erase: Vec<_> = (0..8).filter(|i| mask >> i & 1 == 1).map(g).collect();
        let esps = std::iter::once(EspChoice::New).chain((0..8).map(|i| EspChoice::Reuse(g(i))));
        for esp in esps.collect::<Vec<_>>() {
            let datas = std::iter::once(DataChoice::New {
                bytes: None,
                at: None,
            })
            .chain((0..8).map(|i| DataChoice::Reuse(g(i))));
            for data in datas.collect::<Vec<_>>() {
                let mut picked: Vec<u8> = (0..8)
                    .filter(|i| mask >> i & 1 == 1)
                    .map(|i| SEEDS[i])
                    .collect();
                if let EspChoice::Reuse(x) = &esp {
                    picked.push(x[0]);
                }
                if let DataChoice::Reuse(x) = &data {
                    picked.push(x[0]);
                }
                let choices = AdvancedChoices {
                    erase: erase.clone(),
                    esp: esp.clone(),
                    data: data.clone(),
                };
                let result = planner.advanced("nvme0", &choices, &mut Counter::default());
                if picked.iter().any(|s| is_protected_seed(*s)) {
                    assert!(
                        result.is_err(),
                        "a protected pick produced a plan: {choices:?}"
                    );
                } else if let Ok(plan) = result {
                    made += 1;
                    assert_sound(&disk, &plan, &p, &s);
                }
            }
        }
    }
    assert!(made >= 20, "plenty of picks do plan ({made})");
}

#[test]
fn a_protected_pick_says_which_partition() {
    let (m, s, p) = (nuc_machine(), Settings::default(), nuc_protection());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_FEDORA_ROOT)],
        esp: EspChoice::New,
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let err = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .unwrap_err();
    match err {
        PlanError::Protected { index, name, .. } => {
            assert_eq!(index, 3);
            assert_eq!(name, "fedora-root");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_protected_partition_cannot_be_cleared() {
    let disk = nuc();
    let p = nuc_protection();
    for part in disk.partitions() {
        assert_eq!(p.clear(part).is_err(), p.is_protected(part));
    }
    assert!(Protection::new(&[[1u8; 16]]).is_ok());
    let many: Vec<_> = (0..65u8).map(guid_of).collect();
    assert!(
        Protection::new(&many).is_err(),
        "a list past its limit is an error, not a silent cut"
    );
}

#[test]
fn a_forged_plan_is_stopped_before_a_single_write() {
    let disk = common::layouts::small_nuc();
    let s = small_settings();
    let p = nuc_protection();
    let m = installplan::Machine {
        disks: vec![disk.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::ReplaceWindows)
        .expect("offered");
    let mut plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    // Someone moves the data partition into Fedora's root.
    let root = disk
        .partitions()
        .iter()
        .find(|x| x.guid == guid_of(NUC_FEDORA_ROOT))
        .expect("exists");
    for step in &mut plan.steps {
        if let StepKind::Create(np) = &mut step.kind
            && np.role == installplan::Role::Data
        {
            np.first = root.first + 8;
            np.last = root.first + 8 + 8191;
        }
    }
    let mut img = common::image(&disk);
    img.clear_ops();
    let before = img.bytes().to_vec();
    let err = apply(&mut img, &plan, &p).unwrap_err();
    assert!(matches!(err, ApplyError::Geometry(_)), "{err:?}");
    assert_eq!(img.bytes(), &before[..]);
    assert!(
        img.ops()
            .iter()
            .all(|op| !matches!(op, DiskOp::Write { .. })),
        "{:?}",
        img.ops()
    );
    let _ = (block_parts(&disk), img.sector_count());
}
