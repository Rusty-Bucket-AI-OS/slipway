// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Another system's boot partition** (decision 565, item 4): an EFI System partition or a Linux `/boot` that is not the running
//! system's own mounts **read-only by default**, with *Make writable* offered. The running system's own boot partition is kept for its
//! own writer (the block layer's kept list, by the boot GUID Limine reports), so it never reaches this rule.
//!
//! **How it is recognized**, pure so every case runs on the host:
//!
//! - **An EFI System partition** by its type alone: the GPT type `C12A7328-F81F-11D2-BA4B-00A0C93EC93B`, or the MBR type byte `0xEF`.
//! - **A Linux `/boot`** by its type and its contents, the rule the installer's other-`/boot` finder uses (`installer::real::otherboot`,
//!   `bootsetup::grub::PLACES`): a Linux file system partition (GPT `0FC63DAF-8483-4772-8E79-3D69D8477DE4`, or the MBR type byte `0x83`)
//!   that holds a generated GRUB configuration at its own top (`/grub2/grub.cfg`, Fedora's, or `/grub/grub.cfg`, Debian's and Ubuntu's:
//!   what the other system sees as `/boot/grub2/grub.cfg`). A root file system with `/boot` inside it is a whole system, not a boot
//!   partition, and mounts like any other volume. The systemd **extended boot loader partition** (XBOOTLDR,
//!   `BC13C2FF-59E6-4262-A352-B275FD6F7172`) is a `/boot` by its type alone.

use crate::gpt::{Guid, guid_from_text};
use crate::lab::EFI_SYSTEM;

/// The Linux file system data partition type (`0FC63DAF-8483-4772-8E79-3D69D8477DE4`), as its bytes lie on the disk.
pub const LINUX_FS: Guid = guid_from_text("0fc63daf-8483-4772-8e79-3d69d8477de4");

/// The extended boot loader partition type (XBOOTLDR, `BC13C2FF-59E6-4262-A352-B275FD6F7172`).
pub const XBOOTLDR: Guid = guid_from_text("bc13c2ff-59e6-4262-a352-b275fd6f7172");

/// The MBR type byte of an EFI System partition.
pub const MBR_ESP: u8 = 0xef;

/// The MBR type byte of a Linux partition.
pub const MBR_LINUX: u8 = 0x83;

/// Where a generated GRUB configuration sits at the top of a Linux `/boot` (the installer's `PLACES`, seen from the partition itself).
pub const GRUB_FILES: [&str; 2] = ["/grub2/grub.cfg", "/grub/grub.cfg"];

/// Which kind of boot partition a partition is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootKind {
    /// An EFI System partition.
    Esp,
    /// A Linux `/boot`.
    LinuxBoot,
}

impl BootKind {
    /// The words for the person: what the partition is.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Esp => "another system's EFI partition",
            Self::LinuxBoot => "another system's boot partition",
        }
    }
}

/// What the partition's type alone says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByType {
    /// A boot partition, whatever it holds.
    Boot(BootKind),
    /// A Linux partition: a `/boot` only if it holds a GRUB configuration at its top ([`GRUB_FILES`]).
    MaybeLinuxBoot,
    /// Not a boot partition.
    No,
}

/// The MBR type byte, when `type_guid` is an MBR partition's (the type byte first, the rest zero).
fn mbr_type(type_guid: &Guid) -> Option<u8> {
    (type_guid[0] != 0 && type_guid[1..].iter().all(|&b| b == 0)).then_some(type_guid[0])
}

/// What the partition type `type_guid` (for an MBR partition, the type byte first and the rest zero) says.
pub fn by_type(type_guid: &Guid) -> ByType {
    if *type_guid == EFI_SYSTEM || mbr_type(type_guid) == Some(MBR_ESP) {
        return ByType::Boot(BootKind::Esp);
    }
    if *type_guid == XBOOTLDR {
        return ByType::Boot(BootKind::LinuxBoot);
    }
    if *type_guid == LINUX_FS || mbr_type(type_guid) == Some(MBR_LINUX) {
        return ByType::MaybeLinuxBoot;
    }
    ByType::No
}

