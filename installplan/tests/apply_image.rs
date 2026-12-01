// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Plans carried out on in-memory images: the table reads back as planned, protected and untouched
//! partitions are byte-identical, and a stale or unreadable disk is refused.

mod common;

use common::layouts::*;
use common::{ModelProbe, assert_sound, guid_of, image};
use installplan::disk::{Content, Layout};
use installplan::{
    AdvancedChoices, ApplyError, Counter, DataChoice, EspChoice, Machine, NoResize, Planner,
    Protection, SetupKind, apply, read_disk,
};
use rb_block::{BlockDevice, MemDisk, Table};

fn bytes_of(img: &MemDisk, first: u64, last: u64) -> Vec<u8> {
    img.bytes()[first as usize * 512..(last as usize + 1) * 512].to_vec()
}

#[test]
fn a_scan_of_an_image_matches_the_model() {
    let model = small_nuc();
    let mut img = image(&model);
    let mut probe = ModelProbe(model.partitions().to_vec());
    let scanned = read_disk("nvme0", "Scaled NUC", &mut img, &mut probe);
    assert_eq!(scanned, model);
}

#[test]
fn replacing_windows_on_the_scaled_nuc_leaves_fedora_and_scratch_byte_identical() {
    let model = small_nuc();
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::ReplaceWindows)
        .expect("offered");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    assert_sound(&model, &plan, &p, &s);
    let mut img = image(&model);
    let before: Vec<(u8, Vec<u8>)> = model
        .partitions()
        .iter()
        .filter(|x| p.is_protected(x))
        .map(|x| (x.guid[0], bytes_of(&img, x.first, x.last)))
        .collect();
    let done = apply(&mut img, &plan, &p).expect("applies");
    assert_eq!(
        done.remaining.len(),
        4,
        "formats, the copy and the boot entry are for the installer"
    );
    for part in model.partitions().iter().filter(|x| p.is_protected(x)) {
        let want = &before
            .iter()
            .find(|(g, _)| *g == part.guid[0])
            .expect("saved")
            .1;
        assert_eq!(
            &bytes_of(&img, part.first, part.last),
            want,
            "{} changed",
            part.name
        );
    }
    // The table reads back: Fedora and Scratch where they were, Windows gone, Rusty Bucket in its space.
    let table = Table::read(&mut img).expect("the new table is valid");
    let names: Vec<&str> = table.partitions.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "EFI System Partition",
            "fedora-boot",
            "fedora-root",
            "RB-EFI",
            "RB-DATA",
            "Scratch"
        ]
        .map(String::from)
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
    );
    let esp = table
        .partitions
        .iter()
        .find(|x| x.name == "RB-EFI")
        .expect("made");
    let win_esp = model
        .partitions()
        .iter()
        .find(|x| x.guid == guid_of(NUC_WIN_ESP))
        .expect("model");
    assert_eq!(
        esp.first, win_esp.first,
        "Rusty Bucket's boot partition takes the old Windows boot partition's place"
    );
    // New partitions start clean.
    assert!(
        img.bytes()[esp.first as usize * 512..esp.first as usize * 512 + 512]
            .iter()
            .all(|b| *b == 0)
    );
    // Rescanned, the machine shows Rusty Bucket's data.
    let again = read_disk("nvme0", "Scaled NUC", &mut img, &mut installplan::NoProbe);
    assert!(again.has_rusty_bucket());
    assert!(!again.has_windows());
}

#[test]
fn the_owners_nuc_plan_written_as_advanced_choices_matches_the_phase_9_plan() {
    // 9.6: p4 becomes our EFI partition, p5 to p7 are freed, BucketFS goes on the freed space.
    let model = nuc();
    let (s, p) = (installplan::Settings::default(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_MSR), guid_of(NUC_WIN), guid_of(NUC_RECOVERY)],
        esp: EspChoice::Reuse(guid_of(NUC_WIN_ESP)),
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let plan = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .expect("plans");
    assert_sound(&model, &plan, &p, &s);
    common::golden("nuc_advanced", &plan.to_text());
    let made = plan.created();
    let p4 = model
        .partitions()
        .iter()
        .find(|x| x.guid == guid_of(NUC_WIN_ESP))
        .expect("model");
    let p5 = model
        .partitions()
        .iter()
        .find(|x| x.guid == guid_of(NUC_MSR))
        .expect("model");
    let p7 = model
        .partitions()
        .iter()
        .find(|x| x.guid == guid_of(NUC_RECOVERY))
        .expect("model");
    let esp = made.iter().find(|x| x.name == "RB-EFI").expect("esp");
    let data = made.iter().find(|x| x.name == "RB-DATA").expect("data");
    assert_eq!((esp.first, esp.last), (p4.first, p4.last));
    assert_eq!(data.first, p5.first);
    assert_eq!(data.last, p7.last);
}

