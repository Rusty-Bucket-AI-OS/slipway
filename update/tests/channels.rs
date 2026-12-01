// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Update channels: the signed index (format 3; formats 1 and 2 name no edition and are refused),
//! staged rollouts, fleet waves, ordered channels, pausing and replay refusal.

mod common;

use common::{KEY, OTHER_SEED, SEED, manifest, pinned, release, sample_index, signed, version};
use rb_update::error::UpdateError;
use rb_update::index::{Channel, Index, MAX_WAVES, Machine, SignedIndex, VERSION, bucket};
use rb_update::package::Package;
use rb_update::trust::Trust;

const GOLDEN_V1: &[u8] = include_bytes!("golden/index-v1.txt");
const GOLDEN_PACKAGE_V1: &[u8] = include_bytes!("golden/index-package-v1.txt");
const GOLDEN_V2: &[u8] = include_bytes!("golden/index-v2.txt");
const GOLDEN_PACKAGE_V2: &[u8] = include_bytes!("golden/index-package-v2.txt");
const GOLDEN: &[u8] = include_bytes!("golden/index-v3.txt");
const GOLDEN_PACKAGE: &[u8] = include_bytes!("golden/index-package-v3.txt");

/// The current sample: the base sample with fleet waves set (stable 0.4.2 open to waves 1 to 3, beta
/// 0.5.1 to the canary wave only, the paused 0.5.0 to none) and the next index sequence.
fn sample_v2() -> Index {
    let mut i = sample_index();
    i.sequence = 43;
    i.channels[0].releases[0].waves = 3;
    i.channels[1].releases[0].waves = 1;
    i.channels[1].releases[1].waves = 0;
    i
}

#[test]
fn version_3_golden_index_reads_and_is_written_byte_for_byte() {
    assert_eq!(VERSION, 3);
    assert_eq!(Index::parse(GOLDEN), Ok(sample_v2()));
    assert_eq!(
        sample_v2().to_bytes(),
        GOLDEN,
        "the writer changed v3's bytes: bump the version and add a new golden file (ADR-0082)"
    );
    assert!(GOLDEN.starts_with(b"rb-update-index 3\nedition rusty-bucket\narch x86_64\n"));
    let p = SignedIndex::open(GOLDEN_PACKAGE, &pinned()).expect("the v3 golden package opens");
    assert_eq!((p.key.as_str(), p.index), (KEY, sample_v2()));
    assert_eq!(SignedIndex::sign(GOLDEN, KEY, &SEED), GOLDEN_PACKAGE);
    // Round trips with every wave count.
    for w in 0..=MAX_WAVES {
        let mut i = sample_v2();
        i.channels[0].releases[1].waves = w;
        assert_eq!(Index::parse(&i.to_bytes()), Ok(i));
    }
}

/// AUD-2026-11-15-175: versions 1 and 2 named no edition. An old index cannot be told apart from another edition's, so
/// it is refused, signed or not, before its `index-sequence` reaches the remembered counter.
#[test]
fn a_version_1_or_2_index_names_no_edition_and_is_refused() {
    for text in [GOLDEN_V1, GOLDEN_V2] {
        assert_eq!(Index::parse(text), Err(UpdateError::NoEdition));
    }
    for package in [GOLDEN_PACKAGE_V1, GOLDEN_PACKAGE_V2] {
        assert_eq!(
            SignedIndex::open(package, &pinned()),
            Err(UpdateError::NoEdition)
        );
    }
}

fn refused(edits: Vec<(String, &str)>) {
    for (t, what) in edits {
        assert!(
            Index::parse(t.as_bytes()).is_err(),
            "{what}: {:?}",
            Index::parse(t.as_bytes())
        );
    }
}

