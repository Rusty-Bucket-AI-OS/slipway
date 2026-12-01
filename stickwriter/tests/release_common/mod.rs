// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared set-up for the release tests: the update crate's throwaway test key, signed stick packages and indexes, a fake
//! server and temporary folders.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rb_update::index::{Channel, Index, Release, SignedIndex};
use rb_update::manifest::{Component, Manifest};
use rb_update::package::{Package, PinnedKey, PinnedKeys};
use rb_update::version::OsVersion;
use sha2::{Digest, Sha256};
use stickwriter::release::download::{Fetch, FetchError, Fetched};
use stickwriter::release::package::IMAGE_COMPONENT;

/// The update crate's throwaway test key (never a real one).
pub const SEED: [u8; 32] = [7; 32];
/// Another key, which nothing pins.
pub const OTHER_SEED: [u8; 32] = [9; 32];
/// The test key's name.
pub const KEY: &str = "rb-test";
/// What the stick writer accepts: Rusty Bucket on x86-64.
pub const TARGET: rb_update::target::Target = stickwriter::release::keys::RELEASE_TARGET;
/// The fake server's folder.
pub const BASE: &str = "https://updates.example/rusty-bucket/";

pub fn pinned() -> PinnedKeys {
    PinnedKeys::new(
        vec![PinnedKey {
            name: KEY.into(),
            public: Package::public_key(&SEED),
        }],
        TARGET,
    )
    .expect("keys")
}

pub fn v(major: u16, minor: u16, patch: u16) -> OsVersion {
    OsVersion {
        major,
        minor,
        patch,
    }
}

/// A deterministic image of `len` bytes (a few hundred KiB: realistic in shape, small in size).
pub fn image(tag: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| ((i as u32).wrapping_mul(2_654_435_761) >> 13) as u8 ^ tag)
        .collect()
}

pub fn sha(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn component(name: &str, data: &[u8]) -> Component {
    Component {
        name: name.into(),
        size: data.len() as u64,
        sha256: sha(data),
    }
}

/// The manifest of a stick package for `image`.
pub fn stick_manifest(version: OsVersion, sequence: u64, image: &[u8]) -> Manifest {
    Manifest {
        target: TARGET,
        os_version: version,
        sequence,
        from: None,
        components: vec![component(IMAGE_COMPONENT, image)],
        deltas: vec![],
    }
}

/// A stick package for `image`, signed with `seed`.
pub fn stick_package_with(
    seed: &[u8; 32],
    version: OsVersion,
    sequence: u64,
    image: &[u8],
) -> Vec<u8> {
    Package::sign(
        &stick_manifest(version, sequence, image).to_bytes(),
        KEY,
        seed,
    )
}

/// A stick package for `image`, signed with the test key.
pub fn stick_package(version: OsVersion, sequence: u64, image: &[u8]) -> Vec<u8> {
    stick_package_with(&SEED, version, sequence, image)
}

/// One index release: version, sequence, paused.
pub type Entry = (OsVersion, u64, bool);

/// An index of `channels` (name, releases newest first), signed with `seed`.
pub fn index_with(seed: &[u8; 32], channels: &[(&str, &[Entry])]) -> Vec<u8> {
    let channels = channels
        .iter()
        .map(|(name, releases)| Channel {
            name: (*name).into(),
            releases: releases
                .iter()
                .map(|&(version, sequence, paused)| Release {
                    version,
                    sequence,
                    percent: 10,
                    waves: 1,
                    paused,
                    package_sha256: [sequence as u8; 32],
                    package_size: 1000,
                    from: None,
                })
                .collect(),
        })
        .collect();
    let index = Index {
        target: TARGET,
        sequence: 5,
        channels,
    };
    SignedIndex::sign(&index.to_bytes(), KEY, seed)
}

/// An index signed with the test key.
pub fn index(channels: &[(&str, &[Entry])]) -> Vec<u8> {
    index_with(&SEED, channels)
}

/// A fake update server: a map of URL to bytes, with switches.
#[derive(Default)]
pub struct FakeFetch {
    /// The files.
    pub files: HashMap<String, Vec<u8>>,
    /// Bytes per body chunk (0 means 64 KiB).
    pub chunk: usize,
    /// Cut the next body after this many bytes, with a network error (once).
    pub cut_after: Option<u64>,
    /// When set, the cut waits for a request for this URL.
    pub cut_url: Option<String>,
    /// Answer every range request with the whole body.
    pub ignore_ranges: bool,
    /// Answer every request with this status.
    pub status: Option<u16>,
    /// Every request: the URL and the `from` asked for.
    pub requests: Vec<(String, u64)>,
}

impl FakeFetch {
    pub fn with(files: &[(&str, &[u8])]) -> Self {
        Self {
            files: files
                .iter()
                .map(|(u, b)| ((*u).to_owned(), b.to_vec()))
                .collect(),
            ..Self::default()
        }
    }

    /// The requests for `url`.
    pub fn asked(&self, url: &str) -> Vec<u64> {
        self.requests
            .iter()
            .filter(|(u, _)| u == url)
            .map(|(_, f)| *f)
            .collect()
    }
}

impl Fetch for FakeFetch {
    fn get(
        &mut self,
        url: &str,
        from: u64,
        start_cb: &mut dyn FnMut(Fetched) -> io::Result<()>,
        sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<Fetched, FetchError> {
        self.requests.push((url.to_owned(), from));
        if let Some(code) = self.status {
            return Err(FetchError::Status(code));
        }
        let file = self.files.get(url).ok_or(FetchError::Status(403))?;
        let ranged = from > 0 && !self.ignore_ranges;
        let at = if ranged { from as usize } else { 0 };
        let body = file.get(at..).ok_or(FetchError::Status(416))?;
        let fetched = Fetched {
            total: Some(body.len() as u64),
            ranged,
        };
        start_cb(fetched).map_err(|e| FetchError::Network(e.to_string()))?;
        let cut_here = self.cut_url.as_deref().is_none_or(|u| u == url);
        let cut = if cut_here {
            self.cut_after.take()
        } else {
            None
        };
        let limit = cut.map_or(body.len(), |n| body.len().min(n as usize));
        let chunk = if self.chunk == 0 {
            64 << 10
        } else {
            self.chunk
        };
        for piece in body[..limit].chunks(chunk) {
            sink(piece).map_err(|e| FetchError::Network(e.to_string()))?;
        }
        if limit < body.len() {
            return Err(FetchError::Network("the connection was reset".into()));
        }
        Ok(fetched)
    }
}

/// A temporary folder under the system's, unique to the test, removed when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(test: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("rb-stickwriter-{test}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Progress reports thrown away.
pub fn quiet(_: stickwriter::Progress) {}

/// Never cancelled.
pub fn go_on() -> bool {
    false
}
