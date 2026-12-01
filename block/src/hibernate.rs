// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A hibernated Linux** (AUD-2026-11-14-03, decision 601). When Linux hibernates to a swap partition, it writes its saved memory there
//! and puts a signature in place of the swap area's own `SWAPSPACE2` at the end of the swap header's first page: `S1SUSPEND` (the kernel's
//! own hibernation), `S2SUSPEND` (its compressed form), `ULSUSPEND` (uswsusp) or `LINHIB0001` (old uswsusp). Its file systems are still
//! mounted in that saved memory: an ext4 or btrfs volume written now is written over again when it resumes. So, while any of these is
//! found, the machine's Linux volumes are mounted read-only (the kernel's mount layer, `Hold::Hibernated`).
//!
//! This module is the pure part: where the signature is and which words are one. The kernel reads the bytes.

/// Where the signature sits from the start of the partition: the last 10 bytes of the swap header's first 4 KiB page (Linux's
/// `swsusp_header.sig`, at `PAGE_SIZE - 10`).
pub const SIGNATURE_AT: u64 = 4096 - 10;

/// How many bytes the signature takes.
pub const SIGNATURE_LEN: usize = 10;

/// The words a hibernated Linux leaves at [`SIGNATURE_AT`].
pub const SIGNATURES: [&[u8]; 4] = [b"S1SUSPEND", b"S2SUSPEND", b"ULSUSPEND", b"LINHIB0001"];

/// Whether the 10 bytes read at [`SIGNATURE_AT`] are a hibernated Linux's signature (an ordinary swap area's `SWAPSPACE2`, or anything else,
/// is not).
pub fn is_hibernated(tail: &[u8]) -> bool {
    SIGNATURES.iter().any(|sig| tail.starts_with(sig))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tail(word: &[u8]) -> [u8; SIGNATURE_LEN] {
        let mut out = [0u8; SIGNATURE_LEN];
        out[..word.len()].copy_from_slice(word);
        out
    }

    #[test]
    fn every_hibernation_signature_is_found() {
        for sig in SIGNATURES {
            assert!(is_hibernated(&tail(sig)), "{sig:?}");
        }
    }

    #[test]
    fn forced_failure_an_ordinary_swap_area_or_other_bytes_are_not_hibernated() {
        for word in [
            &b"SWAPSPACE2"[..],
            b"SWAP-SPACE",
            b"",
            b"S1SUSPEN",
            b"\0\0\0\0",
        ] {
            assert!(!is_hibernated(&tail(word)), "{word:?}");
        }
        assert!(!is_hibernated(b"S1"), "a short read is not a signature");
    }

    #[test]
    fn the_signature_sits_at_the_end_of_the_first_page() {
        assert_eq!(SIGNATURE_AT + SIGNATURE_LEN as u64, 4096);
    }
}
