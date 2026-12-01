// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest format, the signed envelope, downgrade and replay refusal.

mod common;

use common::{KEY, OTHER_SEED, SEED, TARGET, manifest, pinned, signed, version};
use rb_update::error::UpdateError;
use rb_update::manifest::{MAX_COMPONENTS, MAX_MANIFEST, Manifest};
use rb_update::package::{Package, PinnedKey, PinnedKeys};
use rb_update::trust::Trust;
use rb_update::version::OsVersion;

const GOLDEN: &[u8] = include_bytes!("golden/manifest-components.txt");
const GOLDEN_PACKAGE: &[u8] = include_bytes!("golden/package-components.txt");

fn golden_manifest() -> Manifest {
    let mut m = manifest(version(0, 4, 2), 17).0;
    m.components[0].size = 5000;
    m
}

#[test]
fn the_golden_manifest_reads_and_is_written_byte_for_byte() {
    let m = Manifest::parse(GOLDEN).expect("the golden manifest reads");
    assert_eq!(m, golden_manifest());
    assert_eq!(
        m.to_bytes(),
        GOLDEN,
        "the writer changed the manifest's bytes: bump the version and regenerate the golden files (no migrations before 1.0, ADR-0058)"
    );
}

#[test]
fn the_golden_package_opens_with_its_pinned_key() {
    let p = Package::open(GOLDEN_PACKAGE, &pinned()).expect("the golden package opens");
    assert_eq!(p.key, KEY);
    assert_eq!(p.manifest, golden_manifest());
    // Ed25519 is deterministic: the signature is part of the golden bytes.
    assert_eq!(Package::sign(GOLDEN, KEY, &SEED), GOLDEN_PACKAGE);
}

/// AUD-2026-11-15-176: a release that no longer migrates from what a machine runs says so (the optional `from-at-least`
/// line of manifest version 3), and that machine refuses it with the version to reach first; a manifest without a floor
/// has no such line, byte for byte (the golden above).
#[test]
fn a_release_with_a_floor_is_refused_below_it_and_written_as_an_optional_line() {
    let mut m = golden_manifest();
    m.from = Some(version(0, 4, 0));
    let text = String::from_utf8(m.to_bytes()).expect("text");
    assert!(
        text.starts_with(
            "rb-update-manifest 3\nedition rusty-bucket\narch x86_64\nos-version 0.4.2\nsequence 17\nfrom-at-least 0.4.0\ncomponent "
        ),
        "{text}"
    );
    assert_eq!(Manifest::parse(text.as_bytes()), Ok(m.clone()));
    assert_eq!(
        Manifest::parse(GOLDEN).expect("golden").from,
        None,
        "no line, no floor"
    );
    let below = Trust {
        installed: version(0, 3, 9),
        high_water: 10,
    };
    assert_eq!(
        below.check(&m),
        Err(UpdateError::NeedsFrom(version(0, 4, 0)))
    );
    let at = Trust {
        installed: version(0, 4, 0),
        high_water: 10,
    };
    assert_eq!(at.check(&m), Ok(()));
    let bad = text.replace("from-at-least 0.4.0", "from-at-least 0.4");
    assert_eq!(
        Manifest::parse(bad.as_bytes()),
        Err(UpdateError::BadLine(6, "from-at-least major.minor.patch"))
    );
    // The floor comes right after `sequence` and nowhere else: after a component it is refused as a bad component line.
    let moved = text
        .replace("sequence 17\nfrom-at-least 0.4.0\n", "sequence 17\n")
        .replace(
            "\ncomponent wasm-apps ",
            "\nfrom-at-least 0.4.0\ncomponent wasm-apps ",
        );
    assert_eq!(
        Manifest::parse(moved.as_bytes()),
        Err(UpdateError::BadLine(7, "component name size sha256"))
    );
}

#[test]
fn manifests_round_trip() {
    let (m, _) = manifest(version(65535, 0, 9), u64::MAX >> 1);
    assert_eq!(Manifest::parse(&m.to_bytes()), Ok(m));
}

