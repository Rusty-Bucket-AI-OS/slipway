// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The shell between the window and the state machine**: inputs go in, effects come out and are carried out here (the
//! worker, the file dialog, the browser, closing). The app lives in a thread-local of the window's thread and is never
//! borrowed while a modal dialog runs, since the dialog pumps the window's messages.

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, SW_SHOWNORMAL};

use crate::ui::draw::Frame;
use crate::ui::{Effect, Event, Input, State};
use crate::win::handle::wide;
use crate::win::paint::Painter;
use crate::win::worker::Worker;

/// Everything the window keeps.
pub struct App {
    /// The state machine.
    pub state: State,
    /// The background work.
    pub worker: Worker,
    /// The GDI painter and its fonts.
    pub painter: Painter,
    /// The last painted frame (for hit-testing clicks).
    pub frame: Frame,
    /// The window's DPI.
    pub dpi: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Installs the app for this (the window's) thread.
pub fn install(app: App) {
    APP.with(|cell| *cell.borrow_mut() = Some(app));
}

/// Runs `f` on the app, if it is installed and not already borrowed.
pub fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Feeds an input and carries out what it asks for.
pub(crate) fn feed(hwnd: HWND, input: Input) {
    let effects = with_app(|app| app.state.update(input)).unwrap_or_default();
    // SAFETY: `hwnd` is this thread's window; a null rectangle repaints all of it.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    for effect in effects {
        apply(hwnd, effect);
    }
}

fn apply(hwnd: HWND, effect: Effect) {
    match effect {
        Effect::ListDisks => {
            with_app(|app| app.worker.list_disks());
        }
        Effect::ChooseFile => {
            let chosen = choose_file(hwnd);
            feed(hwnd, Input::Backend(Event::FileChosen(chosen)));
        }
        Effect::StartCheck { source } => {
            with_app(|app| app.worker.start_check(source));
        }
        Effect::StartWrite { disk } => {
            with_app(|app| app.worker.start_write(disk));
        }
        Effect::Cancel => {
            with_app(|app| app.worker.cancel());
        }
        Effect::OpenLink(url) => open_link(hwnd, url),
        // SAFETY: `hwnd` is this thread's window.
        Effect::Close => unsafe {
            DestroyWindow(hwnd);
        },
    }
}

/// Shows the file dialog for a `.img` (no app borrow is held: the dialog pumps the window's messages).
fn choose_file(hwnd: HWND) -> Option<PathBuf> {
    let filter: Vec<u16> = "Disk images (*.img)\0*.img\0All files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = wide("Choose a Rusty Bucket .img file");
    let mut file = vec![0u16; 32_768];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: every pointer in `ofn` points into a buffer that outlives the call, with its length given.
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..end])))
}

fn open_link(hwnd: HWND, url: &str) {
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: the strings are NUL-terminated; no parameters or directory.
    unsafe {
        ShellExecuteW(
            hwnd,
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
}
