// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Downloads with WinHTTP**: the core's `Fetch` over HTTPS only, with `Range: bytes=N-` when resuming. The status and
//! headers are read before any body byte (200 is the whole file, 206 the asked range); the address split and the answer's
//! meaning are portable (`crate::netparts`). Windows' own proxy settings apply.

use std::io;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use stickwriter::release::download::{Fetch, FetchError, Fetched};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CONTENT_RANGE, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};

use crate::errors::network_words;
use crate::netparts;
use crate::win::handle::{last_error, wide};

/// Each WinHTTP timeout (name lookup, connect, send, receive), in milliseconds.
const TIMEOUT_MS: i32 = 30_000;
/// The read buffer.
const CHUNK: usize = 256 << 10;

/// A WinHTTP handle, closed when dropped.
struct Internet(*mut core::ffi::c_void);

impl Internet {
    fn new(raw: *mut core::ffi::c_void) -> Result<Self, FetchError> {
        if raw.is_null() {
            Err(net_error())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn net_error() -> FetchError {
    FetchError::Network(network_words(last_error()))
}

fn check(ok: i32) -> Result<(), FetchError> {
    if ok == 0 { Err(net_error()) } else { Ok(()) }
}

/// The WinHTTP downloader: one session for every request, and the window's stop flag.
pub struct WinHttp {
    session: Internet,
    cancelled: Arc<AtomicBool>,
}

// SAFETY: a WinHTTP session handle may be used from any thread; this value is used by one thread at a time.
unsafe impl Send for WinHttp {}

impl WinHttp {
    /// A session with Windows' proxy settings and the timeouts above.
    ///
    /// # Errors
    /// WinHTTP's error in words.
    pub fn new(cancelled: Arc<AtomicBool>) -> Result<Self, FetchError> {
        let agent = wide(concat!("slipway/", env!("CARGO_PKG_VERSION")));
        // SAFETY: `agent` is NUL-terminated; no named proxy, no bypass list, synchronous mode.
        let raw = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        };
        let session = Internet::new(raw)?;
        // SAFETY: the session handle is open.
        check(unsafe {
            WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
        })?;
        Ok(Self { session, cancelled })
    }
}

/// A response header as text (`None` when it isn't there).
fn header(request: &Internet, level: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: the request is open, the buffer is valid for `len` bytes, no header index is asked for.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            level,
            ptr::null(),
            buf.as_mut_ptr().cast(),
            &mut len,
            ptr::null_mut(),
        )
    };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]))
}

fn sink_error(err: &io::Error) -> FetchError {
    if err.kind() == io::ErrorKind::Interrupted {
        FetchError::Cancelled
    } else {
        FetchError::Network(err.to_string())
    }
}

impl WinHttp {
    fn send(
        &self,
        url: &netparts::HttpsUrl,
        from: u64,
    ) -> Result<(Internet, Internet), FetchError> {
        let host = wide(&url.host);
        // SAFETY: the session is open and `host` is NUL-terminated.
        let connect =
            Internet::new(unsafe { WinHttpConnect(self.session.0, host.as_ptr(), url.port, 0) })?;
        let (verb, path) = (wide("GET"), wide(&url.path));
        // SAFETY: the connection is open; the strings are NUL-terminated; default version, no referrer, no accept types.
        let raw = unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb.as_ptr(),
                path.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        let request = Internet::new(raw)?;
        if let Some(range) = netparts::range_header(from) {
            let range = wide(&range);
            // SAFETY: the request is open and `range` is NUL-terminated (length -1 means "up to the NUL").
            check(unsafe {
                WinHttpAddRequestHeaders(
                    request.0,
                    range.as_ptr(),
                    u32::MAX,
                    WINHTTP_ADDREQ_FLAG_ADD,
                )
            })?;
        }
        // SAFETY: the request is open; no extra headers or body.
        check(unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) })?;
        // SAFETY: the request was sent.
        check(unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) })?;
        Ok((connect, request))
    }
}

impl Fetch for WinHttp {
    fn get(
        &mut self,
        url: &str,
        from: u64,
        start: &mut dyn FnMut(Fetched) -> io::Result<()>,
        sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<Fetched, FetchError> {
        let parts = netparts::https_url(url).map_err(FetchError::Network)?;
        let (_connect, request) = self.send(&parts, from)?;
        let status = header(&request, WINHTTP_QUERY_STATUS_CODE)
            .and_then(|s| s.trim().parse::<u16>().ok())
            .ok_or_else(|| {
                FetchError::Network("the update server's answer could not be read".into())
            })?;
        let length = header(&request, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.trim().parse::<u64>().ok());
        let range = header(&request, WINHTTP_QUERY_CONTENT_RANGE);
        let answer =
            netparts::answer(status, length, range.as_deref(), from).map_err(FetchError::Status)?;
        let fetched = || Fetched {
            total: answer.total,
            ranged: answer.ranged,
        };
        start(fetched()).map_err(|e| FetchError::Network(e.to_string()))?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(FetchError::Cancelled);
            }
            let mut got = 0u32;
            // SAFETY: the request is open and `buf` is valid for CHUNK bytes; the call is synchronous.
            check(unsafe {
                WinHttpReadData(request.0, buf.as_mut_ptr().cast(), CHUNK as u32, &mut got)
            })?;
            if got == 0 {
                return Ok(fetched());
            }
            sink(&buf[..got as usize]).map_err(|e| sink_error(&e))?;
        }
    }
}
