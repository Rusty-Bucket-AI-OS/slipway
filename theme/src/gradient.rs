// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gradient roles: a gradient's shape (linear at an angle, or radial with a center and a size,
//! as CSS Images 3 lays them out) and its color stops. Re-exported from [`crate::roles`].

use core::fmt;

use crate::color::Color;
use crate::limits::MAX_STOPS;

/// One color stop of a gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GradientStop {
    /// Position along the gradient in thousandths (0 to 1000).
    pub at: u16,
    /// The color there.
    pub color: Color,
}

/// The size of a radial gradient's ending shape (CSS `radial-gradient`'s `<size>` and `<ending-shape>`).
/// An extent keyword reaches a side or a corner of the box, as a circle or as an ellipse; explicit
/// radii are percentages of the box (an ellipse) or pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RadialSize {
    /// Touches the nearest side (both nearest sides, for an ellipse).
    ClosestSide {
        /// A circle rather than an ellipse.
        circle: bool,
    },
    /// Passes through the nearest corner.
    ClosestCorner {
        /// A circle rather than an ellipse.
        circle: bool,
    },
    /// Touches the farthest side.
    FarthestSide {
        /// A circle rather than an ellipse.
        circle: bool,
    },
    /// Passes through the farthest corner (CSS's default).
    FarthestCorner {
        /// A circle rather than an ellipse.
        circle: bool,
    },
    /// An ellipse with radii in thousandths of the box's width (`rx`) and height (`ry`).
    Percent {
        /// The horizontal radius.
        rx: i16,
        /// The vertical radius.
        ry: i16,
    },
    /// Radii in pixels (a circle has `rx == ry`).
    Pixels {
        /// The horizontal radius.
        rx: i16,
        /// The vertical radius.
        ry: i16,
    },
}

impl RadialSize {
    /// CSS's default: an ellipse to the farthest corner.
    pub const DEFAULT: RadialSize = RadialSize::FarthestCorner { circle: false };

    /// The ending shape's radii in pixels, `(rx, ry)`, for a box `w` by `h` pixels with the center at
    /// (`cx`, `cy`) pixels (which may be outside the box), as CSS Images 3 sizes it; each at least 1.
    /// An extent ellipse keeps the aspect ratio of its sides: through a corner it is that side
    /// ellipse times the square root of two.
    pub fn radii(self, cx: i64, cy: i64, w: i64, h: i64) -> (i64, i64) {
        let (left, right, top, bottom) = (cx.abs(), (w - cx).abs(), cy.abs(), (h - cy).abs());
        let (near_x, far_x) = (left.min(right), left.max(right));
        let (near_y, far_y) = (top.min(bottom), top.max(bottom));
        let root2 = |n: i64| n * 14_142 / 10_000;
        let hypot = |a: i64, b: i64| isqrt((a * a + b * b) as u64) as i64;
        let (rx, ry) = match self {
            Self::ClosestSide { circle: true } => {
                let r = near_x.min(near_y);
                (r, r)
            }
            Self::ClosestSide { circle: false } => (near_x, near_y),
            Self::FarthestSide { circle: true } => {
                let r = far_x.max(far_y);
                (r, r)
            }
            Self::FarthestSide { circle: false } => (far_x, far_y),
            Self::ClosestCorner { circle: true } => {
                let r = hypot(near_x, near_y);
                (r, r)
            }
            Self::ClosestCorner { circle: false } => (root2(near_x), root2(near_y)),
            Self::FarthestCorner { circle: true } => {
                let r = hypot(far_x, far_y);
                (r, r)
            }
            Self::FarthestCorner { circle: false } => (root2(far_x), root2(far_y)),
            Self::Percent { rx, ry } => (w * i64::from(rx) / 1000, h * i64::from(ry) / 1000),
            Self::Pixels { rx, ry } => (i64::from(rx), i64::from(ry)),
        };
        (rx.max(1), ry.max(1))
    }
}

/// The integer square root.
fn isqrt(n: u64) -> u64 {
    let mut root = 0u64;
    let mut bit = 1u64 << 62;
    let mut rest = n;
    while bit > rest {
        bit >>= 2;
    }
    while bit != 0 {
        if rest >= root + bit {
            rest -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

impl fmt::Debug for RadialSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A `const` expression: the generated themes print their roles with `Debug`.
        match self {
            Self::ClosestSide { circle } => {
                write!(f, "RadialSize::ClosestSide {{ circle: {circle} }}")
            }
            Self::ClosestCorner { circle } => {
                write!(f, "RadialSize::ClosestCorner {{ circle: {circle} }}")
            }
            Self::FarthestSide { circle } => {
                write!(f, "RadialSize::FarthestSide {{ circle: {circle} }}")
            }
            Self::FarthestCorner { circle } => {
                write!(f, "RadialSize::FarthestCorner {{ circle: {circle} }}")
            }
            Self::Percent { rx, ry } => write!(f, "RadialSize::Percent {{ rx: {rx}, ry: {ry} }}"),
            Self::Pixels { rx, ry } => write!(f, "RadialSize::Pixels {{ rx: {rx}, ry: {ry} }}"),
        }
    }
}

/// How a gradient is laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GradientKind {
    /// A linear gradient at `angle` degrees (CSS: 0 is up, 90 is right, 180 is down).
    Linear {
        /// The angle in degrees.
        angle: i16,
    },
    /// A radial gradient centered at (`x`, `y`) in thousandths of the box, with its ending shape's size.
    Radial {
        /// Center, x.
        x: i16,
        /// Center, y.
        y: i16,
        /// The ending shape and its size.
        size: RadialSize,
    },
}

impl fmt::Debug for GradientKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Linear { angle } => write!(f, "GradientKind::Linear {{ angle: {angle} }}"),
            Self::Radial { x, y, size } => {
                write!(
                    f,
                    "GradientKind::Radial {{ x: {x}, y: {y}, size: {size:?} }}"
                )
            }
        }
    }
}

/// A gradient: its shape and 2 to [`MAX_STOPS`] stops in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gradient {
    /// Linear or radial.
    pub kind: GradientKind,
    /// How many of `stops` are used.
    pub count: u8,
    /// The stops (the unused ones are zero).
    pub stops: [GradientStop; MAX_STOPS],
}

impl Gradient {
    /// The stops in use.
    pub fn stops(&self) -> &[GradientStop] {
        &self.stops[..usize::from(self.count)]
    }
}
