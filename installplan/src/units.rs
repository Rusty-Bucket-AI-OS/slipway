// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sizes for people: whole-number or one-decimal MB, GB and TB (decimal, as disk makers print them).

use alloc::format;
use alloc::string::String;

/// One MiB in bytes.
pub const MIB: u64 = 1024 * 1024;
/// One GiB in bytes.
pub const GIB: u64 = 1024 * MIB;

/// `bytes` as people read disk sizes: "600 MB", "186 GB", "1.8 TB".
pub fn human(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = 1000 * KB;
    const GB: u64 = 1000 * MB;
    const TB: u64 = 1000 * GB;
    if bytes >= TB {
        let tenths = (bytes + TB / 20) / (TB / 10);
        format!("{}.{} TB", tenths / 10, tenths % 10)
    } else if bytes >= 10 * GB {
        format!("{} GB", (bytes + GB / 2) / GB)
    } else if bytes >= GB {
        let tenths = (bytes + GB / 20) / (GB / 10);
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else if bytes >= MB {
        format!("{} MB", (bytes + MB / 2) / MB)
    } else {
        format!("{} KB", bytes.div_ceil(KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_a_disk_label() {
        assert_eq!(human(0), "0 KB");
        assert_eq!(human(200 * MIB), "210 MB");
        assert_eq!(human(186 * GIB), "200 GB");
        assert_eq!(human(2 * GIB), "2.1 GB");
        assert_eq!(human(2_000_398_934_016), "2.0 TB");
    }
}
