// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The A/B update state machine, without power cuts (those are in `power_loss.rs`).

mod common;

use common::{
    Outcome, boot_and_check, factory_image, factory_version, flaky_source, new_disk, open, session,
    source, update_17, version,
};
use rb_update::boot::{Recovery, Verdict};
use rb_update::error::UpdateError;
use rb_update::fake::MemSource;
use rb_update::slot::{Phase, Slot, SlotStatus};
use rb_update::updater::SlotError;

#[test]
fn a_fresh_machine_boots_its_factory_image() {
    let disk = new_disk();
    let boot = boot_and_check(&disk);
    assert_eq!(
        (boot.slot, boot.trial, boot.recovered),
        (Slot::A, false, None)
    );
}

#[test]
fn a_passing_update_is_installed_tried_and_committed() {
    let disk = new_disk();
    let (m, parts, image) = update_17();
    let mut u = open(&disk);
    assert_eq!(u.install(&m, &mut source(&parts)), Ok(Slot::B));
    assert_eq!(
        (u.state().phase, u.state().record(Slot::B).status),
        (Phase::Staged, SlotStatus::Written)
    );
    // Staged is not tried until asked, and the machine keeps booting the old image.
    assert_eq!(boot_and_check(&disk).slot, Slot::A);
    let mut u = open(&disk);
    u.arm_trial().expect("arm");
    assert_eq!(boot_and_check(&disk).slot, Slot::B);
    let mut u = open(&disk);
    let boot = u.on_boot().expect("boot");
    assert!(boot.trial && boot.slot == Slot::B);
    assert_eq!(u.state().boot_count, 2, "each trial boot is counted");
    assert_eq!(u.report_selftests(Slot::B, true), Ok(Verdict::Committed));
    let s = *u.state();
    assert_eq!((s.active, s.phase, s.boot_count), (Slot::B, Phase::Idle, 0));
    assert_eq!(
        (s.trust.installed, s.trust.high_water),
        (version(0, 4, 2), 17)
    );
    // The old image is kept as the fallback, untouched.
    assert_eq!(s.record(Slot::A).status, SlotStatus::Good);
    assert_eq!(
        disk.slot_bytes(Slot::A)[..factory_image().len()],
        factory_image()[..]
    );
    assert_eq!(disk.slot_bytes(Slot::B)[..image.len()], image[..]);
    let boot = boot_and_check(&disk);
    assert_eq!((boot.slot, boot.trial), (Slot::B, false));
}

#[test]
fn a_failing_update_is_marked_bad_and_the_old_image_keeps_booting() {
    let disk = new_disk();
    session(&disk, Outcome::Fail).expect("session");
    let u = open(&disk);
    let s = *u.state();
    assert_eq!((s.active, s.phase), (Slot::A, Phase::Idle));
    assert_eq!(s.record(Slot::B).status, SlotStatus::Bad);
    assert_eq!(
        (s.trust.installed, s.trust.high_water),
        (factory_version(), 10),
        "nothing moved forward"
    );
    // AUD-2026-11-15-174: it is known as the release that failed here (not offered again, said once).
    let failed = s.failed_here().expect("failed here");
    assert_eq!(failed.sequence, s.record(Slot::B).sequence);
    assert_eq!(boot_and_check(&disk).slot, Slot::A);
}

#[test]
fn a_build_that_never_reports_gets_exactly_max_boots_tries() {
    let disk = new_disk();
    session(&disk, Outcome::NeverReports).expect("session");
    // The session did `max_boots` trial boots and then one more that found the trial used up.
    let mut u = open(&disk);
    assert_eq!(u.state().phase, Phase::Idle);
    assert_eq!(u.state().record(Slot::B).status, SlotStatus::Bad);
    // Replay the story and look at each boot.
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u2 = open(&disk);
    u2.install(&m, &mut source(&parts)).expect("install");
    u2.arm_trial().expect("arm");
    let mut seen = Vec::new();
    for _ in 0..5 {
        let mut u = open(&disk);
        let b = u.on_boot().expect("boot");
        seen.push((b.slot, b.trial, b.recovered));
    }
    assert_eq!(
        seen,
        [
            (Slot::B, true, None),
            (Slot::B, true, None),
            (Slot::B, true, None),
            (Slot::A, false, Some(Recovery::TrialExhausted)),
            (Slot::A, false, None),
        ]
    );
    assert_eq!(u.on_boot().map(|b| b.slot), Ok(Slot::A));
}

