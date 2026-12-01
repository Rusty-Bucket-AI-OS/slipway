// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The release to write**: the latest `stable` release from the update server, or an image the person already has,
//! checked with the update client's own code (`rb-update`) before anything is written.
//!
//! - [`keys`]: the Rusty Bucket release key, pinned as the OS pins it.
//! - [`package`]: the signed stick package (`stick.rbpkg`) and the streamed check of its image.
//! - [`channel`]: the newest active release of the `stable` channel in the signed index.
//! - [`download`]: small files whole, and the image with resume.
//!
//! The server's layout (decision 513) plus the stick writer's files (a proposal to RB Strategist): `<base>index.rbidx`
//! (the signed channel index), and per release `<base><version>/stick.rbpkg` (a signed package, same envelope and key as
//! `update.rbpkg`, whose manifest names the same `os-version` and `sequence` as the index entry and one component,
//! `rusty-bucket.img`) and `<base><version>/rusty-bucket.img` (the stick image). The index's package hash is
//! `update.rbpkg`'s, so the stick package is trusted by its signature and by matching the index entry's version and
//! sequence ([`fetch_latest`]).

pub mod channel;
pub mod download;
pub mod keys;
pub mod package;

use core::fmt;
use std::path::{Path, PathBuf};

use rb_update::error::UpdateError;
use rb_update::index::MAX_INDEX;
use rb_update::manifest::MAX_MANIFEST;
use rb_update::package::PinnedKeys;
use rb_update::version::OsVersion;

use crate::image::ImageFile;
use crate::progress::Progress;
use download::{Fetch, FetchError};
use package::{IMAGE_COMPONENT, STICK_PACKAGE, StickPackage};

/// The update server's folder for Rusty Bucket (decision 513); it ends with `/`.
pub const UPDATE_BASE: &str = "https://updates.rustybucket.ai/rusty-bucket/";

/// The largest signed envelope header (the update client's limit, before the manifest or index text).
const MAX_ENVELOPE_HEADER: usize = 512;

/// Why a release couldn't be found, fetched or trusted. Every case reads as a plain sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseError {
    /// This build has no release key (`assets/keys/release-publisher.pub` has no key line).
    NoReleaseKey,
    /// The release key file's key line isn't 64 hexadecimal digits.
    BadReleaseKey,
    /// The update client refused a signed file, in plain words.
    Package(String),
    /// The signed package isn't a stick package (exactly one file, `rusty-bucket.img`).
    NotStickPackage,
    /// The index offers no active `stable` release.
    NoStableRelease,
    /// The stick package belongs to another release than the index entry.
    NotThisRelease,
    /// A local image has no `stick.rbpkg` beside it.
    MissingPackage {
        /// Where the package was looked for.
        expected: PathBuf,
    },
    /// The local image file isn't there.
    MissingImage,
    /// The image doesn't match the size and hash its signed package gives.
    HashMismatch,
    /// A small file was larger than its limit.
    TooLarge {
        /// The limit, in bytes.
        max: u64,
    },
    /// The server sent more than the signed size.
    TooLong,
    /// The download ended before the whole file came (the partial file is kept for a resume).
    Incomplete {
        /// Bytes there.
        have: u64,
        /// Bytes needed.
        need: u64,
    },
    /// The download failed.
    Download(FetchError),
    /// A file on this computer couldn't be read or written, in the system's words.
    Io(String),
    /// The person cancelled.
    Cancelled,
}

/// A plain sentence for each of the update client's refusals.
fn update_words(e: &UpdateError) -> String {
    match e {
        UpdateError::TooLarge => "the signed file is larger than the update client allows".into(),
        UpdateError::NotText => "the signed file isn't text where it must be".into(),
        UpdateError::BadHeader => "the file isn't a Rusty Bucket signed file".into(),
        UpdateError::UnsupportedVersion(v) => format!(
            "the signed file is format version {v}, which this stick writer doesn't know: get the newest stick writer"
        ),
        UpdateError::BadLine(n, what) => {
            format!("the signed file is malformed: line {n} should be {what}")
        }
        UpdateError::NoEdition => {
            "the release names no edition (an older format), so it can't be told from another \
            edition's"
                .into()
        }
        UpdateError::WrongEdition(e) => {
            format!("the release is for another edition (\"{e}\"), not Rusty Bucket")
        }
        UpdateError::WrongArch(a) => {
            format!("the release is built for another kind of processor (\"{a}\")")
        }
        UpdateError::UnknownKey(k) => format!(
            "the release is signed with a key called \"{k}\", which isn't Rusty Bucket's release key"
        ),
        UpdateError::BadSignature => {
            "the release's signature doesn't match Rusty Bucket's release key: it wasn't made \
            by us or was changed"
                .into()
        }
        UpdateError::Downgrade => "the release is older than the one installed".into(),
        UpdateError::Replay => "the release is an old one sent again".into(),
        UpdateError::UnexpectedComponent => {
            "a file isn't the one the signed list names next".into()
        }
        UpdateError::TooLong => "a file is longer than its signed size".into(),
        UpdateError::TooShort => "a file is shorter than its signed size".into(),
        UpdateError::HashMismatch => "a file doesn't match its signed hash".into(),
        UpdateError::Incomplete => "files the signed list names are missing".into(),
        UpdateError::NeedsFrom(v) => format!("the release installs only over version {v} or newer"),
    }
}

impl From<UpdateError> for ReleaseError {
    fn from(e: UpdateError) -> Self {
        Self::Package(update_words(&e))
    }
}

