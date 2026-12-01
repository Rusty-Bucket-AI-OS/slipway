// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `tokens.json` format (list-shaped families, a dark and a light theme), on the real
//! Rusty Bucket design system and on hostile documents.

use super::{OS_FONTS, RUSTY_BUCKET_TOKENS, rusty_bucket};
use crate::color::Color;
use crate::roles::{GradientKind, RadialSize};
use crate::{ImportError, Input, import};

fn tokens(text: &str, variant: Option<&str>) -> Result<crate::Imported, ImportError> {
    import(&Input {
        tokens: Some(text),
        variant,
        ..Input::default()
    })
}

#[test]
fn the_dark_theme_is_the_default_and_reads_every_token_without_a_complaint() {
    let default = tokens(RUSTY_BUCKET_TOKENS, None).expect("imports");
    assert_eq!(
        default.theme,
        tokens(RUSTY_BUCKET_TOKENS, Some("dark"))
            .expect("dark")
            .theme
    );
    let dark = rusty_bucket("dark");
    // (The design system's 103, the Deep Sea palette's 6 more (five primitives and `text-strong`)
    // and the OS's 15 `ambient` tokens, its `dur-wallpaper-fade` and its `dur-helper-timeout`; `dur-focus-settle` and `dur-keep-settings`, then `prompt-crab`, the crab's red, `dur-tab-hover`, and `dur-secret-clipboard-clear`, the last.)
    assert_eq!(
        dark.report.tokens,
        103 + 6 + 15 + 2 + 3 + 1 + 1 + 1 + 1 + 1 + 1
    );
    assert!(dark.report.skipped.is_empty(), "{:?}", dark.report.skipped);
    assert!(
        dark.report.adjustments.is_empty(),
        "the dark theme needs no contrast fix"
    );
    assert!(dark.report.unresolved.is_empty());
}

#[test]
fn colors_come_from_the_design_systems_own_names_and_references_are_followed() {
    let p = rusty_bucket("dark").theme.palette;
    // The Rusty palette, Deep Sea (decision 213): abyss, deep, panel, then the derived levels.
    assert_eq!(p.bg_page, Color::rgb(0x00, 0x11, 0x1a), "{{abyss}}");
    assert_eq!(p.bg_surface, Color::rgb(0x02, 0x20, 0x2b), "{{deep}}");
    assert_eq!(p.bg_raised, Color::rgb(0x09, 0x22, 0x2c), "{{panel}}");
    assert_eq!(p.bg_overlay, Color::rgb(0x0a, 0x25, 0x30));
    assert_eq!(p.bg_inset, Color::rgb(0x00, 0x0b, 0x11));
    // `accent-primary` is `{cyan}`, `accent-secondary` is `{brass}`, `accent-tertiary` is `{coral}`.
    assert_eq!(p.accent_primary, Color::rgb(0x1e, 0xe7, 0xf8));
    assert_eq!(p.accent_secondary, Color::rgb(0xe2, 0xb4, 0x6e));
    assert_eq!(p.accent_tertiary, Color::rgb(0xe8, 0x64, 0x3c));
    assert_eq!(
        p.border_accent, p.accent_primary,
        "border-active is the accent border"
    );
    assert_eq!(
        p.border_default,
        Color::rgb(0x7a, 0x4a, 0x24),
        "copper {{frame}}"
    );
    assert_eq!(
        p.border_control,
        Color::rgb(0xb8, 0x70, 0x2e),
        "{{frame-lit}}"
    );
    assert_eq!(p.border_warm, Color::rgb(0xb8, 0x70, 0x2e), "{{frame-lit}}");
    assert_eq!(p.danger, Color::rgb(0xff, 0x4d, 0x6a), "error is danger");
    assert_eq!(p.focus_ring, p.accent_primary);
}

#[test]
fn the_design_systems_secondary_and_muted_text_are_the_oss_secondary_and_dim_text() {
    let p = rusty_bucket("dark").theme.palette;
    assert_eq!(p.text_strong, Color::rgb(0xfb, 0xf3, 0xe2), "cream titles");
    assert_eq!(p.text_primary, Color::rgb(0xf4, 0xec, 0xd8), "warm cream");
    assert_eq!(p.text_secondary, Color::rgb(0xa9, 0xc1, 0xbe), "sea-glass");
    assert_eq!(p.text_dim, Color::rgb(0x76, 0x91, 0x8f), "weathered teal");
    assert_eq!(p.text_disabled, Color::rgb(0x4a, 0x67, 0x64));
}

#[test]
fn the_terminal_takes_its_own_well_and_text() {
    let t = rusty_bucket("dark").theme.terminal;
    assert_eq!(t.background, Color::rgb(0x00, 0x11, 0x1a), "bg-terminal");
    assert_eq!(t.foreground, Color::rgb(0xf4, 0xec, 0xd8), "terminal-text");
}