#[test]
fn other_versions_and_foreign_manifests_are_refused() {
    let text = String::from_utf8(GOLDEN.to_vec()).expect("text");
    assert_eq!(
        Manifest::parse(text.replace("manifest 3", "manifest 4").as_bytes()),
        Err(UpdateError::UnsupportedVersion(4))
    );
    // The older versions name no edition (AUD-2026-11-15-175; nothing older is read, ADR-0058).
    for old in ["manifest 1", "manifest 2"] {
        assert_eq!(
            Manifest::parse(text.replace("manifest 3", old).as_bytes()),
            Err(UpdateError::NoEdition)
        );
    }
    assert_eq!(
        Manifest::parse(text.replace("manifest 3", "manifest 0").as_bytes()),
        Err(UpdateError::UnsupportedVersion(0))
    );
    assert!(Manifest::parse(b"").is_err());
    for bad in [
        "hello\n",
        "rb-update-manifest x\n",
        "rb-update-manifest 01\n",
    ] {
        assert_eq!(
            Manifest::parse(bad.as_bytes()),
            Err(UpdateError::BadHeader),
            "{bad:?}"
        );
    }
    assert_eq!(Manifest::parse(&[0xff]), Err(UpdateError::NotText));
}

#[test]
fn malformed_manifests_are_refused_line_by_line() {
    let good = String::from_utf8(GOLDEN.to_vec()).expect("text");
    let kernel = good.lines().nth(5).expect("kernel line").to_string();
    let edits: Vec<(String, &str)> = vec![
        (
            good.replace("os-version 0.4.2", "os-version 0.4"),
            "short version",
        ),
        (
            good.replace("os-version 0.4.2", "os-version 0.04.2"),
            "leading zero",
        ),
        (
            good.replace("os-version 0.4.2", "os-version 0.4.70000"),
            "version out of range",
        ),
        (
            good.replace("sequence 17", "sequence -1"),
            "negative sequence",
        ),
        (
            good.replace("sequence 17", "sequence 017"),
            "leading zero sequence",
        ),
        (
            good.replace("sequence 17", "sequence 99999999999999999999"),
            "huge sequence",
        ),
        (
            good.replace("component kernel 5000", "component kernel 0"),
            "zero size",
        ),
        (
            good.replace("component kernel 5000", "component KERNEL 5000"),
            "upper-case name",
        ),
        (
            good.replace("component kernel 5000", "component ../kernel 5000"),
            "path in name",
        ),
        (
            good.replace("component kernel 5000", "component kernel 4294967297"),
            "component too big",
        ),
        (
            good.replace("component wasm-apps", "component kernel"),
            "duplicate name",
        ),
        (
            good.replace(&kernel[kernel.len() - 2..], "AB"),
            "upper-case hash",
        ),
        (good.replace(&kernel[kernel.len() - 4..], ""), "short hash"),
        (
            good.replace(
                "os-version 0.4.2\nsequence 17\n",
                "sequence 17\nos-version 0.4.2\n",
            ),
            "lines out of order",
        ),
        (good.replace("os-version 0.4.2\n", ""), "missing line"),
        (
            good.replace("edition rusty-bucket\n", ""),
            "no edition line",
        ),
        (good.replace("arch x86_64\n", ""), "no arch line"),
        (
            good.replace(
                "edition rusty-bucket\narch x86_64\n",
                "arch x86_64\nedition rusty-bucket\n",
            ),
            "target lines out of order",
        ),
        (
            good.replace("edition rusty-bucket", "edition Rusty-Bucket"),
            "upper-case edition",
        ),
        (
            good.replace("edition rusty-bucket", "edition crisp-tablet"),
            "an edition this build does not know",
        ),
        (
            good.replace("arch x86_64", "arch riscv64"),
            "an unknown arch",
        ),
        (good.replace("arch x86_64", "arch "), "an empty arch"),
        (
            good.replace("sequence 17\n", "sequence 17\nextra yes\n"),
            "unknown key",
        ),
        (good.replace('\n', "\r\n"), "CRLF"),
        (format!("{good}\n"), "blank line at the end"),
        (good.trim_end().to_string(), "no final newline"),
        (
            good.lines().take(5).collect::<Vec<_>>().join("\n") + "\n",
            "no components",
        ),
        (
            format!("{good}component kernel2 5 {}\n", "0".repeat(65)),
            "long hash",
        ),
        (
            format!("{good}component x 5 {} \n", "0".repeat(64)),
            "trailing space",
        ),
        (
            good.replace("component kernel 5000", "component  kernel 5000"),
            "double space",
        ),
    ];
    for (text, what) in edits {
        assert!(
            matches!(
                Manifest::parse(text.as_bytes()),
                Err(UpdateError::BadLine(..) | UpdateError::BadHeader)
            ),
            "{what}: {:?}",
            Manifest::parse(text.as_bytes())
        );
    }
}

