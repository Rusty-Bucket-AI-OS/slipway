// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! OKLab and OKLCH: known values (Ottosson's reference), an `f64` implementation as the oracle, round
//! trips, and gamut reduction.

use crate::Color;
use crate::oklab::{ONE, Oklab, Oklch};

fn f(v: i32) -> f64 {
    f64::from(v) / f64::from(ONE)
}

fn srgb_to_linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Ottosson's reference conversion in `f64`.
fn reference(c: Color) -> [f64; 3] {
    let (r, g, b) = (
        srgb_to_linear(c.r),
        srgb_to_linear(c.g),
        srgb_to_linear(c.b),
    );
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

fn reference_to_srgb(lab: [f64; 3]) -> [f64; 3] {
    let l = (lab[0] + 0.3963377774 * lab[1] + 0.2158037573 * lab[2]).powi(3);
    let m = (lab[0] - 0.1055613458 * lab[1] - 0.0638541728 * lab[2]).powi(3);
    let s = (lab[0] - 0.0894841775 * lab[1] - 1.2914855480 * lab[2]).powi(3);
    [
        linear_to_srgb(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
        linear_to_srgb(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
        linear_to_srgb(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
    ]
}

fn close(got: f64, want: f64, tolerance: f64, what: &str) {
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: got {got}, want {want}"
    );
}

#[test]
fn the_primaries_white_black_and_gray_have_the_published_values() {
    // (color, L, a, b) from Ottosson's post.
    let known = [
        (Color::rgb(255, 255, 255), 1.0, 0.0, 0.0),
        (Color::rgb(0, 0, 0), 0.0, 0.0, 0.0),
        (Color::rgb(255, 0, 0), 0.627955, 0.224863, 0.125846),
        (Color::rgb(0, 255, 0), 0.866440, -0.233888, 0.179498),
        (Color::rgb(0, 0, 255), 0.452014, -0.032457, -0.311528),
        (Color::rgb(255, 255, 0), 0.967983, -0.071369, 0.198570),
        (Color::rgb(0, 255, 255), 0.905399, -0.149444, -0.039398),
        (Color::rgb(255, 0, 255), 0.701674, 0.274566, -0.169156),
        (Color::rgb(128, 128, 128), 0.599871, 0.0, 0.0),
    ];
    for (color, l, a, b) in known {
        let lab = Oklab::from_color(color);
        close(f(lab.l), l, 2e-4, &format!("{color:?} L"));
        close(f(lab.a), a, 2e-4, &format!("{color:?} a"));
        close(f(lab.b), b, 2e-4, &format!("{color:?} b"));
    }
}

#[test]
fn the_polar_form_of_red_is_the_published_one() {
    let red = Oklab::from_color(Color::rgb(255, 0, 0)).to_oklch();
    close(f(red.c), 0.257683, 3e-4, "red chroma");
    close(f64::from(red.h) / 1000.0, 29.2339, 0.01, "red hue");
    let blue = Oklab::from_color(Color::rgb(0, 0, 255)).to_oklch();
    close(f64::from(blue.h) / 1000.0, 264.052, 0.01, "blue hue");
    let gray = Oklab::from_color(Color::rgb(90, 90, 90)).to_oklch();
    assert!(f(gray.c) < 1e-4, "a gray has no chroma: {gray:?}");
    assert_eq!(gray.h, if gray.c == 0 { 0 } else { gray.h });
}

#[test]
fn every_step_matches_the_floating_point_reference() {
    let mut worst: f64 = 0.0;
    for r in (0..=255u8).step_by(15) {
        for g in (0..=255u8).step_by(15) {
            for b in (0..=255u8).step_by(15) {
                let color = Color::rgb(r, g, b);
                let want = reference(color);
                let got = Oklab::from_color(color);
                for (g, w) in [f(got.l), f(got.a), f(got.b)].into_iter().zip(want) {
                    worst = worst.max((g - w).abs());
                }
            }
        }
    }
    assert!(worst < 3e-4, "the largest difference is {worst}");
}

#[test]
fn a_color_survives_the_round_trip_through_oklab() {
    let mut off_by_one = 0;
    for r in (0..=255u8).step_by(5) {
        for g in (0..=255u8).step_by(5) {
            for b in (0..=255u8).step_by(5) {
                let color = Color::rgb(r, g, b);
                let back = Oklab::from_color(color).to_color();
                let d = [(r, back.r), (g, back.g), (b, back.b)]
                    .iter()
                    .map(|(x, y)| x.abs_diff(*y))
                    .max()
                    .unwrap_or(0);
                assert!(d <= 1, "{color:?} came back as {back:?}");
                off_by_one += usize::from(d == 1);
            }
        }
    }
    // Almost all of them come back exactly.
    assert!(off_by_one < 600, "{off_by_one} of 140608 were one off");
    for v in 0..=255u8 {
        let gray = Color::rgb(v, v, v);
        assert_eq!(Oklab::from_color(gray).to_color(), gray, "gray {v}");
    }
}

#[test]
fn going_back_to_srgb_matches_the_reference() {
    // Take OKLab values inside the gamut and compare with the f64 inverse.
    for l in (5..=95).step_by(10) {
        for a in (-8..=8).step_by(4) {
            for b in (-8..=8).step_by(4) {
                let lab = [
                    f64::from(l) / 100.0,
                    f64::from(a) / 100.0,
                    f64::from(b) / 100.0,
                ];
                let mine = Oklab {
                    l: (lab[0] * f64::from(ONE)) as i32,
                    a: (lab[1] * f64::from(ONE)) as i32,
                    b: (lab[2] * f64::from(ONE)) as i32,
                };
                if !mine.in_gamut() {
                    continue;
                }
                let got = mine.to_color();
                let want = reference_to_srgb(lab);
                for (g, w) in [got.r, got.g, got.b].into_iter().zip(want) {
                    assert!(
                        (f64::from(g) - w * 255.0).abs() <= 1.01,
                        "{lab:?}: {got:?} vs {want:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn polar_and_cartesian_agree_and_the_hue_wraps() {
    for (a, b, hue) in [
        (1.0, 0.0, 0.0),
        (0.0, 1.0, 90.0),
        (-1.0, 0.0, 180.0),
        (0.0, -1.0, 270.0),
        (1.0, 1.0, 45.0),
        (-1.0, -1.0, 225.0),
        (1.0, -1.0, 315.0),
    ] {
        let lab = Oklab {
            l: ONE / 2,
            a: (a * 0.1 * f64::from(ONE)) as i32,
            b: (b * 0.1 * f64::from(ONE)) as i32,
        };
        let lch = lab.to_oklch();
        close(
            f64::from(lch.h) / 1000.0,
            hue,
            0.01,
            &format!("hue of ({a}, {b})"),
        );
        let back = lch.to_oklab();
        assert!(
            (back.a - lab.a).abs() < 1000 && (back.b - lab.b).abs() < 1000,
            "{lab:?} -> {lch:?} -> {back:?}"
        );
    }
    // Every hue in steps of 7 degrees round trips.
    for h in (0..360_000u32).step_by(7_000) {
        let lch = Oklch {
            l: ONE / 2,
            c: ONE / 10,
            h,
        };
        let back = lch.to_oklab().to_oklch();
        let d = (i64::from(back.h) - i64::from(h)).rem_euclid(360_000);
        assert!(d.min(360_000 - d) < 60, "hue {h} came back as {}", back.h);
        assert!((back.c - lch.c).abs() < 2000, "chroma at {h}");
    }
}

#[test]
fn out_of_gamut_colors_lose_chroma_but_keep_lightness_and_hue() {
    // A very light, very saturated blue and a very dark, very saturated yellow do not exist in sRGB.
    for (l, c, h) in [
        (0.95, 0.30, 264_000u32),
        (0.15, 0.25, 100_000),
        (0.5, 0.45, 150_000),
        (0.85, 0.4, 330_000),
    ] {
        let lch = Oklch {
            l: (l * f64::from(ONE)) as i32,
            c: (c * f64::from(ONE)) as i32,
            h,
        };
        assert!(
            !lch.to_oklab().in_gamut(),
            "({l}, {c}, {h}) should be outside"
        );
        let color = lch.to_color();
        let back = Oklab::from_color(color).to_oklch();
        close(f(back.l), l, 0.01, "lightness kept");
        assert!(back.c < lch.c, "chroma reduced");
        if f(back.c) > 0.03 {
            let d = (i64::from(back.h) - i64::from(h)).abs();
            assert!(
                d.min(360_000 - d) < 5_000,
                "hue {h} became {} (8-bit rounding of a dark color moves it a few degrees)",
                back.h
            );
        }
    }
    // The extremes of lightness have no chroma at all.
    assert_eq!(
        Oklch {
            l: ONE,
            c: ONE / 5,
            h: 40_000
        }
        .to_color(),
        Color::rgb(255, 255, 255)
    );
    assert_eq!(
        Oklch {
            l: 0,
            c: ONE / 5,
            h: 40_000
        }
        .to_color(),
        Color::rgb(0, 0, 0)
    );
    assert_eq!(
        Oklch {
            l: ONE * 2,
            c: 0,
            h: 0
        }
        .to_color(),
        Color::rgb(255, 255, 255),
        "lightness is clamped"
    );
}

#[test]
fn in_gamut_colors_are_not_touched_by_the_fitting() {
    for color in [
        Color::rgb(255, 0, 0),
        Color::rgb(0, 255, 0),
        Color::rgb(0, 0, 255),
        Color::rgb(255, 0, 255),
        Color::rgb(12, 200, 99),
    ] {
        assert!(Oklab::from_color(color).in_gamut(), "{color:?}");
    }
}
