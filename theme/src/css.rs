// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading custom properties out of CSS, and **nothing else**.
//!
//! The only thing taken from a stylesheet is the declarations `--name: value;` inside a
//! rule whose selector is `:root`. Every other rule, every at-rule (`@import`, `@media`,
//! `@font-face`, ...), every ordinary property and anything nested is **skipped**: no
//! layout, no scripting, no urls followed. Comments and strings are understood (so a `;`
//! or `}` inside a font name or a comment does not end anything), blocks and
//! parentheses are depth-limited, and a stylesheet that makes no sense just yields
//! fewer tokens. It never panics.

use alloc::string::String;
use alloc::vec::Vec;

use crate::limits::{MAX_CSS_BYTES, MAX_CSS_DEPTH, MAX_NAME_LEN, MAX_TOKENS, MAX_VALUE_LEN};

/// Why a stylesheet was refused outright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CssError {
    /// More than [`MAX_CSS_BYTES`].
    TooLarge,
    /// More than [`MAX_TOKENS`] custom properties.
    TooManyTokens,
}

/// A custom property as written: `--name` and its value text.
pub type Declaration = (String, String);

/// Appends the custom properties of every `:root` rule in `text` to `out`, in order
/// (a later declaration of the same name overrides an earlier one when looked up).
/// `out` may already hold tokens from other files; the total stays within
/// [`MAX_TOKENS`].
pub fn parse_root(text: &str, out: &mut Vec<Declaration>) -> Result<(), CssError> {
    if text.len() > MAX_CSS_BYTES {
        return Err(CssError::TooLarge);
    }
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        at = skip_space_and_comments(bytes, at);
        let Some(&byte) = bytes.get(at) else {
            break;
        };
        if byte == b'@' {
            at = skip_at_rule(bytes, at);
            continue;
        }
        if byte == b'}' || byte == b';' {
            at += 1;
            continue;
        }
        // A selector, up to its block.
        let (selector_end, found_block) = find_block_start(bytes, at);
        if !found_block {
            break;
        }
        let selector = clean_selector(&text[at..selector_end]);
        let block_start = selector_end + 1;
        let (block_end, closed) = skip_block(bytes, block_start);
        // The body ends before the closing brace (an ASCII byte, so a safe cut), or at
        // the end of the input when the block never closes.
        let body_end = if closed { block_end - 1 } else { block_end };
        if selector.split(',').any(|part| part.trim() == ":root") {
            declarations(&text[block_start..body_end.max(block_start)], out)?;
        }
        at = block_end;
    }
    Ok(())
}

/// The selector with comments cut and whitespace collapsed.
fn clean_selector(raw: &str) -> String {
    let mut text = String::new();
    let bytes = raw.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let next = skip_space_and_comments(bytes, at);
        if next > at && !text.is_empty() {
            text.push(' ');
        }
        at = next;
        if at >= bytes.len() {
            break;
        }
        let start = at;
        while at < bytes.len()
            && !bytes[at].is_ascii_whitespace()
            && !bytes[at..].starts_with(b"/*")
        {
            at += 1;
        }
        text.push_str(&raw[start..at]);
    }
    text
}

/// Skips whitespace and `/* */` comments (an unterminated comment runs to the end).
fn skip_space_and_comments(bytes: &[u8], mut at: usize) -> usize {
    loop {
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if bytes[at.min(bytes.len())..].starts_with(b"/*") {
            at += 2;
            match bytes[at.min(bytes.len())..]
                .windows(2)
                .position(|pair| pair == b"*/")
            {
                Some(end) => at += end + 2,
                None => return bytes.len(),
            }
        } else {
            return at.min(bytes.len());
        }
    }
}

/// Skips a quoted string starting at the quote; returns the index after it (a string
/// ends at its closing quote, or at the end of the line when it never closes).
fn skip_string(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'\n' => return at,
            byte if byte == quote => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// Finds the `{` that starts the block of the rule at `from`. Returns its index and
/// whether there was one (a `;` first, as in a stray statement, ends the search).
fn find_block_start(bytes: &[u8], from: usize) -> (usize, bool) {
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'{' => return (at, true),
            b';' => return (at, false),
            b'"' | b'\'' => at = skip_string(bytes, at),
            b'/' if bytes.get(at + 1) == Some(&b'*') => at = skip_space_and_comments(bytes, at),
            _ => at += 1,
        }
    }
    (bytes.len(), false)
}

