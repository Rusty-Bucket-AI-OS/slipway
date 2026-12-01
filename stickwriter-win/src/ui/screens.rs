// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The other screens' drawing**: checking and writing (a stage in words and a bar), the confirm (Cancel first and
//! focused), done (the boot-menu keys and the manual link) and failed (the reason and Back).

use stickwriter::Progress;

use crate::ui::controls::Control;
use crate::ui::draw::{Align, Draw, Rect, TextRole};
use crate::ui::layout::{Canvas, Kind};
use crate::ui::state::State;
use crate::ui::view::Body;
use crate::ui::words;

/// A heading at the top of the body; returns the y below it.
fn heading(c: &mut Canvas<'_>, body: &Body, text: &str) -> i32 {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let h = m.line(ts.lg, ts.leading_snug);
    let rect = Rect::new(body.area.x, body.area.y, body.area.w, h);
    c.text(
        rect,
        text,
        TextRole::Heading,
        ts.lg,
        ts.weight_semibold,
        p.text_strong,
        p.bg_surface,
        Align::Left,
    );
    rect.y + h + m.space(4)
}

/// A wrapped paragraph of `lines` body lines; returns the y below it.
fn paragraph(c: &mut Canvas<'_>, body: &Body, y: i32, text: &str, lines: i32) -> i32 {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let rect = Rect::new(body.area.x, y, body.area.w, lines * m.body_line());
    c.text(
        rect,
        text,
        TextRole::Body,
        ts.base,
        ts.weight_regular,
        p.text_primary,
        p.bg_surface,
        Align::Wrap,
    );
    rect.y + rect.h + m.space(4)
}

/// Buttons right-aligned on the bottom edge, in order left to right.
fn buttons(c: &mut Canvas<'_>, body: &Body, list: &[(Control, Kind)], writing: bool) {
    let m = c.m;
    let (bw, bh, gap) = (m.button_w(), m.button_h(), m.space(3));
    let mut x = body.right - bw * list.len() as i32 - gap * (list.len() as i32 - 1);
    for (control, kind) in list {
        let rect = Rect::new(x, body.bottom - bh, bw, bh);
        c.button(rect, *control, words::label(*control, writing), *kind, true);
        x += bw + gap;
    }
}

pub(crate) fn working(
    c: &mut Canvas<'_>,
    body: &Body,
    writing: bool,
    progress: Option<&Progress>,
    stopping: bool,
) {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let mut y = heading(
        c,
        body,
        if writing {
            words::WRITING
        } else {
            words::CHECKING
        },
    );
    let line = progress.map_or_else(|| "Starting…".to_string(), words::progress);
    let rect = Rect::new(body.area.x, y, body.area.w, m.body_line());
    c.text(
        rect,
        &line,
        TextRole::Body,
        ts.base,
        ts.weight_regular,
        p.text_primary,
        p.bg_surface,
        Align::Left,
    );
    y += m.body_line() + m.space(3);
    let bar = Rect::new(body.area.x, y, body.area.w, m.space(2));
    c.frame.items.push(Draw::Progress {
        rect: bar,
        radius: m.px(m.t.shape.radius_pill).min(bar.h / 2),
        permille: progress.map_or(0, Progress::permille),
        track: p.bg_inset,
        fill: p.accent_primary,
    });
    y += bar.h + m.space(3);
    let hint = match (stopping, writing) {
        (true, true) => format!("{} {}", words::STOPPING, "The stick will be left blank."),
        (true, false) => words::STOPPING.to_string(),
        (false, true) => words::DONT_UNPLUG.to_string(),
        (false, false) => String::new(),
    };
    if !hint.is_empty() {
        let rect = Rect::new(body.area.x, y, body.area.w, m.small_line());
        c.text(
            rect,
            &hint,
            TextRole::Hint,
            ts.sm,
            ts.weight_regular,
            p.text_secondary,
            p.bg_surface,
            Align::Left,
        );
    }
    if !stopping {
        buttons(c, body, &[(Control::Cancel, Kind::Secondary)], writing);
    }
}

pub(crate) fn confirm(c: &mut Canvas<'_>, state: &State, body: &Body) {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let name = state
        .chosen_listed()
        .map(|l| l.disk.display_name())
        .unwrap_or_default();
    let question = words::confirm(&name);
    let lh = m.line(ts.lg, ts.leading_snug);
    let mut y = body.area.y;
    // The question, with the stick's name on its own line in the strong color.
    let (before, after) = question
        .split_once(&name)
        .unwrap_or((question.as_str(), ""));
    let parts = [
        (before.trim_end(), p.text_primary, ts.weight_regular),
        (name.as_str(), p.text_strong, ts.weight_bold),
        (
            after.trim_start_matches('.').trim(),
            p.text_primary,
            ts.weight_regular,
        ),
    ];
    for (text, color, weight) in parts {
        let rect = Rect::new(body.area.x, y, body.area.w, lh);
        c.text(
            rect,
            text,
            TextRole::Body,
            ts.lg,
            weight,
            color,
            p.bg_surface,
            Align::Left,
        );
        y += lh;
    }
    y += m.space(4);
    if let Some(checked) = state.checked() {
        let rect = Rect::new(body.area.x, y, body.area.w, m.small_line());
        let text = words::checked(&checked.label, checked.size);
        c.text(
            rect,
            &text,
            TextRole::Hint,
            ts.sm,
            ts.weight_regular,
            p.text_secondary,
            p.bg_surface,
            Align::Left,
        );
    }
    buttons(
        c,
        body,
        &[
            (Control::Cancel, Kind::Secondary),
            (Control::Write, Kind::Primary),
        ],
        false,
    );
}

pub(crate) fn done(c: &mut Canvas<'_>, body: &Body) {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let y = heading(c, body, words::DONE_HEADING);
    let y = paragraph(c, body, y, words::DONE_BODY, 3);
    let rect = Rect::new(body.area.x, y, body.area.w, m.body_line());
    c.text(
        rect,
        words::MANUAL_LINK,
        TextRole::Link,
        ts.base,
        ts.weight_semibold,
        p.accent_primary,
        p.bg_surface,
        Align::Left,
    );
    c.ring(Control::ManualLink, rect, m.px(m.t.shape.radius_xs));
    c.hit(rect, Control::ManualLink);
    buttons(c, body, &[(Control::Close, Kind::Primary)], false);
}

pub(crate) fn failed(c: &mut Canvas<'_>, body: &Body, title: &str, reason: &str) {
    let y = heading(c, body, title);
    paragraph(c, body, y, reason, 5);
    buttons(
        c,
        body,
        &[
            (Control::Close, Kind::Secondary),
            (Control::Back, Kind::Primary),
        ],
        false,
    );
}
