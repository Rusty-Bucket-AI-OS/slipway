// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A disk or an image as a block device**, so the block layer's own GPT reader (`rb_block::Table`) reads them. Read-only:
//! every write is refused. The block layer's error carries no text, so the adapter keeps the last read error's words for the
//! caller to report.

use rb_block::error::Refusal;
use rb_block::{BlockDevice, BlockError};

use crate::disk::Disk;
use crate::image::ImageSource;

/// A [`Disk`], read through the block layer.
#[derive(Debug)]
pub struct DiskDevice<'a, D: Disk + ?Sized> {
    disk: &'a mut D,
    /// The last read error.
    pub error: Option<crate::disk::DiskError>,
}

impl<'a, D: Disk + ?Sized> DiskDevice<'a, D> {
    /// Wraps `disk`.
    pub fn new(disk: &'a mut D) -> Self {
        Self { disk, error: None }
    }
}

impl<D: Disk + ?Sized> BlockDevice for DiskDevice<'_, D> {
    fn sector_size(&self) -> u32 {
        self.disk.sector_size()
    }
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.disk.read(lba, buf).map_err(|e| {
            self.error = Some(e);
            BlockError::Device("the stick could not be read")
        })
    }
    fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
        Err(BlockError::WriteRefused(Refusal::ReadOnlyDevice))
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// A release image, read as a disk of 512-byte sectors (a trailing part sector is not part of it).
#[derive(Debug)]
pub struct ImageDevice<'a, I: ImageSource + ?Sized> {
    image: &'a mut I,
    /// The last read error, in the system's words.
    pub error: Option<String>,
}

impl<'a, I: ImageSource + ?Sized> ImageDevice<'a, I> {
    /// Wraps `image`.
    pub fn new(image: &'a mut I) -> Self {
        Self { image, error: None }
    }
}

impl<I: ImageSource + ?Sized> BlockDevice for ImageDevice<'_, I> {
    fn sector_size(&self) -> u32 {
        super::SECTOR
    }
    fn sector_count(&self) -> u64 {
        self.image.len() / u64::from(super::SECTOR)
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        let offset = lba
            .checked_mul(u64::from(super::SECTOR))
            .ok_or(BlockError::OutOfRange)?;
        self.image.read_at(offset, buf).map_err(|e| {
            self.error = Some(e.to_string());
            BlockError::Device("the image could not be read")
        })
    }
    fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
        Err(BlockError::WriteRefused(Refusal::ReadOnlyDevice))
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}
