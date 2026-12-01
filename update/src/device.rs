// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The two traits the A/B code works through: the slots' storage and the update's source.

use crate::slot::Slot;

/// Why a slot read or write failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError {
    /// The power went out (in tests); the device is off until the next boot.
    PowerLoss,
    /// The device failed.
    Io,
    /// The range is outside the slot.
    OutOfRange,
    /// The system is shutting down and asked the writer to stop (power-off or restart): not a failure of the device. The install
    /// is discarded as for any other error, so the boot partition is left settled.
    Stopped,
}

/// The storage of the two system slots (two partitions of the boot disk).
pub trait SlotDevice {
    /// The size of `slot` in bytes.
    fn capacity(&self, slot: Slot) -> u64;
    /// Writes `data` at `offset` in `slot`. Not atomic: a power cut may leave a prefix of it.
    fn write(&mut self, slot: Slot, offset: u64, data: &[u8]) -> Result<(), DeviceError>;
    /// Reads into `buf` from `offset` in `slot`.
    fn read(&mut self, slot: Slot, offset: u64, buf: &mut [u8]) -> Result<(), DeviceError>;
}

/// The update's bytes, component by component (from the network or a file).
pub trait Source {
    /// Reads up to `buf.len()` bytes of component `name` (the next ones each call). Returns 0 when
    /// the component has ended.
    fn read(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, SourceError>;
}

/// Why the source failed. Only a component that is **missing** can be fixed by fetching the full parts (a delta that did not fit,
/// whose full part was not downloaded); a component that is there but could not be read is a failure of its own, never "a delta
/// did not fit" (look B2, F10: a read error on `/data` was taken for one, and 140 MiB were downloaded again for nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// The component is not there.
    Missing,
    /// It is there but could not be read (a disk error, a download that stopped).
    Read,
}
