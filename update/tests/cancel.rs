// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AUD-2026-11-15-179: an update that waits (staged, or armed and never started) can be canceled, and an install replaces an armed
//! release that never started; a trial that started cannot be canceled.

mod common;

use common::{boot_and_check, manifest, new_disk, open, source, update_17, version};
use rb_update::slot::{Phase, Slot, SlotStatus};
use rb_update::updater::SlotError;

#[test]
fn an_armed_update_that_never_started_is_canceled_in_one_save() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    u.install(&m, &mut source(&parts)).expect("install");
    u.arm_trial().expect("arm");
    let saves = disk.ops();
    assert!(u.waiting_unstarted());
    assert_eq!(u.cancel_waiting(), Ok(Slot::B));
    assert_eq!(disk.ops(), saves + 1, "one save");
    let s = *open(&disk).state();
    assert_eq!((s.phase, s.active), (Phase::Idle, Slot::A));
    assert_eq!(s.record(Slot::B).status, SlotStatus::Empty);
    assert_eq!(s.trust.high_water, 10, "nothing was committed");
    assert_eq!(boot_and_check(&disk).slot, Slot::A);
    // Nothing waits now; the same release can be installed again later.
    let mut u = open(&disk);
    assert!(matches!(u.cancel_waiting(), Err(SlotError::WrongPhase(_))));
    assert_eq!(u.install(&m, &mut source(&parts)), Ok(Slot::B));
}

#[test]
fn a_staged_update_is_canceled_too() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    u.install(&m, &mut source(&parts)).expect("install");
    assert_eq!(u.cancel_waiting(), Ok(Slot::B));
    assert_eq!(open(&disk).state().phase, Phase::Idle);
}

#[test]
fn an_install_replaces_an_armed_release_that_never_started() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    u.install(&m, &mut source(&parts)).expect("install");
    u.arm_trial().expect("arm");
    // The publisher withdrew 17 and published its fix, 18.
    let (fix, fix_parts) = manifest(version(0, 4, 3), 18);
    assert_eq!(u.install(&fix, &mut source(&fix_parts)), Ok(Slot::B));
    let s = *open(&disk).state();
    assert_eq!(s.phase, Phase::Staged);
    assert_eq!(s.record(Slot::B).sequence, 18);
}

#[test]
fn a_trial_that_started_is_neither_canceled_nor_replaced() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    u.install(&m, &mut source(&parts)).expect("install");
    u.arm_trial().expect("arm");
    assert!(
        open(&disk)
            .on_boot()
            .expect("the stage counts a boot")
            .trial
    );
    let mut u = open(&disk);
    assert!(!u.waiting_unstarted());
    assert!(matches!(u.cancel_waiting(), Err(SlotError::WrongPhase(_))));
    let (fix, fix_parts) = manifest(version(0, 4, 3), 18);
    assert!(matches!(
        u.install(&fix, &mut source(&fix_parts)),
        Err(SlotError::WrongPhase(_))
    ));
}
