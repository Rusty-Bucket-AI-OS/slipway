// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gradients and shadow lists: the values made of several colors and lengths.

use alloc::vec::Vec;

use super::{ValueError, color, decimal, function, length, split_top, split_words};
use crate::color::Color;
use crate::limits::{MAX_SHADOWS, MAX_STOPS};
use crate::roles::{Gradient, GradientKind, GradientStop, Len, Shadow, Shadows};

type Result<T> = core::result::Result<T, ValueError>;

/// A gradient: `linear-gradient(...)` or `radial-gradient(...)`.
pub fn gradient(text: &str) -> Result<Gradient> {
    let text = text.trim();
    if let Ok(inner) = function(text, "linear-gradient") {
        return build_gradient(inner, false);
    }
    if let Ok(inner) = function(text, "radial-gradient") {
        return build_gradient(inner, true);
    }
    Err(ValueError::Syntax)
}

fn build_gradient(inner: &str, radial: bool) -> Result<Gradient> {
    let mut parts = split_top(inner, b',');
    let first_is_stop = parse_stop(parts[0]).is_ok();
    let geometry = if first_is_stop {
        None
    } else {
        Some(parts.remove(0))
    };
    let kind = if radial {
        super::radial::radial(geometry)?
    } else {
        GradientKind::Linear {
            angle: geometry.map_or(Ok(180), angle)?,
        }
    };
    if parts.len() < 2 {
        return Err(ValueError::Syntax);
    }
    if parts.len() > MAX_STOPS {
        return Err(ValueError::TooMany);
    }
    let mut stops = [GradientStop {
        at: 0,
        color: Color::rgba(0, 0, 0, 0),
    }; MAX_STOPS];
    let mut positions: [Option<i64>; MAX_STOPS] = [None; MAX_STOPS];
    for (index, part) in parts.iter().enumerate() {
        let (color, at) = parse_stop(part)?;
        stops[index].color = color;
        positions[index] = at;
    }
    let count = parts.len();
    // CSS: the first stop defaults to 0, the last to 100 %; stops with no position are
    // spread evenly between their neighbors; positions never go backwards.
    positions[0] = positions[0].or(Some(0));
    positions[count - 1] = positions[count - 1].or(Some(1000));
    let mut index = 0;
    while index < count {
        if positions[index].is_some() {
            index += 1;
            continue;
        }
        let before = index - 1;
        let mut after = index;
        while positions[after].is_none() {
            after += 1;
        }
        let (a, b) = (
            positions[before].unwrap_or(0),
            positions[after].unwrap_or(1000),
        );
        let span = (after - before) as i64;
        for (step, slot) in (before + 1..after).enumerate() {
            positions[slot] = Some(a + ((b - a) * (step as i64 + 1) + span / 2) / span);
        }
        index = after;
    }
    let mut floor = 0;
    for index in 0..count {
        let at = positions[index].unwrap_or(0).clamp(0, 1000).max(floor);
        stops[index].at = at as u16;
        floor = at;
    }
    Ok(Gradient {
        kind,
        count: count as u8,
        stops,
    })
}

/// One stop: a color and an optional percentage position (in thousandths).
fn parse_stop(text: &str) -> Result<(Color, Option<i64>)> {
    let words = split_words(text);
    match words.as_slice() {
        [c] => Ok((color(c)?, None)),
        [c, at] => {
            let (milli, rest) = decimal(at)?;
            if rest != "%" {
                return Err(ValueError::Unsupported);
            }
            Ok((color(c)?, Some((milli + 50) / 100)))
        }
        _ => Err(ValueError::Syntax),
    }
}

/// An angle: `120deg` or `to right`, in whole degrees (0 up, 90 right).
fn angle(text: &str) -> Result<i16> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("to ") {
        let mut words = split_words(rest);
        words.sort_unstable();
        return Ok(match words.as_slice() {
            ["top"] => 0,
            ["right", "top"] => 45,
            ["right"] => 90,
            ["bottom", "right"] => 135,
            ["bottom"] => 180,
            ["bottom", "left"] => 225,
            ["left"] => 270,
            ["left", "top"] => 315,
            _ => return Err(ValueError::Syntax),
        });
    }
    let (milli, rest) = decimal(text)?;
    if rest != "deg" {
        return Err(ValueError::Unsupported);
    }
    Ok(milli.div_euclid(1000).rem_euclid(360) as i16)
}

/// A list of shadows (`box-shadow`): up to 4 layers.
pub fn shadows(text: &str) -> Result<Shadows> {
    // `none`: no layers at all (a role that casts no shadow).
    if text.trim() == "none" {
        return Ok(Shadows {
            count: 0,
            layers: [Shadow {
                x: Len(0),
                y: Len(0),
                blur: Len(0),
                spread: Len(0),
                color: Color::rgba(0, 0, 0, 0),
                inset: false,
            }; MAX_SHADOWS],
        });
    }
    let layers = split_top(text, b',');
    if layers.len() > MAX_SHADOWS {
        return Err(ValueError::TooMany);
    }
    let empty = Shadow {
        x: Len(0),
        y: Len(0),
        blur: Len(0),
        spread: Len(0),
        color: Color::rgba(0, 0, 0, 0),
        inset: false,
    };
    let mut out = [empty; MAX_SHADOWS];
    for (index, layer) in layers.iter().enumerate() {
        out[index] = shadow(layer)?;
    }
    Ok(Shadows {
        count: layers.len() as u8,
        layers: out,
    })
}

fn shadow(text: &str) -> Result<Shadow> {
    let mut inset = false;
    let mut color_value = None;
    let mut lengths = Vec::new();
    for word in split_words(text) {
        if word == "inset" {
            inset = true;
        } else if let Ok(len) = length(word) {
            lengths.push(len);
        } else {
            let parsed = color(word)?;
            if color_value.replace(parsed).is_some() {
                return Err(ValueError::Syntax);
            }
        }
    }
    let color = color_value.ok_or(ValueError::Syntax)?;
    match lengths.as_slice() {
        [x, y] => Ok(Shadow {
            x: *x,
            y: *y,
            blur: Len(0),
            spread: Len(0),
            color,
            inset,
        }),
        [x, y, blur] => Ok(Shadow {
            x: *x,
            y: *y,
            blur: *blur,
            spread: Len(0),
            color,
            inset,
        }),
        [x, y, blur, spread] => Ok(Shadow {
            x: *x,
            y: *y,
            blur: *blur,
            spread: *spread,
            color,
            inset,
        }),
        _ => Err(ValueError::Syntax),
    }
}
