// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installing from deltas, falling back to the full image, and power loss in a delta install.

mod common;

use common::{Outcome, new_disk, open, session, source_with, update_17, update_20};
use rb_update::boot::Verdict;
use rb_update::fake::Disk;
use rb_update::install_delta::Mode;
use rb_update::slot::{Phase, Slot, SlotStatus};

/// A machine that runs update 17 (in slot B), ready for update 20.
fn disk_at_17() -> Disk {
    let disk = new_disk();
    session(&disk, Outcome::Pass).expect("update 17");
    assert_eq!(open(&disk).state().active, Slot::B);
    disk
}

fn parts20(parts: &[Vec<u8>]) -> Vec<(&'static str, &[u8])> {
    vec![("kernel", &parts[0]), ("wasm-apps", &parts[1])]
}

fn modes(
    disk: &Disk,
    extra: &[(String, Vec<u8>)],
    with_full: bool,
) -> (Result<Slot, rb_update::updater::SlotError>, Vec<Mode>) {
    let (m, parts, _) = update_20();
    let mut u = open(disk);
    let full = if with_full { parts20(&parts) } else { vec![] };
    let r = u.install(&m, &mut source_with(&full, extra));
    (r, u.last_modes().iter().map(|(_, m)| *m).collect())
}

fn assert_installed(disk: &Disk) {
    let (_, parts, _) = update_20();
    let image = parts.concat();
    assert_eq!(disk.slot_bytes(Slot::A)[..image.len()], image[..]);
}

#[test]
fn an_update_is_built_from_deltas_without_downloading_the_full_images() {
    let disk = disk_at_17();
    let (_, _, extra) = update_20();
    let (r, modes) = modes(&disk, &extra, false);
    assert_eq!(r, Ok(Slot::A));
    assert_eq!(modes, [Mode::Delta, Mode::Delta]);
    assert_installed(&disk);
    // The delta files are a fraction of the images.
    let sent: usize = extra.iter().map(|(_, d)| d.len()).sum();
    assert!(
        sent < 2500,
        "{sent} bytes of deltas for 5777 bytes of images"
    );
    // And the rest of the update works as usual.
    let mut u = open(&disk);
    u.arm_trial().expect("arm");
    let boot = u.on_boot().expect("boot");
    assert!(boot.trial && boot.slot == Slot::A);
    assert_eq!(u.report_selftests(Slot::A, true), Ok(Verdict::Committed));
    assert_eq!(
        (u.state().trust.installed.minor, u.state().trust.high_water),
        (5, 20)
    );
}

#[test]
fn a_component_without_a_delta_is_downloaded_in_full() {
    let disk = disk_at_17();
    let (mut m, parts, extra) = update_20();
    m.deltas.retain(|d| d.component == "kernel");
    let mut u = open(&disk);
    let full = vec![("wasm-apps", parts[1].as_slice())];
    assert_eq!(u.install(&m, &mut source_with(&full, &extra)), Ok(Slot::A));
    let modes: Vec<Mode> = u.last_modes().iter().map(|(_, m)| *m).collect();
    assert_eq!(modes, [Mode::Delta, Mode::Full]);
    assert_installed(&disk);
}

#[test]
fn every_kind_of_bad_delta_falls_back_to_the_full_image() {
    let (_, _, extra) = update_20();
    let flip = |name: &str, at: usize| -> Vec<(String, Vec<u8>)> {
        let mut e = extra.clone();
        let item = e.iter_mut().find(|(n, _)| n == name).expect("item");
        let at = at.min(item.1.len() - 1);
        item.1[at] ^= 1;
        e
    };
    let without = |name: &str| -> Vec<(String, Vec<u8>)> {
        extra.iter().filter(|(n, _)| n != name).cloned().collect()
    };
    let cases: Vec<(&str, common::Extra)> = vec![
        (
            "a damaged data byte in the delta",
            flip("kernel.delta", 600),
        ),
        ("a damaged operation in the delta", flip("kernel.delta", 33)),
        ("a damaged header in the delta", flip("kernel.delta", 9)),
        ("a damaged block map", flip("kernel.blocks", 40)),
        ("a damaged delta for the apps", flip("wasm-apps.delta", 40)),
        ("a missing delta file", without("kernel.delta")),
        ("a missing block map", without("kernel.blocks")),
        ("a delta file that is cut short", {
            let mut e = extra.clone();
            let n = e
                .iter()
                .position(|(n, _)| n == "kernel.delta")
                .expect("item");
            let len = e[n].1.len();
            e[n].1.truncate(len - 3);
            e
        }),
        ("a delta file with bytes added", {
            let mut e = extra.clone();
            let n = e
                .iter()
                .position(|(n, _)| n == "kernel.delta")
                .expect("item");
            e[n].1.push(0);
            e
        }),
    ];
    for (what, extra) in cases {
        let disk = disk_at_17();
        let (r, modes) = modes(&disk, &extra, true);
        assert_eq!(r, Ok(Slot::A), "{what}");
        assert!(modes.contains(&Mode::FullAfterDelta), "{what}: {modes:?}");
        assert_installed(&disk);
        assert_eq!(
            open(&disk).state().record(Slot::A).status,
            SlotStatus::Written,
            "{what}"
        );
    }
}

