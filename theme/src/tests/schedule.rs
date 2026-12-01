// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The day and night schedule: the sun or fixed times, polar days and nights, manual flips, and the
//! next change.

use crate::daynight::date::{DAY, days_from_civil, unix_from_civil};
use crate::daynight::schedule::{
    Auto, Decision, Manual, Settings, decide, next_change_after, parse_time, scheduled_mode,
};
use crate::daynight::sun::{self, SunDay};
use crate::daynight::{Location, Mode};

const LONDON: Location = Location {
    lat: 51.5074,
    lon: -0.1278,
};
const TROMSO: Location = Location {
    lat: 69.6492,
    lon: 18.9553,
};

fn sun(place: Location) -> Settings {
    Settings {
        auto: Auto::Sun,
        place,
    }
}

fn fixed(day_from: &str, night_from: &str) -> Settings {
    Settings {
        auto: Auto::Fixed {
            day_from: parse_time(day_from).expect("a time"),
            night_from: parse_time(night_from).expect("a time"),
        },
        place: LONDON,
    }
}

/// Unix seconds of `h:m` UTC on the date.
fn at(date: (i64, i64, i64), h: i64, m: i64) -> i64 {
    unix_from_civil(date.0, date.1, date.2) + h * 3600 + m * 60
}

/// The actual sunrise and sunset the schedule changes at on a date: the changes found by following the
/// sun, which are those of `sun::times` to within a minute.
fn changes(place: Location, date: (i64, i64, i64)) -> (i64, i64) {
    let (rise, set) = normal(place, date);
    let s = sun(place);
    let found_rise = next_change_after(&s, 0, rise - 600).expect("a change").0;
    let found_set = next_change_after(&s, 0, set - 600).expect("a change").0;
    assert!(
        (found_rise - rise).abs() <= 90,
        "sunrise {found_rise} vs {rise}"
    );
    assert!((found_set - set).abs() <= 90, "sunset {found_set} vs {set}");
    (found_rise, found_set)
}

fn normal(place: Location, date: (i64, i64, i64)) -> (i64, i64) {
    match sun::times(days_from_civil(date.0, date.1, date.2), place) {
        SunDay::Normal { sunrise, sunset } => (sunrise, sunset),
        other => panic!("{other:?}"),
    }
}

#[test]
fn times_are_read_as_hours_and_minutes() {
    assert_eq!(parse_time("07:00"), Some(420));
    assert_eq!(parse_time("7:05"), Some(425));
    assert_eq!(parse_time("19:30"), Some(1170));
    assert_eq!(parse_time("00:00"), Some(0));
    assert_eq!(parse_time("23:59"), Some(1439));
    for bad in [
        "", "24:00", "12:60", "12", "12:5", "1:2:3", "ab:cd", "-1:00", "123:00", " 7:00",
    ] {
        assert_eq!(parse_time(bad), None, "{bad:?}");
    }
}

