// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Owned handles and the one `DeviceIoControl` wrapper** every disk query goes through. Answers land in plain byte
//! buffers that `crate::parse` reads, so no structure is cast from a pointer.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

/// `text` as a NUL-terminated wide string.
pub fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain(Some(0)).collect()
}

/// The calling thread's last Windows error.
pub fn last_error() -> u32 {
    // SAFETY: GetLastError only reads the calling thread's error slot.
    unsafe { GetLastError() }
}

/// An open file or device handle, closed when dropped.
#[derive(Debug)]
pub struct Handle(HANDLE);

// SAFETY: a kernel handle is a process-wide number; Windows allows using it from any thread.
unsafe impl Send for Handle {}

impl Handle {
    /// Opens `path` (a device such as `\\.\PhysicalDrive3`) with `access`, shared for reading and writing.
    ///
    /// # Errors
    /// Windows' error number.
    pub fn open(path: &str, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> Result<Self, u32> {
        let name = wide(path);
        // SAFETY: `name` is NUL-terminated and outlives the call; no security attributes or template handle.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                flags,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(last_error())
        } else {
            Ok(Self(handle))
        }
    }

    /// The raw handle, for a call that borrows it.
    pub fn raw(&self) -> HANDLE {
        self.0
    }

    /// `DeviceIoControl` with `input` and an answer of up to `out.len()` bytes; returns how many bytes came back.
    ///
    /// # Errors
    /// Windows' error number.
    pub fn ioctl(&self, code: u32, input: &[u8], out: &mut [u8]) -> Result<usize, u32> {
        let mut returned = 0u32;
        let in_len = u32::try_from(input.len()).map_err(|_| crate::errors::INVALID_PARAMETER)?;
        let out_len = u32::try_from(out.len()).map_err(|_| crate::errors::INVALID_PARAMETER)?;
        let in_ptr = if input.is_empty() {
            ptr::null()
        } else {
            input.as_ptr().cast()
        };
        let out_ptr = if out.is_empty() {
            ptr::null_mut()
        } else {
            out.as_mut_ptr().cast()
        };
        // SAFETY: the buffers are valid for the lengths given (or null with length 0), the handle is open, and the call
        // is synchronous (no OVERLAPPED), so nothing is written after it returns.
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                in_ptr,
                in_len,
                out_ptr,
                out_len,
                &mut returned,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(last_error())
        } else {
            Ok(returned as usize)
        }
    }

    /// An ioctl answer read into an 8-byte-aligned buffer of `len` bytes, then read by `parse`.
    ///
    /// # Errors
    /// Windows' error number, or `INVALID_PARAMETER` when the answer can't be read.
    pub fn query<T>(
        &self,
        code: u32,
        input: &[u8],
        len: usize,
        parse: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<T, u32> {
        let mut words = vec![0u64; len.div_ceil(8)];
        let bytes = as_bytes_mut(&mut words);
        let got = self.ioctl(code, input, bytes)?;
        parse(&bytes[..got.min(bytes.len())]).ok_or(crate::errors::INVALID_PARAMETER)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A `u64` buffer seen as bytes (so ioctl answers are 8-byte aligned).
fn as_bytes_mut(words: &mut [u64]) -> &mut [u8] {
    let len = words.len() * 8;
    // SAFETY: any u64 buffer is a valid, aligned u8 buffer of eight times the length, borrowed for the same lifetime.
    unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), len) }
}
