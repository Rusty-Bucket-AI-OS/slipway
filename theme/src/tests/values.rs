// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typed values: colors, lengths, durations, numbers, easing, shadows, gradients, fonts.

use crate::color::Color;
use crate::roles::{GradientKind, Len, RadialSize};
use crate::value::*;

#[test]
fn hex_colors_in_all_four_lengths() {
    assert_eq!(color("#fff").unwrap(), Color::rgba(255, 255, 255, 255));
    assert_eq!(color("#f0a").unwrap(), Color::rgba(0xff, 0x00, 0xaa, 255));
    assert_eq!(color("#f0a8").unwrap(), Color::rgba(0xff, 0x00, 0xaa, 0x88));
    assert_eq!(
        color("#ff2bd6").unwrap(),
        Color::rgba(0xff, 0x2b, 0xd6, 255)
    );
    assert_eq!(
        color("#FF2BD680").unwrap(),
        Color::rgba(0xff, 0x2b, 0xd6, 0x80)
    );
    assert_eq!(color("  #07060d ").unwrap(), Color::rgb(7, 6, 13));
    for bad in [
        "#", "#ff", "#fffff", "#fffffff", "#ggg", "#12345g", "ff2bd6", "# fff",
    ] {
        assert_eq!(color(bad), Err(ValueError::Syntax), "{bad:?}");
    }
}

#[test]
fn rgb_and_rgba_in_every_notation() {
    assert_eq!(
        color("rgb(255, 43, 214)").unwrap(),
        Color::rgb(255, 43, 214)
    );
    assert_eq!(color("rgb(255 43 214)").unwrap(), Color::rgb(255, 43, 214));
    assert_eq!(
        color("rgba(255,43,214,.55)").unwrap(),
        Color::rgba(255, 43, 214, 140)
    );
    assert_eq!(
        color("rgba(255, 43, 214, 0.9)").unwrap(),
        Color::rgba(255, 43, 214, 230)
    );
    assert_eq!(
        color("rgb(255 43 214 / 50%)").unwrap(),
        Color::rgba(255, 43, 214, 128)
    );
    assert_eq!(
        color("rgb(100%, 0%, 50%)").unwrap(),
        Color::rgb(255, 0, 128)
    );
    assert_eq!(color("rgba(0,0,0,0)").unwrap(), Color::rgba(0, 0, 0, 0));
    assert_eq!(color("rgba(1,2,3,1)").unwrap(), Color::rgba(1, 2, 3, 255));
    // Out-of-range channels clamp, as in CSS.
    assert_eq!(color("rgb(300, -5, 10)").unwrap(), Color::rgb(255, 0, 10));
    assert_eq!(color("rgba(1,2,3,2)").unwrap(), Color::rgba(1, 2, 3, 255));
    assert_eq!(color("transparent").unwrap(), Color::rgba(0, 0, 0, 0));
    assert_eq!(color("white").unwrap(), Color::rgb(255, 255, 255));
    assert_eq!(color("black").unwrap(), Color::rgb(0, 0, 0));
    for bad in [
        "rgb()",
        "rgb(1,2)",
        "rgb(1,2,3,4,5)",
        "rgb(a,b,c)",
        "rgb(1,2,3",
        "rgba 1,2,3",
        "red",
        "",
    ] {
        assert!(color(bad).is_err(), "{bad:?}");
    }
    assert_eq!(color("hsl(10, 50%, 50%)"), Err(ValueError::Unsupported));
}

#[test]
fn lengths_in_px_and_rem() {
    assert_eq!(length("0").unwrap(), Len(0));
    assert_eq!(length("4px").unwrap(), Len::from_px(4));
    assert_eq!(length("0.25rem").unwrap(), Len::from_px(4));
    assert_eq!(length("0.875rem").unwrap(), Len::from_px(14));
    assert_eq!(length("8rem").unwrap(), Len::from_px(128));
    assert_eq!(length("999px").unwrap().px(), 999);
    assert_eq!(length("1.5px").unwrap(), Len(96));
    assert_eq!(length("-2px").unwrap(), Len(-128));
    assert_eq!(length(" 12px ").unwrap(), Len::from_px(12));
    assert_eq!(length("10%"), Err(ValueError::Unsupported));
    assert_eq!(length("1em"), Err(ValueError::Unsupported));
    for bad in ["px", "12", "12 px", "1..5px", "12pxx", "", "--5px"] {
        assert!(length(bad).is_err(), "{bad:?}");
    }
    assert_eq!(length("99999999999px"), Err(ValueError::Range));
    assert_eq!(length("999999999px"), Err(ValueError::Range));
}

