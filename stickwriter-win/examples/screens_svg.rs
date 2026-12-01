// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The window's screens as SVG**, for screenshots on a machine without Windows: drives the portable state machine to
//! each screen and writes its view model (the same draw items `win/paint.rs` paints with GDI) as an SVG file, its text in
//! the theme's face (Space Grotesk, as the program carries it).
//!
//! `cargo run -p rb-stickwriter-win --example screens_svg -- OUT_DIR` writes the five screens, and `key-NN.svg`: a whole run
//! driven by the keyboard alone, one frame per key or event (the frames of the proof video).

use std::fmt::Write as _;
use std::path::PathBuf;

use stickwriter::{Progress, Stage};
use stickwriter_win::devices::{Bus, DiskInfo};
use stickwriter_win::ui::draw::{Align, Draw};
use stickwriter_win::ui::view::{preferred_size, view};
use stickwriter_win::ui::{Control, Event, Input, Key, State};
use theme::{Color, DEEP_SEA};

fn disk(number: u32, vendor: &str, product: &str, gb: u64, letters: &[char]) -> DiskInfo {
    DiskInfo {
        number,
        bus: Bus::Usb,
        removable: true,
        vendor: vendor.into(),
        product: product.into(),
        serial: format!("SN{number}"),
        size_bytes: gb * 1_000_000_000,
        sector_size: 512,
        layout: None,
        letters: letters.to_vec(),
        holds_windows: false,
    }
}

fn rgb(c: Color) -> String {
    format!("rgb({},{},{})", c.r, c.g, c.b)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn item(svg: &mut String, d: &Draw) {
    let _ = match d {
        Draw::Fill { rect: r, color } => writeln!(
            svg,
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
            r.x,
            r.y,
            r.w,
            r.h,
            rgb(*color)
        ),
        Draw::Round {
            rect: r,
            radius,
            fill,
            border,
        } => {
            let stroke = border.map_or(String::new(), |(w, c)| {
                format!(r#" stroke="{}" stroke-width="{w}""#, rgb(c))
            });
            writeln!(
                svg,
                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{}"{stroke}/>"#,
                r.x,
                r.y,
                r.w,
                r.h,
                rgb(*fill)
            )
        }
        Draw::Text {
            rect: r,
            text,
            size,
            weight,
            color,
            align,
            ..
        } => {
            let (x, anchor) = match align {
                Align::Center => (r.x + r.w / 2, "middle"),
                _ => (r.x, "start"),
            };
            let y = match align {
                Align::Wrap => r.y + size,
                _ => r.y + r.h / 2 + size / 3,
            };
            let width = if matches!(align, Align::Wrap) { r.w } else { 0 };
            writeln!(
                svg,
                r#"<foreignObject x="{x}" y="{}" width="{}" height="{}" style="display:{}"><div xmlns="http://www.w3.org/1999/xhtml" style="font:{weight} {size}px 'Space Grotesk',sans-serif;color:{}">{}</div></foreignObject><text x="{x}" y="{y}" text-anchor="{anchor}" font-family="Space Grotesk, sans-serif" font-size="{size}" font-weight="{weight}" fill="{}" style="display:{}">{}</text>"#,
                r.y,
                width.max(1),
                r.h.max(1),
                if width > 0 { "block" } else { "none" },
                rgb(*color),
                escape(text),
                rgb(*color),
                if width > 0 { "none" } else { "block" },
                escape(text)
            )
        }
        Draw::FocusRing {
            rect: r,
            radius,
            width,
            color,
            ..
        } => writeln!(
            svg,
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="none" stroke="{}" stroke-width="{width}"/>"#,
            r.x,
            r.y,
            r.w,
            r.h,
            rgb(*color)
        ),
        Draw::Progress {
            rect: r,
            radius,
            permille,
            track,
            fill,
        } => writeln!(
            svg,
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{}"/><rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{}"/>"#,
            r.x,
            r.y,
            r.w,
            r.h,
            rgb(*track),
            r.x,
            r.y,
            i64::from(r.w) * i64::from(*permille) / 1000,
            r.h,
            rgb(*fill)
        ),
    };
}

fn svg_of(state: &State) -> String {
    let (w, h) = preferred_size(&DEEP_SEA, 96);
    let frame = view(state, &DEEP_SEA, w, h, 96);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    );
    for d in &frame.items {
        item(&mut svg, d);
    }
    svg.push_str("</svg>\n");
    svg
}

fn main() -> std::io::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out)?;
    let disks = vec![
        disk(2, "SanDisk", "Ultra", 32, &['E']),
        disk(3, "Kingston", "DataTraveler", 64, &['F', 'G']),
        disk(4, "Generic", "Flash Disk", 1, &['H']),
    ];
    let (mut s, _) = State::new();
    s.update(Input::Backend(Event::DisksListed(disks)));
    s.update(Input::Click(Control::Disk(2)));
    std::fs::write(out.join("1-pick.svg"), svg_of(&s))?;
    s.update(Input::Click(Control::Continue));
    s.update(Input::Backend(Event::Progress(Progress {
        stage: Stage::Checking,
        done: 4,
        total: 10,
    })));
    std::fs::write(out.join("2-checking.svg"), svg_of(&s))?;
    s.update(Input::Backend(Event::CheckDone {
        size: 3_000_000_000,
        label: "Rusty Bucket 0.9.0".into(),
    }));
    std::fs::write(out.join("3-confirm.svg"), svg_of(&s))?;
    s.update(Input::Click(Control::Write));
    s.update(Input::Backend(Event::Progress(Progress {
        stage: Stage::Writing,
        done: 62,
        total: 100,
    })));
    std::fs::write(out.join("4-writing.svg"), svg_of(&s))?;
    s.update(Input::Backend(Event::WriteDone));
    std::fs::write(out.join("5-done.svg"), svg_of(&s))?;
    keyboard_run(&out)
}

