// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How long one wallpaper crossfades into the next: the setting `wallpaper.fade_ms` over the theme's
//! `motion.wallpaper_fade_ms` token.
//!
//! `-1` (unset) takes the theme's time; `0` is a cut; anything else is that many milliseconds, up to
//! [`MAX_MS`]. Reduced motion is always a cut. Pure: the kernel asks, and the transition machine
//! (`rb_tiling::motion`) does the easing from the theme's curve.

/// The setting's value for "use the theme's own time".
pub const FROM_THEME: i32 = -1;

/// The longest fade that can be chosen, in milliseconds.
pub const MAX_MS: i32 = 10_000;

/// A fade setting made valid: `-1` or 0 to [`MAX_MS`].
pub const fn clamp_setting(value: i32) -> i32 {
    if value < FROM_THEME {
        FROM_THEME
    } else if value > MAX_MS {
        MAX_MS
    } else {
        value
    }
}

/// The fade in milliseconds for the chosen `setting`, the theme's `theme_ms`, and whether motion is
/// `reduced`. 0 means no fade: a cut.
pub const fn duration_ms(setting: i32, theme_ms: u32, reduced: bool) -> u32 {
    if reduced {
        return 0;
    }
    let ms = match clamp_setting(setting) {
        FROM_THEME => theme_ms,
        chosen => chosen as u32,
    };
    if ms > MAX_MS as u32 {
        MAX_MS as u32
    } else {
        ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_takes_the_themes_time_and_a_setting_overrides_it() {
        assert_eq!(duration_ms(FROM_THEME, 1500, false), 1500);
        assert_eq!(duration_ms(800, 1500, false), 800);
        assert_eq!(
            duration_ms(3000, 0, false),
            3000,
            "a theme of 0 can be overridden"
        );
    }

    #[test]
    fn zero_is_a_cut_and_reduced_motion_is_always_a_cut() {
        assert_eq!(duration_ms(0, 1500, false), 0);
        assert_eq!(duration_ms(FROM_THEME, 0, false), 0, "a theme can say cut");
        assert_eq!(duration_ms(800, 1500, true), 0);
        assert_eq!(duration_ms(FROM_THEME, 1500, true), 0);
    }

    #[test]
    fn nonsense_is_clamped() {
        assert_eq!(clamp_setting(-50), FROM_THEME);
        assert_eq!(clamp_setting(i32::MAX), MAX_MS);
        assert_eq!(duration_ms(i32::MIN, 1500, false), 1500);
        assert_eq!(duration_ms(i32::MAX, 1500, false), MAX_MS as u32);
        assert_eq!(
            duration_ms(FROM_THEME, u32::MAX, false),
            MAX_MS as u32,
            "a hostile theme"
        );
    }
}
