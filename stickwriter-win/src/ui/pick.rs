// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The Pick screen's drawing**: the stick list (a too-small stick drawn disabled, with its reason), the two image
//! choices, the notices, and Continue.

use crate::devices::Listed;
use crate::identity::DiskIdentity;
use crate::ui::controls::Control;
use crate::ui::draw::{Align, Rect, TextRole};
use crate::ui::input::Source;
use crate::ui::layout::{Canvas, Kind};
use crate::ui::state::State;
use crate::ui::view::Body;
use crate::ui::words;

/// How many stick rows show at once (the chosen one is kept in view).
pub(crate) const MAX_ROWS: usize = 3;

pub(crate) fn draw(c: &mut Canvas<'_>, state: &State, body: &Body) {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let area = body.area;
    let bh = m.button_h();
    let bw = m.button_w();
    // The stick heading, with Refresh at its right.
    let head = Rect::new(area.x, area.y, area.w - bw - m.space(3), bh);
    c.text(
        head,
        words::PICK_STICK,
        TextRole::Heading,
        ts.sm,
        ts.weight_semibold,
        p.text_secondary,
        p.bg_surface,
        Align::Left,
    );
    let refresh = Rect::new(area.x + area.w - bw, area.y, bw, bh);
    c.button(
        refresh,
        Control::Refresh,
        words::label(Control::Refresh, false),
        Kind::Secondary,
        true,
    );
    let mut y = area.y + bh + m.space(2);
    y = disk_list(c, state, area, y);
    y += m.space(5);
    let head = Rect::new(area.x, y, area.w, m.small_line());
    c.text(
        head,
        words::PICK_IMAGE,
        TextRole::Heading,
        ts.sm,
        ts.weight_semibold,
        p.text_secondary,
        p.bg_surface,
        Align::Left,
    );
    y += m.small_line() + m.space(2);
    let file_label = match state.source() {
        Source::File(path) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{} ({name})", words::IMAGE_FILE)
        }
        Source::Latest => words::IMAGE_FILE.to_string(),
    };
    let opt_h = bh;
    let latest = *state.source() == Source::Latest;
    c.radio(
        Rect::new(area.x, y, area.w, opt_h),
        Control::ImageLatest,
        words::IMAGE_LATEST,
        latest,
    );
    y += opt_h + m.space(2);
    c.radio(
        Rect::new(area.x, y, area.w, opt_h),
        Control::ImageFile,
        &file_label,
        !latest,
    );
    y += opt_h + m.space(3);
    let mut lines: Vec<(String, theme::Color, TextRole)> = Vec::new();
    if let Some(checked) = state.checked() {
        lines.push((
            words::checked(&checked.label, checked.size),
            p.success,
            TextRole::Hint,
        ));
    }
    if let Some(note) = state.note() {
        lines.push((note.to_string(), p.warning, TextRole::Notice));
    }
    if let Some(error) = state.list_error() {
        lines.push((error.to_string(), p.danger, TextRole::Notice));
    }
    for (text, color, role) in lines {
        let rect = Rect::new(area.x, y, area.w, m.small_line());
        c.text(
            rect,
            &text,
            role,
            ts.sm,
            ts.weight_regular,
            color,
            p.bg_surface,
            Align::Left,
        );
        y += m.small_line() + m.space(1);
    }
    let go = Rect::new(body.right - bw, body.bottom - bh, bw, bh);
    c.button(
        go,
        Control::Continue,
        words::label(Control::Continue, false),
        Kind::Primary,
        state.can_continue(),
    );
}

/// The list's well and rows; returns the y below it.
fn disk_list(c: &mut Canvas<'_>, state: &State, area: Rect, y: i32) -> i32 {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let pad = m.space(2);
    let row_h = m.body_line() + m.small_line() + 2 * pad;
    let gap = m.space(1);
    let rows_h = MAX_ROWS as i32 * row_h + (MAX_ROWS as i32 - 1) * gap;
    let well = Rect::new(area.x, y, area.w, rows_h + 2 * gap);
    let radius = m.px(m.t.shape.radius_md);
    c.round(
        well,
        radius,
        p.bg_inset,
        Some((m.px(m.t.shape.border_width), p.border_default)),
    );
    let listed = state.listed();
    if listed.is_empty() {
        let text = if state.listed_yet() {
            words::NO_STICKS
        } else {
            words::LOOKING
        };
        let rect = Rect::new(well.x + m.space(3), well.y, well.w - 2 * m.space(3), well.h);
        c.text(
            rect,
            text,
            TextRole::Hint,
            ts.base,
            ts.weight_regular,
            p.text_secondary,
            p.bg_inset,
            Align::Center,
        );
        return well.y + well.h;
    }
    let chosen = state.chosen();
    let at = chosen
        .and_then(|id| {
            listed
                .iter()
                .position(|l| DiskIdentity::from(&l.disk) == *id)
        })
        .unwrap_or(0);
    let first = at.saturating_sub(MAX_ROWS - 1);
    for (i, entry) in listed.iter().skip(first).take(MAX_ROWS).enumerate() {
        let row = Rect::new(
            well.x + gap,
            well.y + gap + i as i32 * (row_h + gap),
            well.w - 2 * gap,
            row_h,
        );
        let is_chosen = chosen.is_some_and(|id| *id == DiskIdentity::from(&entry.disk));
        disk_row(c, row, entry, is_chosen);
    }
    c.ring(Control::DiskList, well, radius);
    well.y + well.h
}

fn disk_row(c: &mut Canvas<'_>, row: Rect, entry: &Listed, chosen: bool) {
    let m = c.m;
    let (p, ts) = (m.t.palette, m.t.type_scale);
    let radius = m.px(m.t.shape.radius_sm);
    let fill = if chosen { p.bg_raised } else { p.bg_inset };
    let border = chosen.then(|| (m.px(m.t.shape.border_width_bold), p.border_accent));
    c.round(row, radius, fill, border);
    let pad = m.space(3);
    let name_rect = Rect::new(
        row.x + pad,
        row.y + m.space(2),
        row.w - 2 * pad,
        m.body_line(),
    );
    let sub_rect = Rect::new(
        name_rect.x,
        name_rect.y + m.body_line(),
        name_rect.w,
        m.small_line(),
    );
    let name = entry.disk.display_name();
    match entry.listing.reason() {
        None => {
            c.text(
                name_rect,
                &name,
                TextRole::Body,
                ts.base,
                ts.weight_semibold,
                p.text_primary,
                fill,
                Align::Left,
            );
            let sub = format!("USB stick, disk {}", entry.disk.number);
            c.text(
                sub_rect,
                &sub,
                TextRole::Hint,
                ts.sm,
                ts.weight_regular,
                p.text_secondary,
                fill,
                Align::Left,
            );
            c.hit(row, Control::Disk(entry.disk.number));
        }
        Some(reason) => {
            c.text(
                name_rect,
                &name,
                TextRole::Body,
                ts.base,
                ts.weight_semibold,
                p.text_disabled,
                fill,
                Align::Left,
            );
            c.text(
                sub_rect,
                &reason,
                TextRole::Hint,
                ts.sm,
                ts.weight_regular,
                p.text_secondary,
                fill,
                Align::Left,
            );
        }
    }
}
