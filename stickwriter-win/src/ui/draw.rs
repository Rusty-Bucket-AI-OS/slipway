// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Draw items**: what the view model asks the shell to paint, in pixels, back to front, and the named areas a click
//! lands on.

use theme::Color;

use crate::ui::controls::Control;

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// A rectangle.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Whether the point is inside.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// Grown by `by` on every side.
    pub fn inflate(&self, by: i32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2 * by, self.h + 2 * by)
    }

    /// Whether `inner` lies wholly inside.
    pub fn encloses(&self, inner: &Rect) -> bool {
        inner.x >= self.x
            && inner.y >= self.y
            && inner.x + inner.w <= self.x + self.w
            && inner.y + inner.h <= self.y + self.h
    }
}

/// How a text sits in its rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Left, vertically centered on one line.
    Left,
    /// Centered, vertically centered on one line.
    Center,
    /// Left, wrapped at words from the top.
    Wrap,
}

/// What a text is, for the shell (and an accessibility layer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    /// The window's heading.
    Title,
    /// A section heading.
    Heading,
    /// Ordinary text.
    Body,
    /// Smaller, secondary text.
    Hint,
    /// A button's label.
    Button,
    /// A link.
    Link,
    /// A notice that needs attention.
    Notice,
}

/// One thing to paint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Draw {
    /// A filled rectangle.
    Fill {
        /// Where.
        rect: Rect,
        /// The color.
        color: Color,
    },
    /// A filled rounded rectangle with an optional border.
    Round {
        /// Where.
        rect: Rect,
        /// The corner radius.
        radius: i32,
        /// The fill.
        fill: Color,
        /// The border's width and color, if any.
        border: Option<(i32, Color)>,
    },
    /// A text.
    Text {
        /// Where.
        rect: Rect,
        /// The words.
        text: String,
        /// What it is.
        role: TextRole,
        /// The size in pixels.
        size: i32,
        /// The weight (400 regular, 600 semibold).
        weight: u16,
        /// The color.
        color: Color,
        /// The color under it (for the contrast check).
        on: Color,
        /// How it sits.
        align: Align,
    },
    /// The keyboard focus ring around a control.
    FocusRing {
        /// Where (already outside the control).
        rect: Rect,
        /// The corner radius.
        radius: i32,
        /// The line width.
        width: i32,
        /// The color.
        color: Color,
        /// The focused control.
        control: Control,
    },
    /// A progress bar.
    Progress {
        /// Where.
        rect: Rect,
        /// The corner radius.
        radius: i32,
        /// How far, in thousandths.
        permille: u32,
        /// The track's color.
        track: Color,
        /// The done part's color.
        fill: Color,
    },
}

/// A named area a click lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// Where.
    pub rect: Rect,
    /// The control.
    pub control: Control,
}

/// One painted frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frame {
    /// What to paint, back to front.
    pub items: Vec<Draw>,
    /// Where clicks land, front last.
    pub hits: Vec<Hit>,
}

impl Frame {
    /// The control under a point (the frontmost).
    pub fn hit(&self, x: i32, y: i32) -> Option<Control> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.control)
    }

    /// Where the control with this name is (decision 535: tests and proofs find controls by name).
    pub fn rect_of(&self, name: &str) -> Option<Rect> {
        self.hits
            .iter()
            .find(|h| h.control.name() == name)
            .map(|h| h.rect)
    }

    /// Every text, in paint order.
    pub fn texts(&self) -> impl Iterator<Item = &Draw> {
        self.items.iter().filter(|d| matches!(d, Draw::Text { .. }))
    }

    /// Whether some text contains `needle`.
    pub fn shows(&self, needle: &str) -> bool {
        self.texts()
            .any(|d| matches!(d, Draw::Text { text, .. } if text.contains(needle)))
    }
}