#[test]
fn only_the_inactive_slot_is_ever_written() {
    let disk = new_disk();
    session(&disk, Outcome::Pass).expect("first update");
    let writes = disk.device_writes();
    assert!(writes.iter().all(|(slot, _, _)| *slot == Slot::B));
    // The next update goes to the other slot (now the old factory slot), and the active one is
    // not touched.
    let parts = vec![common::body(5, 3000), common::body(6, 500)];
    let m = rb_update::manifest::Manifest {
        target: common::TARGET,
        os_version: version(0, 5, 0),
        sequence: 20,
        from: None,
        components: vec![
            common::component("kernel", &parts[0]),
            common::component("wasm-apps", &parts[1]),
        ],
        deltas: vec![],
    };
    let mut u = open(&disk);
    assert_eq!(u.install(&m, &mut source(&parts)), Ok(Slot::A));
    let later = &disk.device_writes()[writes.len()..];
    assert!(!later.is_empty() && later.iter().all(|(slot, _, _)| *slot == Slot::A));
}

#[test]
fn downgrades_and_replays_are_refused_before_anything_is_written() {
    let disk = new_disk();
    session(&disk, Outcome::Pass).expect("first update");
    let writes_before = disk.device_writes().len();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    assert_eq!(
        u.install(&m, &mut source(&parts)),
        Err(SlotError::Update(UpdateError::Replay))
    );
    let mut older = m.clone();
    older.os_version = version(0, 3, 9);
    older.sequence = 99;
    assert_eq!(
        u.install(&older, &mut source(&parts)),
        Err(SlotError::Update(UpdateError::Downgrade))
    );
    assert_eq!(disk.device_writes().len(), writes_before);
    assert_eq!(u.state().phase, Phase::Idle);
}

#[test]
fn a_bad_download_is_caught_discarded_and_leaves_the_old_image_alone() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut flipped = parts.clone();
    flipped[1][100] ^= 1;
    let mut u = open(&disk);
    assert_eq!(
        u.install(&m, &mut source(&flipped)),
        Err(SlotError::Update(UpdateError::HashMismatch))
    );
    assert_eq!(
        (u.state().phase, u.state().record(Slot::B).status),
        (Phase::Idle, SlotStatus::Empty)
    );
    // A short component, a source that fails half way, a component that is too long.
    let short = MemSource::new(&[("kernel", &parts[0][..4000]), ("wasm-apps", &parts[1])]);
    assert_eq!(
        u.install(&m, &mut { short }),
        Err(SlotError::Update(UpdateError::TooShort))
    );
    let err = u.install(&m, &mut flaky_source(&parts, 1000));
    assert!(matches!(err, Err(SlotError::Source(_))), "{err:?}");
    let mut long = parts[0].clone();
    long.push(0);
    let long = MemSource::new(&[("kernel", &long), ("wasm-apps", &parts[1])]);
    assert_eq!(
        u.install(&m, &mut { long }),
        Err(SlotError::Update(UpdateError::TooLong))
    );
    assert_eq!(u.state().phase, Phase::Idle);
    assert_eq!(boot_and_check(&disk).slot, Slot::A);
    // And a good one still installs afterwards.
    assert_eq!(u.install(&m, &mut source(&parts)), Ok(Slot::B));
}

#[test]
fn a_write_that_did_not_stick_is_caught_by_reading_the_slot_back() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    disk.lose_writes(Slot::B, true);
    let mut u = open(&disk);
    assert!(matches!(
        u.install(&m, &mut source(&parts)),
        Err(SlotError::Update(UpdateError::HashMismatch))
    ));
    assert_eq!(u.state().record(Slot::B).status, SlotStatus::Empty);
    disk.lose_writes(Slot::B, false);
    assert_eq!(u.install(&m, &mut source(&parts)), Ok(Slot::B));
}

#[test]
fn an_image_that_does_not_fit_is_refused() {
    let disk = new_disk();
    let (mut m, parts, _) = update_17();
    m.components[0].size = 9000;
    let mut u = open(&disk);
    assert_eq!(u.install(&m, &mut source(&parts)), Err(SlotError::TooBig));
    assert_eq!(u.state().phase, Phase::Idle);
}

