// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Slipway**, the stick writer (`slipway.exe`): on Windows it opens the window; anywhere else it says where it runs.

#![cfg_attr(windows, windows_subsystem = "windows")]
#![deny(unsafe_code)]

#[cfg(windows)]
fn main() {
    std::process::exit(stickwriter_win::win::run());
}

#[cfg(not(windows))]
fn main() {
    println!("Slipway runs on Windows.");
    std::process::exit(1);
}
