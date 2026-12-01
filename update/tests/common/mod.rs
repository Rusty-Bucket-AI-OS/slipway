// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared test set-up: a release key, a manifest and the components it describes.

#![allow(dead_code)]

use rb_update::manifest::{Component, Manifest};
use rb_update::package::{Package, PinnedKey, PinnedKeys};
use rb_update::target::{Arch, Edition, Target};
use rb_update::version::OsVersion;
use sha2::{Digest, Sha256};

pub const SEED: [u8; 32] = [7; 32];
pub const OTHER_SEED: [u8; 32] = [9; 32];
pub const KEY: &str = "rusty-bucket-release-1";
/// What the tests' machine is: Rusty Bucket on x86-64.
pub const TARGET: Target = Target::new(Edition::RustyBucket, Arch::X86_64);
/// Another edition, on the same key (one key signs every edition's releases).
pub const CRISP: Target = Target::new(Edition::CrispDesktop, Arch::X86_64);

pub fn pinned() -> PinnedKeys {
    pinned_for(TARGET)
}

/// The tests' key, pinned for releases of `target`.
pub fn pinned_for(target: Target) -> PinnedKeys {
    PinnedKeys::new(
        vec![PinnedKey {
            name: KEY.into(),
            public: Package::public_key(&SEED),
        }],
        target,
    )
    .expect("keys")
}

/// A deterministic component body of `len` bytes.
pub fn body(tag: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(tag))
        .collect()
}

pub fn component(name: &str, data: &[u8]) -> Component {
    Component {
        name: name.into(),
        size: data.len() as u64,
        sha256: Sha256::digest(data).into(),
    }
}

pub fn version(major: u16, minor: u16, patch: u16) -> OsVersion {
    OsVersion {
        major,
        minor,
        patch,
    }
}

/// A manifest of a kernel and an apps bundle.
pub fn manifest(v: OsVersion, sequence: u64) -> (Manifest, Vec<Vec<u8>>) {
    let parts = vec![body(1, 5000), body(2, 777)];
    let m = Manifest {
        target: TARGET,
        os_version: v,
        sequence,
        from: None,
        components: vec![
            component("kernel", &parts[0]),
            component("wasm-apps", &parts[1]),
        ],
        deltas: vec![],
    };
    (m, parts)
}

pub fn signed(m: &Manifest) -> Vec<u8> {
    Package::sign(&m.to_bytes(), KEY, &SEED)
}

// ---- A/B slot tests ----

use rb_update::boot::{Boot, Verdict};
use rb_update::device::SourceError;
use rb_update::fake::{Disk, DiskDevice, DiskStore, MemSource};
use rb_update::slot::{BootState, Slot, SlotStatus};
use rb_update::updater::{SlotError, Updater};

pub type Machine = Updater<DiskStore, DiskDevice>;

pub const SLOT_SIZE: usize = 8192;

/// The factory image in slot A: version 0.4.0, sequence 10.
pub fn factory_image() -> Vec<u8> {
    body(100, 5777)
}

pub fn factory_version() -> OsVersion {
    version(0, 4, 0)
}

/// A machine with the factory image in slot A, formatted and ready.
pub fn new_disk() -> Disk {
    let disk = Disk::new(SLOT_SIZE);
    disk.preload(Slot::A, &factory_image());
    Updater::format(
        disk.store(),
        disk.device(),
        BootState::factory(Slot::A, factory_version(), 10),
    )
    .expect("format");
    disk
}

pub fn open(disk: &Disk) -> Machine {
    Updater::open(disk.store(), disk.device()).expect("open")
}

/// The update 0.4.2 (sequence 17) and the bytes it installs: the two components, one after the other.
pub fn update_17() -> (Manifest, Vec<Vec<u8>>, Vec<u8>) {
    let (m, parts) = manifest(version(0, 4, 2), 17);
    let image = parts.concat();
    (m, parts, image)
}

pub fn source(parts: &[Vec<u8>]) -> MemSource {
    MemSource::new(&[("kernel", &parts[0]), ("wasm-apps", &parts[1])])
}

/// What a session does with the trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The new image passes its self-tests.
    Pass,
    /// It fails them.
    Fail,
    /// It never reports (it crashes on every boot).
    NeverReports,
}

/// Installs update 17, arms the trial, and reboots through the trial the way `outcome` says. Each
/// reboot drops the updater and reads the state again, like the boot stage does.
pub fn session(disk: &Disk, outcome: Outcome) -> Result<(), SlotError> {
    let (m, parts, _) = update_17();
    let mut u = open(disk);
    u.on_boot()?;
    u.install(&m, &mut source(&parts))?;
    u.arm_trial()?;
    for _ in 0..=u.state().max_boots {
        let mut u = open(disk);
        let boot = u.on_boot()?;
        if !boot.trial {
            return Ok(());
        }
        match outcome {
            Outcome::Pass => {
                assert_eq!(u.report_selftests(boot.slot, true)?, Verdict::Committed);
                return Ok(());
            }
            Outcome::Fail => {
                assert_eq!(u.report_selftests(boot.slot, false)?, Verdict::RolledBack);
                return Ok(());
            }
            Outcome::NeverReports => {}
        }
    }
    Ok(())
}