#[test]
fn the_same_plan_on_the_scaled_nuc_applies_and_reads_back() {
    let model = small_nuc();
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_MSR), guid_of(NUC_WIN), guid_of(NUC_RECOVERY)],
        esp: EspChoice::Reuse(guid_of(NUC_WIN_ESP)),
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let plan = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    apply(&mut img, &plan, &p).expect("applies");
    let table = Table::read(&mut img).expect("valid");
    assert_eq!(table.partitions.len(), 6);
    assert_eq!(table.disk_guid, [0xd1; 16], "the disk keeps its identity");
}

/// Sets the first usable sector of the image's primary header to `first`, as `fdisk` and `systemd-repart` write it, with a
/// header checksum that matches.
fn first_usable(img: &mut MemDisk, first: u64) {
    let header = &mut img.bytes_mut()[512..1024];
    header[40..48].copy_from_slice(&first.to_le_bytes());
    header[16..20].fill(0);
    let size = u32::from_le_bytes([header[12], header[13], header[14], header[15]]) as usize;
    let crc = rb_block::crc::crc32(&header[..size]);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn a_disk_partitioned_by_fdisk_takes_a_plan_that_keeps_its_partitions_and_one_that_erases() {
    // AUD-2026-11-15-154: a first usable sector past the entries (fdisk's 2048; 64 here, where the scaled disk's first partition
    // starts) is a sane table, not an "unusual shape".
    let model = small_nuc();
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_MSR), guid_of(NUC_WIN), guid_of(NUC_RECOVERY)],
        esp: EspChoice::Reuse(guid_of(NUC_WIN_ESP)),
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let plan = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    first_usable(&mut img, 64);
    Table::read(&mut img).expect("the patched table is valid");
    apply(&mut img, &plan, &p).expect("applies on fdisk's shape");
    assert_eq!(Table::read(&mut img).expect("valid").partitions.len(), 6);
    // "Use the whole disk" replaces the table whole, whatever its shape.
    let none = Protection::default();
    let planner = Planner::new(&m, &s, &none, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    first_usable(&mut img, 64);
    apply(&mut img, &plan, &none).expect("applies");
}