#[test]
fn durations_numbers_and_tracking() {
    assert_eq!(duration_ms("120ms").unwrap(), 120);
    assert_eq!(duration_ms("0.4s").unwrap(), 400);
    assert_eq!(duration_ms("2s").unwrap(), 2000);
    assert_eq!(duration_ms("0.5ms").unwrap(), 1);
    assert!(
        duration_ms("-1s").is_err() && duration_ms("700s").is_err() && duration_ms("5").is_err()
    );
    assert_eq!(number_milli("0.95").unwrap(), 950);
    assert_eq!(number_milli("1.55").unwrap(), 1550);
    assert_eq!(number_milli("700").unwrap(), 700_000);
    assert_eq!(number_milli("-.5").unwrap(), -500);
    assert_eq!(number_milli("0.12345").unwrap(), 123);
    assert_eq!(number_milli("0.1235").unwrap(), 124, "rounded");
    assert!(
        number_milli("1px").is_err() && number_milli("").is_err() && number_milli(".").is_err()
    );
    assert_eq!(em_milli("-0.02em").unwrap(), -20);
    assert_eq!(em_milli("0.28em").unwrap(), 280);
    assert_eq!(em_milli("0").unwrap(), 0);
    assert!(em_milli("0.1px").is_err());
}

#[test]
fn easing_curves() {
    let e = easing("cubic-bezier(0.22, 1, 0.36, 1)").unwrap();
    assert_eq!((e.x1, e.y1, e.x2, e.y2), (220, 1000, 360, 1000));
    let bounce = easing("cubic-bezier(0.34, 1.56, 0.64, 1)").unwrap();
    assert_eq!(bounce.y1, 1560, "y may leave 0..1");
    assert_eq!(
        easing("cubic-bezier(1.5, 0, 0, 1)"),
        Err(ValueError::Range),
        "x must be in 0..1"
    );
    for bad in [
        "cubic-bezier(1,2,3)",
        "cubic-bezier(a,b,c,d)",
        "ease",
        "cubic-bezier(0,0,1,1",
        "cubic-bezier(0,0,1,1))",
    ] {
        assert!(easing(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn shadows_and_glows() {
    let glow = shadows("0 0 24px rgba(255,43,214,.55), 0 0 4px rgba(255,43,214,.9)").unwrap();
    assert_eq!(glow.count, 2);
    assert_eq!(glow.layers()[0].blur, Len::from_px(24));
    assert_eq!(glow.layers()[0].color, Color::rgba(255, 43, 214, 140));
    assert_eq!(glow.layers()[1].blur, Len::from_px(4));
    let inset = shadows("inset 0 1px 0 rgba(255,255,255,.06)").unwrap();
    assert!(inset.layers()[0].inset && inset.layers()[0].y == Len::from_px(1));
    let drop = shadows("0 8px 28px rgba(5,2,15,.55)").unwrap();
    assert_eq!(
        (drop.layers()[0].y.px(), drop.layers()[0].blur.px()),
        (8, 28)
    );
    let spread = shadows("1px 2px 3px 4px #000").unwrap();
    assert_eq!(spread.layers()[0].spread, Len::from_px(4));
    let color_first = shadows("#fff 1px 1px").unwrap();
    assert_eq!(color_first.layers()[0].x, Len::from_px(1));
    assert_eq!(
        shadows("1px 1px #000, 2px 2px #111, 3px 3px #222, 4px 4px #333")
            .unwrap()
            .count,
        4
    );
    assert_eq!(
        shadows("1px 1px #000, 1px 1px #000, 1px 1px #000, 1px 1px #000, 1px 1px #000"),
        Err(ValueError::TooMany)
    );
    for bad in [
        "",
        "0 0",
        "0 #000",
        "0 0 0 0 0 #000",
        "1px 1px #000 #111",
        "1px 1px",
        "none, 1px 1px #000",
        "None",
    ] {
        assert!(shadows(bad).is_err(), "{bad:?}");
    }
    // `none` is CSS for no shadow at all: a list with no layers.
    let none = shadows(" none ").unwrap();
    assert_eq!((none.count, none.layers().len()), (0, 0));
}

#[test]
fn linear_gradients_with_angles_stops_and_defaults() {
    let g = gradient("linear-gradient(120deg, #ff2bd6 0%, #9d4eff 50%, #19e3ff 100%)").unwrap();
    assert_eq!(g.kind, GradientKind::Linear { angle: 120 });
    let stops: Vec<(u16, u32)> = g.stops().iter().map(|s| (s.at, s.color.pixel())).collect();
    assert_eq!(stops, [(0, 0xff2bd6), (500, 0x9d4eff), (1000, 0x19e3ff)]);
    // No angle is "to bottom" (180); positions default: first 0, last 100 %, the rest even.
    let g = gradient("linear-gradient(#000, #111, #222, #333)").unwrap();
    assert_eq!(g.kind, GradientKind::Linear { angle: 180 });
    assert_eq!(
        g.stops().iter().map(|s| s.at).collect::<Vec<_>>(),
        [0, 333, 667, 1000]
    );
    // Positions never go backwards.
    let g = gradient("linear-gradient(#000 60%, #111 20%, #222)").unwrap();
    assert_eq!(
        g.stops().iter().map(|s| s.at).collect::<Vec<_>>(),
        [600, 600, 1000]
    );
    assert_eq!(
        gradient("linear-gradient(to right, #000, #fff)")
            .unwrap()
            .kind,
        GradientKind::Linear { angle: 90 }
    );
    assert_eq!(
        gradient("linear-gradient(to top left, #000, #fff)")
            .unwrap()
            .kind,
        GradientKind::Linear { angle: 315 }
    );
    assert_eq!(
        gradient("linear-gradient(-90deg, #000, #fff)")
            .unwrap()
            .kind,
        GradientKind::Linear { angle: 270 }
    );
    assert_eq!(
        gradient("linear-gradient(450deg, #000, #fff)")
            .unwrap()
            .kind,
        GradientKind::Linear { angle: 90 }
    );
    assert_eq!(
        gradient("linear-gradient(0deg, rgba(1,2,3,.5) 10%, #fff)")
            .unwrap()
            .stops()[0]
            .color
            .a,
        128
    );
}

#[test]
fn radial_gradients_and_their_center() {
    let g =
        gradient("radial-gradient(120% 90% at 50% -10%, #2a0f4a 0%, #120c1f 45%, #07060d 100%)")
            .unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Radial {
            x: 500,
            y: -100,
            size: RadialSize::Percent { rx: 1200, ry: 900 }
        }
    );
    assert_eq!(g.count, 3);
    let g = gradient(
        "radial-gradient(60% 60% at 50% 50%, rgba(157,78,255,.45) 0%, rgba(157,78,255,0) 70%)",
    )
    .unwrap();
    assert_eq!(
        g.kind,
        GradientKind::Radial {
            x: 500,
            y: 500,
            size: RadialSize::Percent { rx: 600, ry: 600 }
        }
    );
    assert_eq!(g.stops()[1].at, 700);
    assert_eq!(
        gradient("radial-gradient(#000, #fff)").unwrap().kind,
        GradientKind::Radial {
            x: 500,
            y: 500,
            size: RadialSize::DEFAULT
        }
    );
}

/// The layout of `radial-gradient(GEOMETRY, #000, #fff)`.
fn radial(geometry: &str) -> Result<GradientKind, ValueError> {
    gradient(&format!("radial-gradient({geometry}, #000, #fff)")).map(|g| g.kind)
}

fn at(x: i16, y: i16, size: RadialSize) -> GradientKind {
    GradientKind::Radial { x, y, size }
}

#[test]
fn a_position_with_nothing_before_it_is_read() {
    // AUD-2026-10-15-14: `at 20% 30%` was drawn at the center with no error.
    assert_eq!(radial("at 20% 30%"), Ok(at(200, 300, RadialSize::DEFAULT)));
    assert_eq!(radial("at 0% 100%"), Ok(at(0, 1000, RadialSize::DEFAULT)));
}

#[test]
fn keyword_positions_in_either_order() {
    let d = RadialSize::DEFAULT;
    for (text, x, y) in [
        ("at left top", 0, 0),
        ("at top left", 0, 0),
        ("at right bottom", 1000, 1000),
        ("at bottom right", 1000, 1000),
        ("at center", 500, 500),
        ("at left", 0, 500),
        ("at top", 500, 0),
        ("at center top", 500, 0),
        ("at top center", 500, 0),
        ("at left 25%", 0, 250),
        ("at 25% bottom", 250, 1000),
        ("at 30%", 300, 500),
    ] {
        assert_eq!(radial(text), Ok(at(x, y, d)), "{text}");
    }
    for bad in ["at left right", "at top bottom", "at", "at 25% left"] {
        assert_eq!(radial(bad), Err(ValueError::Syntax), "{bad}");
    }
    assert_eq!(radial("at right 10% top 20%"), Err(ValueError::Unsupported));
    assert_eq!(radial("at 10px 20px"), Err(ValueError::Unsupported));
}

#[test]
fn the_size_and_shape_are_kept() {
    for (text, size) in [
        (
            "ellipse 120% 90% at 78% 6%",
            RadialSize::Percent { rx: 1200, ry: 900 },
        ),
        ("120% 90%", RadialSize::Percent { rx: 1200, ry: 900 }),
        ("circle", RadialSize::FarthestCorner { circle: true }),
        ("ellipse", RadialSize::FarthestCorner { circle: false }),
        (
            "circle closest-side",
            RadialSize::ClosestSide { circle: true },
        ),
        (
            "closest-side circle",
            RadialSize::ClosestSide { circle: true },
        ),
        (
            "closest-corner",
            RadialSize::ClosestCorner { circle: false },
        ),
        (
            "ellipse farthest-side",
            RadialSize::FarthestSide { circle: false },
        ),
        (
            "farthest-corner",
            RadialSize::FarthestCorner { circle: false },
        ),
        ("40px", RadialSize::Pixels { rx: 40, ry: 40 }),
        ("circle 40px", RadialSize::Pixels { rx: 40, ry: 40 }),
        ("ellipse 40px 20px", RadialSize::Pixels { rx: 40, ry: 20 }),
        ("0 0", RadialSize::Pixels { rx: 0, ry: 0 }),
    ] {
        let want_x = if text.contains(" at ") { 780 } else { 500 };
        let want_y = if text.contains(" at ") { 60 } else { 500 };
        assert_eq!(radial(text), Ok(at(want_x, want_y, size)), "{text}");
    }
    for bad in [
        "circle 50%",
        "circle 10px 20px",
        "ellipse 10px",
        "circle ellipse",
        "closest-side farthest-side",
        "closest-side 10px",
        "-10px",
        "10px 20px 30px",
    ] {
        assert_eq!(radial(bad), Err(ValueError::Syntax), "{bad}");
    }
    assert_eq!(radial("10px 50%"), Err(ValueError::Unsupported));
    assert_eq!(radial("10em"), Err(ValueError::Unsupported));
}

#[test]
fn bad_and_oversized_gradients_are_errors() {
    for bad in [
        "linear-gradient()",
        "linear-gradient(#000)",
        "linear-gradient(120deg)",
        "linear-gradient(#000, nope)",
        "linear-gradient(1turn, #000, #fff)",
        "conic-gradient(#000, #fff)",
        "linear-gradient(#000, #fff",
        "linear-gradient(#000 10px, #fff)",
        "#000",
        "",
    ] {
        assert!(gradient(bad).is_err(), "{bad:?}");
    }
    let nine = format!("linear-gradient({})", ["#000"; 9].join(", "));
    assert_eq!(gradient(&nine), Err(ValueError::TooMany));
    let eight = format!("linear-gradient({})", ["#000"; 8].join(", "));
    assert_eq!(gradient(&eight).unwrap().count, 8);
}

#[test]
fn font_families_take_the_first_name() {
    assert_eq!(
        family("'Anton', 'Arial Narrow', sans-serif")
            .unwrap()
            .as_str(),
        "Anton"
    );
    assert_eq!(
        family("\"Space Grotesk\", system-ui").unwrap().as_str(),
        "Space Grotesk"
    );
    assert_eq!(
        family("JetBrains Mono, monospace").unwrap().as_str(),
        "JetBrains Mono"
    );
    assert_eq!(family("monospace").unwrap().as_str(), "monospace");
    assert!(family("").is_err() && family("''").is_err());
    assert!(family(&format!("'{}'", "x".repeat(33))).is_err());
    assert!(family("'bad\u{7}name'").is_err());
    assert_eq!(
        family(&format!("'{}'", "x".repeat(32)))
            .unwrap()
            .as_str()
            .len(),
        32
    );
}

#[test]
fn splitting_respects_parentheses_and_quotes() {
    assert_eq!(
        split_top("a, b(c, d), 'e, f', g", b','),
        ["a", "b(c, d)", "'e, f'", "g"]
    );
    assert_eq!(split_top("", b','), [""]);
    assert_eq!(split_top("a,,b", b','), ["a", "", "b"]);
}

#[test]
fn the_radii_follow_the_size() {
    // A 200 by 100 box, the center at (50, 25): the sides are 50 / 150 across and 25 / 75 down.
    let r = |size: RadialSize| size.radii(50, 25, 200, 100);
    assert_eq!(r(RadialSize::ClosestSide { circle: false }), (50, 25));
    assert_eq!(r(RadialSize::ClosestSide { circle: true }), (25, 25));
    assert_eq!(r(RadialSize::FarthestSide { circle: false }), (150, 75));
    assert_eq!(r(RadialSize::FarthestSide { circle: true }), (150, 150));
    assert_eq!(r(RadialSize::ClosestCorner { circle: true }), (55, 55)); // hypot(50, 25)
    assert_eq!(r(RadialSize::ClosestCorner { circle: false }), (70, 35));
    assert_eq!(r(RadialSize::FarthestCorner { circle: true }), (167, 167)); // hypot(150, 75)
    assert_eq!(r(RadialSize::FarthestCorner { circle: false }), (212, 106));
    assert_eq!(r(RadialSize::Percent { rx: 1200, ry: 900 }), (240, 90));
    assert_eq!(r(RadialSize::Pixels { rx: 40, ry: 10 }), (40, 10));
    // Never zero, and a center outside the box measures to the sides from outside.
    assert_eq!(
        RadialSize::Pixels { rx: 0, ry: 0 }.radii(0, 0, 10, 10),
        (1, 1)
    );
    assert_eq!(
        RadialSize::FarthestSide { circle: false }.radii(100, -10, 200, 100),
        (100, 110)
    );
}

#[test]
fn the_rusty_bucket_backdrop_is_as_tall_as_a_browser_draws_it() {
    // `ellipse 120% 90% at 78% 6%` at 1920x1080: the vertical radius is 90 % of the height (972 px). Drawn
    // as farthest-corner before, it was 0.94 * 1080 * sqrt 2, about 1435 px: 1.48 times too tall.
    let g = crate::RUSTY_BUCKET.gradients.backdrop;
    let GradientKind::Radial { x, y, size } = g.kind else {
        panic!("the backdrop is radial");
    };
    let (cx, cy) = (1920 * i64::from(x) / 1000, 1080 * i64::from(y) / 1000);
    assert_eq!(size.radii(cx, cy, 1920, 1080), (2304, 972));
}
