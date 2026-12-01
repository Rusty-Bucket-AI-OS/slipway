// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Non-text contrast (WCAG 1.4.11, 2.4.7): a text field's outline, the accents and the focus ring
//! read at 3:1 on every fill they are drawn on, in every built-in theme and in an imported one.

use crate::contrast::{BODY, LARGE, guard_palette, ratio};
use crate::import::Report;
use crate::roles::Palette;
use crate::{BUILT_IN, CORPORATE_BUILT_IN, DEEP_SEA_BUILT_IN};

/// The fills a control's outline touches: the panels a field sits on and the field's own well.
fn field_fills(p: &Palette) -> [(crate::color::Color, &'static str); 4] {
    [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_inset, "bg_inset"),
    ]
}

/// Every fill an accent or the focus ring is drawn on.
fn ui_fills(p: &Palette) -> [(crate::color::Color, &'static str); 6] {
    [
        (p.bg_page, "bg_page"),
        (p.bg_surface, "bg_surface"),
        (p.bg_raised, "bg_raised"),
        (p.bg_hover, "bg_hover"),
        (p.bg_inset, "bg_inset"),
        (p.bg_overlay, "bg_overlay"),
    ]
}

#[test]
fn every_built_in_theme_passes_non_text_contrast() {
    for (name, theme) in BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter())
    {
        let p = &theme.palette;
        for (bg, bg_name) in field_fills(p) {
            let r = ratio(p.border_control, bg);
            assert!(r >= LARGE, "{name}: border_control on {bg_name} is {r}");
        }
        for (role, fg) in [
            ("accent_primary", p.accent_primary),
            ("accent_secondary", p.accent_secondary),
            ("accent_tertiary", p.accent_tertiary),
            ("focus_ring", p.focus_ring),
        ] {
            for (bg, bg_name) in ui_fills(p) {
                let r = ratio(fg, bg);
                assert!(r >= LARGE, "{name}: {role} on {bg_name} is {r}");
            }
        }
    }
}

/// The ring around an accent-filled active control (the screenshot chooser's chosen mode, G12) reads at 3:1 on that
/// fill in every built-in theme: in the default dark theme the focus ring was the fill's own cyan.
#[test]
fn the_active_ring_reads_on_the_accent_fill_in_every_built_in_theme() {
    for (name, theme) in BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter())
    {
        let p = &theme.palette;
        let r = ratio(p.active_ring(), p.accent_primary);
        assert!(
            r >= LARGE,
            "{name}: the active ring on accent_primary is {r}"
        );
    }
}

/// The stick bar's words and outlines (3g of the 2026-11-04 run) read on its warning fill at body-text contrast in every built-in
/// theme: the text on the warning fill is derived, never a color of its own.
#[test]
fn text_on_the_warning_fill_reads_in_every_built_in_theme() {
    for (name, theme) in BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter())
    {
        let p = &theme.palette;
        let r = ratio(p.on_warning(), p.warning);
        assert!(r >= BODY, "{name}: the text on the warning fill is {r}");
    }
}

#[test]
fn the_guard_is_idempotent_on_the_built_in_themes() {
    // A guarded theme needs nothing more: the generated files are already what the guard makes.
    for (name, theme) in BUILT_IN
        .iter()
        .chain(DEEP_SEA_BUILT_IN.iter())
        .chain(CORPORATE_BUILT_IN.iter())
    {
        let mut p = theme.palette;
        let mut report = Report::default();
        guard_palette(&mut p, &mut report);
        assert!(
            report.adjustments.is_empty(),
            "{name}: {:?}",
            report.adjustments
        );
    }
}

#[test]
fn a_focus_ring_that_fails_only_on_a_raised_card_is_fixed() {
    // A light theme: page and surface are near white, a raised card is a mid gray. The ring passes
    // on the page and fails on the card (the hole AUD-2026-10-15-02 found).
    let mut p = crate::RUSTY_BUCKET_DAYLIGHT.palette;
    p.bg_raised = crate::color::Color::from_hex(0x9a9a9a);
    p.focus_ring = crate::color::Color::from_hex(0x707070);
    assert!(ratio(p.focus_ring, p.bg_page) >= LARGE);
    assert!(ratio(p.focus_ring, p.bg_raised) < LARGE);
    let mut report = Report::default();
    guard_palette(&mut p, &mut report);
    assert!(
        ratio(p.focus_ring, p.bg_raised) >= LARGE,
        "{}",
        ratio(p.focus_ring, p.bg_raised)
    );
    assert!(report.adjustments.iter().any(|a| a.role == "focus_ring"));
}

#[test]
fn a_field_outline_as_faint_as_the_frame_is_raised_to_three_to_one() {
    let mut p = crate::RUSTY_BUCKET.palette;
    p.border_control = p.border_default;
    assert!(ratio(p.border_control, p.bg_surface) < LARGE);
    let mut report = Report::default();
    guard_palette(&mut p, &mut report);
    for (bg, bg_name) in field_fills(&p) {
        let r = ratio(p.border_control, bg);
        assert!(r >= LARGE, "border_control on {bg_name} is {r}");
    }
    // The decorative frame is exempt and left as it was.
    assert_eq!(p.border_default, crate::RUSTY_BUCKET.palette.border_default);
}
