// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which release a new stick gets: the newest active `stable` release of a signed index.

mod release_common;

use release_common::*;
use stickwriter::release::ReleaseError;
use stickwriter::release::channel::{ReleaseRef, latest_stable};

fn pick(channels: &[(&str, &[Entry])]) -> Result<ReleaseRef, ReleaseError> {
    latest_stable(&index(channels), &pinned())
}

#[test]
fn the_newest_active_stable_release_is_chosen() {
    let stable: &[Entry] = &[(v(0, 5, 1), 21, false), (v(0, 5, 0), 20, false)];
    let beta: &[Entry] = &[(v(0, 6, 0), 30, false)];
    let got = pick(&[("stable", stable), ("beta", beta)]).expect("a release");
    assert_eq!(
        got,
        ReleaseRef {
            version: v(0, 5, 1),
            sequence: 21
        }
    );
}

#[test]
fn a_paused_release_is_skipped() {
    let stable: &[Entry] = &[(v(0, 5, 1), 21, true), (v(0, 5, 0), 20, false)];
    let got = pick(&[("stable", stable)]).expect("a release");
    assert_eq!(got.version, v(0, 5, 0));
    assert_eq!(got.sequence, 20);
}

#[test]
fn a_release_paused_on_another_channel_is_skipped() {
    // The update client offers a release paused on any channel to nobody; neither does the stick writer.
    let stable: &[Entry] = &[(v(0, 5, 1), 21, false), (v(0, 5, 0), 20, false)];
    let beta: &[Entry] = &[(v(0, 5, 1), 21, true)];
    let got = pick(&[("stable", stable), ("beta", beta)]).expect("a release");
    assert_eq!(got.sequence, 20);
}

#[test]
fn beta_only_releases_are_ignored() {
    let beta: &[Entry] = &[(v(0, 6, 0), 30, false)];
    assert_eq!(pick(&[("beta", beta)]), Err(ReleaseError::NoStableRelease));
    let stable: &[Entry] = &[(v(0, 5, 0), 20, false)];
    let got = pick(&[("stable", stable), ("beta", beta)]).expect("a release");
    assert_eq!(got.sequence, 20, "the newer beta release isn't offered");
}

#[test]
fn no_active_stable_release_is_said_so() {
    let stable: &[Entry] = &[(v(0, 5, 1), 21, true), (v(0, 5, 0), 20, true)];
    let err = pick(&[("stable", stable)]).expect_err("nothing active");
    assert_eq!(err, ReleaseError::NoStableRelease);
    assert!(err.to_string().contains("no stable release"), "{err}");
}

#[test]
fn an_index_signed_by_another_key_is_refused() {
    let stable: &[Entry] = &[(v(0, 5, 0), 20, false)];
    let bytes = index_with(&OTHER_SEED, &[("stable", stable)]);
    let err = latest_stable(&bytes, &pinned()).expect_err("refused");
    assert!(matches!(err, ReleaseError::Package(_)));
    assert!(err.to_string().contains("signature doesn't match"), "{err}");
}

#[test]
fn an_index_changed_after_signing_is_refused() {
    let stable: &[Entry] = &[(v(0, 5, 1), 21, true), (v(0, 5, 0), 20, false)];
    let mut bytes = index(&[("stable", stable)]);
    // Un-pause the release after the index was signed.
    let at = bytes
        .windows(6)
        .position(|w| w == b"paused")
        .expect("paused");
    bytes[at..at + 6].copy_from_slice(b"active");
    let err = latest_stable(&bytes, &pinned()).expect_err("refused");
    assert!(err.to_string().contains("signature doesn't match"), "{err}");
}
