// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Host tests of the theme engine, on the real vendored design system and on hostile
//! input: parsing (JSON, CSS), `var()`, values, color math, mapping, derivation, the
//! contrast guard, limits, and the generated default theme.

mod ambient;
mod card;
mod color_math;
mod control;
mod corporate;
mod css_parse;
mod deep_sea;
mod generated;
mod guard;
mod hostile;
mod invert;
mod json_parse;
mod mapping;
mod oklab;
mod prompt_crab;
mod rusty_palette;
mod schedule;
mod sun;
mod tokens_json;
mod ui_contrast;
mod values;
mod vars;

use crate::{Imported, Input, import};

pub(crate) const MANIFEST: &str =
    include_str!("../../assets/themes/unicorn-tears/_ds_manifest.json");
pub(crate) const COLORS: &str = include_str!("../../assets/themes/unicorn-tears/tokens/colors.css");
pub(crate) const SPACING: &str =
    include_str!("../../assets/themes/unicorn-tears/tokens/spacing.css");
pub(crate) const TYPOGRAPHY: &str =
    include_str!("../../assets/themes/unicorn-tears/tokens/typography.css");
pub(crate) const FONTS: &str = include_str!("../../assets/themes/unicorn-tears/tokens/fonts.css");

/// The vendored Unicorn Tears design system, imported (manifest and CSS).
pub(crate) fn unicorn() -> Imported {
    import(&Input {
        manifest: Some(MANIFEST),
        css: &[COLORS, SPACING, TYPOGRAPHY, FONTS],
        ..Input::default()
    })
    .expect("the vendored design system imports")
}

pub(crate) const RUSTY_BUCKET_TOKENS: &str =
    include_str!("../../assets/themes/rusty-bucket/tokens.json");

/// The faces the OS embeds, as `gen-theme` names them.
pub(crate) const OS_FONTS: [&str; 3] = ["Anton", "Space Grotesk", "JetBrains Mono"];

/// The vendored Rusty Bucket design system (`tokens.json`), one theme of it, imported.
pub(crate) fn rusty_bucket(variant: &str) -> Imported {
    import(&Input {
        tokens: Some(RUSTY_BUCKET_TOKENS),
        variant: Some(variant),
        fonts: Some(OS_FONTS),
        ..Input::default()
    })
    .expect("the vendored design system imports")
}

/// The vendored Deep Sea design system, one theme of it, imported.
pub(crate) fn deep_sea_theme(variant: &str) -> Imported {
    import(&Input {
        tokens: Some(include_str!("../../assets/themes/deep-sea/tokens.json")),
        variant: Some(variant),
        fonts: Some(OS_FONTS),
        ..Input::default()
    })
    .expect("the vendored design system imports")
}

/// The corporate theme's faces, as `gen-theme` names them: Inter for display and body text.
pub(crate) const CORPORATE_FONTS: [&str; 3] = ["Inter", "Inter", "JetBrains Mono"];

/// The corporate theme package (`assets/themes/corporate/`), one theme of it, imported.
pub(crate) fn corporate_theme(variant: &str) -> Imported {
    import(&Input {
        tokens: Some(include_str!("../../assets/themes/corporate/tokens.json")),
        variant: Some(variant),
        fonts: Some(CORPORATE_FONTS),
        ..Input::default()
    })
    .expect("the corporate theme imports")
}

/// Imports a stylesheet alone.
pub(crate) fn from_css(css: &str) -> Imported {
    import(&Input {
        manifest: None,
        css: &[css],
        ..Input::default()
    })
    .expect("a usable stylesheet")
}
