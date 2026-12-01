// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Deep Sea drop-in theme (`assets/themes/deep-sea/`): it imports in both modes without the
//! guard having to move a single color, its derived counterpart passes too, and its colors are the
//! ones the sea look and the glints read (cyan, pale caustic light, coral).

use super::OS_FONTS;
use crate::color::contrast_x100;
use crate::contrast::{BODY, LARGE};
use crate::invert::{derive, is_dark};
use crate::oklab::Oklab;
use crate::{Color, ImportError, Imported, Input, import};

const DEEP_SEA: &str = include_str!("../../../assets/themes/deep-sea/tokens.json");

fn mode(id: &str) -> Imported {
    import(&Input {
        tokens: Some(DEEP_SEA),
        variant: Some(id),
        fonts: Some(OS_FONTS),
        ..Input::default()
    })
    .expect("the Deep Sea package imports")
}

/// The hue of `color` in degrees, from OKLab.
fn hue(color: Color) -> f32 {
    let lab = Oklab::from_color(color);
    libm::atan2f(lab.b as f32, lab.a as f32)
        .to_degrees()
        .rem_euclid(360.0)
}

#[test]
fn both_modes_import_and_the_contrast_guard_has_nothing_to_fix() {
    for id in ["dark", "light"] {
        let imported = mode(id);
        let r = &imported.report;
        // The palette is never moved. (The terminal's bright row is a lightened copy of the palette's
        // colors, so on a light terminal the guard darkens a few of those, as for any light theme.)
        let moved: Vec<_> = r.adjustments.iter().map(|a| a.role).collect();
        assert!(
            moved.iter().all(|role| {
                role.starts_with("ansi_")
                    || role.starts_with("log_")
                    || role.starts_with("terminal_")
            }),
            "{id}: the guard moved palette colors: {moved:?}"
        );
        if id == "dark" {
            assert!(moved.is_empty(), "{id}: {moved:?}");
        }
        assert!(r.unresolved.is_empty(), "{id}: {:?}", r.unresolved);
        assert_eq!(r.skipped_total, 0, "{id}: skipped {:?}", r.skipped);
        assert!(r.tokens > 80, "{id}: only {} tokens", r.tokens);
    }
    assert!(is_dark(&mode("dark").theme));
    assert!(!is_dark(&mode("light").theme));
    assert_eq!(
        import(&Input {
            tokens: Some(DEEP_SEA),
            variant: Some("twilight"),
            ..Input::default()
        })
        .err(),
        Some(ImportError::UnknownVariant)
    );
}

#[test]
fn the_palette_is_cyan_caustic_light_and_coral_over_deep_blue() {
    let dark = mode("dark").theme.palette;
    assert_eq!(dark.bg_page, Color::rgb(4, 18, 31));
    assert_eq!(dark.accent_primary, Color::rgb(0x2e, 0xf2, 0xe0));
    assert_eq!(dark.accent_secondary, Color::rgb(0xb5, 0xf3, 0xff));
    assert_eq!(dark.accent_tertiary, Color::rgb(0xff, 0x7b, 0x9c));
    let (primary, secondary, tertiary) = (
        hue(dark.accent_primary),
        hue(dark.accent_secondary),
        hue(dark.accent_tertiary),
    );
    assert!(
        (170.0..215.0).contains(&primary) && (170.0..215.0).contains(&secondary),
        "{primary} {secondary}"
    );
    assert!(
        tertiary > 340.0 || tertiary < 20.0,
        "coral is pink-red: {tertiary}"
    );
    // The water is blue: blue is the strongest channel of every background.
    for bg in [
        dark.bg_page,
        dark.bg_surface,
        dark.bg_raised,
        dark.bg_overlay,
    ] {
        assert!(bg.b > bg.r && bg.b >= bg.g, "{bg:?}");
    }
    // The gap glints and the strip use the pale caustic light: the gradients end in it.
    let t = mode("dark").theme;
    let strip = t.gradients.neon_strip;
    assert_eq!(
        strip.stops[usize::from(strip.count) - 1].color,
        Color::rgb(0xb5, 0xf3, 0xff)
    );
    let accent = t.gradients.accent;
    assert_eq!(accent.stops[0].color, dark.accent_primary);
}

#[test]
fn every_text_pair_reads_with_room_to_spare_in_both_modes() {
    for id in ["dark", "light"] {
        let p = mode(id).theme.palette;
        for (name, fg, need) in [
            ("text_strong", p.text_strong, BODY),
            ("text_primary", p.text_primary, BODY),
            ("text_secondary", p.text_secondary, BODY),
            ("text_dim", p.text_dim, BODY),
            ("success", p.success, BODY),
            ("warning", p.warning, BODY),
            ("danger", p.danger, BODY),
            ("info", p.info, BODY),
            ("accent_primary", p.accent_primary, LARGE),
            ("accent_secondary", p.accent_secondary, LARGE),
            ("accent_tertiary", p.accent_tertiary, LARGE),
            ("focus_ring", p.focus_ring, LARGE),
        ] {
            for (bg_name, bg) in [("page", p.bg_page), ("surface", p.bg_surface)] {
                let ratio = contrast_x100(fg, bg);
                assert!(ratio >= need, "{id}: {name} on {bg_name} is {ratio}");
            }
        }
    }
}

#[test]
fn the_derived_counterpart_of_each_mode_passes_the_guard_too() {
    for id in ["dark", "light"] {
        let derived = derive(&mode(id).theme);
        assert!(
            derived.report.unresolved.is_empty(),
            "{id}: {:?}",
            derived.report.unresolved
        );
        assert_ne!(
            is_dark(&derived.theme),
            is_dark(&mode(id).theme),
            "{id} flips"
        );
        // The accents keep their hue through the flip (cyan stays cyan, coral stays coral).
        let (a, b) = (
            mode(id).theme.palette.accent_tertiary,
            derived.theme.palette.accent_tertiary,
        );
        let d = (hue(a) - hue(b)).abs();
        assert!(
            d < 25.0 || d > 335.0,
            "{id}: coral {} -> {}",
            hue(a),
            hue(b)
        );
    }
}

#[test]
fn the_wallpaper_gradients_are_the_deep_and_the_surface() {
    let dark = mode("dark").theme.gradients.backdrop;
    let light = mode("light").theme.gradients.backdrop;
    assert!(dark.count >= 3 && light.count >= 3);
    let luma = |c: Color| u32::from(c.r) + u32::from(c.g) + u32::from(c.b);
    let last = |g: crate::roles::Gradient| g.stops[usize::from(g.count) - 1].color;
    assert!(luma(last(dark)) < 150, "the deep is dark: {:?}", last(dark));
    assert!(
        luma(last(light)) > 500,
        "the day wallpaper is light: {:?}",
        last(light)
    );
}

#[test]
fn the_package_files_are_all_there_and_the_wallpapers_are_1080p_pngs() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/themes/deep-sea");
    for file in ["wallpaper.png", "wallpaper-daylight.png"] {
        let bytes = std::fs::read(format!("{dir}/{file}")).expect(file);
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{file}");
        assert_eq!(
            u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            1920,
            "{file} width"
        );
        assert_eq!(
            u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
            1080,
            "{file} height"
        );
    }
    assert!(std::path::Path::new(&format!("{dir}/ORIGIN.txt")).exists());
}
