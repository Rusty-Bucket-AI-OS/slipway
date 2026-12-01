// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update manifest: what an update contains, as a **versioned** text format
//! ([ADR-0048](../../docs/adr/0048-every-saved-format-versioned.md)) read through one strict gateway.
//!
//! ```text
//! rb-update-manifest 3
//! edition rusty-bucket
//! arch x86_64
//! os-version 0.4.2
//! sequence 17
//! from-at-least 0.4.0
//! component kernel 1234567 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08
//! component wasm-apps 99 60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752
//! ```
//!
//! The lines come in exactly this order and nothing else is allowed (an unknown key is an error, and
//! so is any version but the current one: nothing older is read, ADR-0058; an older one names no
//! edition, [`UpdateError::NoEdition`]). `edition` and `arch` say whom the release is for, and a
//! package for another is refused before anything else is read ([`crate::target`]). `sequence` is a counter that only goes up from release to release: it
//! is what refuses an old package sent again ([`crate::trust`]). Each component has a name, an exact
//! size and the SHA-256 of its bytes (lowercase hex). The reader is bounded: the size of the text,
//! the number of components, each size and the total.
//!
//! One line is optional (AUD-2026-11-15-176): `from-at-least 0.4.0`, right after `sequence`, the oldest installed version
//! this release migrates from (a machine that runs an older one must install the releases between first,
//! [`crate::trust`]). A release that needs no floor leaves it out ([`floor`]).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::delta_entry::DeltaEntry;
use crate::error::UpdateError;
use crate::target::Target;
use crate::version::OsVersion;

mod floor;

/// The version this build reads and writes (the only one). Version 2 added the optional `delta` lines, version 3 the
/// `edition` and `arch` lines (an older manifest is [`UpdateError::NoEdition`]).
pub const VERSION: u32 = 3;
const MAGIC: &str = "rb-update-manifest ";
/// The largest manifest text read.
pub const MAX_MANIFEST: usize = 64 << 10;
/// The most components in one update.
pub const MAX_COMPONENTS: usize = 64;
/// The longest component name.
pub const MAX_NAME: usize = 32;
/// The largest single component, in bytes.
pub const MAX_COMPONENT_SIZE: u64 = 1 << 32;
/// The largest update, in bytes, over all components.
pub const MAX_TOTAL_SIZE: u64 = 1 << 34;

/// One file of the update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    /// Its name: `a-z`, `0-9`, `.`, `_` and `-`, starting with a letter or digit.
    pub name: String,
    /// Its exact size in bytes (at least 1).
    pub size: u64,
    /// The SHA-256 of its bytes.
    pub sha256: [u8; 32],
}

/// A checked manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The edition and architecture the release is for (version 3).
    pub target: Target,
    /// The OS version the update installs.
    pub os_version: OsVersion,
    /// The release counter (only goes up).
    pub sequence: u64,
    /// The oldest installed version this release migrates from (the optional `from-at-least` line); `None`: any.
    pub from: Option<OsVersion>,
    /// The files, in the order they are streamed.
    pub components: Vec<Component>,
    /// How to build components from the installed version's, block by block (version 2; usually
    /// empty).
    pub deltas: Vec<DeltaEntry>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| [D[usize::from(b >> 4)], D[usize::from(b & 15)]])
        .map(char::from)
        .collect()
}

pub(crate) fn unhex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, pair) in text.as_bytes().chunks(2).enumerate() {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '.' | '_' | '-'))
}

pub(crate) fn number(text: &str) -> Option<u64> {
    let ok = !text.is_empty()
        && text.len() <= 19
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    if ok { text.parse().ok() } else { None }
}

/// Reads the `component` lines (from line `first`) and then the `delta` lines.
fn read_parts(
    lines: core::str::Split<'_, char>,
    first: usize,
) -> Result<(Vec<Component>, Vec<DeltaEntry>), UpdateError> {
    let mut components: Vec<Component> = Vec::new();
    let mut total = 0u64;
    let mut deltas: Vec<DeltaEntry> = Vec::new();
    for (i, line) in lines.enumerate() {
        let n = i + first;
        if line.starts_with("delta ") && !components.is_empty() {
            let entry = DeltaEntry::parse(line, n, &components)?;
            if deltas.iter().any(|d| d.component == entry.component)
                || deltas.len() >= MAX_COMPONENTS
            {
                return Err(UpdateError::BadLine(n, "one delta per component"));
            }
            deltas.push(entry);
            continue;
        }
        if !deltas.is_empty() {
            return Err(UpdateError::BadLine(
                n,
                "delta lines come after the components",
            ));
        }
        let component = read_component(line, n, &components)?;
        total += component.size;
        if total > MAX_TOTAL_SIZE {
            return Err(UpdateError::TooLarge);
        }
        components.push(component);
    }
    if components.is_empty() {
        return Err(UpdateError::BadLine(first, "at least one component"));
    }
    Ok((components, deltas))
}

