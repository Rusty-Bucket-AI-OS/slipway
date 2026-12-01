// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Hard limits on what the importer accepts. A theme is outside input (a user will
//! drop one in), so every size, count and depth is bounded before anything is built.

/// The most bytes of manifest JSON read.
pub const MAX_JSON_BYTES: usize = 1 << 20;

/// The most bytes of one CSS file read.
pub const MAX_CSS_BYTES: usize = 256 * 1024;

/// The most CSS files in one design system.
pub const MAX_CSS_FILES: usize = 16;

/// The most tokens kept (manifest and CSS together).
pub const MAX_TOKENS: usize = 2048;

/// The longest token name, in bytes (`--` included).
pub const MAX_NAME_LEN: usize = 64;

/// The longest token value, in bytes.
pub const MAX_VALUE_LEN: usize = 1024;

/// The longest string anywhere in the manifest JSON, in bytes.
pub const MAX_JSON_STRING: usize = 4096;

/// How deeply JSON arrays and objects may nest.
pub const MAX_JSON_DEPTH: usize = 16;

/// The most JSON values (nodes) in one manifest.
pub const MAX_JSON_NODES: usize = 50_000;

/// How deeply CSS blocks (and parentheses inside a value) may nest.
pub const MAX_CSS_DEPTH: usize = 16;

/// How many `var()` references a value may be resolved through.
pub const MAX_VAR_DEPTH: usize = 16;

/// The longest value after `var()` substitution, in bytes.
pub const MAX_RESOLVED_LEN: usize = 4096;

/// The most stops in one gradient.
pub const MAX_STOPS: usize = 8;

/// The most shadows in one shadow list.
pub const MAX_SHADOWS: usize = 4;

/// The longest font family name kept, in bytes.
pub const MAX_FAMILY_LEN: usize = 32;

/// The most skipped-token entries a report keeps (the count stays exact).
pub const MAX_REPORT_ENTRIES: usize = 256;
