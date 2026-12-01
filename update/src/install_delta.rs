// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Building one component of the new image from a delta and the installed image.

use core::cell::{Cell, RefCell};

use alloc::format;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};

use crate::delta_entry::DeltaEntry;
use crate::device::{DeviceError, SlotDevice, Source};
use crate::error::UpdateError;
use crate::install::CHUNK;
use crate::manifest::Component;
use crate::patch::{BaseRead, PatchError, PatchOut, PatchParams, Patcher};
use crate::slot::Slot;
use crate::state::StateStore;
use crate::stream::digests_equal;
use crate::updater::{SlotError, Updater};

/// How a component of an install was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The full image was downloaded (no delta was offered).
    Full,
    /// Built from the delta and the installed image.
    Delta,
    /// A delta was offered but failed, so the full image was used.
    FullAfterDelta,
}

/// The device behind both the old and the new component, with the last device error remembered (a
/// power cut must not look like a bad delta).
struct Io<'a, D: SlotDevice> {
    device: RefCell<&'a mut D>,
    failure: Cell<Option<DeviceError>>,
}

struct Base<'a, 'b, D: SlotDevice> {
    io: &'a Io<'b, D>,
    slot: Slot,
    start: u64,
}

struct Out<'a, 'b, D: SlotDevice> {
    io: &'a Io<'b, D>,
    slot: Slot,
    start: u64,
}

impl<D: SlotDevice> BaseRead for Base<'_, '_, D> {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), PatchError> {
        let r = self
            .io
            .device
            .borrow_mut()
            .read(self.slot, self.start + offset, buf);
        r.map_err(|e| {
            self.io.failure.set(Some(e));
            PatchError::Base
        })
    }
}

impl<D: SlotDevice> PatchOut for Out<'_, '_, D> {
    fn write(&mut self, offset: u64, data: &[u8]) -> Result<(), PatchError> {
        let r = self
            .io
            .device
            .borrow_mut()
            .write(self.slot, self.start + offset, data);
        r.map_err(|e| {
            self.io.failure.set(Some(e));
            PatchError::Out
        })
    }
}

/// Reads the whole of source item `name`, at most `max` bytes, hashing it.
fn read_all(
    source: &mut dyn Source,
    name: &str,
    max: u64,
) -> Result<(Vec<u8>, [u8; 32]), SlotError> {
    let mut out = Vec::new();
    let mut buf = alloc::vec![0u8; CHUNK];
    loop {
        let n = source.read(name, &mut buf).map_err(SlotError::Source)?;
        if n == 0 {
            break;
        }
        if (out.len() + n) as u64 > max {
            return Err(SlotError::Update(UpdateError::TooLong));
        }
        out.extend_from_slice(&buf[..n]);
    }
    let hash = Sha256::digest(&out).into();
    Ok((out, hash))
}

impl<S: StateStore, D: SlotDevice> Updater<S, D> {
    /// Builds component `c` in `target` at `offset` from its delta. Checks, in order: the block map
    /// against the signed hash, the installed component against the hash the delta was made for, then
    /// every block as it is produced, the delta file's hash and the whole output's hash.
    pub(crate) fn apply_delta(
        &mut self,
        target: Slot,
        offset: u64,
        c: &Component,
        d: &DeltaEntry,
        source: &mut dyn Source,
    ) -> Result<(), SlotError> {
        let (blocks, blocks_hash) =
            read_all(source, &format!("{}.blocks", c.name), d.blocks_len(c.size))?;
        if blocks.len() as u64 != d.blocks_len(c.size)
            || !digests_equal(&blocks_hash, &d.blocks_sha256)
        {
            return Err(SlotError::Update(UpdateError::HashMismatch));
        }
        let active = self.state.active;
        if d.base_offset.saturating_add(d.base_size) > self.device.capacity(active) {
            return Err(SlotError::TooBig);
        }
        self.check_base(active, d)?;
        let io = Io {
            device: RefCell::new(&mut self.device),
            failure: Cell::new(None),
        };
        let params = PatchParams {
            block_size: d.block_size,
            new_len: c.size,
            base_len: d.base_size,
            blocks: &blocks,
            expected: c.sha256,
        };
        let base = Base {
            io: &io,
            slot: active,
            start: d.base_offset,
        };
        let out = Out {
            io: &io,
            slot: target,
            start: offset,
        };
        let result = Self::stream_delta(Patcher::new(params, base, out), d, c, source);
        if let Some(e) = io.failure.get() {
            return Err(SlotError::Device(e));
        }
        result
    }

    fn stream_delta<B: BaseRead, O: PatchOut>(
        mut patcher: Patcher<'_, B, O>,
        d: &DeltaEntry,
        c: &Component,
        source: &mut dyn Source,
    ) -> Result<(), SlotError> {
        let name = format!("{}.delta", c.name);
        let mut hasher = Sha256::new();
        let mut seen = 0u64;
        let mut buf = alloc::vec![0u8; CHUNK];
        loop {
            let n = source.read(&name, &mut buf).map_err(SlotError::Source)?;
            if n == 0 {
                break;
            }
            seen += n as u64;
            if seen > d.delta_size {
                return Err(SlotError::Update(UpdateError::TooLong));
            }
            hasher.update(&buf[..n]);
            patcher.feed(&buf[..n]).map_err(SlotError::Patch)?;
        }
        patcher.finish().map_err(SlotError::Patch)?;
        let hash: [u8; 32] = hasher.finalize().into();
        if seen != d.delta_size || !digests_equal(&hash, &d.delta_sha256) {
            return Err(SlotError::Update(UpdateError::HashMismatch));
        }
        Ok(())
    }

    /// The installed component must be exactly the one the delta was made against.
    fn check_base(&mut self, active: Slot, d: &DeltaEntry) -> Result<(), SlotError> {
        let mut hasher = Sha256::new();
        let mut buf = alloc::vec![0u8; CHUNK];
        let mut at = 0u64;
        while at < d.base_size {
            let n = usize::try_from(d.base_size - at).map_or(CHUNK, |l| l.min(CHUNK));
            self.device
                .read(active, d.base_offset + at, &mut buf[..n])?;
            hasher.update(&buf[..n]);
            at += n as u64;
        }
        let hash: [u8; 32] = hasher.finalize().into();
        if digests_equal(&hash, &d.base_sha256) {
            Ok(())
        } else {
            Err(SlotError::Update(UpdateError::HashMismatch))
        }
    }
}
