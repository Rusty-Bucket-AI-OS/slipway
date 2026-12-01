// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Carrying a plan's partition-table steps out on a [`BlockDevice`] (in this task, only ever an
//! in-memory image; a real disk is wired in by the installer later).
//!
//! The writer has its own guard, separate from the planner's: before anything is written the plan
//! is checked against the protected list, and every write goes through a **whitelist** made of the
//! two table areas and the ranges of the partitions the plan creates. A write anywhere else (a
//! partition the plan leaves alone, protected or not) is refused with nothing written.

use alloc::vec;
use alloc::vec::Vec;

use rb_block::{BlockDevice, Table};

use crate::disk::Run;
use crate::error::ApplyError;
use crate::gptwrite::{self, ENTRIES, Entry};
use crate::protect::Protection;
use crate::step::{Plan, Step, StepKind};
use crate::units::MIB;

/// What a successful apply leaves for the installer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The table as written.
    pub entries: Vec<Entry>,
    /// The steps still to do (file systems, the copy, the boot entry), in order.
    pub remaining: Vec<Step>,
}

fn entry_of(p: &rb_block::Partition) -> Entry {
    Entry {
        slot: p.index,
        type_guid: p.type_guid,
        guid: p.guid,
        first: p.first,
        last: p.last,
        attributes: p.attributes,
        name: p.name.clone(),
    }
}

fn find(list: &[Entry], guid: &rb_block::Guid, first: u64, last: u64) -> Result<usize, ApplyError> {
    list.iter()
        .position(|e| e.guid == *guid && e.first == first && e.last == last)
        .ok_or(ApplyError::Stale(
            "a partition is not as it was when the plan was made",
        ))
}

/// The table the plan produces from `current`, with slots assigned. Pure: the same function the
/// installer's verification uses to know what the disk should hold.
///
/// # Errors
/// [`ApplyError::Stale`] if the disk no longer matches the plan, [`ApplyError::Geometry`] if the
/// result does not fit.
pub fn resulting(
    plan: &Plan,
    current: &[rb_block::Partition],
    sector_size: u32,
    total: u64,
) -> Result<Vec<Entry>, ApplyError> {
    let t = gptwrite::table_sectors(sector_size);
    let usable = Run {
        first: 2 + t,
        last: total
            .checked_sub(2 + t)
            .ok_or(ApplyError::Geometry("the disk is too small"))?,
    };
    let mut list: Vec<Entry> = current.iter().map(entry_of).collect();
    let mut fresh: Vec<Entry> = Vec::new();
    for step in &plan.steps {
        match &step.kind {
            StepKind::EraseTable(cleared) => {
                if list.len() != cleared.len() {
                    return Err(ApplyError::Stale("the disk has different partitions now"));
                }
                for c in cleared {
                    find(&list, &c.guid, c.first, c.last)?;
                }
                list.clear();
            }
            StepKind::Delete(c) => {
                let at = find(&list, &c.guid, c.first, c.last)?;
                list.remove(at);
            }
            StepKind::Shrink { target, new_last } => {
                let at = find(&list, &target.guid, target.first, target.last)?;
                if *new_last < target.first || *new_last >= target.last {
                    return Err(ApplyError::Geometry("a partition can only get smaller"));
                }
                list[at].last = *new_last;
            }
            StepKind::Create(np) => fresh.push(new_entry(np, 0)),
            StepKind::Reuse { target, part } => {
                let at = find(&list, &target.guid, target.first, target.last)?;
                let old = list.remove(at);
                fresh.push(new_entry(part, old.slot));
            }
            _ => {}
        }
    }
    for mut e in fresh {
        if e.slot == 0 {
            let free = (1..=ENTRIES as u32).find(|s| !list.iter().any(|x| x.slot == *s));
            e.slot = free.ok_or(ApplyError::Geometry("the table is full"))?;
        }
        list.push(e);
    }
    list.sort_by_key(|e| e.slot);
    for (i, a) in list.iter().enumerate() {
        let bad = a.first > a.last || a.first < usable.first || a.last > usable.last;
        let clash = list[i + 1..].iter().any(|b| {
            a.first <= b.last && b.first <= a.last || a.guid == b.guid || a.slot == b.slot
        });
        if bad || clash {
            return Err(ApplyError::Geometry("the planned partitions do not fit"));
        }
    }
    Ok(list)
}

