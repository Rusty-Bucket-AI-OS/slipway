// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The window's state machine**: which screen shows, which stick and image are chosen, where the focus is. Keys and
//! clicks are handled in `keys.rs`, the backend's events in `backend.rs`; both answer with [`Effect`]s.
//!
//! The rules it keeps: Write is only reachable from the confirm, which is only reached with a pickable stick and a
//! checked image; a list without the chosen stick deselects it; the confirm opens with Cancel focused; a stop during the
//! write asks the core to stop and then says the stick is blank.

use stickwriter::Progress;

use crate::devices::{self, DiskInfo, Listed};
use crate::identity::DiskIdentity;
use crate::ui::controls::Control;
use crate::ui::input::{Effect, Input, Source};

/// An image that passed the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedImage {
    /// Where it came from.
    pub source: Source,
    /// Its size in bytes.
    pub size: u64,
    /// What it is ("Rusty Bucket 0.9.0").
    pub label: String,
}

/// Which screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// The stick and the image.
    Pick,
    /// Downloading and checking the image.
    Checking {
        /// The latest report.
        progress: Option<Progress>,
        /// Whether the person asked it to stop.
        stopping: bool,
    },
    /// The one question before erasing.
    Confirm,
    /// Writing the stick.
    Writing {
        /// The latest report.
        progress: Option<Progress>,
        /// Whether the person asked it to stop.
        stopping: bool,
    },
    /// The stick is ready.
    Done,
    /// Something failed (or the write was stopped).
    Failed {
        /// The heading.
        heading: &'static str,
        /// Why, in plain words.
        reason: String,
    },
}

/// The whole state of the window.
#[derive(Debug, Clone)]
pub struct State {
    pub(crate) screen: Screen,
    pub(crate) disks: Option<Vec<DiskInfo>>,
    pub(crate) list_error: Option<String>,
    pub(crate) chosen: Option<DiskIdentity>,
    pub(crate) source: Source,
    pub(crate) checked: Option<CheckedImage>,
    pub(crate) focus: Control,
    pub(crate) note: Option<String>,
    pub(crate) close_after: bool,
}

impl State {
    /// The window as it opens, and the first effect (list the disks).
    pub fn new() -> (Self, Vec<Effect>) {
        let state = Self {
            screen: Screen::Pick,
            disks: None,
            list_error: None,
            chosen: None,
            source: Source::Latest,
            checked: None,
            focus: Control::ImageLatest,
            note: None,
            close_after: false,
        };
        (state, vec![Effect::ListDisks])
    }

    /// Feeds one input; returns what the shell must do.
    pub fn update(&mut self, input: Input) -> Vec<Effect> {
        let effects = match input {
            Input::Key(key) => self.on_key(key),
            Input::Click(control) => self.on_click(control),
            Input::Backend(event) => self.on_event(event),
            Input::CloseRequested => self.on_close(),
        };
        self.fix_focus();
        effects
    }

    /// The screen.
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The focused control.
    pub fn focus(&self) -> Control {
        self.focus
    }

    /// The image source chosen.
    pub fn source(&self) -> &Source {
        &self.source
    }

    /// The checked image, when it is the chosen source's.
    pub fn checked(&self) -> Option<&CheckedImage> {
        self.checked.as_ref().filter(|c| c.source == self.source)
    }

    /// The chosen stick.
    pub fn chosen(&self) -> Option<&DiskIdentity> {
        self.chosen.as_ref()
    }

    /// Whether the disk list has arrived yet.
    pub fn listed_yet(&self) -> bool {
        self.disks.is_some()
    }

    /// Why listing the disks failed, if it did.
    pub fn list_error(&self) -> Option<&str> {
        self.list_error.as_deref()
    }

    /// A one-line notice on the Pick screen.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The sticks the window lists (with the checked image's size, a smaller one is not pickable).
    pub fn listed(&self) -> Vec<Listed> {
        let size = self.checked().map(|c| c.size);
        devices::listed(self.disks.as_deref().unwrap_or(&[]), size)
    }

    /// The chosen stick's listed entry.
    pub fn chosen_listed(&self) -> Option<Listed> {
        let chosen = self.chosen.as_ref()?;
        self.listed()
            .into_iter()
            .find(|l| DiskIdentity::from(&l.disk) == *chosen)
    }

    /// Whether Continue can be used: a pickable stick is chosen.
    pub fn can_continue(&self) -> bool {
        self.chosen_listed().is_some_and(|l| l.pickable())
    }

    /// The controls Tab moves through on this screen, in order (disabled ones left out).
    pub fn focus_order(&self) -> Vec<Control> {
        match self.screen {
            Screen::Pick => {
                let mut order = Vec::new();
                if self.listed().iter().any(Listed::pickable) {
                    order.push(Control::DiskList);
                }
                order.extend([Control::Refresh, Control::ImageLatest, Control::ImageFile]);
                if self.can_continue() {
                    order.push(Control::Continue);
                }
                order
            }
            Screen::Checking { .. } | Screen::Writing { .. } => vec![Control::Cancel],
            Screen::Confirm => vec![Control::Cancel, Control::Write],
            Screen::Done => vec![Control::ManualLink, Control::Close],
            Screen::Failed { .. } => vec![Control::Close, Control::Back],
        }
    }

    /// Whether `control` can be used now.
    pub fn enabled(&self, control: Control) -> bool {
        match control {
            Control::Disk(n) => {
                self.screen == Screen::Pick
                    && self
                        .listed()
                        .iter()
                        .any(|l| l.disk.number == n && l.pickable())
            }
            other => self.focus_order().contains(&other),
        }
    }

    /// The control focused when a screen opens.
    pub(crate) fn default_focus(&self) -> Control {
        match self.screen {
            Screen::Pick if self.can_continue() => Control::Continue,
            Screen::Done => Control::Close,
            Screen::Failed { .. } => Control::Back,
            _ => self
                .focus_order()
                .first()
                .copied()
                .unwrap_or(Control::Close),
        }
    }

    /// Moves to `screen` with its default focus.
    pub(crate) fn go(&mut self, screen: Screen) {
        self.screen = screen;
        self.focus = self.default_focus();
    }

    fn fix_focus(&mut self) {
        if !self.focus_order().contains(&self.focus) {
            self.focus = self.default_focus();
        }
    }

    fn on_close(&mut self) -> Vec<Effect> {
        match &mut self.screen {
            Screen::Checking { stopping, .. } | Screen::Writing { stopping, .. } => {
                self.close_after = true;
                if *stopping {
                    Vec::new()
                } else {
                    *stopping = true;
                    vec![Effect::Cancel]
                }
            }
            _ => vec![Effect::Close],
        }
    }
}
