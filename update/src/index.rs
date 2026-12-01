// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The update channels: a signed index of what each channel offers, staged rollout percentages, waves
//! for fleets and pausing, as a **versioned** text format read through one strict gateway
//! ([ADR-0048](../../docs/adr/0048-every-saved-format-versioned.md)).
//!
//! ```text
//! rb-update-index 3
//! edition rusty-bucket
//! arch x86_64
//! index-sequence 43
//! channel stable
//! release 0.4.2 17 100 9 active <package sha256> <package size>
//! channel beta
//! release 0.5.1 22 25 1 active <package sha256> <package size>
//! release 0.5.0 20 100 9 paused <package sha256> <package size> from-at-least 0.4.2
//! ```
//!
//! A release line may end with its signed floor, `from-at-least V` (AUD-2026-11-15-176): the oldest installed version the
//! release migrates from, its manifest's. It is optional and read by its key in the same version 3, as the manifest's floor
//! line is; a machine below the floor is not offered the release, so it walks the chain one step at a time.
//!
//! A release lists, newest first (strictly falling `sequence`): its version, its release sequence (the
//! manifest's), the percentage of personal machines it is offered to, how many fleet waves are open
//! (0 to [`MAX_WAVES`]), `active` or `paused`, and the hash and size of its signed package, which is
//! fetched by hash and opened with [`crate::package::Package::open`] like any other.
//!
//! `edition` and `arch` say whom the index is for ([`crate::target`]): [`SignedIndex::open`] refuses another's before
//! the `index-sequence` is read, so another edition's index never moves this machine's [`IndexTrust`]. Versions 1 and 2
//! had no such lines and are refused ([`UpdateError::NoEdition`]): an old index cannot be told apart from another
//! edition's, and no index the machine keeps is saved in them (it keeps only the counter).
//!
//! **Channels are ordered** from the most stable (first) to the latest (last). A machine on a channel is
//! offered the newest eligible release of its own channel **and every channel before it**, so a beta
//! machine gets a release while it is only on beta, and still gets a stable hotfix that is newer than
//! anything beta offers. **Who gets a release** is deterministic: a fleet machine (one with a wave) when
//! its wave is open; a personal machine when its [`bucket`] is below the percentage. A release paused on
//! any channel is offered to nobody.
//!
//! **A channel may be empty** (decision 657): every index lists `stable`, `beta` and `dev`, and a channel with no release yet is
//! a `channel` line with nothing after it. A machine on an empty channel is offered nothing from it (the releases of the more
//! stable channels before it still reach it), and its check says the channel offers no release yet.
//!
//! `index-sequence` goes up by one with every index that is published (the release tool refuses a skipped or repeated one); a
//! machine remembers the highest it has accepted and the hash of that index ([`IndexTrust`]) and refuses an index **lower**
//! than that, so an old index (before a pause, say) cannot be sent again. The same index read again (the next check, before a
//! new one is published) is taken; a **different** index carrying the number already taken is refused (defense in depth behind
//! the tool's ledger, which never signs a number twice).

mod line;
mod rollout;
mod signed;
mod trust;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::error::UpdateError;
use crate::manifest::{body, number, read_version};
use crate::target::Target;
use crate::trust::Trust;
use crate::version::OsVersion;

pub use rollout::{Machine, ManifestFloor, Offer, bucket};
pub use signed::{INDEX_TAG, SignedIndex};
pub use trust::{IndexRefused, IndexTrust, TRUST_VERSION, index_sha256, short_sha256};

/// The version this build reads and writes (the only one). Version 2 added the wave field, version 3 the `edition` and
/// `arch` lines (an older index is [`UpdateError::NoEdition`]).
pub const VERSION: u32 = 3;
const MAGIC: &str = "rb-update-index ";
/// The largest index text read.
pub const MAX_INDEX: usize = 64 << 10;
/// The most channels.
pub const MAX_CHANNELS: usize = 4;
/// The most releases in a channel.
pub const MAX_RELEASES: usize = 16;
/// The most fleet waves (wave 1 is the canary group). A release with this many open is open to every
/// fleet machine.
pub const MAX_WAVES: u8 = 9;

/// One release in a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its OS version.
    pub version: OsVersion,
    /// Its release sequence (the manifest's).
    pub sequence: u64,
    /// The percentage of personal machines (those with no wave) it is offered to (0 to 100).
    pub percent: u8,
    /// How many fleet waves are open (0 to [`MAX_WAVES`]): a fleet machine in wave `w` is offered it
    /// when `w <= waves`.
    pub waves: u8,
    /// Whether the rollout is paused (nobody new is offered it, on any channel).
    pub paused: bool,
    /// The SHA-256 of its signed package.
    pub package_sha256: [u8; 32],
    /// The size of its signed package.
    pub package_size: u64,
    /// Its signed floor (the optional `from-at-least` field, AUD-2026-11-15-176): the oldest installed version it migrates
    /// from, as its manifest says. A machine that runs an older one is not offered it; `None`: any.
    pub from: Option<OsVersion>,
}

