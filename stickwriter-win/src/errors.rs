// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **Windows' error numbers in plain words**: a disk error becomes the core's [`DiskError`], a download error a sentence.
//! The numbers are Windows' own (`winerror.h`), kept here as plain numbers so the mapping is tested on any host.

use stickwriter::DiskError;

/// `ERROR_FILE_NOT_FOUND`.
pub const FILE_NOT_FOUND: u32 = 2;
/// `ERROR_PATH_NOT_FOUND`.
pub const PATH_NOT_FOUND: u32 = 3;
/// `ERROR_ACCESS_DENIED`.
pub const ACCESS_DENIED: u32 = 5;
/// `ERROR_WRITE_PROTECT`.
pub const WRITE_PROTECT: u32 = 19;
/// `ERROR_NOT_READY`.
pub const NOT_READY: u32 = 21;
/// `ERROR_CRC` (a data error the stick reported).
pub const CRC: u32 = 23;
/// `ERROR_SECTOR_NOT_FOUND`.
pub const SECTOR_NOT_FOUND: u32 = 27;
/// `ERROR_WRITE_FAULT`.
pub const WRITE_FAULT: u32 = 29;
/// `ERROR_READ_FAULT`.
pub const READ_FAULT: u32 = 30;
/// `ERROR_GEN_FAILURE` (a device attached to the system is not functioning).
pub const GEN_FAILURE: u32 = 31;
/// `ERROR_SHARING_VIOLATION`.
pub const SHARING_VIOLATION: u32 = 32;
/// `ERROR_LOCK_VIOLATION`.
pub const LOCK_VIOLATION: u32 = 33;
/// `ERROR_HANDLE_EOF`.
pub const HANDLE_EOF: u32 = 38;
/// `ERROR_DEV_NOT_EXIST`.
pub const DEV_NOT_EXIST: u32 = 55;
/// `ERROR_INVALID_PARAMETER`.
pub const INVALID_PARAMETER: u32 = 87;
/// `ERROR_DISK_FULL`.
pub const DISK_FULL: u32 = 112;
/// `ERROR_NO_SUCH_DEVICE`.
pub const NO_SUCH_DEVICE: u32 = 433;
/// `ERROR_MEDIA_CHANGED`.
pub const MEDIA_CHANGED: u32 = 1110;
/// `ERROR_NO_MEDIA_IN_DRIVE`.
pub const NO_MEDIA_IN_DRIVE: u32 = 1112;
/// `ERROR_IO_DEVICE`.
pub const IO_DEVICE: u32 = 1117;
/// `ERROR_DEVICE_NOT_CONNECTED`.
pub const DEVICE_NOT_CONNECTED: u32 = 1167;
/// `ERROR_DEVICE_REMOVED`.
pub const DEVICE_REMOVED: u32 = 1617;

/// A failed disk access as the core's [`DiskError`], in plain words.
pub fn disk_error(code: u32) -> DiskError {
    match code {
        WRITE_PROTECT => DiskError::WriteProtected,
        NOT_READY | DEVICE_NOT_CONNECTED | NO_SUCH_DEVICE | FILE_NOT_FOUND | PATH_NOT_FOUND
        | DEV_NOT_EXIST | MEDIA_CHANGED | NO_MEDIA_IN_DRIVE | DEVICE_REMOVED => DiskError::Gone,
        SECTOR_NOT_FOUND | HANDLE_EOF | INVALID_PARAMETER | DISK_FULL => DiskError::OutOfRange,
        other => DiskError::Io(words(other)),
    }
}