#[test]
fn manifest_limits_hold() {
    let hash = "0".repeat(64);
    let mut many = String::from(
        "rb-update-manifest 3\nedition rusty-bucket\narch x86_64\nos-version 1.0.0\nsequence 1\n",
    );
    for i in 0..=MAX_COMPONENTS {
        many.push_str(&format!("component c{i} 1 {hash}\n"));
    }
    assert!(matches!(
        Manifest::parse(many.as_bytes()),
        Err(UpdateError::BadLine(..))
    ));
    let big = format!(
        "rb-update-manifest 3\nedition rusty-bucket\narch x86_64\nos-version 1.0.0\nsequence 1\ncomponent a 4294967296 {hash}\ncomponent b 4294967296 {hash}\ncomponent c 4294967296 {hash}\ncomponent d 4294967296 {hash}\ncomponent e 1 {hash}\n"
    );
    assert_eq!(Manifest::parse(big.as_bytes()), Err(UpdateError::TooLarge));
    assert_eq!(
        Manifest::parse(&vec![b'a'; MAX_MANIFEST + 1]),
        Err(UpdateError::TooLarge)
    );
}

#[test]
fn a_package_signed_by_a_pinned_key_opens() {
    let (m, _) = manifest(version(1, 0, 0), 5);
    let p = Package::open(&signed(&m), &pinned()).expect("open");
    assert_eq!(p.manifest, m);
}

#[test]
fn a_package_is_refused_unless_the_pinned_key_signed_exactly_these_bytes() {
    let (m, _) = manifest(version(1, 0, 0), 5);
    let good = signed(&m);
    // A different key's signature under the pinned key's name.
    let forged = Package::sign(&m.to_bytes(), KEY, &OTHER_SEED);
    assert_eq!(
        Package::open(&forged, &pinned()),
        Err(UpdateError::BadSignature)
    );
    // A key that is not pinned, even if it signed correctly.
    let unpinned = Package::sign(&m.to_bytes(), "attacker", &OTHER_SEED);
    assert_eq!(
        Package::open(&unpinned, &pinned()),
        Err(UpdateError::UnknownKey("attacker".into()))
    );
    // Any change to the manifest bytes breaks the signature, even one the manifest reader accepts.
    let mut changed = good.clone();
    let at = changed
        .windows(8)
        .position(|w| w == b"sequence")
        .expect("sequence")
        + 9;
    changed[at] = b'9';
    assert_eq!(
        Package::open(&changed, &pinned()),
        Err(UpdateError::BadSignature)
    );
    // The signature of the bare manifest (no domain tag) does not verify.
    let bare = {
        use ed25519_dalek::{Signer, SigningKey};
        let sig = SigningKey::from_bytes(&SEED).sign(&m.to_bytes()).to_bytes();
        let hex: String = sig.iter().map(|b| format!("{b:02x}")).collect();
        let mut out = format!("rb-update-package 1\nkey {KEY}\nsignature {hex}\n\n").into_bytes();
        out.extend_from_slice(&m.to_bytes());
        out
    };
    assert_eq!(
        Package::open(&bare, &pinned()),
        Err(UpdateError::BadSignature)
    );
    // The manifest is not read before the signature is checked: a bad manifest under a bad
    // signature reports the signature.
    let junk = Package::sign(b"not a manifest\n", KEY, &OTHER_SEED);
    assert_eq!(
        Package::open(&junk, &pinned()),
        Err(UpdateError::BadSignature)
    );
    // A genuine signature over a manifest that does not read is refused after verification.
    let junk = Package::sign(b"not a manifest\n", KEY, &SEED);
    assert_eq!(Package::open(&junk, &pinned()), Err(UpdateError::BadHeader));
}

