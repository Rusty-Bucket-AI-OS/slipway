// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A disk for tests and the fuzzer (the `fake` feature): memory that implements [`StateStore`] and
//! [`SlotDevice`] and can **lose power at any chosen write**.
//!
//! Every write to the state area or to a slot counts as one operation. `cut_at(n)` makes the
//! operation numbered `n` (counting from now) the one the power goes out in: with `torn` false
//! nothing of it reaches the disk, with `torn` true the first half of its bytes do (a torn
//! sector). From then on every call fails with `PowerLoss` until `power_on`. The tests walk `n`
//! over every operation of a whole update.

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::device::{DeviceError, SlotDevice, Source, SourceError};
use crate::slot::Slot;
use crate::state::{StateStore, StoreError};

struct Inner {
    state: [Vec<u8>; 2],
    slots: [Vec<u8>; 2],
    ops: usize,
    cut_at: Option<(usize, bool)>,
    off: bool,
    lose: [bool; 2],
    log: Vec<(Slot, u64, usize)>,
}

/// What a write turned into.
enum Write {
    /// All of it lands.
    Full,
    /// The power went out: this many bytes land.
    Cut(usize),
    /// The power is already out.
    Off,
}

/// The disk. Clone it to get another handle on the same bytes.
#[derive(Clone)]
pub struct Disk(Rc<RefCell<Inner>>);

impl Disk {
    /// A blank disk whose slots hold `capacity` bytes each.
    pub fn new(capacity: usize) -> Self {
        Self(Rc::new(RefCell::new(Inner {
            state: [Vec::new(), Vec::new()],
            slots: [alloc::vec![0; capacity], alloc::vec![0; capacity]],
            ops: 0,
            cut_at: None,
            off: false,
            lose: [false; 2],
            log: Vec::new(),
        })))
    }

    /// Cuts the power in write number `n` from now (see the module docs).
    pub fn cut_at(&self, n: usize, torn: bool) {
        let mut d = self.0.borrow_mut();
        d.cut_at = Some((d.ops + n, torn));
    }

    /// Powers on again after a cut (a reboot): the disk answers, and no further cut is planned.
    pub fn power_on(&self) {
        let mut d = self.0.borrow_mut();
        d.off = false;
        d.cut_at = None;
    }

    /// Whether the power is out.
    pub fn is_off(&self) -> bool {
        self.0.borrow().off
    }

    /// How many writes there have been.
    pub fn ops(&self) -> usize {
        self.0.borrow().ops
    }

    /// The bytes of `slot`.
    pub fn slot_bytes(&self, slot: Slot) -> Vec<u8> {
        self.0.borrow().slots[slot.index()].clone()
    }

    /// Puts `data` at the start of `slot` (a factory image), without counting an operation.
    pub fn preload(&self, slot: Slot, data: &[u8]) {
        self.0.borrow_mut().slots[slot.index()][..data.len()].copy_from_slice(data);
    }

    /// Every device write so far: the slot, the offset and the length.
    pub fn device_writes(&self) -> Vec<(Slot, u64, usize)> {
        self.0.borrow().log.clone()
    }

    /// Flips one bit of byte `byte` in the state area's copy `copy` (a damaged sector).
    pub fn damage_state(&self, copy: usize, byte: usize) {
        if let Some(b) = self.0.borrow_mut().state[copy].get_mut(byte) {
            *b ^= 1;
        }
    }

    /// Makes writes to `slot` report success without storing anything (a bad flash block).
    pub fn lose_writes(&self, slot: Slot, on: bool) {
        self.0.borrow_mut().lose[slot.index()] = on;
    }

    /// The handle used as the state store.
    pub fn store(&self) -> DiskStore {
        DiskStore(self.clone())
    }

    /// The handle used as the slots' storage.
    pub fn device(&self) -> DiskDevice {
        DiskDevice(self.clone())
    }

    /// Counts a write and says how much of it lands.
    fn begin_write(&self, len: usize) -> Write {
        let mut d = self.0.borrow_mut();
        if d.off {
            return Write::Off;
        }
        let n = d.ops;
        d.ops += 1;
        match d.cut_at {
            Some((at, torn)) if at == n => {
                d.off = true;
                d.cut_at = None;
                Write::Cut(if torn { len / 2 } else { 0 })
            }
            _ => Write::Full,
        }
    }
}

