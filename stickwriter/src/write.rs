// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Writing the image to a stick**, in an order where a power cut (or a pulled stick) at any write leaves a stick that boots
//! or is plainly blank, never a half-table a firmware trusts.
//!
//! The image is not copied byte for byte: its backup GPT sits at the image's end, which on a bigger stick is the middle. The
//! body is copied, and the tables are written for the stick's real size ([`crate::gpt::relocate`]). Each step is flushed
//! before the next:
//!
//! 1. **Check** (nothing written): 512-byte sectors ([`WriteError::SectorSize`]), a stick at least the image's size
//!    ([`WriteError::TooSmall`]), the image's primary GPT valid by the block layer's reader and its hybrid MBR right
//!    ([`WriteError::BadImage`]).
//!    An appliance stick's own data partition (`RB-STICKDATA`) past the image's body is kept in the new table; one the body would
//!    cover refuses the write ([`WriteError::ApplianceData`], AUD-2026-11-15-195).
//! 2. **Clear**: sector 0 (flushed), then the primary table's sectors and the stick's last 33 (any old backup).
//! 3. **Body**: the image's sectors from 34 through its header's last usable sector, never its own backup table; the person
//!    can cancel between chunks.
//! 4. **Verify**: the body read back and compared ([`WriteError::Mismatch`]).
//! 5. **Tables**: the new backup (entries, then header) at the stick's end; the primary entries; the primary header; sector 0
//!    (the hybrid MBR, unchanged) last.
//! 6. **Check the result** with [`check_disk`](crate::gpt::check_disk) ([`WriteError::BadResult`]).
//!
//! **Why a cut is safe.** Until sector 0 lands there is no MBR signature: UEFI, which needs the protective entry, and
//! Windows see a blank disk, whatever else is there. Step 2 makes the old stick's tables go first, sector 0 before anything,
//! so the old tables are gone or still describe the old, untouched body. By the time any new table exists the body is
//! complete and verified, so a table never describes half an image. A cut in step 5 leaves a valid backup describing that
//! complete body, or nothing; a cut before sector 0's write leaves no MBR, so nothing trusts the table yet.

mod error;
mod keep;
mod plan;
mod steps;

pub use error::{WriteError, size_text};
pub use keep::DATA_PARTITION;
pub use plan::check_fits;

use crate::disk::Disk;
use crate::gpt;
use crate::image::ImageSource;
use crate::progress::Progress;

/// How a write is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions {
    /// Bytes per write and per read-back (a multiple of 512; rounded down to one, and at least one sector).
    pub chunk_bytes: usize,
    /// The seed of the stick's own GUIDs ([`gpt::identity`], AUD-2026-11-15-191): a fresh one for every write, so no two sticks share
    /// an identity. `None` keeps the image's (the tests that compare with the image).
    pub identity: Option<[u8; 32]>,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            chunk_bytes: 4 << 20,
            identity: Some(gpt::identity::fresh_seed()),
        }
    }
}

/// Writes `image` to `disk`, with its partition tables for the disk's size, reads it back and checks the result, reporting
/// `progress` as it goes and stopping between chunks when `cancelled` says so.
///
/// # Errors
/// [`WriteError`]: the checks before anything is written, the image's or the disk's failure, a read-back difference, a
/// cancel (the stick is then blank), or a result that does not check out.
pub fn write_image<D: Disk + ?Sized, I: ImageSource + ?Sized>(
    disk: &mut D,
    image: &mut I,
    options: &WriteOptions,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), WriteError> {
    let plan = plan::plan(&mut *disk, image, options.identity.as_ref())?;
    let chunk_sectors = (options.chunk_bytes as u64 / u64::from(gpt::SECTOR)).max(1);
    steps::clear(disk, plan.total, progress)?;
    steps::body(disk, image, (&plan, chunk_sectors), progress, cancelled)?;
    steps::verify(disk, image, (&plan, chunk_sectors), progress, cancelled)?;
    steps::finish(disk, &plan, progress)?;
    gpt::check_disk(disk).map_err(|problems| WriteError::BadResult(problems.join(" ")))
}
