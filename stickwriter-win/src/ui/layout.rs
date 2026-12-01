// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The view model's building blocks**: theme lengths in pixels at the window's DPI, and the controls (buttons, radio
//! options, the focus ring) drawn from theme tokens only.
//!
//! Values with no token of their own are derived from one: a button is [`space`](theme::roles::Shape::space)`[10]` wide
//! and one body line plus `space[2]` above and below tall; a progress bar is `space[2]` tall; the radio dot is one body
//! size across.

use theme::Color;
use theme::roles::{Len, Theme};

use crate::ui::controls::Control;
use crate::ui::draw::{Align, Draw, Frame, Hit, Rect, TextRole};

/// Theme lengths in pixels at a DPI (96 is 100%).
#[derive(Clone, Copy)]
pub(crate) struct Metrics<'t> {
    pub t: &'t Theme,
    pub dpi: u32,
}

impl Metrics<'_> {
    /// A theme length (1/64 px at 96 DPI) in pixels at this DPI, rounded.
    pub fn px(&self, len: Len) -> i32 {
        let scaled = i64::from(len.0) * i64::from(self.dpi);
        let unit = 64 * 96;
        i32::try_from((scaled + unit / 2).div_euclid(unit)).unwrap_or(i32::MAX)
    }

    /// Spacing step `i` (0 to 10) in pixels.
    pub fn space(&self, i: usize) -> i32 {
        self.px(self.t.shape.space[i.min(10)])
    }

    /// The height of one line of `size` at `leading` (thousandths).
    pub fn line(&self, size: Len, leading: i32) -> i32 {
        self.px(size) * leading / 1000
    }

    /// A body line at normal leading.
    pub fn body_line(&self) -> i32 {
        self.line(self.t.type_scale.base, self.t.type_scale.leading_normal)
    }

    /// A small line at normal leading.
    pub fn small_line(&self) -> i32 {
        self.line(self.t.type_scale.sm, self.t.type_scale.leading_normal)
    }

    /// A button's height.
    pub fn button_h(&self) -> i32 {
        self.body_line() + 2 * self.space(2)
    }

    /// A button's width.
    pub fn button_w(&self) -> i32 {
        self.space(10)
    }
}

/// A button's look.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Primary,
    Secondary,
}

/// A frame being built.
pub(crate) struct Canvas<'t> {
    pub m: Metrics<'t>,
    pub frame: Frame,
    pub focus: Control,
}

impl<'t> Canvas<'t> {
    pub fn new(m: Metrics<'t>, focus: Control) -> Self {
        Self {
            m,
            frame: Frame::default(),
            focus,
        }
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.frame.items.push(Draw::Fill { rect, color });
    }

    pub fn round(&mut self, rect: Rect, radius: i32, fill: Color, border: Option<(i32, Color)>) {
        self.frame.items.push(Draw::Round {
            rect,
            radius,
            fill,
            border,
        });
    }

    /// A text of `size` and `weight`, `color` on `on`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        rect: Rect,
        text: &str,
        role: TextRole,
        size: Len,
        weight: u16,
        color: Color,
        on: Color,
        align: Align,
    ) {
        self.frame.items.push(Draw::Text {
            rect,
            text: text.to_string(),
            role,
            size: self.m.px(size),
            weight,
            color,
            on,
            align,
        });
    }

    pub fn hit(&mut self, rect: Rect, control: Control) {
        self.frame.hits.push(Hit { rect, control });
    }

    /// The focus ring around `rect` when `control` has the focus.
    pub fn ring(&mut self, control: Control, rect: Rect, radius: i32) {
        if self.focus != control {
            return;
        }
        let gap = self.m.space(1);
        self.frame.items.push(Draw::FocusRing {
            rect: rect.inflate(gap),
            radius: radius + gap,
            width: self.m.px(self.m.t.shape.border_width_bold),
            color: self.m.t.palette.focus_ring,
            control,
        });
    }

    /// A button with its label, ring and (when enabled) its click area.
    pub fn button(&mut self, rect: Rect, control: Control, label: &str, kind: Kind, enabled: bool) {
        let p = &self.m.t.palette;
        let radius = self.m.px(self.m.t.shape.radius_md);
        let border = self.m.px(self.m.t.shape.border_width);
        let (fill, text, edge) = match (enabled, kind) {
            (false, _) => (p.bg_raised, p.text_disabled, p.border_subtle),
            (true, Kind::Primary) => (p.accent_primary, p.on_accent_primary, p.accent_primary),
            (true, Kind::Secondary) => (p.bg_raised, p.text_primary, p.border_control),
        };
        self.round(rect, radius, fill, Some((border, edge)));
        let ts = &self.m.t.type_scale;
        self.text(
            rect,
            label,
            TextRole::Button,
            ts.base,
            ts.weight_semibold,
            text,
            fill,
            Align::Center,
        );
        if enabled {
            self.ring(control, rect, radius);
            self.hit(rect, control);
        }
    }

    /// A radio option: a well with a dot and a label; the chosen one has an accent edge and a filled dot.
    pub fn radio(&mut self, rect: Rect, control: Control, label: &str, chosen: bool) {
        let p = self.m.t.palette;
        let shape = self.m.t.shape;
        let ts = self.m.t.type_scale;
        let radius = self.m.px(shape.radius_md);
        let edge = if chosen {
            (self.m.px(shape.border_width_bold), p.border_accent)
        } else {
            (self.m.px(shape.border_width), p.border_default)
        };
        self.round(rect, radius, p.bg_inset, Some(edge));
        let pad = self.m.space(3);
        let d = self.m.px(ts.base);
        let dot = Rect::new(rect.x + pad, rect.y + (rect.h - d) / 2, d, d);
        let pill = self.m.px(shape.radius_pill).min(d / 2);
        self.round(
            dot,
            pill,
            p.bg_inset,
            Some((self.m.px(shape.border_width_bold), p.border_control)),
        );
        if chosen {
            let inner = Rect::new(dot.x + d / 4, dot.y + d / 4, d - d / 2, d - d / 2);
            self.round(inner, pill / 2, p.accent_primary, None);
        }
        let text_x = dot.x + d + self.m.space(3);
        let text_rect = Rect::new(text_x, rect.y, rect.x + rect.w - text_x - pad, rect.h);
        self.text(
            text_rect,
            label,
            TextRole::Body,
            ts.base,
            ts.weight_regular,
            p.text_primary,
            p.bg_inset,
            Align::Left,
        );
        self.ring(control, rect, radius);
        self.hit(rect, control);
    }
}
