// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the installer offers: the machine, the one-click setups, and the slider.

use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Content, Disk};

/// The machine's disks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// Every disk found.
    pub disks: Vec<Disk>,
}

impl Machine {
    /// The disk with this id.
    pub fn disk(&self, id: &str) -> Option<&Disk> {
        self.disks.iter().find(|d| d.id == id)
    }
}

/// The one-click setups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupKind {
    /// Keep Windows; Rusty Bucket goes in free space (or space made by shrinking).
    BesideWindows,
    /// Keep Linux; the same.
    BesideLinux,
    /// Keep both.
    BesideBoth,
    /// Keep whatever else is on the disk.
    BesideOther,
    /// Erase Windows and use its space.
    ReplaceWindows,
    /// Erase the whole disk.
    WholeDisk,
    /// The person's own choices (Advanced mode).
    Advanced,
    /// Put Rusty Bucket again over an earlier install and keep what is in its data partition.
    ReinstallKeep,
    /// Put Rusty Bucket again over an earlier install, data partition included (everything in it is lost).
    ReinstallWipe,
}

/// Whether an offer can go ahead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// It can.
    Ready,
    /// Not on this disk, and why, as a sentence for a person.
    Unavailable(String),
    /// Refused because it would touch a protected partition (the sentence says which).
    Refused(String),
}

/// The system the slider takes space from, when it has to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Donor {
    /// Its unique GUID.
    pub guid: Guid,
    /// Its name in the table.
    pub name: String,
    /// What it holds.
    pub content: Content,
    /// Its size now.
    pub current_bytes: u64,
    /// Bytes in use.
    pub used_bytes: u64,
    /// The least it may shrink to: used space plus headroom (and the backend's own floor).
    pub keep_bytes: u64,
    /// Free space directly after it, which joins what it gives up.
    pub adjacent_free_bytes: u64,
}

/// How a disk can be split between the existing system and Rusty Bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slider {
    /// The least Rusty Bucket may have (EFI partition and data).
    pub min_rb_bytes: u64,
    /// The most.
    pub max_rb_bytes: u64,
    /// Where the handle starts.
    pub default_rb_bytes: u64,
    /// The handle moves in steps of this size.
    pub step_bytes: u64,
    /// The largest free stretch now: up to this, nothing is shrunk.
    pub free_bytes: u64,
    /// Whom the rest comes from, when the slider goes past the free stretch.
    pub donor: Option<Donor>,
}

impl Slider {
    /// The size for a handle position in percent (0 to 100) of the range, on a step.
    pub fn bytes_for_percent(&self, percent: u64) -> u64 {
        let span = self.max_rb_bytes - self.min_rb_bytes;
        let raw = self.min_rb_bytes + span / 100 * percent.min(100);
        let step = self.step_bytes.max(1);
        (raw / step * step).clamp(self.min_rb_bytes, self.max_rb_bytes)
    }

    /// How big the other system stays at this size: what it has now, less what it gives up.
    /// `None` when the free space is enough and nothing is shrunk, or there is no donor.
    pub fn donor_keeps(&self, rb_bytes: u64) -> Option<u64> {
        let d = self.donor.as_ref()?;
        (rb_bytes > self.free_bytes).then(|| {
            d.current_bytes
                .saturating_sub(rb_bytes.saturating_sub(d.adjacent_free_bytes))
        })
    }
}

/// One thing the installer offers for a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Which setup.
    pub kind: SetupKind,
    /// The disk's id.
    pub disk: String,
    /// The button's title.
    pub title: String,
    /// A sentence or two under it.
    pub summary: String,
    /// Whether it can go ahead.
    pub availability: Availability,
    /// The slider, for the setups that have one.
    pub slider: Option<Slider>,
    /// Names of the existing partitions it erases (empty when it erases nothing).
    pub erases: Vec<String>,
}

impl SetupKind {
    /// A short name for headings and the golden plan files.
    pub const fn title(self) -> &'static str {
        match self {
            Self::BesideWindows => "Install beside Windows",
            Self::BesideLinux => "Install beside Linux",
            Self::BesideBoth => "Install beside Windows and Linux",
            Self::BesideOther => "Install beside what is on the disk",
            Self::ReplaceWindows => "Replace Windows",
            Self::WholeDisk => "Use the whole disk",
            Self::Advanced => "Your own choices",
            Self::ReinstallKeep => "Re-install, keep my data",
            Self::ReinstallWipe => "Wipe and install",
        }
    }
}
