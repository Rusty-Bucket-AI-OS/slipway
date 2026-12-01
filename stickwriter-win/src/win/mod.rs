// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The Windows layer**, kept thin: each Windows call in its smallest `unsafe` block with a `// SAFETY:` note, and every
//! decision left to the portable modules.
//!
//! - [`devices`], [`volume`]: listing disks and volumes; locking and dismounting the stick's volumes;
//! - [`rawdisk`]: the raw stick as the core's `Disk`, checked on its own handle before the first write;
//! - [`http`]: WinHTTP as the core's `Fetch`;
//! - [`image`]: the image held open, shared for reading only, from its check to the end of the write;
//! - [`worker`]: the background threads and every call into the core;
//! - [`window`], [`shell`], [`paint`]: the window, its inputs and effects, and GDI painting.

pub mod devices;
pub mod fonts;
pub mod handle;
pub mod http;
pub mod image;
pub mod paint;
pub mod rawdisk;
pub mod shell;
pub mod volume;
pub mod window;
pub mod worker;

/// Opens the window and runs until it closes; returns the exit code.
pub fn run() -> i32 {
    window::run()
}
