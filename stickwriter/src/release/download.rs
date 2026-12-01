// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Downloads**: small signed files whole and bounded ([`fetch_small`]), and the image with resume
//! ([`download_resumable`]) through a [`Fetch`] (WinHTTP in the Windows layer, a fake in the tests).
//!
//! The image goes to `<dest>.part` and is hashed as it arrives. A `.part` already there is resumed: it is hashed again,
//! then the rest is asked for with a range request. Nothing past the signed size is ever written, and the `.part` becomes
//! `dest` (flushed, synced, one rename) only when its size and SHA-256 are the signed ones. A wrong hash removes the
//! `.part`; a cut, a network error or a cancel keeps it for the next try.
//!
//! [`Fetch`] says whether an answer is ranged before its body (`start`), so a server that ignores the range on a resume
//! is caught before a byte is misplaced: the `.part` is emptied and the whole body taken from byte 0.

use core::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use rb_update::stream::digests_equal;
use sha2::{Digest, Sha256};

use super::{ReleaseError, io_error};
use crate::progress::{Progress, Stage};

/// Why a fetch failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered with this HTTP status (anything but 200, or 206 for a range).
    Status(u16),
    /// The connection failed, in the system's words.
    Network(String),
    /// The person cancelled.
    Cancelled,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(403 | 404) => f.write_str("the update server doesn't have the file"),
            Self::Status(code) => {
                write!(f, "the update server answered with an error (HTTP {code})")
            }
            Self::Network(what) => write!(f, "the connection to the update server failed: {what}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for FetchError {}

/// What a fetch got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fetched {
    /// The body's size, when the server said.
    pub total: Option<u64>,
    /// Whether the answer was ranged from the asked offset (206); false when the whole body came from byte 0.
    pub ranged: bool,
}

