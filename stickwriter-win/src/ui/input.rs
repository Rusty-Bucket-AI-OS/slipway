// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **What goes into the state machine and what comes out**: keys, clicks and the backend's events in; effects for the
//! shell out.

use std::path::PathBuf;

use stickwriter::Progress;

use crate::devices::DiskInfo;
use crate::identity::DiskIdentity;
use crate::ui::controls::Control;

/// The keys the window uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Next control.
    Tab,
    /// Previous control.
    ShiftTab,
    /// Up in the list.
    Up,
    /// Down in the list.
    Down,
    /// Activates the focused control.
    Enter,
    /// Activates the focused control.
    Space,
    /// Cancel or back.
    Esc,
}

/// Where the image comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The latest stable release, downloaded.
    Latest,
    /// A `.img` file on this computer (with `stick.rbpkg` beside it).
    File(PathBuf),
}

/// What the backend reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The disks Windows has now (all of them; the state filters).
    DisksListed(Vec<DiskInfo>),
    /// Listing the disks failed, in plain words.
    DisksFailed(String),
    /// The file dialog closed: the file, or `None` when the person cancelled it.
    FileChosen(Option<PathBuf>),
    /// How far the check or the write is.
    Progress(Progress),
    /// The image checked out: its size and what it is ("Rusty Bucket 0.9.0").
    CheckDone {
        /// Its size in bytes.
        size: u64,
        /// What it is, for the person.
        label: String,
    },
    /// The check failed (or was stopped).
    CheckFailed {
        /// Why, in plain words.
        reason: String,
        /// Whether it stopped because the person cancelled.
        cancelled: bool,
    },
    /// The stick is written and verified.
    WriteDone,
    /// The write failed (or was stopped).
    WriteFailed {
        /// Why, in plain words.
        reason: String,
        /// Whether it stopped because the person cancelled.
        cancelled: bool,
    },
}

/// One input to the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A key.
    Key(Key),
    /// A click on a named control.
    Click(Control),
    /// The backend's report.
    Backend(Event),
    /// The person closed the window.
    CloseRequested,
}

/// What the shell must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// List the disks (the answer is [`Event::DisksListed`]).
    ListDisks,
    /// Show the file dialog for a `.img` (the answer is [`Event::FileChosen`]).
    ChooseFile,
    /// Get and check the image (progress, then [`Event::CheckDone`] or [`Event::CheckFailed`]).
    StartCheck {
        /// Where from.
        source: Source,
    },
    /// Write the checked image to this disk, checking first that it is still this disk.
    StartWrite {
        /// The disk the person picked.
        disk: DiskIdentity,
    },
    /// Ask the running check or write to stop.
    Cancel,
    /// Open this address in the browser.
    OpenLink(&'static str),
    /// Close the window.
    Close,
}
