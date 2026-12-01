// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tokens of one design system and `var()` resolution.
//!
//! A [`TokenSet`] holds `--name -> value text`, the later definition of a name winning
//! (the CSS cascade for a single `:root`). [`TokenSet::resolve`] substitutes `var(--x)`
//! and `var(--x, fallback)` recursively: at most [`MAX_VAR_DEPTH`] references deep, a
//! reference to a name already being resolved is a **cycle** (an error, never a loop),
//! and the result may not grow past [`MAX_RESOLVED_LEN`] bytes.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::limits::{MAX_NAME_LEN, MAX_RESOLVED_LEN, MAX_TOKENS, MAX_VALUE_LEN, MAX_VAR_DEPTH};

/// Why a value could not be resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// `var()` of a name that is not defined (and has no fallback).
    Missing,
    /// A name that refers, directly or through others, to itself.
    Cycle,
    /// More than [`MAX_VAR_DEPTH`] references deep.
    TooDeep,
    /// The substituted value is longer than [`MAX_RESOLVED_LEN`].
    TooLong,
    /// A `var(` that is not closed or has no name.
    Malformed,
}

/// Why a token was refused when added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddError {
    /// More than [`MAX_TOKENS`].
    TooMany,
    /// A name that is not `--` plus letters, digits, `-` and `_`, or too long.
    BadName,
    /// An empty value, or one longer than [`MAX_VALUE_LEN`].
    BadValue,
}

/// All the tokens of a design system.
#[derive(Clone, Debug, Default)]
pub struct TokenSet {
    values: BTreeMap<String, String>,
}

impl TokenSet {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many distinct names.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether there are no tokens.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Adds (or redefines) a token.
    pub fn add(&mut self, name: &str, value: &str) -> Result<(), AddError> {
        let name_ok = name.len() > 2
            && name.len() <= MAX_NAME_LEN
            && name.starts_with("--")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !name_ok {
            return Err(AddError::BadName);
        }
        let value = value.trim();
        if value.is_empty() || value.len() > MAX_VALUE_LEN {
            return Err(AddError::BadValue);
        }
        if !self.values.contains_key(name) && self.values.len() >= MAX_TOKENS {
            return Err(AddError::TooMany);
        }
        self.values.insert(String::from(name), String::from(value));
        Ok(())
    }

    /// The raw text of a token.
    pub fn raw(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// The names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// The value of `name` with every `var()` substituted.
    pub fn resolve(&self, name: &str) -> Result<String, ResolveError> {
        let raw = self.raw(name).ok_or(ResolveError::Missing)?;
        let mut stack = Vec::new();
        stack.push(name);
        self.substitute(raw, &mut stack)
    }

    /// Substitutes the `var()` calls inside `text` (which belongs to the name on top of
    /// `stack`).
    fn substitute<'a>(
        &'a self,
        text: &str,
        stack: &mut Vec<&'a str>,
    ) -> Result<String, ResolveError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("var(") {
            out.push_str(&rest[..at]);
            let call = &rest[at + 4..];
            let close = matching_paren(call).ok_or(ResolveError::Malformed)?;
            let (reference, fallback) = match top_level_comma(&call[..close]) {
                Some(comma) => (&call[..comma], Some(call[comma + 1..close].trim())),
                None => (&call[..close], None),
            };
            let reference = reference.trim();
            let replacement = self.reference(reference, fallback, stack)?;
            out.push_str(&replacement);
            if out.len() > MAX_RESOLVED_LEN {
                return Err(ResolveError::TooLong);
            }
            rest = &call[close + 1..];
        }
        out.push_str(rest);
        if out.len() > MAX_RESOLVED_LEN {
            return Err(ResolveError::TooLong);
        }
        Ok(out)
    }

    fn reference<'a>(
        &'a self,
        name: &str,
        fallback: Option<&str>,
        stack: &mut Vec<&'a str>,
    ) -> Result<String, ResolveError> {
        if !name.starts_with("--") {
            return Err(ResolveError::Malformed);
        }
        let Some((key, raw)) = self.values.get_key_value(name) else {
            return match fallback {
                Some(text) => self.substitute(text, stack),
                None => Err(ResolveError::Missing),
            };
        };
        if stack.contains(&key.as_str()) {
            return Err(ResolveError::Cycle);
        }
        if stack.len() >= MAX_VAR_DEPTH {
            return Err(ResolveError::TooDeep);
        }
        stack.push(key);
        let result = self.substitute(raw, stack);
        stack.pop();
        result
    }
}

/// The index of the `)` that closes the call whose text (after `(`) is `text`.
fn matching_paren(text: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The first comma not inside parentheses.
fn top_level_comma(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return Some(at),
            _ => {}
        }
    }
    None
}