/// The state-area handle of a [`Disk`].
pub struct DiskStore(Disk);

impl StateStore for DiskStore {
    fn read(&mut self, copy: usize) -> Result<Vec<u8>, StoreError> {
        let d = (self.0).0.borrow();
        if d.off {
            Err(StoreError::PowerLoss)
        } else {
            Ok(d.state[copy].clone())
        }
    }

    fn write(&mut self, copy: usize, data: &[u8]) -> Result<(), StoreError> {
        let landed = match self.0.begin_write(data.len()) {
            Write::Full => data.len(),
            Write::Off => return Err(StoreError::PowerLoss),
            Write::Cut(n) => n,
        };
        let mut d = (self.0).0.borrow_mut();
        // A torn write replaces the front of the old sector with the front of the new bytes.
        let old = core::mem::take(&mut d.state[copy]);
        let mut sector = data[..landed].to_vec();
        if landed < data.len() {
            sector.extend_from_slice(old.get(landed..).unwrap_or(&[]));
        }
        d.state[copy] = sector;
        if d.off {
            Err(StoreError::PowerLoss)
        } else {
            Ok(())
        }
    }
}

/// The slot-storage handle of a [`Disk`].
pub struct DiskDevice(Disk);

impl SlotDevice for DiskDevice {
    fn capacity(&self, slot: Slot) -> u64 {
        (self.0).0.borrow().slots[slot.index()].len() as u64
    }

    fn write(&mut self, slot: Slot, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        let landed = match self.0.begin_write(data.len()) {
            Write::Full => data.len(),
            Write::Off => return Err(DeviceError::PowerLoss),
            Write::Cut(n) => n,
        };
        let mut d = (self.0).0.borrow_mut();
        let start = usize::try_from(offset).map_err(|_| DeviceError::OutOfRange)?;
        let end = start
            .checked_add(data.len())
            .ok_or(DeviceError::OutOfRange)?;
        if end > d.slots[slot.index()].len() {
            return Err(DeviceError::OutOfRange);
        }
        d.log.push((slot, offset, data.len()));
        if !d.lose[slot.index()] {
            d.slots[slot.index()][start..start + landed].copy_from_slice(&data[..landed]);
        }
        if d.off {
            Err(DeviceError::PowerLoss)
        } else {
            Ok(())
        }
    }

    fn read(&mut self, slot: Slot, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError> {
        let d = (self.0).0.borrow();
        if d.off {
            return Err(DeviceError::PowerLoss);
        }
        let start = usize::try_from(offset).map_err(|_| DeviceError::OutOfRange)?;
        let end = start
            .checked_add(buf.len())
            .ok_or(DeviceError::OutOfRange)?;
        buf.copy_from_slice(
            d.slots[slot.index()]
                .get(start..end)
                .ok_or(DeviceError::OutOfRange)?,
        );
        Ok(())
    }
}

/// An update source in memory: the components by name, each read from its start.
pub struct MemSource {
    parts: Vec<(String, Vec<u8>, usize)>,
    /// Fails (once the component has delivered this many bytes) with `SourceError`, when set.
    pub fail_after: Option<usize>,
    /// The most bytes one read returns (a network gives small pieces), so an update takes several
    /// device writes.
    pub max_read: usize,
}

impl MemSource {
    /// A source of the given components.
    pub fn new(parts: &[(&str, &[u8])]) -> Self {
        Self {
            parts: parts
                .iter()
                .map(|(n, d)| ((*n).to_string(), d.to_vec(), 0))
                .collect(),
            fail_after: None,
            max_read: 1500,
        }
    }
}

impl Source for MemSource {
    fn read(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, SourceError> {
        let (_, data, pos) = self
            .parts
            .iter_mut()
            .find(|(n, _, _)| n == name)
            .ok_or(SourceError::Missing)?;
        if self.fail_after.is_some_and(|limit| *pos >= limit) {
            return Err(SourceError::Read);
        }
        let n = buf.len().min(self.max_read).min(data.len() - *pos);
        buf[..n].copy_from_slice(&data[*pos..*pos + n]);
        *pos += n;
        Ok(n)
    }
}
