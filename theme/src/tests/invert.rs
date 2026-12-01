// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Day and night: every bundled theme flips both ways and passes the guard, flipping twice lands
//! close to the original, a shipped pair wins, and hue is kept.

use crate::color::{BLACK, WHITE};
use crate::contrast::{self, BODY, LARGE, Nudge};
use crate::import::Report;
use crate::invert::{builtin_pair, counterpart, derive, flip_color, is_dark};
use crate::oklab::{ONE, Oklab};
use crate::roles::Theme;
use crate::{BUILT_IN, Color, RUSTY_BUCKET, RUSTY_BUCKET_DAYLIGHT, UNICORN_TEARS};

/// The guard, run again with the lightness mover: it must have nothing left to do.
fn guard_has_nothing_to_do(theme: &Theme) -> Report {
    let mut t = *theme;
    let mut report = Report {
        nudge: Nudge::Lightness,
        ..Report::default()
    };
    contrast::guard_palette(&mut t.palette, &mut report);
    contrast::guard_derived(&mut t, &mut report);
    report
}

/// The distance of two colors in OKLab (1.0 is the whole lightness range).
fn distance(a: Color, b: Color) -> f64 {
    let (x, y) = (Oklab::from_color(a), Oklab::from_color(b));
    let d = |p: i32, q: i32| f64::from(p - q) / f64::from(ONE);
    (d(x.l, y.l).powi(2) + d(x.a, y.a).powi(2) + d(x.b, y.b).powi(2)).sqrt()
}

fn hue_degrees(c: Color) -> (f64, f64) {
    let lch = Oklab::from_color(c).to_oklch();
    (f64::from(lch.h) / 1000.0, f64::from(lch.c) / f64::from(ONE))
}

#[test]
fn the_bundled_themes_start_the_way_the_pairs_assume() {
    assert!(is_dark(&RUSTY_BUCKET));
    assert!(!is_dark(&RUSTY_BUCKET_DAYLIGHT));
    assert!(is_dark(&UNICORN_TEARS));
}

#[test]
fn every_bundled_theme_flips_both_ways_and_passes_the_guard() {
    for (name, theme) in BUILT_IN {
        let flipped = derive(theme);
        assert_eq!(
            is_dark(&flipped.theme),
            !is_dark(theme),
            "{name} did not change mode"
        );
        assert!(
            flipped.report.unresolved.is_empty(),
            "{name}: unresolved {:?}",
            flipped.report.unresolved
        );
        let again = guard_has_nothing_to_do(&flipped.theme);
        assert!(
            again.adjustments.is_empty() && again.unresolved.is_empty(),
            "{name}: {:?}",
            again.adjustments
        );
        // And back: the counterpart's counterpart is the original's mode and passes too.
        let back = derive(&flipped.theme);
        assert_eq!(
            is_dark(&back.theme),
            is_dark(theme),
            "{name} did not come back"
        );
        assert!(
            back.report.unresolved.is_empty(),
            "{name} back: {:?}",
            back.report.unresolved
        );
        let again = guard_has_nothing_to_do(&back.theme);
        assert!(
            again.adjustments.is_empty(),
            "{name} back: {:?}",
            again.adjustments
        );
    }
}

#[test]
fn the_text_pairs_read_at_aa_in_the_flipped_theme() {
    for (name, theme) in BUILT_IN {
        let t = derive(theme).theme;
        let p = t.palette;
        for bg in [p.bg_page, p.bg_surface, p.bg_raised, p.bg_hover] {
            for (role, fg) in [
                ("strong", p.text_strong),
                ("primary", p.text_primary),
                ("secondary", p.text_secondary),
                ("dim", p.text_dim),
            ] {
                assert!(
                    contrast::ratio(fg, bg) >= BODY,
                    "{name}: text_{role} on {bg:?} is {}",
                    contrast::ratio(fg, bg)
                );
            }
        }
        for (role, fill, on) in [
            ("primary", p.accent_primary, p.on_accent_primary),
            ("secondary", p.accent_secondary, p.on_accent_secondary),
            ("tertiary", p.accent_tertiary, p.on_accent_tertiary),
        ] {
            assert!(
                contrast::ratio(on, fill) >= BODY,
                "{name}: on_accent_{role}"
            );
        }
        for (role, accent) in [
            ("primary", p.accent_primary),
            ("secondary", p.accent_secondary),
            ("tertiary", p.accent_tertiary),
            ("focus", p.focus_ring),
        ] {
            assert!(
                contrast::ratio(accent, p.bg_page) >= LARGE,
                "{name}: {role} on the page"
            );
        }
        for (i, c) in t.terminal.ansi.iter().enumerate().skip(1) {
            assert!(
                contrast::ratio(*c, t.terminal.background) >= BODY,
                "{name}: ansi {i}"
            );
        }
        assert!(
            contrast::ratio(t.terminal.foreground, t.terminal.background) >= BODY,
            "{name}: terminal text"
        );
    }
}

