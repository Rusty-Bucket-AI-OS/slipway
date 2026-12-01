// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A drive's identity and the disks the person chose to mount by themselves** (decision 414).
//!
//! There is no "who may be written" any more (ADR-0096): every partition the OS finds is writable where a writer exists, with no
//! question and no remembered yes. What stays here is how a drive is known and the one remembered choice left, "Mount this disk
//! automatically", which only matters when the setting `storage.auto_mount` is off.
//!
//! **The id.** A drive is known by what it is, never by where it sits: the partition's unique GUID (for an MBR or a bare volume
//! the made-up GUID of [`crate::mbr`], which is the disk signature and the first block, or the volume serial number) plus the
//! device's vendor and product. So a stick that moves to another port, another `sdX` name or another slot keeps its choice, and
//! a different stick does not inherit it.
//!
//! **The saved form** is a small text file ([`Approvals::encode`]), strict to read ([`Approvals::decode`]): the kernel adds a MAC
//! made with a key only the vault holds, so a file changed by anyone else is not trusted.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::gpt::{Guid, guid_string};

/// The most remembered drives (the list is the person's, a handful in practice).
pub const MAX_REMEMBERED: usize = 32;
/// The most drives allowed for this session only.
pub const MAX_SESSION: usize = 16;
/// The longest label kept.
pub const LABEL_MAX: usize = 48;
/// The first line of a saved list.
const HEADER: &str = "rb-drives 1";

/// A drive's identity: stable across plugs and reorders.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DriveId(String);

/// Characters a device tag (vendor and product) may keep.
fn tag_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.')
}

impl DriveId {
    /// The id of the partition whose unique GUID is `guid` on the device tagged `device` (`0781:5567` for a stick).
    pub fn new(guid: &Guid, device: &str) -> Self {
        let tag: String = device
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .filter(|c| tag_char(*c))
            .take(40)
            .collect();
        Self(format!("{}@{tag}", guid_string(guid)))
    }

    /// An id from its text (as [`fmt::Display`] writes it), if it has the form.
    pub fn parse(text: &str) -> Option<Self> {
        let (guid, tag) = text.split_once('@')?;
        let guid_ok = guid.len() == 36
            && guid.chars().enumerate().all(|(i, c)| {
                matches!(i, 8 | 13 | 18 | 23)
                    .then_some(c == '-')
                    .unwrap_or(c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            });
        let tag_ok = !tag.is_empty()
            && tag.len() <= 40
            && tag.chars().all(tag_char)
            && !tag.chars().any(|c| c.is_ascii_uppercase());
        (guid_ok && tag_ok).then(|| Self(text.to_string()))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A short name made from the whole id (`d3f9a1c2`): what a volume with no label is called under `/volumes`. The same id always gives the same
    /// name, and two different ids almost never share one.
    pub fn short_name(&self) -> String {
        let mut h: u32 = 0x811c_9dc5;
        for b in self.0.bytes() {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
        format!("d{h:08x}")
    }

    /// The first eight characters, enough to name it in a sentence.
    pub fn short(&self) -> &str {
        &self.0[..8]
    }
}

impl fmt::Display for DriveId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A label made safe to keep and show: no control characters, one line, cut at [`LABEL_MAX`].
pub fn clean_label(label: &str) -> String {
    let one: String = label
        .chars()
        .map(|c| if c.is_control() || c == '\t' { ' ' } else { c })
        .collect();
    one.trim().chars().take(LABEL_MAX).collect()
}

/// One drive the person chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    /// Which drive.
    pub id: DriveId,
    /// What the person saw when they chose it (`Kingston 14 GiB exFAT`).
    pub label: String,
    /// When (Unix seconds; 0 when the clock was unknown).
    pub at: u64,
}

/// Where a choice is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Saved: it survives a restart.
    Remembered,
    /// This session only (nothing could be saved).
    Session,
}

/// Why a choice was not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// The list is full: forget one first.
    Full,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => f.write_str(
                "too many drives are chosen already; take one off first (\"disks noautomount NAME\")",
            ),
        }
    }
}

