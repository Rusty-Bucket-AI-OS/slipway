// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The semantic roles a theme provides ([ADR-0036]): the only vocabulary UI code uses.
//!
//! Everything here is `Copy` plain data built from `const` expressions, so the default
//! theme is a `const` table the kernel links with no allocation and no parsing. Lengths
//! are in **1/64 pixel** ([`Len`]; the unit of a font size), so a `rem` or fractional
//! pixel loses nothing; use [`Len::px`] for whole pixels. Fractions (leading, tracking)
//! are in thousandths.
//!
//! **To add a role:** add the field here, read and derive it in `map.rs`, give the
//! default theme its value with `cargo xtask gen-theme`, and (for a text color) add its
//! pair to `contrast.rs`. `docs/developer/look/themes.md` has the checklist.
//!
//! [ADR-0036]: ../../docs/adr/0036-drop-in-themes.md

use core::fmt;

use crate::ambient::Ambient;
use crate::color::Color;
use crate::limits::{MAX_FAMILY_LEN, MAX_SHADOWS};

pub use crate::gradient::{Gradient, GradientKind, GradientStop, RadialSize};

/// A length in 1/64 pixel.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Len(pub i32);

impl fmt::Debug for Len {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Len({})", self.0)
    }
}

impl Len {
    /// A whole number of pixels.
    pub const fn from_px(px: i32) -> Self {
        Len(px * 64)
    }

    /// Whole pixels, rounded to nearest.
    pub const fn px(self) -> i32 {
        (self.0 + 32) >> 6
    }
}

/// A short name (a font family): up to [`MAX_FAMILY_LEN`] bytes of UTF-8.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    len: u8,
    bytes: [u8; MAX_FAMILY_LEN],
}

impl Name {
    /// The empty name.
    pub const EMPTY: Name = Name {
        len: 0,
        bytes: [0; MAX_FAMILY_LEN],
    };

    /// A name from text. Longer than [`MAX_FAMILY_LEN`] bytes is cut at a whole
    /// character. (In a `const` the cut is done byte by byte and may not land on a
    /// boundary; the generator only emits names the importer already cut safely.)
    pub const fn new(text: &str) -> Name {
        let source = text.as_bytes();
        let mut bytes = [0u8; MAX_FAMILY_LEN];
        let mut len = 0;
        while len < source.len() && len < MAX_FAMILY_LEN {
            bytes[len] = source[len];
            len += 1;
        }
        Name {
            len: len as u8,
            bytes,
        }
    }

    /// The name as text (empty if a cut left invalid UTF-8, which the importer never
    /// produces).
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name::new({:?})", self.as_str())
    }
}

/// A cubic Bézier easing curve: control points (x1, y1) and (x2, y2) in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Easing {
    /// First control point, x.
    pub x1: i32,
    /// First control point, y.
    pub y1: i32,
    /// Second control point, x.
    pub x2: i32,
    /// Second control point, y.
    pub y2: i32,
}

/// One shadow or glow (CSS `box-shadow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadow {
    /// Horizontal offset.
    pub x: Len,
    /// Vertical offset.
    pub y: Len,
    /// Blur radius.
    pub blur: Len,
    /// Spread.
    pub spread: Len,
    /// The color.
    pub color: Color,
    /// An inner shadow.
    pub inset: bool,
}

/// Up to [`MAX_SHADOWS`] shadows layered (a glow is usually two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadows {
    /// How many of `layers` are used.
    pub count: u8,
    /// The layers, outermost last (the unused ones are zero).
    pub layers: [Shadow; MAX_SHADOWS],
}

impl Shadows {
    /// The layers in use.
    pub fn layers(&self) -> &[Shadow] {
        &self.layers[..usize::from(self.count)]
    }
}

/// Colors: surfaces, text, borders, accents, feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The page behind everything.
    pub bg_page: Color,
    /// A card or panel.
    pub bg_surface: Color,
    /// A panel above a panel.
    pub bg_raised: Color,
    /// A surface under the pointer.
    pub bg_hover: Color,
    /// A surface being pressed (derived).
    pub bg_pressed: Color,
    /// Menus, toasts and dialogs: above everything else.
    pub bg_overlay: Color,
    /// A well cut into a surface: inputs, the terminal's surround.
    pub bg_inset: Color,
    /// Headlines and emphasis.
    pub text_strong: Color,
    /// Body text.
    pub text_primary: Color,
    /// Secondary text: hints, labels.
    pub text_secondary: Color,
    /// Dimmer text.
    pub text_dim: Color,
    /// Disabled and placeholder text (exempt from the contrast guard).
    pub text_disabled: Color,
    /// A hairline (may have opacity).
    pub border_subtle: Color,
    /// An ordinary border.
    pub border_default: Color,
    /// An emphasized, accent-colored border.
    pub border_accent: Color,
    /// The edge of a control (buttons, inputs).
    pub border_control: Color,
    /// A warm accent edge (brand moments, a heated panel).
    pub border_warm: Color,
    /// The primary accent.
    pub accent_primary: Color,
    /// The secondary accent.
    pub accent_secondary: Color,
    /// The tertiary accent.
    pub accent_tertiary: Color,
    /// The primary accent under the pointer (derived).
    pub accent_primary_hover: Color,
    /// The primary accent pressed (derived).
    pub accent_primary_pressed: Color,
    /// The secondary accent under the pointer (derived).
    pub accent_secondary_hover: Color,
    /// The secondary accent pressed (derived).
    pub accent_secondary_pressed: Color,
    /// The tertiary accent under the pointer (derived).
    pub accent_tertiary_hover: Color,
    /// The tertiary accent pressed (derived).
    pub accent_tertiary_pressed: Color,
    /// Text on a primary-accent fill (derived).
    pub on_accent_primary: Color,
    /// Text on a secondary-accent fill (derived).
    pub on_accent_secondary: Color,
    /// Text on a tertiary-accent fill (derived).
    pub on_accent_tertiary: Color,
    /// Success.
    pub success: Color,
    /// Warning.
    pub warning: Color,
    /// Danger and errors.
    pub danger: Color,
    /// Information.
    pub info: Color,
    /// The keyboard focus ring.
    pub focus_ring: Color,
}

