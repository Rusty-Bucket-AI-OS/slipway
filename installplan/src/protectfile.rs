// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `install/protect.toml` on the install stick: partitions the person says are never to be changed, by
//! GUID (an optional extra: every recognized OS's partitions are protected without it). A small, **versioned** file with a **strict reader**: the first line that is not a comment is
//! `version = 1`, then any number of `[[protect]]` tables, each with a `guid` and an optional `note`.
//! Anything else (an unknown key, a bad GUID, a repeated one, a version this code does not read, too many
//! entries, too large) is an error that names the line; nothing is guessed. [`render`] writes the
//! canonical form (lower-case GUIDs, no comments), which [`parse`] reads back to the same list.
//!
//! ```toml
//! version = 1
//!
//! [[protect]]
//! guid = "c3c3c3c3-c3c3-c3c3-c3c3-c3c3c3c3c3c3"
//! note = "Shared data (both systems use it)"
//! ```

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use rb_block::Guid;

use crate::ids::{guid_text, try_guid};
use crate::protect::MAX_PROTECTED;

/// The version of the format this code reads and writes.
pub const VERSION: u32 = 1;
/// The largest file read (a list of a handful of partitions is well under a kilobyte).
pub const MAX_BYTES: usize = 16 * 1024;
/// The longest note.
pub const MAX_NOTE: usize = 80;

/// One protected partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The partition's unique GUID.
    pub guid: Guid,
    /// What it is, for the person (may be empty).
    pub note: String,
}

/// Why a file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtectFileError {
    /// More than [`MAX_BYTES`].
    TooLarge,
    /// Not UTF-8.
    NotText,
    /// No `version = N` line before anything else.
    NoVersion,
    /// A version this code does not read.
    UnsupportedVersion(u32),
    /// A line that is not one of the forms above (the line number counts from 1).
    BadLine(usize),
    /// A key that is not `guid` or `note`, or a table that is not `[[protect]]`.
    Unknown(usize),
    /// A GUID that is not 36 characters of the 8-4-4-4-12 form.
    BadGuid(usize),
    /// A note that is too long, or has a quote, a backslash or a control character in it.
    BadNote(usize),
    /// The same GUID twice.
    Duplicate(usize),
    /// A `[[protect]]` with no `guid`.
    MissingGuid(usize),
    /// More than [`MAX_PROTECTED`] entries.
    TooMany,
}

impl fmt::Display for ProtectFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "protect.toml is larger than {MAX_BYTES} bytes"),
            Self::NotText => f.write_str("protect.toml is not text"),
            Self::NoVersion => f.write_str("protect.toml must start with `version = 1`"),
            Self::UnsupportedVersion(v) => {
                write!(
                    f,
                    "protect.toml is version {v}; this installer reads version {VERSION}"
                )
            }
            Self::BadLine(n) => write!(f, "protect.toml line {n} is not understood"),
            Self::Unknown(n) => write!(
                f,
                "protect.toml line {n} has a key or table that is not known"
            ),
            Self::BadGuid(n) => write!(f, "protect.toml line {n} has a bad GUID"),
            Self::BadNote(n) => write!(f, "protect.toml line {n} has a bad note"),
            Self::Duplicate(n) => write!(f, "protect.toml line {n} repeats a GUID"),
            Self::MissingGuid(n) => write!(f, "the [[protect]] on line {n} has no guid"),
            Self::TooMany => write!(f, "protect.toml lists more than {MAX_PROTECTED} partitions"),
        }
    }
}

/// `"text"` → `text`, if it is a plain quoted string with no escapes.
fn quoted(v: &str) -> Option<&str> {
    let inner = v.strip_prefix('"')?.strip_suffix('"')?;
    (!inner.contains('"') && !inner.contains('\\') && !inner.chars().any(char::is_control))
        .then_some(inner)
}

/// What the table being read has so far.
#[derive(Default)]
struct Pending {
    line: usize,
    guid: Option<Guid>,
    note: Option<String>,
}

