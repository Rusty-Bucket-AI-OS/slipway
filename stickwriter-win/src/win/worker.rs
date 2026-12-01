// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The worker threads, and every call into the core**: listing the disks, getting and checking the image
//! (`release::fetch_latest` or `release::package::open_local`, then `verify_image` on the held-open file), and writing it
//! (`write::write_image` on the raw stick with its volumes locked). Each reports back as an [`Event`] in a queue, with a
//! posted message that wakes the window.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use stickwriter::release::{self, ReleaseError, package};
use stickwriter::write::{self, WriteError, WriteOptions};
use stickwriter::{ImageSource, Progress};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::identity::DiskIdentity;
use crate::ui::{Event, Source};
use crate::win::http::WinHttp;
use crate::win::image::LockedImage;
use crate::win::rawdisk::RawDisk;
use crate::win::{devices, volume};

/// The message that tells the window events are waiting.
pub const WM_BACKEND: u32 = WM_APP + 1;

struct Shared {
    hwnd: isize,
    queue: Mutex<VecDeque<Event>>,
    cancelled: Arc<AtomicBool>,
    image: Mutex<Option<LockedImage>>,
}

impl Shared {
    fn post(&self, event: Event) {
        {
            let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
            // Only the latest progress matters: a slow window never falls behind.
            if matches!(event, Event::Progress(_))
                && matches!(queue.back(), Some(Event::Progress(_)))
            {
                queue.pop_back();
            }
            queue.push_back(event);
        }
        // SAFETY: posting to a window handle is allowed from any thread; a closed window just drops the message.
        unsafe { PostMessageW(self.hwnd as HWND, WM_BACKEND, 0, 0) };
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// The window's handle on the background work.
pub struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    /// A worker that wakes `hwnd`.
    pub fn new(hwnd: HWND) -> Self {
        let shared = Shared {
            hwnd: hwnd as isize,
            queue: Mutex::new(VecDeque::new()),
            cancelled: Arc::new(AtomicBool::new(false)),
            image: Mutex::new(None),
        };
        Self {
            shared: Arc::new(shared),
        }
    }

    /// The events waiting, oldest first.
    pub fn drain(&self) -> Vec<Event> {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }

    /// Lists the disks in the background.
    pub fn list_disks(&self) {
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            shared.post(match devices::list() {
                Ok(disks) => Event::DisksListed(disks),
                Err(reason) => Event::DisksFailed(reason),
            });
        });
    }

    /// Asks the running check or write to stop.
    pub fn cancel(&self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
    }

    /// Gets and checks the image in the background.
    pub fn start_check(&self, source: Source) {
        let shared = Arc::clone(&self.shared);
        shared.cancelled.store(false, Ordering::Relaxed);
        thread::spawn(move || {
            let event = match check(&shared, &source) {
                Ok((image, label)) => {
                    let size = image.len();
                    *shared.image.lock().unwrap_or_else(PoisonError::into_inner) = Some(image);
                    Event::CheckDone { size, label }
                }
                Err(err) => Event::CheckFailed {
                    cancelled: matches!(err, ReleaseError::Cancelled),
                    reason: capitalized(&err.to_string()),
                },
            };
            shared.post(event);
        });
    }

    /// Writes the checked image to `disk` in the background.
    pub fn start_write(&self, disk: DiskIdentity) {
        let shared = Arc::clone(&self.shared);
        shared.cancelled.store(false, Ordering::Relaxed);
        thread::spawn(move || {
            let event = match write_to(&shared, &disk) {
                Ok(()) => Event::WriteDone,
                Err((reason, cancelled)) => Event::WriteFailed {
                    reason: capitalized(&reason),
                    cancelled,
                },
            };
            shared.post(event);
        });
    }
}

/// The first letter in capitals (the core's messages are sentence parts).
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Where downloads go (kept, so a stopped download resumes).
fn download_dir() -> PathBuf {
    std::env::temp_dir().join("rusty-bucket-stick")
}

fn check(shared: &Shared, source: &Source) -> Result<(LockedImage, String), ReleaseError> {
    let keys = release::keys::release_keys()?;
    let mut progress = |p: Progress| shared.post(Event::Progress(p));
    let cancelled = || shared.cancelled();
    let (path, package, label) = match source {
        Source::Latest => {
            let mut fetch =
                WinHttp::new(Arc::clone(&shared.cancelled)).map_err(ReleaseError::Download)?;
            let dir = download_dir();
            std::fs::create_dir_all(&dir).map_err(|e| ReleaseError::Io(e.to_string()))?;
            let got = release::fetch_latest(
                &mut fetch,
                release::UPDATE_BASE,
                &dir,
                &keys,
                &mut progress,
                &cancelled,
            )?;
            (
                got.image,
                got.package,
                format!("Rusty Bucket {}", got.version),
            )
        }
        Source::File(path) => {
            let package = package::open_local(path, &keys)?;
            let label = format!("Rusty Bucket {}", package.manifest.os_version);
            (path.clone(), package, label)
        }
    };
    // Checked again on the held-open file, so what is written is exactly what was checked.
    let mut image = LockedImage::open(&path).map_err(|e| ReleaseError::Io(e.to_string()))?;
    package::verify_image(&package, &mut image, &mut progress, &cancelled)?;
    Ok((image, label))
}

fn write_to(shared: &Shared, chosen: &DiskIdentity) -> Result<(), (String, bool)> {
    let mut slot = shared.image.lock().unwrap_or_else(PoisonError::into_inner);
    let image = slot.as_mut().ok_or((
        "the image is no longer checked: check it again".to_string(),
        false,
    ))?;
    if image_on_disk(image.path(), chosen.number) {
        return Err((
            "the image file is on the stick you picked: copy it to this computer first".to_string(),
            false,
        ));
    }
    let mut disk = RawDisk::open(chosen).map_err(|r| (r, false))?;
    let locked = volume::lock_disk(chosen.number).map_err(|r| (r, false))?;
    let mut progress = |p: Progress| shared.post(Event::Progress(p));
    let cancelled = || shared.cancelled();
    let result = write::write_image(
        &mut disk,
        image,
        &WriteOptions::default(),
        &mut progress,
        &cancelled,
    );
    disk.update_properties();
    drop(disk);
    drop(locked);
    match result {
        Ok(()) => Ok(()),
        Err(WriteError::Cancelled) => Err((String::new(), true)),
        Err(err) => Err((err.to_string(), false)),
    }
}

fn image_on_disk(path: &Path, disk: u32) -> bool {
    volume::disks_of_file(path).contains(&disk)
}
