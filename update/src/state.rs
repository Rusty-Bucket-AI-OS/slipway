// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Saving the boot state so that a power cut at any moment leaves a usable record.
//!
//! The state is one small **versioned** binary record ([`RECORD_LEN`] bytes, format 1,
//! [ADR-0048](../../docs/adr/0048-every-saved-format-versioned.md)) written to one of two copies,
//! alternating by generation: copy `generation % 2`. A write that is cut leaves that copy torn
//! (its checksum fails) or unchanged, and the other copy still holds the previous state. Loading
//! reads both and takes the valid one with the higher generation. Every transition of the update
//! state machine is exactly one such write, so it either happened or it did not.
//!
//! ```text
//! 0   "RBAB"   4  version (u16)   6  zero (u16)   8  generation (u64)
//! 16  active   17 phase   18 target   19 boot_count   20 max_boots   21..24 zero
//! 24  slot A: status, 0, major, minor, patch (u16 each), sequence (u64)      16 bytes
//! 40  slot B: the same                                                       16 bytes
//! 56  installed: major, minor, patch (u16 each), 0 (u16), high_water (u64)   16 bytes
//! 72  SHA-256 of bytes 0..72
//! ```
//!
//! Integers are little-endian. Every unused byte must be zero; an unknown version is refused (newer
//! is never guessed at), as is a record whose fields do not fit together ([`BootState::is_consistent`]).

use alloc::vec::Vec;

use sha2::{Digest, Sha256};

use crate::error::StateError;
use crate::slot::{BootState, Phase, Slot, SlotRecord, SlotStatus};
use crate::trust::Trust;
use crate::version::OsVersion;

/// The record's size in bytes.
pub const RECORD_LEN: usize = 104;
const BODY: usize = 72;
/// The format version this build writes and reads.
pub const VERSION: u16 = 1;
const MAGIC: [u8; 4] = *b"RBAB";

/// Why a copy could not be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The power went out (in tests); the device is off until the next boot.
    PowerLoss,
    /// The device failed.
    Io,
}

/// Where the two copies of the record live (two fixed sectors of the boot partition).
pub trait StateStore {
    /// Reads copy `copy` (0 or 1). May return fewer or more bytes than a record if the sector is
    /// damaged or blank; the reader judges.
    fn read(&mut self, copy: usize) -> Result<Vec<u8>, StoreError>;
    /// Writes copy `copy`. Not atomic: a power cut may leave it torn.
    fn write(&mut self, copy: usize, data: &[u8]) -> Result<(), StoreError>;
}

fn put_version(out: &mut [u8], v: OsVersion) {
    out[0..2].copy_from_slice(&v.major.to_le_bytes());
    out[2..4].copy_from_slice(&v.minor.to_le_bytes());
    out[4..6].copy_from_slice(&v.patch.to_le_bytes());
}

fn get_version(b: &[u8]) -> OsVersion {
    OsVersion {
        major: u16::from_le_bytes([b[0], b[1]]),
        minor: u16::from_le_bytes([b[2], b[3]]),
        patch: u16::from_le_bytes([b[4], b[5]]),
    }
}

fn get_u64(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(b);
    u64::from_le_bytes(a)
}

fn status_byte(s: SlotStatus) -> u8 {
    match s {
        SlotStatus::Empty => 0,
        SlotStatus::Writing => 1,
        SlotStatus::Written => 2,
        SlotStatus::Good => 3,
        SlotStatus::Bad => 4,
    }
}

fn status_of(b: u8) -> Option<SlotStatus> {
    [
        SlotStatus::Empty,
        SlotStatus::Writing,
        SlotStatus::Written,
        SlotStatus::Good,
        SlotStatus::Bad,
    ]
    .get(usize::from(b))
    .copied()
}

fn slot_of(b: u8) -> Option<Slot> {
    match b {
        0 => Some(Slot::A),
        1 => Some(Slot::B),
        _ => None,
    }
}

fn phase_of(b: u8) -> Option<Phase> {
    [Phase::Idle, Phase::Installing, Phase::Staged, Phase::Trial]
        .get(usize::from(b))
        .copied()
}