#[test]
fn steps_that_do_not_apply_are_refused() {
    let disk = new_disk();
    let mut u = open(&disk);
    assert!(
        matches!(u.arm_trial(), Err(SlotError::WrongPhase(_))),
        "nothing staged"
    );
    assert!(
        matches!(
            u.report_selftests(Slot::A, true),
            Err(SlotError::WrongPhase(_))
        ),
        "no trial"
    );
    assert!(
        matches!(u.revert(), Err(SlotError::WrongPhase(_))),
        "no previous version"
    );
    let (m, parts, _) = update_17();
    u.install(&m, &mut source(&parts)).expect("install");
    u.arm_trial().expect("arm");
    assert!(matches!(u.arm_trial(), Err(SlotError::WrongPhase(_))));
    assert!(u.on_boot().expect("the trial starts").trial);
    assert!(
        matches!(
            u.install(&m, &mut source(&parts)),
            Err(SlotError::WrongPhase(_))
        ),
        "a trial is running"
    );
    assert!(
        matches!(u.cancel_waiting(), Err(SlotError::WrongPhase(_))),
        "a started trial is not canceled"
    );
    // The old system (slot A) cannot vouch for the new one.
    assert!(matches!(
        u.report_selftests(Slot::A, true),
        Err(SlotError::WrongPhase(_))
    ));
    assert_eq!(u.report_selftests(Slot::B, true), Ok(Verdict::Committed));
    assert!(
        matches!(
            u.report_selftests(Slot::B, true),
            Err(SlotError::WrongPhase(_))
        ),
        "reported twice"
    );
}

#[test]
fn reverting_keeps_the_version_left_as_the_fallback_and_its_package_a_replay() {
    let disk = new_disk();
    session(&disk, Outcome::Pass).expect("update");
    let mut u = open(&disk);
    assert_eq!(u.revert(), Ok(Slot::A));
    let s = *u.state();
    assert_eq!(
        (s.active, s.trust.installed, s.trust.high_water),
        (Slot::A, factory_version(), 17)
    );
    // AUD-2026-11-15-180: the version left stays good, as the fallback.
    assert_eq!(s.record(Slot::B).status, SlotStatus::Good);
    assert_eq!(s.failed_here(), None, "gone back from, not failed here");
    assert_eq!(boot_and_check(&disk).slot, Slot::A);
    let (m, parts, _) = update_17();
    assert_eq!(
        u.install(&m, &mut source(&parts)),
        Err(SlotError::Update(UpdateError::Replay))
    );
    // Its package is a replay, but a second revert brings it back.
    let mut u = open(&disk);
    assert_eq!(u.revert(), Ok(Slot::B));
    let s = *u.state();
    assert_eq!(
        (s.active, s.trust.installed, s.trust.high_water),
        (Slot::B, version(0, 4, 2), 17)
    );
    assert_eq!(s.record(Slot::A).status, SlotStatus::Good);
    assert_eq!(boot_and_check(&disk).slot, Slot::B);
}

#[test]
fn a_damaged_state_copy_falls_back_to_the_other_and_a_blank_disk_is_refused() {
    let disk = new_disk();
    session(&disk, Outcome::Pass).expect("update");
    let generation = open(&disk).state().generation;
    // Damage the newest copy: the previous state is read instead (generation - 1).
    disk.damage_state((generation % 2) as usize, 10);
    let u = open(&disk);
    assert_eq!(u.state().generation, generation - 1);
    // Damage both: nothing to read.
    disk.damage_state(((generation + 1) % 2) as usize, 10);
    assert!(matches!(
        rb_update::updater::Updater::open(disk.store(), disk.device()),
        Err(SlotError::NoState)
    ));
}

#[test]
fn after_a_failed_save_the_updater_refuses_everything_until_reopened() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut u = open(&disk);
    disk.cut_at(0, false);
    assert!(
        u.install(&m, &mut source(&parts))
            .expect_err("cut")
            .is_power_loss()
    );
    assert_eq!(u.on_boot(), Err(SlotError::Poisoned));
    assert_eq!(u.arm_trial(), Err(SlotError::Poisoned));
    disk.power_on();
    let mut u = open(&disk);
    assert_eq!(u.on_boot().map(|b| b.slot), Ok(Slot::A));
}

/// A source that gives big pieces is copied into the slot in pieces of [`rb_update::install::CHUNK`]: few device writes, none bigger.
#[test]
fn the_parts_are_copied_in_big_pieces() {
    let disk = new_disk();
    let (m, parts, _) = update_17();
    let mut big = source(&parts);
    big.max_read = usize::MAX;
    let mut u = open(&disk);
    assert_eq!(u.install(&m, &mut big), Ok(Slot::B));
    let writes = disk.device_writes();
    let chunk = rb_update::install::CHUNK;
    assert!(writes.iter().all(|(_, _, len)| *len <= chunk));
    let want: usize = parts.iter().map(|p| p.len().div_ceil(chunk)).sum();
    assert_eq!(writes.len(), want, "one write per piece of each part");
}
