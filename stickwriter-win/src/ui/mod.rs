// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The window, portably**: a state machine ([`state`]) fed keys, clicks on named controls and the backend's events, that
//! answers with effects for the Windows shell to carry out; and a view model ([`view`]) that turns the state into draw
//! items in pixels, in the Deep Sea theme's tokens. The shell only paints the items and hit-tests the named controls.
//!
//! Screens, in order: Pick (the stick and the image), Checking (download and verify), Confirm (Cancel is the default),
//! Writing, then Done or Failed.

mod backend;
pub mod controls;
pub mod draw;
pub mod fonts;
pub mod input;
mod keys;
mod layout;
mod pick;
mod screens;
pub mod state;
pub mod view;
pub mod words;

pub use controls::Control;
pub use input::{Effect, Event, Input, Key, Source};
pub use state::{Screen, State};

#[cfg(test)]
mod tests;
