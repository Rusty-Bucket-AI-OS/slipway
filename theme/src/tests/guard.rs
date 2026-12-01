// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The WCAG AA contrast guard.

use super::from_css;
use crate::color::{BLACK, Color, WHITE, contrast_x100};
use crate::contrast::{BODY, LARGE, check, fix, ratio};
use crate::import::Report;

#[test]
fn a_passing_pair_is_left_alone() {
    let mut report = Report::default();
    let mut fg = Color::from_hex(0xffeffb);
    check(
        &mut report,
        &mut fg,
        Color::from_hex(0x07060d),
        BODY,
        "text",
        "bg",
    );
    assert_eq!(fg, Color::from_hex(0xffeffb));
    assert!(report.adjustments.is_empty());
}

#[test]
fn a_failing_pair_moves_the_text_until_it_passes_and_says_so() {
    // Mid gray text on a dark page: 3.8:1, below body text's 4.5:1.
    let bg = Color::from_hex(0x101010);
    let mut fg = Color::from_hex(0x606060);
    assert!(ratio(fg, bg) < BODY);
    let mut report = Report::default();
    check(&mut report, &mut fg, bg, BODY, "text_dim", "bg_page");
    assert!(ratio(fg, bg) >= BODY, "now {}", ratio(fg, bg));
    assert!(fg.r > 0x60, "lightened on a dark page");
    let [adjustment] = report.adjustments.as_slice() else {
        panic!("one adjustment");
    };
    assert_eq!(
        (adjustment.role, adjustment.against),
        ("text_dim", "bg_page")
    );
    assert_eq!(adjustment.before, Color::from_hex(0x606060));
    assert_eq!(adjustment.after, fg);
    assert_eq!(adjustment.required, BODY);
    assert!(adjustment.ratio_before < BODY && adjustment.ratio_after >= BODY);
    assert!(report.unresolved.is_empty());
    // The same text on a light page darkens instead.
    let light = Color::from_hex(0xf4f4f4);
    let mut fg = Color::from_hex(0x9a9a9a);
    check(&mut report, &mut fg, light, BODY, "text_dim", "bg_page");
    assert!(ratio(fg, light) >= BODY && fg.r < 0x9a);
}

#[test]
fn ui_colors_need_only_three_to_one() {
    let bg = Color::from_hex(0x101010);
    let mut accent = Color::from_hex(0x4a4a60); // about 2.3:1
    let mut report = Report::default();
    check(
        &mut report,
        &mut accent,
        bg,
        LARGE,
        "accent_primary",
        "bg_page",
    );
    let after = ratio(accent, bg);
    assert!((LARGE..BODY + 100).contains(&after), "{after}");
    assert_eq!(report.adjustments[0].required, LARGE);
}

#[test]
fn transparent_text_is_judged_by_what_it_looks_like() {
    let bg = Color::from_hex(0x000000);
    // White at 10 % opacity on black is nearly invisible.
    assert!(ratio(Color::rgba(255, 255, 255, 26), bg) < 200);
    assert!(ratio(Color::rgba(255, 255, 255, 255), bg) >= BODY);
}

#[test]
fn a_pair_that_no_color_can_pass_is_reported_unresolved() {
    // No color reaches 15:1 on a mid gray.
    let bg = Color::from_hex(0x808080);
    let (best, passed) = fix(Color::from_hex(0x777777), bg, 1500);
    assert!(!passed);
    assert!(best == BLACK || best == WHITE || ratio(best, bg) > 400);
    let mut report = Report::default();
    let mut fg = Color::from_hex(0x777777);
    check(&mut report, &mut fg, bg, 1500, "text", "bg");
    assert_eq!(report.unresolved, [("text", "bg")]);
    assert!(report.adjustments[0].ratio_after < 1500);
}

#[test]
fn fixing_picks_the_better_direction_on_every_background() {
    for bg_hex in [
        0x000000u32,
        0x101010,
        0x404040,
        0x808080,
        0xc0c0c0,
        0xf0f0f0,
        0xffffff,
        0x2a0f4a,
        0xffe08a,
    ] {
        let bg = Color::from_hex(bg_hex);
        for fg_hex in [
            0x808080u32,
            0x777777,
            0x888888,
            0x555555,
            0xaaaaaa,
            0xff2bd6,
            0x19e3ff,
        ] {
            let (fixed, passed) = fix(Color::from_hex(fg_hex), bg, BODY);
            assert!(
                passed,
                "{fg_hex:06x} on {bg_hex:06x} -> {fixed:?}: {}",
                ratio(fixed, bg)
            );
            assert!(contrast_x100(fixed, bg) >= BODY);
        }
    }
}

#[test]
fn an_imported_theme_with_weak_text_is_adjusted_and_reported() {
    let imported = from_css(
        ":root { --bg-page: #101820; --text-body: #f0f0f0; --text-muted: #3a4450; --text-dim: #2c3540;
                --accent-primary: #1a2a3a; --danger: #203040; --warning: #ffc24d; }",
    );
    let t = imported.theme;
    let page = t.palette.bg_page;
    assert!(ratio(t.palette.text_secondary, page) >= BODY);
    assert!(ratio(t.palette.text_dim, page) >= BODY);
    assert!(ratio(t.palette.danger, page) >= BODY);
    assert!(ratio(t.palette.accent_primary, page) >= LARGE);
    let roles: Vec<&str> = imported.report.adjustments.iter().map(|a| a.role).collect();
    for role in ["text_secondary", "text_dim", "danger", "accent_primary"] {
        assert!(roles.contains(&role), "{role} not reported: {roles:?}");
    }
    assert!(
        !roles.contains(&"warning"),
        "a passing color is not touched"
    );
    assert!(imported.report.unresolved.is_empty());
    // What was derived afterwards uses the adjusted colors: logs and the terminal.
    assert_eq!(t.log.error, t.palette.danger);
    assert_eq!(t.log.debug, t.palette.text_secondary);
    assert_eq!(t.terminal.ansi[1], t.palette.danger);
}

