// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame glow and the copper glints as theme roles: read from the tokens, defaults when a theme says
//! nothing, bad values skipped and listed, and the built-in themes saying them all.

use super::{from_css, rusty_bucket, unicorn};
use crate::ambient::{Ambient, MAX_BANDS};
use crate::roles::Len;

const PAGE: &str = ":root { --bg-page: #101014; --text-body: #eeeef2; --accent-primary: #4da3ff; }";

fn with(extra: &str) -> crate::Imported {
    from_css(&format!("{PAGE} :root {{ {extra} }}"))
}

#[test]
fn a_theme_that_says_nothing_gets_the_defaults_and_the_report_lists_it() {
    let imported = from_css(PAGE);
    assert_eq!(imported.theme.ambient, Ambient::DEFAULT);
    assert!(imported.report.derived.contains(&"ambient"));
}

#[test]
fn every_token_is_read() {
    let imported = with(
        "--frame-glow-alpha: 40; --glint-alpha: 150; --glint-band-height: 80px; --glint-line-height: 3px; \
         --glint-bands: 2; --glint-sweep-min: 2s; --glint-sweep-max: 5000ms; \
         --glint-line-lift: 10; --glint-frame: 50ms; --glint-rare-min: 30s; --glint-rare-max: 50s; \
         --glint-often-min: 5s; --glint-often-max: 9s; --glint-rotate: 60; --glint-rotate-dpm: -90;",
    );
    let a = imported.theme.ambient;
    assert_eq!((a.glint_rotate_pct, a.glint_rotate_dpm), (60, -90));
    assert_eq!(a.frame_glow_alpha, 40);
    assert_eq!(a.glint_alpha, 150);
    assert_eq!(a.glint_band_h, Len::from_px(80));
    assert_eq!(a.glint_line_h, Len::from_px(3));
    assert_eq!(a.glint_bands, 2);
    assert_eq!(a.glint_sweep_ms, (2_000, 5_000));
    assert_eq!(a.glint_line_lift_pct, 10);
    assert_eq!(a.glint_frame_ms, 50);
    assert_eq!(a.glint_rare_ms, (30_000, 50_000));
    assert_eq!(a.glint_often_ms, (5_000, 9_000));
    assert!(!imported.report.derived.contains(&"ambient"));
}

#[test]
fn zero_is_a_valid_strength_a_theme_may_have_no_glints_or_no_glow() {
    let a = with("--glint-alpha: 0; --frame-glow-alpha: 0;")
        .theme
        .ambient;
    assert_eq!((a.glint_alpha, a.frame_glow_alpha), (0, 0));
}

#[test]
fn values_out_of_range_are_skipped_listed_and_replaced_by_the_default() {
    for bad in [
        "--glint-alpha: 300",
        "--glint-alpha: -1",
        "--glint-alpha: 1.5",
        "--glint-alpha: loud",
        "--glint-bands: 9",
        "--glint-rotate: 101",
        "--glint-rotate: -5",
        "--glint-rotate-dpm: 3601",
        "--glint-rotate-dpm: -3601",
        "--glint-rotate-dpm: 1.5",
        "--glint-bands: 2.5",
        "--glint-band-height: 0px",
        "--glint-band-height: 9999px",
        "--glint-frame: 0ms",
        "--glint-sweep-min: soon",
    ] {
        let imported = with(&format!("{bad};"));
        assert_eq!(
            imported.theme.ambient,
            Ambient::DEFAULT,
            "{bad}: the default stands"
        );
        let name = bad.split(':').next().unwrap();
        assert!(
            imported.report.skipped.iter().any(|s| s.name == name),
            "{bad}: listed as skipped"
        );
    }
}

#[test]
fn the_rotation_odds_may_be_none_or_all_and_the_speed_may_turn_either_way() {
    let a = with("--glint-rotate: 0; --glint-rotate-dpm: 0;")
        .theme
        .ambient;
    assert_eq!((a.glint_rotate_pct, a.glint_rotate_dpm), (0, 0));
    let a = with("--glint-rotate: 100; --glint-rotate-dpm: 3600;")
        .theme
        .ambient;
    assert_eq!((a.glint_rotate_pct, a.glint_rotate_dpm), (100, 3600));
    let a = with("--glint-rotate-dpm: -3600;").theme.ambient;
    assert_eq!(a.glint_rotate_dpm, -3600);
}

#[test]
fn a_longest_below_the_shortest_is_raised_to_it_and_zero_bands_is_one() {
    let a = with("--glint-sweep-min: 6s; --glint-sweep-max: 2s; --glint-bands: 0;")
        .theme
        .ambient;
    assert_eq!(a.glint_sweep_ms, (6_000, 6_000));
    assert_eq!(a.glint_bands, 1);
    let a = with(&format!("--glint-bands: {MAX_BANDS};")).theme.ambient;
    assert_eq!(a.glint_bands, MAX_BANDS);
}

#[test]
fn the_built_in_themes_say_all_of_them_with_the_values_the_glints_always_had() {
    for imported in [unicorn(), rusty_bucket("dark"), rusty_bucket("light")] {
        assert!(
            !imported.report.derived.contains(&"ambient"),
            "a built-in theme says every ambient token"
        );
        assert_eq!(imported.theme.ambient, Ambient::DEFAULT);
    }
    for (_, theme) in crate::BUILT_IN {
        assert_eq!(theme.ambient, Ambient::DEFAULT);
    }
}
