// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mapping tokens onto the semantic roles.
//!
//! The design system's semantic aliases are used as they are (`--bg-page`,
//! `--accent-primary`, `--text-body`, ...; a few common alternative names are accepted
//! too). **What the design system does not define is derived**, and each derivation is
//! listed in the [`Report`]: hover and pressed states, text on accents, the missing
//! surface and text levels, the 16-color terminal palette, the cursor, the log colors,
//! gradients, glows and shadows. A token that is present but unreadable is skipped (and
//! listed) and its role derived.
//!
//! This file has the machinery and the colors; `map_style.rs` has everything else.

use crate::color::{BLACK, Color, WHITE, contrast_x100, mix};
use crate::contrast;
use crate::import::Report;
use crate::map_style;
use crate::roles::{LogColors, Palette, Terminal, Theme};
use crate::value::{self, ValueError};
use crate::vars::TokenSet;

/// What an incomplete theme falls back to for the four colors everything else is
/// derived from: a neutral dark page with light text and one blue accent.
const FALLBACK_PAGE: Color = Color::rgb(0x10, 0x10, 0x14);
const FALLBACK_TEXT: Color = Color::rgb(0xee, 0xee, 0xf2);
const FALLBACK_ACCENT: Color = Color::rgb(0x4d, 0xa3, 0xff);
const FALLBACK_SUCCESS: Color = Color::rgb(0x4d, 0xd9, 0x6a);
const FALLBACK_WARNING: Color = Color::rgb(0xff, 0xc2, 0x4d);
const FALLBACK_DANGER: Color = Color::rgb(0xff, 0x5d, 0x6d);

/// Reads tokens of each kind, skipping and reporting what cannot be read.
pub struct Mapper<'a> {
    pub(crate) tokens: &'a TokenSet,
    pub(crate) report: &'a mut Report,
}

fn reason(error: ValueError) -> &'static str {
    match error {
        ValueError::Syntax => "not a valid value",
        ValueError::Range => "a number out of range",
        ValueError::TooMany => "too many stops or shadows",
        ValueError::Unsupported => "a CSS form not supported here",
    }
}

impl Mapper<'_> {
    /// The first of `names` that exists, resolves and reads with `parse`.
    pub(crate) fn first<T>(
        &mut self,
        names: &[&str],
        parse: impl Fn(&str) -> Result<T, ValueError>,
    ) -> Option<T> {
        for name in names {
            if self.tokens.raw(name).is_none() {
                continue;
            }
            let text = match self.tokens.resolve(name) {
                Ok(text) => text,
                Err(_) => {
                    self.report.skip(name, "var() could not be resolved");
                    continue;
                }
            };
            match parse(&text) {
                Ok(value) => return Some(value),
                Err(error) => self.report.skip(name, reason(error)),
            }
        }
        None
    }

    /// A color token, or `derive()` (recorded as derived under `role`).
    pub(crate) fn color(
        &mut self,
        role: &'static str,
        names: &[&str],
        derive: impl FnOnce() -> Color,
    ) -> Color {
        match self.first(names, value::color) {
            Some(color) => color,
            None => {
                self.report.derive(role);
                derive()
            }
        }
    }
}

/// The text color to put on `fill`: the first of `preferred` (the page color, then the
/// strong text: the design's own colors) that reads at AA, else whichever of those two
/// and black and white reads best.
pub(crate) fn best_on(fill: Color, preferred: [Color; 2]) -> Color {
    for color in preferred {
        if contrast_x100(color, fill) >= contrast::BODY {
            return color;
        }
    }
    let all = [preferred[0], preferred[1], BLACK, WHITE];
    let mut best = all[0];
    for color in all {
        if contrast_x100(color, fill) > contrast_x100(best, fill) {
            best = color;
        }
    }
    best
}

