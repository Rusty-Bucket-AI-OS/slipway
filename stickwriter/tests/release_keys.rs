// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shipped release key: read from `assets/keys/release-publisher.pub` and pinned under the release key's name.

mod release_common;

use rb_update::package::Package;
use release_common::*;
use stickwriter::release::ReleaseError;
use stickwriter::release::keys::{RELEASE_KEY_NAME, release_keys};
use stickwriter::release::package::StickPackage;

#[test]
fn the_shipped_file_yields_the_release_key() {
    assert!(release_keys().is_ok(), "the tree has a release key line");
}

#[test]
fn only_the_release_key_is_trusted() {
    let keys = release_keys().expect("a key");
    let img = image(1, 1000);
    let manifest = stick_manifest(v(0, 5, 0), 20, &img).to_bytes();

    // The test key's name isn't pinned in a real stick writer.
    let test_signed = Package::sign(&manifest, KEY, &SEED);
    let err = StickPackage::open(&test_signed, &keys).expect_err("refused");
    assert!(
        err.to_string().contains("isn't Rusty Bucket's release key"),
        "{err}"
    );

    // The release key's name with any other key's signature.
    let forged = Package::sign(&manifest, RELEASE_KEY_NAME, &SEED);
    let err = StickPackage::open(&forged, &keys).expect_err("refused");
    assert!(matches!(err, ReleaseError::Package(_)));
    assert!(err.to_string().contains("signature doesn't match"), "{err}");
}
