// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Every sentence the window shows**, in one place.

use stickwriter::{Progress, Stage};

use crate::devices::precise_gb;

/// The program's name (the owner's choice, decision 579): the window's caption.
pub const NAME: &str = "Slipway";
/// The heading inside the window.
pub const TITLE: &str = "Slipway: write a Rusty Bucket stick";
/// The manual's page for trying Rusty Bucket, the one place the address is kept: `docs/user/try-it-first.md` as RBA
/// publishes it, at exactly this address (decision 580).
pub const MANUAL_URL: &str = "https://rustybucket.ai/manual/try-it-first";
/// The first section's heading.
pub const PICK_STICK: &str = "1. The USB stick";
/// The second section's heading.
pub const PICK_IMAGE: &str = "2. The image";
/// While the first list is coming.
pub const LOOKING: &str = "Looking for USB sticks…";
/// No stick found.
pub const NO_STICKS: &str = "No USB stick found. Plug one in; the list updates by itself.";
/// The download choice.
pub const IMAGE_LATEST: &str = "Latest release (download)";
/// The file choice.
pub const IMAGE_FILE: &str = "A .img file on this computer…";
/// The chosen stick was removed or changed.
pub const STICK_GONE: &str = "The stick you picked is no longer there. Pick it again.";
/// The heading while checking.
pub const CHECKING: &str = "Checking the image";
/// The heading while writing.
pub const WRITING: &str = "Writing the stick";
/// The warning while writing.
pub const DONT_UNPLUG: &str = "Don't unplug the stick until this is done.";
/// After Stop, while the core stops.
pub const STOPPING: &str = "Stopping…";
/// The done heading.
pub const DONE_HEADING: &str = "Done.";
/// The done instructions.
pub const DONE_BODY: &str = "Restart, press your computer's boot-menu key (F12 on Dell, F11 or F8 on others), and pick the USB stick.";
/// The manual link's text.
pub const MANUAL_LINK: &str = "How to try Rusty Bucket (the manual)";
/// The heading after a failed check.
pub const CHECK_FAILED: &str = "The image was not accepted";
/// The heading after a failed write.
pub const WRITE_FAILED: &str = "The stick was not written";
/// The heading after the person stopped the write.
pub const STOPPED: &str = "Stopped";
/// What a stopped write leaves.
pub const STOPPED_BLANK: &str = "The stick is blank, not half-written: nothing on it will try to boot. Write it again whenever you like.";

/// The confirm question.
pub fn confirm(disk_name: &str) -> String {
    format!("This erases everything on {disk_name}. Write Rusty Bucket?")
}

/// The line under the image choices once the image is checked.
pub fn checked(label: &str, size: u64) -> String {
    format!(
        "Checked: {label} ({}), signature and every hash good.",
        precise_gb(size)
    )
}

/// A stick too small for the image just checked.
pub fn too_small_for_image(disk_name: &str) -> String {
    format!("{disk_name} is too small for this image. Pick a bigger stick.")
}

/// A button's label.
pub fn label(control: crate::ui::Control, writing: bool) -> &'static str {
    use crate::ui::Control as C;
    match control {
        C::Refresh => "Refresh",
        C::Continue => "Continue",
        C::Cancel if writing => "Stop",
        C::Cancel => "Cancel",
        C::Write => "Write",
        C::ManualLink => MANUAL_LINK,
        C::Close => "Close",
        C::Back => "Back",
        C::ImageLatest => IMAGE_LATEST,
        C::ImageFile => IMAGE_FILE,
        C::DiskList | C::Disk(_) => "USB sticks",
    }
}

/// What a stage is doing, in words.
pub fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Downloading => "Downloading the latest release",
        Stage::Checking => "Checking the signature and every file's hash",
        Stage::Clearing => "Clearing the stick's old partition tables",
        Stage::Writing => "Writing the image",
        Stage::Verifying => "Reading everything back and comparing",
        Stage::Finishing => "Moving the backup partition table to the stick's real end",
    }
}

/// An amount for a progress line: whole megabytes under a gigabyte, else gigabytes with one decimal.
fn amount(bytes: u64) -> String {
    if bytes < 1_000_000_000 {
        format!("{} MB", bytes / 1_000_000)
    } else {
        precise_gb(bytes)
    }
}

/// "Writing the image: 1.2 GB of 2.1 GB (57%)".
pub fn progress(p: &Progress) -> String {
    format!(
        "{}: {} of {} ({}%)",
        stage(p.stage),
        amount(p.done.min(p.total)),
        amount(p.total),
        p.permille() / 10
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_reads_in_words() {
        let p = Progress {
            stage: Stage::Writing,
            done: 1_200_000_000,
            total: 2_100_000_000,
        };
        assert_eq!(progress(&p), "Writing the image: 1.2 GB of 2.1 GB (57%)");
        let p = Progress {
            stage: Stage::Downloading,
            done: 3_500_000,
            total: 900_000_000,
        };
        assert_eq!(
            progress(&p),
            "Downloading the latest release: 3 MB of 900 MB (0%)"
        );
    }

    #[test]
    fn the_confirm_names_the_stick() {
        assert_eq!(
            confirm("SanDisk Ultra, 32 GB (E:)"),
            "This erases everything on SanDisk Ultra, 32 GB (E:). Write Rusty Bucket?"
        );
    }

    #[test]
    fn every_stage_has_words() {
        for s in [
            Stage::Downloading,
            Stage::Checking,
            Stage::Clearing,
            Stage::Writing,
            Stage::Verifying,
            Stage::Finishing,
        ] {
            assert!(!stage(s).is_empty());
        }
    }
}
