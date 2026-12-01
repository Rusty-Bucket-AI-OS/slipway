// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The window's controls, by name** (decision 535): focus, clicks and the tests address a control by its stable name,
//! never by where it is drawn.

/// A control of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    /// The list of sticks (one focus stop; Up and Down move the choice).
    DiskList,
    /// One stick's row in the list, by disk number (clicked, never focused on its own).
    Disk(u32),
    /// "Latest release (download)".
    ImageLatest,
    /// "A .img file on this computer…".
    ImageFile,
    /// Looks for sticks again.
    Refresh,
    /// Checks the image (if it isn't yet) and goes on to the confirm.
    Continue,
    /// Cancel: on the confirm (the default), while checking, and "Stop" while writing.
    Cancel,
    /// Write Rusty Bucket (the confirm's yes).
    Write,
    /// The manual's page for trying Rusty Bucket.
    ManualLink,
    /// Closes the program.
    Close,
    /// Back to the start after a failure.
    Back,
}

impl Control {
    /// The stable name, as the accessibility tree and the tests know it.
    pub fn name(&self) -> String {
        match self {
            Self::DiskList => "disk-list".into(),
            Self::Disk(n) => format!("disk-{n}"),
            Self::ImageLatest => "image-latest".into(),
            Self::ImageFile => "image-file".into(),
            Self::Refresh => "refresh".into(),
            Self::Continue => "continue".into(),
            Self::Cancel => "cancel".into(),
            Self::Write => "write".into(),
            Self::ManualLink => "manual-link".into(),
            Self::Close => "close".into(),
            Self::Back => "back".into(),
        }
    }

    /// The control with this name.
    pub fn from_name(name: &str) -> Option<Self> {
        let fixed = [
            Self::DiskList,
            Self::ImageLatest,
            Self::ImageFile,
            Self::Refresh,
            Self::Continue,
            Self::Cancel,
            Self::Write,
            Self::ManualLink,
            Self::Close,
            Self::Back,
        ];
        if let Some(found) = fixed.into_iter().find(|c| c.name() == name) {
            return Some(found);
        }
        let number = name.strip_prefix("disk-")?.parse().ok()?;
        Some(Self::Disk(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stable_and_round_trip() {
        for c in [
            Control::DiskList,
            Control::Disk(3),
            Control::ImageLatest,
            Control::ImageFile,
            Control::Refresh,
            Control::Continue,
            Control::Cancel,
            Control::Write,
            Control::ManualLink,
            Control::Close,
            Control::Back,
        ] {
            assert_eq!(Control::from_name(&c.name()), Some(c));
        }
        assert_eq!(Control::Disk(12).name(), "disk-12");
        assert_eq!(Control::from_name("disk-x"), None);
        assert_eq!(Control::from_name("nothing"), None);
    }
}