#[test]
fn damaged_envelopes_are_refused() {
    let (m, _) = manifest(version(1, 0, 0), 5);
    let good = String::from_utf8(signed(&m)).expect("text");
    let sig_line = good.lines().nth(2).expect("signature line").to_string();
    let cases = [
        good.replace("rb-update-package 1", "rb-update-package 2"),
        good.replace(&sig_line, "signature abcd"),
        good.replace(&sig_line, &sig_line.to_uppercase()),
        good.replace(&sig_line, &format!("{sig_line}00")),
        good.replace("signature ", "sig "),
        good.replace("\n\n", "\n"),
        good.replacen("key ", "extra x\nkey ", 1),
        String::new(),
        "\n\n".into(),
    ];
    for (i, text) in cases.iter().enumerate() {
        assert!(
            Package::open(text.as_bytes(), &pinned()).is_err(),
            "case {i}"
        );
    }
    assert!(Package::open(&vec![b'x'; 70_000], &pinned()).is_err());
}

#[test]
fn the_pinned_list_is_checked() {
    let k = |name: &str| PinnedKey {
        name: name.into(),
        public: [0; 32],
    };
    assert!(PinnedKeys::new(vec![k("a"), k("a")], TARGET).is_none());
    assert!(PinnedKeys::new(vec![k("Bad Name")], TARGET).is_none());
    assert!(PinnedKeys::new((0..9).map(|i| k(&format!("k{i}"))).collect(), TARGET).is_none());
    assert!(PinnedKeys::new(vec![k("a"), k("b")], TARGET).is_some());
    // A pinned key that is not a valid point refuses everything.
    let weak = PinnedKeys::new(
        vec![PinnedKey {
            name: KEY.into(),
            public: [0; 32],
        }],
        TARGET,
    )
    .expect("list");
    let (m, _) = manifest(version(1, 0, 0), 5);
    assert_eq!(
        Package::open(&signed(&m), &weak),
        Err(UpdateError::BadSignature)
    );
}

#[test]
fn downgrades_and_replays_are_refused() {
    let t = Trust {
        installed: version(1, 2, 0),
        high_water: 40,
    };
    let ok = |v: OsVersion, s: u64| t.check(&manifest(v, s).0);
    assert_eq!(ok(version(1, 2, 1), 41), Ok(()));
    assert_eq!(
        ok(version(1, 2, 0), 41),
        Ok(()),
        "a rebuild of the same version"
    );
    assert_eq!(ok(version(2, 0, 0), 1000), Ok(()));
    assert_eq!(ok(version(1, 1, 9), 99), Err(UpdateError::Downgrade));
    assert_eq!(ok(version(0, 9, 9), 99), Err(UpdateError::Downgrade));
    // The same package sent again, or an older genuine one, even if its version looks fine.
    assert_eq!(ok(version(1, 2, 1), 40), Err(UpdateError::Replay));
    assert_eq!(ok(version(1, 3, 0), 12), Err(UpdateError::Replay));
    assert_eq!(ok(version(1, 3, 0), 0), Err(UpdateError::Replay));
}

#[test]
fn committing_only_moves_forward_and_a_rolled_back_slot_keeps_the_counter() {
    let t = Trust {
        installed: version(1, 2, 0),
        high_water: 40,
    };
    let newer = manifest(version(1, 3, 0), 41).0;
    let t2 = t.committed(&newer);
    assert_eq!((t2.installed, t2.high_water), (version(1, 3, 0), 41));
    // Committing something older (it cannot pass `check`, but the arithmetic must not go back).
    let older = manifest(version(1, 0, 0), 3).0;
    assert_eq!(t2.committed(&older), t2);
    // After a rollback the machine runs 1.2.0 again but the counter stays at 41: package 41 again
    // is a replay, package 42 is fine.
    let rolled_back = Trust {
        installed: version(1, 2, 0),
        high_water: t2.high_water,
    };
    assert_eq!(rolled_back.check(&newer), Err(UpdateError::Replay));
    assert_eq!(rolled_back.check(&manifest(version(1, 3, 0), 42).0), Ok(()));
}

#[test]
fn versions_order_and_parse_strictly() {
    assert!(version(1, 10, 0) > version(1, 9, 99));
    assert!(version(2, 0, 0) > version(1, 65535, 65535));
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "01.2.3",
        "1.2.-3",
        "+1.2.3",
        "1.2.3 ",
        "65536.0.0",
        "1..3",
    ] {
        assert_eq!(OsVersion::parse(bad), None, "{bad:?}");
    }
    assert_eq!(OsVersion::parse("0.0.0"), Some(version(0, 0, 0)));
    assert_eq!(version(3, 4, 5).text(), "3.4.5");
}
