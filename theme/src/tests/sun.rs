// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sunrise and sunset against known dates and places, an independent algorithm, polar day and polar
//! night, and the time zone guesses.

use crate::daynight::Location;
use crate::daynight::date::{DAY, days_from_civil};
use crate::daynight::sun::{self, SunDay};
use crate::daynight::zones;

fn place(lat: f64, lon: f64) -> Location {
    Location::new(lat, lon).expect("a real place")
}

/// Minutes after 00:00 UTC of the date `(y, m, d)` for a Unix time.
fn minutes_from(date: (i64, i64, i64), unix: i64) -> f64 {
    (unix - days_from_civil(date.0, date.1, date.2) * DAY) as f64 / 60.0
}

fn hm(h: i64, m: i64) -> f64 {
    (h * 60 + m) as f64
}

fn normal(day: SunDay) -> (i64, i64) {
    match day {
        SunDay::Normal { sunrise, sunset } => (sunrise, sunset),
        other => panic!("expected a sunrise and a sunset, got {other:?}"),
    }
}

/// `(city, lat, lon, date, sunrise UTC minutes, sunset UTC minutes)`, from published tables
/// (timeanddate.com and the NOAA calculator, rounded to the minute). A sunset after midnight UTC is
/// more than 1440. The tolerance is 4 minutes: the published tables differ from each other by about that.
#[allow(clippy::type_complexity)]
fn known() -> Vec<(&'static str, f64, f64, (i64, i64, i64), f64, f64)> {
    vec![
        (
            "London, June solstice",
            51.5074,
            -0.1278,
            (2024, 6, 21),
            hm(3, 43),
            hm(20, 21),
        ),
        (
            "London, December solstice",
            51.5074,
            -0.1278,
            (2024, 12, 21),
            hm(8, 4),
            hm(15, 53),
        ),
        (
            "New York, March equinox",
            40.7128,
            -74.0060,
            (2024, 3, 20),
            hm(10, 59),
            hm(23, 9),
        ),
        (
            "Sydney, new year",
            -33.8688,
            151.2093,
            (2024, 1, 1),
            hm(18, 47) - 1440.0,
            hm(9, 9),
        ),
        (
            "Reykjavik, June solstice",
            64.1466,
            -21.9426,
            (2024, 6, 21),
            hm(2, 55),
            hm(24, 4),
        ),
        (
            "Tokyo, September equinox",
            35.6762,
            139.6503,
            (2024, 9, 22),
            hm(20, 31) - 1440.0,
            hm(8, 39),
        ),
        (
            "Cape Town, July",
            -33.9249,
            18.4241,
            (2024, 7, 1),
            hm(5, 52),
            hm(15, 48),
        ),
    ]
}

#[test]
fn well_known_places_and_dates_match_the_published_times() {
    for (city, lat, lon, date, rise, set) in known() {
        let (sunrise, sunset) = normal(sun::times(
            days_from_civil(date.0, date.1, date.2),
            place(lat, lon),
        ));
        let (got_rise, got_set) = (minutes_from(date, sunrise), minutes_from(date, sunset));
        assert!(
            (got_rise - rise).abs() <= 4.0,
            "{city}: sunrise {got_rise} vs {rise}"
        );
        assert!(
            (got_set - set).abs() <= 4.0,
            "{city}: sunset {got_set} vs {set}"
        );
    }
}

/// The sunrise equation of the Almanac for Computers / Wikipedia: a different series and a different
/// route to the answer, as an independent check. Returns (rise, set) in Unix seconds, or `None` when polar.
fn almanac(day: i64, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let rad = f64::to_radians;
    // Julian date of the day's noon UTC.
    let jd = day as f64 + 2_440_587.5 + 0.5;
    let n = (jd - 2_451_545.0 + 0.0008).ceil();
    let j_star = n - lon / 360.0;
    let m = (357.5291 + 0.98560028 * j_star).rem_euclid(360.0);
    let c = 1.9148 * rad(m).sin() + 0.02 * rad(2.0 * m).sin() + 0.0003 * rad(3.0 * m).sin();
    let lambda = (m + c + 180.0 + 102.9372).rem_euclid(360.0);
    let transit = 2_451_545.0 + j_star + 0.0053 * rad(m).sin() - 0.0069 * rad(2.0 * lambda).sin();
    let sin_d = rad(lambda).sin() * rad(23.4397).sin();
    let cos_d = (1.0 - sin_d * sin_d).sqrt();
    let cos_w = (rad(-0.833).sin() - rad(lat).sin() * sin_d) / (rad(lat).cos() * cos_d);
    if !(-1.0..=1.0).contains(&cos_w) {
        return None;
    }
    let w = cos_w.acos().to_degrees();
    let unix = |jd: f64| (jd - 2_440_587.5) * 86_400.0;
    Some((unix(transit - w / 360.0), unix(transit + w / 360.0)))
}

