// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The installer's disk planner (Phase 9, task 9.6; Cloud brief I-1). Pure and host-tested: it plans
//! against [`rb_block::BlockDevice`]s and in-memory images, and never touches a real disk.
//!
//! - [`scan`] reads the machine's disks (GPT through `rb-block`) into the model in [`disk`].
//! - [`Planner`] turns them into the **one-click setups** ([`Offer`]): beside Windows, beside Linux,
//!   beside both, replace Windows, or the whole of a disk; with a [`Slider`] that splits a disk and
//!   never shrinks another system below its used space plus headroom ([`Settings`]).
//! - [`advanced`] plans from the person's own partition choices.
//! - A [`Plan`] is data: ordered, plain-English [`Step`]s, each marked reversible or not, and a
//!   [`Confirm`] (a clear warning before the one click when anything cannot be undone; decision 441: no typed phrase).
//! - Shrinking another system's partition is offered only when a [`ResizeBackend`] says it can be
//!   done safely; none exists yet.
//! - [`protect`]: protected partitions are refused **by construction** (a step needs a [`Cleared`],
//!   which [`Protection::clear`] will not give for a protected partition).
//! - [`apply`] carries the table steps out on an image through a write whitelist.
//!
//! Details: `docs/developer/hardware/installplan.md`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod advanced;
pub mod apply;
pub mod disk;
pub mod error;
mod freespace;
pub mod gptwrite;
pub mod ids;
pub mod offer;
mod place;
pub mod planner;
pub mod protect;
pub mod protectfile;
pub mod recover;
pub mod reinstall;
mod relayout;
mod render;
pub mod resize;
pub mod scan;
pub mod settings;
pub mod signature;
pub mod step;
pub mod units;
mod wholedisk;
pub mod wire;
pub mod wireplan;

pub use advanced::{AdvancedChoices, DataChoice, EspChoice};
pub use apply::{Applied, apply, resulting};
pub use disk::{Content, Disk, EfiOwner, Layout, Part, Run};
pub use error::{ApplyError, PlanError};
pub use ids::{Counter, GuidSource};
pub use offer::{Availability, Donor, Machine, Offer, SetupKind, Slider};
pub use planner::Planner;
pub use protect::{Cleared, Protection};
pub use resize::{NoResize, ResizeBackend};
pub use scan::{NoProbe, Probe, read_disk};
pub use settings::Settings;
pub use step::{Confirm, NewPart, Plan, Role, Step, StepKind};