/// An HTTP GET (implemented by the Windows layer with WinHTTP; by fakes in tests).
pub trait Fetch {
    /// GET `url`; when `from > 0` ask for `Range: bytes=from-`. `ranged` is true when the answer was 206 from `from`,
    /// false when the whole body came from byte 0. `start` is called once, when the status and headers are known and
    /// before any body byte; then every body chunk goes to `sink`. The same [`Fetched`] is returned at the end.
    ///
    /// # Errors
    /// A status other than 200 or 206, a network error (including `start` or `sink` refusing), or a cancel.
    fn get(
        &mut self,
        url: &str,
        from: u64,
        start: &mut dyn FnMut(Fetched) -> io::Result<()>,
        sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<Fetched, FetchError>;
}

/// Gets a small file whole, refusing one larger than `max` bytes.
///
/// # Errors
/// [`ReleaseError::TooLarge`], or the fetch's error.
pub fn fetch_small(fetch: &mut dyn Fetch, url: &str, max: usize) -> Result<Vec<u8>, ReleaseError> {
    let mut body = Vec::new();
    let mut too_large = false;
    let result = fetch.get(url, 0, &mut |_| Ok(()), &mut |chunk| {
        if body.len() + chunk.len() > max {
            too_large = true;
            return Err(io::Error::other("larger than its limit"));
        }
        body.extend_from_slice(chunk);
        Ok(())
    });
    if too_large {
        return Err(ReleaseError::TooLarge { max: max as u64 });
    }
    result?;
    Ok(body)
}

/// The partial file beside `dest`: `<dest>.part`.
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// Downloads `url` to `dest`, resuming a `.part` left by an earlier try, and keeps it only when its size is `size` and
/// its SHA-256 is `sha256`. Reports [`Stage::Downloading`] progress counted from the resumed offset; `cancelled` is asked
/// between chunks and keeps the `.part`.
///
/// # Errors
/// [`ReleaseError::HashMismatch`] (the `.part` is removed), [`ReleaseError::TooLong`] (removed),
/// [`ReleaseError::Incomplete`], [`ReleaseError::Download`] and [`ReleaseError::Cancelled`] (kept), or a file error.
pub fn download_resumable(
    fetch: &mut dyn Fetch,
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &[u8; 32],
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), ReleaseError> {
    let path = part_path(dest);
    let mut part = PartFile::open(&path, size, cancelled)?;
    progress(Progress {
        stage: Stage::Downloading,
        done: part.len,
        total: size,
    });
    if part.len < size
        && let Err(e) = receive(fetch, url, &mut part, size, progress, cancelled)
    {
        if e == ReleaseError::TooLong {
            drop(part);
            remove(&path)?;
        }
        return Err(e);
    }
    part.finish(&path, dest, sha256)
}

/// One GET from the `.part`'s end, writing at most up to `size`. When the server ignores the range (a whole body from
/// byte 0), the `.part` is emptied before the first byte of it is written.
fn receive(
    fetch: &mut dyn Fetch,
    url: &str,
    part: &mut PartFile,
    size: u64,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), ReleaseError> {
    let from = part.len;
    let whole = core::cell::Cell::new(false);
    let mut received = 0u64;
    let mut stop: Option<ReleaseError> = None;
    let result = fetch.get(
        url,
        from,
        &mut |fetched| {
            whole.set(from > 0 && !fetched.ranged);
            Ok(())
        },
        &mut |chunk| {
            if whole.replace(false)
                && let Err(e) = part.reset()
            {
                stop = Some(e);
                return Err(io::Error::other("the file couldn't be emptied"));
            }
            if cancelled() {
                stop = Some(ReleaseError::Cancelled);
                return Err(io::Error::other("cancelled"));
            }
            received += chunk.len() as u64;
            if part.len + chunk.len() as u64 > size {
                stop = Some(ReleaseError::TooLong);
                return Err(io::Error::other("longer than the signed size"));
            }
            if let Err(e) = part.write(chunk) {
                stop = Some(io_error(e));
                return Err(io::Error::other("the file couldn't be written"));
            }
            progress(Progress {
                stage: Stage::Downloading,
                done: part.len,
                total: size,
            });
            Ok(())
        },
    );
    part.file.flush().map_err(io_error)?;
    if let Some(e) = stop {
        return Err(e);
    }
    result?;
    if part.len < size {
        return Err(ReleaseError::Incomplete {
            have: part.len,
            need: size,
        });
    }
    Ok(())
}

/// The `.part` being written, with the hash of everything in it.
struct PartFile {
    file: BufWriter<File>,
    hasher: Sha256,
    len: u64,
}

impl PartFile {
    /// Opens (or creates) the `.part` at `path` and hashes what is already there. One longer than `size` starts over.
    fn open(path: &Path, size: u64, cancelled: &dyn Fn() -> bool) -> Result<Self, ReleaseError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(io_error)?;
        let mut len = file.metadata().map_err(io_error)?.len();
        if len > size {
            file.set_len(0).map_err(io_error)?;
            len = 0;
        }
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut left = len;
        while left > 0 {
            if cancelled() {
                return Err(ReleaseError::Cancelled);
            }
            let n = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
            file.read_exact(&mut buf[..n]).map_err(io_error)?;
            hasher.update(&buf[..n]);
            left -= n as u64;
        }
        file.seek(SeekFrom::Start(len)).map_err(io_error)?;
        Ok(Self {
            file: BufWriter::with_capacity(1 << 20, file),
            hasher,
            len,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.hasher.update(bytes);
        self.len += bytes.len() as u64;
        Ok(())
    }

    /// Empties the `.part` to start over from byte 0.
    fn reset(&mut self) -> Result<(), ReleaseError> {
        self.file.flush().map_err(io_error)?;
        let file = self.file.get_mut();
        file.set_len(0).map_err(io_error)?;
        file.seek(SeekFrom::Start(0)).map_err(io_error)?;
        self.hasher = Sha256::new();
        self.len = 0;
        Ok(())
    }

    /// Checks the hash; a match is synced and renamed to `dest`, a mismatch is removed.
    fn finish(self, path: &Path, dest: &Path, sha256: &[u8; 32]) -> Result<(), ReleaseError> {
        let digest: [u8; 32] = self.hasher.finalize().into();
        let file = self
            .file
            .into_inner()
            .map_err(|e| io_error(e.into_error()))?;
        if !digests_equal(&digest, sha256) {
            drop(file);
            remove(path)?;
            return Err(ReleaseError::HashMismatch);
        }
        file.sync_all().map_err(io_error)?;
        drop(file);
        std::fs::rename(path, dest).map_err(io_error)
    }
}

fn remove(path: &Path) -> Result<(), ReleaseError> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_error(e)),
        _ => Ok(()),
    }
}
