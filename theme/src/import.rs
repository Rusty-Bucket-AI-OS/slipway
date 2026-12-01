// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The importer's entry point: documents in, a [`Theme`] and a [`Report`] out.

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::Color;
use crate::css::{self, CssError};
use crate::json::{self, Json, JsonError};
use crate::limits::{MAX_CSS_FILES, MAX_REPORT_ENTRIES};
use crate::map;
use crate::roles::Theme;
use crate::vars::TokenSet;

/// What to import.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input<'a> {
    /// The text of `_ds_manifest.json`, if the design system has one.
    pub manifest: Option<&'a str>,
    /// The text of each CSS token file (only their `:root` custom properties are read).
    pub css: &'a [&'a str],
    /// Reserved for `rusty-theme.toml` (role overrides, ADR-0036): not read yet.
    pub overrides: Option<&'a str>,
    /// The text of a `tokens.json` (the Design System format whose families are lists; see
    /// [`crate::tokens`]), read before the manifest and the CSS.
    pub tokens: Option<&'a str>,
    /// Which theme of the `tokens.json` to read (its `color.themes` id); the first listed if
    /// `None`.
    pub variant: Option<&'a str>,
    /// The font families to put in the `fonts` roles: display, sans, mono. A design system's
    /// own font tokens are for faces the OS may not have, so the caller who knows the OS's
    /// faces names them here, and `tokens.json`'s `type` is never read.
    pub fonts: Option<[&'a str; 3]>,
}

/// Why nothing could be imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The manifest is not valid JSON (or breaks a limit).
    Manifest(JsonError),
    /// The manifest is JSON but has no `tokens` array.
    NoTokenList,
    /// A stylesheet breaks a limit.
    Css(CssError),
    /// More than [`MAX_CSS_FILES`] stylesheets.
    TooManyFiles,
    /// No usable token at all.
    NoTokens,
    /// The `tokens.json` has no theme with the id asked for.
    UnknownVariant,
    /// A card width token is not a length, is out of range, or the widths do not grow from small
    /// to large (the card widths are read strictly: [`crate::card`]).
    CardWidth(crate::card::CardWidthError),
}

/// A token that was left out, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The token name (cut to 64 bytes).
    pub name: String,
    /// What was wrong.
    pub reason: &'static str,
}

/// A text color that was changed to meet WCAG AA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adjustment {
    /// The role that was changed.
    pub role: &'static str,
    /// The background role it is read on.
    pub against: &'static str,
    /// The color the design system gave.
    pub before: Color,
    /// The color now.
    pub after: Color,
    /// The ratio required, times 100 (450 is 4.5:1).
    pub required: u32,
    /// The ratio before, times 100.
    pub ratio_before: u32,
    /// The ratio after, times 100 (below `required` only if no color could pass).
    pub ratio_after: u32,
}

/// What the importer did besides produce a theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Tokens read.
    pub tokens: usize,
    /// Tokens left out (the first [`MAX_REPORT_ENTRIES`]).
    pub skipped: Vec<Skipped>,
    /// How many tokens were left out in all.
    pub skipped_total: usize,
    /// Roles the design system did not define, which were derived.
    pub derived: Vec<&'static str>,
    /// Contrast adjustments, in the order made.
    pub adjustments: Vec<Adjustment>,
    /// Pairs that no color could bring to the required ratio.
    pub unresolved: Vec<(&'static str, &'static str)>,
    /// How the guard moves a failing color (the importer mixes toward white or black; the
    /// day and night themes move its lightness in OKLCH).
    pub(crate) nudge: crate::contrast::Nudge,
}

impl Report {
    /// Notes that something called `name` was left out (the caller's own, like a file it could not
    /// read), for the same report as the importer's.
    pub fn skip(&mut self, name: &str, reason: &'static str) {
        self.skipped_total += 1;
        if self.skipped.len() < MAX_REPORT_ENTRIES {
            let cut = name
                .char_indices()
                .take(64)
                .last()
                .map_or(0, |(i, c)| i + c.len_utf8());
            self.skipped.push(Skipped {
                name: String::from(&name[..cut]),
                reason,
            });
        }
    }

    pub(crate) fn derive(&mut self, role: &'static str) {
        if !self.derived.contains(&role) {
            self.derived.push(role);
        }
    }
}

/// A theme and the report of how it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    /// The theme, with every role filled and every guarded pair at AA (or listed in
    /// `report.unresolved`).
    pub theme: Theme,
    /// What was skipped, derived and adjusted.
    pub report: Report,
}

/// Imports a design system.
pub fn import(input: &Input<'_>) -> Result<Imported, ImportError> {
    if input.css.len() > MAX_CSS_FILES {
        return Err(ImportError::TooManyFiles);
    }
    let mut report = Report::default();
    let mut tokens = TokenSet::new();
    if let Some(text) = input.tokens {
        crate::tokens::read(text, input.variant, &mut tokens, &mut report)?;
    }
    if let Some(text) = input.manifest {
        add_manifest(text, &mut tokens, &mut report)?;
    }
    for text in input.css {
        let mut declarations = Vec::new();
        css::parse_root(text, &mut declarations).map_err(ImportError::Css)?;
        for (name, value) in declarations {
            if let Err(error) = tokens.add(&name, &value) {
                report.skip(&name, reason_of(error));
            }
        }
    }
    if tokens.is_empty() {
        return Err(ImportError::NoTokens);
    }
    report.tokens = tokens.len();
    crate::card::check_tokens(&tokens)?;
    let mut theme = map::build(&tokens, &mut report);
    crate::card::check_order(&theme.shape)?;
    if let Some([display, sans, mono]) = input.fonts {
        theme.fonts = crate::roles::Fonts {
            display: crate::roles::Name::new(display),
            sans: crate::roles::Name::new(sans),
            mono: crate::roles::Name::new(mono),
        };
        report.derived.retain(|role| !role.starts_with("fonts."));
    }
    Ok(Imported { theme, report })
}

pub(crate) fn reason_of(error: crate::vars::AddError) -> &'static str {
    match error {
        crate::vars::AddError::TooMany => "too many tokens",
        crate::vars::AddError::BadName => "bad token name",
        crate::vars::AddError::BadValue => "empty or too long value",
    }
}

fn add_manifest(text: &str, tokens: &mut TokenSet, report: &mut Report) -> Result<(), ImportError> {
    let document = json::parse(text).map_err(ImportError::Manifest)?;
    let Some(Json::Array(list)) = document.get("tokens") else {
        return Err(ImportError::NoTokenList);
    };
    for item in list {
        let (Some(name), Some(value)) = (
            item.get("name").and_then(Json::as_str),
            item.get("value").and_then(Json::as_str),
        ) else {
            report.skip("(manifest entry)", "an entry without a name and a value");
            continue;
        };
        if let Err(error) = tokens.add(name, value) {
            report.skip(name, reason_of(error));
        }
    }
    Ok(())
}
