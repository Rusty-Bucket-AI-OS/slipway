// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The GPT header fields the block layer keeps to itself**: where the other header is, the usable range and where the
//! entries lie. Read-only, and only from a header the block layer has already validated (signature, CRC, place), so this
//! parses fields and checks nothing.

use rb_block::Guid;

/// The fields of a 92-byte GPT header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Where the other copy's header is.
    pub alternate_lba: u64,
    /// The first sector a partition may use.
    pub first_usable: u64,
    /// The last sector a partition may use.
    pub last_usable: u64,
    /// The disk's GUID.
    pub disk_guid: Guid,
    /// Where the entry array starts.
    pub entries_lba: u64,
    /// How many entries the array has.
    pub count: u32,
    /// Bytes per entry.
    pub entry_size: u32,
}

fn le64(b: &[u8], at: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(v)
}

fn le32(b: &[u8], at: usize) -> u32 {
    let mut v = [0u8; 4];
    v.copy_from_slice(&b[at..at + 4]);
    u32::from_le_bytes(v)
}

/// The fields of the header in `sector`, or `None` if it is shorter than a header or has no `EFI PART` signature.
pub fn parse(sector: &[u8]) -> Option<Header> {
    if sector.len() < 92 || &sector[0..8] != b"EFI PART" {
        return None;
    }
    let mut disk_guid = [0u8; 16];
    disk_guid.copy_from_slice(&sector[56..72]);
    Some(Header {
        alternate_lba: le64(sector, 32),
        first_usable: le64(sector, 40),
        last_usable: le64(sector, 48),
        disk_guid,
        entries_lba: le64(sector, 72),
        count: le32(sector, 80),
        entry_size: le32(sector, 84),
    })
}

impl Header {
    /// Sectors the entry array takes, for `sector_size`-byte sectors.
    pub fn entry_sectors(&self, sector_size: u32) -> u64 {
        (u64::from(self.count) * u64::from(self.entry_size)).div_ceil(u64::from(sector_size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_installers_header_back() {
        let disk = [7u8; 16];
        let t = installplan::gptwrite::build(512, 10_000, &disk, &[]).expect("fits");
        let h = parse(&t.backup_header).expect("a header");
        assert_eq!(h.alternate_lba, 1);
        assert_eq!((h.first_usable, h.last_usable), (34, 10_000 - 34));
        assert_eq!(h.disk_guid, disk);
        assert_eq!(h.entries_lba, 10_000 - 33);
        assert_eq!(h.entry_sectors(512), 32);
        assert!(parse(&[0u8; 512]).is_none());
        assert!(parse(&t.backup_header[..91]).is_none());
    }
}
