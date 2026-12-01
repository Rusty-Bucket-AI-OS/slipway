// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The view model**: the state and a theme in, a [`Frame`] of draw items in pixels out, for a window of a given size and
//! DPI. Colors come from the palette, sizes from the type scale and the spacing scale (see `layout.rs` for the few
//! values derived from a token).
//!
//! The page is the theme's page color; one card (the surface color, the large radius) holds the title, the screen's
//! content, and its buttons in the bottom-right corner.

use theme::roles::Theme;

use crate::ui::draw::{Align, Frame, Rect, TextRole};
use crate::ui::layout::{Canvas, Metrics};
use crate::ui::state::{Screen, State};
use crate::ui::{pick, screens, words};

/// The window's client size the shell opens with, in pixels at `dpi`: the large card's width plus the page margins, and
/// the medium card width plus `space[8]` tall (derived: the Pick screen with three sticks fits).
pub fn preferred_size(theme: &Theme, dpi: u32) -> (i32, i32) {
    let m = Metrics { t: theme, dpi };
    let margin = m.space(6);
    (
        m.px(theme.shape.card_width_lg) + 2 * margin,
        m.px(theme.shape.card_width_md) + m.space(8),
    )
}

/// The inner area of the card a screen draws into, and where its buttons sit.
pub(crate) struct Body {
    /// The content area (below the title).
    pub area: Rect,
    /// The bottom edge buttons sit on.
    pub bottom: i32,
    /// The right edge buttons end at.
    pub right: i32,
}

/// The frame for `state` in a `width` by `height` window at `dpi`.
pub fn view(state: &State, theme: &Theme, width: i32, height: i32, dpi: u32) -> Frame {
    let m = Metrics {
        t: theme,
        dpi: dpi.max(1),
    };
    let mut c = Canvas::new(m, state.focus());
    let p = theme.palette;
    c.fill(Rect::new(0, 0, width, height), p.bg_page);
    let margin = m.space(6);
    let card_w = m
        .px(theme.shape.card_width_lg)
        .min(width - 2 * margin)
        .max(0);
    let card = Rect::new(
        (width - card_w) / 2,
        margin,
        card_w,
        (height - 2 * margin).max(0),
    );
    c.round(
        card,
        m.px(theme.shape.radius_lg),
        p.bg_surface,
        Some((m.px(theme.shape.border_width), p.border_subtle)),
    );
    let pad = m.space(6);
    let ts = theme.type_scale;
    let title_h = m.line(ts.xl, ts.leading_tight);
    let title = Rect::new(card.x + pad, card.y + pad, card.w - 2 * pad, title_h);
    c.text(
        title,
        words::TITLE,
        TextRole::Title,
        ts.xl,
        ts.weight_semibold,
        p.text_strong,
        p.bg_surface,
        Align::Left,
    );
    let top = title.y + title_h + m.space(5);
    let body = Body {
        area: Rect::new(title.x, top, title.w, (card.y + card.h - pad - top).max(0)),
        bottom: card.y + card.h - pad,
        right: card.x + card.w - pad,
    };
    match state.screen() {
        Screen::Pick => pick::draw(&mut c, state, &body),
        Screen::Checking { progress, stopping } => {
            screens::working(&mut c, &body, false, progress.as_ref(), *stopping)
        }
        Screen::Writing { progress, stopping } => {
            screens::working(&mut c, &body, true, progress.as_ref(), *stopping)
        }
        Screen::Confirm => screens::confirm(&mut c, state, &body),
        Screen::Done => screens::done(&mut c, &body),
        Screen::Failed { heading, reason } => screens::failed(&mut c, &body, heading, reason),
    }
    c.frame
}
