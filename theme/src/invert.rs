// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Day and night for every theme** (task 4b.10): the counterpart of a theme, dark to light or
//! light to dark.
//!
//! - A theme that ships its own pair keeps it ([`builtin_pair`], [`counterpart`]): Rusty Bucket's
//!   `daylight` is its day, and it is the pair that is used, not a derived one.
//! - Any other theme gets a **derived** counterpart ([`derive`], which the Phase 5 theme editor
//!   reuses as "auto-invert"): every color is converted to OKLCH ([`crate::oklab`]), its
//!   **lightness is flipped** (`L` becomes `1 - L`), its hue is kept, and its chroma is kept as far as
//!   the sRGB gamut allows. Then the contrast guard ([`crate::contrast`]) runs on the result with its
//!   lightness-nudging mover: any text or UI color that fails WCAG AA is moved up or down in
//!   lightness (hue and chroma kept) until it passes, and the [`Report`] lists each move.
//!
//! The shape, type scale, fonts and motion are not colors and are kept as they are; the neutral
//! drop shadows keep their color (a shadow is dark on a light page too), glows and gradients flip
//! with the accents they are made from.

use crate::color::Color;
use crate::contrast::{self, Nudge};
use crate::generated::{DEEP_SEA, DEEP_SEA_DAYLIGHT, RUSTY_BUCKET, RUSTY_BUCKET_DAYLIGHT};
use crate::import::{Imported, Report};
use crate::map;
use crate::oklab::{ONE, Oklab};
use crate::roles::{Gradient, Shadows, Theme};

/// The built-in themes that ship their own day and night: `(name, the other one's name, the other
/// one)`.
const PAIRS: [(&str, &str, &Theme); 4] = [
    ("rusty-bucket", "daylight", &RUSTY_BUCKET_DAYLIGHT),
    ("daylight", "rusty-bucket", &RUSTY_BUCKET),
    ("deep-sea", "deep-sea-daylight", &DEEP_SEA_DAYLIGHT),
    ("deep-sea-daylight", "deep-sea", &DEEP_SEA),
];

/// Whether the theme is a night theme: its page is darker than middle gray.
pub fn is_dark(theme: &Theme) -> bool {
    Oklab::from_color(theme.palette.bg_page).l < ONE * 6 / 10
}

/// `color` with its OKLCH lightness flipped (`L` becomes `1 - L`); hue kept, chroma kept as far as
/// the gamut allows; opacity kept.
pub fn flip_color(color: Color) -> Color {
    let lab = Oklab::from_color(color);
    let flipped = Oklab {
        l: ONE - lab.l,
        ..lab
    }
    .to_color();
    Color {
        a: color.a,
        ..flipped
    }
}

fn flip_gradient(gradient: &mut Gradient) {
    let count = usize::from(gradient.count);
    for stop in &mut gradient.stops[..count] {
        stop.color = flip_color(stop.color);
    }
}

fn flip_shadows(shadows: &mut Shadows) {
    let count = usize::from(shadows.count);
    for layer in &mut shadows.layers[..count] {
        layer.color = flip_color(layer.color);
    }
}

/// The theme's counterpart, **derived**: lightness flipped in OKLCH, then the contrast guard with
/// lightness nudging. The report lists what the guard moved and anything no color could fix.
pub fn derive(theme: &Theme) -> Imported {
    let mut t = *theme;
    let p = &mut t.palette;
    for slot in [
        &mut p.bg_page,
        &mut p.bg_surface,
        &mut p.bg_raised,
        &mut p.bg_hover,
        &mut p.bg_pressed,
        &mut p.bg_overlay,
        &mut p.bg_inset,
        &mut p.text_strong,
        &mut p.text_primary,
        &mut p.text_secondary,
        &mut p.text_dim,
        &mut p.text_disabled,
        &mut p.border_subtle,
        &mut p.border_default,
        &mut p.border_accent,
        &mut p.border_control,
        &mut p.border_warm,
        &mut p.accent_primary,
        &mut p.accent_secondary,
        &mut p.accent_tertiary,
        &mut p.success,
        &mut p.warning,
        &mut p.danger,
        &mut p.info,
        &mut p.focus_ring,
    ] {
        *slot = flip_color(*slot);
    }
    for gradient in [
        &mut t.gradients.accent,
        &mut t.gradients.accent_vertical,
        &mut t.gradients.highlight,
        &mut t.gradients.backdrop,
        &mut t.gradients.haze,
        &mut t.gradients.heated_metal,
        &mut t.gradients.neon_strip,
    ] {
        flip_gradient(gradient);
    }
    for glow in [
        &mut t.effects.glow_primary,
        &mut t.effects.glow_secondary,
        &mut t.effects.glow_tertiary,
    ] {
        flip_shadows(glow);
    }
    t.terminal.background = flip_color(t.terminal.background);
    t.terminal.foreground = flip_color(t.terminal.foreground);

    let mut report = Report {
        nudge: Nudge::Lightness,
        ..Report::default()
    };
    contrast::guard_palette(&mut t.palette, &mut report);
    refresh_derived(&mut t, &mut report);
    contrast::guard_derived(&mut t, &mut report);
    Imported { theme: t, report }
}

/// Brings everything derived from the palette up to date after the palette changed: the accents'
/// hover and pressed states and the text on their fills, then the terminal's and the log's colors
/// (as the importer sets them). The theme editor calls this after every edit.
pub fn refresh_derived(t: &mut Theme, report: &mut Report) {
    crate::map::derive_states(&mut t.palette);
    // What the terminal and the log take from the (now guarded) palette, as the importer sets it.
    let p = t.palette;
    t.terminal.cursor_fill = p.accent_secondary;
    t.terminal.cursor_text = p.on_accent_secondary;
    t.terminal.selection = p.accent_tertiary;
    t.terminal.prompt = p.accent_primary;
    t.terminal.highlight = p.accent_secondary;
    t.terminal.muted = p.text_secondary;
    t.log.error = p.danger;
    t.log.warn = p.warning;
    t.log.info = p.accent_secondary;
    t.log.debug = p.text_secondary;
    t.log.trace = p.text_dim;
    map::derive_terminal(t, report);
}

/// The built-in theme that is `name`'s own day or night, if it ships one, with its name.
pub fn builtin_pair(name: &str) -> Option<(&'static str, &'static Theme)> {
    PAIRS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, other, theme)| (*other, *theme))
}

/// A theme's other mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counterpart {
    /// The theme to show.
    pub theme: Theme,
    /// `true` when it was derived; `false` when it is the theme's own pair.
    pub derived: bool,
    /// What the guard did (empty for a shipped pair).
    pub report: Report,
}

/// The counterpart of the theme called `name` (`theme` is its value): its own pair when it ships
/// one, else a derived one.
pub fn counterpart(name: &str, theme: &Theme) -> Counterpart {
    match builtin_pair(name) {
        Some((_, own)) => Counterpart {
            theme: *own,
            derived: false,
            report: Report::default(),
        },
        None => {
            let Imported { theme, report } = derive(theme);
            Counterpart {
                theme,
                derived: true,
                report,
            }
        }
    }
}
