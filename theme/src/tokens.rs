// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The newer Design System format: one `tokens.json` whose families are **lists**.
//!
//! ```text
//! { "color": { "themes": [{ "id": "dark" }, { "id": "light" }],
//!              "tokens": [{ "name": "bg-page", "value": { "dark": "#0a0b12", "light": "#e9ebef" } },
//!                         { "name": "ink", "value": "#0a0b12" }, ...] },
//!   "spacing": { "tokens": [{ "name": "space-1", "value": "4px" }, ...] },
//!   "radius": ..., "shadow": ..., "glowBlur": ..., "gradient": ..., "stroke": ...,
//!   "textSize": ..., "textLeading": ..., "duration": ..., "easing": ..., "type": ...,
//!   "layout": ..., "typography": ... }
//! ```
//!
//! This module turns it into the same `--name: value` tokens the mapper reads for every
//! other format, for **one theme variant** (the first theme listed by default, or the id
//! asked for). What it does:
//!
//! - A color token's value is a string, or an object by theme id; a variant a token does
//!   not have falls back to its first value (brand primitives are the same in every theme).
//! - `{name}` inside a value is a reference and becomes `var(--name)`.
//! - Names are translated to the vocabulary the roles read where they differ (a table
//!   below): the design's `text-secondary` and `text-muted` are the OS's secondary and dim
//!   text, `border-active` its accent border, `gradient-wallpaper` its backdrop, and so on.
//!   The spacing steps become `--space-0`, `--space-1`, ... in order of size.
//! - **Fonts are not read** (`type`): the OS has its own faces, and the caller names them
//!   ([`Input::fonts`](crate::Input::fonts)).
//! - Whatever is not a token this module knows is read under its own name (and used if a
//!   role asks for it), or ignored.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::import::{ImportError, Report};
use crate::json::{self, Json};
use crate::vars::TokenSet;

/// Families whose tokens are read as they are, under `--<name>`, with a value string.
const PLAIN_FAMILIES: [&str; 10] = [
    "radius",
    "shadow",
    "stroke",
    "textSize",
    "duration",
    "easing",
    "gradient",
    // Column gutter (`gutter`), and weights, leading and tracking (`weight-*`, `leading-*`,
    // `tracking-*`): the roles the theme editor's packages carry beside the design system's own
    // families.
    "layout",
    "typography",
    "ambient",
];

/// Design names the roles read under another name: (design name, name in the token set).
/// A name not listed keeps its own.
const RENAMES: [(&str, &str); 24] = [
    ("text-secondary", "text-secondary"),
    ("text-muted", "text-dim"),
    ("border-active", "border-accent"),
    ("gradient-wallpaper", "gradient-backdrop"),
    ("gradient-wallpaper-daylight", "gradient-backdrop-daylight"),
    ("shadow-plate-sm", "shadow-sm"),
    ("shadow-plate-md", "shadow-md"),
    ("shadow-plate-lg", "shadow-lg"),
    ("shadow-bevel", "shadow-inset"),
    // Not glows of an accent: kept out of the `--glow-*` names the glow mapper scans.
    ("glow-strip", "effect-strip"),
    ("glow-pulse-peak", "effect-pulse-peak"),
    ("glow-color-cyan", "color-glow-cyan"),
    ("glow-color-brass", "color-glow-brass"),
    ("glow-color-coral", "color-glow-coral"),
    ("glow-blur-cyan", "blur-glow-cyan"),
    ("glow-blur-brass", "blur-glow-brass"),
    ("glow-blur-coral", "blur-glow-coral"),
    ("glow-blur-pulse", "blur-glow-pulse"),
    ("ease-out-snap", "ease-out"),
    ("ease-in-out-smooth", "ease-in-out"),
    ("ease-in-latch", "ease-in"),
    ("text-boot", "text-5xl"),
    ("stroke-hair", "border-width"),
    ("stroke-focus", "border-width-bold"),
];

/// Whether `text` looks like a tokens.json document (so `import` can tell the formats apart
/// by what is asked, not by guessing: this is only for tests and tools).
pub fn has_color_tokens(document: &Json) -> bool {
    document
        .get("color")
        .and_then(|color| color.get("tokens"))
        .is_some()
}

/// The theme ids listed under `color.themes`, in order.
pub fn theme_ids(document: &Json) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(Json::Array(list)) = document.get("color").and_then(|color| color.get("themes")) {
        for item in list {
            if let Some(id) = item.get("id").and_then(Json::as_str) {
                ids.push(String::from(id));
            }
        }
    }
    ids
}

fn rename(name: &str) -> &str {
    RENAMES
        .iter()
        .find(|(from, _)| *from == name)
        .map_or(name, |(_, to)| *to)
}

