// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The plain Win32 window**: one class, one window sized from the theme at its DPI (per-monitor aware through the
//! manifest), keys and clicks into the state machine, the backend's wake-up message, and USB arrivals and removals
//! refreshing the list.

use std::ptr;

use theme::DEEP_SEA;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetErrorMode,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    GetClientRect, GetMessageW, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage, RegisterClassExW,
    SW_SHOW, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, ShowWindow, TranslateMessage, WM_CLOSE,
    WM_DESTROY, WM_DEVICECHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_PAINT,
    WM_SIZE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

use crate::ui::{Input, Key, State, view, words};
use crate::win::handle::wide;
use crate::win::paint::Painter;
use crate::win::shell::{self, App};
use crate::win::worker::{WM_BACKEND, Worker};

/// `DBT_DEVNODES_CHANGED`, `DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE`: a stick came or went.
const DEVICE_EVENTS: [usize; 3] = [0x0007, 0x8000, 0x8004];

fn key_of(vk: u16) -> Option<Key> {
    // SAFETY: GetKeyState only reads this thread's keyboard state.
    let shift = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
    Some(match vk {
        VK_TAB if shift => Key::ShiftTab,
        VK_TAB => Key::Tab,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_ESCAPE => Key::Esc,
        _ => return None,
    })
}

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let mut client = RECT::default();
    // SAFETY: `hwnd` is this thread's window, `ps` and `client` are valid out structures; EndPaint pairs BeginPaint.
    unsafe {
        let hdc = BeginPaint(hwnd, &mut ps);
        GetClientRect(hwnd, &mut client);
        let (w, h) = (client.right - client.left, client.bottom - client.top);
        shell::with_app(|app| {
            app.frame = view::view(&app.state, &DEEP_SEA, w, h, app.dpi);
            app.painter.paint(hdc, &app.frame, w, h);
        });
        EndPaint(hwnd, &ps);
    }
}

/// Resizes the window so its client area is the theme's preferred size at `dpi`.
fn fit(hwnd: HWND, dpi: u32) {
    let (w, h) = view::preferred_size(&DEEP_SEA, dpi);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    // SAFETY: `r` is a valid rectangle and `hwnd` this thread's window.
    unsafe {
        AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, 0, dpi);
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOMOVE | SWP_NOZORDER,
        );
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        // SAFETY: `hwnd` is this window; a null rectangle repaints all of it.
        WM_SIZE => unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
        },
        WM_KEYDOWN => match key_of(wparam as u16) {
            Some(key) => shell::feed(hwnd, Input::Key(key)),
            None => return default(hwnd, msg, wparam, lparam),
        },
        WM_LBUTTONUP => {
            let (x, y) = (
                i32::from(lparam as u16 as i16),
                i32::from((lparam >> 16) as u16 as i16),
            );
            if let Some(control) = shell::with_app(|app| app.frame.hit(x, y)).flatten() {
                shell::feed(hwnd, Input::Click(control));
            }
        }
        WM_BACKEND => {
            let events = shell::with_app(|app| app.worker.drain()).unwrap_or_default();
            for event in events {
                shell::feed(hwnd, Input::Backend(event));
            }
        }
        WM_DEVICECHANGE if DEVICE_EVENTS.contains(&wparam) => {
            shell::with_app(|app| app.worker.list_disks());
        }
        WM_DPICHANGED => {
            shell::with_app(|app| app.dpi = u32::from((wparam >> 16) as u16));
            let r = lparam as *const RECT;
            // SAFETY: for WM_DPICHANGED, lparam points at the suggested window rectangle, valid during this message.
            unsafe {
                let r = *r;
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER,
                );
            }
        }
        WM_CLOSE => shell::feed(hwnd, Input::CloseRequested),
        // SAFETY: ends this thread's message loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return default(hwnd, msg, wparam, lparam),
    }
    0
}

fn default(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the message came to this window procedure and is passed on unchanged.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Opens the window and runs until it closes; returns the exit code.
pub fn run() -> i32 {
    crate::win::fonts::register();
    let class = wide("RustyBucketSlipway");
    let title = wide(words::NAME);
    // SAFETY: plain calls with NUL-terminated strings that outlive them; the class structure is fully set.
    let hwnd = unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
        let instance = GetModuleHandleW(ptr::null());
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return 1;
        }
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return 1;
    }
    // SAFETY: `hwnd` is the window just made.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let (state, first) = State::new();
    shell::install(App {
        state,
        worker: Worker::new(hwnd),
        painter: Painter::default(),
        frame: Default::default(),
        dpi,
    });
    fit(hwnd, dpi);
    for effect in first {
        if effect == crate::ui::Effect::ListDisks {
            shell::with_app(|app| app.worker.list_disks());
        }
    }
    message_loop(hwnd)
}

fn message_loop(hwnd: HWND) -> i32 {
    let mut msg = MSG::default();
    // SAFETY: the standard loop on this thread's queue with a valid MSG structure.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}
