// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stick package and its image: the signature, the one-component rule, the streamed hash check and a local image's
//! package beside it.

mod release_common;

use rb_update::manifest::Manifest;
use rb_update::package::{Package, PinnedKey, PinnedKeys};
use release_common::*;
use stickwriter::image::ImageFile;
use stickwriter::release::ReleaseError;
use stickwriter::release::package::{
    IMAGE_COMPONENT, STICK_PACKAGE, StickPackage, open_local, package_beside, verify_image,
};
use stickwriter::{Progress, Stage};

const LEN: usize = 300_000;

fn opened(img: &[u8]) -> StickPackage {
    StickPackage::open(&stick_package(v(0, 5, 1), 20, img), &pinned()).expect("opens")
}

fn check(package: &StickPackage, img: &[u8]) -> Result<(), ReleaseError> {
    verify_image(package, &mut &img[..], &mut quiet, &go_on)
}

#[test]
fn a_good_image_verifies_with_progress() {
    let img = image(1, LEN);
    let package = opened(&img);
    assert_eq!(package.key, KEY);
    assert_eq!(package.image_size(), LEN as u64);
    let mut seen: Vec<Progress> = Vec::new();
    verify_image(&package, &mut &img[..], &mut |p| seen.push(p), &go_on).expect("verifies");
    assert!(
        seen.iter()
            .all(|p| p.stage == Stage::Checking && p.total == LEN as u64)
    );
    assert_eq!(seen.first().map(|p| p.done), Some(0));
    assert_eq!(seen.last().map(|p| p.done), Some(LEN as u64));
}

#[test]
fn a_tampered_image_is_refused() {
    let img = image(1, LEN);
    let package = opened(&img);
    let mut flipped = img.clone();
    flipped[LEN / 2] ^= 0x01;
    let mut appended = img.clone();
    appended.push(0);
    let truncated = &img[..LEN - 1];
    for bad in [&flipped[..], &appended[..], truncated] {
        assert_eq!(check(&package, bad), Err(ReleaseError::HashMismatch));
    }
    let words = ReleaseError::HashMismatch.to_string();
    assert!(words.contains("doesn't match its signed hash"), "{words}");
}

#[test]
fn an_image_bigger_than_a_piece_is_streamed_whole() {
    // 4 MiB pieces: an image of a little over one piece, damaged in its last byte.
    let img = image(2, (4 << 20) + 1000);
    let package = opened(&img);
    assert_eq!(check(&package, &img), Ok(()));
    let mut bad = img.clone();
    *bad.last_mut().expect("bytes") ^= 0x80;
    assert_eq!(check(&package, &bad), Err(ReleaseError::HashMismatch));
}

#[test]
fn cancel_stops_the_check() {
    let img = image(1, LEN);
    let package = opened(&img);
    let r = verify_image(&package, &mut &img[..], &mut quiet, &|| true);
    assert_eq!(r, Err(ReleaseError::Cancelled));
}

#[test]
fn a_package_signed_with_another_key_is_refused() {
    let img = image(1, LEN);
    let bytes = stick_package_with(&OTHER_SEED, v(0, 5, 1), 20, &img);
    let err = StickPackage::open(&bytes, &pinned()).expect_err("refused");
    let words = err.to_string();
    assert!(words.contains("signature doesn't match"), "{words}");
}

#[test]
fn a_package_under_an_unpinned_name_is_refused() {
    let img = image(1, LEN);
    let other = PinnedKeys::new(
        vec![PinnedKey {
            name: "someone-else".into(),
            public: Package::public_key(&SEED),
        }],
        TARGET,
    )
    .expect("keys");
    let err =
        StickPackage::open(&stick_package(v(0, 5, 1), 20, &img), &other).expect_err("refused");
    assert!(err.to_string().contains("\"rb-test\""), "{err}");
}

#[test]
fn a_manifest_changed_after_signing_is_refused() {
    let img = image(1, LEN);
    let mut bytes = stick_package(v(0, 5, 1), 20, &img);
    // The manifest's sequence line, changed from 20 to 21 after it was signed.
    let at = bytes
        .windows(11)
        .position(|w| w == b"sequence 20")
        .expect("sequence line");
    bytes[at + 10] = b'1';
    let err = StickPackage::open(&bytes, &pinned()).expect_err("refused");
    assert!(err.to_string().contains("signature doesn't match"), "{err}");
}

#[test]
fn only_a_one_image_package_is_a_stick_package() {
    let img = image(1, LEN);
    let mut two = stick_manifest(v(0, 5, 1), 20, &img);
    two.components.push(component("kernel", b"more"));
    let renamed = Manifest {
        components: vec![component("kernel", &img)],
        ..stick_manifest(v(0, 5, 1), 20, &img)
    };
    for m in [two, renamed] {
        let bytes = Package::sign(&m.to_bytes(), KEY, &SEED);
        assert_eq!(
            StickPackage::open(&bytes, &pinned()),
            Err(ReleaseError::NotStickPackage)
        );
    }
}

#[test]
fn open_local_reads_the_package_beside_the_image() {
    let dir = TempDir::new("open-local");
    let img = image(3, LEN);
    let path = dir.path().join("my-download.img");
    std::fs::write(&path, &img).expect("image");
    assert_eq!(package_beside(&path), dir.path().join(STICK_PACKAGE));

    let missing = open_local(&path, &pinned()).expect_err("no package yet");
    assert_eq!(
        missing,
        ReleaseError::MissingPackage {
            expected: dir.path().join(STICK_PACKAGE)
        }
    );
    assert!(
        missing
            .to_string()
            .contains("can't be checked without its signature file"),
        "{missing}"
    );

    std::fs::write(
        dir.path().join(STICK_PACKAGE),
        stick_package(v(0, 5, 1), 20, &img),
    )
    .expect("package");
    let package = open_local(&path, &pinned()).expect("opens");
    assert_eq!(
        package.image().map(|c| c.name.as_str()),
        Some(IMAGE_COMPONENT)
    );
    let mut file = ImageFile::open(&path).expect("file");
    assert_eq!(
        verify_image(&package, &mut file, &mut quiet, &go_on),
        Ok(())
    );
}

#[test]
fn open_local_refuses_a_missing_image_and_a_foreign_package() {
    let dir = TempDir::new("open-local-bad");
    let path = dir.path().join("rusty-bucket.img");
    assert_eq!(
        open_local(&path, &pinned()),
        Err(ReleaseError::MissingImage)
    );
    let img = image(3, LEN);
    std::fs::write(&path, &img).expect("image");
    let foreign = stick_package_with(&OTHER_SEED, v(0, 5, 1), 20, &img);
    std::fs::write(dir.path().join(STICK_PACKAGE), foreign).expect("package");
    assert!(matches!(
        open_local(&path, &pinned()),
        Err(ReleaseError::Package(_))
    ));
}

#[test]
fn every_error_reads_as_words() {
    let errors = [
        ReleaseError::NoReleaseKey,
        ReleaseError::NoStableRelease,
        ReleaseError::NotThisRelease,
        ReleaseError::NotStickPackage,
        ReleaseError::TooLong,
        ReleaseError::Incomplete { have: 1, need: 2 },
    ];
    for e in errors {
        let words = e.to_string();
        assert!(words.len() > 20 && words.contains(' '), "{words}");
    }
}
