// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! OKLab and OKLCH (Björn Ottosson's perceptual color space) in integer math: the conversions
//! that the day and night themes ([`crate::invert`]) flip lightness in.
//!
//! Like the rest of this crate it uses **no floating point**. Values are fixed point with 24
//! fractional bits ([`ONE`] is 1.0), the sRGB curve is the table in [`crate::color`] (decoding
//! is a lookup, encoding a search of it), cube roots are exact integer roots, and hue is found
//! and applied with a CORDIC. The tests check every step against an `f64` implementation.
//!
//! - [`Oklab`]: lightness `l` (0 black to 1 white) and the two color axes `a` and `b`.
//! - [`Oklch`]: the same as lightness, [`chroma`](Oklch::c) and [`hue`](Oklch::h) in thousandths
//!   of a degree.
//! - [`Oklab::to_color`] puts a color back into sRGB, **reducing its chroma** (never its hue or
//!   lightness) until it fits the sRGB gamut.

use crate::color::{Color, ONE as ONE_U64, SRGB_TO_LINEAR};

/// 1.0 in the fixed point of the values here (24 fractional bits, as the sRGB table).
pub const ONE: i32 = ONE_U64 as i32;

/// Linear sRGB to the cone responses (LMS), each times 2^24.
const TO_LMS: [[i64; 3]; 3] = [
    [6915929, 8998167, 863121],
    [3555151, 11420243, 1801822],
    [1481469, 4726458, 10569289],
];
/// The cube roots of the cone responses to OKLab.
const TO_LAB: [[i64; 3]; 3] = [
    [3530836, 13314697, -68318],
    [33185308, -40745016, 7559708],
    [434598, 13132731, -13567328],
];
/// OKLab back to the cube roots of the cone responses.
const FROM_LAB: [[i64; 3]; 3] = [
    [16777216, 6649445, 3620586],
    [16777216, -1771025, -1071295],
    [16777216, -1501295, -21667532],
];
/// The cone responses back to linear sRGB.
const TO_RGB: [[i64; 3]; 3] = [
    [68396375, -55494192, 3875032],
    [-21280858, 43784464, -5726389],
    [-70399, -11801406, 28649021],
];

/// `atan(2^-i)` in millionths of a degree, for the CORDIC.
const ATAN: [i64; 24] = [
    45000000, 26565051, 14036243, 7125016, 3576334, 1789911, 895174, 447614, 223811, 111906, 55953,
    27976, 13988, 6994, 3497, 1749, 874, 437, 219, 109, 55, 27, 14, 7,
];
/// The CORDIC's gain, inverted, times 2^24 (0.60725...).
const CORDIC_K: i64 = 10188014;

/// A color in OKLab: perceptual lightness and two opponent axes, each times 2^24.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oklab {
    /// Lightness: 0 is black, [`ONE`] is white.
    pub l: i32,
    /// Green (negative) to red (positive).
    pub a: i32,
    /// Blue (negative) to yellow (positive).
    pub b: i32,
}

/// A color in OKLCH: OKLab in polar form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oklch {
    /// Lightness, as in [`Oklab`].
    pub l: i32,
    /// Chroma, times 2^24: how far from gray (up to about 0.32 in sRGB).
    pub c: i32,
    /// Hue in thousandths of a degree, 0 to 359 999 (0 is magenta-red, 90 000 yellow-green, ...).
    pub h: u32,
}

/// `(m * v) >> 24`, row by row.
fn mul(m: &[[i64; 3]; 3], v: [i64; 3]) -> [i64; 3] {
    let row = |r: &[i64; 3]| (r[0] * v[0] + r[1] * v[1] + r[2] * v[2]) >> 24;
    [row(&m[0]), row(&m[1]), row(&m[2])]
}

