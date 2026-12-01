// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A power cut at every write** leaves a stick that boots or is plainly blank (to firmware: no MBR signature), never a
//! half-table: every valid table describes one image entirely. Cut at each write call and torn inside a few, with each fate
//! of the unflushed writes (all kept in order, none, a seeded random subset), on a blank stick and on an older stick.

mod disk_common;

use disk_common::{Img, Left, SS, judge, new_image, old_image, stick_with, write};
use stickwriter::DiskError;
use stickwriter::fake::{FakeDisk, Fate, Op};
use stickwriter::write::WriteError;

const SEED: u64 = 0xC0FF_EE00_2026_1108;

fn fates(case: u64) -> [Fate; 3] {
    [
        Fate::Prefix,
        Fate::None,
        Fate::Random(SEED.wrapping_add(case)),
    ]
}

/// Counts the write calls of a whole run, and the sectors written before each.
fn write_calls(start: &FakeDisk, img: &Img) -> Vec<(u64, u64)> {
    let mut disk = start.clone();
    write(&mut disk, img).expect("an uncut write succeeds");
    let mut sectors = 0;
    let mut calls = Vec::new();
    for op in disk.ops() {
        if let Op::Write { sectors: n, .. } = op {
            calls.push((sectors, *n));
            sectors += n;
        }
    }
    calls
}

fn cut_and_judge(
    start: &FakeDisk,
    img: &Img,
    cut: impl Fn(&mut FakeDisk),
    allowed: &[&Img],
) -> Left {
    let mut disk = start.clone();
    cut(&mut disk);
    let result = write(&mut disk, img);
    assert_eq!(result, Err(WriteError::Disk(DiskError::PowerLoss)));
    assert!(disk.lost_power());
    match judge(disk.durable_bytes(), allowed) {
        Ok(left) => left,
        Err(why) => panic!("{why}"),
    }
}

fn run_every_cut(start: &FakeDisk, img: &Img, allowed: &[&Img]) -> [usize; 3] {
    println!("seed {SEED:#x}");
    let calls = write_calls(start, img);
    assert!((20..200).contains(&calls.len()), "{} writes", calls.len());
    let mut seen = [0usize; 3];
    for (i, (before, n)) in calls.iter().enumerate() {
        for fate in fates(i as u64) {
            let left = cut_and_judge(start, img, |d| d.cut_after_writes(i as u64, fate), allowed);
            seen[left as usize] += 1;
            if *n > 2 {
                // Torn: the power goes halfway through this write.
                let torn = before + n / 2;
                let left = cut_and_judge(start, img, |d| d.cut_after_sectors(torn, fate), allowed);
                seen[left as usize] += 1;
            }
        }
    }
    println!(
        "blank {}, no MBR yet {}, boots {}",
        seen[0], seen[1], seen[2]
    );
    seen
}

#[test]
fn a_cut_on_a_blank_stick_leaves_it_blank_or_booting() {
    let img = new_image();
    let start = FakeDisk::new(SS as u32, 2 * img.sectors() + 333);
    let seen = run_every_cut(&start, &img, &[&img]);
    assert!(seen[Left::Blank as usize] > 0 && seen[Left::Boots as usize] > 0);
}

#[test]
fn a_cut_on_an_older_stick_leaves_the_old_one_the_new_one_or_blank() {
    let img = new_image();
    let old = old_image();
    let start = stick_with(&old, 2 * img.sectors() + 333);
    let seen = run_every_cut(&start, &img, &[&old, &img]);
    assert!(seen[Left::Blank as usize] > 0 && seen[Left::Boots as usize] > 0);
}

#[test]
fn a_cut_on_a_stick_the_images_size_leaves_it_blank_or_booting() {
    let img = new_image();
    let start = stick_with(&old_image(), img.sectors());
    run_every_cut(&start, &img, &[&old_image(), &img]);
}
