// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The CSS reader: only `:root` custom properties, everything else skipped.

use crate::css::{CssError, parse_root};
use crate::limits::*;

fn declarations(css: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    parse_root(css, &mut out).expect("within limits");
    out
}

fn pairs(css: &str) -> Vec<(&'static str, &'static str)> {
    // Leaks nothing important in a test; keeps the assertions short.
    declarations(css)
        .into_iter()
        .map(|(n, v)| {
            (
                &*Box::leak(n.into_boxed_str()),
                &*Box::leak(v.into_boxed_str()),
            )
        })
        .collect()
}

#[test]
fn root_custom_properties_are_read_in_order() {
    let got = pairs(":root { --a: 1px; --b:  #fff ; --c-d_e: var(--a); }");
    assert_eq!(
        got,
        [("--a", "1px"), ("--b", "#fff"), ("--c-d_e", "var(--a)")]
    );
}

#[test]
fn comments_strings_and_important_do_not_confuse_it() {
    let css = "/* top */ :root /* x */ { /* c */ --font: 'A;B}', \"C\"; --n: 5 /* gone */ !important; --u: url(data:x;y); }";
    assert_eq!(
        pairs(css),
        [
            ("--font", "'A;B}', \"C\""),
            ("--n", "5"),
            ("--u", "url(data:x;y)")
        ]
    );
    // A semicolon inside parentheses does not end a declaration.
    assert_eq!(
        pairs(":root{--g:f(a;b);--h:2}"),
        [("--g", "f(a;b)"), ("--h", "2")]
    );
}

#[test]
fn everything_that_is_not_a_root_custom_property_is_skipped() {
    let css = "
        @import url('https://example.com/a.css');
        @charset 'utf-8';
        @media (min-width: 10px) { :root { --media: 1; } }
        @font-face { font-family: X; src: url(x.woff); }
        body { color: red; --not-root: 1; }
        .a, .b { --x: 2; }
        :root { color: red; width: 5px; --kept: 3; background: url(x); --also: 4 }
        :root:hover { --hover: 5; }
        html { --html: 6; }
    ";
    assert_eq!(pairs(css), [("--kept", "3"), ("--also", "4")]);
}

#[test]
fn a_selector_list_with_root_and_repeated_blocks_are_read() {
    let css = "html, :root { --a: 1; } :root { --a: 2; --b: 3; }";
    assert_eq!(pairs(css), [("--a", "1"), ("--a", "2"), ("--b", "3")]);
}

#[test]
fn nested_rules_inside_root_are_skipped() {
    let css = ":root { --a: 1; .nested { --b: 2; } --c: 3; @media (x) { --d: 4; } --e: 5; }";
    let names: Vec<_> = pairs(css).into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"--a") && !names.contains(&"--b") && !names.contains(&"--d"));
}

#[test]
fn bad_declarations_are_dropped_not_fatal() {
    let css = ":root { --: 1; -x: 2; --ok: 3; --bad name: 4; --empty:; --semi; --é: 5; foo; --w: ; --z: 9 }";
    assert_eq!(pairs(css), [("--ok", "3"), ("--z", "9")]);
}

#[test]
fn unterminated_input_is_handled_without_panicking() {
    for css in [
        ":root { --a: 1",
        ":root { --a: 'unterminated",
        ":root {",
        ":root",
        "{",
        "}",
        ";",
        "@",
        "@media",
        ":root { /* never closed",
        "/* only a comment",
        ":root { --a: (1;",
        "\u{e9}\u{e9}{",
        ":root { --a: \u{1F980}",
        ":root { \u{1F980}",
        ":root { --a: '\\",
        ":root { --a: 1; } }",
        "}}}} :root{--a:1}",
    ] {
        let mut out = Vec::new();
        let _ = parse_root(css, &mut out);
    }
    // The end of the input ends the last declaration, as in a browser.
    assert_eq!(
        pairs(":root { --a: 1; --b: 2"),
        [("--a", "1"), ("--b", "2")]
    );
    assert_eq!(pairs(":root { --a: 1; } trailing garbage"), [("--a", "1")]);
}

#[test]
fn multi_byte_text_survives_whole() {
    assert_eq!(
        pairs(":root { --label: '🦀 café'; }"),
        [("--label", "'🦀 café'")]
    );
}

#[test]
fn depth_size_and_count_limits_hold() {
    // A block nested too deep gives up on the rest of the input (and does not recurse).
    let deep = format!("{}:root{{--a:1}}", "a{".repeat(MAX_CSS_DEPTH + 5));
    assert!(pairs(&deep).is_empty());
    let bomb = "{".repeat(200_000);
    assert!(pairs(&bomb).is_empty());
    let parens = format!(":root{{--a:{}}}", "(".repeat(100_000));
    let _ = pairs(&parens);
    let huge = " ".repeat(MAX_CSS_BYTES + 1);
    let mut out = Vec::new();
    assert_eq!(parse_root(&huge, &mut out), Err(CssError::TooLarge));
    let many: String = (0..MAX_TOKENS + 5).map(|i| format!("--t{i}:1;")).collect();
    let mut out = Vec::new();
    assert_eq!(
        parse_root(&format!(":root{{{many}}}"), &mut out),
        Err(CssError::TooManyTokens)
    );
    assert_eq!(out.len(), MAX_TOKENS);
    let long_value = format!(":root{{--a:{}}}", "x".repeat(MAX_VALUE_LEN + 1));
    assert!(
        pairs(&long_value).is_empty(),
        "an over-long value is dropped"
    );
    let long_name = format!(":root{{--{}:1}}", "n".repeat(MAX_NAME_LEN));
    assert!(pairs(&long_name).is_empty());
}

#[test]
fn the_vendored_files_give_their_tokens() {
    let colors = declarations(super::COLORS);
    assert!(colors.contains(&("--ink-900".into(), "#07060d".into())));
    assert!(colors.iter().any(|(n, _)| n == "--gradient-tears"));
    assert_eq!(
        declarations(super::FONTS).len(),
        0,
        "fonts.css has only an @import"
    );
    let all: usize = [super::COLORS, super::SPACING, super::TYPOGRAPHY]
        .iter()
        .map(|css| declarations(css).len())
        .sum();
    assert_eq!(
        all,
        112 + 15 + 3,
        "the CSS has the manifest's 112 tokens, the OS's 15 ambient ones and its 3 card widths"
    );
}