impl Palette {
    /// The ring around an **active control filled with the accent** (the screenshot chooser's chosen mode, row G12 of
    /// the 2026-10-30 hardware run): the text color on the accent, which the guard keeps readable on it. The focus ring
    /// itself is often the accent's own color (the default dark theme's cyan) and would vanish on that fill.
    pub fn active_ring(&self) -> Color {
        self.on_accent_primary
    }

    /// Text on a **warning fill** (the stick bar under the Bucket Bar, 3g of the 2026-11-04 run), derived like the text on an accent:
    /// the page color if it reads at AA there, else the strong text, else black or white, whichever reads best.
    pub fn on_warning(&self) -> Color {
        crate::map::best_on(self.warning, [self.bg_page, self.text_strong])
    }
}

/// Gradients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gradients {
    /// The signature accent gradient (diagonal).
    pub accent: Gradient,
    /// The same, top to bottom.
    pub accent_vertical: Gradient,
    /// A highlight sweep.
    pub highlight: Gradient,
    /// The page backdrop (the desktop wallpaper).
    pub backdrop: Gradient,
    /// A soft haze behind things.
    pub haze: Gradient,
    /// The brand's heated metal: rust to copper to magenta (progress bars, brand headers).
    pub heated_metal: Gradient,
    /// The neon strip: a thin rule from one accent to the other.
    pub neon_strip: Gradient,
}

/// Glows, shadows and blur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    /// The primary accent's glow.
    pub glow_primary: Shadows,
    /// The secondary accent's glow.
    pub glow_secondary: Shadows,
    /// The tertiary accent's glow.
    pub glow_tertiary: Shadows,
    /// A small elevation shadow.
    pub shadow_sm: Shadows,
    /// A medium elevation shadow.
    pub shadow_md: Shadows,
    /// A large elevation shadow.
    pub shadow_lg: Shadows,
    /// An inset highlight.
    pub shadow_inset: Shadows,
    /// Backdrop blur of glass panels.
    pub blur_panel: Len,
}

/// Corner radii, borders and the spacing scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Extra small radius.
    pub radius_xs: Len,
    /// Small radius.
    pub radius_sm: Len,
    /// Medium radius.
    pub radius_md: Len,
    /// Large radius.
    pub radius_lg: Len,
    /// Extra large radius.
    pub radius_xl: Len,
    /// A capsule.
    pub radius_pill: Len,
    /// An ordinary border.
    pub border_width: Len,
    /// A bold border.
    pub border_width_bold: Len,
    /// The spacing scale, step 0 to 10.
    pub space: [Len; 11],
    /// The gutter between columns.
    pub gutter: Len,
    /// How wide a small card gets, at most (a short question or a small form), in design pixels.
    pub card_width_sm: Len,
    /// How wide a medium card gets, at most (a form with a few fields); never under the small one.
    pub card_width_md: Len,
    /// How wide a large card gets, at most (a card that lists things); never under the medium one.
    pub card_width_lg: Len,
}