fn phase_byte(p: Phase) -> u8 {
    match p {
        Phase::Idle => 0,
        Phase::Installing => 1,
        Phase::Staged => 2,
        Phase::Trial => 3,
    }
}

impl BootState {
    /// The record's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut r = alloc::vec![0u8; RECORD_LEN];
        r[0..4].copy_from_slice(&MAGIC);
        r[4..6].copy_from_slice(&VERSION.to_le_bytes());
        r[8..16].copy_from_slice(&self.generation.to_le_bytes());
        r[16] = self.active.index() as u8;
        r[17] = phase_byte(self.phase);
        r[18] = self.target.index() as u8;
        r[19] = self.boot_count;
        r[20] = self.max_boots;
        for (i, s) in self.slots.iter().enumerate() {
            let o = 24 + i * 16;
            r[o] = status_byte(s.status);
            put_version(&mut r[o + 2..o + 8], s.version);
            r[o + 8..o + 16].copy_from_slice(&s.sequence.to_le_bytes());
        }
        put_version(&mut r[56..62], self.trust.installed);
        r[64..72].copy_from_slice(&self.trust.high_water.to_le_bytes());
        let sum = Sha256::digest(&r[..BODY]);
        r[BODY..].copy_from_slice(&sum);
        r
    }

    /// Reads a record: the one way in. Checks the size, magic, version, checksum, that every unused
    /// byte is zero, every field's range, and that the fields fit together.
    pub fn parse(bytes: &[u8]) -> Result<Self, StateError> {
        if bytes.len() != RECORD_LEN || bytes[0..4] != MAGIC {
            return Err(StateError::Malformed);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != VERSION {
            return Err(StateError::UnsupportedVersion(version));
        }
        if Sha256::digest(&bytes[..BODY]).as_slice() != &bytes[BODY..] {
            return Err(StateError::BadChecksum);
        }
        let zero = |r: core::ops::Range<usize>| bytes[r].iter().all(|b| *b == 0);
        if !(zero(6..8) && zero(21..24) && zero(62..64) && zero(25..26) && zero(41..42)) {
            return Err(StateError::BadField);
        }
        let slot_record = |o: usize| -> Result<SlotRecord, StateError> {
            let status = status_of(bytes[o]).ok_or(StateError::BadField)?;
            Ok(SlotRecord {
                status,
                version: get_version(&bytes[o + 2..o + 8]),
                sequence: get_u64(&bytes[o + 8..o + 16]),
            })
        };
        let state = Self {
            generation: get_u64(&bytes[8..16]),
            active: slot_of(bytes[16]).ok_or(StateError::BadField)?,
            phase: phase_of(bytes[17]).ok_or(StateError::BadField)?,
            target: slot_of(bytes[18]).ok_or(StateError::BadField)?,
            boot_count: bytes[19],
            max_boots: bytes[20],
            slots: [slot_record(24)?, slot_record(40)?],
            trust: Trust {
                installed: get_version(&bytes[56..62]),
                high_water: get_u64(&bytes[64..72]),
            },
        };
        if state.is_consistent() {
            Ok(state)
        } else {
            Err(StateError::BadField)
        }
    }
}

/// Reads both copies and returns the valid one with the higher generation, or `None` if neither is
/// valid (a blank or destroyed state area).
pub fn load(store: &mut dyn StateStore) -> Result<Option<BootState>, StoreError> {
    let mut best: Option<BootState> = None;
    for copy in 0..2 {
        let bytes = store.read(copy)?;
        if let Ok(state) = BootState::parse(&bytes)
            && state.generation % 2 == copy as u64
            && best.is_none_or(|b| state.generation > b.generation)
        {
            best = Some(state);
        }
    }
    Ok(best)
}

/// Saves `state` to its copy (`generation % 2`).
pub fn save(store: &mut dyn StateStore, state: &BootState) -> Result<(), StoreError> {
    store.write((state.generation % 2) as usize, &state.to_bytes())
}
