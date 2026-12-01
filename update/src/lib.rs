// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The update core** (Phase 10, [ADR-0010](../../docs/adr/0010-signed-updates.md)): the parts
//! that decide whether an update may be installed and how it is installed, with no disk, no network
//! and no clock.
//!
//! - The package (task P10-1): [`manifest`] (the versioned manifest), [`package`] (the signed
//!   envelope, checked against pinned keys), [`target`] (the edition and architecture a release is
//!   for, refused first), [`trust`] (downgrade and replay refusal), [`stream`]
//!   (hash and size checks as the components arrive) and [`version`].
//! - The A/B slots (task P10-2): [`slot`] (the boot state), [`state`] (the power-loss-safe record),
//!   [`device`] (the traits for the slots and the source), [`updater`] (the state machine), [`install`]
//!   (writing the inactive slot) and [`boot`] (the boot stage's calls, the self-test report).
//!
//! The crate is pure: `no_std` plus `alloc`, no `unsafe`. Details: `docs/developer/tooling/update.md`.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod boot;
pub mod cancel;
pub mod delta;
pub mod delta_entry;
pub mod device;
pub mod error;
#[cfg(feature = "fake")]
pub mod fake;
pub mod index;
pub mod install;
pub mod install_delta;
pub mod manifest;
pub mod package;
pub mod patch;
pub mod slot;
pub mod state;
pub mod stream;
pub mod target;
pub mod trust;
pub mod updater;
pub mod version;
