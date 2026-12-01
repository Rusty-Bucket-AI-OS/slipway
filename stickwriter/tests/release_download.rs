// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The download with resume, against a fake server: cuts, servers that ignore ranges, wrong hashes, long bodies, cancels.

mod release_common;

use std::cell::Cell;
use std::path::Path;

use release_common::*;
use stickwriter::release::ReleaseError;
use stickwriter::release::download::{FetchError, download_resumable, fetch_small, part_path};
use stickwriter::{Progress, Stage};

const URL: &str = "https://updates.example/rusty-bucket/0.5.0/rusty-bucket.img";
const LEN: usize = 200_000;

fn get(fetch: &mut FakeFetch, dest: &Path, img: &[u8]) -> Result<(), ReleaseError> {
    download_resumable(
        fetch,
        URL,
        dest,
        img.len() as u64,
        &sha(img),
        &mut quiet,
        &go_on,
    )
}

#[test]
fn a_download_lands_whole_and_checked() {
    let dir = TempDir::new("dl-whole");
    let img = image(1, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    let mut seen: Vec<Progress> = Vec::new();
    download_resumable(
        &mut fetch,
        URL,
        &dest,
        LEN as u64,
        &sha(&img),
        &mut |p| seen.push(p),
        &go_on,
    )
    .expect("downloads");
    assert_eq!(std::fs::read(&dest).expect("image"), img);
    assert!(!part_path(&dest).exists(), "the part was renamed");
    assert_eq!(fetch.asked(URL), vec![0]);
    assert!(seen.iter().all(|p| p.stage == Stage::Downloading));
    assert_eq!(seen.last().map(|p| p.done), Some(LEN as u64));
}

#[test]
fn a_cut_download_resumes_where_it_stopped() {
    let dir = TempDir::new("dl-resume");
    let img = image(2, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    fetch.chunk = 10_000;
    fetch.cut_after = Some(70_000);
    let err = get(&mut fetch, &dest, &img).expect_err("cut");
    assert!(
        matches!(err, ReleaseError::Download(FetchError::Network(_))),
        "{err:?}"
    );
    assert_eq!(
        std::fs::metadata(part_path(&dest))
            .expect("part kept")
            .len(),
        70_000
    );

    let mut seen: Vec<Progress> = Vec::new();
    download_resumable(
        &mut fetch,
        URL,
        &dest,
        LEN as u64,
        &sha(&img),
        &mut |p| seen.push(p),
        &go_on,
    )
    .expect("resumes");
    assert_eq!(
        fetch.asked(URL),
        vec![0, 70_000],
        "the second request starts at the part's end"
    );
    assert_eq!(
        seen.first().map(|p| p.done),
        Some(70_000),
        "progress counts from the resumed offset"
    );
    assert_eq!(std::fs::read(&dest).expect("image"), img);
    assert!(!part_path(&dest).exists());
}

#[test]
fn a_server_ignoring_ranges_restarts_cleanly() {
    let dir = TempDir::new("dl-norange");
    let img = image(3, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    fetch.cut_after = Some(50_000);
    get(&mut fetch, &dest, &img).expect_err("cut");
    fetch.ignore_ranges = true;
    get(&mut fetch, &dest, &img).expect("restarts and lands");
    assert_eq!(
        fetch.asked(URL),
        vec![0, 50_000],
        "the whole body is taken at once, with no wasted request"
    );
    assert_eq!(std::fs::read(&dest).expect("image"), img);
}

#[test]
fn a_bad_final_hash_deletes_the_part() {
    let dir = TempDir::new("dl-badhash");
    let img = image(4, LEN);
    let mut served = img.clone();
    served[LEN - 1] ^= 1;
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &served)]);
    assert_eq!(
        get(&mut fetch, &dest, &img),
        Err(ReleaseError::HashMismatch)
    );
    assert!(!part_path(&dest).exists(), "the damaged part is gone");
    assert!(!dest.exists());
}

#[test]
fn a_damaged_part_from_before_is_caught_on_resume() {
    let dir = TempDir::new("dl-badpart");
    let img = image(5, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut part = img[..60_000].to_vec();
    part[100] ^= 0xff;
    std::fs::write(part_path(&dest), &part).expect("part");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    assert_eq!(
        get(&mut fetch, &dest, &img),
        Err(ReleaseError::HashMismatch)
    );
    assert_eq!(fetch.asked(URL), vec![60_000]);
    assert!(!part_path(&dest).exists());
    get(&mut fetch, &dest, &img).expect("the next try starts over and lands");
    assert_eq!(std::fs::read(&dest).expect("image"), img);
}

#[test]
fn a_body_longer_than_the_size_is_refused() {
    let dir = TempDir::new("dl-long");
    let img = image(6, LEN);
    let mut served = img.clone();
    served.extend_from_slice(&[0; 5000]);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &served)]);
    assert_eq!(get(&mut fetch, &dest, &img), Err(ReleaseError::TooLong));
    assert!(!dest.exists());
    assert!(!part_path(&dest).exists());

    // On a resume, a ranged answer longer than what is left is refused too.
    std::fs::write(part_path(&dest), &img[..1000]).expect("part");
    assert_eq!(get(&mut fetch, &dest, &img), Err(ReleaseError::TooLong));
    assert!(!dest.exists());
}

#[test]
fn a_short_body_keeps_the_part() {
    let dir = TempDir::new("dl-short");
    let img = image(7, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img[..LEN - 10])]);
    let err = get(&mut fetch, &dest, &img).expect_err("short");
    assert_eq!(
        err,
        ReleaseError::Incomplete {
            have: LEN as u64 - 10,
            need: LEN as u64
        }
    );
    assert!(part_path(&dest).exists());
}

#[test]
fn cancel_keeps_the_part_for_later() {
    let dir = TempDir::new("dl-cancel");
    let img = image(8, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    fetch.chunk = 10_000;
    let calls = Cell::new(0);
    let cancel_on_fourth = || {
        calls.set(calls.get() + 1);
        calls.get() > 3
    };
    let r = download_resumable(
        &mut fetch,
        URL,
        &dest,
        LEN as u64,
        &sha(&img),
        &mut quiet,
        &cancel_on_fourth,
    );
    assert_eq!(r, Err(ReleaseError::Cancelled));
    assert_eq!(
        std::fs::metadata(part_path(&dest)).expect("kept").len(),
        30_000
    );
    get(&mut fetch, &dest, &img).expect("resumes");
    assert_eq!(fetch.asked(URL), vec![0, 30_000]);
}

#[test]
fn a_server_error_is_said_in_words() {
    let dir = TempDir::new("dl-status");
    let img = image(9, LEN);
    let dest = dir.path().join("rusty-bucket.img");
    let mut fetch = FakeFetch::with(&[(URL, &img)]);
    fetch.status = Some(503);
    let err = get(&mut fetch, &dest, &img).expect_err("refused");
    assert_eq!(err, ReleaseError::Download(FetchError::Status(503)));
    assert!(err.to_string().contains("HTTP 503"), "{err}");
}

#[test]
fn a_small_file_is_bounded() {
    let mut fetch = FakeFetch::with(&[("a", &[1; 100][..])]);
    assert_eq!(fetch_small(&mut fetch, "a", 100), Ok(vec![1; 100]));
    assert_eq!(
        fetch_small(&mut fetch, "a", 99),
        Err(ReleaseError::TooLarge { max: 99 })
    );
    assert_eq!(
        fetch_small(&mut fetch, "missing", 99),
        Err(ReleaseError::Download(FetchError::Status(403)))
    );
}