// AUD-2026-11-15-158: over a disk that had a GPT with a hybrid MBR (old entries beside the protective one), the plan writes the
// protective MBR again: one protective entry, the old entries gone, the boot code and disk signature kept.
#[test]
fn a_hybrid_mbr_is_made_protective_again_and_its_boot_code_stays() {
    let model = small_nuc();
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let choices = AdvancedChoices {
        erase: vec![guid_of(NUC_MSR), guid_of(NUC_WIN), guid_of(NUC_RECOVERY)],
        esp: EspChoice::Reuse(guid_of(NUC_WIN_ESP)),
        data: DataChoice::New {
            bytes: None,
            at: None,
        },
    };
    let plan = planner
        .advanced("nvme0", &choices, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    {
        let mbr = &mut img.bytes_mut()[..512];
        mbr[..440].fill(0xb7); // boot code
        mbr[440..444].copy_from_slice(&[1, 2, 3, 4]); // disk signature
        mbr[462] = 0x80; // a second, hybrid entry: FAT32 at sector 2048
        mbr[466] = 0x0c;
        mbr[470..474].copy_from_slice(&2048u32.to_le_bytes());
        mbr[474..478].copy_from_slice(&4096u32.to_le_bytes());
        mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
    }
    apply(&mut img, &plan, &p).expect("applies");
    let mbr = &img.bytes()[..512];
    assert!(mbr[..440].iter().all(|b| *b == 0xb7), "the boot code stays");
    assert_eq!(&mbr[440..444], &[1, 2, 3, 4], "the disk signature stays");
    assert_eq!(mbr[450], 0xee, "the protective entry");
    assert!(
        mbr[462..510].iter().all(|b| *b == 0),
        "the old entries are gone"
    );
    assert_eq!(&mbr[510..512], &[0x55, 0xaa]);
}

#[test]
fn a_whole_disk_install_on_a_machine_with_no_protected_partitions_works() {
    let model = small_nuc();
    let s = small_settings();
    let none = Protection::default();
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &none, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    apply(&mut img, &plan, &none).expect("applies");
    let table = Table::read(&mut img).expect("valid");
    assert_eq!(table.partitions.len(), 2);
}

#[test]
fn an_empty_disk_gets_a_table_and_a_protective_mbr() {
    let model = installplan::Disk {
        sectors: 131_072,
        ..empty_disk()
    };
    let s = small_settings();
    let none = Protection::default();
    let m = Machine { disks: vec![model] };
    let planner = Planner::new(&m, &s, &none, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    assert!(!plan.has_irreversible(), "an empty disk loses nothing");
    assert_eq!(plan.confirm, installplan::Confirm::Click);
    let mut img = MemDisk::new(512, 131_072);
    apply(&mut img, &plan, &none).expect("applies");
    assert_eq!(img.bytes()[450], 0xee);
    assert_eq!(&img.bytes()[510..512], &[0x55, 0xaa]);
    let table = Table::read(&mut img).expect("valid");
    assert_eq!(table.partitions.len(), 2);
}

#[test]
fn a_disk_with_something_on_it_but_no_table_is_a_loss_to_erase() {
    let mut img = MemDisk::new(512, 131_072);
    img.bytes_mut()[510] = 0x55;
    img.bytes_mut()[511] = 0xaa;
    let disk = read_disk("sda", "Old disk", &mut img, &mut installplan::NoProbe);
    assert_eq!(disk.layout, Layout::Unrecognized);
    let (s, none) = (small_settings(), Protection::default());
    let m = Machine { disks: vec![disk] };
    let planner = Planner::new(&m, &s, &none, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::WholeDisk)
        .expect("listed");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    assert!(plan.has_irreversible());
    // Decision 441, item 26: a warning, then one click; no typed phrase.
    assert_eq!(plan.confirm, installplan::Confirm::Warning { erases: true });
    let warning = plan.confirm.warning("sda").expect("a warning");
    assert!(
        warning.contains("erases") && warning.contains("sda"),
        "{warning}"
    );
    apply(&mut img, &plan, &none).expect("applies");
}

#[test]
fn a_damaged_table_is_reported_and_nothing_is_planned_for_it() {
    let model = small_nuc();
    let mut img = image(&model);
    img.bytes_mut()[1024 + 40] ^= 0xff; // damage the entry array
    let disk = read_disk("nvme0", "Scaled NUC", &mut img, &mut installplan::NoProbe);
    let Layout::Damaged(why) = &disk.layout else {
        panic!("{:?}", disk.layout)
    };
    assert!(why.contains("checksum"), "{why}");
    let (s, none) = (small_settings(), Protection::default());
    let m = Machine { disks: vec![disk] };
    let planner = Planner::new(&m, &s, &none, &NoResize);
    for o in planner.offers() {
        assert!(
            matches!(o.availability, installplan::Availability::Unavailable(_)),
            "{}",
            o.title
        );
    }
}

#[test]
fn a_plan_made_for_one_table_is_refused_on_another() {
    let model = small_nuc();
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![model.clone()],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::ReplaceWindows)
        .expect("offered");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    let mut img = image(&model);
    apply(&mut img, &plan, &p).expect("first time");
    let before = img.bytes().to_vec();
    // The same plan again is recognized as done (a power cut after the table, or a second run): nothing is written to the table.
    let again = apply(&mut img, &plan, &p).expect("the same plan is a resume");
    assert_eq!(
        again.remaining.len(),
        4,
        "format, format, copy and the boot entry run again"
    );
    assert_eq!(img.bytes(), &before[..], "a resume writes nothing");
    // The table moved on since (a partition the plan made is changed): the plan is stale and nothing is written.
    let mut moved = Table::read(&mut img).expect("table");
    moved.partitions.retain(|q| q.name != "RB-DATA");
    let entries: Vec<_> = moved
        .partitions
        .iter()
        .map(|q| installplan::gptwrite::Entry {
            slot: q.index,
            type_guid: q.type_guid,
            guid: q.guid,
            first: q.first,
            last: q.last,
            attributes: q.attributes,
            name: q.name.clone(),
        })
        .collect();
    let t = installplan::gptwrite::build(512, img.sector_count(), &moved.disk_guid, &entries)
        .expect("fits");
    img.write(2, &t.primary_entries).expect("writes");
    img.write(1, &t.primary_header).expect("writes");
    let before = img.bytes().to_vec();
    let err = apply(&mut img, &plan, &p).unwrap_err();
    assert!(matches!(err, ApplyError::Stale(_)), "{err:?}");
    assert_eq!(img.bytes(), &before[..], "a refused apply writes nothing");
    // A different disk altogether.
    let mut other = image(&installplan::Disk {
        layout: match &model.layout {
            Layout::Gpt { partitions, .. } => Layout::Gpt {
                disk_guid: [0xee; 16],
                partitions: partitions.clone(),
            },
            other => other.clone(),
        },
        ..model.clone()
    });
    assert!(matches!(
        apply(&mut other, &plan, &p),
        Err(ApplyError::Stale(_))
    ));
}

#[test]
fn the_planner_content_names_are_the_ones_the_scan_finds() {
    let model = small_nuc();
    let mut img = image(&model);
    let scanned = read_disk("nvme0", "x", &mut img, &mut installplan::NoProbe);
    let kinds: Vec<Content> = scanned.partitions().iter().map(|x| x.content).collect();
    use installplan::EfiOwner::Unknown;
    assert_eq!(
        kinds,
        [
            Content::Efi(Unknown),
            Content::LinuxExt4,
            Content::LinuxExt4,
            Content::Efi(Unknown),
            Content::MsReserved,
            Content::WindowsNtfs,
            Content::WindowsRecovery,
            Content::LinuxExt4,
        ]
    );
    // Without a probe nothing is known to be Windows' boot partition, so one-click Windows
    // replacement keeps every boot partition.
    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![scanned],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::ReplaceWindows)
        .expect("offered");
    assert!(
        offer.erases.iter().all(|n| n != "EFI System Partition"),
        "{:?}",
        offer.erases
    );
    let _ = img.sector_count();
}