/// Builds the whole theme from `tokens`.
pub fn build(tokens: &TokenSet, report: &mut Report) -> Theme {
    let mut m = Mapper { tokens, report };
    let mut palette = palette(&mut m);
    contrast::guard_palette(&mut palette, m.report);
    // The terminal well and its text: the design system's own, else the page and body text.
    let terminal_background = m.color("terminal.background", &["--bg-terminal"], || {
        palette.bg_page
    });
    let terminal_foreground = m.color("terminal.foreground", &["--terminal-text"], || {
        palette.text_primary
    });
    let mut theme = Theme {
        gradients: map_style::gradients(&mut m, &palette),
        effects: map_style::effects(&mut m, &palette),
        shape: map_style::shape(&mut m),
        type_scale: map_style::type_scale(&mut m),
        fonts: map_style::fonts(&mut m),
        motion: map_style::motion(&mut m),
        terminal: Terminal {
            ansi: [Color::rgb(0, 0, 0); 16],
            foreground: terminal_foreground,
            background: terminal_background,
            cursor_fill: palette.accent_secondary,
            cursor_text: palette.on_accent_secondary,
            selection: palette.accent_tertiary,
            prompt: palette.accent_primary,
            highlight: palette.accent_secondary,
            muted: palette.text_secondary,
            // (A theme without `prompt-crab` gets the crab's pure red all the same: the crab is `#ff0000` in every theme
            // and mode, hardware run 2026-10-30, TM2.)
            prompt_crab: m.color("terminal.prompt_crab", &["--prompt-crab"], || {
                crate::roles::CRAB_RED
            }),
        },
        ambient: crate::ambient::map(&mut m),
        log: LogColors {
            error: palette.danger,
            warn: palette.warning,
            info: palette.accent_secondary,
            debug: palette.text_secondary,
            trace: palette.text_dim,
        },
        palette,
    };
    derive_terminal(&mut theme, m.report);
    contrast::guard_derived(&mut theme, m.report);
    theme
}

/// The terminal's 16 colors, derived from the palette: black is the page, then red,
/// green, yellow, blue, magenta and cyan from danger, success, warning and the three
/// accents, white is the secondary text; the bright row lightens each (bright black is
/// the dim text, bright white the strong text).
pub fn derive_terminal(theme: &mut Theme, report: &mut Report) {
    let p = theme.palette;
    let normal = [
        p.bg_page,
        p.danger,
        p.success,
        p.warning,
        p.accent_tertiary,
        p.accent_primary,
        p.accent_secondary,
        p.text_secondary,
    ];
    for (index, color) in normal.into_iter().enumerate() {
        theme.terminal.ansi[index] = color;
        theme.terminal.ansi[index + 8] = mix(color, WHITE, 180);
    }
    theme.terminal.ansi[8] = p.text_dim;
    theme.terminal.ansi[15] = p.text_strong;
    report.derive("terminal.ansi");
    report.derive("terminal.colors");
    report.derive("terminal.cursor");
    report.derive("log");
}

