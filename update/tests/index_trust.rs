// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The remembered index ([`IndexTrust`]): an older index is refused, the held sequence is taken again only for the same index
//! by hash, a higher one replaces the pin (RB Strategist, 2026-11-24); the saved file, version 2, and its migration from version 1.

mod common;

use common::{KEY, SEED, pinned, sample_index};
use rb_update::error::UpdateError;
use rb_update::index::{
    Index, IndexRefused, IndexTrust, SignedIndex, TRUST_VERSION, index_sha256, short_sha256,
};

/// `index` signed and opened, as a machine receives it.
fn received(index: &Index) -> SignedIndex {
    let bytes = SignedIndex::sign(&index.to_bytes(), KEY, &SEED);
    let opened = SignedIndex::open(&bytes, &pinned()).expect("opens");
    assert_eq!(
        opened.sha256,
        index_sha256(&bytes),
        "the hash of the bytes as received"
    );
    opened
}

/// `sample_index` at `sequence`, made different from the sample by its `stable` channel's percentage.
fn at(sequence: u64, percent: u8) -> SignedIndex {
    let mut i = sample_index();
    i.sequence = sequence;
    i.channels[0].releases[0].percent = percent;
    received(&i)
}

#[test]
fn the_same_index_twice_is_taken() {
    let first = at(42, 100);
    let trust = IndexTrust::default().accepted(&first);
    assert_eq!(
        trust,
        IndexTrust {
            high_water: 42,
            pin: Some(first.sha256)
        }
    );
    // The next check reads the same index again (2026-11-23: it was refused from the second check on).
    let again = at(42, 100);
    assert_eq!(again.sha256, first.sha256, "the same bytes");
    assert_eq!(trust.check(&again), Ok(()));
    assert_eq!(trust.accepted(&again), trust);
}

#[test]
fn forced_failure_a_different_index_at_the_held_sequence_is_refused() {
    let first = at(42, 100);
    let trust = IndexTrust::default().accepted(&first);
    let other = at(42, 50);
    assert_ne!(other.sha256, first.sha256);
    assert_eq!(
        trust.check(&other),
        Err(IndexRefused::Different {
            sequence: 42,
            held: first.sha256,
            offered: other.sha256,
        })
    );
    assert_eq!(short_sha256(&[0xab; 32]), "abababababab");
}

#[test]
fn a_higher_index_replaces_the_pin_and_a_lower_one_is_refused() {
    let trust = IndexTrust::default().accepted(&at(42, 100));
    let next = at(43, 50);
    assert_eq!(trust.check(&next), Ok(()));
    let trust = trust.accepted(&next);
    assert_eq!(
        trust,
        IndexTrust {
            high_water: 43,
            pin: Some(next.sha256)
        }
    );
    let older = at(42, 100);
    assert_eq!(
        trust.check(&older),
        Err(IndexRefused::Older {
            held: 43,
            offered: 42
        })
    );
    assert_eq!(trust.accepted(&older), trust, "never lowered");
}

#[test]
fn the_remembered_index_is_a_versioned_file() {
    assert_eq!(TRUST_VERSION, 2);
    let t = IndexTrust {
        high_water: 42,
        pin: Some([0xab; 32]),
    };
    let want = format!(
        "rb-update-index-trust 2\nindex-sequence 42\nindex-sha256 {}\n",
        "ab".repeat(32)
    );
    assert_eq!(t.to_bytes(), want.as_bytes());
    assert_eq!(IndexTrust::parse(&t.to_bytes()), Ok(t));
    let none = IndexTrust {
        high_water: 3,
        pin: None,
    };
    assert_eq!(
        none.to_bytes(),
        b"rb-update-index-trust 2\nindex-sequence 3\nindex-sha256 none\n"
    );
    assert_eq!(IndexTrust::parse(&none.to_bytes()), Ok(none));
    assert!(!IndexTrust::is_previous_form(&t.to_bytes()));
    assert_eq!(
        IndexTrust::parse(b"rb-update-index-trust 3\nindex-sequence 42\n"),
        Err(UpdateError::UnsupportedVersion(3))
    );
    for bad in [
        "",
        "index-sequence 42\n",
        "rb-update-index-trust 1\nindex-sequence -1\n",
        "rb-update-index-trust 1\nindex-sequence 42",
        "rb-update-index-trust 1\nindex-sequence 042\n",
        "rb-update-index-trust 1\nindex-sequence 4 2\n",
        "rb-update-index-trust 2\nindex-sequence 42\n",
        "rb-update-index-trust 2\nindex-sequence 42\nindex-sha256 abc\n",
        "rb-update-index-trust 2\nindex-sequence 42\nindex-sha256 none",
        "rb-update-index-trust 2\nindex-sequence 42\nindex-sha256 none\nextra\n",
    ] {
        assert!(IndexTrust::parse(bad.as_bytes()).is_err(), "{bad:?}");
    }
}

/// ADR-0082: a version 1 record holds a sequence and no hash. It reads with no pin; the first index seen at that sequence is
/// taken and pinned then, and from then on another index at that sequence is refused. Version 1 is still written for the
/// previous release (a start that may be rolled back), with the sequence only.
#[test]
fn a_version_1_record_is_migrated_and_the_first_index_at_its_sequence_is_pinned() {
    let v1 = b"rb-update-index-trust 1\nindex-sequence 42\n";
    assert!(IndexTrust::is_previous_form(v1));
    let old = IndexTrust::parse(v1).expect("a version 1 record reads");
    assert_eq!(
        old,
        IndexTrust {
            high_water: 42,
            pin: None
        }
    );
    let seen = at(42, 50);
    assert_eq!(
        old.check(&seen),
        Ok(()),
        "the first index seen at 42 is taken"
    );
    let pinned = old.accepted(&seen);
    assert_eq!(pinned.pin, Some(seen.sha256));
    assert!(matches!(
        pinned.check(&at(42, 100)),
        Err(IndexRefused::Different { .. })
    ));
    assert_eq!(
        pinned.to_previous_bytes(),
        v1,
        "what the previous release reads"
    );
    assert_eq!(
        IndexTrust::parse(&pinned.to_bytes()).expect("version 2 reads"),
        pinned
    );
}
