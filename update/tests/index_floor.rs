// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The index's signed floor (AUD-2026-11-15-176): an optional `from-at-least V` at the end of a release line, in the same
//! version 3 (no version 4), and the chain it makes a machine walk.

mod common;

use common::{KEY, SEED, pinned, release, sample_index, version};
use rb_update::error::UpdateError;
use rb_update::index::{Channel, Index, Machine, SignedIndex, VERSION};
use rb_update::trust::Trust;
use rb_update::version::OsVersion;

const GOLDEN: &[u8] = include_bytes!("golden/index-v3.txt");
const GOLDEN_FLOOR: &[u8] = include_bytes!("golden/index-v3-floor.txt");

/// The version 3 sample of `channels.rs` (`index-v3.txt`).
fn sample_v3() -> Index {
    let mut i = sample_index();
    i.sequence = 43;
    i.channels[0].releases[0].waves = 3;
    i.channels[1].releases[0].waves = 1;
    i.channels[1].releases[1].waves = 0;
    i
}

/// The same with floors on stable's 0.4.2 (from 0.4.0) and beta's 0.5.1 (from 0.4.2): `index-v3-floor.txt`.
fn sample_floor() -> Index {
    let mut i = sample_v3();
    i.channels[0].releases[0].from = Some(version(0, 4, 0));
    i.channels[1].releases[0].from = Some(version(0, 4, 2));
    i
}

fn trust(installed: OsVersion, high_water: u64) -> Trust {
    Trust {
        installed,
        high_water,
    }
}

#[test]
fn the_floor_is_an_optional_field_of_version_3_and_an_index_without_it_reads_as_before() {
    assert_eq!(VERSION, 3, "the floor is in version 3, not a version 4");
    // An index written before the floor (the golden file) reads with no floor, and is written byte for byte.
    let old = Index::parse(GOLDEN).expect("the floor-less golden index");
    assert!(
        old.channels
            .iter()
            .flat_map(|c| &c.releases)
            .all(|r| r.from.is_none())
    );
    assert_eq!(old.to_bytes(), GOLDEN);
    // With floors: read and written byte for byte, and signed like any index.
    assert_eq!(Index::parse(GOLDEN_FLOOR), Ok(sample_floor()));
    assert_eq!(sample_floor().to_bytes(), GOLDEN_FLOOR);
    let p =
        SignedIndex::open(&SignedIndex::sign(GOLDEN_FLOOR, KEY, &SEED), &pinned()).expect("opens");
    assert_eq!(p.index, sample_floor());
}

#[test]
fn a_malformed_floor_is_refused() {
    let text = String::from_utf8(GOLDEN.to_vec()).expect("text");
    let line = "release 0.4.0 10 100 9 active a111f275cc2e7588000001d300a31e76336d15b9d314cd1a1d8f3d3556975eed 1010";
    assert!(text.contains(line));
    for tail in [
        " from-at-least",
        " from-at-least 0.4",
        " from-at-least x.y.z",
        " from 0.3.0",
        " from-at-least 0.3.0 extra",
        " from-at-least  0.3.0",
        " from-at-least 0.4.1",
    ] {
        let bad = text.replace(line, &format!("{line}{tail}"));
        assert!(
            matches!(
                Index::parse(bad.as_bytes()),
                Err(UpdateError::BadLine(7, _))
            ),
            "{tail:?}"
        );
    }
    // A floor equal to the release's own version is fine (no machine older than it may skip to it).
    let ok = text.replace(line, &format!("{line} from-at-least 0.4.0"));
    assert!(Index::parse(ok.as_bytes()).is_ok());
}

#[test]
fn one_sequence_on_two_channels_carries_one_floor() {
    let mut i = sample_v3();
    let mut twin = i.channels[0].releases[0].clone();
    twin.from = Some(version(0, 4, 0));
    i.channels[1].releases.insert(1, twin);
    let e = Index::parse(&i.to_bytes());
    assert!(
        matches!(e, Err(UpdateError::BadLine(_, m)) if m.contains("one package")),
        "{e:?}"
    );
}

/// stable: 0.6.0 (from 0.5.0), 0.5.0 (from 0.4.0) and 0.4.0 (no floor), each open to everyone.
fn chain() -> Index {
    let step = |minor, sequence, from| {
        let mut r = release(version(0, minor, 0), sequence, 100, false);
        r.from = from;
        r
    };
    Index {
        target: common::TARGET,
        sequence: 50,
        channels: vec![Channel {
            name: "stable".into(),
            releases: vec![
                step(6, 30, Some(version(0, 5, 0))),
                step(5, 20, Some(version(0, 4, 0))),
                step(4, 10, None),
            ],
        }],
    }
}

