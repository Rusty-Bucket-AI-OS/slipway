// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The integer color math: the sRGB table, luminance, contrast, mixing.

use crate::color::*;

fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[test]
fn the_srgb_table_matches_the_real_curve_for_every_value() {
    for value in 0..=255u8 {
        let exact = linear(value) * ONE as f64;
        let table = f64::from(SRGB_TO_LINEAR[usize::from(value)]);
        assert!((table - exact).abs() <= 0.5, "{value}: {table} vs {exact}");
    }
    assert_eq!(SRGB_TO_LINEAR[0], 0);
    assert_eq!(u64::from(SRGB_TO_LINEAR[255]), ONE);
    assert!(
        SRGB_TO_LINEAR.windows(2).all(|w| w[0] < w[1]),
        "strictly increasing"
    );
}

#[test]
fn luminance_and_contrast_match_known_wcag_values() {
    assert_eq!(luminance(BLACK), 0);
    assert_eq!(luminance(WHITE), ONE);
    assert_eq!(contrast_x100(BLACK, WHITE), 2100, "21:1");
    assert_eq!(contrast_x100(WHITE, BLACK), 2100, "symmetric");
    assert_eq!(contrast_x100(WHITE, WHITE), 100, "1:1");
    // #767676 on white is the classic 4.54:1.
    let gray = Color::from_hex(0x767676);
    assert_eq!(contrast_x100(gray, WHITE), 454);
    // #777777 on white is just under 4.5:1.
    assert_eq!(contrast_x100(Color::from_hex(0x777777), WHITE), 447);
    // Compare against f64 across a spread of colors: within 0.02 of the ratio.
    for hex in [
        0x07060d, 0xffeffb, 0xc9bdda, 0x9a8cb0, 0xff2bd6, 0x19e3ff, 0x9d4eff, 0x4dff5a, 0x808080,
    ] {
        for other in [0x000000, 0xffffff, 0x120c1f, 0x6d6088] {
            let (a, b) = (Color::from_hex(hex), Color::from_hex(other));
            let y = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
            let (hi, lo) = (y(a).max(y(b)), y(a).min(y(b)));
            let exact = (hi + 0.05) / (lo + 0.05) * 100.0;
            let got = f64::from(contrast_x100(a, b));
            assert!(
                (got - exact).abs() < 1.0,
                "{hex:06x} on {other:06x}: {got} vs {exact}"
            );
        }
    }
}

#[test]
fn opacity_is_ignored_by_luminance_and_applied_by_flatten() {
    assert_eq!(luminance(Color::rgba(255, 255, 255, 0)), ONE);
    let seen = flatten(Color::rgba(255, 255, 255, 128), BLACK);
    assert_eq!(seen, Color::rgb(128, 128, 128));
    assert_eq!(
        flatten(Color::rgba(10, 20, 30, 255), WHITE),
        Color::rgb(10, 20, 30)
    );
    assert_eq!(flatten(Color::rgba(10, 20, 30, 0), WHITE), WHITE);
}

#[test]
fn mixing_is_exact_at_the_ends_and_rounded_between() {
    let (a, b) = (Color::rgba(0, 100, 255, 0), Color::rgba(255, 100, 0, 255));
    assert_eq!(mix(a, b, 0), a);
    assert_eq!(mix(a, b, 1000), b);
    assert_eq!(mix(a, b, 500), Color::rgba(128, 100, 128, 128));
    assert_eq!(mix(a, b, 5000), b, "clamped");
    assert_eq!(Color::from_hex(0x112233).pixel(), 0x112233);
    assert_eq!(Color::rgba(1, 2, 3, 4).opaque(), Color::rgb(1, 2, 3));
    assert_eq!(
        format!("{:?}", Color::rgba(7, 6, 13, 255)),
        "Color::rgba(7, 6, 13, 255)"
    );
}
