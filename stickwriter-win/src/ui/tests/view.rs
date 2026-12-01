// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The view model: focus rings, a disabled stick with its reason, theme colors and contrast, controls by name.

use super::*;
use crate::ui::draw::{Draw, Frame, Rect};
use crate::ui::view::{preferred_size, view};
use crate::ui::words;
use theme::DEEP_SEA;

const DPI: u32 = 96;

fn frame(s: &State) -> Frame {
    let (w, h) = preferred_size(&DEEP_SEA, DPI);
    view(s, &DEEP_SEA, w, h, DPI)
}

fn ring_of(f: &Frame) -> Vec<Control> {
    f.items
        .iter()
        .filter_map(|d| match d {
            Draw::FocusRing { control, .. } => Some(*control),
            _ => None,
        })
        .collect()
}

fn text_color(f: &Frame, needle: &str) -> Option<theme::Color> {
    f.texts().find_map(|d| match d {
        Draw::Text { text, color, .. } if text.contains(needle) => Some(*color),
        _ => None,
    })
}

#[test]
fn the_confirm_shows_the_ring_on_cancel() {
    let s = at_confirm();
    let f = frame(&s);
    assert_eq!(ring_of(&f), vec![Control::Cancel]);
    assert!(f.shows("This erases everything on"));
    assert!(f.shows("SanDisk Ultra, 32 GB (E:, F:)"));
    assert!(f.shows("Write Rusty Bucket?"));
    let cancel = f.rect_of("cancel").unwrap();
    let write = f.rect_of("write").unwrap();
    assert!(cancel.x < write.x, "Cancel sits left of Write");
}

#[test]
fn a_too_small_stick_is_drawn_disabled_with_its_reason() {
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    event(&mut s, Event::DisksListed(vec![small(1), stick(3)]));
    let f = frame(&s);
    assert_eq!(
        text_color(&f, "Kingston DataTraveler"),
        Some(DEEP_SEA.palette.text_disabled)
    );
    assert!(f.shows("Too small: it has 8.0 GB and the image needs 9.1 GB."));
    assert_eq!(f.rect_of("disk-1"), None, "no click area");
    assert!(f.rect_of("disk-3").is_some());
    assert_eq!(
        text_color(&f, "SanDisk Ultra"),
        Some(DEEP_SEA.palette.text_primary)
    );
}

#[test]
fn every_text_meets_the_themes_contrast() {
    let mut states = vec![with_disks(vec![]), at_confirm(), writing()];
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    event(&mut s, Event::DisksListed(vec![small(1), stick(3)]));
    s.note = Some("a notice".into());
    s.list_error = Some("an error".into());
    states.push(s);
    let mut done = writing();
    event(&mut done, Event::WriteDone);
    states.push(done);
    let mut failed = writing();
    event(
        &mut failed,
        Event::WriteFailed {
            reason: "x".into(),
            cancelled: false,
        },
    );
    states.push(failed);
    for s in &states {
        for d in frame(s).texts() {
            let Draw::Text {
                text, color, on, ..
            } = d
            else {
                continue;
            };
            if *color == DEEP_SEA.palette.text_disabled {
                continue;
            }
            let ratio = theme::contrast::ratio(*color, *on);
            assert!(ratio >= 450, "{text:?}: {ratio} on {on:?}");
        }
    }
}

#[test]
fn colors_come_from_the_palette() {
    let p = DEEP_SEA.palette;
    let allowed = [
        p.bg_page,
        p.bg_surface,
        p.bg_raised,
        p.bg_inset,
        p.text_strong,
        p.text_primary,
        p.text_secondary,
        p.text_disabled,
        p.border_subtle,
        p.border_default,
        p.border_accent,
        p.border_control,
        p.accent_primary,
        p.on_accent_primary,
        p.success,
        p.warning,
        p.danger,
        p.focus_ring,
    ];
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    for f in [frame(&s), frame(&at_confirm()), frame(&writing())] {
        for d in &f.items {
            let colors = match d {
                Draw::Fill { color, .. } | Draw::FocusRing { color, .. } => vec![*color],
                Draw::Round { fill, border, .. } => [Some(*fill), border.map(|b| b.1)]
                    .into_iter()
                    .flatten()
                    .collect(),
                Draw::Text { color, on, .. } => vec![*color, *on],
                Draw::Progress { track, fill, .. } => vec![*track, *fill],
            };
            for c in colors {
                assert!(allowed.contains(&c), "{c:?} in {d:?}");
            }
        }
    }
}

