// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The roles of the screen's quiet life: the **glow of a frame** (what the border pulse breathes) and the
//! **copper glints** that now and then drift through the gaps between the tiles (task 4b.4). Their
//! strength, size, number and timing are theme tokens like every other, so a theme can make them
//! stronger, bigger or rarer, or silent; `look glints ...` and `look pulse ...` only override them while
//! the OS runs.
//!
//! | Token | Role | Default |
//! | --- | --- | --- |
//! | `--frame-glow-alpha` | `frame_glow_alpha`: the strongest the glow beside a focused frame gets, 0 to 255 | 90 |
//! | `--glint-alpha` | `glint_alpha`: the strongest a glint band gets, 0 to 255 (0: no glints) | 90 |
//! | `--glint-band-height` | `glint_band_h`: a band's height | 56 px |
//! | `--glint-line-height` | `glint_line_h`: the brighter line in a band's center | 2 px |
//! | `--glint-bands` | `glint_bands`: bands in a sweep, 1 to 4 | 3 |
//! | `--glint-sweep-min`, `--glint-sweep-max` | `glint_sweep_ms`: how long a sweep lasts | 3 s to 4 s |
//! | `--glint-line-lift` | `glint_line_lift_pct`: how far the center line is lifted toward the strong text, percent | 40 |
//! | `--glint-frame` | `glint_frame_ms`: one frame of a sweep | 66 ms |
//! | `--glint-rare-min`, `--glint-rare-max` | `glint_rare_ms`: the quiet time between sweeps, rate `rare` | 20 s to 40 s |
//! | `--glint-often-min`, `--glint-often-max` | `glint_often_ms`: the same for `often` | 8 s to 15 s |
//! | `--glint-rotate` | `glint_rotate_pct`: how many sweeps in a hundred rotate (their bands turn with the clock); the others keep the usual horizontal bands, 0 to 100 | 25 |
//! | `--glint-rotate-dpm` | `glint_rotate_dpm`: how fast a rotating sweep turns, degrees a minute, negative is counter-clockwise, -3600 to 3600 | 360 |
//!
//! A theme that does not say gets the defaults (listed in the import report as derived). The colors of the
//! glints are the theme's accents; their curve is its ease-in-out.

use crate::map::Mapper;
use crate::roles::Len;
use crate::value::{self, ValueError};

/// The most bands a sweep has (the glint geometry's limit).
pub const MAX_BANDS: u32 = 4;

/// The frame glow and the glints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ambient {
    /// The strongest the glow beside a frame gets (what the pulse breathes), 0 to 255.
    pub frame_glow_alpha: u8,
    /// The strongest a glint band gets, 0 to 255.
    pub glint_alpha: u8,
    /// A band's height.
    pub glint_band_h: Len,
    /// The height of the brighter line in a band's center.
    pub glint_line_h: Len,
    /// How many bands a sweep has, 1 to [`MAX_BANDS`].
    pub glint_bands: u32,
    /// The shortest and longest sweep, in milliseconds.
    pub glint_sweep_ms: (u32, u32),
    /// How far the center line is lifted toward the strong text color, in percent.
    pub glint_line_lift_pct: u8,
    /// How long one frame of a sweep lasts, in milliseconds.
    pub glint_frame_ms: u32,
    /// The shortest and longest quiet time between sweeps at the rate `rare`, in milliseconds.
    pub glint_rare_ms: (u32, u32),
    /// The same at the rate `often`.
    pub glint_often_ms: (u32, u32),
    /// How many sweeps in a hundred rotate, 0 to 100 (the rest keep horizontal bands).
    pub glint_rotate_pct: u8,
    /// How fast a rotating sweep turns, in degrees a minute (negative: counter-clockwise).
    pub glint_rotate_dpm: i32,
}

/// The fastest a rotating sweep may turn: ten turns a minute.
pub const MAX_ROTATE_DPM: i32 = 3_600;

impl Ambient {
    /// What a theme that says nothing gets.
    pub const DEFAULT: Self = Self {
        frame_glow_alpha: 90,
        glint_alpha: 90,
        glint_band_h: Len::from_px(56),
        glint_line_h: Len::from_px(2),
        glint_bands: 3,
        glint_sweep_ms: (3_000, 4_000),
        glint_line_lift_pct: 40,
        glint_frame_ms: 66,
        glint_rare_ms: (20_000, 40_000),
        glint_often_ms: (8_000, 15_000),
        glint_rotate_pct: 25,
        glint_rotate_dpm: 360,
    };
}

