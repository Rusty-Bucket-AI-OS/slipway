// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The image's table for the stick's real size** (what `sgdisk -e` does): every entry (slot, type, sectors, attributes,
//! name), rebuilt by the installer's table builder for a disk of `total` sectors, so the backup lies at the stick's last
//! sectors and both headers' checksums are new. With a seed, the disk and every partition get **the stick's own GUIDs**
//! (what `sgdisk -G` does, AUD-2026-11-15-191); without one they stay the image's.

use installplan::gptwrite::{self, Entry, TableImage};
use rb_block::Table;

use super::identity;

/// The table `table` (read from the image) laid out for a disk of `total` sectors of `sector_size` bytes, with the GUIDs made
/// from `seed` when there is one. `None` when the disk is too small for it: a partition would reach into the backup table.
pub fn relocate(
    table: &Table,
    sector_size: u32,
    total: u64,
    seed: Option<&[u8; 32]>,
) -> Option<TableImage> {
    relocate_keeping(table, (sector_size, total), seed, &[])
}

/// [`relocate`], with `kept` entries of the stick's own added as they are (AUD-2026-11-15-195: an appliance stick's data partition,
/// which lies past the image's body and keeps its slot, GUID and sectors). `None` when anything does not fit.
pub fn relocate_keeping(
    table: &Table,
    (sector_size, total): (u32, u64),
    seed: Option<&[u8; 32]>,
    kept: &[Entry],
) -> Option<TableImage> {
    let mut entries: Vec<Entry> = table
        .partitions
        .iter()
        .map(|p| Entry {
            slot: p.index,
            type_guid: p.type_guid,
            guid: seed.map_or(p.guid, |s| identity::guid(s, p.index)),
            first: p.first,
            last: p.last,
            attributes: p.attributes,
            name: p.name.clone(),
        })
        .collect();
    entries.extend_from_slice(kept);
    let disk_guid = seed.map_or(table.disk_guid, |s| identity::guid(s, 0));
    let image = gptwrite::build(sector_size, total, &disk_guid, &entries)?;
    let last_usable = total - 2 - gptwrite::table_sectors(sector_size);
    let first_usable = 2 + gptwrite::table_sectors(sector_size);
    let fits = entries
        .iter()
        .all(|e| e.first >= first_usable && e.last <= last_usable);
    fits.then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(last: u64) -> Table {
        Table {
            disk_guid: [9; 16],
            partitions: vec![rb_block::Partition {
                index: 3,
                type_guid: [1; 16],
                guid: [2; 16],
                first: 2048,
                last,
                attributes: 1 << 63,
                name: "RB-ROOT".into(),
            }],
            kind: rb_block::TableKind::Gpt,
        }
    }

    #[test]
    fn the_entries_are_kept_and_the_backup_moves_to_the_end() {
        let t = relocate(&table(4095), 512, 100_000, None).expect("fits");
        assert_eq!(t.backup_entries_lba, 100_000 - 33);
        let mut disk = rb_block::MemDisk::new(512, 100_000);
        use rb_block::BlockDevice;
        disk.write(1, &t.primary_header).expect("write");
        disk.write(2, &t.primary_entries).expect("write");
        disk.write(t.backup_entries_lba, &t.entries).expect("write");
        disk.write(100_000 - 1, &t.backup_header).expect("write");
        let primary = Table::read(&mut disk).expect("primary");
        let backup = Table::read_backup(&mut disk).expect("backup");
        assert_eq!(primary.partitions, table(4095).partitions);
        assert_eq!(primary, backup);
        assert_eq!(primary.disk_guid, [9; 16]);
    }

    #[test]
    fn a_partition_into_the_backup_area_does_not_fit() {
        assert!(relocate(&table(5000 - 34), 512, 5000, None).is_some());
        assert!(relocate(&table(5000 - 33), 512, 5000, None).is_none());
        assert!(relocate(&table(4095), 512, 40, None).is_none());
    }

    #[test]
    fn with_a_seed_the_stick_gets_its_own_guids_and_keeps_everything_else() {
        let seed = identity::fresh_seed();
        let t = relocate(&table(4095), 512, 100_000, Some(&seed)).expect("fits");
        let mut disk = rb_block::MemDisk::new(512, 100_000);
        use rb_block::BlockDevice;
        disk.write(1, &t.primary_header).expect("write");
        disk.write(2, &t.primary_entries).expect("write");
        let back = Table::read(&mut disk).expect("valid");
        assert_eq!(back.disk_guid, identity::guid(&seed, 0));
        assert_ne!(back.disk_guid, [9; 16]);
        let (p, image) = (&back.partitions[0], &table(4095).partitions[0]);
        assert_eq!(p.guid, identity::guid(&seed, 3));
        assert_ne!(p.guid, image.guid);
        assert_eq!(
            (p.index, p.type_guid, p.first, p.last, p.attributes, &p.name),
            (
                image.index,
                image.type_guid,
                image.first,
                image.last,
                image.attributes,
                &image.name
            )
        );
    }
}