/// Reads one `component` line (line `n`), new among `components`.
fn read_component(
    line: &str,
    n: usize,
    components: &[Component],
) -> Result<Component, UpdateError> {
    let bad = UpdateError::BadLine(n, "component name size sha256");
    let rest = line.strip_prefix("component ").ok_or_else(|| bad.clone())?;
    let mut parts = rest.split(' ');
    let (Some(name), Some(size), Some(hash), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad);
    };
    let size = number(size)
        .filter(|s| (1..=MAX_COMPONENT_SIZE).contains(s))
        .ok_or_else(|| bad.clone())?;
    let sha256 = unhex32(hash).ok_or_else(|| bad.clone())?;
    if !name_ok(name)
        || components.iter().any(|c| c.name == name)
        || components.len() >= MAX_COMPONENTS
    {
        return Err(bad);
    }
    Ok(Component {
        name: name.to_string(),
        size,
        sha256,
    })
}

/// Reads the header line of a manifest or an index with `magic`: the version, which must be `current`. An older version
/// (from before the edition line) is [`UpdateError::NoEdition`]; a newer one, or 0, is unsupported.
pub(crate) fn read_version(header: &str, magic: &str, current: u32) -> Result<(), UpdateError> {
    let version = header.strip_prefix(magic).ok_or(UpdateError::BadHeader)?;
    let version = number(version)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(UpdateError::BadHeader)?;
    match version {
        v if v == current => Ok(()),
        v if (1..current).contains(&v) => Err(UpdateError::NoEdition),
        v => Err(UpdateError::UnsupportedVersion(v)),
    }
}

/// The text of a manifest or index without its final newline, after the size and text checks.
pub(crate) fn body(bytes: &[u8], max: usize) -> Result<&str, UpdateError> {
    if bytes.len() > max {
        return Err(UpdateError::TooLarge);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| UpdateError::NotText)?;
    text.strip_suffix('\n').ok_or(UpdateError::BadLine(
        1 + text.matches('\n').count(),
        "a final newline",
    ))
}

impl Manifest {
    /// Reads a manifest: the one way in. Checks the size, the version (only the current one is read), the line
    /// order, every field and the limits. It does not check whom the release is for: opening a signed package
    /// ([`crate::package::Package::open`]) does, through [`Self::parse_for`].
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        Self::read(bytes, None)
    }

    /// Reads a manifest for `target`: like [`Self::parse`], and a release for another edition or architecture is
    /// refused ([`UpdateError::WrongEdition`], [`UpdateError::WrongArch`]) as soon as its lines are read, before the
    /// sequence or anything after it.
    pub fn parse_for(bytes: &[u8], target: &Target) -> Result<Self, UpdateError> {
        Self::read(bytes, Some(target))
    }

    fn read(bytes: &[u8], expected: Option<&Target>) -> Result<Self, UpdateError> {
        let mut lines = body(bytes, MAX_MANIFEST)?.split('\n');
        read_version(lines.next().unwrap_or(""), MAGIC, VERSION)?;
        let target = Target::read(lines.next(), lines.next(), 2, expected)?;
        let field = |lines: &mut core::str::Split<'_, char>,
                     n: usize,
                     key: &'static str|
         -> Result<String, UpdateError> {
            let line = lines.next().ok_or(UpdateError::BadLine(n, key))?;
            let rest = line
                .strip_prefix(key)
                .and_then(|r| r.strip_prefix(' '))
                .ok_or(UpdateError::BadLine(n, key))?;
            Ok(rest.to_string())
        };
        let os_version = OsVersion::parse(&field(&mut lines, 4, "os-version")?)
            .ok_or(UpdateError::BadLine(4, "os-version major.minor.patch"))?;
        let sequence = number(&field(&mut lines, 5, "sequence")?)
            .ok_or(UpdateError::BadLine(5, "sequence number"))?;
        let from = floor::read(&mut lines, 6)?;
        let first = if from.is_some() { 7 } else { 6 };
        let (components, deltas) = read_parts(lines, first)?;
        Ok(Self {
            target,
            os_version,
            sequence,
            from,
            components,
            deltas,
        })
    }

    /// The manifest as canonical text (what [`Self::parse`] reads back to an equal manifest).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = alloc::format!(
            "{MAGIC}{VERSION}\n{}os-version {}\nsequence {}\n",
            self.target.lines(),
            self.os_version,
            self.sequence
        );
        s.push_str(&floor::line(self.from));
        for c in &self.components {
            s.push_str(&alloc::format!(
                "component {} {} {}\n",
                c.name,
                c.size,
                hex(&c.sha256)
            ));
        }
        for d in &self.deltas {
            s.push_str(&d.write());
        }
        s.into_bytes()
    }

    /// The delta for component \`name\`, when the manifest has one.
    pub fn delta_for(&self, name: &str) -> Option<&DeltaEntry> {
        self.deltas.iter().find(|d| d.component == name)
    }
}
