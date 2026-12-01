// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Progress reports**: what the window shows while the stick writer works.

/// What the writer is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Downloading the release.
    Downloading,
    /// Checking the image's signature and hash.
    Checking,
    /// Clearing the stick's old partition tables.
    Clearing,
    /// Writing the image.
    Writing,
    /// Reading everything back and comparing.
    Verifying,
    /// Writing the partition tables for the stick's real size.
    Finishing,
}

/// One report: the stage and how far it is, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The stage.
    pub stage: Stage,
    /// Bytes done in this stage.
    pub done: u64,
    /// Bytes in this stage.
    pub total: u64,
}

impl Progress {
    /// The fraction done in thousandths (0 to 1000), for a progress bar with no floating point.
    pub fn permille(&self) -> u32 {
        if self.total == 0 {
            return 1000;
        }
        let p = u128::from(self.done.min(self.total)) * 1000 / u128::from(self.total);
        u32::try_from(p).unwrap_or(1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permille_is_bounded_and_whole() {
        let p = |done, total| {
            Progress {
                stage: Stage::Writing,
                done,
                total,
            }
            .permille()
        };
        assert_eq!(p(0, 10), 0);
        assert_eq!(p(5, 10), 500);
        assert_eq!(p(10, 10), 1000);
        assert_eq!(p(20, 10), 1000, "never past the end");
        assert_eq!(p(0, 0), 1000, "an empty stage is done");
        assert_eq!(p(u64::MAX / 2, u64::MAX), 499);
    }
}