fn finish(p: Pending, out: &mut Vec<Entry>) -> Result<(), ProtectFileError> {
    let guid = p.guid.ok_or(ProtectFileError::MissingGuid(p.line))?;
    if out.iter().any(|e| e.guid == guid) {
        return Err(ProtectFileError::Duplicate(p.line));
    }
    if out.len() >= MAX_PROTECTED {
        return Err(ProtectFileError::TooMany);
    }
    out.push(Entry {
        guid,
        note: p.note.unwrap_or_default(),
    });
    Ok(())
}

/// Reads a `protect.toml`.
///
/// # Errors
/// See [`ProtectFileError`]; the first problem found is returned.
pub fn parse(bytes: &[u8]) -> Result<Vec<Entry>, ProtectFileError> {
    if bytes.len() > MAX_BYTES {
        return Err(ProtectFileError::TooLarge);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| ProtectFileError::NotText)?;
    let mut version_seen = false;
    let mut out: Vec<Entry> = Vec::new();
    let mut pending: Option<Pending> = None;
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !version_seen {
            let v = line
                .strip_prefix("version")
                .and_then(|r| r.trim_start().strip_prefix('='))
                .ok_or(ProtectFileError::NoVersion)?;
            let v: u32 = v.trim().parse().map_err(|_| ProtectFileError::BadLine(n))?;
            if v != VERSION {
                return Err(ProtectFileError::UnsupportedVersion(v));
            }
            version_seen = true;
            continue;
        }
        if line.starts_with('[') {
            if line != "[[protect]]" {
                return Err(ProtectFileError::Unknown(n));
            }
            if let Some(p) = pending.take() {
                finish(p, &mut out)?;
            }
            pending = Some(Pending {
                line: n,
                ..Pending::default()
            });
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(ProtectFileError::BadLine(n))?;
        let (key, value) = (key.trim(), value.trim());
        let table = pending.as_mut().ok_or(ProtectFileError::BadLine(n))?;
        match key {
            "guid" => {
                let g = quoted(value)
                    .and_then(try_guid)
                    .ok_or(ProtectFileError::BadGuid(n))?;
                if table.guid.replace(g).is_some() {
                    return Err(ProtectFileError::BadLine(n));
                }
            }
            "note" => {
                let note = quoted(value)
                    .filter(|t| t.chars().count() <= MAX_NOTE)
                    .ok_or(ProtectFileError::BadNote(n))?;
                if table.note.replace(note.to_string()).is_some() {
                    return Err(ProtectFileError::BadLine(n));
                }
            }
            _ => return Err(ProtectFileError::Unknown(n)),
        }
    }
    if !version_seen {
        return Err(ProtectFileError::NoVersion);
    }
    if let Some(p) = pending {
        finish(p, &mut out)?;
    }
    Ok(out)
}

/// The canonical text of a list: what [`parse`] reads back to the same entries.
///
/// # Errors
/// [`ProtectFileError::BadNote`] (line 0) if a note could not be read back.
pub fn render(entries: &[Entry]) -> Result<String, ProtectFileError> {
    let mut out = alloc::format!("version = {VERSION}\n");
    for e in entries {
        if e.note.chars().count() > MAX_NOTE || quoted(&alloc::format!("\"{}\"", e.note)).is_none()
        {
            return Err(ProtectFileError::BadNote(0));
        }
        out.push_str(&alloc::format!(
            "\n[[protect]]\nguid = \"{}\"\n",
            guid_text(&e.guid)
        ));
        if !e.note.is_empty() {
            out.push_str(&alloc::format!("note = \"{}\"\n", e.note));
        }
    }
    Ok(out)
}

/// The GUIDs of a list, for [`crate::Protection::new`].
pub fn guids(entries: &[Entry]) -> Vec<Guid> {
    entries.iter().map(|e| e.guid).collect()
}
