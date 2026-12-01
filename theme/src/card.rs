// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card width tokens (`card-width-sm`, `-md`, `-lg`): how wide a dialog or a panel over a page
//! gets, at most, in design pixels. They are the one place a card's width is written; the lock
//! card, Lighthouse, the installer and Try it first read them (the apps through the theme roles
//! 109 to 111) and scale them with the UI.
//!
//! This reader is **strict**, unlike the rest of the importer: a token that is there but is not a
//! length, or is outside [`MIN_PX`] to [`MAX_PX`], or a set that does not grow from small to
//! large, makes the whole design system an [`ImportError::CardWidth`], so a bad file never
//! replaces the theme in use. A token that is not there keeps the usual default and is listed as
//! derived.

use crate::import::ImportError;
use crate::roles::Shape;
use crate::vars::TokenSet;

/// The token names: small, medium, large.
pub const NAMES: [&str; 3] = ["--card-width-sm", "--card-width-md", "--card-width-lg"];

/// The narrowest a card may be, in design pixels.
pub const MIN_PX: i32 = 240;

/// The widest a card may be, in design pixels.
pub const MAX_PX: i32 = 1600;

/// What is wrong with the card widths of a design system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardWidthError {
    /// The token is not a length (or a `var()` that does not resolve to one).
    NotALength(&'static str),
    /// The token is under [`MIN_PX`] or over [`MAX_PX`].
    OutOfRange(&'static str),
    /// The small width is over the medium one, or the medium is over the large one.
    OutOfOrder,
}

impl CardWidthError {
    /// A plain sentence for a person, saying which token and what to do.
    pub fn message(self) -> &'static str {
        match self {
            CardWidthError::NotALength(name) => match name {
                "--card-width-sm" => "card-width-sm is not a length (write it like 520px)",
                "--card-width-md" => "card-width-md is not a length (write it like 640px)",
                _ => "card-width-lg is not a length (write it like 720px)",
            },
            CardWidthError::OutOfRange(name) => match name {
                "--card-width-sm" => "card-width-sm must be 240px to 1600px",
                "--card-width-md" => "card-width-md must be 240px to 1600px",
                _ => "card-width-lg must be 240px to 1600px",
            },
            CardWidthError::OutOfOrder => {
                "the card widths must grow: card-width-sm, then md, then lg"
            }
        }
    }
}

/// Checks the card width tokens that are there (before they are mapped).
pub(crate) fn check_tokens(tokens: &TokenSet) -> Result<(), ImportError> {
    for name in NAMES {
        if tokens.raw(name).is_none() {
            continue;
        }
        let read = tokens
            .resolve(name)
            .ok()
            .and_then(|text| crate::value::length(&text).ok());
        let Some(len) = read else {
            return Err(ImportError::CardWidth(CardWidthError::NotALength(name)));
        };
        if !(MIN_PX * 64..=MAX_PX * 64).contains(&len.0) {
            return Err(ImportError::CardWidth(CardWidthError::OutOfRange(name)));
        }
    }
    Ok(())
}

/// Checks the order of the mapped widths (a width that was not given is its default).
pub(crate) fn check_order(shape: &Shape) -> Result<(), ImportError> {
    let (sm, md, lg) = (
        shape.card_width_sm,
        shape.card_width_md,
        shape.card_width_lg,
    );
    if sm.0 <= md.0 && md.0 <= lg.0 {
        Ok(())
    } else {
        Err(ImportError::CardWidth(CardWidthError::OutOfOrder))
    }
}
