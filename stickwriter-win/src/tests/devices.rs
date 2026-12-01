// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// A USB stick as Windows reports a SanDisk Ultra 32 GB.
pub(crate) fn stick(number: u32) -> DiskInfo {
    DiskInfo {
        number,
        bus: Bus::Usb,
        removable: true,
        vendor: "SanDisk".into(),
        product: "Ultra".into(),
        serial: format!("4C53000{number}"),
        size_bytes: 32_000_000_000,
        sector_size: 512,
        layout: Some("MBR 1A2B3C4D, 1 partitions".into()),
        letters: vec!['F', 'E'],
        holds_windows: false,
    }
}

fn numbers(list: &[Listed]) -> Vec<u32> {
    list.iter().map(|l| l.disk.number).collect()
}

#[test]
fn internal_buses_are_never_listed() {
    let mut disks = Vec::new();
    for (n, bus) in [
        Bus::Sata,
        Bus::Nvme,
        Bus::Scsi,
        Bus::Sas,
        Bus::Ata,
        Bus::Virtual,
        Bus::Sd,
        Bus::Mmc,
        Bus::Other(8),
    ]
    .into_iter()
    .enumerate()
    {
        let mut d = stick(n as u32);
        d.bus = bus;
        disks.push(d);
    }
    disks.push(stick(20));
    assert_eq!(numbers(&listed(&disks, None)), vec![20]);
}

/// AUD-2026-11-15-204: a USB disk that reports itself as fixed (an external drive, or a fast stick that says so) is shown, not
/// pickable, and says why, whatever the image's size.
#[test]
fn usb_but_fixed_is_shown_with_its_reason_and_never_pickable() {
    let mut external = stick(2);
    external.removable = false;
    for image in [None, Some(1), Some(64_000_000_000)] {
        let list = listed(&[external.clone(), stick(3)], image);
        assert_eq!(numbers(&list), vec![2, 3]);
        assert_eq!(list[0].listing, Listing::Fixed);
        assert!(!list[0].pickable());
        let reason = list[0].listing.reason().expect("a reason");
        assert!(reason.contains("fixed disk"), "{reason}");
    }
}

#[test]
fn the_windows_disk_is_never_listed_even_as_a_removable_usb_stick() {
    let mut boot = stick(1);
    boot.holds_windows = true;
    assert_eq!(numbers(&listed(&[boot, stick(4)], Some(1))), vec![4]);
}

#[test]
fn a_too_small_stick_is_shown_with_its_reason() {
    let mut small = stick(5);
    small.size_bytes = 8_000_000_000;
    let list = listed(&[small, stick(6)], Some(9_100_000_000));
    assert_eq!(numbers(&list), vec![5, 6]);
    assert_eq!(
        list[0].listing,
        Listing::TooSmall {
            need: 9_100_000_000,
            have: 8_000_000_000
        }
    );
    assert!(!list[0].pickable());
    assert_eq!(
        list[0].listing.reason().as_deref(),
        Some("Too small: it has 8.0 GB and the image needs 9.1 GB.")
    );
    assert!(list[1].pickable());
    assert_eq!(list[1].listing.reason(), None);
}

#[test]
fn an_exact_fit_is_pickable_and_an_unknown_image_size_picks_all() {
    let mut exact = stick(7);
    exact.size_bytes = 9_100_000_000;
    assert!(listed(&[exact.clone()], Some(9_100_000_000))[0].pickable());
    exact.size_bytes = 1;
    assert!(listed(&[exact], None)[0].pickable());
}

#[test]
fn listed_in_disk_number_order() {
    assert_eq!(
        numbers(&listed(&[stick(9), stick(2), stick(5)], None)),
        vec![2, 5, 9]
    );
}

#[test]
fn display_name_has_model_size_and_sorted_letters() {
    assert_eq!(stick(3).display_name(), "SanDisk Ultra, 32 GB (E:, F:)");
    let mut bare = stick(3);
    bare.letters.clear();
    bare.vendor = "  ".into();
    bare.product = " DataTraveler 3.0 ".into();
    assert_eq!(bare.display_name(), "DataTraveler 3.0, 32 GB");
    bare.product.clear();
    assert_eq!(bare.display_name(), "USB stick, 32 GB");
    bare.letters = vec!['G', 'G'];
    assert_eq!(bare.display_name(), "USB stick, 32 GB (G:)");
}

#[test]
fn sizes_read_like_shop_labels() {
    assert_eq!(size_label(512_000_000), "512 MB");
    assert_eq!(size_label(7_800_000_000), "7.8 GB");
    assert_eq!(size_label(30_752_000_000), "31 GB");
    assert_eq!(size_label(32_000_000_000), "32 GB");
    assert_eq!(size_label(256_060_514_304), "256 GB");
    assert_eq!(size_label(1_000_204_886_016), "1.0 TB");
    assert_eq!(size_label(0), "0 MB");
    assert_eq!(precise_gb(9_149_999_999), "9.1 GB");
    assert_eq!(precise_gb(9_150_000_000), "9.2 GB");
    assert_eq!(precise_gb(u64::MAX), "18446744073.7 GB");
}

#[test]
fn bus_numbers_follow_windows() {
    assert_eq!(Bus::from_storage_bus_type(7), Bus::Usb);
    assert_eq!(Bus::from_storage_bus_type(11), Bus::Sata);
    assert_eq!(Bus::from_storage_bus_type(17), Bus::Nvme);
    assert_eq!(Bus::from_storage_bus_type(1), Bus::Scsi);
    assert_eq!(Bus::from_storage_bus_type(15), Bus::Virtual);
    assert_eq!(Bus::from_storage_bus_type(0), Bus::Other(0));
}