/// A channel and its releases, newest first (none: the channel offers nothing yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    /// Its name (`stable`, `beta`).
    pub name: String,
    /// The releases.
    pub releases: Vec<Release>,
}

/// A checked index. The channels are in order, from the most stable to the latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    /// The edition and architecture the index is for (version 3).
    pub target: Target,
    /// The counter that goes up with every published index.
    pub sequence: u64,
    /// The channels.
    pub channels: Vec<Channel>,
}

pub(crate) fn channel_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 16
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-'))
}

impl Index {
    /// Reads an index: the one way in. Checks the size, the version (only the current one; an older one names no
    /// edition, [`UpdateError::NoEdition`], and a newer one is refused), the line order, every field and the limits. It
    /// does not check whom the index is for: opening a signed index ([`SignedIndex::open`]) does, through
    /// [`Self::parse_for`].
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        Self::read(bytes, None)
    }

    /// Reads an index for `target`: like [`Self::parse`], and an index for another edition or architecture is refused
    /// ([`UpdateError::WrongEdition`], [`UpdateError::WrongArch`]) as soon as its lines are read, before the
    /// `index-sequence` or any release.
    pub fn parse_for(bytes: &[u8], target: &Target) -> Result<Self, UpdateError> {
        Self::read(bytes, Some(target))
    }

    fn read(bytes: &[u8], expected: Option<&Target>) -> Result<Self, UpdateError> {
        let mut lines = body(bytes, MAX_INDEX)?
            .split('\n')
            .enumerate()
            .map(|(i, l)| (i + 1, l));
        read_version(lines.next().map_or("", |(_, l)| l), MAGIC, VERSION)?;
        let (edition, arch) = (lines.next(), lines.next());
        let target = Target::read(edition.map(|l| l.1), arch.map(|l| l.1), 2, expected)?;
        let (n, line) = lines
            .next()
            .ok_or(UpdateError::BadLine(4, "index-sequence"))?;
        let sequence = line
            .strip_prefix("index-sequence ")
            .and_then(number)
            .ok_or(UpdateError::BadLine(n, "index-sequence number"))?;
        let mut channels: Vec<Channel> = Vec::new();
        for (n, line) in lines {
            if let Some(name) = line.strip_prefix("channel ") {
                push_channel(&mut channels, name, n)?;
                continue;
            }
            push_release(&mut channels, Release::parse(line, n)?, n)?;
        }
        if channels.is_empty() {
            return Err(UpdateError::BadLine(5, "at least one channel"));
        }
        Ok(Self {
            target,
            sequence,
            channels,
        })
    }

    /// The index as canonical text in the current version (what [`Self::parse`] reads back to an equal
    /// index).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = alloc::format!(
            "{MAGIC}{VERSION}\n{}index-sequence {}\n",
            self.target.lines(),
            self.sequence
        );
        for c in &self.channels {
            s.push_str(&alloc::format!("channel {}\n", c.name));
            for r in &c.releases {
                s.push_str(&r.line());
            }
        }
        s.into_bytes()
    }

    /// The channel called `name`.
    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.name == name)
    }

    /// Every release with its channel's name, channel by channel.
    fn releases(&self) -> impl Iterator<Item = (&str, &Release)> {
        self.channels
            .iter()
            .flat_map(|c| c.releases.iter().map(move |r| (c.name.as_str(), r)))
    }

    /// Whether the release `sequence` is paused on any channel.
    pub fn is_paused(&self, sequence: u64) -> bool {
        self.releases()
            .any(|(_, r)| r.sequence == sequence && r.paused)
    }

    /// The release this machine on `channel` should install, or none. The candidates are the releases
    /// of `channel` and of every channel before it (more stable); one is skipped when it is paused on
    /// any channel, when it is older than what is installed or not newer than the highest ever committed
    /// (`trust`), or when its rollout on that channel does not [reach](Release::reaches) the machine.
    /// The newest candidate left wins (on a tie, the more stable channel). So pausing a bad release
    /// sends machines that have not got it yet to the newest release that is still open to them.
    pub fn choose(&self, channel: &str, machine: &Machine<'_>, trust: &Trust) -> Option<Offer<'_>> {
        self.choose_except(channel, machine, trust, None)
    }

    /// [`Index::choose`], skipping the release `failed` too (AUD-2026-11-15-174): the one whose trial failed on this machine (its
    /// slot is marked bad) is not offered again; the newest other candidate is. The person can still install it by its folder.
    ///
    /// A release whose floor (`from-at-least`) is newer than the installed version is skipped as well (AUD-2026-11-15-176), so
    /// a machine a few releases behind walks the chain: it is offered the newest release it may install, and once that is
    /// kept, the next ([`Index::step_first`] names what waits).
    pub fn choose_except(
        &self,
        channel: &str,
        machine: &Machine<'_>,
        trust: &Trust,
        failed: Option<u64>,
    ) -> Option<Offer<'_>> {
        self.choose_read(channel, machine, trust, failed, &[])
    }

    /// [`Index::choose_except`], with the floors this machine read from releases' signed manifests (`read`), which win over
    /// their index lines (AUD-2026-11-15-176, second review). An index whose line names no floor, or a lower one, than the
    /// manifest cannot make the machine take the same release again and again: the install refuses it (`Trust::check`), the
    /// machine notes the manifest's floor, and the next choice walks to the release it may install. A line with a higher floor
    /// than the manifest's does not hold back a release the machine read and may install.
    pub fn choose_read(
        &self,
        channel: &str,
        machine: &Machine<'_>,
        trust: &Trust,
        failed: Option<u64>,
        read: &[ManifestFloor],
    ) -> Option<Offer<'_>> {
        self.pick(channel, machine, trust, failed, Some(read))
    }

    /// The newer release that waits for a step between (AUD-2026-11-15-176): the one [`Index::choose_except`] would offer if
    /// floors were not checked, when its floor is newer than the installed version. `None` when nothing waits for a floor.
    /// `update check` says that release comes after the one offered now.
    pub fn step_first(
        &self,
        channel: &str,
        machine: &Machine<'_>,
        trust: &Trust,
        failed: Option<u64>,
    ) -> Option<Offer<'_>> {
        self.step_first_read(channel, machine, trust, failed, &[])
    }

    /// [`Index::step_first`], with the floors read from signed manifests ([`Index::choose_read`]).
    pub fn step_first_read(
        &self,
        channel: &str,
        machine: &Machine<'_>,
        trust: &Trust,
        failed: Option<u64>,
        read: &[ManifestFloor],
    ) -> Option<Offer<'_>> {
        self.pick(channel, machine, trust, failed, None)
            .filter(|o| !o.release.floor_met_read(trust, read))
    }

    fn pick(
        &self,
        channel: &str,
        machine: &Machine<'_>,
        trust: &Trust,
        failed: Option<u64>,
        floors: Option<&[ManifestFloor]>,
    ) -> Option<Offer<'_>> {
        let k = self.channels.iter().position(|c| c.name == channel)?;
        let mut best: Option<Offer<'_>> = None;
        for c in &self.channels[..=k] {
            let found = c.releases.iter().find(|r| {
                r.version >= trust.installed
                    && r.sequence > trust.high_water
                    && Some(r.sequence) != failed
                    && floors.is_none_or(|read| r.floor_met_read(trust, read))
                    && !self.is_paused(r.sequence)
                    && r.reaches(&c.name, machine)
            });
            if let Some(r) = found
                && best.is_none_or(|b| r.sequence > b.release.sequence)
            {
                best = Some(Offer {
                    channel: &c.name,
                    release: r,
                });
            }
        }
        best
    }
}

