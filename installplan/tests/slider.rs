// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The slider: free space first, shrinking only through a backend that says it can, and never below
//! the other system's used space plus headroom.

mod common;

use common::layouts::*;
use common::{GIB, assert_sound};
use installplan::disk::{Disk, Part};
use installplan::{
    Availability, Counter, Machine, NoResize, PlanError, Planner, ResizeBackend, Settings,
    SetupKind, StepKind,
};

/// A backend that can shrink anything to a fraction of its size.
struct Fraction(u64);

impl ResizeBackend for Fraction {
    fn shrink_floor(&self, d: &Disk, p: &Part) -> Option<u64> {
        Some(p.sectors() * u64::from(d.sector_size) * self.0 / 100)
    }
}

fn beside(planner: &Planner) -> installplan::Offer {
    planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::BesideWindows)
        .expect("offered")
}

#[test]
fn free_space_is_the_slider_when_nothing_can_shrink() {
    let m = Machine {
        disks: vec![windows_laptop(100)],
    };
    let (s, p) = (Settings::default(), installplan::Protection::default());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = beside(&planner);
    let slider = offer.slider.clone().expect("free space gives a slider");
    assert!(slider.donor.is_none());
    assert_eq!(slider.default_rb_bytes, slider.max_rb_bytes);
    assert!(slider.max_rb_bytes >= 100 * GIB);
    for pct in [0, 25, 50, 100] {
        let bytes = slider.bytes_for_percent(pct);
        let plan = planner
            .plan(&offer, Some(bytes), &mut Counter::default())
            .expect("plans");
        assert!(!plan.has_irreversible());
        assert!(
            plan.steps
                .iter()
                .all(|st| !matches!(st.kind, StepKind::Shrink { .. }))
        );
        assert_sound(&m.disks[0], &plan, &p, &s);
    }
    let too_big = slider.max_rb_bytes + slider.step_bytes;
    assert!(matches!(
        planner.plan(&offer, Some(too_big), &mut Counter::default()),
        Err(PlanError::SizeOutOfRange { .. })
    ));
    let too_small = slider.min_rb_bytes - slider.step_bytes;
    assert!(matches!(
        planner.plan(&offer, Some(too_small), &mut Counter::default()),
        Err(PlanError::SizeOutOfRange { .. })
    ));
}

#[test]
fn no_free_space_and_no_backend_says_so_in_plain_words() {
    let m = Machine {
        disks: vec![windows_laptop(0)],
    };
    let (s, p) = (Settings::default(), installplan::Protection::default());
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = beside(&planner);
    match offer.availability {
        Availability::Unavailable(why) => {
            assert!(why.contains("cannot make room by shrinking yet"), "{why}")
        }
        other => panic!("{other:?}"),
    }
    assert!(offer.slider.is_none());
}

#[test]
fn shrinking_is_offered_only_when_a_backend_says_it_can() {
    let m = Machine {
        disks: vec![windows_laptop(0)],
    };
    let (s, p) = (Settings::default(), installplan::Protection::default());
    let backend = Fraction(50);
    let planner = Planner::new(&m, &s, &p, &backend);
    let offer = beside(&planner);
    assert_eq!(offer.availability, Availability::Ready);
    let slider = offer.slider.clone().expect("a backend gives a slider");
    let donor = slider.donor.clone().expect("Windows gives up space");
    // Used 180 GiB: headroom is 20% (36 GiB), and the backend's own floor (half of 475 GiB) is higher.
    assert_eq!(donor.used_bytes, 180 * GIB);
    assert_eq!(donor.keep_bytes, 475 * GIB / 2);
    assert!(
        slider.free_bytes < GIB,
        "only a sliver is left over at the end of the disk"
    );
    assert_eq!(
        slider.donor_keeps(slider.min_rb_bytes),
        Some(donor.current_bytes - slider.min_rb_bytes)
    );
    assert_eq!(slider.donor_keeps(0), None);
}

#[test]
fn the_other_system_never_gets_less_than_its_used_space_plus_headroom() {
    for floor in [10, 30, 50, 80] {
        let m = Machine {
            disks: vec![windows_laptop(0), dual_boot()]
                .into_iter()
                .take(1)
                .collect(),
        };
        let (s, p) = (Settings::default(), installplan::Protection::default());
        let backend = Fraction(floor);
        let planner = Planner::new(&m, &s, &p, &backend);
        let offer = beside(&planner);
        let slider = offer.slider.clone().expect("slider");
        let donor = slider.donor.clone().expect("donor");
        for pct in 0..=100 {
            let bytes = slider.bytes_for_percent(pct);
            let plan = planner
                .plan(&offer, Some(bytes), &mut Counter::default())
                .expect("plans");
            assert_sound(&m.disks[0], &plan, &p, &s);
            let keeps = slider.donor_keeps(bytes).unwrap_or(donor.current_bytes);
            assert!(
                keeps >= donor.keep_bytes,
                "floor {floor}%, slider {pct}%: {keeps} < {}",
                donor.keep_bytes
            );
            assert!(
                keeps >= s.keep_for(donor.used_bytes),
                "below used space plus headroom"
            );
            if bytes > slider.free_bytes {
                assert!(
                    plan.has_irreversible()
                        && matches!(plan.confirm, installplan::Confirm::Warning { .. })
                );
            }
        }
        // The headroom is a setting: asking for more headroom shrinks the slider.
        let roomier = Settings {
            headroom_min_bytes: 100 * GIB,
            ..Settings::default()
        };
        let planner2 = Planner::new(&m, &roomier, &p, &backend);
        let slider2 = beside(&planner2).slider;
        if let Some(s2) = slider2 {
            assert!(s2.max_rb_bytes <= slider.max_rb_bytes);
        }
    }
}

#[test]
fn a_partition_with_unknown_use_is_never_shrunk() {
    let mut d = windows_laptop(0);
    if let installplan::Layout::Gpt { partitions, .. } = &mut d.layout {
        for part in partitions.iter_mut() {
            part.used_bytes = None;
        }
    }
    let m = Machine { disks: vec![d] };
    let (s, p) = (Settings::default(), installplan::Protection::default());
    let backend = Fraction(10);
    let planner = Planner::new(&m, &s, &p, &backend);
    assert!(matches!(
        beside(&planner).availability,
        Availability::Unavailable(_)
    ));
}

#[test]
fn the_slider_takes_free_space_before_it_shrinks_anything() {
    // 40 GiB free after Windows' recovery partition, and Windows can give more.
    let m = Machine {
        disks: vec![windows_laptop(40)],
    };
    let (s, p) = (Settings::default(), installplan::Protection::default());
    let backend = Fraction(50);
    let planner = Planner::new(&m, &s, &p, &backend);
    let offer = beside(&planner);
    let slider = offer.slider.clone().expect("slider");
    assert!(slider.free_bytes >= 40 * GIB && slider.free_bytes < 41 * GIB);
    let in_free = planner
        .plan(&offer, Some(slider.free_bytes), &mut Counter::default())
        .expect("plans");
    assert!(!in_free.has_irreversible());
    let beyond = planner
        .plan(&offer, Some(slider.max_rb_bytes), &mut Counter::default())
        .expect("plans");
    assert!(beyond.has_irreversible());
}
