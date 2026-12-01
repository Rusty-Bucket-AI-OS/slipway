// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A written stick, checked as strictly as `sgdisk -v`**: both tables valid (the block layer's reader), the backup at the
//! disk's real end and each header pointing at the other, the two copies describing the same disk, and the hybrid MBR
//! agreeing with them.

use rb_block::Table;

use super::adapter::DiskDevice;
use super::header::{self, Header};
use super::{mbr, read_sectors};
use crate::disk::Disk;

/// Checks the partition tables of `disk`: the primary GPT and the backup at the last sector are valid, each header names the
/// other's place, their usable ranges, disk GUIDs and entries are the same, the backup entries lie just before the backup
/// header, and the MBR has its signature, a protective entry at block 1 and no entry that disagrees with the GPT or runs
/// past the disk.
///
/// # Errors
/// Every problem found, each as a sentence for a person.
pub fn check_disk<D: Disk + ?Sized>(disk: &mut D) -> Result<(), Vec<String>> {
    let total = disk.sector_count();
    let ss = disk.sector_size();
    let mut problems = Vec::new();
    let sector0 = match read_sectors(disk, 0, 1) {
        Ok(s) => s,
        Err(e) => return Err(vec![format!("The stick could not be read: {e}.")]),
    };
    let (primary, backup) = {
        let mut dev = DiskDevice::new(&mut *disk);
        (Table::read(&mut dev), Table::read_backup(&mut dev))
    };
    let primary = primary
        .map_err(|e| problems.push(format!("The primary partition table: {}.", e.explain())))
        .ok();
    let backup = backup
        .map_err(|e| {
            problems.push(format!(
                "The backup partition table at the disk's last sector: {}.",
                e.explain()
            ));
        })
        .ok();
    let last = total - 1;
    let ph = primary.as_ref().and_then(|_| header_at(disk, 1));
    let bh = backup.as_ref().and_then(|_| header_at(disk, last));
    if let Some(ph) = &ph
        && ph.alternate_lba != last
    {
        problems.push(format!(
            "The primary header says the backup is at block {}, but the disk's last block is {last}.",
            ph.alternate_lba
        ));
    }
    if let Some(bh) = &bh {
        backup_alone(&mut problems, bh, last, ss);
    }
    if let (Some(p), Some(b), Some(ph), Some(bh)) = (&primary, &backup, &ph, &bh) {
        compare(&mut problems, (p, ph), (b, bh));
    }
    problems.extend(mbr::check(
        &sector0,
        primary.as_ref().or(backup.as_ref()),
        total,
    ));
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn header_at<D: Disk + ?Sized>(disk: &mut D, lba: u64) -> Option<Header> {
    header::parse(&read_sectors(disk, lba, 1).ok()?)
}

fn backup_alone(problems: &mut Vec<String>, bh: &Header, last: u64, ss: u32) {
    if bh.alternate_lba != 1 {
        problems.push(format!(
            "The backup header says the primary is at block {}, not block 1.",
            bh.alternate_lba
        ));
    }
    if bh.entries_lba + bh.entry_sectors(ss) != last {
        problems.push(format!(
            "The backup entries start at block {}, not right before the backup header.",
            bh.entries_lba
        ));
    }
}

fn compare(problems: &mut Vec<String>, (p, ph): (&Table, &Header), (b, bh): (&Table, &Header)) {
    if (ph.first_usable, ph.last_usable) != (bh.first_usable, bh.last_usable) {
        problems.push(format!(
            "The two headers give different usable ranges (blocks {} to {} and {} to {}).",
            ph.first_usable, ph.last_usable, bh.first_usable, bh.last_usable
        ));
    }
    if p.disk_guid != b.disk_guid {
        problems.push("The two tables give different disk GUIDs.".into());
    }
    if p.partitions != b.partitions {
        problems.push("The primary and backup tables list different partitions.".into());
    }
}