/// The drives the person chose (to mount by themselves).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Approvals {
    remembered: Vec<Approval>,
    session: Vec<Approval>,
}

impl Approvals {
    /// None chosen.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `approval`, saved or for this session. A second choice of the same drive replaces the first (and moves it to the scope
    /// given).
    ///
    /// # Errors
    /// [`PolicyError::Full`].
    pub fn grant(&mut self, mut approval: Approval, scope: Scope) -> Result<(), PolicyError> {
        approval.label = clean_label(&approval.label);
        self.forget(&approval.id);
        let (list, cap) = match scope {
            Scope::Remembered => (&mut self.remembered, MAX_REMEMBERED),
            Scope::Session => (&mut self.session, MAX_SESSION),
        };
        if list.len() >= cap {
            return Err(PolicyError::Full);
        }
        list.push(approval);
        Ok(())
    }

    /// Takes the approval of `id` away, wherever it is. False if there was none.
    pub fn forget(&mut self, id: &DriveId) -> bool {
        let before = self.remembered.len() + self.session.len();
        self.remembered.retain(|a| a.id != *id);
        self.session.retain(|a| a.id != *id);
        self.remembered.len() + self.session.len() != before
    }

    /// The approval of `id`, and where it is kept.
    pub fn find(&self, id: &DriveId) -> Option<(&Approval, Scope)> {
        self.remembered
            .iter()
            .find(|a| a.id == *id)
            .map(|a| (a, Scope::Remembered))
            .or_else(|| {
                self.session
                    .iter()
                    .find(|a| a.id == *id)
                    .map(|a| (a, Scope::Session))
            })
    }

    /// Every approval, remembered first, in the order they were given.
    pub fn list(&self) -> Vec<(&Approval, Scope)> {
        self.remembered
            .iter()
            .map(|a| (a, Scope::Remembered))
            .chain(self.session.iter().map(|a| (a, Scope::Session)))
            .collect()
    }

    /// How many approvals there are.
    pub fn len(&self) -> usize {
        self.remembered.len() + self.session.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The remembered approvals as the bytes to save: a header line, then one line per drive (`id`, seconds, label, tab-separated).
    pub fn encode(&self) -> Vec<u8> {
        let mut text = String::from(HEADER);
        text.push('\n');
        for a in &self.remembered {
            text.push_str(&format!("{}\t{}\t{}\n", a.id, a.at, a.label));
        }
        text.into_bytes()
    }

    /// The remembered approvals of saved bytes.
    ///
    /// # Errors
    /// Why the bytes are not a list: another header, a bad line, a repeated drive, more than [`MAX_REMEMBERED`].
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let text = core::str::from_utf8(bytes).map_err(|_| String::from("not text"))?;
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(String::from("not a list of drives (or another version)"));
        }
        let mut out = Self::new();
        for (n, line) in lines.enumerate() {
            let mut parts = line.splitn(3, '\t');
            let (id, at, label) = (parts.next(), parts.next(), parts.next());
            let (Some(id), Some(at), Some(label)) = (id, at, label) else {
                return Err(format!("line {} is cut short", n + 2));
            };
            let id =
                DriveId::parse(id).ok_or_else(|| format!("line {} has a bad drive id", n + 2))?;
            let at: u64 = at
                .parse()
                .map_err(|_| format!("line {} has a bad time", n + 2))?;
            if out.find(&id).is_some() {
                return Err(format!("line {} repeats a drive", n + 2));
            }
            if label != clean_label(label) {
                return Err(format!("line {} has a bad label", n + 2));
            }
            out.grant(
                Approval {
                    id,
                    label: label.to_string(),
                    at,
                },
                Scope::Remembered,
            )
            .map_err(|_| String::from("more drives than the list holds"))?;
        }
        Ok(out)
    }
}
