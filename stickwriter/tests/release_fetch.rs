// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The latest stable release, end to end against a fake server: index, stick package, image.

mod release_common;

use rb_update::version::OsVersion;
use release_common::*;
use stickwriter::image::ImageFile;
use stickwriter::release::download::part_path;
use stickwriter::release::package::{open_local, verify_image};
use stickwriter::release::{Downloaded, ReleaseError, fetch_latest};

const LEN: usize = 250_000;

fn url(path: &str) -> String {
    format!("{BASE}{path}")
}

/// A server whose index offers 0.5.1 (sequence 21) on stable, with its stick package and image; the package names
/// `pkg_version` and `pkg_sequence`.
fn server(img: &[u8], pkg_version: OsVersion, pkg_sequence: u64) -> FakeFetch {
    let stable: &[Entry] = &[(v(0, 5, 1), 21, false), (v(0, 5, 0), 20, false)];
    let idx = index(&[("stable", stable)]);
    let pkg = stick_package(pkg_version, pkg_sequence, img);
    FakeFetch::with(&[
        (&url("index.rbidx"), &idx),
        (&url("0.5.1/stick.rbpkg"), &pkg),
        (&url("0.5.1/rusty-bucket.img"), img),
    ])
}

fn latest(fetch: &mut FakeFetch, dir: &TempDir) -> Result<Downloaded, ReleaseError> {
    fetch_latest(fetch, BASE, dir.path(), &pinned(), &mut quiet, &go_on)
}

#[test]
fn the_latest_stable_release_lands_in_its_own_folder() {
    let dir = TempDir::new("fetch-latest");
    let img = image(1, LEN);
    let mut fetch = server(&img, v(0, 5, 1), 21);
    let got = latest(&mut fetch, &dir).expect("downloads");
    assert_eq!(got.version, v(0, 5, 1));
    assert_eq!(got.image, dir.path().join("0.5.1").join("rusty-bucket.img"));
    assert_eq!(std::fs::read(&got.image).expect("image"), img);

    // The package is beside it, so the downloaded image opens like any local one.
    let package = open_local(&got.image, &pinned()).expect("package beside");
    assert_eq!(package, got.package);
    let mut file = ImageFile::open(&got.image).expect("file");
    assert_eq!(
        verify_image(&package, &mut file, &mut quiet, &go_on),
        Ok(())
    );
}

#[test]
fn a_base_without_a_slash_works() {
    let dir = TempDir::new("fetch-slash");
    let img = image(1, LEN);
    let mut fetch = server(&img, v(0, 5, 1), 21);
    let base = BASE.trim_end_matches('/');
    fetch_latest(&mut fetch, base, dir.path(), &pinned(), &mut quiet, &go_on).expect("downloads");
}

#[test]
fn a_package_from_another_release_is_refused() {
    let img = image(2, LEN);
    for (version, sequence) in [(v(0, 5, 0), 21), (v(0, 5, 1), 20)] {
        let dir = TempDir::new("fetch-other");
        let mut fetch = server(&img, version, sequence);
        let err = latest(&mut fetch, &dir).expect_err("refused");
        assert_eq!(err, ReleaseError::NotThisRelease);
        assert!(
            fetch.asked(&url("0.5.1/rusty-bucket.img")).is_empty(),
            "no image fetched"
        );
    }
}

#[test]
fn a_complete_image_is_not_fetched_again() {
    let dir = TempDir::new("fetch-again");
    let img = image(3, LEN);
    let mut fetch = server(&img, v(0, 5, 1), 21);
    latest(&mut fetch, &dir).expect("first");
    latest(&mut fetch, &dir).expect("second");
    assert_eq!(
        fetch.asked(&url("0.5.1/rusty-bucket.img")),
        vec![0],
        "one image request in all"
    );
    assert_eq!(
        fetch.asked(&url("index.rbidx")).len(),
        2,
        "the index is always asked again"
    );
}

#[test]
fn a_damaged_complete_image_is_fetched_again() {
    let dir = TempDir::new("fetch-damaged");
    let img = image(4, LEN);
    let mut fetch = server(&img, v(0, 5, 1), 21);
    let got = latest(&mut fetch, &dir).expect("first");
    let mut bad = img.clone();
    bad[7] ^= 1;
    std::fs::write(&got.image, &bad).expect("damage");
    latest(&mut fetch, &dir).expect("second");
    assert_eq!(fetch.asked(&url("0.5.1/rusty-bucket.img")), vec![0, 0]);
    assert_eq!(std::fs::read(&got.image).expect("image"), img);
}

#[test]
fn a_cut_image_download_resumes_on_the_next_try() {
    let dir = TempDir::new("fetch-resume");
    let img = image(5, LEN);
    let image_url = url("0.5.1/rusty-bucket.img");
    let mut fetch = server(&img, v(0, 5, 1), 21);
    fetch.chunk = 25_000;
    fetch.cut_after = Some(100_000);
    fetch.cut_url = Some(image_url.clone());
    let err = latest(&mut fetch, &dir).expect_err("cut");
    assert!(matches!(err, ReleaseError::Download(_)), "{err:?}");
    let image = dir.path().join("0.5.1").join("rusty-bucket.img");
    assert!(part_path(&image).exists());
    assert!(
        !dir.path().join("0.5.1").join("stick.rbpkg").exists(),
        "no package without its image"
    );

    let got = latest(&mut fetch, &dir).expect("resumes");
    assert_eq!(fetch.asked(&image_url), vec![0, 100_000]);
    assert_eq!(std::fs::read(&got.image).expect("image"), img);
}

#[test]
fn a_tampered_index_or_missing_file_stops_it() {
    let dir = TempDir::new("fetch-bad");
    let img = image(6, LEN);
    let mut fetch = server(&img, v(0, 5, 1), 21);
    let stable: &[Entry] = &[(v(0, 5, 1), 21, false)];
    fetch.files.insert(
        url("index.rbidx"),
        index_with(&OTHER_SEED, &[("stable", stable)]),
    );
    assert!(matches!(
        latest(&mut fetch, &dir),
        Err(ReleaseError::Package(_))
    ));

    let mut fetch = server(&img, v(0, 5, 1), 21);
    fetch.files.remove(&url("0.5.1/stick.rbpkg"));
    let err = latest(&mut fetch, &dir).expect_err("no package");
    assert!(err.to_string().contains("doesn't have the file"), "{err}");
}