/// Whether a partition of type `type_guid` is **another system's** boot partition, and which kind. `own`: it is the running system's
/// (its boot partition, or one it keeps), which is never another's. `has(path)` says whether the volume holds `path` at its top; it is
/// asked only for a Linux partition, so a FAT stick or an ESP is never opened for it.
pub fn other_systems(
    type_guid: &Guid,
    own: bool,
    has: &mut dyn FnMut(&str) -> bool,
) -> Option<BootKind> {
    if own {
        return None;
    }
    match by_type(type_guid) {
        ByType::Boot(kind) => Some(kind),
        ByType::MaybeLinuxBoot => GRUB_FILES
            .iter()
            .any(|path| has(path))
            .then_some(BootKind::LinuxBoot),
        ByType::No => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mbr(byte: u8) -> Guid {
        let mut g = [0u8; 16];
        g[0] = byte;
        g
    }

    fn never(_: &str) -> bool {
        panic!("the contents are asked only for a Linux partition")
    }

    #[test]
    fn an_esp_is_another_systems_by_its_type_alone_and_its_contents_are_never_read() {
        assert_eq!(
            other_systems(&EFI_SYSTEM, false, &mut never),
            Some(BootKind::Esp)
        );
        assert_eq!(
            other_systems(&mbr(MBR_ESP), false, &mut never),
            Some(BootKind::Esp)
        );
        assert_eq!(
            other_systems(&XBOOTLDR, false, &mut never),
            Some(BootKind::LinuxBoot)
        );
    }

    #[test]
    fn the_running_systems_own_boot_partition_is_never_another_systems() {
        assert_eq!(other_systems(&EFI_SYSTEM, true, &mut never), None);
        assert_eq!(other_systems(&LINUX_FS, true, &mut never), None);
    }

    #[test]
    fn a_linux_partition_is_a_boot_partition_only_with_grub_at_its_top() {
        for grub in GRUB_FILES {
            let mut has = |p: &str| p == grub;
            assert_eq!(
                other_systems(&LINUX_FS, false, &mut has),
                Some(BootKind::LinuxBoot),
                "{grub}"
            );
            let mut has = |p: &str| p == grub;
            assert_eq!(
                other_systems(&mbr(MBR_LINUX), false, &mut has),
                Some(BootKind::LinuxBoot),
                "{grub}"
            );
        }
        // A root file system (its GRUB is under /boot, not at the top) and a data partition are ordinary volumes.
        let mut root = |p: &str| p == "/boot/grub2/grub.cfg";
        assert_eq!(other_systems(&LINUX_FS, false, &mut root), None);
        assert_eq!(other_systems(&LINUX_FS, false, &mut |_| false), None);
    }

    #[test]
    fn other_types_are_not_boot_partitions() {
        let home = guid_from_text("933ac7e1-2eb4-4f13-b844-0e14e2aef915");
        assert_eq!(other_systems(&home, false, &mut never), None);
        assert_eq!(
            other_systems(&mbr(0x07), false, &mut never),
            None,
            "NTFS on MBR"
        );
        assert_eq!(
            other_systems(&mbr(0x0c), false, &mut never),
            None,
            "FAT32 on MBR"
        );
        assert_eq!(other_systems(&[0u8; 16], false, &mut never), None, "unused");
        // (A GPT type whose first byte is 0xEF and the rest is not zero is not the MBR byte.)
        let mut near = [0u8; 16];
        near[0] = MBR_ESP;
        near[15] = 1;
        assert_eq!(by_type(&near), ByType::No);
        assert!(!BootKind::Esp.words().is_empty() && !BootKind::LinuxBoot.words().is_empty());
    }
}
