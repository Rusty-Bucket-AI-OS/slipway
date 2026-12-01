// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Protected partitions, refused **by construction**.
//!
//! Every step that erases, resizes or reuses a partition holds a [`Cleared`], and the only way to
//! get one is [`Protection::clear`], which fails for a protected partition. `Cleared` has a private
//! field, so no other module can make one. A plan is also checked again before it runs
//! ([`crate::Plan::check`]), and the code that writes to a disk refuses any write that lands in a
//! partition the plan does not name (see [`crate::apply`]).
//!
//! Protection has two tiers:
//!
//! - **The list** (hard): partition GUIDs that are never changed, whatever anyone picks: the ones the
//!   backend names and any the person puts in `install/protect.toml` on the stick ([`crate::protectfile`]).
//! - **By default** (soft): every partition holding a Linux file system the planner recognizes is
//!   protected too, **unless the person picks it** in "Choose partitions myself". The one-click setups
//!   never erase or shrink such a partition; only the advanced setup, by a tick, may.
//!
//! Anything the person did not pick is also never touched: a plan names its partitions, and nothing
//! else is in it.

use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Content, Part};
use crate::error::PlanError;

/// The most GUIDs a list holds (a machine has a handful of protected partitions).
pub const MAX_PROTECTED: usize = 64;

/// The partitions that are never changed, whatever anyone asks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Protection {
    guids: Vec<Guid>,
    /// Protected unless picked (see the module docs). Never overlaps `guids`.
    by_default: Vec<Guid>,
    /// Everything is on the list (a protect list that could not be read: fail closed).
    locked: bool,
}

impl Protection {
    /// Nothing is protected (a constant, for a place that needs one to point at).
    pub const fn empty() -> Self {
        Self {
            guids: Vec::new(),
            by_default: Vec::new(),
            locked: false,
        }
    }

    /// A list of protected partitions, by unique GUID. At most [`MAX_PROTECTED`] are kept; extras
    /// are an error, never silently dropped.
    ///
    /// # Errors
    /// More GUIDs than the list holds.
    pub fn new(guids: &[Guid]) -> Result<Self, PlanError> {
        if guids.len() > MAX_PROTECTED {
            return Err(PlanError::Unavailable(String::from(
                "too many protected partitions were listed",
            )));
        }
        let mut list: Vec<Guid> = Vec::new();
        for g in guids {
            if !list.contains(g) {
                list.push(*g);
            }
        }
        Ok(Self {
            guids: list,
            by_default: Vec::new(),
            locked: false,
        })
    }

    /// Everything is protected and no pick changes that: for a protect list that could not be read.
    pub fn locked() -> Self {
        Self {
            locked: true,
            ..Self::default()
        }
    }

    /// Also protects, unless picked, every partition of `disks` that holds a Linux file system the
    /// planner recognizes (ext4, btrfs or another Linux data volume) and is not on the list already.
    /// Windows, swap and Rusty Bucket's own partitions are not in this tier: the setups that erase
    /// them say so in their card.
    #[must_use]
    pub fn by_default(mut self, disks: &[crate::disk::Disk]) -> Self {
        for part in disks.iter().flat_map(|d| d.partitions()) {
            let linux_fs = matches!(
                part.content,
                Content::LinuxExt4 | Content::LinuxBtrfs | Content::LinuxOther
            );
            if linux_fs && !self.guids.contains(&part.guid) && !self.by_default.contains(&part.guid)
            {
                self.by_default.push(part.guid);
            }
        }
        self
    }

    /// Whether `part` is protected, on the list or by default: the one-click setups leave it alone.
    pub fn is_protected(&self, part: &Part) -> bool {
        self.is_hard(part) || self.by_default.contains(&part.guid)
    }

    /// Whether `part` is on the list: never changed, and no pick can change that.
    pub fn is_hard(&self, part: &Part) -> bool {
        self.locked || self.guids.contains(&part.guid)
    }

    /// Whether `guid` is on the list. A plan is checked against this before it runs, and the writer
    /// refuses writes outside the plan, so a pick in the advanced setup can erase only what is not here.
    pub fn contains(&self, guid: &Guid) -> bool {
        self.locked || self.guids.contains(guid)
    }

    /// The GUIDs on the list.
    pub fn listed(&self) -> &[Guid] {
        &self.guids
    }

    /// The GUIDs protected unless picked (for [`crate::wire`]).
    pub fn by_default_listed(&self) -> &[Guid] {
        &self.by_default
    }

    /// Whether everything is protected (a protect list that could not be read).
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// A list rebuilt from its parts (what [`crate::wire`] carries): at most [`MAX_PROTECTED`] on the list, none repeated.
    ///
    /// # Errors
    /// More GUIDs than the list holds.
    pub fn from_parts(
        listed: &[Guid],
        by_default: &[Guid],
        locked: bool,
    ) -> Result<Self, PlanError> {
        let mut p = Self::new(listed)?;
        p.locked = locked;
        for g in by_default {
            if !p.guids.contains(g) && !p.by_default.contains(g) {
                p.by_default.push(*g);
            }
        }
        Ok(p)
    }

    /// The first protected partition among `parts`, if any.
    pub fn first_protected<'a>(&self, parts: &'a [Part]) -> Option<&'a Part> {
        parts.iter().find(|p| self.is_protected(p))
    }

    /// Permission to change `part`: erase it, resize it, or reuse it.
    ///
    /// # Errors
    /// [`PlanError::Protected`] if it is on the list.
    pub fn clear(&self, part: &Part) -> Result<Cleared, PlanError> {
        if self.is_hard(part) {
            return Err(self.refusal(part));
        }
        if self.is_protected(part) {
            return Err(PlanError::NotPicked {
                index: part.index,
                name: part.name.clone(),
                holds: part.content.label(),
            });
        }
        Ok(self.cleared(part))
    }

    /// Permission to change `part` that the person **picked** (a tick in "Choose partitions myself"):
    /// refused only if it is on the list.
    ///
    /// # Errors
    /// [`PlanError::Protected`] if it is on the list.
    pub fn clear_picked(&self, part: &Part) -> Result<Cleared, PlanError> {
        if self.is_hard(part) {
            return Err(self.refusal(part));
        }
        Ok(self.cleared(part))
    }

    fn refusal(&self, part: &Part) -> PlanError {
        PlanError::Protected {
            guid: part.guid,
            index: part.index,
            name: part.name.clone(),
        }
    }

    fn cleared(&self, part: &Part) -> Cleared {
        Cleared {
            index: part.index,
            guid: part.guid,
            first: part.first,
            last: part.last,
            name: part.name.clone(),
            content: part.content,
            seal: Seal,
        }
    }
}

/// Only [`Protection::clear`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seal;

/// A partition a step may change, as it was when it was cleared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleared {
    /// Slot in the table.
    pub index: u32,
    /// Unique GUID.
    pub guid: Guid,
    /// First sector.
    pub first: u64,
    /// Last sector.
    pub last: u64,
    /// Name in the table.
    pub name: String,
    /// What it held.
    pub content: Content,
    seal: Seal,
}

impl Cleared {
    /// How many sectors.
    pub fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }
}
