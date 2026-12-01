// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading the values tokens hold, each with a strict grammar.
//!
//! Every function takes text **after** `var()` substitution and returns a typed value
//! or a [`ValueError`]. Numbers are decimals read into thousandths with integer math
//! (no floating point); anything outside the grammar, or out of range, is an error and
//! never a panic. What is understood:
//!
//! | Kind | Forms |
//! | --- | --- |
//! | color | `#rgb` `#rgba` `#rrggbb` `#rrggbbaa`, `rgb()` and `rgba()` (commas or spaces, `/ alpha`, numbers or percents), `transparent`, `black`, `white` |
//! | length | `0`, `<n>px`, `<n>rem` (16 px base) |
//! | duration | `<n>ms`, `<n>s` |
//! | number | `<n>`, and `<n>em` for tracking |
//! | easing | `cubic-bezier(a, b, c, d)` |
//! | shadow list | `x y [blur [spread]] color` and `inset`, comma separated (up to 4), or `none` |
//! | gradient | `linear-gradient(angle or to side, stops)`, `radial-gradient(geometry, stops)` (up to 8 stops) |
//! | font | the first family of a font list, quoted or not |

use alloc::vec::Vec;

use crate::color::Color;
use crate::limits::MAX_FAMILY_LEN;
use crate::roles::{Easing, Len, Name};

/// Why a value was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueError {
    /// Not in the grammar.
    Syntax,
    /// A number outside what the role can hold.
    Range,
    /// More stops or shadows than a role holds.
    TooMany,
    /// A form that is valid CSS but not supported here (`hsl()`, `calc()`, `%` lengths).
    Unsupported,
}

type Result<T> = core::result::Result<T, ValueError>;

mod paint;
mod radial;

pub use self::paint::{gradient, shadows};

/// Reads a decimal (`-1.5`, `.55`, `12`) at the start of `text` into thousandths,
/// rounded. Returns it with the text after it.
pub(crate) fn decimal(text: &str) -> Result<(i64, &str)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    let negative = match bytes.first() {
        Some(b'-') => {
            at = 1;
            true
        }
        Some(b'+') => {
            at = 1;
            false
        }
        _ => false,
    };
    let int_start = at;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let int_digits = at - int_start;
    if int_digits > 9 {
        return Err(ValueError::Range);
    }
    let mut milli = text[int_start..at].parse::<i64>().unwrap_or(0) * 1000;
    let mut frac_digits = 0;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let frac_start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        frac_digits = at - frac_start;
        let frac = &bytes[frac_start..at];
        let digit = |i: usize| frac.get(i).map_or(0, |b| i64::from(b - b'0'));
        milli += digit(0) * 100 + digit(1) * 10 + digit(2);
        if digit(3) >= 5 {
            milli += 1;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return Err(ValueError::Syntax);
    }
    Ok((if negative { -milli } else { milli }, &text[at..]))
}

/// A bare decimal (the whole text) in thousandths.
pub fn number_milli(text: &str) -> Result<i32> {
    let (milli, rest) = decimal(text.trim())?;
    if !rest.is_empty() {
        return Err(ValueError::Syntax);
    }
    i32::try_from(milli).map_err(|_| ValueError::Range)
}

/// A length in em (tracking) in thousandths of an em: `0`, `0.04em`, `-0.02em`.
pub fn em_milli(text: &str) -> Result<i32> {
    let text = text.trim();
    if text == "0" {
        return Ok(0);
    }
    let (milli, rest) = decimal(text)?;
    if rest != "em" {
        return Err(ValueError::Syntax);
    }
    i32::try_from(milli).map_err(|_| ValueError::Range)
}

/// A length: `0`, `12px`, `1.5rem` (a rem is 16 px), in 1/64 pixel.
pub fn length(text: &str) -> Result<Len> {
    let text = text.trim();
    if text == "0" {
        return Ok(Len(0));
    }
    let (milli, rest) = decimal(text)?;
    let per_unit = match rest {
        "px" => 64,
        "rem" => 16 * 64,
        "%" | "em" | "vw" | "vh" | "pt" | "cm" | "mm" | "in" => {
            return Err(ValueError::Unsupported);
        }
        _ => return Err(ValueError::Syntax),
    };
    let scaled = (milli * per_unit + if milli >= 0 { 500 } else { -500 }) / 1000;
    let scaled = i32::try_from(scaled).map_err(|_| ValueError::Range)?;
    if scaled.unsigned_abs() > 1 << 24 {
        return Err(ValueError::Range);
    }
    Ok(Len(scaled))
}

/// A duration in milliseconds: `120ms`, `0.4s`.
pub fn duration_ms(text: &str) -> Result<u32> {
    let (milli, rest) = decimal(text.trim())?;
    let ms = match rest {
        "ms" => (milli + 500) / 1000,
        "s" => milli,
        _ => return Err(ValueError::Syntax),
    };
    if !(0..=600_000).contains(&ms) {
        return Err(ValueError::Range);
    }
    Ok(ms as u32)
}

/// A cubic Bézier easing curve.
pub fn easing(text: &str) -> Result<Easing> {
    let inner = function(text.trim(), "cubic-bezier")?;
    let parts = split_top(inner, b',');
    let [x1, y1, x2, y2] = parts.as_slice() else {
        return Err(ValueError::Syntax);
    };
    let (x1, y1, x2, y2) = (
        number_milli(x1)?,
        number_milli(y1)?,
        number_milli(x2)?,
        number_milli(y2)?,
    );
    // CSS requires the x coordinates within [0, 1].
    if !(0..=1000).contains(&x1) || !(0..=1000).contains(&x2) {
        return Err(ValueError::Range);
    }
    Ok(Easing { x1, y1, x2, y2 })
}

