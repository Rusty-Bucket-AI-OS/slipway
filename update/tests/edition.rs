// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AUD-2026-11-15-175: one release key signs every edition's releases, so the signed manifest and index name the edition
//! and architecture they are for, and opening one refuses another's **first**, before its sequence can move or block this
//! machine's counters.

mod common;

use common::{
    CRISP, KEY, SEED, TARGET, new_disk, open, pinned, pinned_for, sample_index, signed, source,
    update_17, version,
};
use rb_update::error::UpdateError;
use rb_update::index::{IndexTrust, SignedIndex};
use rb_update::package::Package;
use rb_update::slot::Slot;
use rb_update::target::{Arch, Edition, Target};

/// A genuine package of another edition (Crisp Desktop), on the same key, with sequence `sequence`.
fn crisp_package(sequence: u64) -> Vec<u8> {
    let (mut m, _) = common::manifest(version(0, 9, 0), sequence);
    m.target = CRISP;
    signed(&m)
}

/// `text` (a manifest) with `from` replaced, signed with the release key.
fn signed_text(text: &[u8], from: &str, to: &str) -> Vec<u8> {
    let text = String::from_utf8(text.to_vec())
        .expect("text")
        .replacen(from, to, 1);
    Package::sign(text.as_bytes(), KEY, &SEED)
}

#[test]
fn the_edition_words_are_stable() {
    let words: Vec<&str> = Edition::ALL.iter().map(|e| e.word()).collect();
    assert_eq!(words, ["rusty-bucket", "crisp-desktop", "crisp-cloud"]);
    for e in Edition::ALL {
        assert_eq!(Edition::from_word(e.word()), Some(e));
    }
    assert_eq!(Arch::X86_64.word(), "x86_64");
    assert_eq!(Arch::from_word("x86_64"), Some(Arch::X86_64));
    assert_eq!(Edition::from_word("Rusty-Bucket"), None);
}

#[test]
fn another_editions_genuine_package_is_refused_with_the_edition_error() {
    assert_eq!(
        Package::open(&crisp_package(99), &pinned()),
        Err(UpdateError::WrongEdition("crisp-desktop".into()))
    );
    // It is genuine: a Crisp Desktop machine opens it.
    assert!(Package::open(&crisp_package(99), &pinned_for(CRISP)).is_ok());
    // An edition this build has never heard of is another edition too, not damage.
    let (m, _, _) = update_17();
    let future = signed_text(
        &m.to_bytes(),
        "edition rusty-bucket",
        "edition crisp-tablet",
    );
    assert_eq!(
        Package::open(&future, &pinned()),
        Err(UpdateError::WrongEdition("crisp-tablet".into()))
    );
}

#[test]
fn another_architectures_package_is_refused_with_the_arch_error() {
    let (m, _, _) = update_17();
    let arm = signed_text(&m.to_bytes(), "arch x86_64", "arch aarch64");
    assert_eq!(
        Package::open(&arm, &pinned()),
        Err(UpdateError::WrongArch("aarch64".into()))
    );
    // The edition is checked first: another edition on another architecture reports the edition.
    let both = String::from_utf8(m.to_bytes())
        .expect("text")
        .replace("edition rusty-bucket", "edition crisp-cloud")
        .replace("arch x86_64", "arch aarch64");
    assert_eq!(
        Package::open(&Package::sign(both.as_bytes(), KEY, &SEED), &pinned()),
        Err(UpdateError::WrongEdition("crisp-cloud".into()))
    );
}

#[test]
fn the_target_is_refused_before_anything_after_it_is_read() {
    // Another edition's manifest that this build could not read further (a key it does not know, no components) still
    // reports the edition: nothing past the target lines is looked at.
    let text = "rb-update-manifest 3\nedition crisp-desktop\narch x86_64\nfuture-key yes\n";
    assert_eq!(
        Package::open(&Package::sign(text.as_bytes(), KEY, &SEED), &pinned()),
        Err(UpdateError::WrongEdition("crisp-desktop".into()))
    );
}

