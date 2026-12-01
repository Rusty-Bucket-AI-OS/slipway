// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The stick writer's core** ([the plan](../../docs/planning/system/stick-writer.md), decision 551): everything the Windows
//! program does that isn't Windows, host-tested on Linux, so a Linux or macOS layer can reuse it later.
//!
//! - [`release`]: the release key, the signed stick package and its image's hash ([`release::package`]), the latest
//!   `stable` release from the channel index ([`release::channel`]) and the download with resume ([`release::download`]),
//!   all through the update client's own code (`rb-update`).
//! - [`gpt`]: the table moved to a disk's real end (what `sgdisk -e` does) with the installer's table builder, and a check of
//!   the result as strict as `sgdisk -v`, hybrid MBR included.
//! - [`write`]: the write-and-verify loop over a [`Disk`], in an order where a cut at any write leaves a stick that boots or is
//!   plainly blank.
//!
//! Details: `docs/developer/tooling/stick-writer.md`.

#![forbid(unsafe_code)]

pub mod disk;
#[cfg(feature = "fake")]
pub mod fake;
#[cfg(unix)]
pub mod file;
pub mod gpt;
pub mod image;
pub mod progress;
pub mod release;
pub mod write;

pub use disk::{Disk, DiskError};
pub use image::ImageSource;
pub use progress::{Progress, Stage};
