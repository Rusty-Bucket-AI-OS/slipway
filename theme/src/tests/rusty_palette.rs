// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Rusty palette, Deep Sea (decision 213): the built-in `rusty-bucket` theme carries every
//! color of the Look and feel table, every text-on-background pair reads, and the Daylight
//! variant and the derived day/night counterparts still pass the contrast guard.

use super::rusty_bucket;
use crate::Color;
use crate::color::contrast_x100;
use crate::contrast::{BODY, LARGE};
use crate::generated::{RUSTY_BUCKET as DEFAULT, RUSTY_BUCKET_DAYLIGHT as DEFAULT_DAYLIGHT};
use crate::invert::{derive, is_dark};
use crate::roles::Palette;

fn hex(rgb: u32) -> Color {
    Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[test]
fn every_color_of_the_look_and_feel_table_is_in_the_theme() {
    let t = rusty_bucket("dark").theme;
    let p = t.palette;
    // Role by role, the table: abyss, deep, panel, glow, copper (and lit), brass, the creams,
    // sea-glass, weathered teal, cyan, coral.
    assert_eq!(p.bg_page, hex(0x00111a), "abyss");
    assert_eq!(p.bg_surface, hex(0x02202b), "deep");
    assert_eq!(p.bg_raised, hex(0x09222c), "panel");
    assert_eq!(p.border_default, hex(0x7a4a24), "copper frame");
    assert_eq!(p.border_warm, hex(0xb8702e), "lit copper");
    assert_eq!(p.accent_secondary, hex(0xe2b46e), "brass");
    assert_eq!(p.text_strong, hex(0xfbf3e2), "title cream");
    assert_eq!(p.text_primary, hex(0xf4ecd8), "warm cream");
    assert_eq!(p.text_secondary, hex(0xa9c1be), "sea-glass");
    assert_eq!(p.text_dim, hex(0x76918f), "weathered teal");
    assert_eq!(p.accent_primary, hex(0x1ee7f8), "cyan");
    assert_eq!(p.accent_tertiary, hex(0xe8643c), "coral");
    // The teal glow behind headers: the title-bar sheen and the top of the wallpaper haze.
    let glow = hex(0x0d3a48);
    assert_eq!(t.gradients.backdrop.stops()[0].color, glow);
    assert!(
        t.gradients
            .backdrop
            .stops()
            .iter()
            .any(|s| s.color == p.bg_page)
    );
    // The heated metal runs copper, lit copper, brass, cream; the strip cyan to brass.
    let metal: Vec<Color> = t
        .gradients
        .heated_metal
        .stops()
        .iter()
        .map(|s| s.color)
        .collect();
    assert_eq!(
        metal,
        [hex(0x7a4a24), hex(0xb8702e), hex(0xe2b46e), hex(0xfbf3e2)]
    );
    let strip: Vec<Color> = t
        .gradients
        .neon_strip
        .stops()
        .iter()
        .map(|s| s.color)
        .collect();
    assert_eq!(strip, [p.accent_primary, p.accent_secondary]);
}

#[test]
fn the_magenta_and_violet_are_gone_from_the_dark_theme() {
    let p = rusty_bucket("dark").theme.palette;
    for color in [
        p.accent_primary,
        p.accent_secondary,
        p.accent_tertiary,
        p.border_accent,
    ] {
        // Magenta and violet have strong red and blue with little green; none of ours do.
        assert!(
            !(color.r > 0x80 && color.b > 0x80 && color.g < 0x80),
            "{color:?} is magenta or violet"
        );
    }
}

/// Every text color against every background it can sit on.
fn assert_text_pairs(id: &str, p: &Palette, controls: bool) {
    let backgrounds = [
        ("page", p.bg_page),
        ("surface", p.bg_surface),
        ("raised", p.bg_raised),
        ("overlay", p.bg_overlay),
        ("hover", p.bg_hover),
    ];
    for (name, fg, need) in [
        ("text_strong", p.text_strong, BODY),
        ("text_primary", p.text_primary, BODY),
        ("text_secondary", p.text_secondary, BODY),
        ("text_dim", p.text_dim, BODY),
        ("accent_primary", p.accent_primary, LARGE),
        ("accent_secondary", p.accent_secondary, LARGE),
        ("accent_tertiary", p.accent_tertiary, LARGE),
        ("focus_ring", p.focus_ring, LARGE),
    ] {
        for (bg_name, bg) in backgrounds {
            let ratio = contrast_x100(fg, bg);
            assert!(ratio >= need, "{id}: {name} on {bg_name} is {ratio}");
        }
    }
    if controls {
        // (The derived counterpart's control edges are not a guard role; the design system's own are.)
        for (bg_name, bg) in backgrounds {
            let ratio = contrast_x100(p.border_control, bg);
            assert!(
                ratio >= LARGE,
                "{id}: border_control on {bg_name} is {ratio}"
            );
        }
    }
    for (name, fg) in [
        ("success", p.success),
        ("warning", p.warning),
        ("danger", p.danger),
        ("info", p.info),
    ] {
        for (bg_name, bg) in [("page", p.bg_page), ("surface", p.bg_surface)] {
            let ratio = contrast_x100(fg, bg);
            assert!(ratio >= BODY, "{id}: {name} on {bg_name} is {ratio}");
        }
    }
    // The text on an accent fill.
    for (name, fg, fill) in [
        ("on_accent_primary", p.on_accent_primary, p.accent_primary),
        (
            "on_accent_secondary",
            p.on_accent_secondary,
            p.accent_secondary,
        ),
        (
            "on_accent_tertiary",
            p.on_accent_tertiary,
            p.accent_tertiary,
        ),
    ] {
        let ratio = contrast_x100(fg, fill);
        assert!(ratio >= BODY, "{id}: {name} is {ratio}");
    }
}

#[test]
fn every_text_pair_of_both_modes_meets_the_guard_and_the_guard_moves_no_palette_color() {
    for id in ["dark", "light"] {
        let imported = rusty_bucket(id);
        assert_text_pairs(id, &imported.theme.palette, true);
        let t = imported.theme.terminal;
        for (name, fg) in [
            ("foreground", t.foreground),
            ("prompt", t.prompt),
            ("highlight", t.highlight),
            ("muted", t.muted),
        ] {
            let ratio = contrast_x100(fg, t.background);
            assert!(ratio >= BODY, "{id}: terminal {name} is {ratio}");
        }
        // Only the terminal's derived colors may be moved (the terminal well stays dark in Daylight).
        let moved: Vec<_> = imported.report.adjustments.iter().map(|a| a.role).collect();
        assert!(
            moved.iter().all(|r| {
                r.starts_with("ansi_") || r.starts_with("log_") || r.starts_with("terminal_")
            }),
            "{id}: the guard moved palette colors: {moved:?}"
        );
        if id == "dark" {
            assert!(moved.is_empty(), "{moved:?}");
        }
    }
}

#[test]
fn the_derived_day_and_night_counterparts_pass_too() {
    for id in ["dark", "light"] {
        let base = rusty_bucket(id).theme;
        let flipped = derive(&base);
        assert!(flipped.report.unresolved.is_empty(), "{id}");
        assert_ne!(is_dark(&flipped.theme), is_dark(&base), "{id} flips");
        assert_text_pairs(&format!("{id} flipped"), &flipped.theme.palette, false);
    }
}

#[test]
fn the_shipped_night_and_day_pair_is_the_new_palette() {
    assert_eq!(DEFAULT.palette, rusty_bucket("dark").theme.palette);
    assert_eq!(
        DEFAULT_DAYLIGHT.palette,
        rusty_bucket("light").theme.palette
    );
    assert!(is_dark(&DEFAULT));
    assert!(!is_dark(&DEFAULT_DAYLIGHT));
}
