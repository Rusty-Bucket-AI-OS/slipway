// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `install/protect.toml`: the dev NUC's list as a golden file, the strict reader, and the round trip.

mod common;

use common::guid_of;
use common::layouts::*;
use installplan::protectfile::{
    Entry, MAX_BYTES, ProtectFileError as E, VERSION, guids, parse, render,
};
use installplan::{Protection, ids};

const GOLDEN: &str = include_str!("golden/protect-nuc-v1.toml");

fn nuc_list() -> Vec<Entry> {
    [
        (NUC_FEDORA_ESP, "Fedora's EFI partition (p1)"),
        (NUC_FEDORA_BOOT, "Fedora /boot (p2)"),
        (NUC_FEDORA_ROOT, "Fedora root (p3)"),
        (NUC_SCRATCH, "Scratch (p8)"),
    ]
    .into_iter()
    .map(|(seed, note)| Entry {
        guid: guid_of(seed),
        note: note.into(),
    })
    .collect()
}

#[test]
fn the_nuc_list_matches_its_golden_file_both_ways() {
    assert_eq!(parse(GOLDEN.as_bytes()), Ok(nuc_list()));
    assert_eq!(render(&nuc_list()).as_deref(), Ok(GOLDEN));
    assert_eq!(VERSION, 1);
}

#[test]
fn the_list_protects_the_four_partitions_by_construction() {
    let list = parse(GOLDEN.as_bytes()).expect("reads");
    let p = Protection::new(&guids(&list)).expect("four fit");
    let nuc = nuc();
    let protected: Vec<_> = nuc
        .partitions()
        .iter()
        .filter(|x| p.is_hard(x))
        .map(|x| x.index)
        .collect();
    assert_eq!(protected, [1, 2, 3, 8]);
}

#[test]
fn the_reader_is_strict() {
    let good = "version = 1\n\n[[protect]]\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d20\"\n";
    assert_eq!(parse(good.as_bytes()).map(|l| l.len()), Ok(1));
    let cases: &[(&str, E)] = &[
        ("", E::NoVersion),
        ("# only a comment\n", E::NoVersion),
        ("[[protect]]\n", E::NoVersion),
        ("version = 2\n", E::UnsupportedVersion(2)),
        ("version = one\n", E::BadLine(1)),
        ("version = 1\nnote = \"x\"\n", E::BadLine(2)),
        ("version = 1\n[protect]\n", E::Unknown(2)),
        ("version = 1\n[[protect]]\nname = \"x\"\n", E::Unknown(3)),
        (
            "version = 1\n[[protect]]\nnote = \"x\"\n",
            E::MissingGuid(2),
        ),
        ("version = 1\n[[protect]]\nguid = \"nope\"\n", E::BadGuid(3)),
        (
            "version = 1\n[[protect]]\nguid = c5161d4a-545e-43b1-86ad-c56a73471d20\n",
            E::BadGuid(3),
        ),
        (
            "version = 1\n[[protect]]\nguid = \"c5161d4a545e43b186adc56a73471d20\"\n",
            E::BadGuid(3),
        ),
        (
            "version = 1\n[[protect]]\nguid = \"g5161d4a-545e-43b1-86ad-c56a73471d20\"\n",
            E::BadGuid(3),
        ),
        (
            "version = 1\n[[protect]]\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d20\"\nnote = \"a\\\\b\"\n",
            E::BadNote(4),
        ),
        (
            "version = 1\n[[protect]]\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d20\"\nnote = unquoted\n",
            E::BadNote(4),
        ),
        (
            "version = 1\n[[protect]]\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d20\"\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d21\"\n",
            E::BadLine(4),
        ),
    ];
    for (text, want) in cases {
        assert_eq!(parse(text.as_bytes()), Err(want.clone()), "{text:?}");
    }
    // Repeated GUIDs, in either case.
    let dup = format!("{good}\n[[protect]]\nguid = \"C5161D4A-545E-43B1-86AD-C56A73471D20\"\n");
    assert_eq!(parse(dup.as_bytes()), Err(E::Duplicate(6)));
    // Not text, and too large.
    assert_eq!(parse(&[0xff, 0xfe]), Err(E::NotText));
    assert_eq!(parse(&vec![b'#'; MAX_BYTES + 1]), Err(E::TooLarge));
    // Too many entries.
    let mut many = String::from("version = 1\n");
    for i in 0..65u8 {
        let mut g = [i; 16];
        g[0] = 0xAA;
        many.push_str(&format!(
            "\n[[protect]]\nguid = \"{}\"\n",
            ids::guid_text(&g)
        ));
    }
    assert_eq!(parse(many.as_bytes()), Err(E::TooMany));
}

#[test]
fn comments_blank_lines_and_upper_case_are_read_and_written_back_canonically() {
    let loose = "# my machine\n\nversion = 1 \n\n  [[protect]]  \n  guid = \"C5161D4A-545E-43B1-86AD-C56A73471D20\"\n";
    let list = parse(loose.as_bytes()).expect("reads");
    assert_eq!(
        render(&list).as_deref(),
        Ok("version = 1\n\n[[protect]]\nguid = \"c5161d4a-545e-43b1-86ad-c56a73471d20\"\n")
    );
}

#[test]
fn a_note_that_could_not_be_read_back_is_not_written() {
    for note in [
        "has \"quotes\"",
        "back\\slash",
        "line\nbreak",
        &"x".repeat(81),
    ] {
        let e = [Entry {
            guid: [1; 16],
            note: note.into(),
        }];
        assert_eq!(render(&e), Err(E::BadNote(0)), "{note:?}");
    }
}

#[test]
fn guid_text_round_trips() {
    for g in [
        [0u8; 16],
        [0xff; 16],
        guid_of(NUC_SCRATCH),
        ids::RB_DATA,
        ids::ESP,
    ] {
        assert_eq!(ids::try_guid(&ids::guid_text(&g)), Some(g));
    }
    assert_eq!(ids::try_guid(""), None);
    assert_eq!(ids::try_guid("zzzzzzzz-zzzz-zzzz-zzzz-zzzzzzzzzzzz"), None);
}

/// A seeded sweep: bytes made from the format's own pieces, flipped; whatever is accepted round-trips.
#[test]
fn random_text_never_panics_and_what_is_accepted_round_trips() {
    let seed = std::env::var("PROTECT_SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0x5eed_0286);
    eprintln!("seed {seed}");
    let mut x = seed;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut accepted = 0;
    for _ in 0..400 {
        let mut bytes = GOLDEN.as_bytes().to_vec();
        for _ in 0..(next() % 6) {
            let at = (next() as usize) % bytes.len();
            match next() % 3 {
                0 => bytes[at] ^= 1 << (next() % 8),
                1 => {
                    bytes.remove(at);
                }
                _ => bytes.insert(at, b"\"[]=\n#x"[(next() % 7) as usize]),
            }
        }
        if let Ok(list) = parse(&bytes) {
            accepted += 1;
            let text = render(&list).expect("a read list can be written");
            assert_eq!(parse(text.as_bytes()), Ok(list));
        }
    }
    assert!(
        accepted > 10,
        "the sweep reached the accepted paths ({accepted})"
    );
}
