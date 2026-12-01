// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The JSON reader.

use crate::json::{Json, JsonError, parse};
use crate::limits::*;

#[test]
fn scalars_arrays_and_objects_read_as_written() {
    assert_eq!(parse(" null ").unwrap(), Json::Null);
    assert_eq!(parse("true").unwrap(), Json::Bool(true));
    assert_eq!(parse("false").unwrap(), Json::Bool(false));
    assert_eq!(parse("-12.5e+3").unwrap(), Json::Number("-12.5e+3".into()));
    assert_eq!(parse("0").unwrap(), Json::Number("0".into()));
    let doc = parse(r#"{"a": [1, "two", {"b": null}], "c": "d"}"#).unwrap();
    assert_eq!(doc.get("c").and_then(Json::as_str), Some("d"));
    let Some(Json::Array(items)) = doc.get("a") else {
        panic!("a is an array");
    };
    assert_eq!(items.len(), 3);
    assert_eq!(items[2].get("b"), Some(&Json::Null));
    assert_eq!(parse("{}").unwrap(), Json::Object(vec![]));
    assert_eq!(parse("[]").unwrap(), Json::Array(vec![]));
}

#[test]
fn a_repeated_key_gives_its_last_value() {
    let doc = parse(r#"{"k": "first", "k": "second"}"#).unwrap();
    assert_eq!(doc.get("k").and_then(Json::as_str), Some("second"));
}

#[test]
fn strings_decode_every_escape_and_surrogate_pairs() {
    let doc = parse(r#""q\" b\\ s\/ \b\f\n\r\t é 🦀 A""#).unwrap();
    assert_eq!(
        doc.as_str(),
        Some("q\" b\\ s/ \u{8}\u{c}\n\r\t \u{e9} \u{1F980} A")
    );
    // Raw multi-byte characters pass through.
    assert_eq!(parse("\"é🦀\"").unwrap().as_str(), Some("é🦀"));
}

#[test]
fn malformed_documents_are_errors_with_a_position() {
    for bad in [
        "",
        " ",
        "{",
        "[",
        "}",
        "]",
        r#"{"a"}"#,
        r#"{"a":}"#,
        r#"{"a":1,}"#,
        "[1,]",
        "[1 2]",
        "{a: 1}",
        "{'a': 1}",
        "tru",
        "nul",
        "01",
        "1.",
        ".5",
        "-",
        "1e",
        "+1",
        "\"abc",
        r#""\x""#,
        r#""\u12""#,
        r#""\ud800""#,
        r#""\udc00""#,
        r#""\ud800A""#,
        "\"line\nbreak\"",
        "1 2",
        "{} {}",
        "[1]]",
    ] {
        assert!(
            matches!(parse(bad), Err(JsonError::Syntax(_))),
            "{bad:?}: {:?}",
            parse(bad)
        );
    }
    assert_eq!(parse("[1, x]"), Err(JsonError::Syntax(4)));
}

#[test]
fn nesting_size_and_node_limits_hold() {
    let deep_ok = format!(
        "{}{}",
        "[".repeat(MAX_JSON_DEPTH),
        "]".repeat(MAX_JSON_DEPTH)
    );
    assert!(parse(&deep_ok).is_ok());
    let n = MAX_JSON_DEPTH + 1;
    assert_eq!(
        parse(&format!("{}{}", "[".repeat(n), "]".repeat(n))),
        Err(JsonError::TooDeep)
    );
    assert_eq!(
        parse(&"[".repeat(100_000)),
        Err(JsonError::TooDeep),
        "a depth bomb stops at the limit"
    );
    let objects = format!("{}0{}", "{\"a\":".repeat(n), "}".repeat(n));
    assert_eq!(parse(&objects), Err(JsonError::TooDeep));
    assert_eq!(
        parse(&format!("\"{}\"", "x".repeat(MAX_JSON_STRING + 1))),
        Err(JsonError::TooBig)
    );
    assert!(parse(&format!("\"{}\"", "x".repeat(MAX_JSON_STRING))).is_ok());
    let many = format!("[{}0]", "0,".repeat(MAX_JSON_NODES));
    assert_eq!(parse(&many), Err(JsonError::TooBig));
    assert_eq!(
        parse(&" ".repeat(MAX_JSON_BYTES + 1)),
        Err(JsonError::TooLarge)
    );
    assert_eq!(
        parse(&format!("1{}", "0".repeat(100))),
        Err(JsonError::TooBig)
    );
}

#[test]
fn the_vendored_manifest_parses_with_its_tokens() {
    let doc = parse(super::MANIFEST).unwrap();
    let Some(Json::Array(tokens)) = doc.get("tokens") else {
        panic!("tokens");
    };
    assert_eq!(tokens.len(), 112);
    assert_eq!(
        tokens[0].get("name").and_then(Json::as_str),
        Some("--ink-900")
    );
    assert_eq!(
        tokens[0].get("value").and_then(Json::as_str),
        Some("#07060d")
    );
}
