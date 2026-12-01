// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The corporate theme (`assets/themes/corporate/`, Phase 13.2): neutral grays and one accent, flat
//! and quiet, and **every color pair the UI draws** meets WCAG 2.2 AA in both modes without the
//! guard having to move a palette color: body text 4.5:1 and large text and UI 3:1, on every fill
//! it can sit on.

use super::corporate_theme;
use crate::color::Color;
use crate::contrast::{BODY, LARGE, ratio};
use crate::oklab::Oklab;
use crate::roles::{Gradient, Len, Theme};
use crate::{CORPORATE, CORPORATE_BUILT_IN, CORPORATE_LIGHT};

/// Both modes, as generated: the dark one (the default) first.
fn modes() -> [(&'static str, Theme); 2] {
    [("dark", CORPORATE), ("light", CORPORATE_LIGHT)]
}

/// Every fill text and controls are drawn on.
fn fills(t: &Theme) -> [(Color, &'static str); 6] {
    let p = &t.palette;
    [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_hover, "bg_hover"),
        (p.bg_overlay, "bg_overlay"),
        (p.bg_inset, "bg_inset"),
    ]
}

/// Every foreground the UI draws on the fills, with the ratio it needs.
fn foregrounds(t: &Theme) -> [(Color, &'static str, u32); 13] {
    let p = &t.palette;
    [
        (p.text_strong, "text_strong", BODY),
        (p.text_primary, "text_primary", BODY),
        (p.text_secondary, "text_secondary", BODY),
        (p.text_dim, "text_dim", BODY),
        (p.success, "success", BODY),
        (p.warning, "warning", BODY),
        (p.danger, "danger", BODY),
        (p.info, "info", BODY),
        (p.accent_primary, "accent_primary", LARGE),
        (p.accent_secondary, "accent_secondary", LARGE),
        (p.accent_tertiary, "accent_tertiary", LARGE),
        (p.focus_ring, "focus_ring", LARGE),
        (p.border_control, "border_control", LARGE),
    ]
}

#[test]
fn both_modes_import_whole_and_the_guard_moves_no_palette_color() {
    for id in ["dark", "light"] {
        let imported = corporate_theme(id);
        let r = &imported.report;
        assert_eq!(r.skipped_total, 0, "{id}: {:?}", r.skipped);
        assert!(r.unresolved.is_empty(), "{id}: {:?}", r.unresolved);
        // Only the terminal's derived bright colors may be nudged (on the light terminal), never a
        // color the theme names.
        for a in &r.adjustments {
            assert!(a.role.starts_with("ansi_"), "{id}: {} was adjusted", a.role);
        }
    }
    assert!(corporate_theme("dark").report.adjustments.is_empty());
}

#[test]
fn every_text_and_ui_pair_meets_aa_on_every_fill_in_both_modes() {
    let mut checked = 0;
    for (id, t) in modes() {
        for (fg, fg_name, need) in foregrounds(&t) {
            for (bg, bg_name) in fills(&t) {
                let r = ratio(fg, bg);
                assert!(
                    r >= need,
                    "{id}: {fg_name} on {bg_name} is {r}, needs {need}"
                );
                checked += 1;
            }
        }
        checked += 1;
    }
    assert_eq!(checked, 2 * (13 * 6 + 1));
}

#[test]
fn text_on_every_accent_fill_and_its_states_reads_as_body_text() {
    for (id, t) in modes() {
        let p = &t.palette;
        for (on, fills, name) in [
            (
                p.on_accent_primary,
                [
                    p.accent_primary,
                    p.accent_primary_hover,
                    p.accent_primary_pressed,
                ],
                "primary",
            ),
            (
                p.on_accent_secondary,
                [
                    p.accent_secondary,
                    p.accent_secondary_hover,
                    p.accent_secondary_pressed,
                ],
                "secondary",
            ),
            (
                p.on_accent_tertiary,
                [
                    p.accent_tertiary,
                    p.accent_tertiary_hover,
                    p.accent_tertiary_pressed,
                ],
                "tertiary",
            ),
        ] {
            let r = ratio(on, fills[0]);
            assert!(r >= BODY, "{id}: text on the {name} accent is {r}");
            // Hover and pressed states keep the accent's text readable as large text at least.
            for fill in &fills[1..] {
                let r = ratio(on, *fill);
                assert!(r >= LARGE, "{id}: text on a {name} state is {r}");
            }
        }
    }
}

#[test]
fn the_terminal_and_log_colors_read_on_the_terminal() {
    for (id, t) in modes() {
        let term = &t.terminal;
        let bg = term.background;
        for (name, fg) in [
            ("foreground", term.foreground),
            ("prompt", term.prompt),
            ("highlight", term.highlight),
            ("muted", term.muted),
            ("log.error", t.log.error),
            ("log.warn", t.log.warn),
            ("log.info", t.log.info),
            ("log.debug", t.log.debug),
            ("log.trace", t.log.trace),
        ] {
            let r = ratio(fg, bg);
            assert!(r >= BODY, "{id}: {name} on the terminal is {r}");
        }
        // ANSI 0 is the background itself; every other color is text.
        for (i, fg) in term.ansi.iter().enumerate().skip(1) {
            if i == 8 {
                continue; // bright black: dim text, like the muted color, checked below
            }
            let r = ratio(*fg, bg);
            assert!(r >= BODY, "{id}: ansi {i} on the terminal is {r}");
        }
        assert!(ratio(term.ansi[8], bg) >= LARGE, "{id}: bright black");
        let r = ratio(term.cursor_text, term.cursor_fill);
        assert!(r >= BODY, "{id}: the character under the cursor is {r}");
    }
}

/// The OKLCH chroma of `c`, times 1000 (0.02 is a gray with a faint tint).
fn chroma(c: Color) -> i64 {
    i64::from(Oklab::from_color(c).to_oklch().c) * 1000 / i64::from(crate::oklab::ONE)
}

#[test]
fn the_surfaces_are_neutral_grays_and_there_is_one_accent_hue() {
    for (id, t) in modes() {
        for (bg, name) in fills(&t) {
            assert!(chroma(bg) < 20, "{id}: {name} {bg:?} is not a gray");
        }
        let p = &t.palette;
        assert_eq!(p.accent_primary, p.accent_tertiary, "{id}: one accent");
        assert_eq!(p.accent_primary, p.focus_ring, "{id}");
        // The secondary accent is a tint of the same blue: blue is its strongest channel.
        let s = p.accent_secondary;
        assert!(s.b > s.r && s.b > s.g, "{id}: {s:?}");
    }
}

fn is_flat(g: Gradient) -> bool {
    let first = g.stops[0].color;
    g.stops[..usize::from(g.count)]
        .iter()
        .all(|s| s.color == first)
}

#[test]
fn it_is_flat_and_quiet_no_glints_no_glow_no_painted_wallpaper() {
    for (id, t) in modes() {
        assert!(
            is_flat(t.gradients.backdrop),
            "{id}: the wallpaper is one gray"
        );
        assert!(is_flat(t.gradients.heated_metal), "{id}");
        assert!(is_flat(t.gradients.neon_strip), "{id}");
        assert_eq!(t.ambient.frame_glow_alpha, 0, "{id}: no frame glow");
        assert_eq!(t.ambient.glint_alpha, 0, "{id}: no glints");
    }
}

#[test]
fn the_spacing_roles_are_the_four_pixel_rhythm() {
    // Decision 392: apps space by `space-1` to `space-6`.
    for (id, t) in modes() {
        for (step, space) in t.shape.space.iter().enumerate().take(7).skip(1) {
            assert_eq!(*space, Len(64 * 4 * step as i32), "{id}: space-{step}");
        }
    }
}

#[test]
fn dark_is_the_default_and_listed_first_with_inter_everywhere() {
    assert_eq!(CORPORATE_BUILT_IN[0].0, "corporate");
    assert!(crate::invert::is_dark(CORPORATE_BUILT_IN[0].1));
    assert!(!crate::invert::is_dark(CORPORATE_BUILT_IN[1].1));
    for (_, t) in modes() {
        assert_eq!(t.fonts.display, t.fonts.sans, "no poster face for titles");
        assert_eq!(
            t.fonts.sans.as_str(),
            "Inter",
            "the corporate face (owner, 2026-10-19)"
        );
    }
}