/// `{name}` references become `var(--name)`; anything else is copied (a `{` that is not a
/// reference stays, and will fail to read as a value later, which is reported).
fn references(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(open) = rest.find('{') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        match after[1..].find('}') {
            Some(close) => {
                let name = &after[1..1 + close];
                let ok = !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                if ok {
                    out.push_str(&format!("var(--{name})"));
                } else {
                    out.push_str(&after[..close + 2]);
                }
                rest = &after[close + 2..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// A token's value for `variant`: a string as it is, or the member of the object for the
/// theme (else the first member).
fn value_for<'a>(value: &'a Json, variant: &str) -> Option<&'a str> {
    match value {
        Json::String(text) => Some(text),
        Json::Object(members) => members
            .iter()
            .find(|(key, _)| key == variant)
            .or_else(|| members.first())
            .and_then(|(_, found)| found.as_str()),
        _ => None,
    }
}

fn add(tokens: &mut TokenSet, report: &mut Report, name: &str, value: &str) {
    let full = format!("--{}", rename(name));
    if let Err(error) = tokens.add(&full, &references(value)) {
        report.skip(name, crate::import::reason_of(error));
    }
}

fn family_tokens<'a>(document: &'a Json, family: &str) -> &'a [Json] {
    match document.get(family).and_then(|f| f.get("tokens")) {
        Some(Json::Array(list)) => list,
        _ => &[],
    }
}

/// Reads `text` as a tokens.json document into `tokens`, for the theme `variant` (`None`:
/// the first one listed, or `dark` if none is).
pub fn read(
    text: &str,
    variant: Option<&str>,
    tokens: &mut TokenSet,
    report: &mut Report,
) -> Result<(), ImportError> {
    let document = json::parse(text).map_err(ImportError::Manifest)?;
    if !has_color_tokens(&document) {
        return Err(ImportError::NoTokenList);
    }
    let ids = theme_ids(&document);
    let wanted = variant
        .map(String::from)
        .or_else(|| ids.first().cloned())
        .unwrap_or_else(|| String::from("dark"));
    if !ids.is_empty() && !ids.contains(&wanted) {
        return Err(ImportError::UnknownVariant);
    }
    let light = ids.first().is_some_and(|first| *first != wanted);
    for item in family_tokens(&document, "color") {
        let (Some(name), Some(value)) = (
            item.get("name").and_then(Json::as_str),
            item.get("value")
                .and_then(|value| value_for(value, &wanted)),
        ) else {
            report.skip("(color token)", "a token without a name and a value");
            continue;
        };
        add(tokens, report, name, value);
    }
    for family in PLAIN_FAMILIES {
        for item in family_tokens(&document, family) {
            let (Some(name), Some(value)) = (
                item.get("name").and_then(Json::as_str),
                item.get("value")
                    .and_then(|value| value_for(value, &wanted)),
            ) else {
                report.skip("(token)", "a token without a name and a value");
                continue;
            };
            add(tokens, report, name, value);
        }
    }
    spacing(&document, &wanted, tokens, report);
    sizes(&document, tokens, report);
    // The Daylight wallpaper replaces the dark one under the same role.
    if light && let Some(value) = daylight_wallpaper(tokens) {
        let _ = tokens.add("--gradient-backdrop", &value);
    }
    Ok(())
}

/// The spacing and glow-blur lists: the steps in order of size become `--space-0`,
/// `--space-1`, ...; the blur radii keep their names.
fn spacing(document: &Json, variant: &str, tokens: &mut TokenSet, report: &mut Report) {
    let mut steps: Vec<(i64, String)> = Vec::new();
    for item in family_tokens(document, "spacing") {
        // A step may differ by theme, like any other token.
        let (Some(name), Some(value)) = (
            item.get("name").and_then(Json::as_str),
            item.get("value")
                .and_then(|value| value_for(value, variant)),
        ) else {
            report.skip("(spacing token)", "a token without a name and a value");
            continue;
        };
        match crate::value::length(value) {
            Ok(len) => steps.push((i64::from(len.0), String::from(value))),
            Err(_) => report.skip(name, "not a valid length"),
        }
    }
    steps.sort_by_key(|(size, _)| *size);
    for (index, (_, value)) in steps.iter().enumerate() {
        if let Err(error) = tokens.add(&format!("--space-{index}"), value) {
            report.skip("spacing", crate::import::reason_of(error));
        }
    }
    for item in family_tokens(document, "glowBlur") {
        if let (Some(name), Some(value)) = (
            item.get("name").and_then(Json::as_str),
            item.get("value").and_then(Json::as_str),
        ) {
            add(tokens, report, name, value);
        }
    }
}

/// The type sizes are read by name through `PLAIN_FAMILIES`; the line heights are
/// unitless multipliers in the roles and are derived, so the pixel line heights are not used.
fn sizes(document: &Json, tokens: &mut TokenSet, report: &mut Report) {
    for item in family_tokens(document, "textLeading") {
        if let Some(name) = item.get("name").and_then(Json::as_str) {
            // Kept under their own names (nothing reads them): counted, not interpreted.
            if let Some(value) = item.get("value").and_then(Json::as_str) {
                add(tokens, report, name, value);
            }
        }
    }
}

fn daylight_wallpaper(tokens: &TokenSet) -> Option<String> {
    tokens.raw("--gradient-backdrop-daylight").map(String::from)
}