/// A Windows error number in plain words, with the number at the end for a support question.
pub fn words(code: u32) -> String {
    let text = match code {
        ACCESS_DENIED => {
            "Windows refused access to the stick (the stick writer needs administrator rights)"
        }
        SHARING_VIOLATION | LOCK_VIOLATION => {
            "another program is using the stick: close any File Explorer window or program that has it open, then try \
             again"
        }
        CRC | READ_FAULT | WRITE_FAULT => {
            "the stick could not read or write part of itself: it may be worn out"
        }
        GEN_FAILURE | IO_DEVICE => {
            "the stick stopped answering: plug it in again (another USB port may help)"
        }
        WRITE_PROTECT => {
            "the stick is write-protected: slide its lock switch off, or use another stick"
        }
        NOT_READY | DEVICE_NOT_CONNECTED | NO_SUCH_DEVICE | FILE_NOT_FOUND | PATH_NOT_FOUND
        | DEV_NOT_EXIST | MEDIA_CHANGED | NO_MEDIA_IN_DRIVE | DEVICE_REMOVED => {
            "the stick was removed"
        }
        SECTOR_NOT_FOUND | HANDLE_EOF | INVALID_PARAMETER | DISK_FULL => {
            "an access outside the stick"
        }
        _ => "Windows reported an unexpected error",
    };
    format!("{text} (Windows error {code})")
}

/// A download error (WinHTTP's numbers, 12001 to 12192) in plain words.
pub fn network_words(code: u32) -> String {
    let text = match code {
        12002 => "the update server took too long to answer",
        12005 | 12006 => "the update server's address is not valid",
        12007 => "the update server's name could not be found: check the internet connection",
        12029 => "could not connect to the update server: check the internet connection",
        12030 | 12031 | 12152 => "the connection to the update server was cut",
        12037 | 12038 | 12044 | 12045 | 12169 | 12175 | 12057 => {
            "the update server's certificate could not be checked (is the computer's date right?)"
        }
        12156 | 12178 | 12166 => "a proxy server refused the download",
        _ => "the download failed",
    };
    format!("{text} (Windows error {code})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_protect_is_its_own_case() {
        assert_eq!(disk_error(WRITE_PROTECT), DiskError::WriteProtected);
        assert!(words(WRITE_PROTECT).contains("lock switch"));
    }

    #[test]
    fn a_removed_stick_reads_as_gone() {
        for code in [
            NOT_READY,
            DEVICE_NOT_CONNECTED,
            NO_SUCH_DEVICE,
            FILE_NOT_FOUND,
            DEV_NOT_EXIST,
            MEDIA_CHANGED,
        ] {
            assert_eq!(disk_error(code), DiskError::Gone, "{code}");
        }
    }

    #[test]
    fn misaligned_or_past_the_end_is_out_of_range() {
        for code in [INVALID_PARAMETER, SECTOR_NOT_FOUND, HANDLE_EOF] {
            assert_eq!(disk_error(code), DiskError::OutOfRange, "{code}");
        }
    }

    #[test]
    fn the_rest_carry_plain_words_and_the_number() {
        let DiskError::Io(text) = disk_error(ACCESS_DENIED) else {
            panic!("access denied is an Io error");
        };
        assert!(
            text.contains("administrator") && text.ends_with("(Windows error 5)"),
            "{text}"
        );
        let DiskError::Io(text) = disk_error(SHARING_VIOLATION) else {
            panic!("a sharing violation is an Io error");
        };
        assert!(
            text.contains("another program is using the stick"),
            "{text}"
        );
        let DiskError::Io(text) = disk_error(CRC) else {
            panic!("a CRC error is an Io error");
        };
        assert!(text.contains("worn out"), "{text}");
        let DiskError::Io(text) = disk_error(4242) else {
            panic!("an unknown code is an Io error");
        };
        assert_eq!(
            text,
            "Windows reported an unexpected error (Windows error 4242)"
        );
    }

    #[test]
    fn network_errors_in_words() {
        assert!(network_words(12007).contains("internet connection"));
        assert!(network_words(12175).contains("certificate"));
        assert!(network_words(12002).contains("too long"));
        assert_eq!(
            network_words(12999),
            "the download failed (Windows error 12999)"
        );
    }
}
