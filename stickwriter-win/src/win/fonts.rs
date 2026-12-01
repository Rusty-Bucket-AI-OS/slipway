// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Registering the theme's face** (`ui::fonts`) for this process only, before the window opens. Nothing is installed on
//! the computer. If Windows refuses a file, GDI falls back to its own sans face and the window still works.

use windows_sys::Win32::Graphics::Gdi::AddFontMemResourceEx;

use crate::ui::fonts::EMBEDDED;

/// Registers every embedded font file for this process; returns how many Windows took.
pub fn register() -> usize {
    EMBEDDED
        .iter()
        .filter(|font| {
            let Ok(len) = u32::try_from(font.len()) else {
                return false;
            };
            let mut count = 0u32;
            // (The binding types the out-count as a const pointer, but Windows writes it: pass a pointer to a live local.)
            let count_out = (&raw mut count).cast_const();
            // SAFETY: the pointer and length describe a `'static` byte array that outlives the call (Windows copies it); the
            // reserved argument is null as required, and `count_out` points at a live local the call writes.
            let handle = unsafe {
                AddFontMemResourceEx(font.as_ptr().cast(), len, std::ptr::null(), count_out)
            };
            !handle.is_null() && count > 0
        })
        .count()
}
