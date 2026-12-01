// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A radial gradient's geometry (CSS Images 3): `[<ending-shape> || <size>]? [at <position>]?`, as in
//! `ellipse 120% 90% at 78% 6%`, `circle closest-side`, `at left top` or `40px at 20% 30%`.

use super::{ValueError, decimal, split_words};
use crate::roles::{GradientKind, RadialSize};

type Result<T> = core::result::Result<T, ValueError>;

/// A percentage in thousandths, within ±1000 %.
fn percent(word: &str) -> Result<i16> {
    let (milli, rest) = decimal(word)?;
    if rest != "%" {
        return Err(ValueError::Unsupported);
    }
    Ok((milli * 10 / 1000).clamp(-10_000, 10_000) as i16)
}

/// Whether a position word names the horizontal axis (`left`, `right`), the vertical one (`top`,
/// `bottom`), or either (`center`, a percentage); and its value in thousandths.
enum Axis {
    X(i16),
    Y(i16),
    Either(i16),
}

fn position_word(word: &str) -> Result<Axis> {
    Ok(match word {
        "left" => Axis::X(0),
        "right" => Axis::X(1000),
        "top" => Axis::Y(0),
        "bottom" => Axis::Y(1000),
        "center" => Axis::Either(500),
        w => Axis::Either(percent(w)?),
    })
}

/// The center from the words after `at`: one or two of a keyword or a percentage, keywords in either
/// order (`top left` is `left top`). Lengths and the four-value form are not supported.
fn position(words: &[&str]) -> Result<(i16, i16)> {
    match words {
        [one] => Ok(match position_word(one)? {
            Axis::X(x) => (x, 500),
            Axis::Y(y) => (500, y),
            Axis::Either(v) => (v, 500),
        }),
        [a, b] => match (position_word(a)?, position_word(b)?) {
            (Axis::X(x) | Axis::Either(x), Axis::Y(y) | Axis::Either(y)) => Ok((x, y)),
            (Axis::Y(y), Axis::X(x) | Axis::Either(x)) => Ok((x, y)),
            _ => Err(ValueError::Syntax),
        },
        [_, _, _, ..] => Err(ValueError::Unsupported),
        [] => Err(ValueError::Syntax),
    }
}

/// An explicit radius: pixels (`Ok((false, px))`) or thousandths of the box (`Ok((true, n))`).
fn radius(word: &str) -> Result<(bool, i16)> {
    let (milli, rest) = decimal(word)?;
    if milli < 0 {
        return Err(ValueError::Syntax);
    }
    match rest {
        "%" => Ok((true, (milli * 10 / 1000).min(10_000) as i16)),
        "px" => Ok((false, (milli / 1000).min(16_384) as i16)),
        "" if milli == 0 => Ok((false, 0)),
        _ => Err(ValueError::Unsupported),
    }
}

/// The ending shape and size from the words before `at` (none: an ellipse to the farthest corner).
fn size(words: &[&str]) -> Result<RadialSize> {
    let mut shape: Option<bool> = None; // Some(true): circle
    let mut extent: Option<fn(bool) -> RadialSize> = None;
    let mut radii: alloc::vec::Vec<(bool, i16)> = alloc::vec::Vec::new();
    for &word in words {
        let keyword: Option<fn(bool) -> RadialSize> = match word {
            "closest-side" => Some(|circle| RadialSize::ClosestSide { circle }),
            "closest-corner" => Some(|circle| RadialSize::ClosestCorner { circle }),
            "farthest-side" => Some(|circle| RadialSize::FarthestSide { circle }),
            "farthest-corner" => Some(|circle| RadialSize::FarthestCorner { circle }),
            _ => None,
        };
        match (word, keyword) {
            ("circle" | "ellipse", _) if shape.is_none() => shape = Some(word == "circle"),
            (_, Some(k)) if extent.is_none() && radii.is_empty() => extent = Some(k),
            _ if extent.is_none() && radii.len() < 2 => radii.push(radius(word)?),
            _ => return Err(ValueError::Syntax),
        }
    }
    match (shape, extent, radii.as_slice()) {
        (shape, Some(k), []) => Ok(k(shape == Some(true))),
        (shape, None, []) => Ok(RadialSize::FarthestCorner {
            circle: shape == Some(true),
        }),
        // One length is a circle (a percentage can't size a circle).
        (None | Some(true), None, [(false, r)]) => Ok(RadialSize::Pixels { rx: *r, ry: *r }),
        (None | Some(false), None, [(true, rx), (true, ry)]) => {
            Ok(RadialSize::Percent { rx: *rx, ry: *ry })
        }
        (None | Some(false), None, [(false, rx), (false, ry)]) => {
            Ok(RadialSize::Pixels { rx: *rx, ry: *ry })
        }
        // A pixel radius with a percentage one: valid CSS, not supported here.
        (None | Some(false), None, [_, _]) => Err(ValueError::Unsupported),
        _ => Err(ValueError::Syntax),
    }
}

/// The layout of `radial-gradient(GEOMETRY, stops...)`; no geometry is an ellipse to the farthest
/// corner at the center.
pub(super) fn radial(geometry: Option<&str>) -> Result<GradientKind> {
    let words = geometry.map(split_words).unwrap_or_default();
    let at = words.iter().position(|w| *w == "at");
    let (before, after) = match at {
        Some(i) => (&words[..i], Some(&words[i + 1..])),
        None => (&words[..], None),
    };
    let (x, y) = match after {
        Some(place) => position(place)?,
        None => (500, 500),
    };
    Ok(GradientKind::Radial {
        x,
        y,
        size: size(before)?,
    })
}
