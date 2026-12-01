// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Painting a frame with GDI**, double-buffered: every draw item of the view model into a memory bitmap, then one copy
//! to the window, so nothing flickers. Text is in the theme's own face (Space Grotesk, carried inside the program and
//! registered by `win/fonts.rs`) at the theme's sizes.

use std::collections::HashMap;
use std::ptr;

use theme::Color;
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC,
    DeleteObject, DrawTextW, FF_SWISS, FillRect, GetStockObject, HDC, HFONT, HGDIOBJ, NULL_BRUSH,
    NULL_PEN, OUT_DEFAULT_PRECIS, PS_INSIDEFRAME, RoundRect, SRCCOPY, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};

use crate::ui::draw::{Align, Draw, Frame, Rect};
use crate::ui::fonts;
use crate::win::handle::wide;

fn colorref(c: Color) -> COLORREF {
    u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16)
}

fn win_rect(r: Rect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

/// The fonts made so far, by pixel size and weight.
#[derive(Default)]
pub struct Painter {
    fonts: HashMap<(i32, u16), HFONT>,
}

impl Drop for Painter {
    fn drop(&mut self) {
        for font in self.fonts.values() {
            // SAFETY: each font was made by CreateFontW, is no longer selected, and is deleted once.
            unsafe { DeleteObject(*font) };
        }
    }
}

impl Painter {
    fn font(&mut self, size: i32, weight: u16) -> HFONT {
        *self.fonts.entry((size, weight)).or_insert_with(|| {
            let face = wide(fonts::face(&theme::DEEP_SEA));
            // SAFETY: `face` is NUL-terminated; every other argument is a plain number.
            unsafe {
                CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    i32::from(weight),
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    (DEFAULT_PITCH | FF_SWISS) as u32,
                    face.as_ptr(),
                )
            }
        })
    }

    /// Paints `frame` (`width` by `height` pixels) onto `hdc` through a memory bitmap.
    pub(crate) fn paint(&mut self, hdc: HDC, frame: &Frame, width: i32, height: i32) {
        // SAFETY: `hdc` is the window's paint DC for this call; the memory DC and bitmap are made, used, restored and
        // deleted here.
        unsafe {
            let mem = CreateCompatibleDC(hdc);
            let bitmap = CreateCompatibleBitmap(hdc, width.max(1), height.max(1));
            let old = SelectObject(mem, bitmap);
            SetBkMode(mem, TRANSPARENT as i32);
            for item in &frame.items {
                self.item(mem, item);
            }
            BitBlt(hdc, 0, 0, width, height, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bitmap);
            DeleteDC(mem);
        }
    }

    fn item(&mut self, dc: HDC, item: &Draw) {
        match item {
            Draw::Fill { rect, color } => fill(dc, *rect, *color),
            Draw::Round {
                rect,
                radius,
                fill,
                border,
            } => round(dc, *rect, *radius, Some(*fill), *border),
            Draw::FocusRing {
                rect,
                radius,
                width,
                color,
                ..
            } => round(dc, *rect, *radius, None, Some((*width, *color))),
            Draw::Progress {
                rect,
                radius,
                permille,
                track,
                fill,
            } => {
                round(dc, *rect, *radius, Some(*track), None);
                let done = (i64::from(rect.w) * i64::from(*permille) / 1000) as i32;
                if done > 0 {
                    let bar = Rect::new(rect.x, rect.y, done.max(rect.h), rect.h);
                    round(dc, bar, *radius, Some(*fill), None);
                }
            }
            Draw::Text {
                rect,
                text,
                size,
                weight,
                color,
                align,
                ..
            } => {
                let font = self.font(*size, *weight);
                text_at(dc, font, *rect, text, *color, *align);
            }
        }
    }
}

fn fill(dc: HDC, rect: Rect, color: Color) {
    let r = win_rect(rect);
    // SAFETY: the brush is made, used on the memory DC and deleted here.
    unsafe {
        let brush = CreateSolidBrush(colorref(color));
        FillRect(dc, &r, brush);
        DeleteObject(brush);
    }
}

fn round(dc: HDC, rect: Rect, radius: i32, fill: Option<Color>, border: Option<(i32, Color)>) {
    // SAFETY: the pen and brush are made (or stock), selected, used and restored here; made ones are deleted.
    unsafe {
        let brush: HGDIOBJ = match fill {
            Some(c) => CreateSolidBrush(colorref(c)),
            None => GetStockObject(NULL_BRUSH),
        };
        let pen: HGDIOBJ = match border {
            Some((w, c)) if w > 0 => CreatePen(PS_INSIDEFRAME, w, colorref(c)),
            _ => GetStockObject(NULL_PEN),
        };
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, pen);
        // A null pen leaves the right and bottom edge one pixel short; one more covers it.
        let extra = i32::from(border.is_none_or(|(w, _)| w <= 0));
        RoundRect(
            dc,
            rect.x,
            rect.y,
            rect.x + rect.w + extra,
            rect.y + rect.h + extra,
            2 * radius,
            2 * radius,
        );
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        if fill.is_some() {
            DeleteObject(brush);
        }
        if border.is_some_and(|(w, _)| w > 0) {
            DeleteObject(pen);
        }
    }
}

fn text_at(dc: HDC, font: HFONT, rect: Rect, text: &str, color: Color, align: Align) {
    let flags = match align {
        Align::Left => DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        Align::Center => DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        Align::Wrap => DT_LEFT | DT_WORDBREAK,
    } | DT_NOPREFIX;
    let mut r = win_rect(rect);
    let words: Vec<u16> = text.encode_utf16().collect();
    let len = i32::try_from(words.len()).unwrap_or(i32::MAX);
    // SAFETY: the font is a live GDI font; `words` is valid for `len` units and `r` is a valid rectangle; the old font
    // is put back.
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, colorref(color));
        DrawTextW(
            dc,
            if words.is_empty() {
                ptr::null()
            } else {
                words.as_ptr()
            },
            len,
            &mut r,
            flags,
        );
        SelectObject(dc, old);
    }
}
