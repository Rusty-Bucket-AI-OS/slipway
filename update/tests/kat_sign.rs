// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Known answers for the update package and index envelopes from a fixed TEST seed (RFC 8032 TEST 1, a published
//! test key): Ed25519 is deterministic, so each signed envelope is fixed bytes.
//!
//! `rb-update` was already on `ed25519-dalek` 3 before the dalek 3.x move (RUSTSEC-2026-0620), so these are
//! regression pins of today's bytes, not evidence across library versions.

use rb_update::index::SignedIndex;
use rb_update::package::Package;

const SEED: [u8; 32] = [
    0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c, 0xc4,
    0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae, 0x7f, 0x60,
];
const PACKAGE: &str = "72622d7570646174652d7061636b61676520310a6b6579206b61740a7369676e61747572652032316434366631333263363334356661626433616562303830333962313630323263643238656166366161616238616531383739343839393533346466376131643231333038353434393831636135333863373439366538653261386338396232613335623465366465303338316236366266663638643434613538636530310a0a6d616e6966657374206b61740a";
const INDEX: &str = "72622d7570646174652d696e6465782d7061636b61676520310a6b6579206b61740a7369676e61747572652035313532663262363136373730333335346637653531626239373630633436313032393938653233353735313230373164646330616561363434646366303337646430366264393730303430616435393732393636663438383134616161623265306364646663333431623535663531623931373266626365373139366230630a0a696e646578206b61740a";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn a_signed_package_envelope_is_the_known_bytes() {
    assert_eq!(
        hex(&Package::public_key(&SEED)),
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    );
    assert_eq!(
        hex(&Package::sign(b"manifest kat\n", "kat", &SEED)),
        PACKAGE
    );
}

#[test]
fn a_signed_index_envelope_is_the_known_bytes() {
    assert_eq!(hex(&SignedIndex::sign(b"index kat\n", "kat", &SEED)), INDEX);
}
