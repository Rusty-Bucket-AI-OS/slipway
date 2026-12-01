// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The theme engine (task 2.3, [ADR-0036], [ADR-0040]): design-system tokens in,
//! semantic roles out.
//!
//! One importer, two entry points: the built-in themes are generated from the vendored design
//! systems (Rusty Bucket, the default, and Unicorn Tears; `cargo xtask gen-theme` writes
//! `generated/*.rs`, `const` tables the kernel links as data), and the same
//! [`import`] function will load user themes at run time once there is a filesystem.
//! It is `no_std` plus `alloc`, has no `unsafe`, no dependencies and no floating point.
//!
//! The pipeline:
//!
//! 1. **Parse** ([`json`], [`css`], [`tokens`]): the manifest (`_ds_manifest.json`) or a
//!    `tokens.json` with a small JSON reader, and CSS **only** for `:root { --name: value; }`
//!    custom properties;
//!    every other rule is skipped. Both have hard [`limits`].
//! 2. **Resolve** ([`vars`]): `var(--x)` references, with a depth limit and cycle
//!    detection.
//! 3. **Read values** ([`value`]): colors, lengths, durations, numbers, easing curves,
//!    shadows, gradients and font families, each with a strict grammar.
//! 4. **Map** ([`map`]) tokens onto the OS's **semantic roles** ([`roles`]). The design
//!    system's semantic aliases (`--bg-page`, `--accent-primary`, ...) are used as they
//!    are; what is missing is derived (hover and pressed states, the 16-color terminal
//!    palette, cursor colors, text on accents).
//! 5. **Guard** ([`contrast`]): WCAG AA on every text and background pair; a failing
//!    pair has its foreground adjusted, and the [`Report`] lists each adjustment.
//!
//! Nothing here panics on input: a malformed token is skipped and listed in the report,
//! a malformed document is an [`ImportError`].
//!
//! [ADR-0036]: ../../docs/adr/0036-drop-in-themes.md
//! [ADR-0040]: ../../docs/adr/0040-graphics-stack.md

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod ambient;
pub mod card;
pub mod codegen;
pub mod color;
pub mod contrast;
pub mod corner;
pub mod css;
pub mod daynight;
pub mod fade;
pub mod generated;
pub mod gradient;
pub mod import;
pub mod invert;
pub mod json;
pub mod limits;
pub mod map;
mod map_style;
pub mod oklab;
pub mod roles;
pub mod tokens;
pub mod value;
pub mod vars;

pub use self::color::Color;
pub use self::generated::{
    BUILT_IN, CORPORATE, CORPORATE_BUILT_IN, CORPORATE_LIGHT, DEEP_SEA, DEEP_SEA_BUILT_IN,
    DEEP_SEA_DAYLIGHT, DEFAULT, RUSTY_BUCKET, RUSTY_BUCKET_DAYLIGHT, UNICORN_TEARS,
};
pub use self::import::{Adjustment, ImportError, Imported, Input, Report, Skipped, import};
pub use self::roles::Theme;

#[cfg(test)]
mod tests;
