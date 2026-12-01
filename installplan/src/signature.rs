// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **What lies on a disk that has no partition table** (AUD-2026-11-15-145). A disk is "empty" only when nothing here is found:
//! a file system or container written straight on the disk keeps nothing in its first sectors (ext4's superblock is at 1 KiB,
//! btrfs's at 64 KiB, an md array's at 4 KiB or at the end), so zeros there prove nothing. Anything found makes the disk
//! "unrecognized", which carries the erase warning. Reads only.

use alloc::vec;

use rb_block::BlockDevice;

/// One signature: its name, where it is (bytes from the start, or from the end when `from_end`), and the bytes.
struct Mark {
    name: &'static str,
    at: u64,
    from_end: bool,
    bytes: &'static [u8],
}

const fn start(name: &'static str, at: u64, bytes: &'static [u8]) -> Mark {
    Mark {
        name,
        at,
        from_end: false,
        bytes,
    }
}

/// The signatures looked for, at the start of the disk.
const MARKS: [Mark; 12] = [
    start("an ext2, ext3 or ext4 file system", 1080, &[0x53, 0xef]),
    start("a btrfs file system", 65536 + 64, b"_BHRfS_M"),
    start("an XFS file system", 0, b"XFSB"),
    start("an NTFS file system", 3, b"NTFS    "),
    start("an exFAT file system", 3, b"EXFAT   "),
    start("a FAT file system", 82, b"FAT32   "),
    start("a LUKS encrypted volume", 0, b"LUKS\xba\xbe"),
    start("an LVM physical volume", 512 + 24, b"LVM2 001"),
    start(
        "a software RAID member (md 1.1)",
        0,
        &[0xfc, 0x4e, 0x2b, 0xa9],
    ),
    start(
        "a software RAID member (md 1.2)",
        4096,
        &[0xfc, 0x4e, 0x2b, 0xa9],
    ),
    start("an F2FS file system", 1024, &[0x10, 0x20, 0xf5, 0xf2]),
    start("Linux swap", 4096 - 10, b"SWAPSPACE2"),
];

/// A ZFS label's first uberblock (128 KiB into the label at the start of the disk): its magic, little-endian.
const ZFS: Mark = start(
    "a ZFS pool member",
    128 * 1024,
    &[0x0c, 0xb1, 0xba, 0x00, 0, 0, 0, 0],
);
/// An ISO 9660 image written straight on the disk.
const ISO: Mark = start("an ISO 9660 image", 32769, b"CD001");

/// The md 0.90 and 1.0 superblocks, which sit at the end of the disk (their offset depends on the size: [`md_end_offsets`]).
const MD_MAGIC: [u8; 4] = [0xfc, 0x4e, 0x2b, 0xa9];

/// Where the md 0.90 superblock (64 KiB aligned, the last 64 KiB) and the md 1.0 superblock (8 KiB from the end, 4 KiB aligned)
/// start on a disk of `bytes`.
pub fn md_end_offsets(bytes: u64) -> [Option<u64>; 2] {
    let v090 = (bytes & !0xffff).checked_sub(0x10000);
    let v10 = bytes.checked_sub(8192).map(|b| b & !0xfff);
    [v090, v10]
}

fn read_at(dev: &mut dyn BlockDevice, offset: u64, len: usize) -> Option<vec::Vec<u8>> {
    let ss = u64::from(dev.sector_size());
    let first = offset / ss;
    let last = (offset + len as u64).div_ceil(ss);
    if last > dev.sector_count() || ss == 0 {
        return None;
    }
    let mut buf = vec![0u8; usize::try_from((last - first) * ss).ok()?];
    dev.read(first, &mut buf).ok()?;
    let at = usize::try_from(offset - first * ss).ok()?;
    buf.get(at..at + len).map(<[u8]>::to_vec)
}

fn holds(dev: &mut dyn BlockDevice, mark: &Mark) -> bool {
    let at = if mark.from_end {
        let bytes = dev.sector_count() * u64::from(dev.sector_size());
        match bytes.checked_sub(mark.at) {
            Some(at) => at,
            None => return false,
        }
    } else {
        mark.at
    };
    read_at(dev, at, mark.bytes.len()).is_some_and(|b| b == mark.bytes)
}

/// What is written straight on `dev`, if anything this knows is: its name for a person (`an ext2, ext3 or ext4 file system`).
pub fn found(dev: &mut dyn BlockDevice) -> Option<&'static str> {
    if let Some(mark) = MARKS.iter().chain([&ZFS, &ISO]).find(|m| holds(dev, m)) {
        return Some(mark.name);
    }
    let bytes = dev.sector_count() * u64::from(dev.sector_size());
    let md_at_end = md_end_offsets(bytes)
        .into_iter()
        .flatten()
        .any(|at| read_at(dev, at, 4).is_some_and(|b| b == MD_MAGIC));
    md_at_end.then_some("a software RAID member (md 0.90 or 1.0)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_md_superblocks_at_the_end_are_where_linux_puts_them() {
        // 1 GiB: the 0.90 superblock in the last 64 KiB, the 1.0 one 8 KiB from the end.
        let gib = 1u64 << 30;
        assert_eq!(md_end_offsets(gib), [Some(gib - 65536), Some(gib - 8192)]);
        // An odd size is rounded down first.
        assert_eq!(
            md_end_offsets(gib + 1000),
            [Some(gib - 65536), Some(gib - 8192)]
        );
        assert_eq!(md_end_offsets(100), [None, None]);
    }
}
