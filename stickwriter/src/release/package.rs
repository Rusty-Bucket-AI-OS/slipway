// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The stick package**: `stick.rbpkg`, the update client's signed envelope ([`rb_update::package::Package`], the same
//! release key) around a manifest whose one component is the stick image, `rusty-bucket.img`.
//!
//! A stick package must hold **exactly one component, the image, and no delta lines**: anything else in it would be signed
//! but never checked, so it is refused rather than ignored. The image is checked by streaming it through the update
//! client's [`PackageVerifier`] (its exact size and SHA-256). A local image must have its `stick.rbpkg` beside it
//! ([`open_local`]); without it there is nothing to check the image against, and it isn't written.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use rb_update::manifest::{Component, MAX_MANIFEST, Manifest};
use rb_update::package::{Package, PinnedKeys};
use rb_update::stream::PackageVerifier;

use super::{ReleaseError, io_error};
use crate::image::ImageSource;
use crate::progress::{Progress, Stage};

/// The stick package's file name, on the server and beside a local image.
pub const STICK_PACKAGE: &str = "stick.rbpkg";
/// The image's component name, and its file name on the server.
pub const IMAGE_COMPONENT: &str = "rusty-bucket.img";
/// How much of the image is read at a time while it is checked.
const PIECE: usize = 4 << 20;
/// The largest stick package read (the envelope header and the largest manifest).
const MAX_PACKAGE: u64 = 512 + MAX_MANIFEST as u64;

/// A stick package whose signature verified and whose manifest holds the image alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickPackage {
    /// The name of the pinned key that signed it.
    pub key: String,
    /// Its manifest.
    pub manifest: Manifest,
}

impl StickPackage {
    /// Opens a stick package: the signature against `keys` first ([`Package::open`]), then the manifest, which must hold
    /// exactly one component, [`IMAGE_COMPONENT`], and no deltas.
    ///
    /// # Errors
    /// The update client's refusal in plain words, or [`ReleaseError::NotStickPackage`].
    pub fn open(bytes: &[u8], keys: &PinnedKeys) -> Result<Self, ReleaseError> {
        let Package { key, manifest } = Package::open(bytes, keys)?;
        let only_image = matches!(manifest.components.as_slice(), [c] if c.name == IMAGE_COMPONENT);
        if !only_image || !manifest.deltas.is_empty() {
            return Err(ReleaseError::NotStickPackage);
        }
        Ok(Self { key, manifest })
    }

    /// The image's component (its size and hash).
    pub fn image(&self) -> Option<&Component> {
        self.manifest
            .components
            .iter()
            .find(|c| c.name == IMAGE_COMPONENT)
    }

    /// The image's size in bytes.
    pub fn image_size(&self) -> u64 {
        self.image().map_or(0, |c| c.size)
    }
}

/// Where a local image's stick package must be: `stick.rbpkg` in the image's folder.
pub fn package_beside(image: &Path) -> PathBuf {
    image
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(STICK_PACKAGE)
}

/// Opens the stick package beside a local `image` (it doesn't check the image: [`verify_image`] does).
///
/// # Errors
/// [`ReleaseError::MissingImage`], [`ReleaseError::MissingPackage`], a file error, or the package's refusal.
pub fn open_local(image: &Path, keys: &PinnedKeys) -> Result<StickPackage, ReleaseError> {
    if !image.is_file() {
        return Err(ReleaseError::MissingImage);
    }
    let expected = package_beside(image);
    let file = match std::fs::File::open(&expected) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ReleaseError::MissingPackage { expected });
        }
        Err(e) => return Err(io_error(e)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_PACKAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    StickPackage::open(&bytes, keys)
}

/// Checks `image` against the package: streamed through the update client's [`PackageVerifier`] in 4 MiB pieces, which
/// checks the exact size and the SHA-256. Reports [`Stage::Checking`] progress and stops between pieces when
/// `cancelled` says so.
///
/// # Errors
/// [`ReleaseError::HashMismatch`] for a wrong size or hash, [`ReleaseError::Cancelled`], or a read error.
pub fn verify_image<I: ImageSource + ?Sized>(
    package: &StickPackage,
    image: &mut I,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), ReleaseError> {
    let total = image.len();
    let mut verifier = PackageVerifier::new(&package.manifest);
    let mut stream = verifier.begin(IMAGE_COMPONENT)?;
    let mut buf = vec![0u8; usize::try_from(total).map_or(PIECE, |t| t.min(PIECE))];
    let mut done = 0u64;
    progress(Progress {
        stage: Stage::Checking,
        done,
        total,
    });
    while done < total {
        if cancelled() {
            return Err(ReleaseError::Cancelled);
        }
        let n = usize::try_from(total - done).map_or(buf.len(), |left| left.min(buf.len()));
        let piece = &mut buf[..n];
        image
            .read_at(done, piece)
            .map_err(|e| ReleaseError::Io(format!("the image couldn't be read: {e}")))?;
        stream
            .update(piece)
            .map_err(|_| ReleaseError::HashMismatch)?;
        done += n as u64;
        progress(Progress {
            stage: Stage::Checking,
            done,
            total,
        });
    }
    stream.finish().map_err(|_| ReleaseError::HashMismatch)?;
    verifier.finish()?;
    Ok(())
}
