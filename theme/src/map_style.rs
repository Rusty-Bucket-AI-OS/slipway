// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mapping the non-color roles: gradients, glows and shadows, radii, spacing, the type
//! scale, fonts and motion. Same rules as `map.rs`: the design system's token if it has
//! one, else a derived or default value, listed in the report.

use alloc::string::String;
use alloc::vec::Vec;

use crate::card;
use crate::color::Color;
use crate::limits::{MAX_SHADOWS, MAX_STOPS};
use crate::map::Mapper;
use crate::roles::{
    Easing, Effects, Fonts, Gradient, GradientKind, GradientStop, Gradients, Len, Motion, Name,
    Palette, RadialSize, Shadow, Shadows, Shape, TypeScale,
};
use crate::value;

fn gradient_of(kind: GradientKind, stops: &[(u16, Color)]) -> Gradient {
    let mut out = [GradientStop {
        at: 0,
        color: Color::rgba(0, 0, 0, 0),
    }; MAX_STOPS];
    for (slot, (at, color)) in out.iter_mut().zip(stops) {
        *slot = GradientStop {
            at: *at,
            color: *color,
        };
    }
    Gradient {
        kind,
        count: stops.len().min(MAX_STOPS) as u8,
        stops: out,
    }
}

fn gradient(
    m: &mut Mapper<'_>,
    role: &'static str,
    names: &[&str],
    derive: impl FnOnce() -> Gradient,
) -> Gradient {
    match m.first(names, value::gradient) {
        Some(found) => found,
        None => {
            m.report.derive(role);
            derive()
        }
    }
}

/// The gradients.
pub fn gradients(m: &mut Mapper<'_>, p: &Palette) -> Gradients {
    let linear = |angle| GradientKind::Linear { angle };
    Gradients {
        accent: gradient(
            m,
            "gradient.accent",
            &["--gradient-tears", "--gradient-accent"],
            || {
                gradient_of(
                    linear(120),
                    &[
                        (0, p.accent_primary),
                        (500, p.accent_tertiary),
                        (1000, p.accent_secondary),
                    ],
                )
            },
        ),
        accent_vertical: gradient(
            m,
            "gradient.accent_vertical",
            &[
                "--gradient-tears-v",
                "--gradient-accent-v",
                "--gradient-accent-vertical",
            ],
            || {
                gradient_of(
                    linear(180),
                    &[
                        (0, p.accent_secondary),
                        (550, p.accent_tertiary),
                        (1000, p.accent_primary),
                    ],
                )
            },
        ),
        highlight: gradient(
            m,
            "gradient.highlight",
            &["--gradient-drip", "--gradient-highlight"],
            || {
                gradient_of(
                    linear(180),
                    &[
                        (0, p.text_strong),
                        (400, p.accent_secondary),
                        (1000, p.accent_primary),
                    ],
                )
            },
        ),
        backdrop: gradient(
            m,
            "gradient.backdrop",
            &["--gradient-night", "--gradient-backdrop", "--gradient-page"],
            || gradient_of(linear(180), &[(0, p.bg_raised), (1000, p.bg_page)]),
        ),
        heated_metal: gradient(
            m,
            "gradient.heated_metal",
            &["--gradient-heated-metal"],
            || {
                gradient_of(
                    linear(120),
                    &[
                        (0, p.accent_tertiary),
                        (500, p.border_warm),
                        (1000, p.accent_secondary),
                    ],
                )
            },
        ),
        neon_strip: gradient(m, "gradient.neon_strip", &["--gradient-neon-strip"], || {
            gradient_of(
                linear(90),
                &[(0, p.accent_primary), (1000, p.accent_secondary)],
            )
        }),
        haze: gradient(m, "gradient.haze", &["--gradient-haze"], || {
            let t = p.accent_tertiary;
            gradient_of(
                GradientKind::Radial {
                    x: 500,
                    y: 500,
                    size: RadialSize::DEFAULT,
                },
                &[
                    (0, Color::rgba(t.r, t.g, t.b, 115)),
                    (700, Color::rgba(t.r, t.g, t.b, 0)),
                ],
            )
        }),
    }
}

fn shadows(
    m: &mut Mapper<'_>,
    role: &'static str,
    names: &[&str],
    derive: impl FnOnce() -> Shadows,
) -> Shadows {
    match m.first(names, value::shadows) {
        Some(found) => found,
        None => {
            m.report.derive(role);
            derive()
        }
    }
}

fn layers(list: &[Shadow]) -> Shadows {
    let empty = Shadow {
        x: Len(0),
        y: Len(0),
        blur: Len(0),
        spread: Len(0),
        color: Color::rgba(0, 0, 0, 0),
        inset: false,
    };
    let mut out = [empty; MAX_SHADOWS];
    for (slot, layer) in out.iter_mut().zip(list) {
        *slot = *layer;
    }
    Shadows {
        count: list.len().min(MAX_SHADOWS) as u8,
        layers: out,
    }
}