#[test]
fn a_package_that_names_no_edition_is_refused() {
    // A version 2 manifest (from before the edition line), genuinely signed.
    let (m, _, _) = update_17();
    let old = String::from_utf8(m.to_bytes()).expect("text").replace(
        "rb-update-manifest 3\nedition rusty-bucket\narch x86_64\n",
        "rb-update-manifest 2\n",
    );
    assert_eq!(
        Package::open(&Package::sign(old.as_bytes(), KEY, &SEED), &pinned()),
        Err(UpdateError::NoEdition)
    );
    // A version 3 manifest without its edition line is malformed.
    let bare = signed_text(&m.to_bytes(), "edition rusty-bucket\n", "");
    assert_eq!(
        Package::open(&bare, &pinned()),
        Err(UpdateError::BadLine(2, "edition name"))
    );
}

/// The bug's exact scenario: another edition's release with a higher sequence is offered first; this edition's own next
/// release still installs, and the committed counter is our release's, never the other's.
#[test]
fn our_own_release_installs_after_another_editions_higher_one_was_offered() {
    let disk = new_disk();
    let mut u = open(&disk);
    u.on_boot().expect("boot");
    let before = u.state().trust;
    assert!(matches!(
        Package::open(&crisp_package(1000), &pinned()),
        Err(UpdateError::WrongEdition(_))
    ));
    assert_eq!(u.state().trust, before, "nothing moved");
    let (m, parts, _) = update_17();
    let ours = Package::open(&signed(&m), &pinned()).expect("our release opens");
    assert_eq!(ours.manifest.target, TARGET);
    assert_eq!(u.install(&ours.manifest, &mut source(&parts)), Ok(Slot::B));
    u.arm_trial().expect("arm");
    let mut u = open(&disk);
    let boot = u.on_boot().expect("boot");
    assert!(boot.trial);
    u.report_selftests(boot.slot, true).expect("commit");
    assert_eq!(u.state().trust.high_water, 17);
}

#[test]
fn another_editions_index_is_refused_and_never_reaches_the_counter() {
    let mut crisp = sample_index();
    crisp.target = CRISP;
    crisp.sequence = 1000;
    let crisp = SignedIndex::sign(&crisp.to_bytes(), KEY, &SEED);
    let mut trust = IndexTrust::default();
    match SignedIndex::open(&crisp, &pinned()) {
        Ok(opened) => trust = trust.accepted(&opened),
        Err(e) => assert_eq!(e, UpdateError::WrongEdition("crisp-desktop".into())),
    }
    assert_eq!(trust, IndexTrust::default(), "the counter did not move");
    // Our own index (a far lower sequence) is still accepted.
    let ours = SignedIndex::open(
        &SignedIndex::sign(&sample_index().to_bytes(), KEY, &SEED),
        &pinned(),
    )
    .expect("ours opens");
    assert_eq!(ours.index.target, TARGET);
    assert_eq!(trust.check(&ours), Ok(()));
    // Another architecture's index, and an index of an edition this build does not know, likewise.
    let text = String::from_utf8(sample_index().to_bytes()).expect("text");
    for (from, to, why) in [
        (
            "arch x86_64",
            "arch aarch64",
            UpdateError::WrongArch("aarch64".into()),
        ),
        (
            "edition rusty-bucket",
            "edition crisp-tablet",
            UpdateError::WrongEdition("crisp-tablet".into()),
        ),
    ] {
        let other = SignedIndex::sign(text.replacen(from, to, 1).as_bytes(), KEY, &SEED);
        assert_eq!(SignedIndex::open(&other, &pinned()), Err(why));
    }
}

#[test]
fn the_pinned_keys_carry_their_target() {
    let t = Target::new(Edition::CrispCloud, Arch::X86_64);
    assert_eq!(pinned_for(t).target(), &t);
    assert_eq!(pinned().target(), &TARGET);
}
