// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Why a write failed**, in words for the person at the window.

use core::fmt;

use crate::disk::DiskError;

/// Why writing the image failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The stick is smaller than the image (sizes in bytes).
    TooSmall {
        /// The image's size.
        need: u64,
        /// The stick's size.
        have: u64,
    },
    /// The stick's sectors are not 512 bytes, the size the image is made for.
    SectorSize {
        /// The stick's sector size.
        disk: u32,
    },
    /// The image's own partition table or MBR is unreadable or not a Rusty Bucket stick image's.
    BadImage(String),
    /// Reading the image file failed.
    Image(String),
    /// The stick failed.
    Disk(DiskError),
    /// What was read back from the stick differs from the image, first at this sector.
    Mismatch {
        /// The first sector that differs.
        lba: u64,
    },
    /// The partition tables written did not pass the final check.
    BadResult(String),
    /// The person cancelled; the stick is left blank.
    Cancelled,
    /// The stick is in appliance mode and its data partition (the person's files) starts where the new image's body goes
    /// (AUD-2026-11-15-195): nothing was written.
    ApplianceData,
}

/// A size in bytes for a person ("8.0 GB", "3.1 MB"), decimal units as stick labels use.
pub fn size_text(bytes: u64) -> String {
    let (unit, name) = match bytes {
        b if b >= 1_000_000_000 => (1_000_000_000, "GB"),
        b if b >= 1_000_000 => (1_000_000, "MB"),
        b if b >= 1_000 => (1_000, "KB"),
        _ => return format!("{bytes} bytes"),
    };
    let tenths = (u128::from(bytes) * 10 + unit / 2) / unit;
    format!("{}.{} {name}", tenths / 10, tenths % 10)
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooSmall { need, have } => write!(
                f,
                "the stick is too small: it has {} and the image needs {}",
                size_text(*have),
                size_text(*need)
            ),
            Self::SectorSize { disk } => write!(
                f,
                "the stick uses {disk}-byte sectors, and the image is made for 512-byte sectors"
            ),
            Self::BadImage(why) => write!(
                f,
                "the image is not a usable Rusty Bucket stick image: {why}"
            ),
            Self::Image(why) => write!(f, "the image file could not be read: {why}"),
            Self::Disk(e) => write!(f, "writing failed: {e}"),
            Self::Mismatch { lba } => write!(
                f,
                "what was read back from the stick differs from the image (at sector {lba}); the stick may be failing"
            ),
            Self::BadResult(why) => {
                write!(f, "the stick's partition tables did not check out: {why}")
            }
            Self::Cancelled => f.write_str("writing was cancelled; the stick is left blank"),
            Self::ApplianceData => f.write_str(
                "this stick is a Rusty Bucket system in appliance mode, and the new image would cover its data partition (your files), so nothing was written. Start from the stick and copy your files off first, then delete its RB-STICKDATA partition on another computer, or write the image to another stick",
            ),
        }
    }
}

impl std::error::Error for WriteError {}

impl From<DiskError> for WriteError {
    fn from(e: DiskError) -> Self {
        Self::Disk(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_stick_labels() {
        assert_eq!(size_text(8_000_000_000), "8.0 GB");
        assert_eq!(size_text(9_149_999_999), "9.1 GB");
        assert_eq!(size_text(3_145_728), "3.1 MB");
        assert_eq!(size_text(1_500), "1.5 KB");
        assert_eq!(size_text(12), "12 bytes");
    }

    #[test]
    fn the_messages_are_plain_words() {
        let e = WriteError::TooSmall {
            need: 9_100_000_000,
            have: 8_000_000_000,
        };
        assert_eq!(
            e.to_string(),
            "the stick is too small: it has 8.0 GB and the image needs 9.1 GB"
        );
        assert!(
            WriteError::from(DiskError::WriteProtected)
                .to_string()
                .contains("write-protected")
        );
        assert!(
            WriteError::SectorSize { disk: 4096 }
                .to_string()
                .contains("4096-byte")
        );
    }
}