/// A run with the keyboard alone: pick the second stick, continue, the check, Enter on the confirm (Cancel, the
/// default), continue again, Write, the progress, done.
fn keyboard_run(out: &std::path::Path) -> std::io::Result<()> {
    let disks = vec![
        disk(2, "SanDisk", "Ultra", 32, &['E']),
        disk(3, "Kingston", "DataTraveler", 64, &['F', 'G']),
    ];
    let (mut s, _) = State::new();
    let mut n = 0;
    let mut frame = |s: &State| {
        n += 1;
        std::fs::write(out.join(format!("key-{n:02}.svg")), svg_of(s))
    };
    s.update(Input::Backend(Event::DisksListed(disks)));
    frame(&s)?;
    let checked = || Event::CheckDone {
        size: 3_000_000_000,
        label: "Rusty Bucket 0.9.0".into(),
    };
    let steps: Vec<Input> = vec![
        Input::Key(Key::Down),
        Input::Key(Key::Down),
        Input::Key(Key::Tab),
        Input::Key(Key::Tab),
        Input::Key(Key::Tab),
        Input::Key(Key::Enter),
        Input::Backend(Event::Progress(Progress {
            stage: Stage::Checking,
            done: 5,
            total: 10,
        })),
        Input::Backend(checked()),
        Input::Key(Key::Enter),
        Input::Key(Key::Enter),
        Input::Backend(checked()),
        Input::Key(Key::Tab),
        Input::Key(Key::Enter),
    ];
    for step in steps {
        s.update(step);
        frame(&s)?;
    }
    let stages = [
        (Stage::Clearing, 100),
        (Stage::Writing, 30),
        (Stage::Writing, 80),
        (Stage::Verifying, 50),
        (Stage::Finishing, 90),
    ];
    for (stage, done) in stages {
        s.update(Input::Backend(Event::Progress(Progress {
            stage,
            done,
            total: 100,
        })));
        frame(&s)?;
    }
    s.update(Input::Backend(Event::WriteDone));
    frame(&s)
}