#[test]
fn sizes_come_from_the_type_scale() {
    let ts = DEEP_SEA.type_scale;
    let allowed: Vec<i32> = [ts.sm, ts.base, ts.lg, ts.xl]
        .iter()
        .map(|l| l.px())
        .collect();
    for d in frame(&at_confirm()).texts() {
        let Draw::Text { size, .. } = d else { continue };
        assert!(allowed.contains(size), "{size}");
    }
}

#[test]
fn a_disabled_continue_has_no_click_area_and_no_ring() {
    let s = with_disks(vec![]);
    let f = frame(&s);
    assert_eq!(f.rect_of("continue"), None);
    assert!(f.shows(words::NO_STICKS));
    assert!(!ring_of(&f).contains(&Control::Continue));
}

#[test]
fn clicks_land_on_controls_by_name() {
    let s = with_disks(vec![stick(3)]);
    let f = frame(&s);
    for name in ["disk-3", "refresh", "image-latest", "image-file"] {
        let r: Rect = f.rect_of(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(
            f.hit(r.x + r.w / 2, r.y + r.h / 2).map(|c| c.name()),
            Some(name.to_string())
        );
    }
    assert_eq!(f.hit(0, 0), None, "the page margin is no control");
}

#[test]
fn everything_stays_inside_the_window_at_150_percent() {
    let dpi = 144;
    let (w, h) = preferred_size(&DEEP_SEA, dpi);
    let window = Rect::new(0, 0, w, h);
    let mut many = with_disks(vec![stick(1), stick(2), stick(3), stick(4)]);
    click(&mut many, Control::Disk(4));
    for s in [many, at_confirm(), writing()] {
        let f = view(&s, &DEEP_SEA, w, h, dpi);
        for hit in &f.hits {
            assert!(
                window.encloses(&hit.rect),
                "{:?} {:?}",
                hit.control,
                hit.rect
            );
        }
    }
}

#[test]
fn the_chosen_stick_stays_in_view_with_more_sticks_than_rows() {
    let mut s = with_disks(vec![stick(1), stick(2), stick(3), stick(4), stick(5)]);
    click(&mut s, Control::Disk(1));
    s.focus = Control::DiskList;
    for _ in 0..4 {
        key(&mut s, Key::Down);
    }
    let f = frame(&s);
    assert!(f.rect_of("disk-5").is_some());
    assert_eq!(f.rect_of("disk-1"), None, "scrolled out");
}

#[test]
fn working_screens_show_the_stage_in_words_and_a_bar() {
    let mut s = writing();
    let p = stickwriter::Progress {
        stage: stickwriter::Stage::Verifying,
        done: 3,
        total: 4,
    };
    event(&mut s, Event::Progress(p));
    let f = frame(&s);
    assert!(f.shows("Reading everything back and comparing"));
    assert!(f.shows(words::DONT_UNPLUG));
    assert!(
        f.items
            .iter()
            .any(|d| matches!(d, Draw::Progress { permille: 750, .. }))
    );
    assert!(frame(&s).rect_of("cancel").is_some());
    key(&mut s, Key::Esc);
    let f = frame(&s);
    assert!(f.shows(words::STOPPING));
    assert_eq!(f.rect_of("cancel"), None, "no second stop");
}

#[test]
fn done_shows_the_boot_keys_and_the_manual_link() {
    let mut s = writing();
    event(&mut s, Event::WriteDone);
    let f = frame(&s);
    assert!(f.shows("F12 on Dell, F11 or F8 on others"));
    assert!(f.rect_of("manual-link").is_some());
    assert_eq!(ring_of(&f), vec![Control::Close]);
}

#[test]
fn every_screen_is_headed_by_the_programs_name() {
    assert_eq!(
        words::NAME,
        "Slipway",
        "the owner's name for it (decision 579)"
    );
    let screens = [with_disks(vec![small(2)]), at_confirm(), writing()];
    for s in &screens {
        let heading = frame(s).items.iter().any(|d| {
            matches!(d, Draw::Text { text, .. } if text == words::TITLE && text.starts_with(words::NAME))
        });
        assert!(heading, "{:?} shows the heading with the name", s.screen());
    }
}
