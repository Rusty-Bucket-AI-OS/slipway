// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Steps 2 to 5 of a write**: clear the old tables, write the body, read it back, write the new tables. Each step flushes
//! before the next; the order and why it is safe are in [the module above](super).

use super::WriteError;
use super::plan::Plan;
use crate::disk::Disk;
use crate::gpt::{self, BODY_START, TABLE_SECTORS};
use crate::image::ImageSource;
use crate::progress::{Progress, Stage};

const SS: u64 = gpt::SECTOR as u64;

/// Reports progress for one stage.
pub(crate) struct Reporter<'a> {
    pub progress: &'a mut dyn FnMut(Progress),
    pub stage: Stage,
    pub total: u64,
}

impl Reporter<'_> {
    fn at(&mut self, done: u64) {
        (self.progress)(Progress {
            stage: self.stage,
            done,
            total: self.total,
        });
    }
}

/// Step 2: sector 0 first (flushed), so the old stick's MBR is gone before anything else; then the primary table sectors and
/// the disk's last sectors (any old backup), flushed.
pub(crate) fn clear<D: Disk + ?Sized>(
    disk: &mut D,
    total: u64,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), WriteError> {
    let table = 1 + TABLE_SECTORS;
    let mut r = Reporter {
        progress,
        stage: Stage::Clearing,
        total: (1 + 2 * table) * SS,
    };
    r.at(0);
    let zeros = vec![0u8; (table * SS) as usize];
    disk.write(0, &zeros[..SS as usize])?;
    disk.flush()?;
    r.at(SS);
    disk.write(1, &zeros)?;
    r.at((1 + table) * SS);
    disk.write(total - table, &zeros)?;
    disk.flush()?;
    r.at((1 + 2 * table) * SS);
    Ok(())
}

/// The body's chunks: `(first sector, sectors)` from [`BODY_START`] through `last`.
fn chunks(last: u64, chunk_sectors: u64) -> impl Iterator<Item = (u64, u64)> {
    (BODY_START..=last)
        .step_by(chunk_sectors as usize)
        .map(move |lba| (lba, chunk_sectors.min(last + 1 - lba)))
}

fn read_image<I: ImageSource + ?Sized>(
    image: &mut I,
    lba: u64,
    buf: &mut [u8],
) -> Result<(), WriteError> {
    image
        .read_at(lba * SS, buf)
        .map_err(|e| WriteError::Image(e.to_string()))
}

/// Step 3: the image's sectors from [`BODY_START`] through its last usable sector, never its own backup table; flushed.
pub(crate) fn body<D: Disk + ?Sized, I: ImageSource + ?Sized>(
    disk: &mut D,
    image: &mut I,
    (plan, chunk_sectors): (&Plan, u64),
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), WriteError> {
    let mut r = Reporter {
        progress,
        stage: Stage::Writing,
        total: body_bytes(plan),
    };
    r.at(0);
    let mut buf = vec![0u8; (chunk_sectors * SS) as usize];
    for (lba, n) in chunks(plan.body_last, chunk_sectors) {
        if cancelled() {
            return Err(WriteError::Cancelled);
        }
        let piece = &mut buf[..(n * SS) as usize];
        read_image(image, lba, piece)?;
        disk.write(lba, piece)?;
        r.at((lba + n - BODY_START) * SS);
    }
    disk.flush()?;
    Ok(())
}

/// Step 4: the body read back and compared with the image.
pub(crate) fn verify<D: Disk + ?Sized, I: ImageSource + ?Sized>(
    disk: &mut D,
    image: &mut I,
    (plan, chunk_sectors): (&Plan, u64),
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), WriteError> {
    let mut r = Reporter {
        progress,
        stage: Stage::Verifying,
        total: body_bytes(plan),
    };
    r.at(0);
    let len = (chunk_sectors * SS) as usize;
    let (mut want, mut got) = (vec![0u8; len], vec![0u8; len]);
    for (lba, n) in chunks(plan.body_last, chunk_sectors) {
        if cancelled() {
            return Err(WriteError::Cancelled);
        }
        let bytes = (n * SS) as usize;
        read_image(image, lba, &mut want[..bytes])?;
        disk.read(lba, &mut got[..bytes])?;
        let differs = want[..bytes]
            .chunks(SS as usize)
            .zip(got[..bytes].chunks(SS as usize))
            .position(|(a, b)| a != b);
        if let Some(i) = differs {
            return Err(WriteError::Mismatch {
                lba: lba + i as u64,
            });
        }
        r.at((lba + n - BODY_START) * SS);
    }
    Ok(())
}

fn body_bytes(plan: &Plan) -> u64 {
    (plan.body_last + 1).saturating_sub(BODY_START) * SS
}

/// Step 5: the new backup (entries, then header) at the disk's end, then the primary entries, then the primary header, then
/// sector 0 (the hybrid MBR, unchanged), each flushed before the next.
pub(crate) fn finish<D: Disk + ?Sized>(
    disk: &mut D,
    plan: &Plan,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), WriteError> {
    let t = &plan.table;
    let writes: [(u64, &[u8]); 5] = [
        (t.backup_entries_lba, &t.entries),
        (plan.total - 1, &t.backup_header),
        (2, &t.primary_entries),
        (1, &t.primary_header),
        (0, &plan.mbr),
    ];
    let mut r = Reporter {
        progress,
        stage: Stage::Finishing,
        total: writes.iter().map(|(_, d)| <[u8]>::len(d) as u64).sum(),
    };
    r.at(0);
    let mut done = 0;
    for (lba, data) in writes {
        disk.write(lba, data)?;
        disk.flush()?;
        done += data.len() as u64;
        r.at(done);
    }
    Ok(())
}