/// The text inside `name( ... )` when `text` is exactly one such call.
pub(crate) fn function<'a>(text: &'a str, name: &str) -> Result<&'a str> {
    let rest = text.strip_prefix(name).ok_or(ValueError::Syntax)?;
    let rest = rest.strip_prefix('(').ok_or(ValueError::Syntax)?;
    let rest = rest.strip_suffix(')').ok_or(ValueError::Syntax)?;
    // The closing parenthesis must be the one that matches the opening one.
    let mut depth = 0usize;
    for byte in rest.bytes() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.checked_sub(1).ok_or(ValueError::Syntax)?,
            _ => {}
        }
    }
    if depth != 0 {
        return Err(ValueError::Syntax);
    }
    Ok(rest)
}

/// Splits at `separator` outside parentheses and quotes; pieces are trimmed.
pub fn split_top(text: &str, separator: u8) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0usize, None::<u8>);
    for (at, &byte) in bytes.iter().enumerate() {
        match (quote, byte) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(') => depth += 1,
            (None, b')') => depth = depth.saturating_sub(1),
            (None, b) if b == separator && depth == 0 => {
                parts.push(text[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// Splits at whitespace outside parentheses and quotes.
pub(crate) fn split_words(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let (mut start, mut depth, mut quote) = (None::<usize>, 0usize, None::<u8>);
    for (at, &byte) in bytes.iter().enumerate() {
        let space = byte.is_ascii_whitespace() && depth == 0 && quote.is_none();
        match (quote, byte) {
            (Some(q), b) if b == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(') => depth += 1,
            (None, b')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        match (space, start) {
            (true, Some(s)) => {
                parts.push(&text[s..at]);
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
    }
    if let Some(s) = start {
        parts.push(&text[s..]);
    }
    parts
}

/// A color.
pub fn color(text: &str) -> Result<Color> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return hex_color(hex);
    }
    match text {
        "transparent" => return Ok(Color::rgba(0, 0, 0, 0)),
        "black" => return Ok(Color::rgb(0, 0, 0)),
        "white" => return Ok(Color::rgb(255, 255, 255)),
        _ => {}
    }
    let inner = function(text, "rgba")
        .or_else(|_| function(text, "rgb"))
        .map_err(|error| {
            if text.starts_with("hsl") || text.starts_with("hwb") || text.starts_with("color(") {
                ValueError::Unsupported
            } else {
                error
            }
        })?;
    rgb_function(inner)
}

fn hex_color(hex: &str) -> Result<Color> {
    let digit = |b: u8| match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(ValueError::Syntax),
    };
    let bytes = hex.as_bytes();
    let pair = |at: usize| -> Result<u8> { Ok(digit(bytes[at])? * 16 + digit(bytes[at + 1])?) };
    let single = |at: usize| -> Result<u8> { Ok(digit(bytes[at])? * 17) };
    match bytes.len() {
        3 => Ok(Color::rgb(single(0)?, single(1)?, single(2)?)),
        4 => Ok(Color::rgba(single(0)?, single(1)?, single(2)?, single(3)?)),
        6 => Ok(Color::rgb(pair(0)?, pair(2)?, pair(4)?)),
        8 => Ok(Color::rgba(pair(0)?, pair(2)?, pair(4)?, pair(6)?)),
        _ => Err(ValueError::Syntax),
    }
}

/// The inside of `rgb(...)` or `rgba(...)`.
fn rgb_function(inner: &str) -> Result<Color> {
    // "r, g, b, a", "r g b", "r g b / a"
    let normalized: Vec<&str> = if inner.contains(',') {
        split_top(inner, b',')
    } else {
        let (colors, alpha) = match inner.split_once('/') {
            Some((colors, alpha)) => (colors, Some(alpha.trim())),
            None => (inner, None),
        };
        let mut words = split_words(colors);
        words.extend(alpha);
        words
    };
    let channel = |text: &str| -> Result<u8> {
        let text = text.trim();
        let (milli, rest) = decimal(text)?;
        let value = match rest {
            "" => milli,
            "%" => milli * 255 / 100,
            _ => return Err(ValueError::Syntax),
        };
        Ok(((value + 500) / 1000).clamp(0, 255) as u8)
    };
    let alpha = |text: &str| -> Result<u8> {
        let (milli, rest) = decimal(text.trim())?;
        let fraction = match rest {
            "" => milli,
            "%" => milli / 100,
            _ => return Err(ValueError::Syntax),
        };
        Ok(((fraction * 255 + 500) / 1000).clamp(0, 255) as u8)
    };
    match normalized.as_slice() {
        [r, g, b] => Ok(Color::rgb(channel(r)?, channel(g)?, channel(b)?)),
        [r, g, b, a] => Ok(Color::rgba(
            channel(r)?,
            channel(g)?,
            channel(b)?,
            alpha(a)?,
        )),
        _ => Err(ValueError::Syntax),
    }
}

/// The first family of a font list: `'Anton', 'Arial Narrow', sans-serif` is `Anton`.
pub fn family(text: &str) -> Result<Name> {
    let first = split_top(text, b',')[0];
    let name = first.trim_matches(|c| c == '\'' || c == '"').trim();
    if name.is_empty() || name.len() > MAX_FAMILY_LEN || name.chars().any(char::is_control) {
        return Err(ValueError::Syntax);
    }
    Ok(Name::new(name))
}
