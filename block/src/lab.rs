// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The partitions the block layer itself treats specially, by name, and the dev NUC's partition GUIDs.
//!
//! **There is no lab hard-deny and no allow-list** (decision 441, ADR-0096): the dev NUC's Fedora (partitions 1 to 3) and Scratch (8) are
//! ordinary partitions, mounted and writable like any other. Agents still never write them on their own (`CLAUDE.md`, "Safety rules").
//! The installer has no list of them either (decision 632): it protects Linux's partitions on every machine, these included, and
//! nothing more because the machine is the dev NUC. [`DEV_NUC_PARTITIONS`] is kept for the tests that prove exactly that.
//!
//! What is never written on any disk: an install stick's `RB-PROVISIONS` partition ([`always_protected_slots`]); the boot stick's own `RB-LOGS`
//! is the kernel's alone ([`is_kernel_only`]).

use alloc::vec::Vec;

use crate::gpt::{Guid, Table, guid_from_text};

/// The EFI System partition type, as its 16 bytes lie on the disk (C12A7328-F81F-11D2-BA4B-00A0C93EC93B).
pub const EFI_SYSTEM: Guid = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

/// The dev NUC 12's Fedora boot partition (p1), `/boot` (p2), root (p3) and Scratch (p8), by their unique GUIDs, for the tests: nothing
/// treats them specially (decisions 441 and 632).
/// `installplan/tests/golden/protect-nuc-v1.toml` is the source and a test keeps them equal.
pub const DEV_NUC_PARTITIONS: [Guid; 4] = [
    guid_from_text("c5161d4a-545e-43b1-86ad-c56a73471d20"),
    guid_from_text("2539c31d-5792-4905-b4b1-ba600bd0bf1a"),
    guid_from_text("1c45d64c-0710-4fde-8a7f-394c62906e18"),
    guid_from_text("17a4daaf-779c-43a6-897c-37d77f046191"),
];

/// The disk GUID every image is built with (`xtask/src/image.rs`, `DISK_GUID`; a test keeps them equal). A stick that still carries it was
/// written with plain `dd` and has not got its own identity yet (AUD-2026-11-15-191): its first table write gives it one
/// (`trymode::stickid`).
pub const IMAGE_DISK_GUID: Guid = guid_from_text("5b1f7c1e-52b0-4c4e-9a3c-7b1a0d7e0001");

/// The GPT name of an install stick's read-only partition (the Provisions the stick offers): it appears as a volume and nothing can ever be
/// written to it, on any disk.
pub const PROVISIONS_NAME: &str = "RB-PROVISIONS";

/// The GPT name of the Live USB's session partition (decisions 289 and 604): a small FAT volume made with the stick, where the live session
/// is saved (when the person turns saving on), the kept add-ons and the appliance record live. Only on the stick the system started from.
pub const SESSION_NAME: &str = "RB-SESSION";

/// The name sticks written before decision 604 (2026-11-15) gave their session partition. **The input of a migration only**
/// (ADR-0082), not a second name: such a stick's partition is recognized by its type and this name ([`is_session`]) and relabeled
/// [`SESSION_NAME`] on its next write. It goes at 1.0 final, with every other migration.
pub const PREVIOUS_SESSION_NAME: &str = "RB-TRYSAVE";

/// The Microsoft basic data partition type (EBD0A0A2-B9E5-4433-87C0-68B6B72699C7), as its 16 bytes lie on the disk: the type the stick's
/// session partition has always had.
pub const BASIC_DATA: Guid = guid_from_text("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7");

/// Whether a partition named `name` of type `type_guid` is a stick's session partition: [`SESSION_NAME`], or a stick written before the
/// rename, whose partition of the basic data type still has [`PREVIOUS_SESSION_NAME`] (relabeled on its next write: [`needs_relabel`]).
/// Only the stick the system started from counts; the callers check that.
pub fn is_session(name: &str, type_guid: &Guid) -> bool {
    name == SESSION_NAME || needs_relabel(name, type_guid)
}

/// Whether the session partition `name` (type `type_guid`) is from before the rename and gets [`SESSION_NAME`] on its next write.
pub fn needs_relabel(name: &str, type_guid: &Guid) -> bool {
    name == PREVIOUS_SESSION_NAME && *type_guid == BASIC_DATA
}

/// The GPT name of the Live USB's log partition (decision 433): a 512 MiB FAT32 volume on which the stick keeps its own logs, readable on any
/// computer. It is the kernel's own: only the log writer ever writes it (and only on the stick the system started from), and it is never shown
/// to apps as a volume.
pub const LOGS_NAME: &str = "RB-LOGS";

/// Whether a partition named `name` is named like the stick's log partition ([`LOGS_NAME`]). Only **the stick's own** (on the disk the system
/// started from, which the kernel's registry checks by the disk's GUID) belongs to the kernel alone: the registry keeps it
/// ([`crate::GuardedDisk::set_kept`]), and no app and no mount writes it. A partition elsewhere with that name is the person's like any other (restriction answer 10).
pub fn is_kernel_only(name: &str) -> bool {
    name == LOGS_NAME
}

/// What a person is told when a write to a protected partition is refused.
pub const PROTECTED_REASON: &str =
    "this partition is never written: it is an install stick's read-only RB-PROVISIONS partition";

/// The slots of `table` that are never written on **any** disk: an install stick's `RB-PROVISIONS` partition.
pub fn always_protected_slots(table: &Table) -> Vec<u32> {
    table
        .partitions
        .iter()
        .filter(|p| p.name == PROVISIONS_NAME)
        .map(|p| p.index)
        .collect()
}