impl From<FetchError> for ReleaseError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Cancelled => Self::Cancelled,
            other => Self::Download(other),
        }
    }
}

impl fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoReleaseKey => f.write_str(
                "this stick writer was built without Rusty Bucket's release key, so it can't check any release",
            ),
            Self::BadReleaseKey => f.write_str(
                "this stick writer's release key is damaged (not 64 hexadecimal digits), so it can't check any release",
            ),
            Self::Package(words) => f.write_str(words),
            Self::NotStickPackage => f.write_str(
                "the signed package isn't a stick package: it must hold the stick image, rusty-bucket.img, and nothing else",
            ),
            Self::NoStableRelease => f.write_str("the update server offers no stable release right now; try again later"),
            Self::NotThisRelease => f.write_str(
                "the stick package is from another release than the one the server offers: it can't be trusted for it",
            ),
            Self::MissingPackage { expected } => write!(
                f,
                "the image can't be checked without its signature file: put {STICK_PACKAGE} beside it ({})",
                expected.display()
            ),
            Self::MissingImage => f.write_str("the image file isn't there"),
            Self::HashMismatch => f.write_str(
                "the image doesn't match its signed hash: it was changed or damaged; download it again",
            ),
            Self::TooLarge { max } => write!(f, "the server sent a file larger than {max} bytes, more than it should"),
            Self::TooLong => f.write_str("the server sent more than the image's signed size"),
            Self::Incomplete { have, need } => write!(
                f,
                "the download ended early ({have} of {need} bytes); try again to continue it"
            ),
            Self::Download(e) => write!(f, "the download failed: {e}"),
            Self::Io(what) => write!(f, "a file on this computer couldn't be used: {what}"),
            Self::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for ReleaseError {}

/// A downloaded, checked release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// The image (`<dir>/<version>/rusty-bucket.img`, with `stick.rbpkg` beside it).
    pub image: PathBuf,
    /// Its signed stick package.
    pub package: StickPackage,
    /// Its version.
    pub version: OsVersion,
}

/// Downloads the latest `stable` release from `base` (a folder URL, such as [`UPDATE_BASE`]) into its own folder under
/// `dir`: `dir/<version>/rusty-bucket.img` with `stick.rbpkg` beside it, so [`package::open_local`] works on it later.
/// The index and the stick package are checked against `keys`, and the package must name the index entry's version and
/// sequence. An image already there and whole is checked and kept; a partial one is resumed. The image is checked by
/// hash as it arrives (the caller still runs [`package::verify_image`] before writing, as for any local image).
///
/// # Errors
/// A [`ReleaseError`] in plain words.
pub fn fetch_latest(
    fetch: &mut dyn Fetch,
    base: &str,
    dir: &Path,
    keys: &PinnedKeys,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<Downloaded, ReleaseError> {
    let base = if base.ends_with('/') {
        base.to_owned()
    } else {
        format!("{base}/")
    };
    let index = download::fetch_small(
        fetch,
        &format!("{base}index.rbidx"),
        MAX_ENVELOPE_HEADER + MAX_INDEX,
    )?;
    let latest = channel::latest_stable(&index, keys)?;
    let folder = format!("{base}{}/", latest.version);
    let bytes = download::fetch_small(
        fetch,
        &format!("{folder}{STICK_PACKAGE}"),
        MAX_ENVELOPE_HEADER + MAX_MANIFEST,
    )?;
    let package = StickPackage::open(&bytes, keys)?;
    if package.manifest.os_version != latest.version || package.manifest.sequence != latest.sequence
    {
        return Err(ReleaseError::NotThisRelease);
    }
    let release_dir = dir.join(latest.version.text());
    std::fs::create_dir_all(&release_dir).map_err(io_error)?;
    let image = release_dir.join(IMAGE_COMPONENT);
    if !already_there(&package, &image, progress, cancelled)? {
        let component = package.image().ok_or(ReleaseError::NotStickPackage)?;
        download::download_resumable(
            fetch,
            &format!("{folder}{IMAGE_COMPONENT}"),
            &image,
            component.size,
            &component.sha256,
            progress,
            cancelled,
        )?;
    }
    write_atomically(&release_dir.join(STICK_PACKAGE), &bytes)?;
    Ok(Downloaded {
        image,
        package,
        version: latest.version,
    })
}

/// Whether `image` is already the package's whole, checked image. A whole file that fails the check is removed, so it is
/// downloaded again.
fn already_there(
    package: &StickPackage,
    image: &Path,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<bool, ReleaseError> {
    let Ok(meta) = std::fs::metadata(image) else {
        return Ok(false);
    };
    if meta.len() != package.image_size() {
        return Ok(false);
    }
    let mut file = ImageFile::open(image).map_err(io_error)?;
    match package::verify_image(package, &mut file, progress, cancelled) {
        Ok(()) => Ok(true),
        Err(ReleaseError::HashMismatch) => {
            drop(file);
            std::fs::remove_file(image).map_err(io_error)?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// Writes `bytes` to `path` beside the old copy and swaps it in with one rename, so a cut leaves the old file or the new.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), ReleaseError> {
    use std::io::Write as _;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".new");
    let tmp = PathBuf::from(tmp);
    let mut file = std::fs::File::create(&tmp).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.sync_all().map_err(io_error)?;
    drop(file);
    std::fs::rename(&tmp, path).map_err(io_error)
}

/// A file error in the system's words.
pub(crate) fn io_error(e: std::io::Error) -> ReleaseError {
    ReleaseError::Io(e.to_string())
}
