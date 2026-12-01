// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Applying a delta as it streams in, checking every block against the signed block map.
//!
//! The output is built one block at a time. A block is written to the output **only after** its SHA-256
//! equals the block map's entry, so nothing the delta or the old image holds can put an unverified
//! byte in the new slot. At the end the SHA-256 of the whole output must be the manifest's, and the
//! delta must have been used up exactly. Everything the delta says is checked as it is read: the
//! header against what the manifest promised, the operation count, every length and range.
//!
//! **Few requests** (AUD-2026-11-14-45): the old component is read up to [`CHUNK`] at a time, and checked blocks are gathered and
//! written [`CHUNK`] at a time, not one block per request.

use alloc::vec::Vec;

use sha2::{Digest, Sha256};

use crate::delta::{HEADER_LEN, MAGIC, OP_COPY, OP_DATA, VERSION};
use crate::install::CHUNK;
use crate::stream::digests_equal;

/// Why a delta was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchError {
    /// Not a delta.
    BadMagic,
    /// A version this build does not know.
    UnsupportedVersion(u16),
    /// The header does not say what the manifest promised (block size, lengths) or is malformed.
    BadHeader,
    /// More operations than the new component could need.
    TooManyOps,
    /// An operation tag that does not exist, or an empty operation.
    BadOp,
    /// A copy outside the old component.
    CopyOutOfRange,
    /// The operations produce more than the new component's length.
    TooLong,
    /// The delta ended before the new component was complete, or has bytes after the end.
    BadLength,
    /// A block of the output does not match the block map (the block's number).
    BlockMismatch(u64),
    /// The whole output does not match the manifest's hash.
    WholeMismatch,
    /// Reading the old component failed.
    Base,
    /// Writing the output failed (a power cut, in tests).
    Out,
}

/// The old component, read at offsets inside it.
pub trait BaseRead {
    /// Fills `buf` from `offset` in the old component.
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), PatchError>;
}

/// Where the new component goes, written at offsets inside it, in order.
pub trait PatchOut {
    /// Writes `data` at `offset` in the new component.
    fn write(&mut self, offset: u64, data: &[u8]) -> Result<(), PatchError>;
}

/// What the manifest promises about the patch.
#[derive(Clone, Copy, Debug)]
pub struct PatchParams<'a> {
    /// The block size.
    pub block_size: u32,
    /// The new component's length.
    pub new_len: u64,
    /// The old component's length.
    pub base_len: u64,
    /// The block map (already checked against the manifest's hash).
    pub blocks: &'a [u8],
    /// The SHA-256 of the whole new component.
    pub expected: [u8; 32],
}

enum Stage {
    Header,
    Tag,
    CopyArgs,
    DataLen,
    DataBody(u64),
    Done,
}

/// The streaming applier.
pub struct Patcher<'a, B: BaseRead, O: PatchOut> {
    p: PatchParams<'a>,
    base: B,
    out: O,
    stage: Stage,
    field: Vec<u8>,
    ops_left: u32,
    block: Vec<u8>,
    /// Checked blocks not yet written: they end at `produced`.
    pending: Vec<u8>,
    produced: u64,
    whole: Sha256,
}

impl<'a, B: BaseRead, O: PatchOut> Patcher<'a, B, O> {
    /// A patcher for `params`, reading the old component from `base` and writing to `out`.
    pub fn new(params: PatchParams<'a>, base: B, out: O) -> Self {
        Self {
            p: params,
            base,
            out,
            stage: Stage::Header,
            field: Vec::new(),
            ops_left: 0,
            block: Vec::new(),
            pending: Vec::new(),
            produced: 0,
            whole: Sha256::new(),
        }
    }

    /// Takes the next bytes of the delta.
    pub fn feed(&mut self, mut data: &[u8]) -> Result<(), PatchError> {
        while !data.is_empty() {
            if let Stage::DataBody(left) = self.stage {
                let n = usize::try_from(left).unwrap_or(usize::MAX).min(data.len());
                self.emit(&data[..n])?;
                data = &data[n..];
                self.stage = if left == n as u64 {
                    self.next_op()
                } else {
                    Stage::DataBody(left - n as u64)
                };
                continue;
            }
            let need = match self.stage {
                Stage::Header => HEADER_LEN,
                Stage::Tag => 1,
                Stage::CopyArgs => 8,
                Stage::DataLen => 4,
                Stage::Done => return Err(PatchError::BadLength),
                Stage::DataBody(_) => 0,
            };
            let take = (need - self.field.len()).min(data.len());
            self.field.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.field.len() == need {
                let field = core::mem::take(&mut self.field);
                self.field_done(&field)?;
            }
        }
        Ok(())
    }

    fn next_op(&self) -> Stage {
        if self.ops_left == 0 {
            Stage::Done
        } else {
            Stage::Tag
        }
    }

