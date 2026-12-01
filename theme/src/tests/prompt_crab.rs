// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The prompt's crab is pure red, `#ff0000`, in every theme and mode (hardware run 2026-10-30, TM2: it looked pinkish).

use crate::generated::{BUILT_IN, CORPORATE_BUILT_IN, DEEP_SEA_BUILT_IN};
use crate::invert::derive;
use crate::roles::CRAB_RED;

#[test]
fn the_crab_is_pure_red_in_every_built_in_theme_and_its_other_mode() {
    assert_eq!(
        (CRAB_RED.r, CRAB_RED.g, CRAB_RED.b, CRAB_RED.a),
        (0xff, 0, 0, 0xff)
    );
    let themes = BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter());
    let mut seen = 0;
    for (name, theme) in themes {
        assert_eq!(theme.terminal.prompt_crab, CRAB_RED, "{name}");
        // (A theme's derived day or night, the theme editor's auto-invert, keeps the crab red too.)
        let other = derive(theme).theme;
        assert_eq!(other.terminal.prompt_crab, CRAB_RED, "{name}, derived");
        seen += 1;
    }
    assert_eq!(seen, 7, "every built-in theme, dark and light");
}

#[test]
fn a_theme_without_the_token_gets_the_crab_red() {
    // (Unicorn Tears' design system has no `prompt-crab`: the importer's fallback is the same red.)
    assert_eq!(crate::UNICORN_TEARS.terminal.prompt_crab, CRAB_RED);
}
