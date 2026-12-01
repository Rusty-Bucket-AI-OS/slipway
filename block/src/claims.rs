// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **One writer per volume** (install audit 2026-10-26, H1): who is writing a partition, or a whole disk, right now. A writer
//! claims what it writes before it mounts or repairs it and lets go when it is done; a second claim of the same partition, or of
//! the disk it is on, is refused with the first writer's name. Two FAT drivers over one volume each trust their own cached FAT and
//! "clean up" the other's change in flight, so a volume is never mounted for writing, and never repaired, while another writer
//! holds it.
//!
//! The guard ([`crate::guarded`]) says *whether* a partition may be written at all; this says *who* writes it now.

use alloc::string::String;
use alloc::vec::Vec;

/// A claim's number, to let go of it.
pub type Ticket = u64;

/// One writer: the disk, the partition (`None`: the whole disk), and who it is (in words).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    ticket: Ticket,
    disk: String,
    part: Option<u32>,
    who: &'static str,
}

/// The claims of the writers at work.
#[derive(Debug, Default)]
pub struct Claims {
    held: Vec<Held>,
    next: Ticket,
}

impl Claims {
    /// No writer at work.
    pub const fn new() -> Self {
        Self {
            held: Vec::new(),
            next: 1,
        }
    }

    /// Who writes partition `part` of `disk` (or, for `None`, any part of it) now, if anyone.
    pub fn holder(&self, disk: &str, part: Option<u32>) -> Option<&'static str> {
        self.held
            .iter()
            .find(|h| h.disk == disk && (h.part.is_none() || part.is_none() || h.part == part))
            .map(|h| h.who)
    }

    /// Claims partition `part` of `disk` (`None`: the whole disk) for `who`.
    ///
    /// # Errors
    /// The name of the writer that holds it, or the disk it is on.
    pub fn claim(
        &mut self,
        disk: &str,
        part: Option<u32>,
        who: &'static str,
    ) -> Result<Ticket, &'static str> {
        if let Some(other) = self.holder(disk, part) {
            return Err(other);
        }
        let ticket = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.held.push(Held {
            ticket,
            disk: String::from(disk),
            part,
            who,
        });
        Ok(ticket)
    }

    /// Lets go of the claim `ticket` (nothing happens for one already let go of).
    pub fn release(&mut self, ticket: Ticket) {
        self.held.retain(|h| h.ticket != ticket);
    }

    /// Forgets every claim on `disk` (the disk was taken away).
    pub fn forget_disk(&mut self, disk: &str) {
        self.held.retain(|h| h.disk != disk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partition_has_one_writer_at_a_time() {
        let mut c = Claims::new();
        let t = c.claim("vda", Some(1), "Drydock").expect("free");
        assert_eq!(c.claim("vda", Some(1), "a mount"), Err("Drydock"));
        // Another partition of the disk, and another disk, are free.
        assert!(c.claim("vda", Some(2), "a mount").is_ok());
        assert!(c.claim("vdb", Some(1), "a mount").is_ok());
        c.release(t);
        assert!(c.claim("vda", Some(1), "a mount").is_ok());
    }

    #[test]
    fn a_whole_disk_claim_and_a_partition_claim_exclude_each_other() {
        let mut c = Claims::new();
        let disk = c.claim("nvme0", None, "the installer").expect("free");
        assert_eq!(c.claim("nvme0", Some(1), "Drydock"), Err("the installer"));
        assert_eq!(c.holder("nvme0", Some(7)), Some("the installer"));
        c.release(disk);
        let part = c.claim("nvme0", Some(1), "Drydock").expect("free again");
        assert_eq!(c.claim("nvme0", None, "the installer"), Err("Drydock"));
        c.release(part);
        c.release(part);
        assert_eq!(c.holder("nvme0", None), None);
    }

    #[test]
    fn a_disk_taken_away_takes_its_claims_with_it() {
        let mut c = Claims::new();
        c.claim("sda", Some(1), "a mount").expect("free");
        c.claim("sdb", Some(1), "a mount").expect("free");
        c.forget_disk("sda");
        assert_eq!(c.holder("sda", None), None);
        assert_eq!(c.holder("sdb", None), Some("a mount"));
    }
}
