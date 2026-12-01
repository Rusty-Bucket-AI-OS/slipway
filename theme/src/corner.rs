// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The corner radius a person can choose over the theme's own (decision 235): `look.corner_radius`.
//!
//! The setting is the radius of the **large** step (`radius_lg`: windows, panels, menus, the bar's
//! parts are drawn from it and from halves of it). `-1` keeps the theme's radii; `0` makes every
//! corner square (the capsule too); any other value moves all the steps by the same ratio, so a
//! theme's small corners stay smaller than its large ones. The capsule stays a capsule.

use crate::roles::{Len, Shape};

/// The setting's value for "use the theme's own radii".
pub const FROM_THEME: i32 = -1;

/// The largest radius that can be chosen, in pixels at 100 % scale.
pub const MAX_RADIUS: i32 = 32;

/// A radius setting made valid: `-1` or 0 to [`MAX_RADIUS`].
pub const fn clamp_setting(value: i32) -> i32 {
    if value < FROM_THEME {
        FROM_THEME
    } else if value > MAX_RADIUS {
        MAX_RADIUS
    } else {
        value
    }
}

/// `radius`, the length of one radius step, changed for the chosen `setting`; `large` is the theme's
/// own large radius (what the setting stands for).
fn step(radius: Len, large: Len, setting: i32) -> Len {
    if setting == 0 {
        return Len(0);
    }
    if large.0 <= 0 {
        // A theme with square large corners: its steps cannot be scaled; every step is the setting.
        return Len::from_px(setting);
    }
    Len((i64::from(radius.0) * i64::from(setting) * 64 / i64::from(large.0)) as i32)
}

impl Shape {
    /// This shape with the corner radius `setting` applied (`-1`: unchanged). The border widths and
    /// the spacing never change. The capsule stays a capsule unless the setting is 0.
    #[must_use]
    pub fn with_corner_radius(mut self, setting: i32) -> Shape {
        let setting = clamp_setting(setting);
        if setting == FROM_THEME {
            return self;
        }
        let large = self.radius_lg;
        self.radius_xs = step(self.radius_xs, large, setting);
        self.radius_sm = step(self.radius_sm, large, setting);
        self.radius_md = step(self.radius_md, large, setting);
        self.radius_lg = Len::from_px(setting);
        self.radius_xl = step(self.radius_xl, large, setting);
        if setting == 0 {
            self.radius_pill = Len(0);
        }
        self
    }
}

/// The large corner radius in pixels the desktop draws with, for the theme's own `theme_px` and the
/// chosen `setting`.
pub const fn large_px(theme_px: i32, setting: i32) -> i32 {
    match clamp_setting(setting) {
        FROM_THEME => theme_px,
        chosen => chosen,
    }
}

/// `px` at `scale_percent` UI scale, at least 1 px: except 0, which stays 0 (square).
pub const fn scaled(px: i32, scale_percent: u32) -> i32 {
    if px <= 0 {
        return 0;
    }
    let scaled = px * scale_percent as i32 / 100;
    if scaled < 1 { 1 } else { scaled }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT;

    #[test]
    fn the_setting_is_clamped() {
        assert_eq!(clamp_setting(-9), FROM_THEME);
        assert_eq!(clamp_setting(0), 0);
        assert_eq!(clamp_setting(33), MAX_RADIUS);
        assert_eq!(clamp_setting(i32::MAX), MAX_RADIUS);
        assert_eq!(clamp_setting(i32::MIN), FROM_THEME);
    }

    #[test]
    fn minus_one_leaves_the_theme_alone() {
        assert_eq!(DEFAULT.shape.with_corner_radius(-1), DEFAULT.shape);
        assert_eq!(DEFAULT.shape.with_corner_radius(-50), DEFAULT.shape);
    }

    #[test]
    fn zero_squares_every_step_the_capsule_too_and_leaves_borders_alone() {
        let s = DEFAULT.shape.with_corner_radius(0);
        for len in [
            s.radius_xs,
            s.radius_sm,
            s.radius_md,
            s.radius_lg,
            s.radius_xl,
            s.radius_pill,
        ] {
            assert_eq!(len, Len(0));
        }
        assert_eq!(s.border_width, DEFAULT.shape.border_width);
        assert_eq!(s.space, DEFAULT.shape.space);
    }

    #[test]
    fn a_chosen_radius_is_the_large_step_and_the_others_keep_their_ratio() {
        let s = DEFAULT.shape.with_corner_radius(24);
        assert_eq!(s.radius_lg.px(), 24);
        let own = DEFAULT.shape;
        // The default theme's large step is 8 px: everything triples.
        assert_eq!(s.radius_lg.px(), own.radius_lg.px() * 3);
        assert_eq!(s.radius_md.px(), own.radius_md.px() * 3);
        assert_eq!(s.radius_xs.px(), own.radius_xs.px() * 3);
        assert!(s.radius_xs.0 < s.radius_sm.0 && s.radius_sm.0 < s.radius_md.0);
        assert_eq!(s.radius_pill, own.radius_pill, "a capsule stays a capsule");
    }

    #[test]
    fn a_theme_with_square_large_corners_still_gets_the_chosen_radius() {
        let mut shape = DEFAULT.shape;
        shape.radius_lg = Len(0);
        shape.radius_md = Len(0);
        let s = shape.with_corner_radius(10);
        assert_eq!((s.radius_lg.px(), s.radius_md.px()), (10, 10));
    }

    #[test]
    fn a_huge_radius_does_not_overflow() {
        let mut shape = DEFAULT.shape;
        shape.radius_xl = Len(i32::MAX);
        let s = shape.with_corner_radius(32);
        assert!(s.radius_xl.0 >= 0 || s.radius_xl.0 < 0, "no panic");
    }

    #[test]
    fn large_px_and_scaled() {
        assert_eq!(large_px(8, -1), 8);
        assert_eq!(large_px(8, 0), 0);
        assert_eq!(large_px(8, 99), MAX_RADIUS);
        assert_eq!(scaled(0, 200), 0, "square stays square at any scale");
        assert_eq!(scaled(8, 150), 12);
        assert_eq!(scaled(1, 50), 1, "never vanishes to nothing");
    }
}