#[test]
fn the_light_theme_has_its_own_values_and_primitives_fall_back_to_the_dark_ones() {
    let light = rusty_bucket("light");
    let p = light.theme.palette;
    assert_eq!(p.bg_page, Color::rgb(0xe9, 0xeb, 0xef));
    assert_eq!(p.accent_primary, Color::rgb(0x00, 0x6b, 0x75));
    assert_eq!(p.text_primary, Color::rgb(0x15, 0x18, 0x21));
    // The terminal well has only a dark value: it stays dark in Daylight.
    assert_eq!(
        light.theme.terminal.background,
        Color::rgb(0x00, 0x11, 0x1a)
    );
    // The Daylight wallpaper replaces the dark one under the same role.
    let dark_stop = rusty_bucket("dark").theme.gradients.backdrop.stops()[0].color;
    assert_ne!(light.theme.gradients.backdrop.stops()[0].color, dark_stop);
    assert_eq!(
        light.theme.gradients.backdrop.stops()[0].color,
        Color::rgb(0xd9, 0xf1, 0xf4)
    );
}

#[test]
fn the_light_themes_derived_terminal_palette_is_adjusted_to_read_on_its_dark_well() {
    let light = rusty_bucket("light");
    assert!(!light.report.adjustments.is_empty());
    assert!(light.report.unresolved.is_empty());
    assert!(
        light
            .report
            .adjustments
            .iter()
            .all(|a| a.against == "terminal_background" && a.ratio_after >= a.required)
    );
}

#[test]
fn an_unknown_theme_id_is_an_error_and_a_missing_one_means_the_first() {
    assert_eq!(
        tokens(RUSTY_BUCKET_TOKENS, Some("sepia")).err(),
        Some(ImportError::UnknownVariant)
    );
    let one_theme = r##"{"color": {"tokens": [{"name": "bg-page", "value": "#102030"}]}}"##;
    assert_eq!(
        tokens(one_theme, None)
            .expect("imports")
            .theme
            .palette
            .bg_page,
        Color::rgb(0x10, 0x20, 0x30)
    );
}

#[test]
fn spacing_steps_become_the_scale_in_order_of_size() {
    let s = rusty_bucket("dark").theme.shape;
    let px: alloc::vec::Vec<i32> = s.space.iter().map(|len| len.px()).collect();
    // 0 4 8 12 16 20 24 32 48 64 from the design system, then the default 128.
    assert_eq!(px, [0, 4, 8, 12, 16, 20, 24, 32, 48, 64, 128]);
    assert_eq!(s.radius_xs.px(), 2);
    assert_eq!(s.radius_sm.px(), 4);
    assert_eq!(s.radius_md.px(), 6);
    assert_eq!(s.radius_lg.px(), 8, "windows: the largest radius");
    assert_eq!(s.border_width.px(), 1);
    assert_eq!(s.border_width_bold.px(), 2);
}

#[test]
fn the_type_scale_motion_gradients_and_glows_are_read() {
    let t = rusty_bucket("dark").theme;
    assert_eq!(
        (
            t.type_scale.xs.px(),
            t.type_scale.sm.px(),
            t.type_scale.base.px(),
            t.type_scale.lg.px()
        ),
        (11, 13, 15, 18)
    );
    assert_eq!((t.type_scale.xl.px(), t.type_scale.xl2.px()), (24, 32));
    assert_eq!(t.type_scale.display.px(), 48);
    assert_eq!(t.type_scale.xl5.px(), 64, "text-boot");
    assert_eq!(
        (t.motion.fast_ms, t.motion.base_ms, t.motion.slow_ms),
        (100, 200, 350)
    );
    assert_eq!(t.motion.pulse_ms, 1200);
    assert_eq!(t.motion.wallpaper_fade_ms, 1500);
    assert_eq!(t.motion.helper_timeout_ms, 30_000);
    assert_eq!(t.motion.notice_stay_ms, 5_000);
    assert_eq!(t.motion.focus_settle_ms, 120);
    assert_eq!(t.motion.keep_settings_ms, 15_000);
    assert_eq!(t.motion.secret_clipboard_clear_ms, 30_000);
    assert_eq!(t.motion.ease_out.x1, 200);
    assert_eq!(t.motion.ease_in.x1, 550, "ease-in-latch");
    // The wallpaper: a radial gradient centered at 78% 6%.
    let wall = t.gradients.backdrop;
    // `ellipse 120% 90% at 78% 6%`: the size is kept (AUD-2026-10-15-14), so it draws as a browser does.
    assert_eq!(
        wall.kind,
        GradientKind::Radial {
            x: 780,
            y: 60,
            size: RadialSize::Percent { rx: 1200, ry: 900 }
        }
    );
    assert_eq!(wall.stops().len(), 3);
    assert_eq!(t.gradients.heated_metal.stops().len(), 4);
    assert_eq!(t.gradients.neon_strip.stops().len(), 2);
    assert_eq!(
        t.gradients.neon_strip.kind,
        GradientKind::Linear { angle: 90 }
    );
    // Glows are found by color: cyan is the primary accent's, brass the secondary's, and the
    // coral glow the tertiary's.
    let cyan = t.effects.glow_primary.layers()[0].color;
    assert_eq!((cyan.r, cyan.g, cyan.b), (0x1e, 0xe7, 0xf8));
    assert_eq!(t.effects.glow_primary.layers().len(), 2);
    let brass = t.effects.glow_secondary.layers()[0].color;
    assert_eq!((brass.r, brass.g, brass.b), (0xe2, 0xb4, 0x6e));
    let coral = t.effects.glow_tertiary.layers()[0].color;
    assert_eq!((coral.r, coral.g, coral.b), (0xe8, 0x64, 0x3c));
}