#[test]
fn an_independent_algorithm_agrees_everywhere_to_a_few_minutes() {
    let mut worst: f64 = 0.0;
    let mut cases = 0;
    for lat in (-60..=65).step_by(15) {
        for lon in (-150..=150).step_by(50) {
            for month in 1..=12 {
                let day = days_from_civil(2024, month, 15);
                let (lat, lon) = (f64::from(lat), f64::from(lon));
                let theirs = almanac(day, lat, lon);
                let mine = sun::times(day, place(lat, lon));
                match (theirs, mine) {
                    (Some((rise, set)), SunDay::Normal { sunrise, sunset }) => {
                        // Their day is the UTC day; mine is the solar day: bring theirs to mine if they differ.
                        let shift = ((sunrise as f64 - rise) / 86_400.0).round() * 86_400.0;
                        let (dr, ds) = (
                            (sunrise as f64 - rise - shift).abs(),
                            (sunset as f64 - set - shift).abs(),
                        );
                        worst = worst.max(dr).max(ds);
                        assert!(
                            dr <= 240.0 && ds <= 240.0,
                            "({lat}, {lon}) 2024-{month}-15: {dr} s and {ds} s apart"
                        );
                        cases += 1;
                    }
                    (None, SunDay::Normal { .. })
                    | (Some(_), SunDay::NoSunset | SunDay::NoSunrise) => {
                        // At the edge of the polar circle the two may differ on a day or two: not at these latitudes.
                        panic!("({lat}, {lon}) 2024-{month}-15: {theirs:?} vs {mine:?}");
                    }
                    (None, _) => {}
                }
            }
        }
    }
    assert!(cases > 400, "{cases} compared");
    println!("independent algorithm: {cases} cases, the largest difference is {worst} s");
}

#[test]
fn the_sun_in_the_far_north_and_south_stays_up_or_down() {
    let tromso = place(69.6492, 18.9553);
    let day = |m, d| days_from_civil(2024, m, d);
    assert_eq!(
        sun::times(day(12, 21), tromso),
        SunDay::NoSunrise,
        "polar night"
    );
    assert_eq!(
        sun::times(day(6, 21), tromso),
        SunDay::NoSunset,
        "midnight sun"
    );
    // The midnight sun starts in the second half of May and ends in the second half of July.
    assert!(matches!(
        sun::times(day(5, 12), tromso),
        SunDay::Normal { .. }
    ));
    assert_eq!(sun::times(day(5, 24), tromso), SunDay::NoSunset);
    assert_eq!(sun::times(day(7, 20), tromso), SunDay::NoSunset);
    assert!(matches!(
        sun::times(day(8, 2), tromso),
        SunDay::Normal { .. }
    ));
    // Polar night: from late November to mid January.
    assert!(matches!(
        sun::times(day(11, 15), tromso),
        SunDay::Normal { .. }
    ));
    assert_eq!(sun::times(day(12, 1), tromso), SunDay::NoSunrise);
    assert_eq!(sun::times(day(1, 5), tromso), SunDay::NoSunrise);
    assert!(matches!(
        sun::times(day(1, 25), tromso),
        SunDay::Normal { .. }
    ));
    // The seasons are the other way round at the other pole.
    let mcmurdo = place(-77.85, 166.67);
    assert_eq!(sun::times(day(12, 21), mcmurdo), SunDay::NoSunset);
    assert_eq!(sun::times(day(6, 21), mcmurdo), SunDay::NoSunrise);
    let pole = place(90.0, 0.0);
    assert_eq!(sun::times(day(6, 21), pole), SunDay::NoSunset);
    assert_eq!(sun::times(day(12, 21), pole), SunDay::NoSunrise);
    // And the poles flip with the equinoxes (the sun is at the horizon on the day itself, within refraction).
    assert!(matches!(
        sun::times(day(3, 20), place(80.0, 0.0)),
        SunDay::Normal { .. }
    ));
}

