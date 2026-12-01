// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The controller**: what the user chose (`look day`, `look night`, `look auto ...`, Helm's setting)
//! and the one question the desktop asks every few seconds: *has the look to show changed?*
//!
//! It owns no clock and no theme: the caller passes the moment, the time zone's offset and the place
//! the zone suggests, and applies the answer. That keeps it testable with an injected clock.
//!
//! - [`Choice::Off`] does nothing at all (the look is whatever theme was picked).
//! - [`Choice::Sun`] and [`Choice::Times`] follow the schedule; [`Controller::flip`] overrides it until the
//!   next scheduled change.
//! - [`Choice::Day`] and [`Choice::Night`] stay in one look (Helm's "day" and "night").
//! - [`Controller::poll`] answers `Some(mode)` **once per change**, never while `hold` is true (a theme
//!   preview is on trial: it wins until it is kept or reverted; the change is then made, if it still
//!   matters), and is cheap between changes (the schedule is computed once per window, not per call).

use super::schedule::{Auto, Decision, Manual, Settings, decide};
use super::{Location, Mode};

/// The longest a computed answer is trusted (seconds): a clock that jumps forward is noticed by then.
const WINDOW: i64 = 600;

/// What decides the look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Day and night are not managed.
    Off,
    /// Sunrise and sunset at the place.
    Sun,
    /// Fixed local times, minutes after midnight.
    Times {
        /// When day starts.
        day_from: u16,
        /// When night starts.
        night_from: u16,
    },
    /// Always the day look.
    Day,
    /// Always the night look.
    Night,
}

/// An answer worked out for `from..until`.
#[derive(Clone, Copy, Debug)]
struct Cached {
    from: i64,
    until: i64,
    mode: Mode,
}

/// The state behind `look day|night|auto|location`.
#[derive(Clone, Debug)]
pub struct Controller {
    choice: Choice,
    /// The user's own place; `None` means the one the time zone suggests.
    place: Option<Location>,
    manual: Option<Manual>,
    /// The look last acted on (`None`: act on the next poll whatever it is).
    last: Option<Mode>,
    cache: Option<Cached>,
}

impl Default for Controller {
    fn default() -> Self {
        Self::new(Choice::Off)
    }
}

impl Controller {
    /// A controller with `choice`, the place from the time zone and nothing acted on yet.
    pub const fn new(choice: Choice) -> Self {
        Self {
            choice,
            place: None,
            manual: None,
            last: None,
            cache: None,
        }
    }

    /// What decides the look.
    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// The user's own place, if one was set.
    pub fn place(&self) -> Option<Location> {
        self.place
    }

    /// A manual flip is in force (it has not ended yet as of the last poll).
    pub fn flipped(&self) -> bool {
        self.manual.is_some()
    }

    fn reset(&mut self) {
        self.last = None;
        self.cache = None;
    }

    /// Chooses what decides the look; a flip made before is dropped, and the next poll acts.
    pub fn set_choice(&mut self, choice: Choice) {
        self.choice = choice;
        self.manual = None;
        self.reset();
    }

    /// Sets the user's place (`None`: from the time zone).
    pub fn set_place(&mut self, place: Option<Location>) {
        self.place = place;
        self.reset();
    }

    /// The user asked for `mode` now. With a schedule it lasts until the next scheduled change;
    /// with none (off, day, night) it becomes the choice, for good.
    pub fn flip(&mut self, mode: Mode, now: i64) {
        match self.choice {
            Choice::Sun | Choice::Times { .. } => {
                self.manual = Some(Manual { mode, set_at: now });
                self.reset();
            }
            _ => self.set_choice(match mode {
                Mode::Day => Choice::Day,
                Mode::Night => Choice::Night,
            }),
        }
    }

    fn settings(&self, zone_place: Location) -> Option<Settings> {
        let place = self.place.unwrap_or(zone_place);
        match self.choice {
            Choice::Sun => Some(Settings {
                auto: Auto::Sun,
                place,
            }),
            Choice::Times {
                day_from,
                night_from,
            } => Some(Settings {
                auto: Auto::Fixed {
                    day_from,
                    night_from,
                },
                place,
            }),
            _ => None,
        }
    }

    /// What the choice says at `now`, with when it next changes (`None`: never, or not managed).
    pub fn decision(&self, utc_offset: i32, now: i64, zone_place: Location) -> Option<Decision> {
        match self.choice {
            Choice::Off => None,
            Choice::Day | Choice::Night => Some(Decision {
                mode: if self.choice == Choice::Day {
                    Mode::Day
                } else {
                    Mode::Night
                },
                next_change: None,
                manual: false,
            }),
            _ => self
                .settings(zone_place)
                .map(|s| decide(&s, utc_offset, now, self.manual)),
        }
    }

    /// The look to switch to if it changed since the last time this answered, else `None`.
    /// `hold` (a preview is on trial) answers `None` and keeps the change for later.
    pub fn poll(
        &mut self,
        utc_offset: i32,
        now: i64,
        zone_place: Location,
        hold: bool,
    ) -> Option<Mode> {
        if hold {
            return None;
        }
        let mode = match self.cache {
            Some(c) if c.from <= now && now < c.until => c.mode,
            _ => {
                let d = self.decision(utc_offset, now, zone_place)?;
                if !d.manual {
                    self.manual = None;
                }
                let until = d.next_change.map_or(now + WINDOW, |t| t.min(now + WINDOW));
                self.cache = Some(Cached {
                    from: now,
                    until: until.max(now + 1),
                    mode: d.mode,
                });
                d.mode
            }
        };
        if self.last == Some(mode) {
            return None;
        }
        self.last = Some(mode);
        Some(mode)
    }
}