#[test]
fn fonts_are_never_read_from_the_design_system_the_oss_own_faces_are_named_by_the_caller() {
    // The design system's `type.families` names Chakra Petch for the display face.
    assert!(RUSTY_BUCKET_TOKENS.contains("Chakra Petch"));
    let f = rusty_bucket("dark").theme.fonts;
    assert_eq!(
        (f.display.as_str(), f.sans.as_str(), f.mono.as_str()),
        (OS_FONTS[0], OS_FONTS[1], OS_FONTS[2])
    );
    // Without the caller's names the roles are derived defaults, never the design's faces.
    let bare = tokens(RUSTY_BUCKET_TOKENS, None).expect("imports");
    assert!(!bare.theme.fonts.display.as_str().contains("Chakra"));
    assert!(bare.report.derived.contains(&"fonts.display"));
}

#[test]
fn a_document_that_is_not_tokens_json_is_an_error_and_never_a_panic() {
    for text in [
        "",
        "not json",
        "[]",
        "{}",
        r#"{"color": 5}"#,
        r#"{"color": {"tokens": 5}}"#,
        r#"{"color": {"tokens": [5, "x", null, {}]}}"#,
    ] {
        let result = tokens(text, None);
        assert!(
            result.is_err(),
            "{text:?} gave {:?}",
            result.map(|i| i.report.tokens)
        );
    }
}

#[test]
fn bad_tokens_are_skipped_and_listed_and_the_rest_still_import() {
    let text = r##"{"color": {"themes": [{"id": "dark"}], "tokens": [
        {"name": "bg-page", "value": {"dark": "#102030"}},
        {"name": "text-body", "value": 7},
        {"name": "bad name!", "value": "#ffffff"},
        {"name": "accent-primary", "value": "{missing-thing}"},
        {"value": "#fff"}
    ]}, "spacing": {"tokens": [{"name": "space-1", "value": "4 parsecs"}]}}"##;
    let imported = tokens(text, None).expect("imports");
    assert_eq!(imported.theme.palette.bg_page, Color::rgb(0x10, 0x20, 0x30));
    assert!(
        imported.report.skipped_total >= 3,
        "{:?}",
        imported.report.skipped
    );
    assert!(imported.report.derived.contains(&"accent_primary"));
}

#[test]
fn references_cycles_and_depth_are_bounded_here_too() {
    let text = r##"{"color": {"tokens": [
        {"name": "a", "value": "{b}"}, {"name": "b", "value": "{a}"},
        {"name": "bg-page", "value": "{a}"}
    ]}}"##;
    let imported = tokens(text, None).expect("imports");
    // The cycle is a skipped token and a derived page color, not a hang.
    assert!(imported.report.derived.contains(&"bg_page"));
}

#[test]
fn the_consoles_own_text_colors_follow_the_terminal_not_the_page() {
    let dark = rusty_bucket("dark").theme;
    assert_eq!(dark.terminal.prompt, dark.palette.accent_primary);
    assert_eq!(dark.terminal.highlight, dark.palette.accent_secondary);
    assert_eq!(dark.terminal.muted, dark.palette.text_secondary);
    // In Daylight the page is light and the terminal stays dark: the console's text colors
    // are the light theme's own roles, moved until they read on the dark terminal.
    let light = rusty_bucket("light").theme;
    for (name, color) in [
        ("prompt", light.terminal.prompt),
        ("highlight", light.terminal.highlight),
        ("muted", light.terminal.muted),
        ("log error", light.log.error),
        ("log trace", light.log.trace),
    ] {
        assert!(
            crate::contrast::ratio(color, light.terminal.background) >= crate::contrast::BODY,
            "{name} does not read on the terminal"
        );
    }
}
