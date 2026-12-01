// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mapping tokens onto roles, derivation, and what the report says.

use super::{from_css, unicorn};
use crate::color::{Color, WHITE, contrast_x100};
use crate::json::{Json, parse};
use crate::roles::{GradientKind, RadialSize};
use crate::{ImportError, Input, import};

/// The value text of manifest token `name`.
fn token(name: &str) -> String {
    let doc = parse(super::MANIFEST).unwrap();
    let Some(Json::Array(tokens)) = doc.get("tokens") else {
        panic!("tokens");
    };
    tokens
        .iter()
        .find(|t| t.get("name").and_then(Json::as_str) == Some(name))
        .and_then(|t| t.get("value").and_then(Json::as_str))
        .unwrap_or_else(|| panic!("no token {name}"))
        .to_string()
}

fn hex(name: &str) -> Color {
    let text = token(name);
    Color::from_hex(u32::from_str_radix(text.trim_start_matches('#'), 16).unwrap())
}

#[test]
fn the_unicorn_tears_theme_matches_the_design_systems_tokens() {
    let t = unicorn().theme;
    let p = t.palette;
    assert_eq!(p.bg_page, hex("--ink-900"));
    assert_eq!(p.bg_surface, hex("--ink-800"));
    assert_eq!(p.bg_raised, hex("--ink-700"));
    assert_eq!(p.bg_hover, hex("--ink-600"));
    assert_eq!(p.border_default, hex("--ink-500"));
    assert_eq!(p.text_strong, hex("--white"));
    assert_eq!(p.text_primary, hex("--pink-white"));
    assert_eq!(p.text_secondary, hex("--grey-300"));
    assert_eq!(p.text_dim, hex("--grey-400"));
    assert_eq!(p.text_disabled, hex("--grey-500"));
    assert_eq!(p.accent_primary, hex("--magenta-500"));
    assert_eq!(p.accent_secondary, hex("--cyan-500"));
    assert_eq!(p.accent_tertiary, hex("--violet-500"));
    assert_eq!(p.border_accent, hex("--magenta-500"));
    assert_eq!(p.success, hex("--success"));
    assert_eq!(p.warning, hex("--warning"));
    assert_eq!(p.danger, hex("--danger"));
    assert_eq!(p.info, hex("--info"));
    assert_eq!(p.focus_ring, hex("--cyan-500"));
    assert_eq!(
        p.border_subtle,
        Color::rgba(255, 255, 255, 20),
        "rgba(255,255,255,.08)"
    );
    // The console's old hard-coded colors are exactly these roles.
    assert_eq!(p.bg_page.pixel(), 0x07060d);
    assert_eq!(p.text_primary.pixel(), 0xffeffb);
    assert_eq!(p.text_secondary.pixel(), 0xc9bdda);
    assert_eq!(p.danger.pixel(), 0xff4d6d);
    assert_eq!(p.warning.pixel(), 0xffc24d);
}

#[test]
fn shape_type_motion_and_fonts_match_the_tokens() {
    let t = unicorn().theme;
    assert_eq!(t.shape.radius_xs.px(), 4);
    assert_eq!(t.shape.radius_md.px(), 14);
    assert_eq!(t.shape.radius_xl.px(), 28);
    assert_eq!(t.shape.radius_pill.px(), 999);
    assert_eq!(t.shape.border_width.px(), 1);
    assert_eq!(t.shape.border_width_bold.px(), 2);
    let space: Vec<i32> = t.shape.space.iter().map(|l| l.px()).collect();
    assert_eq!(space, [0, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128]);
    assert_eq!(t.shape.gutter.px(), 24);
    let ts = t.type_scale;
    assert_eq!(
        (
            ts.xs.px(),
            ts.base.px(),
            ts.lg.px(),
            ts.xl.px(),
            ts.display.px()
        ),
        (12, 16, 18, 22, 128)
    );
    assert_eq!((ts.weight_regular, ts.weight_bold), (400, 700));
    assert_eq!((ts.leading_none, ts.leading_normal), (950, 1550));
    assert_eq!((ts.tracking_tighter, ts.tracking_widest), (-20, 280));
    assert_eq!(t.fonts.display.as_str(), "Anton");
    assert_eq!(t.fonts.sans.as_str(), "Space Grotesk");
    assert_eq!(t.fonts.mono.as_str(), "JetBrains Mono");
    assert_eq!(
        (t.motion.fast_ms, t.motion.base_ms, t.motion.slow_ms),
        (120, 220, 400)
    );
    assert_eq!(t.motion.ease_out.y1, 1000);
    assert_eq!(t.motion.ease_bounce.y1, 1560);
    assert_eq!(t.effects.blur_panel.px(), 16);
}

