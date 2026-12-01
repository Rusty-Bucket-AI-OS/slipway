// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Step 1, the checks before anything is written**: the stick's sector size and size, the image's own GPT (read and
//! validated by the block layer) and its hybrid MBR, and the table moved to the stick's end. Reads the image only; the stick
//! is not touched.

use installplan::gptwrite::TableImage;
use rb_block::Table;

use super::WriteError;
use crate::disk::Disk;
use crate::gpt::adapter::ImageDevice;
use crate::gpt::{self, header, mbr};
use crate::image::ImageSource;

/// What will be written.
#[derive(Debug)]
pub(crate) struct Plan {
    /// The image's sector 0 (the hybrid MBR), written last and unchanged.
    pub mbr: Vec<u8>,
    /// The image's table for the stick's size.
    pub table: TableImage,
    /// The last sector of the body: the image header's last usable sector.
    pub body_last: u64,
    /// The stick's sectors.
    pub total: u64,
}

/// Whether an image of `image_len` bytes can be written to a disk of `disk_sectors` sectors of `sector_size` bytes.
///
/// # Errors
/// [`WriteError::SectorSize`] for sectors other than 512 bytes, [`WriteError::TooSmall`] for a disk smaller than the image.
pub fn check_fits(image_len: u64, disk_sectors: u64, sector_size: u32) -> Result<(), WriteError> {
    if sector_size != gpt::SECTOR {
        return Err(WriteError::SectorSize { disk: sector_size });
    }
    let have = disk_sectors.saturating_mul(u64::from(sector_size));
    if have < image_len {
        return Err(WriteError::TooSmall {
            need: image_len,
            have,
        });
    }
    Ok(())
}

/// The plan for writing `image` to `disk`, after every check that needs no write.
pub(crate) fn plan<D: Disk + ?Sized, I: ImageSource + ?Sized>(
    disk: &mut D,
    image: &mut I,
    seed: Option<&[u8; 32]>,
) -> Result<Plan, WriteError> {
    let total = disk.sector_count();
    check_fits(image.len(), total, disk.sector_size())?;
    let image_sectors = image.len() / u64::from(gpt::SECTOR);
    let table = read_table(image)?;
    let mut first = vec![0u8; 2 * gpt::SECTOR as usize];
    image
        .read_at(0, &mut first)
        .map_err(|e| WriteError::Image(e.to_string()))?;
    let (sector0, sector1) = first.split_at(gpt::SECTOR as usize);
    let head = header::parse(sector1).ok_or_else(|| {
        WriteError::BadImage("its partition table header has no signature".into())
    })?;
    let problems = mbr::check(sector0, Some(&table), image_sectors);
    if !problems.is_empty() {
        return Err(WriteError::BadImage(format!(
            "its hybrid MBR is wrong. {}",
            problems.join(" ")
        )));
    }
    // (An appliance stick's data partition past the body is kept; one the body would cover refuses the write: AUD-2026-11-15-195.)
    let kept = super::keep::kept(disk, head.last_usable, &table)?;
    let relocated = gpt::relocate_keeping(&table, (gpt::SECTOR, total), seed, &kept)
        .filter(|t| head.last_usable < t.backup_entries_lba)
        .ok_or_else(|| {
            WriteError::BadImage(
                "its partitions reach into the space the backup partition table needs".into(),
            )
        })?;
    Ok(Plan {
        mbr: sector0.to_vec(),
        table: relocated,
        body_last: head.last_usable,
        total,
    })
}

fn read_table<I: ImageSource + ?Sized>(image: &mut I) -> Result<Table, WriteError> {
    let mut dev = ImageDevice::new(image);
    Table::read(&mut dev).map_err(|e| match dev.error.take() {
        Some(io) => WriteError::Image(io),
        None => WriteError::BadImage(format!("its partition table: {}", e.explain())),
    })
}
