// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared helpers for the disk-writing tests: a small stick image built in memory the way the image builder lays it out
//! (the installer's GPT at both ends, the hybrid MBR of `xtask/src/image/hybrid.rs`, seeded random contents), and a judge
//! of what a power cut left on a stick.

#![allow(dead_code)]

use installplan::gptwrite::{self, Entry};
use rb_block::Table;
use stickwriter::fake::FakeDisk;
use stickwriter::gpt::adapter::DiskDevice;
use stickwriter::gpt::mbr;

/// Bytes per sector.
pub const SS: usize = 512;

/// A deterministic random source (xorshift64); the seed is printed by whoever picks it.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn fill(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(8) {
            let v = self.next().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
}

/// A test image and the table read back from it.
#[derive(Clone)]
pub struct Img {
    pub bytes: Vec<u8>,
    pub table: Table,
}

impl Img {
    pub fn sectors(&self) -> u64 {
        (self.bytes.len() / SS) as u64
    }
    pub fn sector0(&self) -> &[u8] {
        &self.bytes[..SS]
    }
}

fn chs(lba: u64) -> [u8; 3] {
    let cylinder = lba / (255 * 63);
    if cylinder > 1023 {
        return [0xFE, 0xFF, 0xFF];
    }
    let (head, sector) = ((lba / 63) % 255, lba % 63 + 1);
    [
        head as u8,
        (sector as u8) | (((cylinder >> 2) & 0xC0) as u8),
        cylinder as u8,
    ]
}

fn mbr_entry(m: &mut [u8], at: usize, (status, kind): (u8, u8), first: u64, count: u64) {
    let e = &mut m[at..at + 16];
    e[0] = status;
    e[1..4].copy_from_slice(&chs(first));
    e[4] = kind;
    e[5..8].copy_from_slice(&chs(first + count - 1));
    e[8..12].copy_from_slice(&(first as u32).to_le_bytes());
    e[12..16].copy_from_slice(&(count as u32).to_le_bytes());
}

/// The hybrid MBR for an ESP at `esp_first..=esp_last`, laid out as `xtask/src/image/hybrid.rs` does.
pub fn hybrid_mbr(esp_first: u64, esp_last: u64) -> Vec<u8> {
    let mut m = vec![0u8; SS];
    m[..5].copy_from_slice(&[0xCD, 0x18, 0xF4, 0xEB, 0xFD]);
    m[440..444].copy_from_slice(&[0xA1, 0xB2, 0xC3, 0xD4]);
    mbr_entry(&mut m, 446, (0, 0xEE), 1, esp_first - 1);
    mbr_entry(
        &mut m,
        462,
        (0x80, 0xEF),
        esp_first,
        esp_last - esp_first + 1,
    );
    m[510] = 0x55;
    m[511] = 0xAA;
    m
}

/// Writes the table for a disk of `bytes.len() / 512` sectors at both ends of `bytes`.
pub fn put_table(bytes: &mut [u8], disk_guid: &[u8; 16], entries: &[Entry]) {
    let total = (bytes.len() / SS) as u64;
    let t = gptwrite::build(SS as u32, total, disk_guid, entries).expect("the table fits");
    let at = |lba: u64| lba as usize * SS;
    bytes[at(1)..at(2)].copy_from_slice(&t.primary_header);
    bytes[at(2)..at(2) + t.primary_entries.len()].copy_from_slice(&t.primary_entries);
    let b = at(t.backup_entries_lba);
    bytes[b..b + t.entries.len()].copy_from_slice(&t.entries);
    bytes[at(total - 1)..].copy_from_slice(&t.backup_header);
}