/// Font sizes, weights, leading and tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeScale {
    /// 12 px in the default theme.
    pub xs: Len,
    /// 14 px.
    pub sm: Len,
    /// 16 px: body.
    pub base: Len,
    /// 18 px.
    pub lg: Len,
    /// 22 px.
    pub xl: Len,
    /// 28 px.
    pub xl2: Len,
    /// 36 px.
    pub xl3: Len,
    /// 48 px.
    pub xl4: Len,
    /// 64 px.
    pub xl5: Len,
    /// 88 px.
    pub xl6: Len,
    /// 128 px: a hero wordmark.
    pub display: Len,
    /// Weight 300.
    pub weight_light: u16,
    /// Weight 400.
    pub weight_regular: u16,
    /// Weight 500.
    pub weight_medium: u16,
    /// Weight 600.
    pub weight_semibold: u16,
    /// Weight 700.
    pub weight_bold: u16,
    /// Line height factor, times 1000: no leading.
    pub leading_none: i32,
    /// Tight leading.
    pub leading_tight: i32,
    /// Snug leading.
    pub leading_snug: i32,
    /// Normal leading.
    pub leading_normal: i32,
    /// Letter spacing in thousandths of an em: tighter.
    pub tracking_tighter: i32,
    /// Tight.
    pub tracking_tight: i32,
    /// Normal.
    pub tracking_normal: i32,
    /// Wide.
    pub tracking_wide: i32,
    /// Wider (labels).
    pub tracking_wider: i32,
    /// Widest (kickers).
    pub tracking_widest: i32,
}

/// The first family of each font role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fonts {
    /// Display headlines.
    pub display: Name,
    /// UI and body text.
    pub sans: Name,
    /// Code and the terminal.
    pub mono: Name,
}

/// Durations and easing curves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// A fast transition, in milliseconds.
    pub fast_ms: u32,
    /// An ordinary transition.
    pub base_ms: u32,
    /// A slow transition.
    pub slow_ms: u32,
    /// One cycle of the attention pulse.
    pub pulse_ms: u32,
    /// How long one wallpaper crossfades into the next (the setting `wallpaper.fade_ms` overrides it).
    pub wallpaper_fade_ms: u32,
    /// How long a helper run (`helper_run`, a command-line tool an app starts, such as the PDF typesetter) may take before the
    /// OS ends it. A timing the theme sets so the limit is the person's to tune, not a number in the kernel.
    pub helper_timeout_ms: u32,
    /// How long a toast notice stays on screen.
    pub notice_stay_ms: u32,
    /// With focus follows the mouse: how long the pointer rests on a window before it takes the keyboard (the settle delay).
    pub focus_settle_ms: u32,
    /// With "Activate tabs on hover" (`wm.tab_hover`): how long the pointer rests on a tab of a strip before that tab shows (TT8).
    pub tab_hover_ms: u32,
    /// How long a "Keep these settings?" question waits after a change that could leave the screen unusable (Helm's Display page: a
    /// resolution, the arrangement, the primary screen) before the change goes back on its own.
    pub keep_settings_ms: u32,
    /// How long a secret copied from the vault's window (`vault get`'s Copy) stays on the clipboard before the OS clears it
    /// (only if it is still what the clipboard holds; the vault locking clears it at once). A timing the person may tune.
    pub secret_clipboard_clear_ms: u32,
    /// Ease out.
    pub ease_out: Easing,
    /// Ease in and out.
    pub ease_in_out: Easing,
    /// Ease in: things leaving.
    pub ease_in: Easing,
    /// A bounce.
    pub ease_bounce: Easing,
}

/// The crab of the shell prompt: pure red, `#ff0000`, in every built-in theme and mode (hardware run 2026-10-30, TM2),
/// and what a theme without a `prompt-crab` token gets.
pub const CRAB_RED: Color = Color::rgb(0xff, 0x00, 0x00);

/// The terminal's colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terminal {
    /// The 16 ANSI colors (0 to 7 normal, 8 to 15 bright), derived from the palette.
    pub ansi: [Color; 16],
    /// Default text.
    pub foreground: Color,
    /// The terminal background.
    pub background: Color,
    /// The cursor block.
    pub cursor_fill: Color,
    /// The character under the cursor block.
    pub cursor_text: Color,
    /// Selected text background.
    pub selection: Color,
    /// The shell prompt and headings, on the terminal's background (the primary accent, adjusted
    /// to read there).
    pub prompt: Color,
    /// Names, labels and commands, on the terminal's background (the secondary accent).
    pub highlight: Color,
    /// Hints and quiet text, on the terminal's background (the secondary text).
    pub muted: Color,
    /// The crab in the shell prompt: pure red ([`CRAB_RED`]) in every built-in theme and mode, so it looks like a crab
    /// (the theme's `prompt-crab`).
    pub prompt_crab: Color,
}

/// The colors of log levels (the console's `log` command).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogColors {
    /// Errors.
    pub error: Color,
    /// Warnings.
    pub warn: Color,
    /// Information.
    pub info: Color,
    /// Debug detail.
    pub debug: Color,
    /// Trace detail.
    pub trace: Color,
}

/// A whole theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Colors.
    pub palette: Palette,
    /// Gradients.
    pub gradients: Gradients,
    /// Glows and shadows.
    pub effects: Effects,
    /// Radii, borders, spacing.
    pub shape: Shape,
    /// The type scale.
    pub type_scale: TypeScale,
    /// Font roles.
    pub fonts: Fonts,
    /// Motion.
    pub motion: Motion,
    /// The terminal palette and cursor.
    pub terminal: Terminal,
    /// Log level colors.
    pub log: LogColors,
    /// The frame glow and the copper glints.
    pub ambient: Ambient,
}
