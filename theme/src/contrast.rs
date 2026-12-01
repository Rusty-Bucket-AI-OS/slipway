// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accessibility guard: WCAG AA on every text and background pair.
//!
//! Body text needs **4.5:1**; large text and UI (accent colors, the focus ring) **3:1**.
//! A text role is read on several backgrounds at once (page, surface, raised, hover), so
//! it is fixed against **all of them together**: the foreground moves toward white or
//! toward black in steps of 5 % until it passes every background; of the two directions
//! the one that needs fewer steps wins. If no color passes them all (a mid-tone page can
//! make that impossible), the color that reads best on its worst background is kept and
//! every pair that still fails is listed in `report.unresolved`. Every change is recorded
//! in the [`Report`]. Disabled text and decorative borders are exempt (WCAG exempts both); a
//! control's outline (`border_control`) is not, and reads at 3:1 like the focus ring.
//!
//! The guard runs on the palette first ([`guard_palette`]); the roles derived from it
//! (terminal colors, log colors, cursor) are derived afterwards from the adjusted
//! palette and checked too ([`guard_derived`]).

use crate::color::{BLACK, Color, WHITE, contrast_x100, flatten, mix};
use crate::import::{Adjustment, Report};
use crate::oklab::{ONE, Oklab};
use crate::roles::{Palette, Theme};

/// Body text.
pub const BODY: u32 = 450;

/// Large text and UI components.
pub const LARGE: u32 = 300;

/// The most steps taken toward an extreme (5 % each: 100 %).
const STEPS: u32 = 20;

/// How the guard moves a color that fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Nudge {
    /// Mix toward white or black (the importer's way).
    #[default]
    Mix,
    /// Move the OKLCH lightness up or down, keeping hue and as much chroma as fits (the day and
    /// night themes' way: a nudged accent stays the same color).
    Lightness,
}

/// `fg` moved `step` steps (5 % each) toward `toward` (white or black).
fn moved(fg: Color, toward: Color, step: u32, nudge: Nudge) -> Color {
    match nudge {
        Nudge::Mix => mix(fg.opaque(), toward, step * 50),
        Nudge::Lightness => {
            let lab = Oklab::from_color(fg);
            let delta = (step as i32) * (ONE / STEPS as i32);
            let l = if toward == WHITE {
                lab.l + delta
            } else {
                lab.l - delta
            };
            Oklab {
                l: l.clamp(0, ONE),
                ..lab
            }
            .to_color()
        }
    }
}

/// The ratio of `fg` on `bg` (opacity applied), times 100.
pub fn ratio(fg: Color, bg: Color) -> u32 {
    contrast_x100(flatten(fg, bg.opaque()), bg.opaque())
}