    fn field_done(&mut self, f: &[u8]) -> Result<(), PatchError> {
        let u32_at = |o: usize| u32::from_le_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]]);
        match self.stage {
            Stage::Header => {
                if f[0..4] != MAGIC {
                    return Err(PatchError::BadMagic);
                }
                let version = u16::from_le_bytes([f[4], f[5]]);
                if version != VERSION {
                    return Err(PatchError::UnsupportedVersion(version));
                }
                let u64_at = |o: usize| {
                    u64::from_le_bytes([
                        f[o],
                        f[o + 1],
                        f[o + 2],
                        f[o + 3],
                        f[o + 4],
                        f[o + 5],
                        f[o + 6],
                        f[o + 7],
                    ])
                };
                let blocks = self.p.new_len.div_ceil(u64::from(self.p.block_size));
                if f[6..8] != [0, 0]
                    || u32_at(8) != self.p.block_size
                    || u64_at(12) != self.p.new_len
                    || u64_at(20) != self.p.base_len
                    || self.p.blocks.len() as u64 != blocks * 32
                {
                    return Err(PatchError::BadHeader);
                }
                self.ops_left = u32_at(28);
                if u64::from(self.ops_left) > blocks + 1 {
                    return Err(PatchError::TooManyOps);
                }
                self.stage = self.next_op();
                if self.ops_left == 0 {
                    self.stage = Stage::Done;
                }
            }
            Stage::Tag => {
                self.ops_left -= 1;
                self.stage = match f[0] {
                    OP_COPY => Stage::CopyArgs,
                    OP_DATA => Stage::DataLen,
                    _ => return Err(PatchError::BadOp),
                };
            }
            Stage::CopyArgs => {
                self.copy(u64::from(u32_at(0)), u64::from(u32_at(4)))?;
                self.stage = self.next_op();
            }
            Stage::DataLen => {
                let len = u32_at(0);
                if len == 0 {
                    return Err(PatchError::BadOp);
                }
                self.stage = Stage::DataBody(u64::from(len));
            }
            Stage::DataBody(_) | Stage::Done => {}
        }
        Ok(())
    }

    /// Copies `count` whole blocks of the old component, starting at block `first`.
    fn copy(&mut self, first: u64, count: u64) -> Result<(), PatchError> {
        let bs = u64::from(self.p.block_size);
        if count == 0 {
            return Err(PatchError::BadOp);
        }
        let start = first.checked_mul(bs).ok_or(PatchError::CopyOutOfRange)?;
        let end = first
            .checked_add(count)
            .and_then(|e| e.checked_mul(bs))
            .ok_or(PatchError::CopyOutOfRange)?;
        // The last block of the old component may be short; a copy may end there but not go past it.
        if start >= self.p.base_len || end - bs >= self.p.base_len {
            return Err(PatchError::CopyOutOfRange);
        }
        let end = end.min(self.p.base_len);
        let mut at = start;
        let piece = (CHUNK as u64 / bs).max(1) * bs;
        let mut buf = alloc::vec![0u8; usize::try_from(piece.min(end - start)).unwrap_or(CHUNK)];
        while at < end {
            let n = usize::try_from(end - at).map_or(buf.len(), |l| l.min(buf.len()));
            self.base.read(at, &mut buf[..n])?;
            self.emit(&buf[..n])?;
            at += n as u64;
        }
        Ok(())
    }

    /// Adds output bytes, checking and writing each block as it completes.
    fn emit(&mut self, mut data: &[u8]) -> Result<(), PatchError> {
        let bs = self.p.block_size as usize;
        if self.produced + (self.block.len() + data.len()) as u64 > self.p.new_len {
            return Err(PatchError::TooLong);
        }
        while !data.is_empty() {
            let n = (bs - self.block.len()).min(data.len());
            self.block.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.block.len() == bs {
                self.flush_block()?;
            }
        }
        Ok(())
    }

    fn flush_block(&mut self) -> Result<(), PatchError> {
        let index = self.produced / u64::from(self.p.block_size);
        let at = usize::try_from(index * 32).map_err(|_| PatchError::TooLong)?;
        let want: &[u8] = self.p.blocks.get(at..at + 32).ok_or(PatchError::TooLong)?;
        let got: [u8; 32] = Sha256::digest(&self.block).into();
        let mut want32 = [0u8; 32];
        want32.copy_from_slice(want);
        if !digests_equal(&got, &want32) {
            return Err(PatchError::BlockMismatch(index));
        }
        self.whole.update(&self.block);
        self.produced += self.block.len() as u64;
        self.pending.extend_from_slice(&self.block);
        self.block.clear();
        if self.pending.len() >= CHUNK {
            self.write_pending()?;
        }
        Ok(())
    }

    /// Writes the checked blocks gathered so far, in one request.
    fn write_pending(&mut self) -> Result<(), PatchError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let at = self.produced - self.pending.len() as u64;
        self.out.write(at, &self.pending)?;
        self.pending.clear();
        Ok(())
    }

    /// The delta ended: the last block is checked, and the output must be complete and match the
    /// manifest's hash. Gives back the base and the output.
    pub fn finish(mut self) -> Result<(B, O), PatchError> {
        if !matches!(self.stage, Stage::Done) {
            return Err(PatchError::BadLength);
        }
        if !self.block.is_empty() {
            self.flush_block()?;
        }
        if self.produced != self.p.new_len {
            return Err(PatchError::BadLength);
        }
        let whole: [u8; 32] = self.whole.clone().finalize().into();
        if !digests_equal(&whole, &self.p.expected) {
            return Err(PatchError::WholeMismatch);
        }
        self.write_pending()?;
        Ok((self.base, self.out))
    }
}