#[test]
fn following_the_sun_day_is_between_sunrise_and_sunset() {
    let date = (2024, 6, 21);
    let (rise, set) = changes(LONDON, date);
    let s = sun(LONDON);
    assert_eq!(scheduled_mode(&s, 0, rise - 1), Mode::Night);
    assert_eq!(
        scheduled_mode(&s, 0, rise),
        Mode::Day,
        "day starts at the sunrise"
    );
    assert_eq!(scheduled_mode(&s, 0, at(date, 12, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&s, 0, set - 1), Mode::Day);
    assert_eq!(
        scheduled_mode(&s, 0, set),
        Mode::Night,
        "night starts at the sunset"
    );
    assert_eq!(scheduled_mode(&s, 0, at(date, 1, 0)), Mode::Night);
    assert_eq!(scheduled_mode(&s, 0, at(date, 23, 59)), Mode::Night);
}

#[test]
fn the_next_change_is_the_next_sunrise_or_sunset() {
    let date = (2024, 6, 21);
    let (rise, set) = changes(LONDON, date);
    let s = sun(LONDON);
    let before_dawn = decide(&s, 0, rise - 3600, None);
    assert_eq!(
        before_dawn,
        Decision {
            mode: Mode::Night,
            next_change: Some(rise),
            manual: false
        }
    );
    let noon = decide(&s, 0, at(date, 12, 0), None);
    assert_eq!((noon.mode, noon.next_change), (Mode::Day, Some(set)));
    let evening = decide(&s, 0, set + 60, None);
    let (tomorrow_rise, _) = changes(LONDON, (2024, 6, 22));
    assert_eq!(
        (evening.mode, evening.next_change),
        (Mode::Night, Some(tomorrow_rise))
    );
    // The change is a change: the mode the moment after is the other one.
    for now in [rise - 5000, at(date, 10, 0), set + 5000] {
        let d = decide(&s, 0, now, None);
        let change = d.next_change.expect("a change");
        assert_eq!(scheduled_mode(&s, 0, change - 1), d.mode);
        assert_eq!(scheduled_mode(&s, 0, change), d.mode.other());
    }
}

#[test]
fn stepping_through_a_year_gives_two_changes_a_day_in_order() {
    let s = sun(LONDON);
    let mut now = at((2024, 1, 1), 0, 0);
    let mut mode = scheduled_mode(&s, 0, now);
    let mut changes = 0;
    let mut last = now;
    while now < at((2025, 1, 1), 0, 0) {
        let next = next_change_after(&s, 0, now).expect("the sun rises and sets here");
        assert!(next.0 > last, "changes go forward");
        assert_eq!(next.1, mode.other(), "they alternate");
        mode = next.1;
        last = next.0;
        now = next.0;
        changes += 1;
    }
    assert_eq!(
        changes,
        366 * 2 + 1 - 1 + (changes - 366 * 2),
        "about two a day"
    );
    assert!(
        (730..=734).contains(&changes),
        "{changes} changes in 366 days"
    );
}

#[test]
fn the_mode_agrees_with_the_sun_everywhere_including_across_the_date_line() {
    let places = [
        LONDON,
        Location {
            lat: -36.85,
            lon: 174.76,
        }, // Auckland, UTC+12/+13
        Location {
            lat: 21.31,
            lon: -157.86,
        }, // Honolulu, UTC-10
        Location {
            lat: -16.0,
            lon: 179.9,
        }, // Fiji, just west of the date line
        Location {
            lat: 64.0,
            lon: -179.9,
        }, // Chukotka, just east of it
        Location { lat: 0.0, lon: 0.0 },
        Location {
            lat: 35.68,
            lon: 139.65,
        },
    ];
    for place in places {
        let s = sun(place);
        let start = at((2024, 3, 1), 0, 0);
        for step in 0..(5 * 24 * 3) {
            let now = start + step * 1200;
            // Brute force: day when some solar day's sunrise <= now < sunset.
            let solar_day = (now + libm::round(place.lon * 240.0) as i64).div_euclid(DAY);
            let day = (solar_day - 2..=solar_day + 2).any(|d| match sun::times(d, place) {
                SunDay::Normal { sunrise, sunset } => sunrise <= now && now < sunset,
                SunDay::NoSunset => false,
                SunDay::NoSunrise => false,
            });
            let want = if day { Mode::Day } else { Mode::Night };
            assert_eq!(
                scheduled_mode(&s, 0, now),
                want,
                "({}, {}) at {now}",
                place.lat,
                place.lon
            );
        }
    }
}

#[test]
fn fixed_times_are_local_times() {
    let s = fixed("07:00", "19:30");
    let berlin = 3600; // winter
    let date = (2024, 1, 10);
    let local = |h, m| at(date, h, m) - i64::from(berlin);
    assert_eq!(scheduled_mode(&s, berlin, local(6, 59)), Mode::Night);
    assert_eq!(scheduled_mode(&s, berlin, local(7, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&s, berlin, local(19, 29)), Mode::Day);
    assert_eq!(scheduled_mode(&s, berlin, local(19, 30)), Mode::Night);
    assert_eq!(scheduled_mode(&s, berlin, local(0, 0)), Mode::Night);
    let noon = decide(&s, berlin, local(12, 0), None);
    assert_eq!(
        (noon.mode, noon.next_change),
        (Mode::Day, Some(local(19, 30)))
    );
    let night = decide(&s, berlin, local(21, 0), None);
    assert_eq!(
        (night.mode, night.next_change),
        (Mode::Night, Some(local(7, 0) + DAY))
    );
    let late = decide(&s, berlin, local(3, 0), None);
    assert_eq!(
        (late.mode, late.next_change),
        (Mode::Night, Some(local(7, 0)))
    );
    // The same moment in another zone is another local time.
    // 12:00 UTC is 07:00 in New York: day has just started there.
    assert_eq!(scheduled_mode(&s, -5 * 3600, at(date, 12, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&s, -5 * 3600, at(date, 11, 59)), Mode::Night);
}

#[test]
fn a_summer_time_change_moves_the_fixed_times_with_the_offset() {
    let s = fixed("07:00", "19:30");
    // 07:00 in Berlin is 06:00 UTC in winter and 05:00 UTC in summer.
    let winter = decide(&s, 3600, at((2024, 1, 10), 3, 0), None).next_change;
    let summer = decide(&s, 7200, at((2024, 7, 10), 3, 0), None).next_change;
    assert_eq!(winter, Some(at((2024, 1, 10), 6, 0)));
    assert_eq!(summer, Some(at((2024, 7, 10), 5, 0)));
}

#[test]
fn fixed_times_may_cross_midnight_or_be_equal() {
    // A night owl: day from 20:00 to 06:00.
    let owl = fixed("20:00", "06:00");
    let date = (2024, 5, 5);
    assert_eq!(scheduled_mode(&owl, 0, at(date, 3, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&owl, 0, at(date, 6, 0)), Mode::Night);
    assert_eq!(scheduled_mode(&owl, 0, at(date, 12, 0)), Mode::Night);
    assert_eq!(scheduled_mode(&owl, 0, at(date, 20, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&owl, 0, at(date, 23, 0)), Mode::Day);
    assert_eq!(
        decide(&owl, 0, at(date, 23, 0), None).next_change,
        Some(at((2024, 5, 6), 6, 0))
    );
    // Equal times: always day, and nothing ever changes.
    let always = fixed("08:00", "08:00");
    let d = decide(&always, 0, at(date, 3, 0), None);
    assert_eq!((d.mode, d.next_change), (Mode::Day, None));
    // Midnight edges.
    let edge = fixed("00:00", "12:00");
    assert_eq!(scheduled_mode(&edge, 0, at(date, 0, 0)), Mode::Day);
    assert_eq!(scheduled_mode(&edge, 0, at(date, 12, 0)), Mode::Night);
    assert_eq!(scheduled_mode(&edge, 0, at(date, 23, 59)), Mode::Night);
}

#[test]
fn polar_night_and_polar_day_hold_until_the_sun_comes_or_goes() {
    let s = sun(TROMSO);
    let midwinter = decide(&s, 3600, at((2024, 12, 21), 12, 0), None);
    assert_eq!(midwinter.mode, Mode::Night);
    let next = midwinter.next_change.expect("the sun comes back");
    assert!(
        (at((2025, 1, 10), 0, 0)..at((2025, 1, 25), 0, 0)).contains(&next),
        "the first sunrise is in January: {next}"
    );
    assert_eq!(scheduled_mode(&s, 3600, next), Mode::Day);
    let midsummer = decide(&s, 7200, at((2024, 6, 21), 0, 0), None);
    assert_eq!(midsummer.mode, Mode::Day, "the midnight sun");
    let next = midsummer.next_change.expect("the sun sets again");
    assert!(
        (at((2024, 7, 20), 0, 0)..at((2024, 8, 5), 0, 0)).contains(&next),
        "the first sunset is late July: {next}"
    );
    assert_eq!(scheduled_mode(&s, 7200, next), Mode::Night);
    // The pole itself: months of each.
    let pole = sun(Location {
        lat: 90.0,
        lon: 0.0,
    });
    assert_eq!(scheduled_mode(&pole, 0, at((2024, 6, 21), 0, 0)), Mode::Day);
    assert_eq!(
        scheduled_mode(&pole, 0, at((2024, 12, 21), 0, 0)),
        Mode::Night
    );
    assert!(
        decide(&pole, 0, at((2024, 12, 21), 0, 0), None)
            .next_change
            .is_some()
    );
}

#[test]
fn a_manual_flip_lasts_until_the_next_scheduled_change() {
    let date = (2024, 6, 21);
    let (rise, set) = changes(LONDON, date);
    let s = sun(LONDON);
    // At noon the user flips to night: it stays night, and the sunset is when the schedule takes over.
    let flip = Manual {
        mode: Mode::Night,
        set_at: at(date, 12, 0),
    };
    let during = decide(&s, 0, at(date, 15, 0), Some(flip));
    assert_eq!(
        during,
        Decision {
            mode: Mode::Night,
            next_change: Some(set),
            manual: true
        }
    );
    // After the sunset the schedule gives night anyway: the flip is over.
    let after = decide(&s, 0, set + 1, Some(flip));
    assert_eq!((after.mode, after.manual), (Mode::Night, false));
    // At night the user flips to day: day until the sunrise, then the schedule is in charge again.
    let flip = Manual {
        mode: Mode::Day,
        set_at: set + 3 * 3600,
    };
    let late = decide(&s, 0, set + 5 * 3600, Some(flip));
    assert_eq!((late.mode, late.manual), (Mode::Day, true));
    let (tomorrow_rise, tomorrow_set) = changes(LONDON, (2024, 6, 22));
    assert_eq!(late.next_change, Some(tomorrow_rise));
    let morning = decide(&s, 0, tomorrow_rise + 1, Some(flip));
    assert_eq!(
        (morning.mode, morning.manual, morning.next_change),
        (Mode::Day, false, Some(tomorrow_set))
    );
    // A flip made just before a change is over at it.
    let flip = Manual {
        mode: Mode::Night,
        set_at: set - 10,
    };
    assert!(decide(&s, 0, set - 5, Some(flip)).manual);
    assert!(!decide(&s, 0, set, Some(flip)).manual);
    // A flip stamped in the future (the clock was set back) is in force until the time catches up.
    let future = Manual {
        mode: Mode::Night,
        set_at: rise + 10_000_000,
    };
    assert!(decide(&s, 0, at(date, 12, 0), Some(future)).manual);
    // No flip, no change.
    assert_eq!(decide(&s, 0, at(date, 15, 0), None).mode, Mode::Day);
}

#[test]
fn a_flip_to_the_look_that_is_showing_ends_with_the_next_change_too() {
    let date = (2024, 6, 21);
    let (_, set) = changes(LONDON, date);
    let s = sun(LONDON);
    let flip = Manual {
        mode: Mode::Day,
        set_at: at(date, 12, 0),
    };
    let d = decide(&s, 0, at(date, 13, 0), Some(flip));
    assert_eq!(
        (d.mode, d.manual, d.next_change),
        (Mode::Day, true, Some(set))
    );
    let evening = decide(&s, 0, set + 60, Some(flip));
    assert_eq!(
        (evening.mode, evening.manual),
        (Mode::Night, false),
        "the schedule took over at sunset"
    );
}

#[test]
fn fixed_times_with_a_manual_flip() {
    let s = fixed("07:00", "19:30");
    let date = (2024, 1, 10);
    let flip = Manual {
        mode: Mode::Night,
        set_at: at(date, 10, 0),
    };
    assert!(decide(&s, 0, at(date, 18, 0), Some(flip)).manual);
    let after = decide(&s, 0, at(date, 19, 31), Some(flip));
    assert_eq!((after.manual, after.mode), (false, Mode::Night));
}
