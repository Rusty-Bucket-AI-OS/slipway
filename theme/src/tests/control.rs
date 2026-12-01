// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The day and night controller with an injected clock: it answers once per change, never when the look
//! is not managed, holds back while a preview is on trial, and survives a clock that jumps.

use crate::daynight::control::{Choice, Controller};
use crate::daynight::date::{days_from_civil, unix_from_civil};
use crate::daynight::sun::{self, SunDay};
use crate::daynight::{Location, Mode};

const LONDON: Location = Location {
    lat: 51.5074,
    lon: -0.1278,
};
const NEW_YORK: Location = Location {
    lat: 40.7128,
    lon: -74.006,
};
const POLE: Location = Location {
    lat: 90.0,
    lon: 0.0,
};
const TIMES: Choice = Choice::Times {
    day_from: 7 * 60,
    night_from: 19 * 60 + 30,
};

fn at(y: i64, mo: i64, d: i64, h: i64, m: i64) -> i64 {
    unix_from_civil(y, mo, d) + h * 3600 + m * 60
}

fn rise_set(place: Location, y: i64, mo: i64, d: i64) -> (i64, i64) {
    match sun::times(days_from_civil(y, mo, d), place) {
        SunDay::Normal { sunrise, sunset } => (sunrise, sunset),
        other => panic!("{other:?}"),
    }
}

/// Steps the clock from `from` to `to` in 60 s steps, collecting `(when, what)` of each answer.
fn run(c: &mut Controller, place: Location, off: i32, from: i64, to: i64) -> Vec<(i64, Mode)> {
    let mut out = Vec::new();
    let mut t = from;
    while t <= to {
        if let Some(m) = c.poll(off, t, place, false) {
            out.push((t, m));
        }
        t += 60;
    }
    out
}

#[test]
fn off_never_answers() {
    let mut c = Controller::new(Choice::Off);
    let got = run(
        &mut c,
        LONDON,
        0,
        at(2024, 6, 21, 0, 0),
        at(2024, 6, 22, 0, 0),
    );
    assert!(got.is_empty());
}

#[test]
fn the_sun_switches_once_at_sunrise_and_once_at_sunset() {
    for (place, name) in [(LONDON, "London"), (NEW_YORK, "New York")] {
        let (rise, set) = rise_set(place, 2024, 3, 20);
        let mut c = Controller::new(Choice::Sun);
        let got = run(&mut c, place, 0, rise - 3 * 3600, set + 3 * 3600);
        assert_eq!(got.len(), 3, "{name}: {got:?}");
        assert_eq!(got[0].1, Mode::Night, "{name}: starts at night");
        assert_eq!(got[1].1, Mode::Day);
        assert_eq!(got[2].1, Mode::Night);
        assert!(
            (got[1].0 - rise).abs() <= 90,
            "{name} rise {} {rise}",
            got[1].0
        );
        assert!(
            (got[2].0 - set).abs() <= 90,
            "{name} set {} {set}",
            got[2].0
        );
    }
}

#[test]
fn polar_day_and_night_never_switch_after_the_first_answer() {
    let mut c = Controller::new(Choice::Sun);
    // Near the June solstice the pole's sun stays up; at the December one it stays down.
    let june = run(
        &mut c,
        POLE,
        0,
        at(2024, 6, 20, 0, 0),
        at(2024, 6, 22, 0, 0),
    );
    assert_eq!(june, vec![(at(2024, 6, 20, 0, 0), Mode::Day)]);
    let mut c = Controller::new(Choice::Sun);
    let dec = run(
        &mut c,
        POLE,
        0,
        at(2024, 12, 20, 0, 0),
        at(2024, 12, 22, 0, 0),
    );
    assert_eq!(dec, vec![(at(2024, 12, 20, 0, 0), Mode::Night)]);
}

#[test]
fn fixed_times_switch_at_local_times_and_cross_midnight() {
    // 07:00 and 19:30 at UTC-5 (New York in winter): 12:00 and 00:30 UTC.
    let mut c = Controller::new(TIMES);
    let got = run(
        &mut c,
        NEW_YORK,
        -5 * 3600,
        at(2024, 1, 10, 6, 0),
        at(2024, 1, 11, 6, 0),
    );
    assert_eq!(
        got,
        vec![
            (at(2024, 1, 10, 6, 0), Mode::Night),
            (at(2024, 1, 10, 12, 0), Mode::Day),
            (at(2024, 1, 11, 0, 30), Mode::Night),
        ]
    );
    // Night first in the day: day 20:00 to 06:00 (crossing midnight).
    let mut c = Controller::new(Choice::Times {
        day_from: 20 * 60,
        night_from: 6 * 60,
    });
    let got = run(
        &mut c,
        LONDON,
        0,
        at(2024, 1, 10, 5, 0),
        at(2024, 1, 10, 21, 0),
    );
    assert_eq!(
        got,
        vec![
            (at(2024, 1, 10, 5, 0), Mode::Day),
            (at(2024, 1, 10, 6, 0), Mode::Night),
            (at(2024, 1, 10, 20, 0), Mode::Day),
        ]
    );
}