#[test]
fn newer_older_and_malformed_indexes_are_refused() {
    let text = String::from_utf8(GOLDEN.to_vec()).expect("text");
    for (from, to) in [("index 3", "index 4"), ("index 3", "index 0")] {
        let v = to.rsplit(' ').next().and_then(|v| v.parse().ok());
        assert_eq!(
            Index::parse(text.replace(from, to).as_bytes()),
            Err(UpdateError::UnsupportedVersion(v.expect("a number")))
        );
    }
    let release_line = text.lines().nth(5).expect("line").to_string();
    refused(vec![
        (
            text.replace("index-sequence 43", "index-sequence x"),
            "sequence",
        ),
        (text.replace("index-sequence 43\n", ""), "missing sequence"),
        (text.replace("index 3", "index 03"), "leading zero version"),
        (
            text.replace("edition rusty-bucket\n", ""),
            "no edition line",
        ),
        (text.replace("arch x86_64\n", ""), "no arch line"),
        (
            text.replace("edition rusty-bucket", "edition Rusty"),
            "upper-case edition",
        ),
        (
            text.replace("edition rusty-bucket", "edition crisp-tablet"),
            "an edition this build does not know",
        ),
        (
            text.replace("arch x86_64\nindex", "arch x86_64\narch x86_64\nindex"),
            "a repeated arch line",
        ),
        (
            text.replace("channel stable", "channel Stable"),
            "upper-case channel",
        ),
        (
            text.replace("channel beta", "channel stable"),
            "repeated channel",
        ),
        (
            text.replace("100 3 active", "101 3 active"),
            "percent > 100",
        ),
        (
            text.replace("100 3 active", "-1 3 active"),
            "negative percent",
        ),
        (text.replace("100 3 active", "100 3 maybe"), "unknown state"),
        (
            text.replace("release 0.4.0 10", "release 0.4.0 17"),
            "sequences not falling",
        ),
        (
            text.replace("release 0.4.0 10", "release 0.4.0 18"),
            "sequences rising",
        ),
        (text.replace("0.4.2 17", "0.4 17"), "short version"),
        (
            text.replace(&release_line, &format!("{release_line} extra")),
            "extra field",
        ),
        (text.replace(&release_line, ""), "a blank line"),
        (
            text.replace("channel stable\n", ""),
            "a release before any channel",
        ),
        (text.replace('\n', "\r\n"), "CRLF"),
        (text.trim_end().to_string(), "no final newline"),
        (
            "rb-update-index 3\nedition rusty-bucket\narch x86_64\nindex-sequence 1\n".into(),
            "no channels",
        ),
    ]);
}

#[test]
fn every_malformed_wave_field_is_refused() {
    let text = String::from_utf8(GOLDEN.to_vec()).expect("text");
    refused(vec![
        (text.replace("100 3 active", "100 10 active"), "waves > 9"),
        (
            text.replace("100 3 active", "100 03 active"),
            "leading zero",
        ),
        (text.replace("100 3 active", "100 -1 active"), "negative"),
        (text.replace("100 3 active", "100 x active"), "not a number"),
        (text.replace("100 3 active", "100 +3 active"), "a sign"),
        (text.replace("100 3 active", "100  active"), "empty"),
        (text.replace("100 3 active", "100 active"), "missing"),
        (text.replace("100 3 active", "3 100 active"), "out of order"),
    ]);
}

#[test]
fn one_release_sequence_names_one_package_on_every_channel() {
    let mut i = sample_v2();
    // The same package on two channels, with its own rollout on each, is fine.
    let mut again = i.channels[0].releases[0].clone();
    again.percent = 5;
    again.waves = 0;
    i.channels[1].releases.push(again);
    i.channels[1]
        .releases
        .sort_by_key(|r| std::cmp::Reverse(r.sequence));
    assert_eq!(Index::parse(&i.to_bytes()), Ok(i.clone()));
    // A different package (or version) under the same sequence is not.
    let r = i.channels[1]
        .releases
        .iter_mut()
        .find(|r| r.sequence == 17)
        .expect("there");
    r.package_size += 1;
    assert_eq!(
        Index::parse(&i.to_bytes()),
        Err(UpdateError::BadLine(
            11,
            "one package for a release sequence on every channel"
        ))
    );
}