/// DW-M2: a primary table a power cut left damaged, with the backup whole, is planned from the backup and the plan applies (both copies are rewritten).
#[test]
fn a_damaged_primary_with_a_whole_backup_is_cut_short_until_repaired_then_planned_and_applied() {
    let model = small_nuc();
    let mut img = image(&model);
    // Add the backup copy the planner's image helper leaves out, then damage the primary's entries.
    let Layout::Gpt {
        disk_guid,
        partitions,
    } = &model.layout
    else {
        panic!("the model has a table");
    };
    let entries: Vec<installplan::gptwrite::Entry> = partitions
        .iter()
        .map(|p| installplan::gptwrite::Entry {
            slot: p.index,
            type_guid: p.type_guid,
            guid: p.guid,
            first: p.first,
            last: p.last,
            attributes: 0,
            name: p.name.clone(),
        })
        .collect();
    let t = installplan::gptwrite::build(512, model.sectors, disk_guid, &entries).expect("fits");
    img.write(t.backup_entries_lba, &t.entries).expect("writes");
    img.write(model.sectors - 1, &t.backup_header)
        .expect("writes");
    img.bytes_mut()[2 * 512 + 3] ^= 0xff;
    assert!(Table::read(&mut img).is_err(), "the primary is damaged");

    let mut probe = ModelProbe(model.partitions().to_vec());
    let scanned = read_disk("nvme0", "Scaled NUC", &mut img, &mut probe);
    // The scan says so (the window offers the repair); the partitions are the backup's.
    let Layout::CutShort {
        disk_guid: seen_guid,
        partitions: seen,
    } = &scanned.layout
    else {
        panic!(
            "a primary cut short with an intact backup is CutShort, not {:?}",
            scanned.layout
        );
    };
    assert_eq!(
        Layout::Gpt {
            disk_guid: *seen_guid,
            partitions: seen.clone()
        },
        model.layout
    );
    // Nothing is planned on it until the repair: every offer is refused.
    {
        let (s, p) = (small_settings(), nuc_protection());
        let m = Machine {
            disks: vec![scanned.clone()],
        };
        let planner = Planner::new(&m, &s, &p, &NoResize);
        for offer in planner.offers() {
            assert!(
                planner.plan(&offer, None, &mut Counter::default()).is_err(),
                "{:?} is planned on a table that is cut short",
                offer.kind
            );
        }
    }
    // The repair rebuilds the primary from the backup (and writes the primary's sectors only); the scan then reads a plain table.
    installplan::recover::repair_primary(&mut img).expect("repairs");
    let scanned = read_disk("nvme0", "Scaled NUC", &mut img, &mut probe);
    assert_eq!(
        scanned, model,
        "after the repair the scan reads the plain table"
    );

    let (s, p) = (small_settings(), nuc_protection());
    let m = Machine {
        disks: vec![scanned],
    };
    let planner = Planner::new(&m, &s, &p, &NoResize);
    let offer = planner
        .offers()
        .into_iter()
        .find(|o| o.kind == SetupKind::ReplaceWindows)
        .expect("offered");
    let plan = planner
        .plan(&offer, None, &mut Counter::default())
        .expect("plans");
    apply(&mut img, &plan, &p).expect("applies after the repair");
    let table = Table::read(&mut img).expect("the primary reads again");
    assert_eq!(Table::read_backup(&mut img), Ok(table.clone()));
    assert!(table.partitions.iter().any(|x| x.name == "RB-EFI"));
}
