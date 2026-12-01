// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The generated built-in themes (`cargo xtask gen-theme`; never edited by hand and never
//! reformatted, so a test can compare each byte for byte with a fresh generation).

use crate::roles::Theme;

#[rustfmt::skip]
mod rusty_bucket;
#[rustfmt::skip]
mod rusty_bucket_daylight;
#[rustfmt::skip]
mod unicorn_tears;
#[rustfmt::skip]
mod deep_sea;
#[rustfmt::skip]
mod deep_sea_daylight;
#[rustfmt::skip]
mod corporate;
#[rustfmt::skip]
mod corporate_light;

pub use self::corporate::CORPORATE;
pub use self::corporate_light::CORPORATE_LIGHT;
pub use self::deep_sea::DEEP_SEA;
pub use self::deep_sea_daylight::DEEP_SEA_DAYLIGHT;
pub use self::rusty_bucket::RUSTY_BUCKET;
pub use self::rusty_bucket_daylight::RUSTY_BUCKET_DAYLIGHT;
pub use self::unicorn_tears::UNICORN_TEARS;

/// The theme the OS starts with: Rusty Bucket (its dark theme).
pub const DEFAULT: Theme = RUSTY_BUCKET;

/// Every built-in theme by name (the shell's `theme` command lists and switches them): the
/// default first.
pub const BUILT_IN: [(&str, &Theme); 3] = [
    ("rusty-bucket", &RUSTY_BUCKET),
    ("daylight", &RUSTY_BUCKET_DAYLIGHT),
    ("unicorn-tears", &UNICORN_TEARS),
];

/// The built-in Deep Sea themes, by name, to be listed after [`BUILT_IN`] (Deep Sea is built in,
/// not the default). They are generated, tested and a shipped day and night pair like Rusty
/// Bucket's; the kernel adds them to the list its `theme` command and Settings show when it takes
/// this crate's next version (the kernel's own list and tests are RB Coder's).
pub const DEEP_SEA_BUILT_IN: [(&str, &Theme); 2] = [
    ("deep-sea", &DEEP_SEA),
    ("deep-sea-daylight", &DEEP_SEA_DAYLIGHT),
];

/// The built-in corporate themes, by name (Phase 13.2): flat neutral grays and one blue accent, no
/// nautical art, dark the default. They are the corporate edition's look, listed after [`BUILT_IN`]
/// like Deep Sea; the kernel's own list and the edition switch (13.4) are RB Coder's.
pub const CORPORATE_BUILT_IN: [(&str, &Theme); 2] = [
    ("corporate", &CORPORATE),
    ("corporate-light", &CORPORATE_LIGHT),
];
