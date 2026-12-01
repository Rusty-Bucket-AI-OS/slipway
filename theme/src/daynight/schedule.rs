// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The schedule: which look is showing at a moment, and when it changes next.
//!
//! The look follows the sun ([`Auto::Sun`]: day from sunrise to sunset at the user's place) or fixed
//! local times ([`Auto::Fixed`], `07:00` and `19:30`). A **manual flip** ([`Manual`]) overrides the
//! schedule until the next scheduled change after it was made, then the schedule takes over again.
//! Everything is a pure function of the moment: nothing here reads a clock.

use alloc::vec::Vec;

use super::date::DAY;
use super::sun;
use super::{Location, Mode};

/// How far ahead to look for the next change (a polar winter can last half a year).
const LOOKAHEAD_DAYS: i64 = 400;

/// The step, in seconds, with which the sun is followed to its next change.
const SUN_STEP: i64 = 600;

/// What decides when day and night start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auto {
    /// Day lasts from sunrise to sunset at the place.
    Sun,
    /// Day starts at `day_from` and night at `night_from`, in minutes after local midnight (0 to
    /// 1439). `night_from` before `day_from` means night starts first in the day (day crosses
    /// midnight); equal times mean it is always day.
    Fixed {
        /// When day starts, minutes after local midnight.
        day_from: u16,
        /// When night starts, minutes after local midnight.
        night_from: u16,
    },
}

/// The settings the schedule is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Sun or fixed times.
    pub auto: Auto,
    /// Where the user is (for the sun; the user's own, or [`super::zones::estimate`]'s guess).
    pub place: Location,
}

/// A manual flip: the user chose `mode` at `set_at` (Unix seconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manual {
    /// The look the user chose.
    pub mode: Mode,
    /// When.
    pub set_at: i64,
}

/// What to show, and until when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The look to show now.
    pub mode: Mode,
    /// When the schedule next changes (Unix seconds), or `None` if it never will.
    pub next_change: Option<i64>,
    /// A manual flip is in force (it ends at `next_change`).
    pub manual: bool,
}

/// `HH:MM` as minutes after midnight (`24:00` is not a time).
pub fn parse_time(text: &str) -> Option<u16> {
    let (h, m) = text.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// The scheduled changes of the local civil day `day` for fixed times: `(when, the look that starts)`.
fn fixed_events(
    day_from: u16,
    night_from: u16,
    utc_offset: i32,
    day: i64,
    out: &mut Vec<(i64, Mode)>,
) {
    if day_from == night_from {
        return;
    }
    let midnight = day * DAY - i64::from(utc_offset);
    out.push((midnight + i64::from(day_from) * 60, Mode::Day));
    out.push((midnight + i64::from(night_from) * 60, Mode::Night));
}

/// The look the schedule alone gives at `now`.
pub fn scheduled_mode(settings: &Settings, utc_offset: i32, now: i64) -> Mode {
    match settings.auto {
        Auto::Sun => sun_mode(settings.place, now),
        Auto::Fixed {
            day_from,
            night_from,
        } => {
            let today = (now + i64::from(utc_offset)).div_euclid(DAY);
            let mut events = Vec::new();
            for day in today - 2..=today + 2 {
                fixed_events(day_from, night_from, utc_offset, day, &mut events);
            }
            events.sort_unstable();
            match events.iter().rev().find(|(t, _)| *t <= now) {
                Some((_, mode)) => *mode,
                // Equal times: always day.
                None => Mode::Day,
            }
        }
    }
}

/// Day while the sun is up.
fn sun_mode(place: Location, t: i64) -> Mode {
    if sun::is_up(t, place) {
        Mode::Day
    } else {
        Mode::Night
    }
}

/// The first change of the sun after `t`, to the second: found by stepping ahead until the sun's
/// state differs and then halving the step. (A dip of the sun below the horizon shorter than the step,
/// at the edge of the polar day, is not a change anyone could see.)
fn next_sun_change(place: Location, t: i64) -> Option<(i64, Mode)> {
    let now = sun_mode(place, t);
    let mut before = t;
    for step in 1..=LOOKAHEAD_DAYS * DAY / SUN_STEP {
        let probe = t + step * SUN_STEP;
        if sun_mode(place, probe) != now {
            // Between `before` (still `now`) and `probe` (the other): the first second that differs.
            let (mut lo, mut hi) = (before, probe);
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if sun_mode(place, mid) == now {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return Some((hi, now.other()));
        }
        before = probe;
    }
    None
}

/// The first scheduled change after `t`: `(when, the look that starts)`.
pub fn next_change_after(settings: &Settings, utc_offset: i32, t: i64) -> Option<(i64, Mode)> {
    match settings.auto {
        Auto::Sun => next_sun_change(settings.place, t),
        Auto::Fixed {
            day_from,
            night_from,
        } => {
            let start = (t + i64::from(utc_offset)).div_euclid(DAY) - 1;
            let mut events = Vec::new();
            for day in start..start + 3 {
                fixed_events(day_from, night_from, utc_offset, day, &mut events);
            }
            events.iter().filter(|(when, _)| *when > t).min().copied()
        }
    }
}

/// What to show at `now` and until when. `utc_offset` is the time zone's offset in seconds east of
/// UTC at `now` (it places the fixed times; the sun does not need it).
pub fn decide(settings: &Settings, utc_offset: i32, now: i64, manual: Option<Manual>) -> Decision {
    let next_change = next_change_after(settings, utc_offset, now).map(|(when, _)| when);
    if let Some(flip) = manual {
        // A flip lasts until the first scheduled change after it was made.
        let ended = next_change_after(settings, utc_offset, flip.set_at)
            .is_some_and(|(when, _)| when <= now && flip.set_at <= now);
        if !ended {
            return Decision {
                mode: flip.mode,
                next_change,
                manual: true,
            };
        }
    }
    Decision {
        mode: scheduled_mode(settings, utc_offset, now),
        next_change,
        manual: false,
    }
}