#[test]
fn a_machine_two_floors_behind_is_offered_the_first_step_then_the_second() {
    let index = chain();
    let m = Machine::personal(b"machine");
    let offer = |t: &Trust| {
        index
            .choose("stable", &m, t)
            .map(|o| (o.release.version, o.release.sequence))
    };
    let waits = |t: &Trust| {
        index
            .step_first("stable", &m, t, None)
            .map(|o| o.release.version)
    };
    let mut t = trust(version(0, 3, 0), 5);
    assert_eq!(offer(&t), Some((version(0, 4, 0), 10)), "the first step");
    assert_eq!(
        waits(&t),
        Some(version(0, 6, 0)),
        "update check says the newest waits"
    );
    t = t.committed_to(version(0, 4, 0), 10);
    assert_eq!(offer(&t), Some((version(0, 5, 0), 20)), "the second step");
    assert_eq!(waits(&t), Some(version(0, 6, 0)));
    t = t.committed_to(version(0, 5, 0), 20);
    assert_eq!(
        offer(&t),
        Some((version(0, 6, 0), 30)),
        "the newest, at last"
    );
    assert_eq!(waits(&t), None, "nothing waits for a step");
    t = t.committed_to(version(0, 6, 0), 30);
    assert_eq!(offer(&t), None);
    assert_eq!(waits(&t), None);
}

#[test]
fn a_release_whose_floor_is_above_the_installed_version_is_never_offered() {
    let mut index = chain();
    // Only the newest is listed: a machine below its floor is offered nothing, whoever it is and however open the rollout.
    index.channels[0].releases.truncate(1);
    let t = trust(version(0, 4, 0), 10);
    for id in 0u16..200 {
        let id = id.to_le_bytes();
        for m in [Machine::personal(&id), Machine::fleet(&id, 1)] {
            assert_eq!(index.choose("stable", &m, &t), None);
            assert_eq!(index.choose_except("stable", &m, &t, None), None);
            assert_eq!(
                index
                    .step_first("stable", &m, &t, None)
                    .map(|o| o.release.sequence),
                Some(30)
            );
        }
    }
    // The floor itself is enough: at 0.5.0 it is offered.
    let at = trust(version(0, 5, 0), 20);
    assert!(
        index
            .choose("stable", &Machine::personal(b"x"), &at)
            .is_some()
    );
}

#[test]
fn a_failed_step_is_skipped_and_the_floor_still_holds() {
    let index = chain();
    let m = Machine::personal(b"machine");
    let t = trust(version(0, 4, 0), 10);
    // 0.5.0 failed its trial here: 0.6.0 is still above the floor, so nothing is offered, and what waits is named.
    assert_eq!(index.choose_except("stable", &m, &t, Some(20)), None);
    assert_eq!(
        index
            .step_first("stable", &m, &t, Some(20))
            .map(|o| o.release.sequence),
        Some(30)
    );
}

/// AUD-2026-11-15-176 (second review): a hand-made index whose line drops a release's floor (or names a lower one) cannot make a
/// machine take that release again and again. The install refuses it from its signed manifest (`Trust::check`, `NeedsFrom`);
/// the machine notes the manifest's floor, and the chooser walks to the step it may install.
#[test]
fn a_floor_read_from_the_signed_manifest_wins_over_the_index_line() {
    let mut index = chain();
    // The line for 0.6.0 lost its floor: the index alone would offer it to a machine on 0.4.0.
    index.channels[0].releases[0].from = None;
    let m = Machine::personal(b"machine");
    let t = trust(version(0, 4, 0), 10);
    assert_eq!(
        index
            .choose_except("stable", &m, &t, None)
            .map(|o| o.release.sequence),
        Some(30)
    );
    // The install opened 0.6.0's package and its manifest says from 0.5.0: refused there, and noted.
    let (mut manifest, _) = common::manifest(version(0, 6, 0), 30);
    manifest.from = Some(version(0, 5, 0));
    assert_eq!(
        t.check(&manifest),
        Err(UpdateError::NeedsFrom(version(0, 5, 0)))
    );
    let read = [(30, manifest.from)];
    assert_eq!(
        index
            .choose_read("stable", &m, &t, None, &read)
            .map(|o| o.release.sequence),
        Some(20),
        "the step first, not 0.6.0 again"
    );
    assert_eq!(
        index
            .step_first_read("stable", &m, &t, None, &read)
            .map(|o| o.release.sequence),
        Some(30)
    );
    // A line whose floor is above the manifest's does not hold back a release the machine read and may install.
    let mut strict = chain();
    strict.channels[0].releases[0].from = Some(version(0, 6, 0));
    let at = trust(version(0, 5, 0), 20);
    assert_eq!(strict.choose_except("stable", &m, &at, None), None);
    assert_eq!(
        strict
            .choose_read("stable", &m, &at, None, &[(30, Some(version(0, 5, 0)))])
            .map(|o| o.release.sequence),
        Some(30)
    );
    // A floor read for another sequence changes nothing.
    assert_eq!(
        index.choose_read("stable", &m, &t, None, &[(99, Some(version(9, 0, 0)))]),
        index.choose_except("stable", &m, &t, None)
    );
}