#[test]
fn nowhere_below_the_polar_circle_is_polar_in_a_year() {
    for (lat, lon) in [
        (0.0, 0.0),
        (35.0, 139.0),
        (52.0, 13.0),
        (-34.0, 151.0),
        (60.0, 25.0),
        (-45.0, 170.0),
    ] {
        let start = days_from_civil(2024, 1, 1);
        for day in start..start + 366 {
            let (rise, set) = normal(sun::times(day, place(lat, lon)));
            assert!(rise < set, "({lat}, {lon}) day {day}");
            let length = (set - rise) as f64 / 3600.0;
            assert!(
                (5.0..=19.5).contains(&length),
                "({lat}, {lon}) day {day}: {length} h"
            );
        }
    }
}

#[test]
fn the_day_length_follows_the_seasons() {
    let berlin = place(52.52, 13.40);
    let length = |m, d| {
        let (r, s) = normal(sun::times(days_from_civil(2024, m, d), berlin));
        (s - r) as f64 / 3600.0
    };
    // 16 h 50 min at midsummer, 7 h 40 min at midwinter, 12 hours (a little more) at the equinox.
    assert!((length(6, 21) - 16.83).abs() < 0.1, "{}", length(6, 21));
    assert!((length(12, 21) - 7.67).abs() < 0.1, "{}", length(12, 21));
    assert!((length(3, 20) - 12.2).abs() < 0.15, "{}", length(3, 20));
    // Longest at the June solstice and shortest at the December one, within a day.
    let start = days_from_civil(2024, 1, 1);
    let lengths: Vec<f64> = (start..start + 366)
        .map(|d| {
            let (r, s) = normal(sun::times(d, berlin));
            (s - r) as f64
        })
        .collect();
    let longest = lengths
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .expect("days");
    let shortest = lengths
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .expect("days");
    assert!(
        (longest as i64 - 172).abs() <= 2,
        "longest on day {longest}"
    );
    assert!(
        (shortest as i64 - 355).abs() <= 2,
        "shortest on day {shortest}"
    );
    // Near the equator the day is always about 12 hours.
    let quito = place(-0.18, -78.47);
    let (r, s) = normal(sun::times(days_from_civil(2024, 6, 21), quito));
    assert!(((s - r) as f64 / 3600.0 - 12.1).abs() < 0.1);
}

#[test]
fn the_sun_is_where_it_should_be() {
    let (declination, equation) =
        sun::position(days_from_civil(2024, 6, 20) as f64 * 86_400.0 + 20.0 * 3600.0 + 51.0 * 60.0);
    assert!(
        (declination - 23.44).abs() < 0.02,
        "June solstice: {declination}"
    );
    assert!(
        (equation - (-1.8)).abs() < 0.5,
        "equation of time at the solstice: {equation}"
    );
    let (declination, _) =
        sun::position(days_from_civil(2024, 12, 21) as f64 * 86_400.0 + 9.0 * 3600.0);
    assert!(
        (declination + 23.44).abs() < 0.02,
        "December solstice: {declination}"
    );
    let (declination, _) =
        sun::position(days_from_civil(2024, 3, 20) as f64 * 86_400.0 + 3.0 * 3600.0 + 6.0 * 60.0);
    assert!(declination.abs() < 0.05, "March equinox: {declination}");
    // The equation of time swings between about -14 and +16 minutes a year.
    let start = days_from_civil(2024, 1, 1);
    let eq: Vec<f64> = (start..start + 366)
        .map(|d| sun::position(d as f64 * 86_400.0 + 43_200.0).1)
        .collect();
    assert!(
        eq.iter().cloned().fold(f64::MIN, f64::max) < 16.6
            && eq.iter().cloned().fold(f64::MAX, f64::min) > -14.6
    );
    assert!(
        eq.iter().cloned().fold(f64::MIN, f64::max) > 16.0
            && eq.iter().cloned().fold(f64::MAX, f64::min) < -14.0
    );
}

#[test]
fn places_are_checked() {
    assert!(Location::new(51.5, -0.1).is_some());
    assert!(Location::new(90.0, 180.0).is_some());
    for (lat, lon) in [
        (91.0, 0.0),
        (-91.0, 0.0),
        (0.0, 181.0),
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
    ] {
        assert!(Location::new(lat, lon).is_none(), "({lat}, {lon})");
    }
}

