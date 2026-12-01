// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! DW-M1: the table writes are ordered by flushes, not only by submission. A drive with a volatile write cache may persist any subset of
//! the writes made since the last flush; whichever subset survives a power cut, one copy of the table must still read.

mod common;

use common::image;
use common::layouts::*;
use installplan::{Machine, NoResize, Planner, SetupKind, apply};
use rb_block::{BlockDevice, BlockError, MemDisk, Table};

/// A disk with a volatile cache: writes wait in `pending` until a flush makes them durable. Reads see the cache.
struct Volatile {
    durable: MemDisk,
    pending: Vec<(u64, Vec<u8>)>,
}

impl Volatile {
    fn view(&self) -> MemDisk {
        let mut v = self.durable.clone();
        for (lba, data) in &self.pending {
            let at = *lba as usize * 512;
            v.bytes_mut()[at..at + data.len()].copy_from_slice(data);
        }
        v
    }
}

impl BlockDevice for Volatile {
    fn sector_size(&self) -> u32 {
        512
    }
    fn sector_count(&self) -> u64 {
        self.durable.sector_count()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        let mut v = self.view();
        v.read(lba, buf)
    }
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.pending.push((lba, data.to_vec()));
        Ok(())
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        for (lba, data) in std::mem::take(&mut self.pending) {
            self.durable.write(lba, &data)?;
        }
        Ok(())
    }
}

/// A disk that records the pending set at every moment just before a flush (the window a power cut can fall in), plus the end.
/// The durable disk and the writes still pending at one moment.
type Window = (MemDisk, Vec<(u64, Vec<u8>)>);

struct Spy {
    inner: Volatile,
    windows: Vec<Window>,
}

impl BlockDevice for Spy {
    fn sector_size(&self) -> u32 {
        512
    }
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buf)
    }
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.inner.write(lba, data)
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        self.windows
            .push((self.inner.durable.clone(), self.inner.pending.clone()));
        self.inner.flush()
    }
}

#[test]
fn whatever_subset_of_unflushed_writes_survives_a_cut_one_table_copy_reads() {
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
        .plan(&offer, None, &mut installplan::Counter::default())
        .expect("plans");
    let mut spy = Spy {
        inner: Volatile {
            durable: image(&model),
            pending: Vec::new(),
        },
        windows: Vec::new(),
    };
    apply(&mut spy, &plan, &p).expect("applies");
    let mut checked = 0;
    for (durable, pending) in &spy.windows {
        assert!(pending.len() <= 12, "a small window to enumerate");
        for mask in 0..(1u32 << pending.len()) {
            let mut d = durable.clone();
            for (i, (lba, data)) in pending.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    let at = *lba as usize * 512;
                    d.bytes_mut()[at..at + data.len()].copy_from_slice(data);
                }
            }
            assert!(
                Table::read(&mut d).is_ok() || Table::read_backup(&mut d).is_ok(),
                "a cut with survivors {mask:b} of {} pending writes left no readable table",
                pending.len()
            );
            checked += 1;
        }
    }
    assert!(checked > 8, "{checked} cuts checked");
    assert!(
        spy.windows.len() >= 3,
        "flushes between the zeroing, the backup pair and the primary pair"
    );
}

/// A disk that keeps the LBA of every write, in order.
struct Recorder {
    inner: MemDisk,
    lbas: Vec<u64>,
}

impl BlockDevice for Recorder {
    fn sector_size(&self) -> u32 {
        512
    }
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buf)
    }
    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.lbas.push(lba);
        self.inner.write(lba, data)
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

/// The order of the table writes over a disk that has a table: each new partition's start, the protective MBR (AUD-2026-11-15-158), the
/// backup entries, the backup header, the primary entries (lba 2), the primary header (lba 1). The QEMU checks `install cut`, `cutmid`
/// and `cutresume` cut the power by this count (`xtask/src/install_check/nvme.rs`, `PRIMARY_ENTRIES_WRITE`): with two new partitions the
/// primary entries are write 6 and the primary header write 7. Regression: the MBR write moved them by one and the checks cut elsewhere.
#[test]
fn the_table_writes_go_starts_mbr_backup_pair_then_primary_entries_and_header() {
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
        .plan(&offer, None, &mut installplan::Counter::default())
        .expect("plans");
    let mut rec = Recorder {
        inner: image(&model),
        lbas: Vec::new(),
    };
    apply(&mut rec, &plan, &p).expect("applies");
    let created = plan.created().len();
    assert_eq!(created, 2, "the install makes a boot and a data partition");
    let total = model.sectors;
    let tail: Vec<u64> = rec.lbas[created..].to_vec();
    assert_eq!(
        tail[0], 0,
        "the protective MBR after the starts: {:?}",
        rec.lbas
    );
    assert_eq!(tail[2], total - 1, "the backup header: {:?}", rec.lbas);
    assert_eq!(
        &tail[3..],
        &[2, 1],
        "the primary entries, then its header: {:?}",
        rec.lbas
    );
    // (1-based, as the check kernel counts: `fault: the power went before write N`.)
    assert_eq!(rec.lbas[5], 2, "write 6 is the primary entries");
    assert_eq!(rec.lbas[6], 1, "write 7 is the primary header");
}