/// The cube root of `x / 2^24`, times 2^24 (exact to the last bit, rounded down).
fn cbrt(x: i64) -> i64 {
    if x <= 0 {
        return 0;
    }
    // cbrt(x / 2^24) * 2^24 = cbrt(x * 2^48).
    let target = (x as u128) << 48;
    let (mut lo, mut hi) = (0u128, 1u128 << 26);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if mid * mid * mid <= target {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo as i64
}

/// `x / 2^24` cubed, times 2^24 (the sign is kept).
fn cube(x: i64) -> i64 {
    (((x * x) >> 24) * x) >> 24
}

/// The square root of `x`, rounded down.
fn isqrt(x: u128) -> u128 {
    let (mut lo, mut hi) = (0u128, 1u128 << 64);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if mid * mid <= x {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

impl Oklab {
    /// The OKLab of an sRGB color (opacity ignored).
    pub fn from_color(color: Color) -> Self {
        let rgb = [
            i64::from(SRGB_TO_LINEAR[usize::from(color.r)]),
            i64::from(SRGB_TO_LINEAR[usize::from(color.g)]),
            i64::from(SRGB_TO_LINEAR[usize::from(color.b)]),
        ];
        let lms = mul(&TO_LMS, rgb);
        let lab = mul(&TO_LAB, [cbrt(lms[0]), cbrt(lms[1]), cbrt(lms[2])]);
        Self {
            l: lab[0] as i32,
            a: lab[1] as i32,
            b: lab[2] as i32,
        }
    }

    /// The linear-light channels (times 2^24; outside 0 to [`ONE`] when out of gamut).
    fn linear(self) -> [i64; 3] {
        let lms_ = mul(
            &FROM_LAB,
            [i64::from(self.l), i64::from(self.a), i64::from(self.b)],
        );
        mul(&TO_RGB, [cube(lms_[0]), cube(lms_[1]), cube(lms_[2])])
    }

    /// Whether the color is inside the sRGB gamut (give or take rounding).
    pub fn in_gamut(self) -> bool {
        const SLACK: i64 = (ONE as i64) >> 11;
        self.linear()
            .iter()
            .all(|&v| (-SLACK..=ONE as i64 + SLACK).contains(&v))
    }

    /// The nearest sRGB color, solid; channels out of gamut are clamped (see
    /// [`to_color`](Self::to_color) for the chroma-reducing version).
    pub fn clamp_to_color(self) -> Color {
        let [r, g, b] = self.linear();
        Color::rgb(encode(r), encode(g), encode(b))
    }

    /// The sRGB color with this lightness and hue and as much of this chroma as fits the gamut.
    pub fn to_color(self) -> Color {
        let lab = Self {
            l: self.l.clamp(0, ONE),
            ..self
        };
        if lab.in_gamut() {
            return lab.clamp_to_color();
        }
        // The biggest fraction of the chroma that fits (in 1/4096ths); scaling a and b together
        // keeps the hue.
        let scaled = |t: i64| Self {
            l: lab.l,
            a: ((i64::from(lab.a) * t) >> 12) as i32,
            b: ((i64::from(lab.b) * t) >> 12) as i32,
        };
        let (mut lo, mut hi) = (0i64, 4096i64);
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if scaled(mid).in_gamut() {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        scaled(lo).clamp_to_color()
    }

    /// The same color in polar form.
    pub fn to_oklch(self) -> Oklch {
        let (a, b) = (i64::from(self.a), i64::from(self.b));
        let c = isqrt((a * a + b * b) as u128) as i32;
        let h = if c == 0 { 0 } else { hue(a, b) };
        Oklch { l: self.l, c, h }
    }
}

impl Oklch {
    /// The same color in OKLab.
    pub fn to_oklab(self) -> Oklab {
        let (a, b) = polar(i64::from(self.c), self.h);
        Oklab {
            l: self.l,
            a: a as i32,
            b: b as i32,
        }
    }

    /// The sRGB color with this lightness and hue and as much of this chroma as fits.
    pub fn to_color(self) -> Color {
        self.to_oklab().to_color()
    }
}

/// The nearest 8-bit sRGB value to the linear value `v` (times 2^24), clamped to 0 to 255.
fn encode(v: i64) -> u8 {
    let v = v.clamp(0, i64::from(ONE));
    let at = SRGB_TO_LINEAR.partition_point(|&t| i64::from(t) < v);
    if at == 0 {
        return 0;
    }
    let (below, above) = (
        i64::from(SRGB_TO_LINEAR[at - 1]),
        i64::from(SRGB_TO_LINEAR[at.min(255)]),
    );
    // The nearer of the two neighbors, compared in linear light (within half a step).
    (if v - below <= above - v { at - 1 } else { at }) as u8
}

/// The hue of `(a, b)` (not both 0) in thousandths of a degree, 0 to 359 999: a CORDIC.
fn hue(a: i64, b: i64) -> u32 {
    // Bring the vector into the right half-plane (x >= 0), remembering the half turn.
    let (mut x, mut y, mut z) = if a < 0 {
        (-a, -b, 180_000_000i64)
    } else {
        (a, b, 0)
    };
    for (i, step) in ATAN.iter().enumerate() {
        let (dx, dy) = (x >> i, y >> i);
        if y > 0 {
            (x, y, z) = (x + dy, y - dx, z + step);
        } else {
            (x, y, z) = (x - dy, y + dx, z - step);
        }
    }
    // z is in millionths of a degree: round to thousandths, and into 0 to 360.
    let thousandths = (z + 500).div_euclid(1000);
    thousandths.rem_euclid(360_000) as u32
}

/// `(c cos h, c sin h)` for `h` in thousandths of a degree: a CORDIC.
fn polar(c: i64, h: u32) -> (i64, i64) {
    let mut angle = i64::from(h % 360_000) * 1000; // millionths of a degree
    // Into -90 to 90 degrees, remembering the flip.
    let mut flip = false;
    if angle > 270_000_000 {
        angle -= 360_000_000;
    } else if angle > 90_000_000 {
        angle -= 180_000_000;
        flip = true;
    }
    let (mut x, mut y, mut z) = ((c * CORDIC_K) >> 24, 0i64, angle);
    for (i, step) in ATAN.iter().enumerate() {
        let (dx, dy) = (x >> i, y >> i);
        if z >= 0 {
            (x, y, z) = (x - dy, y + dx, z - step);
        } else {
            (x, y, z) = (x + dy, y - dx, z + step);
        }
    }
    if flip { (-x, -y) } else { (x, y) }
}