/// Skips a block whose `{` is just before `from`; returns the index after its `}` and
/// whether it was closed. Nesting deeper than [`MAX_CSS_DEPTH`] gives up on the whole
/// rest of the input (not closed).
fn skip_block(bytes: &[u8], from: usize) -> (usize, bool) {
    let mut depth = 1usize;
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'{' => {
                depth += 1;
                if depth > MAX_CSS_DEPTH {
                    return (bytes.len(), false);
                }
                at += 1;
            }
            b'}' => {
                depth -= 1;
                at += 1;
                if depth == 0 {
                    return (at, true);
                }
            }
            b'"' | b'\'' => at = skip_string(bytes, at),
            b'/' if bytes.get(at + 1) == Some(&b'*') => at = skip_space_and_comments(bytes, at),
            _ => at += 1,
        }
    }
    (bytes.len(), false)
}

/// Skips an at-rule: up to its `;`, or through its block.
fn skip_at_rule(bytes: &[u8], from: usize) -> usize {
    let (end, has_block) = find_block_start(bytes, from);
    if has_block {
        skip_block(bytes, end + 1).0
    } else {
        (end + 1).min(bytes.len())
    }
}

/// Reads the declarations of one block body, keeping the custom properties.
fn declarations(body: &str, out: &mut Vec<Declaration>) -> Result<(), CssError> {
    let bytes = body.as_bytes();
    let (mut start, mut at) = (0, 0);
    let (mut parens, mut braces) = (0usize, 0usize);
    while at <= bytes.len() {
        let end_of_declaration = match bytes.get(at) {
            None => true,
            Some(b'"' | b'\'') => {
                at = skip_string(bytes, at);
                continue;
            }
            Some(b'/') if bytes.get(at + 1) == Some(&b'*') => {
                at = skip_space_and_comments(bytes, at);
                continue;
            }
            Some(b'(') => {
                parens = (parens + 1).min(MAX_CSS_DEPTH);
                false
            }
            Some(b')') => {
                parens = parens.saturating_sub(1);
                false
            }
            Some(b'{') => {
                braces = (braces + 1).min(MAX_CSS_DEPTH);
                false
            }
            Some(b'}') => {
                braces = braces.saturating_sub(1);
                false
            }
            Some(b';') => parens == 0 && braces == 0,
            Some(_) => false,
        };
        if end_of_declaration {
            declaration(&body[start..at.min(body.len())], out)?;
            start = at + 1;
        }
        at += 1;
    }
    Ok(())
}

/// One `name: value`, comments cut out (a comment between two declarations belongs to
/// the text before the next name).
fn declaration(text: &str, out: &mut Vec<Declaration>) -> Result<(), CssError> {
    let text = strip_comments(text);
    let Some((name, value)) = text.split_once(':') else {
        return Ok(());
    };
    let name = name.trim();
    let valid_name = name.len() > 2
        && name.len() <= MAX_NAME_LEN
        && name.starts_with("--")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid_name {
        return Ok(());
    }
    let value = value.trim();
    let value = value
        .strip_suffix("!important")
        .map_or(value, |rest| rest.trim_end());
    if value.is_empty() || value.len() > MAX_VALUE_LEN || has_brace_outside_strings(value) {
        return Ok(());
    }
    if out.len() >= MAX_TOKENS {
        return Err(CssError::TooManyTokens);
    }
    out.push((String::from(name), String::from(value)));
    Ok(())
}

/// Whether `value` has a `{` or `}` outside quotes (a nested block, not a value).
fn has_brace_outside_strings(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'{' | b'}' => return true,
            b'"' | b'\'' => at = skip_string(bytes, at),
            _ => at += 1,
        }
    }
    false
}

/// The text with `/* */` comments removed (kept whole inside strings).
fn strip_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let (mut at, mut copied) = (0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\'' => at = skip_string(bytes, at),
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                out.push_str(&text[copied..at]);
                at = skip_space_and_comments(bytes, at);
                out.push(' ');
                copied = at;
            }
            _ => at += 1,
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    out
}