#[test]
fn equal_times_are_always_day() {
    let mut c = Controller::new(Choice::Times {
        day_from: 600,
        night_from: 600,
    });
    let got = run(
        &mut c,
        LONDON,
        0,
        at(2024, 1, 10, 0, 0),
        at(2024, 1, 12, 0, 0),
    );
    assert_eq!(got, vec![(at(2024, 1, 10, 0, 0), Mode::Day)]);
}

#[test]
fn day_and_night_choices_answer_once_and_stay() {
    let mut c = Controller::new(Choice::Night);
    let got = run(
        &mut c,
        LONDON,
        0,
        at(2024, 6, 21, 0, 0),
        at(2024, 6, 22, 0, 0),
    );
    assert_eq!(got, vec![(at(2024, 6, 21, 0, 0), Mode::Night)]);
    c.set_choice(Choice::Day);
    assert_eq!(
        c.poll(0, at(2024, 6, 22, 1, 0), LONDON, false),
        Some(Mode::Day)
    );
    assert_eq!(c.poll(0, at(2024, 6, 22, 1, 1), LONDON, false), None);
}

#[test]
fn a_flip_lasts_until_the_next_scheduled_change_then_the_schedule_resumes() {
    let mut c = Controller::new(TIMES);
    let noon = at(2024, 1, 10, 12, 0);
    assert_eq!(c.poll(0, noon, LONDON, false), Some(Mode::Day));
    c.flip(Mode::Night, noon);
    assert!(c.flipped());
    assert_eq!(c.poll(0, noon, LONDON, false), Some(Mode::Night));
    // Night holds through the evening (the schedule's own night at 19:30 changes nothing), and day
    // returns at 07:00.
    let got = run(&mut c, LONDON, 0, noon + 60, at(2024, 1, 11, 8, 0));
    assert_eq!(got, vec![(at(2024, 1, 11, 7, 0), Mode::Day)]);
    assert!(!c.flipped());
}

#[test]
fn a_flip_with_no_schedule_becomes_the_choice() {
    let mut c = Controller::new(Choice::Off);
    c.flip(Mode::Night, 0);
    assert_eq!(c.choice(), Choice::Night);
    c.flip(Mode::Day, 10);
    assert_eq!(c.choice(), Choice::Day);
    assert_eq!(c.poll(0, 20, LONDON, false), Some(Mode::Day));
}

#[test]
fn a_preview_on_trial_holds_the_change_back_until_it_ends() {
    let mut c = Controller::new(TIMES);
    assert_eq!(
        c.poll(0, at(2024, 1, 10, 6, 0), LONDON, false),
        Some(Mode::Night)
    );
    // 07:00 passes during a preview: nothing is applied...
    assert_eq!(c.poll(0, at(2024, 1, 10, 7, 5), LONDON, true), None);
    assert_eq!(c.poll(0, at(2024, 1, 10, 7, 6), LONDON, true), None);
    // ...and when it is over the pending change is made, once.
    assert_eq!(
        c.poll(0, at(2024, 1, 10, 7, 7), LONDON, false),
        Some(Mode::Day)
    );
    assert_eq!(c.poll(0, at(2024, 1, 10, 7, 8), LONDON, false), None);
}

#[test]
fn a_command_during_a_preview_waits_for_the_preview() {
    let mut c = Controller::new(Choice::Off);
    c.flip(Mode::Night, 100);
    assert_eq!(c.poll(0, 101, LONDON, true), None);
    assert_eq!(c.poll(0, 102, LONDON, false), Some(Mode::Night));
}

#[test]
fn a_clock_that_jumps_is_noticed() {
    let mut c = Controller::new(TIMES);
    assert_eq!(
        c.poll(0, at(2024, 1, 10, 12, 0), LONDON, false),
        Some(Mode::Day)
    );
    // Forward across the evening (past the cached window), then back to noon.
    assert_eq!(
        c.poll(0, at(2024, 1, 10, 22, 0), LONDON, false),
        Some(Mode::Night)
    );
    assert_eq!(
        c.poll(0, at(2024, 1, 10, 12, 0), LONDON, false),
        Some(Mode::Day)
    );
    // A jump that stays inside one look changes nothing.
    assert_eq!(c.poll(0, at(2024, 1, 10, 13, 0), LONDON, false), None);
    assert_eq!(c.poll(0, at(2024, 1, 5, 13, 0), LONDON, false), None);
}

#[test]
fn the_users_place_beats_the_zones_and_changing_it_acts_again() {
    let mut c = Controller::new(Choice::Sun);
    // 22:30 UTC on a March day is night in London and early evening (still day) in New York.
    let t = at(2024, 3, 20, 22, 30);
    assert_eq!(c.poll(0, t, LONDON, false), Some(Mode::Night));
    c.set_place(Location::new(40.7128, -74.006));
    assert_eq!(c.poll(0, t, LONDON, false), Some(Mode::Day));
    assert_eq!(c.place(), Location::new(40.7128, -74.006));
    c.set_place(None);
    assert_eq!(c.poll(0, t, LONDON, false), Some(Mode::Night));
}
