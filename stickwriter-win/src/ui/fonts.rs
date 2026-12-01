// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The theme's face, carried inside the program** (decision 578): Windows doesn't have Space Grotesk, so the regular and
//! bold files (OFL, `assets/fonts/space-grotesk/`, in `THIRD_PARTY_LICENSES.md`) are compiled in, registered for this
//! process only (`win/fonts.rs`), and asked for by the theme's own family name, so Slipway looks like the OS.

use theme::Theme;

/// The font files compiled in: Space Grotesk regular and bold (GDI picks the nearer one for each weight).
pub const EMBEDDED: [&[u8]; 2] = [
    include_bytes!("../../../assets/fonts/space-grotesk/SpaceGrotesk-Regular.ttf"),
    include_bytes!("../../../assets/fonts/space-grotesk/SpaceGrotesk-Bold.ttf"),
];

/// The family the window's text asks for: the theme's UI face.
pub fn face(theme: &Theme) -> &str {
    theme.fonts.sans.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `font` names the family `family` in its `name` table (as UTF-16BE, how Windows reads it).
    fn names(font: &[u8], family: &str) -> bool {
        let wanted: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        font.windows(wanted.len()).any(|w| w == wanted.as_slice())
    }

    #[test]
    fn the_embedded_files_are_the_themes_face() {
        let family = face(&theme::DEEP_SEA);
        assert_eq!(family, "Space Grotesk", "the Deep Sea theme's UI face");
        for font in EMBEDDED {
            assert_eq!(&font[..4], &[0, 1, 0, 0], "a TrueType file");
            assert!(
                names(font, family),
                "the file names the family the window asks for"
            );
        }
    }
}
