// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A drive's identity and the remembered list of disks to mount by themselves (decision 414): ids that do not depend on where a
//! drive sits, taking a choice back, and the saved list (strict to read). There is no "who may be written" table any more (ADR-0096).

use rb_block::policy::{
    Approval, Approvals, DriveId, MAX_REMEMBERED, MAX_SESSION, PolicyError, Scope, clean_label,
};

fn id(seed: u8, device: &str) -> DriveId {
    DriveId::new(&[seed; 16], device)
}

fn approval(seed: u8, label: &str) -> Approval {
    Approval {
        id: id(seed, "0781:5567"),
        label: label.into(),
        at: 1_800_000_000,
    }
}

#[test]
fn a_session_choice_is_not_saved() {
    let mut approvals = Approvals::new();
    approvals
        .grant(approval(1, "Kingston"), Scope::Session)
        .unwrap();
    assert!(approvals.find(&id(1, "0781:5567")).is_some());
    let saved = Approvals::decode(&approvals.encode()).unwrap();
    assert!(
        saved.is_empty(),
        "a session choice does not survive a restart"
    );
}

#[test]
fn forgetting_takes_the_choice_back_wherever_it_is() {
    let mut approvals = Approvals::new();
    approvals
        .grant(approval(1, "a"), Scope::Remembered)
        .unwrap();
    approvals.grant(approval(2, "b"), Scope::Session).unwrap();
    assert!(approvals.forget(&id(1, "0781:5567")));
    assert!(approvals.forget(&id(2, "0781:5567")));
    assert!(!approvals.forget(&id(2, "0781:5567")), "already gone");
    assert!(approvals.find(&id(1, "0781:5567")).is_none());
    assert!(approvals.is_empty());
}

#[test]
fn a_second_choice_replaces_the_first_and_may_change_its_scope() {
    let mut approvals = Approvals::new();
    approvals.grant(approval(1, "old"), Scope::Session).unwrap();
    approvals
        .grant(approval(1, "new"), Scope::Remembered)
        .unwrap();
    assert_eq!(approvals.len(), 1);
    let (a, scope) = approvals.find(&id(1, "0781:5567")).unwrap();
    assert_eq!((a.label.as_str(), scope), ("new", Scope::Remembered));
}

#[test]
fn the_id_follows_the_drive_not_the_port_the_name_or_the_slot() {
    // The id is built from the partition's GUID and the device's vendor and product, nothing else: the `sdX` name, the port and the
    // slot number are not in it.
    assert_eq!(id(1, "0781:5567"), id(1, "0781:5567"));
    assert_eq!(id(1, "0781:5567"), DriveId::new(&[1; 16], "0781:5567"));
    // The case of the tag does not matter; another product, another GUID, or another vendor is another drive.
    assert_eq!(
        id(1, "0781:5567"),
        id(1, "0781:5567".to_uppercase().as_str())
    );
    assert_ne!(id(1, "0781:5567"), id(2, "0781:5567"));
    assert_ne!(id(1, "0781:5567"), id(1, "0781:5568"));
    assert_ne!(id(1, "0781:5567"), id(1, "internal"));
    let text = id(1, "0781:5567").to_string();
    assert_eq!(text, "01010101-0101-0101-0101-010101010101@0781:5567");
    assert_eq!(DriveId::parse(&text), Some(id(1, "0781:5567")));
    assert_eq!(id(1, "0781:5567").short(), "01010101");
}

#[test]
fn an_unlabeled_drive_gets_a_short_stable_name_from_its_id() {
    let a = id(1, "0781:5567").short_name();
    assert_eq!(a, id(1, "0781:5567").short_name());
    assert_ne!(a, id(2, "0781:5567").short_name());
    assert_ne!(a, id(1, "0781:5568").short_name());
    assert!(
        a.len() == 9 && a.starts_with('d') && a[1..].chars().all(|c| c.is_ascii_hexdigit()),
        "{a}"
    );
}