#[test]
fn gradients_and_glows_come_from_the_design_system() {
    let t = unicorn().theme;
    let g = t.gradients.accent;
    assert_eq!(g.kind, GradientKind::Linear { angle: 120 });
    let colors: Vec<u32> = g.stops().iter().map(|s| s.color.pixel()).collect();
    assert_eq!(colors, [0xff2bd6, 0x9d4eff, 0x19e3ff]);
    assert_eq!(
        t.gradients.accent_vertical.kind,
        GradientKind::Linear { angle: 180 }
    );
    assert_eq!(t.gradients.accent_vertical.stops()[1].at, 550);
    assert_eq!(t.gradients.highlight.stops().len(), 3);
    assert_eq!(
        t.gradients.backdrop.kind,
        GradientKind::Radial {
            x: 500,
            y: -100,
            size: RadialSize::Percent { rx: 1200, ry: 900 }
        }
    );
    assert_eq!(t.gradients.backdrop.stops()[0].color.pixel(), 0x2a0f4a);
    assert_eq!(
        t.gradients.backdrop.stops()[2].color.pixel(),
        0x07060d,
        "var(--ink-900) resolved"
    );
    // Glows are found by their hue: magenta's 24/4 px, violet's own 28/6 px.
    let magenta = t.effects.glow_primary;
    assert_eq!(
        (magenta.layers()[0].blur.px(), magenta.layers()[1].blur.px()),
        (24, 4)
    );
    let violet = t.effects.glow_tertiary;
    assert_eq!(
        (violet.layers()[0].blur.px(), violet.layers()[1].blur.px()),
        (28, 6)
    );
    assert_eq!(t.effects.glow_secondary.layers()[0].color.pixel(), 0x19e3ff);
    assert_eq!(t.effects.shadow_lg.layers()[0].blur.px(), 64);
    assert!(t.effects.shadow_inset.layers()[0].inset);
}

#[test]
fn the_default_theme_needs_only_its_field_outline_adjusted_and_skips_nothing() {
    let imported = unicorn();
    // (The design system's 112, the OS's 13 `ambient` tokens and its 3 card widths.)
    assert_eq!(imported.report.tokens, 112 + 15 + 3);
    assert_eq!(
        imported.report.skipped_total, 0,
        "{:?}",
        imported.report.skipped
    );
    // The one adjustment: the design system has no `--border-control`, so a field's outline
    // starts as the decorative frame (1.3:1) and is lightened to 3:1 (WCAG 1.4.11).
    let adjusted: Vec<&str> = imported.report.adjustments.iter().map(|a| a.role).collect();
    assert_eq!(
        adjusted,
        ["border_control"],
        "{:?}",
        imported.report.adjustments
    );
    assert!(imported.report.unresolved.is_empty());
    // What the design system lacks is derived, and says so.
    let derived = &imported.report.derived;
    for role in [
        "bg_pressed",
        "accent_*_hover",
        "accent_*_pressed",
        "on_accent_*",
        "terminal.ansi",
        "log",
    ] {
        assert!(derived.contains(&role), "{role} not listed: {derived:?}");
    }
    assert!(!derived.contains(&"bg_page") && !derived.contains(&"accent_primary"));
}

#[test]
fn manifest_alone_css_alone_and_both_give_the_same_theme() {
    let css = [super::COLORS, super::SPACING, super::TYPOGRAPHY];
    let from_css = import(&Input {
        manifest: None,
        css: &css,
        ..Input::default()
    })
    .unwrap();
    let from_manifest = import(&Input {
        manifest: Some(super::MANIFEST),
        css: &[],
        ..Input::default()
    })
    .unwrap();
    assert_eq!(from_css.theme, unicorn().theme);
    assert_eq!(from_manifest.theme, unicorn().theme);
}

#[test]
fn derived_states_follow_the_accents() {
    let p = unicorn().theme.palette;
    assert_eq!(
        p.accent_primary_hover,
        crate::color::mix(p.accent_primary, WHITE, 180)
    );
    assert_eq!(
        p.accent_primary_pressed,
        crate::color::mix(p.accent_primary, Color::rgb(0, 0, 0), 180)
    );
    assert!(p.accent_secondary_hover.g >= p.accent_secondary.g);
    // Text on each accent fill is the dark page color: it reads at least AA.
    for (on, fill) in [
        (p.on_accent_primary, p.accent_primary),
        (p.on_accent_secondary, p.accent_secondary),
        (p.on_accent_tertiary, p.accent_tertiary),
    ] {
        assert!(contrast_x100(on, fill) >= 450);
        assert_eq!(on, p.bg_page);
    }
}

