// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The backend's events**: a new disk list (which may drop the chosen stick), progress, and the end of a check or a
//! write. A window being closed during work closes once the work has stopped.

use crate::ui::input::{Effect, Event};
use crate::ui::state::{CheckedImage, Screen, State};
use crate::ui::words;

impl State {
    pub(crate) fn on_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::DisksListed(disks) => {
                let first = self.disks.is_none();
                self.disks = Some(disks);
                self.list_error = None;
                self.drop_missing_choice();
                if first && self.screen == Screen::Pick {
                    self.focus = self.default_focus();
                }
            }
            Event::DisksFailed(reason) => {
                self.disks = Some(Vec::new());
                self.list_error = Some(reason);
                self.drop_missing_choice();
            }
            Event::FileChosen(Some(path)) => {
                self.source = crate::ui::input::Source::File(path);
            }
            Event::FileChosen(None) => {}
            Event::Progress(p) => match &mut self.screen {
                Screen::Checking { progress, .. } | Screen::Writing { progress, .. } => {
                    *progress = Some(p)
                }
                _ => {}
            },
            Event::CheckDone { size, label } => return self.check_done(size, label),
            Event::CheckFailed { reason, cancelled } => {
                if !matches!(self.screen, Screen::Checking { .. }) {
                    return Vec::new();
                }
                if cancelled {
                    self.go(Screen::Pick);
                } else {
                    self.go(Screen::Failed {
                        heading: words::CHECK_FAILED,
                        reason,
                    });
                }
                return self.close_if_asked();
            }
            Event::WriteDone => {
                if matches!(self.screen, Screen::Writing { .. }) {
                    self.go(Screen::Done);
                    return self.close_if_asked();
                }
            }
            Event::WriteFailed { reason, cancelled } => {
                if !matches!(self.screen, Screen::Writing { .. }) {
                    return Vec::new();
                }
                let screen = if cancelled {
                    Screen::Failed {
                        heading: words::STOPPED,
                        reason: words::STOPPED_BLANK.to_string(),
                    }
                } else {
                    Screen::Failed {
                        heading: words::WRITE_FAILED,
                        reason,
                    }
                };
                self.go(screen);
                return self.close_if_asked();
            }
        }
        Vec::new()
    }

    /// A list without the chosen stick (or with another stick at its number) deselects it; the confirm goes back to Pick.
    /// The write keeps its stick: it checks the stick itself before writing.
    fn drop_missing_choice(&mut self) {
        if matches!(self.screen, Screen::Writing { .. }) || self.chosen.is_none() {
            return;
        }
        if self.chosen_listed().is_some() {
            return;
        }
        self.chosen = None;
        self.note = Some(words::STICK_GONE.to_string());
        if self.screen == Screen::Confirm {
            self.go(Screen::Pick);
        }
    }

    fn check_done(&mut self, size: u64, label: String) -> Vec<Effect> {
        let Screen::Checking { stopping, .. } = self.screen else {
            return Vec::new();
        };
        self.checked = Some(CheckedImage {
            source: self.source.clone(),
            size,
            label,
        });
        if stopping {
            self.go(Screen::Pick);
            return self.close_if_asked();
        }
        match self.chosen_listed() {
            Some(entry) if entry.pickable() => self.go(Screen::Confirm),
            Some(entry) => {
                self.note = Some(words::too_small_for_image(&entry.disk.display_name()));
                self.chosen = None;
                self.go(Screen::Pick);
            }
            None => {
                self.chosen = None;
                self.note = Some(words::STICK_GONE.to_string());
                self.go(Screen::Pick);
            }
        }
        Vec::new()
    }

    fn close_if_asked(&mut self) -> Vec<Effect> {
        if self.close_after {
            vec![Effect::Close]
        } else {
            Vec::new()
        }
    }
}
