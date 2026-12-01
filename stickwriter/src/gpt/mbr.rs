// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The hybrid MBR, checked** (read-only). The image builder writes it (`xtask/src/image/hybrid.rs`): entry 1 protective
//! (`0xEE`, not bootable, from block 1 to the block before the ESP), entry 2 the EFI System Partition (`0xEF`, active). It
//! describes only the disk's start, so the writer copies it unchanged; this checks it still agrees with the GPT.

use rb_block::Table;

/// The protective entry's type.
pub const TYPE_GPT: u8 = 0xEE;
/// The EFI System Partition's MBR type.
pub const TYPE_ESP: u8 = 0xEF;

/// One of the MBR's four entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbrEntry {
    /// The boot indicator (`0x80` active, `0x00` not).
    pub status: u8,
    /// The partition type (`0` for an empty entry).
    pub kind: u8,
    /// The first block.
    pub first: u64,
    /// How many blocks.
    pub count: u64,
}

/// Whether `sector0` ends with the `55 AA` boot signature.
pub fn has_signature(sector0: &[u8]) -> bool {
    sector0.len() >= 512 && sector0[510] == 0x55 && sector0[511] == 0xAA
}

/// The four entries of the MBR in `sector0` (at least 512 bytes).
pub fn entries(sector0: &[u8]) -> [MbrEntry; 4] {
    core::array::from_fn(|i| {
        let e = &sector0[446 + 16 * i..462 + 16 * i];
        let word =
            |at: usize| u64::from(u32::from_le_bytes([e[at], e[at + 1], e[at + 2], e[at + 3]]));
        MbrEntry {
            status: e[0],
            kind: e[4],
            first: word(8),
            count: word(12),
        }
    })
}

/// Every problem with the MBR in `sector0` of a disk of `total` blocks whose GPT is `table` (if one could be read), as
/// sentences for a person. Empty when the MBR is a good hybrid (or plain protective) MBR for that table.
pub fn check(sector0: &[u8], table: Option<&Table>, total: u64) -> Vec<String> {
    if !has_signature(sector0) {
        return vec![
            "The MBR has no boot signature (55 AA), so firmware sees no partition table at all."
                .into(),
        ];
    }
    let mut problems = Vec::new();
    let list = entries(sector0);
    match list.iter().find(|e| e.kind == TYPE_GPT && e.first == 1) {
        None => problems.push(
            "The MBR has no protective entry (type 0xEE) starting at block 1, so UEFI firmware ignores the GPT.".into(),
        ),
        Some(e) if e.status != 0 => problems.push(
            "The MBR's protective entry is marked bootable, so some UEFI firmware ignores the GPT.".into(),
        ),
        Some(_) => {}
    }
    for (i, e) in list.iter().enumerate().filter(|(_, e)| e.kind != 0) {
        let n = i + 1;
        if e.first + e.count > total {
            problems.push(format!(
                "MBR entry {n} runs past the end of the disk (to block {}, and the disk has {total}).",
                e.first + e.count - 1
            ));
        }
        if e.kind == TYPE_GPT {
            continue;
        }
        let Some(table) = table else { continue };
        let same = |p: &rb_block::Partition| p.first == e.first && p.sectors() == e.count;
        if e.kind == TYPE_ESP && !table.get(1).is_some_and(same) {
            problems.push(format!(
                "MBR entry {n} (the EFI System Partition) does not cover exactly GPT partition 1."
            ));
        } else if !table.partitions.iter().any(same) {
            problems.push(format!(
                "MBR entry {n} (type 0x{:02X}) covers blocks {} to {}, which is no GPT partition's exact range.",
                e.kind,
                e.first,
                e.first + e.count.max(1) - 1
            ));
        }
    }
    problems
}