#[test]
fn the_terminal_palette_and_cursor_are_derived_from_the_roles() {
    let t = unicorn().theme;
    let p = t.palette;
    let a = t.terminal.ansi;
    assert_eq!(
        (a[0], a[1], a[2], a[3]),
        (p.bg_page, p.danger, p.success, p.warning)
    );
    assert_eq!(
        (a[4], a[5], a[6], a[7]),
        (
            p.accent_tertiary,
            p.accent_primary,
            p.accent_secondary,
            p.text_secondary
        )
    );
    assert_eq!((a[8], a[15]), (p.text_dim, p.text_strong));
    assert!(
        a[9].r >= a[1].r && a[13].g >= a[5].g,
        "the bright row is lighter"
    );
    assert_eq!(t.terminal.foreground, p.text_primary);
    assert_eq!(t.terminal.background, p.bg_page);
    assert_eq!(t.terminal.cursor_fill, p.accent_secondary);
    assert_eq!(t.terminal.cursor_text, p.bg_page);
    assert_eq!(t.log.error, p.danger);
    assert_eq!(t.log.info, p.accent_secondary);
    assert_eq!(t.log.debug, p.text_secondary);
}

#[test]
fn a_minimal_theme_is_completed_by_derivation() {
    let imported =
        from_css(":root { --bg-page: #101820; --text-body: #f0f0f0; --accent-primary: #ff8800; }");
    let t = imported.theme;
    let p = t.palette;
    assert_eq!(p.bg_page, Color::from_hex(0x101820));
    assert_eq!(p.accent_primary, Color::from_hex(0xff8800));
    // Surfaces step from the page toward the text, in order.
    assert!(
        p.bg_surface.r > p.bg_page.r
            && p.bg_raised.r > p.bg_surface.r
            && p.bg_hover.r > p.bg_raised.r
    );
    assert_ne!(p.accent_secondary, p.accent_primary);
    assert_eq!(
        t.shape.space[4].px(),
        16,
        "spacing falls back to the 4 px rhythm"
    );
    assert_eq!(t.type_scale.base.px(), 16);
    assert_eq!(t.fonts.mono.as_str(), "monospace");
    assert_eq!(t.motion.base_ms, 220);
    assert_eq!(
        t.gradients.accent.stops().len(),
        3,
        "a derived accent gradient"
    );
    assert_eq!(t.effects.glow_primary.layers().len(), 2, "a derived glow");
    for role in [
        "bg_surface",
        "text_secondary",
        "accent_secondary",
        "success",
        "shape.space",
        "fonts.mono",
    ] {
        assert!(
            imported.report.derived.contains(&role),
            "{role}: {:?}",
            imported.report.derived
        );
    }
}

#[test]
fn tokens_that_cannot_be_read_are_skipped_and_their_roles_derived() {
    let imported = from_css(
        ":root { --bg-page: #101820; --text-body: not-a-color; --accent-primary: var(--nope); --radius-sm: 10%; --dur-fast: 1km; }",
    );
    let skipped: Vec<&str> = imported
        .report
        .skipped
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    for name in [
        "--text-body",
        "--accent-primary",
        "--radius-sm",
        "--dur-fast",
    ] {
        assert!(skipped.contains(&name), "{name} not reported: {skipped:?}");
    }
    assert_eq!(imported.report.skipped_total, 4);
    assert_eq!(imported.theme.shape.radius_sm.px(), 8, "the default radius");
    assert_eq!(imported.theme.motion.fast_ms, 120);
}

#[test]
fn alternative_alias_names_are_accepted() {
    let imported = from_css(
        ":root { --background: #000011; --text: #eeeeff; --primary: #00ff88; --error: #ff0000; }",
    );
    let p = imported.theme.palette;
    assert_eq!(
        (p.bg_page, p.text_primary, p.accent_primary, p.danger),
        (
            Color::from_hex(0x000011),
            Color::from_hex(0xeeeeff),
            Color::from_hex(0x00ff88),
            Color::from_hex(0xff0000)
        )
    );
}

