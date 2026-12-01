// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// A descriptor as a SanDisk stick returns it: the fixed part, then the space-padded strings.
fn descriptor(removable: bool, bus: u32, serial_offset_zero: bool) -> Vec<u8> {
    let mut b = vec![0u8; 40];
    let strings: [&[u8]; 3] = [b"  SanDisk ", b" Ultra           ", b"4C530001234"];
    let mut offsets = [0u32; 3];
    for (i, s) in strings.iter().enumerate() {
        offsets[i] = b.len() as u32;
        b.extend_from_slice(s);
        b.push(0);
    }
    b[0..4].copy_from_slice(&40u32.to_le_bytes());
    let size = b.len() as u32;
    b[4..8].copy_from_slice(&size.to_le_bytes());
    b[10] = u8::from(removable);
    b[12..16].copy_from_slice(&offsets[0].to_le_bytes());
    b[16..20].copy_from_slice(&offsets[1].to_le_bytes());
    let serial = if serial_offset_zero { 0 } else { offsets[2] };
    b[24..28].copy_from_slice(&serial.to_le_bytes());
    b[28..32].copy_from_slice(&bus.to_le_bytes());
    b.resize(1024, 0xEE);
    b
}

#[test]
fn reads_a_usb_stick_descriptor() {
    let d = device_descriptor(&descriptor(true, 7, false)).unwrap();
    assert_eq!(
        d,
        DeviceDescriptor {
            removable: true,
            bus_type: 7,
            vendor: "SanDisk".into(),
            product: "Ultra".into(),
            serial: "4C530001234".into(),
        }
    );
}

#[test]
fn a_zero_offset_is_no_string_and_fixed_is_not_removable() {
    let d = device_descriptor(&descriptor(false, 17, true)).unwrap();
    assert!(!d.removable);
    assert_eq!(d.bus_type, 17);
    assert_eq!(d.serial, "");
}

#[test]
fn offsets_past_the_reported_size_read_as_empty() {
    let mut b = descriptor(true, 7, false);
    b[12..16].copy_from_slice(&5000u32.to_le_bytes());
    assert_eq!(device_descriptor(&b).unwrap().vendor, "");
    assert_eq!(
        device_descriptor(&b[..20]),
        None,
        "shorter than the fixed part"
    );
}

#[test]
fn reads_numbers_lengths_and_sector_sizes() {
    let mut number = [0u8; 12];
    number[4..8].copy_from_slice(&3u32.to_le_bytes());
    assert_eq!(device_number(&number), Some(3));
    assert_eq!(device_number(&number[..6]), None);
    assert_eq!(
        length_info(&32_000_000_000i64.to_le_bytes()),
        Some(32_000_000_000)
    );
    assert_eq!(length_info(&(-1i64).to_le_bytes()), None);
    let mut geometry = [0u8; 32];
    geometry[20..24].copy_from_slice(&4096u32.to_le_bytes());
    assert_eq!(sector_size(&geometry), Some(4096));
    geometry[20..24].copy_from_slice(&520u32.to_le_bytes());
    assert_eq!(sector_size(&geometry), None, "not a power of two");
    geometry[20..24].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(sector_size(&geometry), None);
}

#[test]
fn reads_volume_extents() {
    let mut b = vec![0u8; 8 + 2 * 24];
    b[0..4].copy_from_slice(&2u32.to_le_bytes());
    b[8..12].copy_from_slice(&1u32.to_le_bytes());
    b[32..36].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(extent_disks(&b), Some(vec![1, 4]));
    assert_eq!(extent_disks(&b[..34]), None, "a cut answer is not read");
}

#[test]
fn splits_wide_string_lists_and_reads_letters() {
    let wide: Vec<u16> = "C:\\\0E:\\\0\0junk".encode_utf16().collect();
    assert_eq!(
        multi_sz(&wide),
        vec!["C:\\".to_string(), "E:\\".to_string()]
    );
    assert_eq!(multi_sz(&[0, 0]), Vec::<String>::new());
    assert_eq!(drive_letter("e:\\"), Some('E'));
    assert_eq!(drive_letter("F:"), Some('F'));
    assert_eq!(drive_letter("C:\\mnt\\stick\\"), None);
    assert_eq!(drive_letter(""), None);
}

#[test]
fn reads_the_layout_mark_of_each_partition_style() {
    let mut mbr = vec![0u8; 48];
    mbr[4..8].copy_from_slice(&2u32.to_le_bytes());
    mbr[8..12].copy_from_slice(&0x1A2B_3C4Du32.to_le_bytes());
    assert_eq!(
        drive_layout(&mbr).as_deref(),
        Some("MBR 1A2B3C4D, 2 partitions")
    );
    let mut gpt = vec![0u8; 48];
    gpt[0..4].copy_from_slice(&1u32.to_le_bytes());
    gpt[4..8].copy_from_slice(&3u32.to_le_bytes());
    gpt[8..24].copy_from_slice(&[0xAB; 16]);
    assert_eq!(
        drive_layout(&gpt).as_deref(),
        Some("GPT ABABABABABABABABABABABABABABABAB, 3 partitions")
    );
    let mut raw = vec![0u8; 48];
    raw[0..4].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(
        drive_layout(&raw).as_deref(),
        Some("blank (no partition table)")
    );
    raw[0..4].copy_from_slice(&9u32.to_le_bytes());
    assert_eq!(drive_layout(&raw), None, "an unknown style");
    assert_eq!(drive_layout(&gpt[..20]), None, "a cut answer is not read");
}