#[test]
fn limits_are_kept() {
    let hash = "0".repeat(64);
    let mut many = String::from(
        "rb-update-index 3\nedition rusty-bucket\narch x86_64\nindex-sequence 1\nchannel stable\n",
    );
    for i in (1..=17).rev() {
        many.push_str(&format!("release 0.0.{i} {i} 100 9 active {hash} 100\n"));
    }
    assert!(Index::parse(many.as_bytes()).is_err());
    assert_eq!(
        Index::parse(&vec![b'a'; 70_000]),
        Err(UpdateError::TooLarge)
    );
}

#[test]
fn the_index_signature_is_checked_like_a_package_and_cannot_stand_in_for_one() {
    let i = sample_v2().to_bytes();
    let keys = pinned();
    assert!(SignedIndex::open(&SignedIndex::sign(&i, KEY, &SEED), &keys).is_ok());
    assert_eq!(
        SignedIndex::open(&SignedIndex::sign(&i, KEY, &OTHER_SEED), &keys),
        Err(UpdateError::BadSignature)
    );
    assert_eq!(
        SignedIndex::open(&SignedIndex::sign(&i, "evil", &OTHER_SEED), &keys),
        Err(UpdateError::UnknownKey("evil".into()))
    );
    let mut tampered = GOLDEN_PACKAGE.to_vec();
    let n = tampered.len();
    tampered[n - 10] ^= 1;
    assert!(SignedIndex::open(&tampered, &keys).is_err());
    // A genuine update package is not an index, and a genuine index is not an update package: the
    // envelope and the signed tag differ.
    let (m, _) = manifest(version(1, 0, 0), 5);
    assert!(SignedIndex::open(&signed(&m), &keys).is_err());
    assert!(Package::open(GOLDEN_PACKAGE, &keys).is_err());
    // Re-labelling the envelope does not help: the signature covers the other tag.
    let relabelled = String::from_utf8(GOLDEN_PACKAGE.to_vec())
        .expect("text")
        .replacen("rb-update-index-package 1", "rb-update-package 1", 1);
    assert!(Package::open(relabelled.as_bytes(), &keys).is_err());
    // Signing in two steps (a token) gives the same envelope as signing with the seed.
    let sig = ed25519_dalek::Signer::sign(
        &ed25519_dalek::SigningKey::from_bytes(&SEED),
        &SignedIndex::signing_input(GOLDEN),
    );
    assert_eq!(
        SignedIndex::assemble(GOLDEN, KEY, &sig.to_bytes()),
        GOLDEN_PACKAGE
    );
}

