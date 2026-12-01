// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AUD-2026-11-15-196: the Linux stick writer writes through [`stickwriter::file::FileDisk`]. Here into an image file in the
//! system's temporary folder (never a device): the whole write, read back and checked, leaves a stick that checks out; a write
//! past the end and a sector size other than 512 or 4096 are refused.

#![cfg(unix)]

mod disk_common;

use std::fs::OpenOptions;

use disk_common::{SS, new_image};
use stickwriter::disk::{Disk, DiskError};
use stickwriter::file::FileDisk;
use stickwriter::gpt::check_disk;

fn file(tag: &str, bytes: u64) -> (std::path::PathBuf, std::fs::File) {
    let path = std::env::temp_dir().join(format!("rb-stick-{tag}-{}.img", std::process::id()));
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .expect("a scratch file");
    f.set_len(bytes).expect("sized");
    (path, f)
}

#[test]
fn an_image_written_to_a_file_disk_checks_out() {
    let img = new_image();
    let sectors = img.sectors() + 4096;
    let (path, f) = file("ok", sectors * SS as u64);
    let mut disk = FileDisk::new(f, SS as u32, sectors * SS as u64).expect("a disk");
    let options = stickwriter::write::WriteOptions {
        chunk_bytes: 64 << 10,
        identity: None,
    };
    stickwriter::write::write_image(
        &mut disk,
        &mut img.bytes.as_slice(),
        &options,
        &mut |_| {},
        &|| false,
    )
    .expect("written and read back");
    assert_eq!(check_disk(&mut disk), Ok(()));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_file_disk_refuses_what_lies_outside_it() {
    let (path, f) = file("range", 8 * 512);
    let mut disk = FileDisk::new(f, 512, 8 * 512).expect("a disk");
    assert_eq!(disk.sector_count(), 8);
    assert_eq!(disk.write(8, &[0u8; 512]), Err(DiskError::OutOfRange));
    assert_eq!(
        disk.write(0, &[0u8; 100]),
        Err(DiskError::OutOfRange),
        "not a whole sector"
    );
    disk.write(7, &[7u8; 512]).expect("the last sector");
    disk.flush().expect("flushed");
    let mut back = [0u8; 512];
    disk.read(7, &mut back).expect("read");
    assert_eq!(back, [7u8; 512]);
    let other = OpenOptions::new().read(true).open(&path).expect("open");
    assert!(FileDisk::new(other, 1000, 8 * 512).is_err());
    let _ = std::fs::remove_file(path);
}
