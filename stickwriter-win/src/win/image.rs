// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The image, held open from its check to the end of the write**, shared for reading only: no program can change the
//! file between the signature check and the write.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use stickwriter::ImageSource;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// An image file that others may read but not write while it is open.
#[derive(Debug)]
pub struct LockedImage {
    file: File,
    len: u64,
    path: PathBuf,
}

impl LockedImage {
    /// Opens `path` for reading, refusing writers.
    ///
    /// # Errors
    /// The file's error (a sharing violation when another program has it open for writing).
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        let len = file.metadata()?.len();
        Ok(Self {
            file,
            len,
            path: path.to_path_buf(),
        })
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ImageSource for LockedImage {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut done = 0;
        while done < buf.len() {
            let got = self
                .file
                .seek_read(&mut buf[done..], offset + done as u64)?;
            if got == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            done += got;
        }
        Ok(())
    }
}