/// The lowest ratio of `fg` over `backgrounds`, and which one it is.
fn weakest(fg: Color, backgrounds: &[(Color, &'static str)]) -> (u32, usize) {
    let mut worst = (u32::MAX, 0);
    for (index, (bg, _)) in backgrounds.iter().enumerate() {
        let r = ratio(fg, *bg);
        if r < worst.0 {
            worst = (r, index);
        }
    }
    worst
}

/// The color nearest to `fg` that reads at `need` on every background (the number of
/// steps it took, the color), if there is one in that direction.
fn first_passing(
    fg: Color,
    toward: Color,
    backgrounds: &[(Color, &'static str)],
    need: u32,
    nudge: Nudge,
) -> Option<(u32, Color)> {
    (1..=STEPS).find_map(|step| {
        let color = moved(fg, toward, step, nudge);
        (weakest(color, backgrounds).0 >= need).then_some((step, color))
    })
}

/// Moves `fg` until it reads on `bg` at `need`; returns the new color and whether it got
/// there.
pub fn fix(fg: Color, bg: Color, need: u32) -> (Color, bool) {
    let mut color = fg;
    let mut report = Report::default();
    check_all(&mut report, &mut color, &[(bg, "bg")], need, "fg");
    (color, report.unresolved.is_empty())
}

/// `fg` moved in OKLCH lightness (hue and as much chroma as fits kept) until it reads at `need` on
/// every one of `backgrounds`, and whether it got there. The theme editor's "nudge to pass".
pub fn nudge_lightness(
    fg: Color,
    backgrounds: &[(Color, &'static str)],
    need: u32,
) -> (Color, bool) {
    let mut color = fg;
    let mut report = Report {
        nudge: Nudge::Lightness,
        ..Report::default()
    };
    check_all(&mut report, &mut color, backgrounds, need, "fg");
    (color, report.unresolved.is_empty())
}

/// Checks one pair, adjusting `fg` in place and recording what happened.
pub fn check(
    report: &mut Report,
    fg: &mut Color,
    bg: Color,
    need: u32,
    role: &'static str,
    against: &'static str,
) {
    check_all(report, fg, &[(bg, against)], need, role);
}

/// Checks a role against all the backgrounds it is read on (see the module docs).
pub fn check_all(
    report: &mut Report,
    fg: &mut Color,
    backgrounds: &[(Color, &'static str)],
    need: u32,
    role: &'static str,
) {
    let before = *fg;
    let (ratio_before, worst) = weakest(before, backgrounds);
    if ratio_before >= need {
        return;
    }
    let nudge = report.nudge;
    let white = first_passing(before, WHITE, backgrounds, need, nudge);
    let black = first_passing(before, BLACK, backgrounds, need, nudge);
    let after = match (white, black) {
        (Some((w, cw)), Some((b, cb))) => {
            if b < w {
                cb
            } else {
                cw
            }
        }
        (Some((_, c)), None) | (None, Some((_, c))) => c,
        // Nothing passes everywhere: keep what reads best on its worst background.
        (None, None) => {
            let mut best = (ratio_before, before);
            for toward in [WHITE, BLACK] {
                for step in 1..=STEPS {
                    let color = moved(before, toward, step, nudge);
                    let r = weakest(color, backgrounds).0;
                    if r > best.0 {
                        best = (r, color);
                    }
                }
            }
            best.1
        }
    };
    *fg = after;
    let (ratio_after, _) = weakest(after, backgrounds);
    report.adjustments.push(Adjustment {
        role,
        against: backgrounds[worst].1,
        before,
        after,
        required: need,
        ratio_before,
        ratio_after,
    });
    for (bg, name) in backgrounds {
        if ratio(after, *bg) < need && !report.unresolved.contains(&(role, *name)) {
            report.unresolved.push((role, name));
        }
    }
}

/// Guards the palette: the base roles first, then the states derived from them (hover,
/// pressed, text on accents) from the adjusted accents, then those.
pub fn guard_palette(p: &mut Palette, report: &mut Report) {
    let backgrounds = [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_hover, "bg_hover"),
    ];
    check_all(
        report,
        &mut p.text_strong,
        &backgrounds,
        BODY,
        "text_strong",
    );
    check_all(
        report,
        &mut p.text_primary,
        &backgrounds,
        BODY,
        "text_primary",
    );
    check_all(
        report,
        &mut p.text_secondary,
        &backgrounds,
        BODY,
        "text_secondary",
    );
    check_all(report, &mut p.text_dim, &backgrounds, BODY, "text_dim");
    // Feedback colors are read as text (the console's log lines).
    let page_and_surface = [(p.bg_page, "bg_page"), (p.bg_surface, "bg_surface")];
    check_all(report, &mut p.success, &page_and_surface, BODY, "success");
    check_all(report, &mut p.warning, &page_and_surface, BODY, "warning");
    check_all(report, &mut p.danger, &page_and_surface, BODY, "danger");
    check_all(report, &mut p.info, &page_and_surface, BODY, "info");
    guard_ui(p, report);
    // The derived states follow the adjusted accents; the text on a fill moves, not the fill.
    crate::map::derive_states(p);
    for (name, fill) in [
        ("on_accent_primary", p.accent_primary),
        ("on_accent_secondary", p.accent_secondary),
        ("on_accent_tertiary", p.accent_tertiary),
    ] {
        let slot = match name {
            "on_accent_primary" => &mut p.on_accent_primary,
            "on_accent_secondary" => &mut p.on_accent_secondary,
            _ => &mut p.on_accent_tertiary,
        };
        check_all(report, slot, &[(fill, "accent fill")], BODY, name);
    }
}

/// Every fill a control can sit on or hold: the accents and the focus ring are drawn on cards,
/// rows under the pointer, field wells and menus as well as on the page (WCAG 1.4.11, 2.4.7).
fn ui_backgrounds(p: &Palette) -> [(Color, &'static str); 6] {
    [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_hover, "bg_hover"),
        (p.bg_inset, "bg_inset"),
        (p.bg_overlay, "bg_overlay"),
    ]
}

/// Guards the UI colors at 3:1: the accents and the focus ring on every fill, and a control's
/// outline (`border_control`, a text field's edge) on the panels a field sits on and on its own
/// well. The other borders are decorative and stay exempt.
fn guard_ui(p: &mut Palette, report: &mut Report) {
    let fills = ui_backgrounds(p);
    for (role, slot) in [
        ("accent_primary", &mut p.accent_primary),
        ("accent_secondary", &mut p.accent_secondary),
        ("accent_tertiary", &mut p.accent_tertiary),
        ("focus_ring", &mut p.focus_ring),
    ] {
        check_all(report, slot, &fills, LARGE, role);
    }
    let field = [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_inset, "bg_inset"),
    ];
    check_all(
        report,
        &mut p.border_control,
        &field,
        LARGE,
        "border_control",
    );
}

/// Guards what was derived from the (already guarded) palette: the terminal colors, the
/// cursor and the log colors (all read on the terminal's background).
pub fn guard_derived(theme: &mut Theme, report: &mut Report) {
    let background = [(theme.terminal.background, "terminal_background")];
    const NAMES: [&str; 16] = [
        "ansi_0", "ansi_1", "ansi_2", "ansi_3", "ansi_4", "ansi_5", "ansi_6", "ansi_7", "ansi_8",
        "ansi_9", "ansi_10", "ansi_11", "ansi_12", "ansi_13", "ansi_14", "ansi_15",
    ];
    // Color 0 is the background's own black and may not read on it.
    for (index, name) in NAMES.iter().enumerate().skip(1) {
        check_all(
            report,
            &mut theme.terminal.ansi[index],
            &background,
            BODY,
            name,
        );
    }
    check_all(
        report,
        &mut theme.terminal.foreground,
        &background,
        BODY,
        "terminal_foreground",
    );
    // What the console draws its own text in: read on the terminal's background (which may be
    // dark in a light theme).
    for (role, slot) in [
        ("terminal_prompt", &mut theme.terminal.prompt),
        ("terminal_highlight", &mut theme.terminal.highlight),
        ("terminal_muted", &mut theme.terminal.muted),
    ] {
        check_all(report, slot, &background, BODY, role);
    }
    let fill = [(theme.terminal.cursor_fill, "cursor_fill")];
    check_all(
        report,
        &mut theme.terminal.cursor_text,
        &fill,
        BODY,
        "cursor_text",
    );
    // Log lines are printed on the console, so they are read on the terminal's background.
    check_all(report, &mut theme.log.error, &background, BODY, "log_error");
    check_all(report, &mut theme.log.warn, &background, BODY, "log_warn");
    check_all(report, &mut theme.log.info, &background, BODY, "log_info");
    check_all(report, &mut theme.log.debug, &background, BODY, "log_debug");
    check_all(report, &mut theme.log.trace, &background, BODY, "log_trace");
}