#[test]
fn a_delta_made_for_another_installed_version_is_not_used() {
    // The installed kernel differs from the one the delta was made against (a patched image, a
    // different version): its hash does not match the manifest's, so the full image is used.
    let disk = disk_at_17();
    let mut flipped = [0u8; 1];
    let mut dev = disk.device();
    use rb_update::device::SlotDevice;
    dev.read(Slot::B, 100, &mut flipped).expect("read");
    dev.write(Slot::B, 100, &[flipped[0] ^ 1]).expect("write");
    let (_, _, extra) = update_20();
    let (r, modes) = modes(&disk, &extra, true);
    assert_eq!(r, Ok(Slot::A));
    assert_eq!(modes, [Mode::FullAfterDelta, Mode::Delta]);
    assert_installed(&disk);
    // Without the full image to fall back to, the install fails cleanly and discards the slot.
    let disk = disk_at_17();
    let mut dev = disk.device();
    dev.write(Slot::B, 100, &[flipped[0] ^ 1]).expect("write");
    let (r, _) = modes_(&disk, &extra);
    assert!(r.is_err());
    let u = open(&disk);
    assert_eq!(
        (u.state().phase, u.state().record(Slot::A).status),
        (Phase::Idle, SlotStatus::Empty)
    );
}

fn modes_(
    disk: &Disk,
    extra: &[(String, Vec<u8>)],
) -> (Result<Slot, rb_update::updater::SlotError>, ()) {
    let (r, _) = modes(disk, extra, false);
    (r, ())
}

#[test]
fn a_manifest_that_lies_about_a_delta_cannot_get_unverified_bytes_in() {
    // Even a delta that matches its own (wrong) hashes produces nothing the manifest's component hash
    // does not allow: the output is checked against the component, not the delta.
    let disk = disk_at_17();
    let (mut m, parts, _) = update_20();
    let wrong = common::body(9, parts[0].len());
    let (entry, built) = common::delta_for("kernel", &update_17().1[0], 0, &wrong);
    m.deltas[0] = entry;
    let extra = vec![
        ("kernel.delta".to_string(), built.delta),
        ("kernel.blocks".to_string(), built.blocks),
    ];
    let mut u = open(&disk);
    let full = parts20(&parts);
    assert_eq!(u.install(&m, &mut source_with(&full, &extra)), Ok(Slot::A));
    assert_eq!(u.last_modes()[0].1, Mode::FullAfterDelta);
    assert_installed(&disk);
}

#[test]
fn a_power_cut_in_any_write_of_a_delta_install_leaves_a_bootable_machine() {
    let (m, parts, extra) = update_20();
    let image20 = parts.concat();
    let image17 = update_17().2;
    let run = |disk: &Disk| -> Result<(), rb_update::updater::SlotError> {
        let mut u = open(disk);
        u.on_boot()?;
        u.install(&m, &mut source_with(&[], &extra))?;
        u.arm_trial()?;
        let mut u = open(disk);
        let boot = u.on_boot()?;
        assert!(boot.trial);
        u.report_selftests(boot.slot, true)?;
        Ok(())
    };
    let check = |disk: &Disk| {
        let mut u = open(disk);
        let boot = u.on_boot().expect("boot");
        let record = *u.state().record(boot.slot);
        let (want, version) = if record.version.minor == 5 {
            (&image20, 5)
        } else {
            (&image17, 4)
        };
        assert_eq!(record.version.minor, version);
        assert_eq!(
            disk.slot_bytes(boot.slot)[..want.len()],
            want[..],
            "booted a slot that is not a complete image"
        );
        assert!(u.state().is_consistent());
        assert!(u.state().trust.high_water >= 17);
        assert_eq!(boot.trial, record.status == SlotStatus::Written);
    };
    let total = {
        let disk = disk_at_17();
        let before = disk.ops();
        run(&disk).expect("uncut");
        disk.ops() - before
    };
    assert!(total >= 6);
    for n in 0..total {
        for torn in [false, true] {
            let disk = disk_at_17();
            disk.cut_at(n, torn);
            let err = run(&disk).expect_err("cut");
            assert!(err.is_power_loss(), "write {n}: {err:?}");
            disk.power_on();
            check(&disk);
            // Driven forward, the machine ends up idle and on a good image.
            for _ in 0..8 {
                let mut u = open(&disk);
                let boot = u.on_boot().expect("boot");
                if boot.trial {
                    u.report_selftests(boot.slot, true).expect("report");
                } else if u.state().phase == Phase::Staged {
                    u.arm_trial().expect("arm");
                } else {
                    break;
                }
            }
            check(&disk);
            assert_eq!(open(&disk).state().phase, Phase::Idle);
        }
    }
}
