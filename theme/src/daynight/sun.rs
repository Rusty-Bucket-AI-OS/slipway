// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sunrise and sunset by the NOAA solar position algorithm (the one behind the NOAA Solar Calculator,
//! after Jean Meeus's *Astronomical Algorithms*): the equation of time and the solar declination from
//! the date, then the hour angle at which the sun's upper limb is 0.833 degrees below the horizon (the
//! sun's radius plus atmospheric refraction). Good to about a minute for latitudes up to about 72
//! degrees, and a few minutes beyond, which is far more than choosing a theme needs.

use libm::{acos, asin, cos, sin, tan};

use super::Location;
use super::date::DAY;

/// The angle of the sun's center below the horizon at sunrise and sunset, in degrees.
const HORIZON: f64 = 90.833;

/// What the sun does on a day at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunDay {
    /// It rises and sets: Unix seconds (UTC) of each.
    Normal {
        /// Sunrise.
        sunrise: i64,
        /// Sunset.
        sunset: i64,
    },
    /// It stays above the horizon all day (polar day, the midnight sun).
    NoSunset,
    /// It stays below the horizon all day (polar night).
    NoSunrise,
}

fn rad(degrees: f64) -> f64 {
    degrees * core::f64::consts::PI / 180.0
}

fn deg(radians: f64) -> f64 {
    radians * 180.0 / core::f64::consts::PI
}

/// The sun's declination (degrees) and the equation of time (minutes) at `unix` seconds.
pub fn position(unix: f64) -> (f64, f64) {
    // Julian centuries since J2000.
    let t = (unix / 86400.0 + 2440587.5 - 2451545.0) / 36525.0;
    let l0 = 280.46646 + t * (36000.76983 + t * 0.0003032);
    let m = 357.52911 + t * (35999.05029 - 0.0001537 * t);
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let center = sin(rad(m)) * (1.914602 - t * (0.004817 + 0.000014 * t))
        + sin(rad(2.0 * m)) * (0.019993 - 0.000101 * t)
        + sin(rad(3.0 * m)) * 0.000289;
    let true_longitude = l0 + center;
    let omega = 125.04 - 1934.136 * t;
    let apparent = true_longitude - 0.00569 - 0.00478 * sin(rad(omega));
    let mean_obliquity =
        23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0;
    let obliquity = mean_obliquity + 0.00256 * cos(rad(omega));
    let declination = deg(asin(sin(rad(obliquity)) * sin(rad(apparent))));
    let y = tan(rad(obliquity / 2.0)) * tan(rad(obliquity / 2.0));
    let equation = 4.0
        * deg(y * sin(2.0 * rad(l0)) - 2.0 * e * sin(rad(m))
            + 4.0 * e * y * sin(rad(m)) * cos(2.0 * rad(l0))
            - 0.5 * y * y * sin(4.0 * rad(l0))
            - 1.25 * e * e * sin(2.0 * rad(m)));
    (declination, equation)
}

/// The hour angle of the sun at the horizon, in degrees: `Ok(0..180)`, or which polar case.
fn hour_angle(lat: f64, declination: f64) -> Result<f64, SunDay> {
    let (phi, delta) = (rad(lat), rad(declination));
    let cosine = (cos(rad(HORIZON)) - sin(phi) * sin(delta)) / (cos(phi) * cos(delta));
    if cosine > 1.0 {
        Err(SunDay::NoSunrise)
    } else if cosine < -1.0 {
        Err(SunDay::NoSunset)
    } else {
        Ok(deg(acos(cosine)))
    }
}

/// Sunrise and sunset at `place` on the solar day `day` (days since 1970-01-01: the date by the sun at
/// that longitude, which is the local date to within the time zone's habits). The events fall within
/// twelve hours of that day's solar noon.
pub fn times(day: i64, place: Location) -> SunDay {
    // Solar noon, first guess: 12:00 UTC moved by the longitude (4 minutes per degree).
    let guess = (day * DAY) as f64 + 43200.0 - place.lon * 240.0;
    let (declination, equation) = position(guess);
    let noon = guess - equation * 60.0;
    // The hour angle at the declination of noon, then again at the declination of each event.
    let first = match hour_angle(place.lat, declination) {
        Ok(angle) => angle,
        Err(polar) => return polar,
    };
    let at = |sign: f64| -> Result<f64, SunDay> {
        let event = noon + sign * first * 240.0;
        let (declination, equation) = position(event);
        let refined_noon = guess - equation * 60.0;
        let angle = hour_angle(place.lat, declination)?;
        Ok(refined_noon + sign * angle * 240.0)
    };
    match (at(-1.0), at(1.0)) {
        (Ok(rise), Ok(set)) => SunDay::Normal {
            sunrise: libm::round(rise) as i64,
            sunset: libm::round(set) as i64,
        },
        (Err(polar), _) | (_, Err(polar)) => polar,
    }
}

/// Whether the sun is up at `unix` seconds (UTC) at `place`: its center above the horizon by the
/// 0.833 degrees of the sunrise definition. Unlike [`times`] this has no days in it, so it is right
/// through the polar days and nights too.
pub fn is_up(unix: i64, place: Location) -> bool {
    let (declination, equation) = position(unix as f64);
    // True solar time in minutes, and the hour angle from it (0 at solar noon).
    let minutes = unix.rem_euclid(DAY) as f64 / 60.0;
    let solar = minutes + equation + 4.0 * place.lon;
    let hour_angle = rad(solar / 4.0 - 180.0);
    let (phi, delta) = (rad(place.lat), rad(declination));
    let height = sin(phi) * sin(delta) + cos(phi) * cos(delta) * cos(hour_angle);
    height > sin(rad(-(HORIZON - 90.0)))
}