fn drop_shadow(y: i32, blur: i32, alpha: u8, inset: bool) -> Shadow {
    Shadow {
        x: Len(0),
        y: Len::from_px(y),
        blur: Len::from_px(blur),
        spread: Len(0),
        color: if inset {
            Color::rgba(255, 255, 255, alpha)
        } else {
            Color::rgba(5, 2, 15, alpha)
        },
        inset,
    }
}

/// The glow of an accent: the design system's own `--glow-*` token whose color is the
/// accent's (design systems name glows by hue, not by role), else two soft layers of the
/// accent: 24 px at 55 % and 4 px at 90 %.
fn glow(m: &mut Mapper<'_>, role: &'static str, accent: Color) -> Shadows {
    let tokens = m.tokens;
    let names: Vec<String> = tokens
        .names()
        .filter(|name| name.starts_with("--glow-"))
        .map(String::from)
        .collect();
    for name in &names {
        if let Some(found) = m.first(&[name.as_str()], value::shadows) {
            let same_hue = found.layers().first().is_some_and(|l| {
                (l.color.r, l.color.g, l.color.b) == (accent.r, accent.g, accent.b)
            });
            if same_hue {
                return found;
            }
        }
    }
    m.report.derive(role);
    let layer = |blur, alpha| Shadow {
        x: Len(0),
        y: Len(0),
        blur: Len::from_px(blur),
        spread: Len(0),
        color: Color::rgba(accent.r, accent.g, accent.b, alpha),
        inset: false,
    };
    layers(&[layer(24, 140), layer(4, 230)])
}

/// Glows, shadows and blur.
pub fn effects(m: &mut Mapper<'_>, p: &Palette) -> Effects {
    Effects {
        glow_primary: glow(m, "effects.glow_primary", p.accent_primary),
        glow_secondary: glow(m, "effects.glow_secondary", p.accent_secondary),
        glow_tertiary: glow(m, "effects.glow_tertiary", p.accent_tertiary),
        shadow_sm: shadows(m, "effects.shadow_sm", &["--shadow-sm"], || {
            layers(&[drop_shadow(2, 8, 128, false)])
        }),
        shadow_md: shadows(m, "effects.shadow_md", &["--shadow-md"], || {
            layers(&[drop_shadow(8, 28, 140, false)])
        }),
        shadow_lg: shadows(m, "effects.shadow_lg", &["--shadow-lg"], || {
            layers(&[drop_shadow(24, 64, 166, false)])
        }),
        shadow_inset: shadows(m, "effects.shadow_inset", &["--shadow-inset"], || {
            layers(&[drop_shadow(1, 0, 15, true)])
        }),
        blur_panel: length(m, "effects.blur_panel", &["--blur-panel"], 16),
    }
}

fn length(m: &mut Mapper<'_>, role: &'static str, names: &[&str], default_px: i32) -> Len {
    match m.first(names, value::length) {
        Some(found) => found,
        None => {
            m.report.derive(role);
            Len::from_px(default_px)
        }
    }
}

fn number(m: &mut Mapper<'_>, role: &'static str, name: &str, default: i32) -> i32 {
    match m.first(&[name], value::number_milli) {
        Some(found) => found,
        None => {
            m.report.derive(role);
            default
        }
    }
}

fn em(m: &mut Mapper<'_>, role: &'static str, name: &str, default: i32) -> i32 {
    match m.first(&[name], value::em_milli) {
        Some(found) => found,
        None => {
            m.report.derive(role);
            default
        }
    }
}

/// Radii, borders and the spacing scale.
pub fn shape(m: &mut Mapper<'_>) -> Shape {
    const SPACING: [i32; 11] = [0, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128];
    const NAMES: [&str; 11] = [
        "--space-0",
        "--space-1",
        "--space-2",
        "--space-3",
        "--space-4",
        "--space-5",
        "--space-6",
        "--space-7",
        "--space-8",
        "--space-9",
        "--space-10",
    ];
    let mut space = [Len(0); 11];
    for (index, slot) in space.iter_mut().enumerate() {
        *slot = length(m, "shape.space", &[NAMES[index]], SPACING[index]);
    }
    Shape {
        radius_xs: length(m, "shape.radius_xs", &["--radius-xs"], 4),
        radius_sm: length(m, "shape.radius_sm", &["--radius-sm"], 8),
        radius_md: length(m, "shape.radius_md", &["--radius-md"], 14),
        radius_lg: length(m, "shape.radius_lg", &["--radius-lg"], 20),
        radius_xl: length(m, "shape.radius_xl", &["--radius-xl"], 28),
        radius_pill: length(m, "shape.radius_pill", &["--radius-pill"], 999),
        border_width: length(m, "shape.border_width", &["--border-width"], 1),
        border_width_bold: length(m, "shape.border_width_bold", &["--border-width-bold"], 2),
        space,
        gutter: length(m, "shape.gutter", &["--gutter"], 24),
        card_width_sm: length(m, "shape.card_width_sm", &[card::NAMES[0]], 520),
        card_width_md: length(m, "shape.card_width_md", &[card::NAMES[1]], 640),
        card_width_lg: length(m, "shape.card_width_lg", &[card::NAMES[2]], 720),
    }
}

