// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The stick writer for Windows** ([the plan](../../docs/planning/system/stick-writer.md), decision 551): one small
//! program that lists the removable USB sticks, checks a Rusty Bucket release and writes a verified stick.
//!
//! Everything that can be portable is, and is host-tested on Linux:
//!
//! - [`devices`]: which disks are listed (removable USB only, never the disk Windows runs from) and their names;
//! - [`identity`]: what must still match right before the first write (so swapped sticks are caught);
//! - [`errors`]: Windows' error numbers in plain words;
//! - [`parse`]: the answers of the disk queries, read from bytes;
//! - [`netparts`]: the address and the range answer of a download;
//! - [`ui`]: the window's state machine and its view model, in Deep Sea theme tokens.
//!
//! The Windows calls themselves live in `win` (Windows only), kept thin.

#![deny(unsafe_code)]

pub mod devices;
pub mod errors;
pub mod identity;
pub mod netparts;
pub mod parse;
pub mod ui;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win;
