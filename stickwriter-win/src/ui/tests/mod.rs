// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's tests: the state machine by keys, by clicks and by backend events, and the view model.

mod flow;
mod picking;
mod stopping;
mod view;

use std::path::PathBuf;

use crate::devices::DiskInfo;
use crate::devices::tests::stick;
use crate::ui::{Control, Effect, Event, Input, Key, Screen, Source, State};

/// A small stick (8 GB) at `number`.
pub(crate) fn small(number: u32) -> DiskInfo {
    let mut d = stick(number);
    d.size_bytes = 8_000_000_000;
    d.vendor = "Kingston".into();
    d.product = "DataTraveler".into();
    d.letters = vec!['G'];
    d
}

/// A state with these disks listed.
pub(crate) fn with_disks(disks: Vec<DiskInfo>) -> State {
    let (mut s, first) = State::new();
    assert_eq!(
        first,
        vec![Effect::ListDisks],
        "the window lists the disks as it opens"
    );
    s.update(Input::Backend(Event::DisksListed(disks)));
    s
}

pub(crate) fn key(s: &mut State, k: Key) -> Vec<Effect> {
    s.update(Input::Key(k))
}

pub(crate) fn click(s: &mut State, c: Control) -> Vec<Effect> {
    s.update(Input::Click(c))
}

pub(crate) fn event(s: &mut State, e: Event) -> Vec<Effect> {
    s.update(Input::Backend(e))
}

/// The image check passed with a 9.1 GB image.
pub(crate) fn check_ok() -> Event {
    Event::CheckDone {
        size: 9_100_000_000,
        label: "Rusty Bucket 0.9.0".into(),
    }
}

/// Stick 3 picked, the latest release checked: the confirm shows.
pub(crate) fn at_confirm() -> State {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    assert_eq!(
        click(&mut s, Control::Continue),
        vec![Effect::StartCheck {
            source: Source::Latest
        }]
    );
    event(&mut s, check_ok());
    assert_eq!(*s.screen(), Screen::Confirm);
    s
}

/// The write running on stick 3.
pub(crate) fn writing() -> State {
    let mut s = at_confirm();
    let effects = click(&mut s, Control::Write);
    assert!(matches!(effects.as_slice(), [Effect::StartWrite { disk }] if disk.number == 3));
    s
}

pub(crate) fn file(name: &str) -> PathBuf {
    PathBuf::from(format!("C:\\Users\\me\\Downloads\\{name}"))
}
