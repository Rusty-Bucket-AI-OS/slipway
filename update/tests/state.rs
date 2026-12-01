// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The boot-state record: a versioned binary format read through one strict gateway.

mod common;

use common::version;
use rb_update::error::StateError;
use rb_update::slot::{BootState, Phase, Slot, SlotRecord, SlotStatus};
use rb_update::state::{RECORD_LEN, StateStore, load, save};
use sha2::{Digest, Sha256};

const GOLDEN_V1: &[u8] = include_bytes!("golden/state-v1.bin");

/// A machine mid-trial: the factory image in A (good), the new one in B (written, on its second boot).
fn trial_state() -> BootState {
    let mut s = BootState::factory(Slot::A, version(0, 4, 0), 10);
    s.generation = 5;
    s.phase = Phase::Trial;
    s.boot_count = 2;
    s.slots[1] = SlotRecord {
        status: SlotStatus::Written,
        version: version(0, 4, 2),
        sequence: 17,
    };
    s
}

/// Sets the checksum of `r` to match its body (so only the field under test is wrong).
fn reseal(mut r: Vec<u8>) -> Vec<u8> {
    let sum = Sha256::digest(&r[..72]);
    r[72..].copy_from_slice(&sum);
    r
}

#[test]
fn version_1_golden_record_reads_and_is_written_byte_for_byte() {
    assert_eq!(GOLDEN_V1.len(), RECORD_LEN);
    assert_eq!(BootState::parse(GOLDEN_V1), Ok(trial_state()));
    assert_eq!(
        trial_state().to_bytes(),
        GOLDEN_V1,
        "the writer changed v1's bytes. The record is FROZEN: every installed boot stage reads it with the code it was \
         installed with, and nothing updates the stage (AUD-2026-11-15-182). A stage that refused a new version would boot \
         slot A uncounted on every machine. Change it only together with an update path for the stage"
    );
}

#[test]
fn records_round_trip_in_every_phase() {
    let mut states = vec![
        BootState::factory(Slot::B, version(1, 2, 3), u64::MAX >> 1),
        trial_state(),
    ];
    let mut s = trial_state();
    s.phase = Phase::Staged;
    s.boot_count = 0;
    states.push(s);
    s.phase = Phase::Installing;
    s.slots[1].status = SlotStatus::Writing;
    states.push(s);
    s.phase = Phase::Idle;
    s.slots[1].status = SlotStatus::Bad;
    states.push(s);
    for st in states {
        assert_eq!(BootState::parse(&st.to_bytes()), Ok(st));
    }
}

#[test]
fn any_single_flipped_bit_is_refused() {
    let good = trial_state().to_bytes();
    for bit in 0..RECORD_LEN * 8 {
        let mut r = good.clone();
        r[bit / 8] ^= 1 << (bit % 8);
        assert!(BootState::parse(&r).is_err(), "bit {bit}");
    }
}

#[test]
fn wrong_sizes_magic_and_versions_are_refused() {
    let good = trial_state().to_bytes();
    assert_eq!(BootState::parse(&[]), Err(StateError::Malformed));
    assert_eq!(
        BootState::parse(&good[..RECORD_LEN - 1]),
        Err(StateError::Malformed)
    );
    let mut long = good.clone();
    long.push(0);
    assert_eq!(BootState::parse(&long), Err(StateError::Malformed));
    let mut bad_magic = good.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        BootState::parse(&reseal(bad_magic)),
        Err(StateError::Malformed)
    );
    for v in [0u16, 2, 0x100] {
        let mut r = good.clone();
        r[4..6].copy_from_slice(&v.to_le_bytes());
        assert_eq!(
            BootState::parse(&reseal(r)),
            Err(StateError::UnsupportedVersion(v))
        );
    }
}

#[test]
fn records_whose_fields_do_not_fit_together_are_refused_even_with_a_good_checksum() {
    let good = trial_state().to_bytes();
    // (offset, new value, what)
    let edits: [(usize, u8, &str); 14] = [
        (6, 1, "reserved byte"),
        (21, 1, "padding"),
        (25, 1, "slot padding"),
        (62, 1, "installed padding"),
        (16, 2, "unknown active slot"),
        (17, 9, "unknown phase"),
        (18, 0, "target is the active slot"),
        (19, 4, "boot count above the limit"),
        (20, 0, "limit of zero"),
        (20, 9, "limit above 8"),
        (24, 4 + 1, "unknown status"),
        (24, 4, "active slot is bad"),
        (40, 3, "target slot is good while a trial runs"),
        (17, 0, "boot count while idle"),
    ];
    for (at, value, what) in edits {
        let mut r = good.clone();
        r[at] = value;
        assert!(BootState::parse(&reseal(r)).is_err(), "{what}");
    }
    // The installed version must be the active slot's.
    let mut r = good.clone();
    r[56] = 9;
    assert_eq!(BootState::parse(&reseal(r)), Err(StateError::BadField));
    // The replay counter cannot be below the active slot's sequence.
    let mut r = good;
    r[64] = 3;
    assert_eq!(BootState::parse(&reseal(r)), Err(StateError::BadField));
}

struct Copies([Vec<u8>; 2]);

impl StateStore for Copies {
    fn read(&mut self, copy: usize) -> Result<Vec<u8>, rb_update::state::StoreError> {
        Ok(self.0[copy].clone())
    }
    fn write(&mut self, copy: usize, data: &[u8]) -> Result<(), rb_update::state::StoreError> {
        self.0[copy] = data.to_vec();
        Ok(())
    }
}

#[test]
fn loading_takes_the_newer_valid_copy_and_each_generation_has_its_own_copy() {
    let mut store = Copies([vec![], vec![]]);
    assert_eq!(load(&mut store), Ok(None));
    let mut s = BootState::factory(Slot::A, version(0, 4, 0), 10);
    for generation in 0..5 {
        s.generation = generation;
        save(&mut store, &s).expect("save");
        assert_eq!(
            load(&mut store).expect("load").map(|l| l.generation),
            Some(generation)
        );
    }
    // The newest copy is damaged: the previous generation (in the other copy) is used.
    store.0[0][30] ^= 1;
    assert_eq!(
        load(&mut store).expect("load").map(|l| l.generation),
        Some(3)
    );
    // A record in the wrong copy for its generation is ignored (it cannot be a real write).
    let mut store = Copies([vec![], vec![]]);
    s.generation = 4;
    store.0[1] = s.to_bytes();
    assert_eq!(load(&mut store), Ok(None));
}