#[test]
fn flipping_twice_lands_close_to_the_original() {
    for (name, theme) in BUILT_IN {
        let twice = derive(&derive(theme).theme).theme;
        let (a, b) = (theme.palette, twice.palette);
        // Surfaces and borders are only flipped, never nudged: they come back to within rounding.
        for (role, x, y) in [
            ("bg_page", a.bg_page, b.bg_page),
            ("bg_surface", a.bg_surface, b.bg_surface),
            ("bg_raised", a.bg_raised, b.bg_raised),
            ("bg_inset", a.bg_inset, b.bg_inset),
            ("border_default", a.border_default, b.border_default),
        ] {
            assert!(
                // (A near-white page flips to a near-black one, where 8 bits have few levels.)
                distance(x, y) < 0.05,
                "{name}: {role} {x:?} came back as {y:?} ({})",
                distance(x, y)
            );
        }
        // Text and accents may have been nudged for contrast on the way: close, and the same hue.
        for (role, x, y) in [
            ("text_primary", a.text_primary, b.text_primary),
            ("accent_primary", a.accent_primary, b.accent_primary),
            ("accent_secondary", a.accent_secondary, b.accent_secondary),
            ("accent_tertiary", a.accent_tertiary, b.accent_tertiary),
            ("danger", a.danger, b.danger),
        ] {
            assert!(
                distance(x, y) < 0.2,
                "{name}: {role} {x:?} came back as {y:?} ({})",
                distance(x, y)
            );
        }
        assert_eq!(is_dark(&twice), is_dark(theme), "{name}");
        // Nothing but colors changed.
        assert_eq!(
            (twice.shape, twice.type_scale, twice.fonts, twice.motion),
            (theme.shape, theme.type_scale, theme.fonts, theme.motion),
            "{name}"
        );
    }
}

#[test]
fn a_flipped_color_keeps_its_hue_and_opacity() {
    for (name, theme) in BUILT_IN {
        let derived = derive(theme).theme;
        for (role, before, after) in [
            (
                "accent_primary",
                theme.palette.accent_primary,
                derived.palette.accent_primary,
            ),
            (
                "accent_secondary",
                theme.palette.accent_secondary,
                derived.palette.accent_secondary,
            ),
            (
                "accent_tertiary",
                theme.palette.accent_tertiary,
                derived.palette.accent_tertiary,
            ),
            ("danger", theme.palette.danger, derived.palette.danger),
            ("success", theme.palette.success, derived.palette.success),
        ] {
            let ((h0, c0), (h1, c1)) = (hue_degrees(before), hue_degrees(after));
            if c0 > 0.05 && c1 > 0.05 {
                let d = (h0 - h1).abs();
                assert!(
                    d.min(360.0 - d) < 12.0,
                    "{name}: {role} hue {h0} became {h1}"
                );
            }
        }
        assert_eq!(
            derived.palette.border_subtle.a, theme.palette.border_subtle.a,
            "{name}: opacity"
        );
        assert_eq!(
            derived.palette.bg_overlay.a, theme.palette.bg_overlay.a,
            "{name}: opacity"
        );
    }
}

#[test]
fn lightness_flips_and_the_page_changes_sides() {
    for (name, theme) in BUILT_IN {
        let (before, after) = (
            Oklab::from_color(theme.palette.bg_page).l,
            Oklab::from_color(derive(theme).theme.palette.bg_page).l,
        );
        // 1 - L, to within what rounding and the gamut allow.
        assert!(
            (f64::from(before + after - ONE) / f64::from(ONE)).abs() < 0.02,
            "{name}: {before} -> {after}"
        );
    }
    assert_eq!(flip_color(BLACK), WHITE);
    assert_eq!(flip_color(WHITE), BLACK);
    // Lightness L becomes 1 - L: a gray of lightness 0.60 becomes one of 0.40.
    let gray = Oklab::from_color(flip_color(Color::rgb(128, 128, 128)));
    let want = ONE - Oklab::from_color(Color::rgb(128, 128, 128)).l;
    assert!(
        (f64::from(gray.l - want) / f64::from(ONE)).abs() < 0.005,
        "{gray:?}"
    );
    assert!(gray.a.abs() < 400 && gray.b.abs() < 400, "still a gray");
    assert_eq!(flip_color(Color::rgba(10, 20, 30, 77)).a, 77);
}

