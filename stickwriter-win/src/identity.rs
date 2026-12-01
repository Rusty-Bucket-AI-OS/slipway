// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Is it still the same stick?** What the person picked is checked again on the open disk handle right before the
//! first write: if sticks were swapped, or another disk took the number, nothing is written. Two sticks of one model with no
//! serial number swapped in the same port look the same by name and size, so the partition layout's mark (its MBR disk
//! signature or GPT disk GUID, and its partition count) is checked too (AUD-2026-11-15-204).

use core::fmt;

use crate::devices::{DiskInfo, size_label};

/// What identifies the disk the person picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskIdentity {
    /// Its number (`\\.\PhysicalDriveN`).
    pub number: u32,
    /// The vendor, trimmed.
    pub vendor: String,
    /// The product, trimmed.
    pub product: String,
    /// The serial number, trimmed.
    pub serial: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// Its partition layout mark (`None` when Windows would not say).
    pub layout: Option<String>,
}

impl From<&DiskInfo> for DiskIdentity {
    fn from(disk: &DiskInfo) -> Self {
        Self {
            number: disk.number,
            vendor: disk.vendor.clone(),
            product: disk.product.clone(),
            serial: disk.serial.clone(),
            size_bytes: disk.size_bytes,
            layout: disk.layout.clone(),
        }
    }
}

impl DiskIdentity {
    /// "SanDisk Ultra 32 GB", for the message when it changed.
    pub fn describe(&self) -> String {
        let model: Vec<&str> = [self.vendor.trim(), self.product.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let model = if model.is_empty() {
            "a USB stick".to_string()
        } else {
            model.join(" ")
        };
        format!("{model} {}", size_label(self.size_bytes))
    }
}

/// The disk is not the one the person picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// What was picked.
    pub was: Box<DiskIdentity>,
    /// What is there now.
    pub now: Box<DiskIdentity>,
}

impl fmt::Display for Changed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (was, now) = (&self.was, &self.now);
        if was.number != now.number {
            return write!(
                f,
                "the stick changed: disk {} was opened but Windows now calls it disk {}; nothing was written",
                was.number, now.number
            );
        }
        let (mut was_text, mut now_text) = (was.describe(), now.describe());
        if was_text == now_text && was.serial != now.serial {
            was_text.push_str(&format!(" (serial number \"{}\")", was.serial));
            now_text.push_str(&format!(" (serial number \"{}\")", now.serial));
        } else if was_text == now_text {
            let layout = |l: &Option<String>| l.clone().unwrap_or_else(|| "unknown".to_string());
            was_text.push_str(&format!(" (partitions: {})", layout(&was.layout)));
            now_text.push_str(&format!(" (partitions: {})", layout(&now.layout)));
        }
        write!(
            f,
            "the stick at disk {} changed: it was {was_text} and is now {now_text}; nothing was written",
            was.number
        )
    }
}

impl std::error::Error for Changed {}

/// Whether `now` (read from the open disk) is still the disk the person `chosen`.
///
/// # Errors
/// [`Changed`], with both identities, when any part differs.
pub fn same_disk(chosen: &DiskIdentity, now: &DiskIdentity) -> Result<(), Changed> {
    if chosen == now {
        Ok(())
    } else {
        Err(Changed {
            was: Box::new(chosen.clone()),
            now: Box::new(now.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ultra() -> DiskIdentity {
        DiskIdentity {
            number: 3,
            vendor: "SanDisk".into(),
            product: "Ultra".into(),
            serial: "4C530001".into(),
            size_bytes: 32_000_000_000,
            layout: Some("MBR 1A2B3C4D, 1 partitions".into()),
        }
    }

    #[test]
    fn the_same_disk_passes() {
        assert_eq!(same_disk(&ultra(), &ultra()), Ok(()));
    }

    #[test]
    fn a_swapped_stick_is_named_in_words() {
        let mut other = ultra();
        other.vendor = "Kingston".into();
        other.product = "DataTraveler".into();
        other.size_bytes = 64_000_000_000;
        let err = same_disk(&ultra(), &other).unwrap_err();
        assert_eq!(
            err.to_string(),
            "the stick at disk 3 changed: it was SanDisk Ultra 32 GB and is now Kingston DataTraveler 64 GB; \
             nothing was written"
        );
    }

    #[test]
    fn the_same_model_with_another_serial_shows_the_serials() {
        let mut twin = ultra();
        twin.serial = "4C530002".into();
        let text = same_disk(&ultra(), &twin).unwrap_err().to_string();
        assert!(text.contains("serial number \"4C530001\""), "{text}");
        assert!(text.contains("serial number \"4C530002\""), "{text}");
        assert!(text.ends_with("nothing was written"), "{text}");
    }

    #[test]
    fn each_field_counts() {
        let changes: [fn(&mut DiskIdentity); 7] = [
            |d| d.number = 4,
            |d| d.vendor.push('X'),
            |d| d.product.push('X'),
            |d| d.serial.push('X'),
            |d| d.size_bytes -= 512,
            |d| d.layout = Some("GPT 00, 2 partitions".into()),
            |d| d.layout = None,
        ];
        for change in changes {
            let mut now = ultra();
            change(&mut now);
            assert!(same_disk(&ultra(), &now).is_err(), "{now:?}");
        }
    }

    /// AUD-2026-11-15-204: two sticks of one model with no serial number, swapped in the same port, differ by their
    /// partition layout, and the message says so.
    #[test]
    fn twins_with_no_serial_are_told_apart_by_their_layout() {
        let mut picked = ultra();
        picked.serial.clear();
        let mut twin = picked.clone();
        twin.layout = Some("GPT 0123456789ABCDEF0123456789ABCDEF, 2 partitions".into());
        let text = same_disk(&picked, &twin).unwrap_err().to_string();
        assert!(
            text.contains("(partitions: MBR 1A2B3C4D, 1 partitions)"),
            "{text}"
        );
        assert!(text.contains("(partitions: GPT 0123"), "{text}");
        assert!(!text.contains("serial number"), "{text}");
        assert_eq!(same_disk(&picked, &picked.clone()), Ok(()));
    }

    #[test]
    fn a_new_number_says_so() {
        let mut moved = ultra();
        moved.number = 4;
        let text = same_disk(&ultra(), &moved).unwrap_err().to_string();
        assert!(text.contains("disk 3") && text.contains("disk 4"), "{text}");
    }

    #[test]
    fn identity_from_disk_info() {
        let disk = crate::devices::tests::stick(3);
        let id = DiskIdentity::from(&disk);
        assert_eq!(id.number, 3);
        assert_eq!(id.serial, disk.serial);
        assert_eq!(id.describe(), "SanDisk Ultra 32 GB");
    }
}