#[test]
fn documents_that_give_nothing_are_errors() {
    assert_eq!(
        import(&Input::default()).unwrap_err(),
        ImportError::NoTokens
    );
    let r = import(&Input {
        manifest: None,
        css: &["body { color: red }"],
        ..Input::default()
    });
    assert_eq!(r.unwrap_err(), ImportError::NoTokens);
    let r = import(&Input {
        manifest: Some("{\"tokens\": 5}"),
        css: &[],
        ..Input::default()
    });
    assert_eq!(r.unwrap_err(), ImportError::NoTokenList);
    let r = import(&Input {
        manifest: Some("[]"),
        css: &[],
        ..Input::default()
    });
    assert_eq!(r.unwrap_err(), ImportError::NoTokenList);
    assert!(matches!(
        import(&Input {
            manifest: Some("{nope"),
            css: &[],
            ..Input::default()
        }),
        Err(ImportError::Manifest(_))
    ));
    let many = ["a{}"; 17];
    assert_eq!(
        import(&Input {
            manifest: None,
            css: &many,
            ..Input::default()
        })
        .unwrap_err(),
        ImportError::TooManyFiles
    );
}

#[test]
fn manifest_entries_without_a_name_or_value_are_skipped() {
    let manifest = r##"{"tokens": [
        {"name": "--bg-page", "value": "#102030"},
        {"name": "--bad"}, {"value": "#fff"}, 5, {"name": 5, "value": 6},
        {"name": "nodashes", "value": "#fff"},
        {"name": "--text-body", "value": "#f0f0f0", "kind": "color", "extra": [1, 2]}
    ]}"##;
    let imported = import(&Input {
        manifest: Some(manifest),
        css: &[],
        ..Input::default()
    })
    .unwrap();
    assert_eq!(imported.report.tokens, 2);
    assert_eq!(imported.report.skipped_total, 5);
    assert_eq!(imported.theme.palette.bg_page, Color::from_hex(0x102030));
}

#[test]
fn the_wallpaper_fade_is_a_theme_timing_token_with_a_default() {
    assert_eq!(
        unicorn().theme.motion.wallpaper_fade_ms,
        1500,
        "the default"
    );
    let made = from_css(":root { --bg-page: #101820; --dur-wallpaper-fade: 2.5s; }");
    assert_eq!(made.theme.motion.wallpaper_fade_ms, 2500);
    let zero = from_css(":root { --bg-page: #101820; --dur-wallpaper-fade: 0ms; }");
    assert_eq!(
        zero.theme.motion.wallpaper_fade_ms, 0,
        "a theme can ask for a cut"
    );
}

#[test]
fn the_helper_timeout_is_a_theme_timing_token_with_a_default() {
    assert_eq!(
        unicorn().theme.motion.helper_timeout_ms,
        30_000,
        "the default"
    );
    let made = from_css(":root { --bg-page: #101820; --dur-helper-timeout: 90s; }");
    assert_eq!(made.theme.motion.helper_timeout_ms, 90_000);
}

#[test]
fn the_notice_stay_is_a_theme_timing_token_with_a_default() {
    assert_eq!(unicorn().theme.motion.notice_stay_ms, 5_000, "the default");
    let made = from_css(":root { --bg-page: #101820; --dur-notice-stay: 8s; }");
    assert_eq!(made.theme.motion.notice_stay_ms, 8_000);
}

#[test]
fn the_focus_settle_is_a_theme_timing_token_with_a_default() {
    assert_eq!(unicorn().theme.motion.focus_settle_ms, 120, "the default");
    let made = from_css(":root { --bg-page: #101820; --dur-focus-settle: 250ms; }");
    assert_eq!(made.theme.motion.focus_settle_ms, 250);
    let zero = from_css(":root { --bg-page: #101820; --dur-focus-settle: 0ms; }");
    assert_eq!(zero.theme.motion.focus_settle_ms, 0, "0 is no delay");
}

#[test]
fn the_keep_settings_wait_is_a_theme_timing_token_with_a_default() {
    assert_eq!(
        unicorn().theme.motion.keep_settings_ms,
        15_000,
        "the default"
    );
    let made = from_css(":root { --bg-page: #101820; --dur-keep-settings: 20s; }");
    assert_eq!(made.theme.motion.keep_settings_ms, 20_000);
}

#[test]
fn the_secret_clipboard_clear_is_a_theme_timing_token_with_a_default() {
    assert_eq!(
        unicorn().theme.motion.secret_clipboard_clear_ms,
        30_000,
        "the default"
    );
    let made = from_css(":root { --bg-page: #101820; --dur-secret-clipboard-clear: 45s; }");
    assert_eq!(made.theme.motion.secret_clipboard_clear_ms, 45_000);
}