/// The type scale.
pub fn type_scale(m: &mut Mapper<'_>) -> TypeScale {
    let size = |m: &mut Mapper<'_>, name: &str, px| length(m, "type.size", &[name], px);
    let weight = |m: &mut Mapper<'_>, name: &str, default: i32| {
        (number(m, "type.weight", name, default * 1000) / 1000).clamp(1, 1000) as u16
    };
    TypeScale {
        xs: size(m, "--text-xs", 12),
        sm: size(m, "--text-sm", 14),
        base: size(m, "--text-base", 16),
        lg: size(m, "--text-lg", 18),
        xl: size(m, "--text-xl", 22),
        xl2: size(m, "--text-2xl", 28),
        xl3: size(m, "--text-3xl", 36),
        xl4: size(m, "--text-4xl", 48),
        xl5: size(m, "--text-5xl", 64),
        xl6: size(m, "--text-6xl", 88),
        display: size(m, "--text-display", 128),
        weight_light: weight(m, "--weight-light", 300),
        weight_regular: weight(m, "--weight-regular", 400),
        weight_medium: weight(m, "--weight-medium", 500),
        weight_semibold: weight(m, "--weight-semibold", 600),
        weight_bold: weight(m, "--weight-bold", 700),
        leading_none: number(m, "type.leading", "--leading-none", 950),
        leading_tight: number(m, "type.leading", "--leading-tight", 1100),
        leading_snug: number(m, "type.leading", "--leading-snug", 1300),
        leading_normal: number(m, "type.leading", "--leading-normal", 1550),
        tracking_tighter: em(m, "type.tracking", "--tracking-tighter", -20),
        tracking_tight: em(m, "type.tracking", "--tracking-tight", -10),
        tracking_normal: em(m, "type.tracking", "--tracking-normal", 0),
        tracking_wide: em(m, "type.tracking", "--tracking-wide", 40),
        tracking_wider: em(m, "type.tracking", "--tracking-wider", 120),
        tracking_widest: em(m, "type.tracking", "--tracking-widest", 280),
    }
}

/// The first family of each font role.
pub fn fonts(m: &mut Mapper<'_>) -> Fonts {
    let mut family =
        |role: &'static str, name: &str, default: &str| match m.first(&[name], value::family) {
            Some(found) => found,
            None => {
                m.report.derive(role);
                Name::new(default)
            }
        };
    Fonts {
        display: family("fonts.display", "--font-display", "sans-serif"),
        sans: family("fonts.sans", "--font-sans", "sans-serif"),
        mono: family("fonts.mono", "--font-mono", "monospace"),
    }
}

/// Durations and easing curves.
pub fn motion(m: &mut Mapper<'_>) -> Motion {
    let duration =
        |m: &mut Mapper<'_>, name: &str, default: u32| match m.first(&[name], value::duration_ms) {
            Some(found) => found,
            None => {
                m.report.derive("motion.duration");
                default
            }
        };
    let curve =
        |m: &mut Mapper<'_>, name: &str, default: Easing| match m.first(&[name], value::easing) {
            Some(found) => found,
            None => {
                m.report.derive("motion.easing");
                default
            }
        };
    Motion {
        fast_ms: duration(m, "--dur-fast", 120),
        base_ms: duration(m, "--dur-base", 220),
        slow_ms: duration(m, "--dur-slow", 400),
        pulse_ms: duration(m, "--dur-pulse", 1200),
        wallpaper_fade_ms: duration(m, "--dur-wallpaper-fade", 1500),
        helper_timeout_ms: duration(m, "--dur-helper-timeout", 30_000),
        notice_stay_ms: duration(m, "--dur-notice-stay", 5_000),
        focus_settle_ms: duration(m, "--dur-focus-settle", 120),
        tab_hover_ms: duration(m, "--dur-tab-hover", 300),
        keep_settings_ms: duration(m, "--dur-keep-settings", 15_000),
        secret_clipboard_clear_ms: duration(m, "--dur-secret-clipboard-clear", 30_000),
        ease_out: curve(
            m,
            "--ease-out",
            Easing {
                x1: 220,
                y1: 1000,
                x2: 360,
                y2: 1000,
            },
        ),
        ease_in_out: curve(
            m,
            "--ease-in-out",
            Easing {
                x1: 650,
                y1: 0,
                x2: 350,
                y2: 1000,
            },
        ),
        ease_in: curve(
            m,
            "--ease-in",
            Easing {
                x1: 550,
                y1: 0,
                x2: 800,
                y2: 200,
            },
        ),
        ease_bounce: curve(
            m,
            "--ease-bounce",
            Easing {
                x1: 340,
                y1: 1560,
                x2: 640,
                y2: 1000,
            },
        ),
    }
}
