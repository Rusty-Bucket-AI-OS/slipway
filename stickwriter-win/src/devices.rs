// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Which disks the window lists**: USB disks only, never an internal disk and never the disk Windows runs from. A
//! stick smaller than the image, or a USB disk that reports itself as a fixed disk (as external drives and some fast
//! sticks do), is listed but can't be picked, and says why.

/// The bus a disk is attached by (Windows' `STORAGE_BUS_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// USB (sticks, card readers, external drives).
    Usb,
    /// SATA.
    Sata,
    /// NVMe.
    Nvme,
    /// SCSI.
    Scsi,
    /// SAS.
    Sas,
    /// Parallel ATA or ATAPI.
    Ata,
    /// An SD card slot.
    Sd,
    /// An MMC or eMMC device.
    Mmc,
    /// A virtual disk (a mounted VHD, a RAM disk, a storage space).
    Virtual,
    /// Anything else (RAID, iSCSI, FireWire, Fibre Channel, unknown).
    Other(u32),
}

impl Bus {
    /// The bus from Windows' `STORAGE_BUS_TYPE` number.
    pub fn from_storage_bus_type(value: u32) -> Self {
        match value {
            1 => Self::Scsi,
            2 | 3 => Self::Ata,
            7 => Self::Usb,
            10 => Self::Sas,
            11 => Self::Sata,
            12 => Self::Sd,
            13 => Self::Mmc,
            14..=16 => Self::Virtual,
            17 => Self::Nvme,
            other => Self::Other(other),
        }
    }
}

/// One disk, as the Windows layer found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskInfo {
    /// Its number (`\\.\PhysicalDriveN`).
    pub number: u32,
    /// How it is attached.
    pub bus: Bus,
    /// Whether it reports removable media (sticks do; external drives usually don't).
    pub removable: bool,
    /// The vendor, trimmed (may be empty).
    pub vendor: String,
    /// The product, trimmed (may be empty).
    pub product: String,
    /// The serial number, trimmed (may be empty).
    pub serial: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// Bytes per sector.
    pub sector_size: u32,
    /// Its partition layout mark (`crate::parse::drive_layout`; `None` when Windows would not say).
    pub layout: Option<String>,
    /// The letters of its volumes.
    pub letters: Vec<char>,
    /// Whether the volume Windows runs from is on it.
    pub holds_windows: bool,
}

impl DiskInfo {
    /// The vendor and product, or a plain stand-in when the stick names neither.
    pub fn model(&self) -> String {
        let model = [self.vendor.trim(), self.product.trim()]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        if model.is_empty() {
            "USB stick".to_string()
        } else {
            model
        }
    }

    /// The name a person sees: "SanDisk Ultra, 32 GB (E:, F:)".
    pub fn display_name(&self) -> String {
        let mut name = format!("{}, {}", self.model(), size_label(self.size_bytes));
        let mut letters = self.letters.clone();
        letters.sort_unstable();
        letters.dedup();
        if !letters.is_empty() {
            let list: Vec<String> = letters.iter().map(|l| format!("{l}:")).collect();
            name.push_str(&format!(" ({})", list.join(", ")));
        }
        name
    }

    /// Whether the window may list it at all: USB, and not the disk Windows runs from.
    pub fn is_listable(&self) -> bool {
        self.bus == Bus::Usb && !self.holds_windows
    }
}

/// Whether a listed disk can be picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// It can be picked.
    Pickable,
    /// It reports itself as a fixed disk, as external drives do: shown, not pickable, so a backup drive is never
    /// offered for wiping.
    Fixed,
    /// It is smaller than the image (sizes in bytes): shown, not pickable.
    TooSmall {
        /// The image's size.
        need: u64,
        /// The disk's size.
        have: u64,
    },
}

impl Listing {
    /// Why it can't be picked, in plain words (`None` when it can).
    pub fn reason(&self) -> Option<String> {
        match *self {
            Self::Pickable => None,
            Self::Fixed => Some(
                "Not offered: Windows reports it as a fixed disk, as it does external drives, and Slipway never \
                 writes one, so a backup drive is never erased by mistake."
                    .to_string(),
            ),
            Self::TooSmall { need, have } => Some(format!(
                "Too small: it has {} and the image needs {}.",
                precise_gb(have),
                precise_gb(need)
            )),
        }
    }
}

/// A disk the window lists, and whether it can be picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The disk.
    pub disk: DiskInfo,
    /// Whether it can be picked.
    pub listing: Listing,
}

impl Listed {
    /// Whether it can be picked.
    pub fn pickable(&self) -> bool {
        self.listing == Listing::Pickable
    }
}

/// The disks the window lists, by disk number: USB only, never the Windows disk. A disk that is not removable media is
/// [`Listing::Fixed`]; with the image's size known, a smaller disk is [`Listing::TooSmall`].
pub fn listed(disks: &[DiskInfo], image_size: Option<u64>) -> Vec<Listed> {
    let mut out: Vec<Listed> = disks
        .iter()
        .filter(|disk| disk.is_listable())
        .map(|disk| Listed {
            disk: disk.clone(),
            listing: match image_size {
                _ if !disk.removable => Listing::Fixed,
                Some(need) if disk.size_bytes < need => Listing::TooSmall {
                    need,
                    have: disk.size_bytes,
                },
                _ => Listing::Pickable,
            },
        })
        .collect();
    out.sort_by_key(|entry| entry.disk.number);
    out
}

const GB: u64 = 1_000_000_000;
const MB: u64 = 1_000_000;

/// A size as a shop label, in decimal units as Windows' shop labels are: "512 MB", "7.8 GB", "32 GB", "1.0 TB".
pub fn size_label(bytes: u64) -> String {
    if bytes < GB {
        format!("{} MB", rounded_div(bytes, MB))
    } else if bytes < 10 * GB {
        tenths(bytes, GB, "GB")
    } else if bytes < 1000 * GB {
        format!("{} GB", rounded_div(bytes, GB))
    } else {
        tenths(bytes, 1000 * GB, "TB")
    }
}

/// A size in gigabytes with one decimal, for a comparison a person reads: "8.0 GB", "9.1 GB".
pub fn precise_gb(bytes: u64) -> String {
    tenths(bytes, GB, "GB")
}

fn rounded_div(value: u64, unit: u64) -> u64 {
    (u128::from(value) + u128::from(unit / 2))
        .checked_div(u128::from(unit))
        .and_then(|v| u64::try_from(v).ok())
        .unwrap_or(u64::MAX)
}

fn tenths(bytes: u64, unit: u64, name: &str) -> String {
    let t = rounded_div(bytes, unit / 10);
    format!("{}.{} {name}", t / 10, t % 10)
}

#[cfg(test)]
#[path = "tests/devices.rs"]
pub(crate) mod tests;
