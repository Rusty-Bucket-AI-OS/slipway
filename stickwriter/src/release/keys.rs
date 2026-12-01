// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The release key**: the public half of the Rusty Bucket release key, from `assets/keys/release-publisher.pub` (its one
//! line that isn't empty or a `#` note, 64 hexadecimal digits), pinned under the name releases are signed with. The OS reads
//! the same file the same way (`kernel/src/drydock/keys.rs`); the stick writer can't depend on the kernel, so this small
//! reader is its own.

use rb_update::package::{PinnedKey, PinnedKeys};
use rb_update::target::{Arch, Edition, Target};

use super::ReleaseError;

/// The name the release key signs under (`key rusty-bucket-release-1` in the envelope).
pub const RELEASE_KEY_NAME: &str = "rusty-bucket-release-1";

/// What the stick writer writes: Rusty Bucket releases for x86-64. The same key signs every edition's releases, so a
/// package or index for another edition or architecture is refused when it is opened (AUD-2026-11-15-175).
pub const RELEASE_TARGET: Target = Target::new(Edition::RustyBucket, Arch::X86_64);

const RELEASE_KEY_FILE: &str = include_str!("../../../assets/keys/release-publisher.pub");

/// The pinned keys a release must be signed with: the release key alone.
///
/// # Errors
/// [`ReleaseError::NoReleaseKey`] when the file has no key line, [`ReleaseError::BadReleaseKey`] when it isn't 64
/// hexadecimal digits.
pub fn release_keys() -> Result<PinnedKeys, ReleaseError> {
    let public = parse_key_file(RELEASE_KEY_FILE)?;
    PinnedKeys::new(
        vec![PinnedKey {
            name: RELEASE_KEY_NAME.into(),
            public,
        }],
        RELEASE_TARGET,
    )
    .ok_or(ReleaseError::NoReleaseKey)
}

/// The key in a key file's text: the first line that isn't empty or a note.
fn parse_key_file(text: &str) -> Result<[u8; 32], ReleaseError> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or(ReleaseError::NoReleaseKey)?;
    unhex32(line).ok_or(ReleaseError::BadReleaseKey)
}

/// Exactly 64 hexadecimal digits (either case), as 32 bytes.
fn unhex32(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let digit = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks(2)) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "169e91468fbc22e1f9f399c16ed18b8a422bb69e2f9a1a8f344f981641e548fb";

    #[test]
    fn the_key_line_is_found_among_notes() {
        let file = format!("# a note\n\n   \n# another\n  {KEY}  \n");
        let key = parse_key_file(&file).expect("a key");
        assert_eq!(key[0], 0x16);
        assert_eq!(key[31], 0xfb);
        assert_eq!(parse_key_file(&KEY.to_uppercase()), Ok(key), "either case");
    }

    #[test]
    fn notes_only_means_no_key() {
        assert_eq!(
            parse_key_file("# only notes\n#\n\n"),
            Err(ReleaseError::NoReleaseKey)
        );
        assert_eq!(parse_key_file(""), Err(ReleaseError::NoReleaseKey));
    }

    #[test]
    fn bad_hex_is_refused() {
        let short = &KEY[..62];
        let long = format!("{KEY}00");
        let not_hex = format!("{}zz", &KEY[..62]);
        let plus = format!("+{}", &KEY[1..]);
        for bad in [short, long.as_str(), not_hex.as_str(), plus.as_str()] {
            assert_eq!(
                parse_key_file(bad),
                Err(ReleaseError::BadReleaseKey),
                "{bad}"
            );
        }
    }
}