/// Boots the machine the way the boot stage does and checks what it would run: the slot's contents
/// are exactly one complete known image (never a partial one), and match the version the state says.
pub fn boot_and_check(disk: &Disk) -> Boot {
    let mut u = open(disk);
    let boot = u.on_boot().expect("on_boot");
    let record = *u.state().record(boot.slot);
    let (expected, version) = if boot.slot == Slot::A && record.version == factory_version() {
        (factory_image(), factory_version())
    } else {
        (update_17().2, version(0, 4, 2))
    };
    assert_eq!(record.version, version);
    assert!(
        matches!(record.status, SlotStatus::Good | SlotStatus::Written),
        "{record:?}"
    );
    assert_eq!(
        disk.slot_bytes(boot.slot)[..expected.len()],
        expected[..],
        "booted a slot that is not a complete image"
    );
    assert_eq!(boot.trial, record.status == SlotStatus::Written);
    assert!(u.state().boot_count <= u.state().max_boots);
    assert!(u.state().is_consistent());
    boot
}

pub fn flaky_source(parts: &[Vec<u8>], after: usize) -> MemSource {
    let mut s = source(parts);
    s.fail_after = Some(after);
    s
}

pub const _SOURCE_ERROR: SourceError = SourceError::Missing;

// ---- Delta tests ----

use rb_update::delta::{self, Built};
use rb_update::delta_entry::DeltaEntry;

pub const BLOCK: usize = 512;

pub fn sha(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// A delta entry for `name` built from `base` (at `base_offset` in the active slot) to `new`.
pub fn delta_for(name: &str, base: &[u8], base_offset: u64, new: &[u8]) -> (DeltaEntry, Built) {
    let built = delta::diff(base, new, BLOCK);
    let entry = DeltaEntry {
        component: name.into(),
        block_size: BLOCK as u32,
        base_offset,
        base_size: base.len() as u64,
        base_sha256: sha(base),
        delta_size: built.delta.len() as u64,
        delta_sha256: sha(&built.delta),
        blocks_sha256: sha(&built.blocks),
    };
    (entry, built)
}

/// Update 0.5.0 (sequence 20) from update 17: the kernel has two changed blocks, the apps bundle is the
/// same. Returns the manifest (with deltas), the full parts, and the extra source items
/// (`name.delta`, `name.blocks`).
/// Extra source items: a name and its bytes.
pub type Extra = Vec<(String, Vec<u8>)>;

pub fn update_20() -> (Manifest, Vec<Vec<u8>>, Extra) {
    let (_, old, _) = update_17();
    let mut kernel = old[0].clone();
    for b in [3usize, 7] {
        for byte in &mut kernel[b * BLOCK..(b + 1) * BLOCK] {
            *byte ^= 0x5a;
        }
    }
    let parts = vec![kernel, old[1].clone()];
    let (k, kb) = delta_for("kernel", &old[0], 0, &parts[0]);
    let (a, ab) = delta_for("wasm-apps", &old[1], old[0].len() as u64, &parts[1]);
    let m = Manifest {
        target: TARGET,
        os_version: version(0, 5, 0),
        sequence: 20,
        from: None,
        components: vec![
            component("kernel", &parts[0]),
            component("wasm-apps", &parts[1]),
        ],
        deltas: vec![k, a],
    };
    let extra = vec![
        ("kernel.delta".into(), kb.delta),
        ("kernel.blocks".into(), kb.blocks),
        ("wasm-apps.delta".into(), ab.delta),
        ("wasm-apps.blocks".into(), ab.blocks),
    ];
    (m, parts, extra)
}

/// A source with the given full parts and extra items.
pub fn source_with(parts: &[(&str, &[u8])], extra: &[(String, Vec<u8>)]) -> MemSource {
    let mut all: Vec<(&str, &[u8])> = parts.to_vec();
    for (n, d) in extra {
        all.push((n.as_str(), d.as_slice()));
    }
    MemSource::new(&all)
}

// ---- Channel tests ----

use rb_update::index::{Channel, Index, MAX_WAVES, Release};

pub fn release(v: OsVersion, sequence: u64, percent: u8, paused: bool) -> Release {
    Release {
        version: v,
        sequence,
        percent,
        waves: MAX_WAVES,
        paused,
        package_sha256: sha(&sequence.to_le_bytes()),
        package_size: 1000 + sequence,
        from: None,
    }
}

/// The sample index: stable has 0.4.2 (everyone) and 0.4.0; beta has 0.5.1 at 25% and a paused 0.5.0;
/// every fleet wave open (what the version 1 golden file reads as).
pub fn sample_index() -> Index {
    Index {
        target: TARGET,
        sequence: 42,
        channels: vec![
            Channel {
                name: "stable".into(),
                releases: vec![
                    release(version(0, 4, 2), 17, 100, false),
                    release(version(0, 4, 0), 10, 100, false),
                ],
            },
            Channel {
                name: "beta".into(),
                releases: vec![
                    release(version(0, 5, 1), 22, 25, false),
                    release(version(0, 5, 0), 20, 100, true),
                ],
            },
        ],
    }
}
