// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The partition type GUIDs the planner knows, in their on-disk byte order, and the seam that
//! hands out new unique GUIDs (the planner itself never draws randomness, so plans are
//! reproducible).

use rb_block::Guid;

const fn hex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        // invariant: only called on the literals below, so a typo stops the build, not a run.
        _ => panic!("invariant: a GUID literal has only hex digits"),
    }
}

/// A GUID from its usual text form (`C12A7328-F81F-11D2-BA4B-00A0C93EC93B`) to the bytes as they lie
/// on a disk (the first three fields little-endian). For constants: a bad literal is a build error.
pub const fn guid(text: &str) -> Guid {
    let t = text.as_bytes();
    // invariant: the literals are 36 characters; anything else fails the build.
    assert!(t.len() == 36, "invariant: a GUID literal is 36 characters");
    let mut digits = [0u8; 16];
    let (mut at, mut n) = (0, 0);
    while at < 36 {
        if t[at] == b'-' {
            at += 1;
            continue;
        }
        digits[n] = hex(t[at]) << 4 | hex(t[at + 1]);
        n += 1;
        at += 2;
    }
    [
        digits[3], digits[2], digits[1], digits[0], digits[5], digits[4], digits[7], digits[6],
        digits[8], digits[9], digits[10], digits[11], digits[12], digits[13], digits[14],
        digits[15],
    ]
}

/// The same, for text that is not a literal: `None` unless it is exactly 36 characters in the
/// 8-4-4-4-12 form with hex digits (either case).
pub fn try_guid(text: &str) -> Option<Guid> {
    let t = text.as_bytes();
    let dashes = [8, 13, 18, 23];
    if t.len() != 36
        || !t.iter().enumerate().all(|(i, b)| {
            if dashes.contains(&i) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    Some(guid(text))
}

/// A GUID's usual text form, lower case, from the bytes as they lie on a disk.
pub fn guid_text(g: &Guid) -> alloc::string::String {
    alloc::format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g[3],
        g[2],
        g[1],
        g[0],
        g[5],
        g[4],
        g[7],
        g[6],
        g[8],
        g[9],
        g[10],
        g[11],
        g[12],
        g[13],
        g[14],
        g[15]
    )
}

/// EFI System Partition.
pub const ESP: Guid = guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
/// Microsoft basic data (NTFS, exFAT, FAT data).
pub const MS_BASIC_DATA: Guid = guid("EBD0A0A2-B9E5-4433-87C0-68B6B72699C7");
/// Microsoft reserved.
pub const MS_RESERVED: Guid = guid("E3C9E316-0B5C-4DB8-817D-F92DF00215AE");
/// Windows recovery environment.
pub const WIN_RECOVERY: Guid = guid("DE94BBA4-06D1-4D40-A16A-BFD50179D6AC");
/// Linux filesystem data (ext4, btrfs, xfs, ...).
pub const LINUX_FS: Guid = guid("0FC63DAF-8483-4772-8E79-3D69D8477DE4");
/// Linux swap.
pub const LINUX_SWAP: Guid = guid("0657FD6D-A4AB-43C4-84E5-0933C84B4F4F");
/// The other Linux partition types (AUD-2026-11-15-161): an LVM physical volume, LUKS, software RAID, `/home`, `/srv`, `/var`,
/// `/var/tmp`, the x86-64 and x86 roots and `/usr`, the Discoverable Partitions' and the old "Linux reserved". Each is Linux,
/// protected like [`LINUX_FS`], never "unknown data".
pub const LINUX_OTHER_TYPES: [Guid; 12] = [
    guid("E6D6D379-F507-44C2-A23C-238F2A3DF928"),
    guid("CA7D7CCB-63ED-4C53-861C-1742536059CC"),
    guid("A19D880F-05FC-4D3B-A006-743F0F84911E"),
    guid("933AC7E1-2EB4-4F13-B844-0E14E2AEF915"),
    guid("3B8F8425-20E0-4F3B-907F-1A25A76F98E8"),
    guid("4D21B016-B534-45C2-A9FB-5C16E091FD2D"),
    guid("7EC6F557-3BC5-4ACA-B293-16EF5DF639D1"),
    guid("4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709"),
    guid("44479540-F297-41B2-9AF7-D131D5F0458A"),
    guid("8484680C-9521-48C6-9C11-B0720656F69E"),
    guid("75250D76-8CC6-458E-BD66-BD47CC81A812"),
    guid("8DA63339-0007-60C0-C436-083AC8230908"),
];

/// Rusty Bucket's data partition (BucketFS). Proposed in the I-1 report; no other page fixes one.
pub const RB_DATA: Guid = guid("6A1D9B3E-52B0-4F7A-8C1D-7E4B9F2A6C10");

/// The GPT name of Rusty Bucket's EFI partition.
pub const RB_EFI_NAME: &str = "RB-EFI";
/// The GPT name of Rusty Bucket's data partition (the kernel's write allow-list name).
pub const RB_DATA_NAME: &str = "RB-DATA";

/// Where new unique GUIDs come from. The installer gives the real random source; tests give a
/// counter, so a plan is the same every run.
pub trait GuidSource {
    /// A GUID never handed out before.
    fn next_guid(&mut self) -> Guid;
}

/// A counting source for tests and golden plans.
#[derive(Debug, Clone, Default)]
pub struct Counter(pub u64);

impl GuidSource for Counter {
    fn next_guid(&mut self) -> Guid {
        self.0 += 1;
        let mut g = [0xc0u8; 16];
        g[8..].copy_from_slice(&self.0.to_be_bytes());
        g
    }
}
