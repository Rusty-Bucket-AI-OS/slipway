// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **What a release is for** (audit AUD-2026-11-15-175): the edition and the processor architecture a signed manifest or
//! index names in its two lines after the header, and the check that refuses another's **first**.
//!
//! ```text
//! edition rusty-bucket
//! arch x86_64
//! ```
//!
//! One release key signs every edition's releases (decision 513), so a valid signature does not say a release is for this
//! machine. Without these lines, another edition's genuine release would open here, and its sequence number (higher than
//! ours, say) would then refuse this edition's own releases as replays. So [`crate::package::Package::open`] and
//! [`crate::index::SignedIndex::open`] compare the lines with the [`Target`] the pinned keys carry right after the
//! header, before the sequence or anything else is read; the check cannot be skipped because there is no other way to
//! open signed bytes.

use alloc::string::String;

use crate::error::UpdateError;

/// The editions (decision 513), each with a stable lowercase word (the update host's folder name too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    /// Rusty Bucket, this repository's system.
    RustyBucket,
    /// Crisp Desktop.
    CrispDesktop,
    /// Crisp Cloud.
    CrispCloud,
}

impl Edition {
    /// Every edition.
    pub const ALL: [Self; 3] = [Self::RustyBucket, Self::CrispDesktop, Self::CrispCloud];

    /// The word the signed line names it by.
    pub fn word(self) -> &'static str {
        match self {
            Self::RustyBucket => "rusty-bucket",
            Self::CrispDesktop => "crisp-desktop",
            Self::CrispCloud => "crisp-cloud",
        }
    }

    /// The edition a word names, if it is one this build knows.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.word() == word)
    }
}

/// The processor architectures releases are built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    /// 64-bit x86 (the x86-64-v2 baseline, ADR-0034).
    X86_64,
}

impl Arch {
    /// Every architecture.
    pub const ALL: [Self; 1] = [Self::X86_64];

    /// The word the signed line names it by.
    pub fn word(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
        }
    }

    /// The architecture a word names, if it is one this build knows.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.word() == word)
    }
}

/// An edition on an architecture: what a release is built for, and what a build accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The edition.
    pub edition: Edition,
    /// The architecture.
    pub arch: Arch,
}

/// A word on a target line: lowercase letters, digits, `-` and `_`, at most 32 characters.
fn word_ok(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 32
        && word
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_'))
}

impl Target {
    /// `edition` on `arch`.
    pub const fn new(edition: Edition, arch: Arch) -> Self {
        Self { edition, arch }
    }

    /// The two lines, each with its newline.
    pub(crate) fn lines(&self) -> String {
        alloc::format!(
            "edition {}\narch {}\n",
            self.edition.word(),
            self.arch.word()
        )
    }

    /// Reads the `edition` line (line `n`) and the `arch` line (line `n + 1`). When `expected` is given, a well-formed
    /// line naming anything else is [`UpdateError::WrongEdition`] or [`UpdateError::WrongArch`], the edition first, even a
    /// word this build does not know (another edition's release is refused as that, never as damage).
    pub(crate) fn read(
        edition: Option<&str>,
        arch: Option<&str>,
        n: usize,
        expected: Option<&Target>,
    ) -> Result<Self, UpdateError> {
        let edition = edition
            .and_then(|l| l.strip_prefix("edition "))
            .filter(|w| word_ok(w))
            .ok_or(UpdateError::BadLine(n, "edition name"))?;
        if let Some(t) = expected
            && edition != t.edition.word()
        {
            return Err(UpdateError::WrongEdition(edition.into()));
        }
        let arch = arch
            .and_then(|l| l.strip_prefix("arch "))
            .filter(|w| word_ok(w))
            .ok_or(UpdateError::BadLine(n + 1, "arch name"))?;
        if let Some(t) = expected
            && arch != t.arch.word()
        {
            return Err(UpdateError::WrongArch(arch.into()));
        }
        Ok(Self {
            edition: Edition::from_word(edition)
                .ok_or(UpdateError::BadLine(n, "an edition this build knows"))?,
            arch: Arch::from_word(arch)
                .ok_or(UpdateError::BadLine(n + 1, "an arch this build knows"))?,
        })
    }
}