fn new_entry(np: &crate::step::NewPart, slot: u32) -> Entry {
    Entry {
        slot,
        type_guid: np.type_guid,
        guid: np.guid,
        first: np.first,
        last: np.last,
        attributes: 0,
        name: np.name.clone(),
    }
}

/// Writes only inside the ranges it was given.
struct Whitelist<'a, D: ?Sized> {
    dev: &'a mut D,
    allowed: Vec<Run>,
}

impl<D: BlockDevice + ?Sized> Whitelist<'_, D> {
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), ApplyError> {
        let sectors = (data.len() / self.dev.sector_size() as usize) as u64;
        let end = lba + sectors.max(1) - 1;
        if !self.allowed.iter().any(|r| r.first <= lba && end <= r.last) {
            return Err(ApplyError::Forbidden { lba });
        }
        Ok(self.dev.write(lba, data)?)
    }
}

/// Carries out the plan's table steps on `dev` and reads the table back.
///
/// # Errors
/// The plan is unsafe or stale, or the disk fails. When the plan is refused before any write
/// (`Plan`, `Stale`, `Geometry`, `Forbidden` from the whitelist's first write), nothing was written.
pub fn apply<D: BlockDevice + ?Sized>(
    dev: &mut D,
    plan: &Plan,
    protection: &Protection,
) -> Result<Applied, ApplyError> {
    plan.check(protection)?;
    let (ss, total) = (dev.sector_size(), dev.sector_count());
    // (A primary a power cut left damaged, with a whole backup, is read as the backup says; the table written below replaces both copies.)
    let (read, from_backup) = match Table::read(dev) {
        Err(e) if !e.is_absent() => match Table::read_backup(dev) {
            Ok(backup) => (Ok(backup), true),
            Err(_) => (Err(e), false),
        },
        other => (other, false),
    };
    let current = match read {
        Ok(table) => {
            if !from_backup && already_applied(plan, &table) {
                // A power cut after the table was written, or the same plan run twice: the table is done, and so are
                // no writes here; the steps after the table (file systems, the copy) run again, and each is safe to repeat.
                let entries = table.partitions.iter().map(entry_of).collect();
                return Ok(Applied {
                    entries,
                    remaining: remaining_steps(plan),
                });
            }
            if plan.disk_guid != Some(table.disk_guid) {
                return Err(ApplyError::Stale("the disk's identity changed"));
            }
            table.partitions
        }
        Err(e) if e.is_absent() && plan.disk_guid.is_none() => Vec::new(),
        Err(_) => {
            return Err(ApplyError::Stale(
                "the disk's table cannot be read as planned",
            ));
        }
    };
    if plan.table_guid == [0; 16] {
        return Err(ApplyError::Geometry("the plan has no disk GUID"));
    }
    // (A plan that erases every partition replaces the table whole, whatever its shape: AUD-2026-11-15-154.)
    let erases_table = plan
        .steps
        .iter()
        .any(|s| matches!(s.kind, StepKind::EraseTable(_)));
    if plan.disk_guid.is_some() && !erases_table {
        check_shape(dev)?;
    }
    let entries = resulting(plan, &current, ss, total)?;
    let image = gptwrite::build(ss, total, &plan.table_guid, &entries)
        .ok_or(ApplyError::Geometry("the disk is too small"))?;
    let t = gptwrite::table_sectors(ss);
    let mut allowed = vec![
        Run {
            first: 0,
            last: 1 + t,
        },
        Run {
            first: total - 1 - t,
            last: total - 1,
        },
    ];
    allowed.extend(plan.created().iter().map(|p| p.run()));
    let mut out = Whitelist { dev, allowed };
    for p in plan.created() {
        let n = p.sectors().min(MIB / u64::from(ss));
        out.write(p.first, &vec![0u8; (n * u64::from(ss)) as usize])?;
    }
    // (Over a disk that had a table too: its boot code stays, its partition entries become the one protective entry, so a hybrid
    // MBR's old entries never point at partitions that are gone: AUD-2026-11-15-158.)
    let mut old = vec![0u8; ss as usize];
    if plan.disk_guid.is_none() || out.dev.read(0, &mut old).is_err() {
        old.clear();
    }
    out.write(0, &gptwrite::protective_mbr_over(&old, ss, total))?;
    // A write's completion only means the drive's volatile cache took it, so the order "backup first, primary last" is real only with a
    // flush between the steps: the zeroing and the protective MBR, then the backup pair, then the primary pair.
    out.dev.flush()?;
    out.write(image.backup_entries_lba, &image.entries)?;
    out.write(total - 1, &image.backup_header)?;
    out.dev.flush()?;
    out.write(2, &image.primary_entries)?;
    out.write(1, &image.primary_header)?;
    out.dev.flush()?;
    let back =
        Table::read(dev).map_err(|_| ApplyError::Verify("the new table does not read back"))?;
    let same = back.partitions.len() == entries.len()
        && entries.iter().all(|e| {
            back.partitions.iter().any(|p| {
                p.index == e.slot
                    && p.guid == e.guid
                    && p.first == e.first
                    && p.last == e.last
                    && p.name == e.name
            })
        });
    if !same {
        return Err(ApplyError::Verify("the partitions differ from the plan"));
    }
    Ok(Applied {
        entries,
        remaining: remaining_steps(plan),
    })
}