#[test]
fn ids_that_are_not_ids_are_not_parsed() {
    for bad in [
        "",
        "@",
        "01010101-0101-0101-0101-010101010101",
        "01010101-0101-0101-0101-010101010101@",
        "0101010101010101010101010101010101010@0781:5567",
        "0101010G-0101-0101-0101-010101010101@0781:5567",
        "01010101-0101-0101-0101-010101010101@Has Space",
        "01010101-0101-0101-0101-010101010101@UPPER",
    ] {
        assert_eq!(DriveId::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn the_lists_are_bounded() {
    let mut approvals = Approvals::new();
    for i in 0..MAX_REMEMBERED {
        approvals
            .grant(approval(i as u8, "d"), Scope::Remembered)
            .unwrap();
    }
    assert_eq!(
        approvals.grant(approval(200, "one too many"), Scope::Remembered),
        Err(PolicyError::Full)
    );
    // Replacing one that is there is not a new one.
    approvals
        .grant(approval(3, "again"), Scope::Remembered)
        .unwrap();
    for i in 0..MAX_SESSION {
        approvals
            .grant(approval(100 + i as u8, "s"), Scope::Session)
            .unwrap();
    }
    assert!(approvals.grant(approval(250, "s"), Scope::Session).is_err());
    assert!(PolicyError::Full.to_string().contains("noautomount"));
}

#[test]
fn the_saved_list_round_trips() {
    let mut approvals = Approvals::new();
    approvals
        .grant(approval(1, "Kingston DataTraveler"), Scope::Remembered)
        .unwrap();
    approvals
        .grant(approval(2, "SD card, 14 GiB, exFAT"), Scope::Remembered)
        .unwrap();
    let back = Approvals::decode(&approvals.encode()).unwrap();
    assert_eq!(back, approvals);
    assert_eq!(
        Approvals::decode(&Approvals::new().encode()).unwrap(),
        Approvals::new()
    );
}

#[test]
fn labels_cannot_break_the_saved_form() {
    let nasty = "a\tb\nc\rd\u{0}e  ";
    assert_eq!(clean_label(nasty), "a b c d e");
    let mut approvals = Approvals::new();
    approvals
        .grant(approval(1, nasty), Scope::Remembered)
        .unwrap();
    let back = Approvals::decode(&approvals.encode()).unwrap();
    assert_eq!(back.list()[0].0.label, "a b c d e");
    let long = "x".repeat(200);
    assert_eq!(clean_label(&long).len(), 48);
}

#[test]
fn a_damaged_or_foreign_saved_list_is_refused_whole() {
    let good = {
        let mut a = Approvals::new();
        a.grant(approval(1, "k"), Scope::Remembered).unwrap();
        String::from_utf8(a.encode()).unwrap()
    };
    let line = good.lines().nth(1).unwrap().to_string();
    let cases: Vec<(&str, String)> = vec![
        (
            "another version",
            good.replace("rb-drives 1", "rb-drives 2"),
        ),
        ("no header", line.clone()),
        (
            "cut short",
            format!("rb-drives 1\n{}\n", line.split('\t').next().unwrap()),
        ),
        ("bad id", String::from("rb-drives 1\nnot-an-id\t5\tx\n")),
        (
            "bad time",
            format!("rb-drives 1\n{}\n", line.replace("1800000000", "soon")),
        ),
        ("a repeat", format!("{good}{line}\n")),
        ("a tab in the label", format!("rb-drives 1\n{line}\tmore\n")),
    ];
    for (what, text) in cases {
        assert!(Approvals::decode(text.as_bytes()).is_err(), "{what}");
    }
    assert!(Approvals::decode(&[0xff, 0xfe]).is_err(), "not text");
    let many: String = std::iter::once("rb-drives 1\n".to_string())
        .chain((0..=MAX_REMEMBERED).map(|i| format!("{}\t1\tx\n", id(i as u8, "0781:5567"))))
        .collect();
    assert!(
        Approvals::decode(many.as_bytes()).is_err(),
        "more than the list holds"
    );
}
