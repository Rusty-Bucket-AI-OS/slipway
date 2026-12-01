// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Streaming the components through the hash and size checks.

mod common;

use common::{manifest, version};
use rb_update::error::UpdateError;
use rb_update::stream::{PackageVerifier, digests_equal};

/// A small, seeded generator (xorshift64*), so chunk sizes are random and replayable.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % limit.max(1) as u64) as usize
    }
}

#[test]
fn the_whole_package_streams_in_any_chunking() {
    let (m, parts) = manifest(version(1, 0, 0), 2);
    let mut rng = Rng(0x5eed_0010);
    for max in [1, 7, 4096, 100_000] {
        let mut v = PackageVerifier::new(&m);
        for (c, data) in m.components.iter().zip(&parts) {
            assert_eq!(
                v.next_component().map(|n| n.name.as_str()),
                Some(c.name.as_str())
            );
            let mut s = v.begin(&c.name).expect("begin");
            let mut at = 0;
            while at < data.len() {
                let n = (1 + rng.below(max)).min(data.len() - at);
                s.update(&data[at..at + n]).expect("update");
                at += n;
            }
            s.finish().expect("finish");
        }
        assert!(v.next_component().is_none());
        assert_eq!(v.finish(), Ok(()));
    }
}

#[test]
fn a_changed_byte_a_short_component_and_a_long_one_are_all_caught() {
    let (m, parts) = manifest(version(1, 0, 0), 2);
    // Every kind of damage to the first component: one flipped bit in the first, the middle and the
    // last byte, cut short, longer.
    for at in [0, parts[0].len() / 2, parts[0].len() - 1] {
        let mut bad = parts[0].clone();
        bad[at] ^= 1;
        let mut v = PackageVerifier::new(&m);
        let mut s = v.begin("kernel").expect("begin");
        s.update(&bad).expect("update");
        assert_eq!(s.finish(), Err(UpdateError::HashMismatch), "byte {at}");
    }
    let mut v = PackageVerifier::new(&m);
    let mut s = v.begin("kernel").expect("begin");
    s.update(&parts[0][..4999]).expect("update");
    assert_eq!(s.finish(), Err(UpdateError::TooShort));
    let mut v = PackageVerifier::new(&m);
    let mut s = v.begin("kernel").expect("begin");
    s.update(&parts[0]).expect("update");
    assert_eq!(
        s.update(&[0]),
        Err(UpdateError::TooLong),
        "refused as it arrives, before the end"
    );
    // Nothing at all.
    let mut v = PackageVerifier::new(&m);
    assert_eq!(
        v.begin("kernel").expect("begin").finish(),
        Err(UpdateError::TooShort)
    );
}

#[test]
fn components_must_come_in_order_once_each_and_all_of_them() {
    let (m, parts) = manifest(version(1, 0, 0), 2);
    let mut v = PackageVerifier::new(&m);
    assert!(matches!(
        v.begin("wasm-apps"),
        Err(UpdateError::UnexpectedComponent)
    ));
    assert!(matches!(
        v.begin("other"),
        Err(UpdateError::UnexpectedComponent)
    ));
    let mut s = v.begin("kernel").expect("begin");
    s.update(&parts[0]).expect("update");
    s.finish().expect("finish");
    assert!(
        matches!(v.begin("kernel"), Err(UpdateError::UnexpectedComponent)),
        "not twice"
    );
    assert_eq!(v.finish(), Err(UpdateError::Incomplete));
    // A component that failed does not count as done.
    let mut v = PackageVerifier::new(&m);
    let mut s = v.begin("kernel").expect("begin");
    s.update(&parts[1]).expect("update (wrong bytes)");
    assert!(s.finish().is_err());
    assert_eq!(v.next_component().map(|c| c.name.as_str()), Some("kernel"));
    assert_eq!(v.finish(), Err(UpdateError::Incomplete));
}

#[test]
fn digests_compare_exactly() {
    let a = [5u8; 32];
    let mut b = a;
    assert!(digests_equal(&a, &b));
    for i in 0..32 {
        b = a;
        b[i] ^= 0x80;
        assert!(!digests_equal(&a, &b));
    }
}