/// Whether `release` names a different package than a release with the same sequence on another channel
/// (one sequence is one package everywhere; only the rollout fields may differ).
fn clashes(channels: &[Channel], release: &Release) -> bool {
    channels.iter().flat_map(|c| &c.releases).any(|r| {
        r.sequence == release.sequence
            && (r.version, r.package_sha256, r.package_size, r.from)
                != (
                    release.version,
                    release.package_sha256,
                    release.package_size,
                    release.from,
                )
    })
}

fn push_release(channels: &mut [Channel], release: Release, n: usize) -> Result<(), UpdateError> {
    if clashes(channels, &release) {
        return Err(UpdateError::BadLine(
            n,
            "one package for a release sequence on every channel",
        ));
    }
    let channel = channels
        .last_mut()
        .ok_or(UpdateError::BadLine(n, "a channel line first"))?;
    if channel.releases.len() >= MAX_RELEASES
        || channel
            .releases
            .last()
            .is_some_and(|r| r.sequence <= release.sequence)
    {
        return Err(UpdateError::BadLine(n, "at most 16 releases, newest first"));
    }
    channel.releases.push(release);
    Ok(())
}

fn push_channel(channels: &mut Vec<Channel>, name: &str, n: usize) -> Result<(), UpdateError> {
    if !channel_name_ok(name)
        || channels.iter().any(|c| c.name == name)
        || channels.len() >= MAX_CHANNELS
    {
        return Err(UpdateError::BadLine(n, "a new channel name"));
    }
    channels.push(Channel {
        name: name.to_string(),
        releases: Vec::new(),
    });
    Ok(())
}