#[test]
fn every_guarded_pair_of_an_imported_theme_passes_or_is_listed() {
    let themes = [
        ":root { --bg-page: #ffffff; --text-body: #cccccc; --accent-primary: #eeeeee; }",
        ":root { --bg-page: #808080; --text-body: #888888; --accent-primary: #777777; }",
        ":root { --bg-page: #000000; --text-body: #050505; --accent-primary: #0a0a0a; --info: #020202; }",
        ":root { --bg-page: #f0e68c; --text-body: #bdb76b; --success: #9acd32; --warning: #ffd700; }",
    ];
    for css in themes {
        let imported = from_css(css);
        let t = imported.theme;
        let p = t.palette;
        let listed = |role: &str| imported.report.unresolved.iter().any(|(r, _)| *r == role);
        for (name, fg, need) in [
            ("text_primary", p.text_primary, BODY),
            ("text_secondary", p.text_secondary, BODY),
            ("text_dim", p.text_dim, BODY),
            ("danger", p.danger, BODY),
            ("accent_primary", p.accent_primary, LARGE),
            ("focus_ring", p.focus_ring, LARGE),
        ] {
            assert!(
                ratio(fg, p.bg_page) >= need || listed(name),
                "{css}: {name} {:?} on {:?} is {}",
                fg,
                p.bg_page,
                ratio(fg, p.bg_page)
            );
        }
        assert!(
            ratio(t.terminal.cursor_text, t.terminal.cursor_fill) >= BODY || listed("cursor_text"),
            "{css}"
        );
    }
}

#[test]
fn the_default_theme_text_pairs_all_pass() {
    let t = super::unicorn().theme;
    let p = t.palette;
    for bg in [p.bg_page, p.bg_surface, p.bg_raised, p.bg_hover] {
        for text in [p.text_strong, p.text_primary, p.text_secondary, p.text_dim] {
            assert!(ratio(text, bg) >= BODY);
        }
    }
    for fill in [p.accent_primary, p.accent_secondary, p.accent_tertiary] {
        assert!(ratio(fill, p.bg_page) >= LARGE);
    }
    for index in 1..16 {
        assert!(
            ratio(t.terminal.ansi[index], t.terminal.background) >= BODY,
            "ansi {index}"
        );
    }
}

#[test]
fn text_must_read_on_every_surface_at_once_so_the_fix_considers_them_all() {
    use crate::contrast::check_all;
    // Two backgrounds that pull in opposite directions: a dark page and a light surface.
    let backgrounds = [
        (Color::from_hex(0x101010), "dark"),
        (Color::from_hex(0xe0e0e0), "light"),
    ];
    let mut text = Color::from_hex(0x808080);
    let mut report = Report::default();
    check_all(&mut report, &mut text, &backgrounds, 300, "text");
    // 3:1 on both is possible for some gray.
    assert!(ratio(text, backgrounds[0].0) >= 300 && ratio(text, backgrounds[1].0) >= 300);
    assert!(report.unresolved.is_empty());
    // At 4.5:1 on both no color works: the best one is kept and both failing pairs listed.
    let mut text = Color::from_hex(0x808080);
    let mut report = Report::default();
    check_all(&mut report, &mut text, &backgrounds, BODY, "text");
    assert!(
        report.unresolved.contains(&("text", "dark"))
            || report.unresolved.contains(&("text", "light"))
    );
    assert!(report.adjustments[0].ratio_after >= report.adjustments[0].ratio_before);
}

/// Regression, found by the fuzz replay: a mid-tone orange page. Its raised and hover
/// surfaces are lighter, so no color reads at 4.5:1 on all of them; the guard used to
/// leave the text failing on the page itself without listing it.
#[test]
fn a_mid_tone_page_keeps_the_best_text_and_lists_what_cannot_pass() {
    let imported = from_css(":root { --bg: #cc4400; }");
    let p = imported.theme.palette;
    for (role, color) in [
        ("text_primary", p.text_primary),
        ("text_secondary", p.text_secondary),
        ("text_dim", p.text_dim),
    ] {
        let fails_somewhere = [p.bg_page, p.bg_surface, p.bg_raised, p.bg_hover]
            .iter()
            .any(|bg| ratio(color, *bg) < BODY);
        let listed = imported.report.unresolved.iter().any(|(r, _)| *r == role);
        assert!(!fails_somewhere || listed, "{role}");
        if listed {
            // Every pair that still fails is named.
            for (bg, name) in [
                (p.bg_page, "bg_page"),
                (p.bg_surface, "bg_surface"),
                (p.bg_raised, "bg_raised"),
                (p.bg_hover, "bg_hover"),
            ] {
                if ratio(color, bg) < BODY {
                    assert!(
                        imported.report.unresolved.contains(&(role, name)),
                        "{role} on {name}"
                    );
                }
            }
        }
    }
    // The same page with a manifest-escape color (the second fuzz finding) behaves the same.
    let manifest = r##"{"tokens": [{"name": "--bg-page", "value": "\u0023D02030"}, {"name": "--text-body", "value": "\ud83e\udd80"}]}"##;
    let imported = crate::import(&crate::Input {
        manifest: Some(manifest),
        css: &[],
        ..crate::Input::default()
    })
    .unwrap();
    let p = imported.theme.palette;
    let listed = imported
        .report
        .unresolved
        .iter()
        .any(|(r, _)| *r == "text_primary");
    assert!(ratio(p.text_primary, p.bg_page) >= BODY || listed);
}