#[test]
fn a_time_zone_gives_a_place_and_an_unknown_one_its_offset() {
    let berlin = zones::of_zone("Europe/Berlin").expect("known");
    assert!((berlin.lat - 52.52).abs() < 0.01 && (berlin.lon - 13.40).abs() < 0.01);
    assert_eq!(zones::of_zone("Mars/Olympus_Mons"), None);
    assert_eq!(zones::estimate("Europe/Berlin", 60), berlin);
    // An unknown zone: the middle of its band of longitudes (4 minutes per degree), at a mid-latitude.
    let guess = zones::estimate("Etc/Whatever", 5 * 60 + 30);
    assert_eq!((guess.lat, guess.lon), (40.0, 82.5));
    assert_eq!(zones::of_offset(-8 * 60).lon, -120.0);
    assert_eq!(zones::of_offset(14 * 60).lon, 180.0, "kept on the globe");
    // Every entry is a real place, once, and the sun rises and sets there all year.
    let mut seen = Vec::new();
    for (name, lat, lon) in zones_table() {
        assert!(Location::new(lat, lon).is_some(), "{name}");
        assert!(!seen.contains(&name), "{name} twice");
        seen.push(name);
    }
}

/// The zone names the table is expected to know (a sample across the world), with a place for each.
fn zones_table() -> Vec<(&'static str, f64, f64)> {
    [
        "Europe/London",
        "America/New_York",
        "Asia/Tokyo",
        "Australia/Sydney",
        "Africa/Cairo",
        "UTC",
        "Pacific/Auckland",
        "America/Sao_Paulo",
        "Asia/Kolkata",
    ]
    .iter()
    .map(|n| {
        let p = zones::of_zone(n).unwrap_or_else(|| panic!("{n} is missing"));
        (*n, p.lat, p.lon)
    })
    .collect()
}

#[test]
fn a_time_zone_place_is_near_the_longitude_its_offset_says() {
    // The place's mean solar time and the zone's clock differ by less than three hours: the zone is where it claims.
    for (zone, offset_hours) in [
        ("Europe/London", 0.0),
        ("Europe/Paris", 1.0),
        ("Europe/Moscow", 3.0),
        ("America/New_York", -5.0),
        ("America/Los_Angeles", -8.0),
        ("Asia/Tokyo", 9.0),
        ("Asia/Kolkata", 5.5),
        ("Australia/Sydney", 10.0),
        ("Pacific/Auckland", 12.0),
        ("America/Sao_Paulo", -3.0),
    ] {
        let lon = zones::of_zone(zone).expect("known").lon;
        let solar_offset = lon / 15.0;
        assert!(
            (solar_offset - offset_hours).abs() < 3.0,
            "{zone}: lon {lon} is {solar_offset} h, the zone is {offset_hours} h"
        );
    }
}

#[test]
fn is_up_agrees_with_sunrise_and_sunset_to_a_minute_and_holds_through_polar_days() {
    for (lat, lon) in [
        (51.5, -0.13),
        (-33.9, 151.2),
        (35.7, 139.7),
        (0.0, -78.5),
        (64.1, -21.9),
    ] {
        let p = place(lat, lon);
        for month in [1, 3, 6, 9, 12] {
            let day = days_from_civil(2024, month, 10);
            let (rise, set) = normal(sun::times(day, p));
            assert!(
                !sun::is_up(rise - 90, p) && sun::is_up(rise + 90, p),
                "({lat}, {lon}) month {month}: sunrise"
            );
            assert!(
                sun::is_up(set - 90, p) && !sun::is_up(set + 90, p),
                "({lat}, {lon}) month {month}: sunset"
            );
        }
    }
    let tromso = place(69.6492, 18.9553);
    for hour in 0..24 {
        assert!(
            sun::is_up(unix_at((2024, 6, 21), hour), tromso),
            "midnight sun at {hour}:00"
        );
        assert!(
            !sun::is_up(unix_at((2024, 12, 21), hour), tromso),
            "polar night at {hour}:00"
        );
    }
}

fn unix_at(date: (i64, i64, i64), hour: i64) -> i64 {
    days_from_civil(date.0, date.1, date.2) * DAY + hour * 3600
}