/// The steps the installer does after the table: file systems, the copy, the boot entry.
fn remaining_steps(plan: &Plan) -> Vec<Step> {
    plan.steps
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                StepKind::Format(_) | StepKind::CopySystem | StepKind::BootEntry
            )
        })
        .cloned()
        .collect()
}

/// Whether `table` is already what the plan makes: every partition it creates is there exactly (same unique GUID, place and name),
/// none it erases is, and the disk has the GUID the plan writes. Such a plan is finished as far as the table goes, so running it
/// again writes nothing to the table (the power-cut recovery, [`crate::recover`]).
pub fn already_applied(plan: &Plan, table: &Table) -> bool {
    let made = plan.created();
    !made.is_empty()
        && table.disk_guid == plan.table_guid
        && made.iter().all(|np| {
            table.partitions.iter().any(|p| {
                p.guid == np.guid && p.first == np.first && p.last == np.last && p.name == np.name
            })
        })
        && plan
            .changed()
            .iter()
            .all(|c| !table.partitions.iter().any(|p| p.guid == c.guid))
}

/// Only tables of the standard shape (128 entries of 128 bytes at LBA 2) are rewritten when partitions are kept. The first usable
/// sector may be anything from just after the entries on: `fdisk` and `systemd-repart` write 2048, and the rewritten table (first
/// usable 34) still lies before every kept partition (AUD-2026-11-15-154).
fn check_shape<D: BlockDevice + ?Sized>(dev: &mut D) -> Result<(), ApplyError> {
    let mut sector = vec![0u8; dev.sector_size() as usize];
    dev.read(1, &mut sector)?;
    let count = u32::from_le_bytes([sector[80], sector[81], sector[82], sector[83]]);
    let size = u32::from_le_bytes([sector[84], sector[85], sector[86], sector[87]]);
    let first = u64::from_le_bytes(
        sector[40..48]
            .try_into()
            .map_err(|_| ApplyError::Geometry("short header"))?,
    );
    let entries_at = u64::from_le_bytes(
        sector[72..80]
            .try_into()
            .map_err(|_| ApplyError::Geometry("short header"))?,
    );
    let t = gptwrite::table_sectors(dev.sector_size());
    if count as usize != ENTRIES
        || size as usize != gptwrite::ENTRY_SIZE
        || first < 2 + t
        || entries_at != 2
    {
        return Err(ApplyError::Geometry(
            "the disk's table has an unusual shape",
        ));
    }
    Ok(())
}