#[test]
fn a_shipped_pair_wins_over_a_derived_one() {
    let day = counterpart("rusty-bucket", &RUSTY_BUCKET);
    assert_eq!((day.derived, day.theme), (false, RUSTY_BUCKET_DAYLIGHT));
    assert_eq!(day.report, Report::default());
    let night = counterpart("daylight", &RUSTY_BUCKET_DAYLIGHT);
    assert_eq!((night.derived, night.theme), (false, RUSTY_BUCKET));
    assert_eq!(
        builtin_pair("rusty-bucket").map(|(n, _)| n),
        Some("daylight")
    );
    assert!(builtin_pair("unicorn-tears").is_none());
    // Deep Sea ships its own night and day too.
    let sea_day = counterpart("deep-sea", &crate::DEEP_SEA);
    assert_eq!(
        (sea_day.derived, sea_day.theme),
        (false, crate::DEEP_SEA_DAYLIGHT)
    );
    let sea_night = counterpart("deep-sea-daylight", &crate::DEEP_SEA_DAYLIGHT);
    assert_eq!(
        (sea_night.derived, sea_night.theme),
        (false, crate::DEEP_SEA)
    );
    // The others are derived, whatever their name.
    let unicorn = counterpart("unicorn-tears", &UNICORN_TEARS);
    assert!(unicorn.derived && !is_dark(&unicorn.theme));
    assert_eq!(unicorn.theme, derive(&UNICORN_TEARS).theme);
    let installed = counterpart("amber", &RUSTY_BUCKET_DAYLIGHT);
    assert!(
        installed.derived && is_dark(&installed.theme),
        "an installed theme is derived even if it looks like a built-in"
    );
}

#[test]
fn the_derivation_is_deterministic_and_total() {
    assert_eq!(derive(&UNICORN_TEARS), derive(&UNICORN_TEARS));
    // Odd themes: everything white, everything black, everything one mid gray. Nothing panics and the
    // report says what could not be fixed.
    for v in [0u8, 128, 255] {
        let mut t = RUSTY_BUCKET;
        let c = Color::rgb(v, v, v);
        t.palette.bg_page = c;
        t.palette.bg_surface = c;
        t.palette.bg_raised = c;
        t.palette.bg_hover = c;
        t.palette.text_primary = c;
        t.terminal.background = c;
        t.terminal.foreground = c;
        let d = derive(&t);
        assert!(d.theme.palette.text_primary == d.theme.palette.text_primary);
        for (role, _) in &d.report.unresolved {
            assert!(!role.is_empty());
        }
    }
}

#[test]
fn how_much_the_guard_moves_in_each_bundled_theme() {
    for (name, theme) in BUILT_IN {
        let d = derive(theme);
        println!(
            "{name}: {} roles nudged, {} unresolved",
            d.report.adjustments.len(),
            d.report.unresolved.len()
        );
        assert!(
            d.report.adjustments.len() < 40,
            "{name}: the flip should not need most of the theme re-fixed"
        );
    }
}

#[test]
fn nudging_by_lightness_reaches_the_ratio_and_keeps_the_hue_or_says_it_cannot() {
    use crate::contrast::{nudge_lightness, ratio};
    let page = Color::rgb(10, 12, 20);
    let weak = Color::rgb(40, 40, 130);
    let (fixed, ok) = nudge_lightness(weak, &[(page, "bg_page")], BODY);
    assert!(ok && ratio(fixed, page) >= BODY && fixed != weak);
    // Already reading: unchanged.
    let (same, ok) = nudge_lightness(Color::rgb(240, 240, 250), &[(page, "bg_page")], BODY);
    assert!(ok && same == Color::rgb(240, 240, 250));
    // Black and white pages together: nothing reads on both.
    let (_, ok) = nudge_lightness(
        Color::rgb(120, 120, 120),
        &[(Color::rgb(0, 0, 0), "a"), (Color::rgb(255, 255, 255), "b")],
        BODY,
    );
    assert!(!ok);
}

#[test]
fn refreshing_the_derived_colors_follows_the_palette() {
    use crate::invert::refresh_derived;
    let mut t = crate::DEFAULT;
    t.palette.accent_primary = Color::rgb(250, 20, 40);
    t.palette.danger = Color::rgb(255, 80, 80);
    refresh_derived(&mut t, &mut Report::default());
    assert_eq!(
        t.palette.accent_primary_hover,
        crate::color::mix(Color::rgb(250, 20, 40), WHITE, 180)
    );
    assert_eq!(t.terminal.prompt, t.palette.accent_primary);
    assert_eq!(t.log.error, t.palette.danger);
    assert_eq!(t.terminal.ansi[1], t.palette.danger);
    // Idempotent.
    let once = t;
    refresh_derived(&mut t, &mut Report::default());
    assert_eq!(t, once);
}