impl Default for Ambient {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A whole number from 0 to `max` (`90`, `3`): anything else is out of range.
fn whole(max: u32) -> impl Fn(&str) -> Result<u32, ValueError> {
    move |text| {
        let milli = value::number_milli(text)?;
        if milli < 0 || milli % 1000 != 0 || (milli / 1000) as u32 > max {
            return Err(ValueError::Range);
        }
        Ok((milli / 1000) as u32)
    }
}

/// A whole number from `-max` to `max` (`360`, `-90`): anything else is out of range.
fn signed_whole(max: i32) -> impl Fn(&str) -> Result<i32, ValueError> {
    move |text| {
        let milli = value::number_milli(text)?;
        if milli % 1000 != 0 || (milli / 1000).abs() > max {
            return Err(ValueError::Range);
        }
        Ok(milli / 1000)
    }
}

/// A pair of tokens read as `(low, high)`, `high` raised to `low` if it is lower.
fn span(
    m: &mut Mapper<'_>,
    low: &str,
    high: &str,
    default: (u32, u32),
    missing: &mut bool,
) -> (u32, u32) {
    let lo = m.first(&[low], value::duration_ms);
    let hi = m.first(&[high], value::duration_ms);
    *missing |= lo.is_none() || hi.is_none();
    let lo = lo.unwrap_or(default.0);
    (lo, hi.unwrap_or(default.1).max(lo))
}

/// A whole-number token, or `default`.
fn count(m: &mut Mapper<'_>, missing: &mut bool, name: &str, max: u32, default: u32) -> u32 {
    let found = m.first(&[name], whole(max));
    *missing |= found.is_none();
    found.unwrap_or(default)
}

/// A length token from 1/64 px to 512 px, or `default`.
fn length(m: &mut Mapper<'_>, missing: &mut bool, name: &str, default: Len) -> Len {
    let found = m.first(&[name], |text| {
        let len = value::length(text)?;
        if (1..=64 * 512).contains(&len.0) {
            Ok(len)
        } else {
            Err(ValueError::Range)
        }
    });
    *missing |= found.is_none();
    found.unwrap_or(default)
}

/// Reads the roles from the tokens; what is missing or unreadable is the default (and listed).
pub fn map(m: &mut Mapper<'_>) -> Ambient {
    let d = Ambient::DEFAULT;
    let mut missing = false;
    let miss = &mut missing;
    let frame_glow_alpha = count(
        m,
        miss,
        "--frame-glow-alpha",
        255,
        u32::from(d.frame_glow_alpha),
    );
    let glint_alpha = count(m, miss, "--glint-alpha", 255, u32::from(d.glint_alpha));
    let glint_bands = count(m, miss, "--glint-bands", MAX_BANDS, d.glint_bands).max(1);
    let lift = count(
        m,
        miss,
        "--glint-line-lift",
        100,
        u32::from(d.glint_line_lift_pct),
    );
    let glint_band_h = length(m, miss, "--glint-band-height", d.glint_band_h);
    let glint_line_h = length(m, miss, "--glint-line-height", d.glint_line_h);
    let frame = m.first(&["--glint-frame"], |text| match value::duration_ms(text)? {
        0 => Err(ValueError::Range),
        ms => Ok(ms),
    });
    *miss |= frame.is_none();
    let glint_sweep_ms = span(
        m,
        "--glint-sweep-min",
        "--glint-sweep-max",
        d.glint_sweep_ms,
        miss,
    );
    let glint_rare_ms = span(
        m,
        "--glint-rare-min",
        "--glint-rare-max",
        d.glint_rare_ms,
        miss,
    );
    let glint_often_ms = span(
        m,
        "--glint-often-min",
        "--glint-often-max",
        d.glint_often_ms,
        miss,
    );
    let rotate_pct = count(
        m,
        miss,
        "--glint-rotate",
        100,
        u32::from(d.glint_rotate_pct),
    );
    let rotate_dpm = m.first(&["--glint-rotate-dpm"], signed_whole(MAX_ROTATE_DPM));
    *miss |= rotate_dpm.is_none();
    if missing {
        m.report.derive("ambient");
    }
    Ambient {
        frame_glow_alpha: frame_glow_alpha as u8,
        glint_alpha: glint_alpha as u8,
        glint_band_h,
        glint_line_h,
        glint_bands,
        glint_sweep_ms,
        glint_line_lift_pct: lift as u8,
        glint_frame_ms: frame.unwrap_or(d.glint_frame_ms),
        glint_rare_ms,
        glint_often_ms,
        glint_rotate_pct: rotate_pct as u8,
        glint_rotate_dpm: rotate_dpm.unwrap_or(d.glint_rotate_dpm),
    }
}
