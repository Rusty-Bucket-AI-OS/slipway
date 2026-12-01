// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **When it is day and when it is night** (task 4b.10): sunrise and sunset computed on the machine
//! (no online lookup), a location estimated from the time zone until the user sets one, and the
//! schedule that says which look to show now and when it changes next.
//!
//! - [`sun`]: [`sun::times`] gives sunrise and sunset for a place and a day with the NOAA solar
//!   position algorithm (good to about a minute, which is more than a theme change needs), or says the
//!   sun does not set (polar day) or does not rise (polar night).
//! - [`zones`]: [`zones::estimate`] guesses where a time zone is, from its name or, failing that, its
//!   offset from UTC.
//! - [`schedule`]: [`schedule::decide`] says [`Mode::Day`] or [`Mode::Night`] for a moment from the
//!   settings ([`schedule::Auto`]: follow the sun, or fixed times such as 07:00 and 19:30) and a manual
//!   flip, which lasts until the next scheduled change.
//! - [`control`]: [`control::Controller`], what the user chose and "has the look changed?", once per change.
//! - [`date`]: the calendar arithmetic (days since 1970 and back) the others use.
//!
//! Times are Unix seconds in UTC; a day is a number of days since 1970-01-01.

pub mod control;
pub mod date;
pub mod schedule;
pub mod sun;
pub mod zones;

/// Which look is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// The day look (the light theme).
    Day,
    /// The night look (the dark theme).
    Night,
}

impl Mode {
    /// The other one.
    pub const fn other(self) -> Self {
        match self {
            Mode::Day => Mode::Night,
            Mode::Night => Mode::Day,
        }
    }
}

/// A place on Earth, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    /// Degrees north (negative: south), -90 to 90.
    pub lat: f64,
    /// Degrees east (negative: west), -180 to 180.
    pub lon: f64,
}

impl Location {
    /// A place, if the numbers are finite and in range.
    pub fn new(lat: f64, lon: f64) -> Option<Self> {
        let ok = lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0;
        ok.then_some(Self { lat, lon })
    }
}
