// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Power loss at every step of an update. A whole update (install, trial, self-tests, commit or
//! rollback) is run once to count its writes; then it is run again for every write, with the power
//! going out in that write (nothing of it lands, and then the first half of it lands), and the machine
//! is rebooted. After every cut:
//!
//! - the state can be read, and is consistent;
//! - the boot stage picks a slot that holds a **complete image** (the old one or the new one, never a
//!   half-written one), and a trial slot only if it was fully written and verified;
//! - the active slot's image was never touched, and the downgrade and replay counters did not go back;
//! - the trial's boot counter never goes past the limit;
//! - the machine can be driven forward to a finished state.

mod common;

use common::{Outcome, boot_and_check, factory_image, new_disk, open, session};
use rb_update::boot::Verdict;
use rb_update::fake::Disk;
use rb_update::slot::{Phase, Slot, SlotStatus};

const OUTCOMES: [Outcome; 3] = [Outcome::Pass, Outcome::Fail, Outcome::NeverReports];

/// What the boot stage and the running system do from wherever the machine is, until it is idle.
fn drive(disk: &Disk, outcome: Outcome) {
    for _ in 0..12 {
        let mut u = open(disk);
        let boot = u.on_boot().expect("on_boot");
        if boot.trial {
            match outcome {
                Outcome::Pass => {
                    assert_eq!(u.report_selftests(boot.slot, true), Ok(Verdict::Committed));
                    return;
                }
                Outcome::Fail => {
                    assert_eq!(
                        u.report_selftests(boot.slot, false),
                        Ok(Verdict::RolledBack)
                    );
                    return;
                }
                Outcome::NeverReports => continue,
            }
        }
        if u.state().phase == Phase::Staged {
            u.arm_trial().expect("arm");
            continue;
        }
        return;
    }
    panic!("the machine never settled");
}

/// Checks everything that must hold whatever the machine went through.
fn check_machine(disk: &Disk) {
    let u = open(disk);
    let s = *u.state();
    assert!(s.is_consistent());
    assert!(s.trust.high_water >= 10 && s.trust.installed >= common::factory_version());
    assert!(s.boot_count <= s.max_boots);
    if s.active == Slot::A {
        assert_eq!(
            disk.slot_bytes(Slot::A)[..factory_image().len()],
            factory_image()[..],
            "the active image was touched"
        );
        assert_eq!(
            s.trust.high_water,
            10.max(if s.record(Slot::A).sequence > 10 {
                17
            } else {
                10
            })
        );
    } else {
        assert_eq!(
            (s.trust.installed, s.trust.high_water),
            (common::version(0, 4, 2), 17)
        );
    }
}

fn count_ops(outcome: Outcome) -> usize {
    let disk = new_disk();
    let before = disk.ops();
    session(&disk, outcome).expect("the uncut session");
    disk.ops() - before
}

fn settle_and_check(disk: &Disk, outcome: Outcome) {
    check_machine(disk);
    boot_and_check(disk);
    drive(disk, outcome);
    check_machine(disk);
    boot_and_check(disk);
    let s = *open(disk).state();
    assert_eq!(s.phase, Phase::Idle, "a finished machine is idle");
}

#[test]
fn a_power_cut_in_any_write_of_any_update_leaves_a_bootable_machine() {
    for outcome in OUTCOMES {
        let total = count_ops(outcome);
        assert!(total >= 8, "{outcome:?}: only {total} writes");
        for n in 0..total {
            for torn in [false, true] {
                let disk = new_disk();
                disk.cut_at(n, torn);
                let err = session(&disk, outcome).expect_err("the cut must surface");
                assert!(err.is_power_loss(), "{outcome:?} write {n}: {err:?}");
                assert!(disk.is_off());
                disk.power_on();
                settle_and_check(&disk, outcome);
                let s = *open(&disk).state();
                match outcome {
                    Outcome::Pass => {
                        // Either it got through, or retrying from scratch does.
                        if s.active != Slot::B {
                            session(&disk, Outcome::Pass).unwrap_or_else(|e| {
                                panic!("retry after write {n} (torn {torn}): {e:?}")
                            });
                            check_machine(&disk);
                            assert_eq!(open(&disk).state().active, Slot::B);
                        }
                    }
                    _ => assert_eq!(
                        s.active,
                        Slot::A,
                        "{outcome:?}: an update that did not pass must not be active"
                    ),
                }
            }
        }
    }
}

#[test]
fn a_cut_in_the_commit_is_all_or_nothing() {
    // The last write of a passing update is the commit; a cut in it means "not committed".
    let total = count_ops(Outcome::Pass);
    for torn in [false, true] {
        let disk = new_disk();
        disk.cut_at(total - 1, torn);
        assert!(session(&disk, Outcome::Pass).is_err());
        disk.power_on();
        let s = *open(&disk).state();
        assert_eq!((s.active, s.phase), (Slot::A, Phase::Trial));
        assert_eq!(
            s.trust.high_water, 10,
            "the counters move only with the commit"
        );
        // The trial is still on offer, and passing again commits.
        let mut u = open(&disk);
        let boot = u.on_boot().expect("boot");
        assert!(boot.trial && boot.slot == Slot::B);
        assert_eq!(u.report_selftests(Slot::B, true), Ok(Verdict::Committed));
        assert_eq!(open(&disk).state().trust.high_water, 17);
    }
}

#[test]
fn a_cut_while_writing_the_slot_discards_it_at_the_next_boot() {
    let disk = new_disk();
    // Cut in the middle of the component data (after the "installing" save, before "staged").
    disk.cut_at(3, true);
    assert!(session(&disk, Outcome::Pass).is_err());
    disk.power_on();
    let s = *open(&disk).state();
    assert_eq!(
        (s.phase, s.record(Slot::B).status),
        (Phase::Installing, SlotStatus::Writing)
    );
    let mut u = open(&disk);
    let boot = u.on_boot().expect("boot");
    assert_eq!((boot.slot, boot.trial), (Slot::A, false));
    assert_eq!(
        boot.recovered,
        Some(rb_update::boot::Recovery::InstallDiscarded)
    );
    assert_eq!(
        (u.state().phase, u.state().record(Slot::B).status),
        (Phase::Idle, SlotStatus::Empty)
    );
}

/// A small, seeded generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % limit.max(1) as u64) as usize
    }
}

#[test]
fn two_cuts_in_a_row_including_one_during_recovery() {
    let seed = std::env::var("UPDATE_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5eed_b007_u64);
    println!("UPDATE_SEED={seed}");
    let mut rng = Rng(seed);
    for round in 0..400 {
        let outcome = OUTCOMES[rng.below(3)];
        let total = count_ops(outcome);
        let disk = new_disk();
        disk.cut_at(rng.below(total), rng.below(2) == 1);
        assert!(session(&disk, outcome).is_err());
        disk.power_on();
        // The second cut lands somewhere in the next few writes of the recovery and the retry.
        disk.cut_at(rng.below(6), rng.below(2) == 1);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session(&disk, outcome)));
        disk.power_on();
        settle_and_check(&disk, outcome);
        let _ = round;
    }
}
