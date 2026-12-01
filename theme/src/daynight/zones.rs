// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the user probably is, from the time zone, until they say.

use super::Location;

/// A place for each time zone name: its main city. (About a hundred of the zones people use; the
/// rest are guessed from their offset.)
const ZONES: &[(&str, f64, f64)] = &[
    ("Africa/Abidjan", 5.36, -4.01),
    ("Africa/Cairo", 30.04, 31.24),
    ("Africa/Johannesburg", -26.20, 28.05),
    ("Africa/Lagos", 6.52, 3.38),
    ("Africa/Nairobi", -1.29, 36.82),
    ("America/Anchorage", 61.22, -149.90),
    ("America/Argentina/Buenos_Aires", -34.60, -58.38),
    ("America/Bogota", 4.71, -74.07),
    ("America/Chicago", 41.88, -87.63),
    ("America/Denver", 39.74, -104.99),
    ("America/Halifax", 44.65, -63.58),
    ("America/Lima", -12.05, -77.04),
    ("America/Los_Angeles", 34.05, -118.24),
    ("America/Mexico_City", 19.43, -99.13),
    ("America/New_York", 40.71, -74.01),
    ("America/Phoenix", 33.45, -112.07),
    ("America/Santiago", -33.45, -70.67),
    ("America/Sao_Paulo", -23.55, -46.63),
    ("America/St_Johns", 47.56, -52.71),
    ("America/Toronto", 43.65, -79.38),
    ("America/Vancouver", 49.28, -123.12),
    ("Asia/Baghdad", 33.31, 44.36),
    ("Asia/Bangkok", 13.76, 100.50),
    ("Asia/Dhaka", 23.81, 90.41),
    ("Asia/Dubai", 25.20, 55.27),
    ("Asia/Hong_Kong", 22.32, 114.17),
    ("Asia/Jakarta", -6.21, 106.85),
    ("Asia/Jerusalem", 31.77, 35.21),
    ("Asia/Karachi", 24.86, 67.01),
    ("Asia/Kathmandu", 27.72, 85.32),
    ("Asia/Kolkata", 22.57, 88.36),
    ("Asia/Manila", 14.60, 120.98),
    ("Asia/Seoul", 37.57, 126.98),
    ("Asia/Shanghai", 31.23, 121.47),
    ("Asia/Singapore", 1.35, 103.82),
    ("Asia/Taipei", 25.03, 121.57),
    ("Asia/Tehran", 35.69, 51.39),
    ("Asia/Tokyo", 35.68, 139.65),
    ("Atlantic/Reykjavik", 64.15, -21.94),
    ("Australia/Adelaide", -34.93, 138.60),
    ("Australia/Brisbane", -27.47, 153.03),
    ("Australia/Melbourne", -37.81, 144.96),
    ("Australia/Perth", -31.95, 115.86),
    ("Australia/Sydney", -33.87, 151.21),
    ("Europe/Amsterdam", 52.37, 4.90),
    ("Europe/Athens", 37.98, 23.73),
    ("Europe/Berlin", 52.52, 13.40),
    ("Europe/Dublin", 53.35, -6.26),
    ("Europe/Helsinki", 60.17, 24.94),
    ("Europe/Istanbul", 41.01, 28.98),
    ("Europe/Lisbon", 38.72, -9.14),
    ("Europe/London", 51.51, -0.13),
    ("Europe/Madrid", 40.42, -3.70),
    ("Europe/Moscow", 55.76, 37.62),
    ("Europe/Oslo", 59.91, 10.75),
    ("Europe/Paris", 48.86, 2.35),
    ("Europe/Rome", 41.90, 12.50),
    ("Europe/Stockholm", 59.33, 18.07),
    ("Europe/Vienna", 48.21, 16.37),
    ("Europe/Warsaw", 52.23, 21.01),
    ("Europe/Zurich", 47.38, 8.54),
    ("Pacific/Auckland", -36.85, 174.76),
    ("Pacific/Honolulu", 21.31, -157.86),
    ("UTC", 51.48, 0.0),
];

/// The latitude used when only the offset from UTC is known: a mid-latitude, so that the sun rises and
/// sets every day of the year (a guess at a pole would be wrong more often than right).
const GUESS_LATITUDE: f64 = 40.0;

/// Where the time zone called `zone` (an IANA name such as `Europe/Berlin`) is, if it is one of the
/// known ones.
pub fn of_zone(zone: &str) -> Option<Location> {
    ZONES
        .iter()
        .find(|(name, _, _)| *name == zone)
        .and_then(|(_, lat, lon)| Location::new(*lat, *lon))
}

/// A guess from the offset from UTC alone (in minutes, east positive): the middle of the time zone's
/// band of longitudes, at a mid-latitude.
pub fn of_offset(offset_minutes: i32) -> Location {
    let lon = (f64::from(offset_minutes) / 4.0).clamp(-180.0, 180.0);
    Location {
        lat: GUESS_LATITUDE,
        lon,
    }
}

/// Where the user probably is: the zone's city when the zone is known, else a guess from its offset.
pub fn estimate(zone: &str, offset_minutes: i32) -> Location {
    of_zone(zone).unwrap_or_else(|| of_offset(offset_minutes))
}
