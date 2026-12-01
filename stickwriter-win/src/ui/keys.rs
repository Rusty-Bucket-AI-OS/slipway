// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Keys and clicks**: Tab and Shift+Tab move the focus, Up and Down move in the list, Enter and Space use the focused
//! control, Esc cancels or goes back. A click focuses the control and uses it; a disabled control ignores both.

use crate::identity::DiskIdentity;
use crate::ui::controls::Control;
use crate::ui::input::{Effect, Key, Source};
use crate::ui::state::{Screen, State};
use crate::ui::words;

impl State {
    pub(crate) fn on_key(&mut self, key: Key) -> Vec<Effect> {
        match key {
            Key::Tab => self.move_focus(1),
            Key::ShiftTab => self.move_focus(-1),
            Key::Up => self.arrow(-1),
            Key::Down => self.arrow(1),
            Key::Enter | Key::Space => return self.activate(self.focus),
            Key::Esc => return self.escape(),
        }
        Vec::new()
    }

    pub(crate) fn on_click(&mut self, control: Control) -> Vec<Effect> {
        if !self.enabled(control) {
            return Vec::new();
        }
        if let Control::Disk(number) = control {
            self.choose_disk(number);
            self.focus = Control::DiskList;
            return Vec::new();
        }
        self.focus = control;
        self.activate(control)
    }

    fn move_focus(&mut self, step: isize) {
        let order = self.focus_order();
        let len = order.len() as isize;
        let at = order
            .iter()
            .position(|c| *c == self.focus)
            .map_or(-1, |i| i as isize);
        let next = if at < 0 && step < 0 {
            len - 1
        } else {
            (at + step).rem_euclid(len)
        };
        if let Some(control) = order.get(next as usize) {
            self.focus = *control;
        }
    }

    fn arrow(&mut self, step: isize) {
        match self.focus {
            Control::DiskList => {
                let numbers: Vec<u32> = self
                    .listed()
                    .iter()
                    .filter(|l| l.pickable())
                    .map(|l| l.disk.number)
                    .collect();
                let at = self
                    .chosen_listed()
                    .and_then(|l| numbers.iter().position(|n| *n == l.disk.number));
                let next = match at {
                    None => 0,
                    Some(i) => (i as isize + step).clamp(0, numbers.len() as isize - 1) as usize,
                };
                if let Some(&number) = numbers.get(next) {
                    self.choose_disk(number);
                }
            }
            Control::ImageLatest if step > 0 => self.focus = Control::ImageFile,
            Control::ImageFile if step < 0 => self.focus = Control::ImageLatest,
            _ => {}
        }
    }

    /// Chooses a pickable stick.
    pub(crate) fn choose_disk(&mut self, number: u32) {
        if let Some(entry) = self
            .listed()
            .into_iter()
            .find(|l| l.disk.number == number && l.pickable())
        {
            self.chosen = Some(DiskIdentity::from(&entry.disk));
            self.note = None;
        }
    }

    fn activate(&mut self, control: Control) -> Vec<Effect> {
        if !self.enabled(control) {
            return Vec::new();
        }
        match control {
            Control::DiskList | Control::Disk(_) => Vec::new(),
            Control::Refresh => vec![Effect::ListDisks],
            Control::ImageLatest => {
                self.source = Source::Latest;
                Vec::new()
            }
            Control::ImageFile => vec![Effect::ChooseFile],
            Control::Continue => self.continue_on(),
            Control::Cancel => self.cancel(),
            Control::Write => self.write(),
            Control::ManualLink => vec![Effect::OpenLink(words::MANUAL_URL)],
            Control::Close => vec![Effect::Close],
            Control::Back => {
                self.go(Screen::Pick);
                vec![Effect::ListDisks]
            }
        }
    }

    fn continue_on(&mut self) -> Vec<Effect> {
        if !self.can_continue() {
            return Vec::new();
        }
        self.note = None;
        if self.checked().is_some() {
            self.go(Screen::Confirm);
            return Vec::new();
        }
        self.go(Screen::Checking {
            progress: None,
            stopping: false,
        });
        vec![Effect::StartCheck {
            source: self.source.clone(),
        }]
    }

    fn write(&mut self) -> Vec<Effect> {
        let ready =
            self.screen == Screen::Confirm && self.checked().is_some() && self.can_continue();
        match (&self.chosen, ready) {
            (Some(disk), true) => {
                let disk = disk.clone();
                self.go(Screen::Writing {
                    progress: None,
                    stopping: false,
                });
                vec![Effect::StartWrite { disk }]
            }
            _ => Vec::new(),
        }
    }

    fn cancel(&mut self) -> Vec<Effect> {
        match &mut self.screen {
            Screen::Checking { stopping, .. } | Screen::Writing { stopping, .. } => {
                if *stopping {
                    Vec::new()
                } else {
                    *stopping = true;
                    vec![Effect::Cancel]
                }
            }
            Screen::Confirm => {
                self.go(Screen::Pick);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn escape(&mut self) -> Vec<Effect> {
        match self.screen {
            Screen::Pick | Screen::Done => vec![Effect::Close],
            Screen::Failed { .. } => self.activate(Control::Back),
            _ => self.cancel(),
        }
    }
}
