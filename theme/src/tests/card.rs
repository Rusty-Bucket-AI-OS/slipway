// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card width tokens (`card-width-sm`, `-md`, `-lg`): read strictly, defined by every built-in
//! theme, and growing from small to large.

use super::{OS_FONTS, RUSTY_BUCKET_TOKENS, deep_sea_theme, rusty_bucket, unicorn};
use crate::card::{CardWidthError, MAX_PX, MIN_PX};
use crate::roles::Theme;
use crate::{BUILT_IN, CORPORATE_BUILT_IN, DEEP_SEA_BUILT_IN, ImportError, Input, import};

/// A `tokens.json` with only the colors it needs and the three card widths as given.
fn with_widths(sm: &str, md: &str, lg: &str) -> Result<Theme, ImportError> {
    let text = RUSTY_BUCKET_TOKENS.replace("\"520px\"", &std::format!("\"{sm}\""));
    let text = text.replace("\"640px\"", &std::format!("\"{md}\""));
    let text = text.replace("\"720px\"", &std::format!("\"{lg}\""));
    import(&Input {
        tokens: Some(&text),
        fonts: Some(OS_FONTS),
        ..Input::default()
    })
    .map(|imported| imported.theme)
}

#[test]
fn valid_widths_are_read_as_design_pixels() {
    let t = with_widths("480px", "600px", "900px").expect("valid");
    let px = (
        t.shape.card_width_sm.px(),
        t.shape.card_width_md.px(),
        t.shape.card_width_lg.px(),
    );
    assert_eq!(px, (480, 600, 900));
    // Equal widths are allowed (small <= medium <= large), and so are the ends of the range.
    assert!(with_widths("600px", "600px", "600px").is_ok());
    assert!(
        with_widths(
            &std::format!("{MIN_PX}px"),
            "300px",
            &std::format!("{MAX_PX}px")
        )
        .is_ok()
    );
}

#[test]
fn a_width_that_is_missing_keeps_its_default_and_is_listed_as_derived() {
    // The Unicorn Tears folder is read without the new lines: strip them from the stylesheet.
    let css = super::SPACING
        .lines()
        .filter(|line| !line.contains("card-width"))
        .collect::<std::vec::Vec<_>>()
        .join("\n");
    let imported = import(&Input {
        manifest: Some(super::MANIFEST),
        css: &[super::COLORS, &css, super::TYPOGRAPHY, super::FONTS],
        ..Input::default()
    })
    .expect("imports without them");
    let s = imported.theme.shape;
    assert_eq!(
        (
            s.card_width_sm.px(),
            s.card_width_md.px(),
            s.card_width_lg.px()
        ),
        (520, 640, 720)
    );
    assert!(imported.report.derived.contains(&"shape.card_width_sm"));
}

#[test]
fn a_width_that_is_not_a_length_is_refused_and_named() {
    for (bad, which) in [
        (("wide", "640px", "720px"), "--card-width-sm"),
        (("520px", "10 em", "720px"), "--card-width-md"),
        (("520px", "640px", "#ff0000"), "--card-width-lg"),
    ] {
        let err = with_widths(bad.0, bad.1, bad.2).expect_err("refused");
        assert_eq!(
            err,
            ImportError::CardWidth(CardWidthError::NotALength(which)),
            "{bad:?}"
        );
        assert!(err_message(err).contains(&which[2..]), "{bad:?}");
    }
}

fn err_message(error: ImportError) -> &'static str {
    match error {
        ImportError::CardWidth(e) => e.message(),
        _ => "(not a card width error)",
    }
}

#[test]
fn a_width_out_of_range_is_refused() {
    for bad in ["0px", "239px", "1601px", "-520px", "99999px"] {
        assert_eq!(
            with_widths(bad, "640px", "720px").expect_err("refused"),
            ImportError::CardWidth(CardWidthError::OutOfRange("--card-width-sm")),
            "{bad}"
        );
    }
}

#[test]
fn widths_that_do_not_grow_are_refused() {
    for (sm, md, lg) in [
        ("700px", "640px", "720px"),
        ("520px", "800px", "720px"),
        ("900px", "700px", "500px"),
    ] {
        assert_eq!(
            with_widths(sm, md, lg).expect_err("refused"),
            ImportError::CardWidth(CardWidthError::OutOfOrder),
            "{sm} {md} {lg}"
        );
    }
}

#[test]
fn a_lone_small_width_over_the_default_medium_is_out_of_order() {
    // Only the small one is given by this stylesheet; the others are their defaults.
    let css = ":root { --bg-page: #101010; --card-width-sm: 900px; }";
    let result = import(&Input {
        css: &[css],
        ..Input::default()
    });
    assert_eq!(
        result.expect_err("refused"),
        ImportError::CardWidth(CardWidthError::OutOfOrder)
    );
}

#[test]
fn every_built_in_theme_defines_the_widths_in_its_own_source() {
    for imported in [
        rusty_bucket("dark"),
        rusty_bucket("light"),
        deep_sea_theme("dark"),
        deep_sea_theme("light"),
        unicorn(),
    ] {
        for name in [
            "shape.card_width_sm",
            "shape.card_width_md",
            "shape.card_width_lg",
        ] {
            assert!(
                !imported.report.derived.contains(&name),
                "{name} is derived, not defined"
            );
        }
    }
}

#[test]
fn every_built_in_theme_has_widths_in_range_that_grow() {
    let all = BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter());
    for (name, t) in all {
        let s = t.shape;
        let widths = [s.card_width_sm, s.card_width_md, s.card_width_lg];
        for w in widths {
            assert!((MIN_PX..=MAX_PX).contains(&w.px()), "{name}: {w:?}");
        }
        assert!(
            widths[0].0 <= widths[1].0 && widths[1].0 <= widths[2].0,
            "{name}"
        );
    }
}