fn machines(n: usize) -> Vec<Vec<u8>> {
    // Machine ids as 16 random-looking bytes (seeded).
    let mut x = 0x1234_5678_9abc_def0u64;
    (0..n)
        .map(|_| {
            (0..16)
                .map(|_| {
                    x ^= x >> 12;
                    x ^= x << 25;
                    x ^= x >> 27;
                    (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 56) as u8
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_rollout_percentage_reaches_about_that_share_of_machines_and_is_deterministic() {
    let ids = machines(20_000);
    for percent in [0u8, 1, 10, 25, 50, 90, 100] {
        let got = ids
            .iter()
            .filter(|m| bucket(m, "beta", 22) < percent)
            .count();
        let want = ids.len() * usize::from(percent) / 100;
        let slack = if percent == 0 || percent == 100 {
            0
        } else {
            400
        };
        assert!(
            got.abs_diff(want) <= slack,
            "{percent}%: {got} of {} (wanted {want})",
            ids.len()
        );
    }
    assert!(ids.iter().all(|m| bucket(m, "beta", 22) < 100));
    // The same machine always gets the same answer.
    assert!(
        ids.iter()
            .take(500)
            .all(|m| bucket(m, "beta", 22) == bucket(m, "beta", 22))
    );
}

#[test]
fn raising_the_percentage_only_adds_machines_and_releases_pick_different_ones_first() {
    let ids = machines(5000);
    let at = |p: u8, seq: u64| -> Vec<bool> {
        ids.iter().map(|m| bucket(m, "stable", seq) < p).collect()
    };
    let (ten, fifty) = (at(10, 5), at(50, 5));
    assert!(
        ten.iter().zip(&fifty).all(|(a, b)| !a || *b),
        "a machine that had it lost it"
    );
    // Different releases (and channels) pick different early machines: the overlap of two 10% groups is
    // about 1%, not 10%.
    let other = at(10, 6);
    let both = ten.iter().zip(&other).filter(|(a, b)| **a && **b).count();
    assert!(both < 150, "{both} machines are in both groups");
    let beta: Vec<bool> = ids.iter().map(|m| bucket(m, "beta", 5) < 10).collect();
    assert_ne!(ten, beta);
}

fn trust(installed: (u16, u16, u16), high_water: u64) -> Trust {
    Trust {
        installed: version(installed.0, installed.1, installed.2),
        high_water,
    }
}

/// The sequence `index` offers a personal machine `id` on `channel`.
fn offered(index: &Index, channel: &str, id: &[u8], t: &Trust) -> Option<u64> {
    index
        .choose(channel, &Machine::personal(id), t)
        .map(|o| o.release.sequence)
}

#[test]
fn a_machine_is_offered_the_newest_release_it_is_in_the_rollout_for() {
    let ids = machines(2000);
    let index = sample_index();
    // Stable is open to everyone: the newest release.
    let t = trust((0, 4, 0), 10);
    assert!(
        ids.iter()
            .all(|m| offered(&index, "stable", m, &t) == Some(17))
    );
    // Beta: 0.5.1 goes to 25%; everyone else on beta falls back to stable's 0.4.2 (0.5.0 is paused).
    let mut got = 0;
    for m in &ids {
        let o = index
            .choose("beta", &Machine::personal(m), &t)
            .expect("an offer");
        let in_rollout = bucket(m, "beta", 22) < 25;
        assert_eq!(o.release.sequence, if in_rollout { 22 } else { 17 });
        assert_eq!(o.channel, if in_rollout { "beta" } else { "stable" });
        got += usize::from(in_rollout);
    }
    assert!((400..600).contains(&got), "{got} of 2000");
    assert!(
        offered(&index, "nightly", &ids[0], &t).is_none(),
        "no such channel"
    );
}

/// stable, beta and canary, each with one release, open to every personal machine.
fn three_channels(stable: u64, beta: u64, canary: u64) -> Index {
    let channel = |name: &str, seq: u64| Channel {
        name: name.into(),
        releases: vec![release(version(0, 4, seq as u16), seq, 100, false)],
    };
    Index {
        target: common::TARGET,
        sequence: 60,
        channels: vec![
            channel("stable", stable),
            channel("beta", beta),
            channel("canary", canary),
        ],
    }
}

#[test]
fn a_later_channel_gets_a_release_first_and_still_gets_a_newer_stable_one() {
    let id = &machines(1)[0];
    let t = trust((0, 4, 0), 10);
    // 0.4.30 is on canary only, 0.4.20 on beta: each channel sees its own and every channel before it.
    let index = three_channels(15, 20, 30);
    assert_eq!(offered(&index, "stable", id, &t), Some(15));
    assert_eq!(offered(&index, "beta", id, &t), Some(20));
    assert_eq!(offered(&index, "canary", id, &t), Some(30));
    // Published to stable: everyone gets it.
    let index = three_channels(30, 20, 30);
    for c in ["stable", "beta", "canary"] {
        assert_eq!(offered(&index, c, id, &t), Some(30), "{c}");
    }
    // A stable hotfix newer than beta's release reaches beta and canary machines too, from stable.
    let index = three_channels(25, 20, 18);
    for c in ["stable", "beta", "canary"] {
        let o = index.choose(c, &Machine::personal(id), &t).expect("offer");
        assert_eq!((o.channel, o.release.sequence), ("stable", 25), "{c}");
    }
    // On a later channel already past stable: nothing older or replayed.
    assert_eq!(
        offered(&index, "beta", id, &trust((0, 4, 20), 20)),
        Some(25)
    );
    assert_eq!(offered(&index, "beta", id, &trust((0, 4, 25), 25)), None);
}

/// Decision 657: every index lists stable, beta and dev, and an empty channel is a `channel` line alone. It reads back, writes
/// back byte for byte, offers nothing from itself, and a later channel still gets the releases before it.
#[test]
fn empty_channels_round_trip_and_offer_nothing_of_their_own() {
    let id = &machines(1)[0];
    let t = trust((0, 4, 0), 10);
    let mut index = three_channels(15, 20, 30);
    index.channels[2].name = "dev".into();
    index.channels[0].releases.clear();
    index.channels[1].releases.clear();
    let text = index.to_bytes();
    assert!(
        String::from_utf8_lossy(&text)
            .contains("channel stable\nchannel beta\nchannel dev\nrelease 0.4.30 30 "),
        "{}",
        String::from_utf8_lossy(&text)
    );
    assert_eq!(Index::parse(&text), Ok(index.clone()));
    assert_eq!(
        index.to_bytes(),
        Index::parse(&text).expect("read").to_bytes()
    );
    assert_eq!(offered(&index, "stable", id, &t), None);
    assert_eq!(offered(&index, "beta", id, &t), None);
    assert_eq!(offered(&index, "dev", id, &t), Some(30));
    // Every channel empty is a valid index too (nothing is offered to anybody), and it signs and opens.
    index.channels[2].releases.clear();
    assert_eq!(Index::parse(&index.to_bytes()), Ok(index.clone()));
    let envelope = SignedIndex::sign(&index.to_bytes(), KEY, &SEED);
    let p = SignedIndex::open(&envelope, &pinned()).expect("opens");
    assert_eq!(p.index, index);
    assert_eq!(offered(&index, "dev", id, &t), None);
    // An empty channel last (the last line a channel line) reads too.
    let mut last_empty = three_channels(15, 20, 30);
    last_empty.channels[2].releases.clear();
    assert_eq!(Index::parse(&last_empty.to_bytes()), Ok(last_empty));
}

#[test]
fn a_release_paused_on_any_channel_is_offered_to_nobody() {
    let ids = machines(200);
    let t = trust((0, 4, 0), 10);
    let mut index = three_channels(15, 30, 30);
    index.channels[0].releases[0].sequence = 30;
    index.channels[0].releases[0].version = version(0, 4, 30);
    assert!(
        ids.iter()
            .all(|m| offered(&index, "stable", m, &t) == Some(30))
    );
    // Paused on beta: stable machines stop getting it too.
    index.channels[1].releases[0].paused = true;
    for c in ["stable", "beta", "canary"] {
        assert!(
            ids.iter().all(|m| offered(&index, c, m, &t).is_none()),
            "{c}"
        );
    }
    for w in 0..=MAX_WAVES {
        assert!(
            index
                .choose("canary", &Machine::fleet(&ids[0], w), &t)
                .is_none()
        );
    }
}

#[test]
fn fleet_machines_follow_the_open_waves_and_personal_ones_the_percentage() {
    let ids = machines(300);
    let t = trust((0, 4, 0), 10);
    let mut index = three_channels(20, 20, 20);
    index.channels.truncate(1);
    let r = &mut index.channels[0].releases[0];
    (r.percent, r.waves) = (0, 0);
    let fleet = |index: &Index, id: &[u8], wave: u8| {
        index
            .choose("stable", &Machine::fleet(id, wave), &t)
            .map(|o| o.release.sequence)
    };
    // No wave open and 0%: nobody.
    assert!(
        ids.iter()
            .all(|m| offered(&index, "stable", m, &t).is_none())
    );
    assert!((0..=MAX_WAVES).all(|w| fleet(&index, &ids[0], w).is_none()));
    // The canary wave first (wave 0 counts as wave 1), then the rest; the percentage plays no part.
    for open in 1..=MAX_WAVES {
        index.channels[0].releases[0].waves = open;
        for w in 0..=MAX_WAVES {
            let want = (w.max(1) <= open).then_some(20);
            assert!(
                ids.iter().all(|m| fleet(&index, m, w) == want),
                "{w} of {open}"
            );
        }
    }
    assert!(
        ids.iter()
            .all(|m| offered(&index, "stable", m, &t).is_none())
    );
    // Waves closed, 50%: about half the personal machines and no fleet machine.
    let r = &mut index.channels[0].releases[0];
    (r.percent, r.waves) = (50, 0);
    let personal = ids
        .iter()
        .filter(|m| offered(&index, "stable", m, &t).is_some())
        .count();
    assert!((100..200).contains(&personal), "{personal}");
    assert!((0..=MAX_WAVES).all(|w| fleet(&index, &ids[0], w).is_none()));
    // A wave above the most never opens before every wave is open.
    index.channels[0].releases[0].waves = MAX_WAVES - 1;
    assert!(fleet(&index, &ids[0], MAX_WAVES).is_none());
    assert!(fleet(&index, &ids[0], u8::MAX).is_none());
}

#[test]
fn pausing_a_release_stops_the_rollout_and_falls_back_to_the_newest_open_one() {
    let ids = machines(500);
    let t = trust((0, 4, 0), 10);
    let mut index = Index {
        target: common::TARGET,
        sequence: 50,
        channels: vec![Channel {
            name: "stable".into(),
            releases: vec![
                release(version(0, 5, 0), 20, 100, false),
                release(version(0, 4, 2), 17, 100, false),
            ],
        }],
    };
    let all = |index: &Index, want: Option<u64>| {
        ids.iter().all(|m| offered(index, "stable", m, &t) == want)
            && ids.iter().all(|m| {
                index
                    .choose("stable", &Machine::fleet(m, 1), &t)
                    .map(|o| o.release.sequence)
                    == want
            })
    };
    assert!(all(&index, Some(20)));
    index.channels[0].releases[0].paused = true;
    assert!(all(&index, Some(17)), "paused: the older open release");
    index.channels[0].releases[1].paused = true;
    assert!(all(&index, None));
    // A rollout at 0% with no wave open offers nothing.
    let r = &mut index.channels[0].releases[0];
    (r.paused, r.percent, r.waves) = (false, 0, 0);
    assert!(all(&index, None));
}

#[test]
fn nothing_older_or_already_installed_is_offered() {
    let m = machines(1)[0].clone();
    let index = sample_index();
    // Already running 0.4.2 (sequence 17 committed): stable has nothing newer.
    assert!(offered(&index, "stable", &m, &trust((0, 4, 2), 17)).is_none());
    // A machine that rolled back to 0.4.0 but remembers 17 is not offered 17 again.
    assert!(offered(&index, "stable", &m, &trust((0, 4, 0), 17)).is_none());
    // A release whose version is below what is installed is skipped even with a high sequence.
    let index = Index {
        target: common::TARGET,
        sequence: 1,
        channels: vec![Channel {
            name: "stable".into(),
            releases: vec![release(version(0, 3, 0), 90, 100, false)],
        }],
    };
    assert!(offered(&index, "stable", &m, &trust((0, 4, 0), 10)).is_none());
    assert!(
        index
            .choose("stable", &Machine::fleet(&m, 1), &trust((0, 4, 0), 10))
            .is_none()
    );
}

/// AUD-2026-11-15-174: the release whose trial failed on this machine is not offered again; another one still is.
#[test]
fn a_release_that_failed_its_trial_here_is_not_offered_again() {
    let index = sample_index();
    let id = b"machine";
    let t = trust((0, 4, 0), 10);
    let m = Machine::personal(id);
    assert_eq!(offered(&index, "stable", id, &t), Some(17));
    let except = |failed| {
        index
            .choose_except("stable", &m, &t, failed)
            .map(|o| o.release.sequence)
    };
    assert_eq!(except(Some(17)), None, "stable has nothing else newer");
    assert_eq!(except(Some(99)), Some(17), "another failure skips nothing");
    assert_eq!(except(None), Some(17));
}