fn palette(m: &mut Mapper<'_>) -> Palette {
    let page = m.color(
        "bg_page",
        &["--bg-page", "--background", "--bg", "--color-bg"],
        || FALLBACK_PAGE,
    );
    let text = m.color(
        "text_primary",
        &[
            "--text-body",
            "--text",
            "--foreground",
            "--fg",
            "--color-text",
        ],
        || FALLBACK_TEXT,
    );
    let toward_text = |permille| mix(page, text, permille);
    let bg_surface = m.color(
        "bg_surface",
        &["--bg-surface", "--surface", "--color-surface"],
        || toward_text(50),
    );
    let bg_raised = m.color(
        "bg_raised",
        &["--bg-surface-raised", "--bg-raised", "--surface-raised"],
        || toward_text(100),
    );
    let bg_hover = m.color(
        "bg_hover",
        &["--bg-surface-hover", "--bg-hover", "--surface-hover"],
        || toward_text(150),
    );
    let bg_pressed = mix(bg_surface, page, 500);
    m.report.derive("bg_pressed");
    let bg_overlay = m.color("bg_overlay", &["--bg-overlay"], || toward_text(130));
    let bg_inset = m.color("bg_inset", &["--bg-inset"], || mix(page, BLACK, 300));
    let text_strong = m.color(
        "text_strong",
        &["--text-strong", "--foreground-strong"],
        || mix(text, best_on(page, [WHITE, BLACK]), 400),
    );
    let text_secondary = m.color(
        "text_secondary",
        &["--text-muted", "--text-secondary"],
        || mix(text, page, 250),
    );
    let text_dim = m.color("text_dim", &["--text-dim", "--text-tertiary"], || {
        mix(text, page, 450)
    });
    let text_disabled = m.color("text_disabled", &["--text-disabled"], || {
        mix(text, page, 650)
    });
    let border_subtle = m.color("border_subtle", &["--border-subtle"], || {
        Color::rgba(text.r, text.g, text.b, 20)
    });
    let border_default = m.color("border_default", &["--border-default", "--border"], || {
        toward_text(180)
    });
    let accent_primary = m.color(
        "accent_primary",
        &["--accent-primary", "--primary", "--color-primary"],
        || FALLBACK_ACCENT,
    );
    let accent_secondary = m.color(
        "accent_secondary",
        &["--accent-secondary", "--secondary"],
        || mix(accent_primary, text, 500),
    );
    let accent_tertiary = m.color(
        "accent_tertiary",
        &["--accent-tertiary", "--tertiary"],
        || mix(accent_primary, accent_secondary, 500),
    );
    let border_accent = m.color(
        "border_accent",
        &["--border-neon", "--border-accent", "--border-strong"],
        || accent_primary,
    );
    let border_control = m.color("border_control", &["--border-control"], || border_default);
    let border_warm = m.color("border_warm", &["--border-warm"], || accent_tertiary);
    let success = m.color("success", &["--success"], || FALLBACK_SUCCESS);
    let warning = m.color("warning", &["--warning"], || FALLBACK_WARNING);
    let danger = m.color("danger", &["--danger", "--error"], || FALLBACK_DANGER);
    let info = m.color("info", &["--info"], || accent_secondary);
    let focus_ring = m.color("focus_ring", &["--focus-ring"], || accent_secondary);
    let mut palette = Palette {
        bg_page: page,
        bg_surface,
        bg_raised,
        bg_hover,
        bg_pressed,
        bg_overlay,
        bg_inset,
        text_strong,
        text_primary: text,
        text_secondary,
        text_dim,
        text_disabled,
        border_subtle,
        border_default,
        border_accent,
        border_control,
        border_warm,
        accent_primary,
        accent_secondary,
        accent_tertiary,
        accent_primary_hover: accent_primary,
        accent_primary_pressed: accent_primary,
        accent_secondary_hover: accent_secondary,
        accent_secondary_pressed: accent_secondary,
        accent_tertiary_hover: accent_tertiary,
        accent_tertiary_pressed: accent_tertiary,
        on_accent_primary: text_strong,
        on_accent_secondary: text_strong,
        on_accent_tertiary: text_strong,
        success,
        warning,
        danger,
        info,
        focus_ring,
    };
    derive_states(&mut palette);
    m.report.derive("accent_*_hover");
    m.report.derive("accent_*_pressed");
    m.report.derive("on_accent_*");
    palette
}

/// Derives hover and pressed states and the text on each accent from the base accents:
/// hover lightens 18 %, pressed darkens 18 %; the text on a fill is the page color if it
/// reads at AA there, else the strong text, else black or white (whichever reads best).
pub fn derive_states(p: &mut Palette) {
    let lighter = |c| mix(c, WHITE, 180);
    let darker = |c| mix(c, BLACK, 180);
    p.accent_primary_hover = lighter(p.accent_primary);
    p.accent_primary_pressed = darker(p.accent_primary);
    p.accent_secondary_hover = lighter(p.accent_secondary);
    p.accent_secondary_pressed = darker(p.accent_secondary);
    p.accent_tertiary_hover = lighter(p.accent_tertiary);
    p.accent_tertiary_pressed = darker(p.accent_tertiary);
    let on = |fill| best_on(fill, [p.bg_page, p.text_strong]);
    p.on_accent_primary = on(p.accent_primary);
    p.on_accent_secondary = on(p.accent_secondary);
    p.on_accent_tertiary = on(p.accent_tertiary);
}