fn entry(slot: u32, seed: u64, (first, last): (u64, u64), name: &str) -> Entry {
    let mut r = Rng((seed ^ (u64::from(slot) << 32)) | 1);
    let mut guid = [0u8; 16];
    r.fill(&mut guid);
    let type_guid = if slot == 1 {
        rb_block::gpt::guid_from_text("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
    } else {
        rb_block::gpt::guid_from_text("0fc63daf-8483-4772-8e79-3d69d8477de4")
    };
    Entry {
        slot,
        type_guid,
        guid,
        first,
        last,
        attributes: if slot == 1 { 0 } else { 1 << 60 },
        name: name.into(),
    }
}

/// An image of `sectors` sectors: the ESP (slot 1) at `esp`, a second partition (slot 2) from the sector after it to the
/// last usable one, every sector between the tables filled from `seed`.
pub fn image(seed: u64, sectors: u64, esp: (u64, u64)) -> Img {
    let mut bytes = vec![0u8; sectors as usize * SS];
    let mut r = Rng(seed | 1);
    r.fill(&mut bytes[34 * SS..(sectors as usize - 33) * SS]);
    let entries = [
        entry(1, seed, esp, "EFI System"),
        entry(2, seed, (esp.1 + 1, sectors - 34), "RB-ROOT"),
    ];
    let mut disk_guid = [0u8; 16];
    r.fill(&mut disk_guid);
    put_table(&mut bytes, &disk_guid, &entries);
    bytes[..SS].copy_from_slice(&hybrid_mbr(esp.0, esp.1));
    let table = read_tables(&bytes).0.expect("the test image's table reads");
    Img { bytes, table }
}

/// The new image of most tests: 3 MiB, the ESP at 1 MiB.
pub fn new_image() -> Img {
    image(0x5EED_0001, 6144, (2048, 4095))
}

/// An older stick's image: 2.5 MiB, other GUIDs and other contents.
pub fn old_image() -> Img {
    image(0x001D_0002, 5120, (2048, 3071))
}

/// The primary and backup tables of a disk holding `bytes`, as the block layer reads them.
pub fn read_tables(bytes: &[u8]) -> (Option<Table>, Option<Table>) {
    let mut disk = FakeDisk::from_bytes(SS as u32, bytes.to_vec());
    let mut dev = DiskDevice::new(&mut disk);
    (
        Table::read(&mut dev).ok(),
        Table::read_backup(&mut dev).ok(),
    )
}

/// Whether `table` on `bytes` describes `img` entirely: the same disk GUID and partitions, each partition's bytes equal.
pub fn describes(bytes: &[u8], table: &Table, img: &Img) -> bool {
    table.disk_guid == img.table.disk_guid
        && table.partitions == img.table.partitions
        && table.partitions.iter().all(|p| {
            let r = p.first as usize * SS..(p.last as usize + 1) * SS;
            bytes.get(r.clone()) == img.bytes.get(r)
        })
}

/// What a cut left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// No MBR signature and no valid table: plainly blank.
    Blank,
    /// No MBR signature, so firmware and Windows see no table; any valid table there describes a whole image.
    Unsigned,
    /// An MBR with its protective entry and a valid table describing a whole image: it boots that image.
    Boots,
}

/// Judges `bytes` after a cut: every valid table must describe one of `images` entirely, and an MBR signature must come
/// with a protective entry, a valid table and that image's MBR.
pub fn judge(bytes: &[u8], images: &[&Img]) -> Result<Left, String> {
    let (primary, backup) = read_tables(bytes);
    let mut whose = None;
    for (name, t) in [("primary", &primary), ("backup", &backup)] {
        let Some(t) = t else { continue };
        let Some(img) = images.iter().find(|img| describes(bytes, t, img)) else {
            return Err(format!(
                "a valid {name} table describes neither image entirely"
            ));
        };
        whose = Some(*img);
    }
    let sector0 = &bytes[..SS];
    if !mbr::has_signature(sector0) {
        return Ok(if whose.is_some() {
            Left::Unsigned
        } else {
            Left::Blank
        });
    }
    let protective = mbr::entries(sector0)
        .iter()
        .any(|e| e.kind == 0xEE && e.first == 1);
    match whose {
        Some(img) if protective && sector0 == img.sector0() => Ok(Left::Boots),
        Some(_) => Err("the MBR does not belong to the image the table describes".into()),
        None => Err("an MBR signature with no valid table".into()),
    }
}

/// A fresh disk of `sectors` sectors holding `img` written by the stick writer.
pub fn stick_with(img: &Img, sectors: u64) -> FakeDisk {
    let mut disk = FakeDisk::new(SS as u32, sectors);
    write(&mut disk, img).expect("the older stick is written");
    FakeDisk::from_bytes(SS as u32, disk.durable_bytes().to_vec())
}

/// Writes `img` with 64 KiB chunks, no progress, no cancel.
pub fn write(disk: &mut FakeDisk, img: &Img) -> Result<(), stickwriter::write::WriteError> {
    let options = stickwriter::write::WriteOptions {
        chunk_bytes: 64 << 10,
        identity: None,
    };
    stickwriter::write::write_image(
        disk,
        &mut img.bytes.as_slice(),
        &options,
        &mut |_| {},
        &|| false,
    )
}
