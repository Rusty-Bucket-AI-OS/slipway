// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `var()` resolution: chains, fallbacks, cycles, depth, size.

use crate::limits::*;
use crate::vars::{AddError, ResolveError, TokenSet};

fn set(tokens: &[(&str, &str)]) -> TokenSet {
    let mut set = TokenSet::new();
    for (name, value) in tokens {
        set.add(name, value).expect("a valid token");
    }
    set
}

#[test]
fn plain_values_and_chains_resolve() {
    let t = set(&[("--a", "#fff"), ("--b", "var(--a)"), ("--c", "var(--b)")]);
    assert_eq!(t.resolve("--a").unwrap(), "#fff");
    assert_eq!(t.resolve("--c").unwrap(), "#fff");
    assert_eq!(t.len(), 3);
}

#[test]
fn references_inside_bigger_values_are_substituted() {
    let t = set(&[
        ("--m", "#ff2bd6"),
        ("--c", "#19e3ff"),
        ("--g", "linear-gradient(120deg, var(--m) 0%, var(--c) 100%)"),
        ("--rgba", "rgba(var(--r), var(--r), 0, .5)"),
        ("--r", "10"),
    ]);
    assert_eq!(
        t.resolve("--g").unwrap(),
        "linear-gradient(120deg, #ff2bd6 0%, #19e3ff 100%)"
    );
    assert_eq!(t.resolve("--rgba").unwrap(), "rgba(10, 10, 0, .5)");
}

#[test]
fn fallbacks_are_used_only_when_the_name_is_missing() {
    let t = set(&[
        ("--a", "1"),
        ("--x", "var(--missing, 7)"),
        ("--y", "var(--a, 7)"),
        ("--z", "var(--no, var(--a))"),
    ]);
    assert_eq!(t.resolve("--x").unwrap(), "7");
    assert_eq!(t.resolve("--y").unwrap(), "1");
    assert_eq!(t.resolve("--z").unwrap(), "1");
    let nested = set(&[("--n", "var(--m, rgba(1, 2, 3, .5))")]);
    assert_eq!(
        nested.resolve("--n").unwrap(),
        "rgba(1, 2, 3, .5)",
        "a comma inside the fallback's parentheses"
    );
}

#[test]
fn missing_names_are_errors() {
    let t = set(&[("--a", "var(--nope)")]);
    assert_eq!(t.resolve("--a"), Err(ResolveError::Missing));
    assert_eq!(t.resolve("--absent"), Err(ResolveError::Missing));
}

#[test]
fn cycles_are_detected_not_followed() {
    let direct = set(&[("--a", "var(--a)")]);
    assert_eq!(direct.resolve("--a"), Err(ResolveError::Cycle));
    let two = set(&[("--a", "x var(--b)"), ("--b", "var(--a) y")]);
    assert_eq!(two.resolve("--a"), Err(ResolveError::Cycle));
    assert_eq!(two.resolve("--b"), Err(ResolveError::Cycle));
    let three = set(&[
        ("--a", "var(--b)"),
        ("--b", "var(--c)"),
        ("--c", "var(--a)"),
    ]);
    assert_eq!(three.resolve("--a"), Err(ResolveError::Cycle));
    // Using the same name twice is not a cycle.
    let twice = set(&[("--a", "1"), ("--b", "var(--a) var(--a)")]);
    assert_eq!(twice.resolve("--b").unwrap(), "1 1");
    // A cycle in a fallback's reference chain.
    let tricky = set(&[("--a", "var(--b, 1)"), ("--b", "var(--a, 2)")]);
    assert_eq!(tricky.resolve("--a"), Err(ResolveError::Cycle));
}

#[test]
fn the_depth_limit_stops_long_chains() {
    let mut tokens = vec![("--n0".to_string(), "5".to_string())];
    for i in 1..=MAX_VAR_DEPTH + 4 {
        tokens.push((format!("--n{i}"), format!("var(--n{})", i - 1)));
    }
    let mut t = TokenSet::new();
    for (n, v) in &tokens {
        t.add(n, v).unwrap();
    }
    assert_eq!(
        t.resolve(&format!("--n{}", MAX_VAR_DEPTH - 1)).unwrap(),
        "5"
    );
    assert_eq!(
        t.resolve(&format!("--n{}", MAX_VAR_DEPTH + 4)),
        Err(ResolveError::TooDeep)
    );
}

#[test]
fn exponential_growth_is_cut_by_the_size_limit() {
    // Each level doubles the text: 2^16 copies without a limit.
    let mut t = TokenSet::new();
    t.add("--l0", "xxxxxxxxxxxxxxxx").unwrap();
    for i in 1..14 {
        t.add(
            &format!("--l{i}"),
            &format!("var(--l{}) var(--l{})", i - 1, i - 1),
        )
        .unwrap();
    }
    assert_eq!(t.resolve("--l13"), Err(ResolveError::TooLong));
    assert!(t.resolve("--l4").is_ok());
}

#[test]
fn malformed_calls_are_errors() {
    for bad in [
        "var(",
        "var(--a",
        "var()",
        "var(a)",
        "x var(--a, (1",
        "var( )",
    ] {
        let t = set(&[("--a", "1"), ("--t", bad)]);
        assert!(t.resolve("--t").is_err(), "{bad:?}");
    }
}

#[test]
fn bad_tokens_are_refused_when_added() {
    let mut t = TokenSet::new();
    assert_eq!(t.add("a", "1"), Err(AddError::BadName));
    assert_eq!(t.add("--", "1"), Err(AddError::BadName));
    assert_eq!(t.add("--a b", "1"), Err(AddError::BadName));
    assert_eq!(
        t.add(&format!("--{}", "n".repeat(MAX_NAME_LEN)), "1"),
        Err(AddError::BadName)
    );
    assert_eq!(t.add("--a", "  "), Err(AddError::BadValue));
    assert_eq!(
        t.add("--a", &"x".repeat(MAX_VALUE_LEN + 1)),
        Err(AddError::BadValue)
    );
    for i in 0..MAX_TOKENS {
        t.add(&format!("--t{i}"), "1").unwrap();
    }
    assert_eq!(t.add("--one-more", "1"), Err(AddError::TooMany));
    t.add("--t5", "2")
        .expect("redefining an existing name is fine");
    assert_eq!(t.raw("--t5"), Some("2"));
}

#[test]
fn a_later_definition_wins() {
    let mut t = TokenSet::new();
    t.add("--a", "1").unwrap();
    t.add("--a", "2").unwrap();
    assert_eq!(t.resolve("--a").unwrap(), "2");
    assert_eq!(t.names().count(), 1);
}
