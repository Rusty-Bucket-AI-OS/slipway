// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **The installer's text on the bus**: what the kernel's installer service sends the window (the disks as they are, the planner's sizes,
//! the protected list) and what the window sends back (the plan it made). Both ends use this module, so they cannot drift. Lines are
//! tab-separated; a field never holds a tab or a line break (they become spaces). The plan half is [`crate::wireplan`].
//!
//! ```text
//! disk<TAB>ID<TAB>SECTOR_SIZE<TAB>SECTORS<TAB>LAYOUT<TAB>PARTS     LAYOUT: empty | unrecognized | damaged | gpt:GUID
//! model<TAB>TEXT            why<TAB>TEXT (a damaged table's sentence)
//! part<TAB>INDEX<TAB>TYPE<TAB>GUID<TAB>FIRST<TAB>LAST<TAB>CONTENT<TAB>USED<TAB>NAME      USED: bytes in use, or - when unknown
//! settings<TAB>HEADROOM_MIN<TAB>HEADROOM_PERCENT<TAB>ESP<TAB>MIN_ESP<TAB>MIN_DATA<TAB>ALIGN
//! protect<TAB>locked|open<TAB>listed|default<TAB>GUID...            (one line each; GUIDs are 32 hex digits, the bytes as they lie on the disk)
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Content, Disk, EfiOwner, Layout, Part};
use crate::error::PlanError;
use crate::protect::Protection;
use crate::settings::Settings;

/// The longest a text field is kept (a model name, a partition name, a step's sentence).
pub const FIELD_MAX: usize = 240;

/// A field as it goes on a line: control characters become spaces, and it is cut at [`FIELD_MAX`] characters.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(FIELD_MAX)
        .collect()
}

/// A GUID as 32 hex digits.
pub fn hex(g: &Guid) -> String {
    let mut s = String::with_capacity(32);
    for b in g {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The GUID in 32 hex digits, if that is what `text` is.
pub fn unhex(text: &str) -> Option<Guid> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut g = [0u8; 16];
    for (i, b) in g.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(g)
}

const CONTENTS: [(&str, Content); 14] = [
    ("efi-windows", Content::Efi(EfiOwner::Windows)),
    ("efi-linux", Content::Efi(EfiOwner::Linux)),
    ("efi-rb", Content::Efi(EfiOwner::RustyBucket)),
    ("efi-unknown", Content::Efi(EfiOwner::Unknown)),
    ("ntfs", Content::WindowsNtfs),
    ("winrec", Content::WindowsRecovery),
    ("msr", Content::MsReserved),
    ("ext4", Content::LinuxExt4),
    ("btrfs", Content::LinuxBtrfs),
    ("linux", Content::LinuxOther),
    ("swap", Content::LinuxSwap),
    ("rbdata", Content::RustyBucketData),
    ("rbdata-unfinished", Content::RustyBucketUnfinished),
    ("unknown", Content::Unknown),
];

fn content_code(c: Content) -> &'static str {
    CONTENTS
        .iter()
        .find(|(_, k)| *k == c)
        .map_or("unknown", |(code, _)| code)
}

fn content_of(code: &str) -> Option<Content> {
    CONTENTS.iter().find(|(c, _)| *c == code).map(|(_, k)| *k)
}

/// One partition's line.
fn part_line(p: &Part) -> String {
    format!(
        "part\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        p.index,
        hex(&p.type_guid),
        hex(&p.guid),
        p.first,
        p.last,
        content_code(p.content),
        p.used_bytes.map_or(String::from("-"), |u| format!("{u}")),
        clean(&p.name)
    )
}

/// The lines for `disk`, its partitions from `from` on, as many as fit in `budget` bytes. Returns the lines (the header and the model first
/// when `from` is 0) and where the next page starts, if this one did not hold them all.
pub fn encode_disk(disk: &Disk, from: usize, budget: usize) -> (String, Option<usize>) {
    let mut out = String::new();
    if from == 0 {
        let layout = match &disk.layout {
            Layout::Empty => String::from("empty"),
            Layout::Unrecognized => String::from("unrecognized"),
            Layout::Damaged(_) => String::from("damaged"),
            Layout::CutShort { disk_guid, .. } => format!("cutshort:{}", hex(disk_guid)),
            Layout::Gpt { disk_guid, .. } => format!("gpt:{}", hex(disk_guid)),
        };
        out.push_str(&format!(
            "disk\t{}\t{}\t{}\t{}\t{}\nmodel\t{}\n",
            clean(&disk.id),
            disk.sector_size,
            disk.sectors,
            layout,
            disk.partitions().len(),
            clean(&disk.model)
        ));
        if let Layout::Damaged(why) = &disk.layout {
            out.push_str(&format!("why\t{}\n", clean(why)));
        }
    }
    let parts = disk.partitions();
    let mut at = from;
    while at < parts.len() {
        let line = part_line(&parts[at]);
        if out.len() + line.len() + 1 > budget {
            return (out, Some(at));
        }
        out.push_str(&line);
        out.push('\n');
        at += 1;
    }
    (out, None)
}

fn num(text: &str, what: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .map_err(|_| format!("{what} is not a number"))
}

fn guid(text: &str, what: &str) -> Result<Guid, String> {
    unhex(text).ok_or_else(|| format!("{what} is not a GUID"))
}

/// Reads the lines of one disk (the pages of `encode_disk`, joined).
///
/// # Errors
/// A sentence for the first line that is wrong.
pub fn decode_disk(text: &str) -> Result<Disk, String> {
    let mut head: Option<(String, u32, u64, String, usize)> = None;
    let (mut model, mut why) = (String::new(), String::new());
    let mut parts: Vec<Part> = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["disk", id, ss, sectors, layout, count] => {
                head = Some((
                    String::from(*id),
                    u32::try_from(num(ss, "the sector size")?)
                        .map_err(|_| String::from("the sector size is too big"))?,
                    num(sectors, "the sector count")?,
                    String::from(*layout),
                    usize::try_from(num(count, "the partition count")?).unwrap_or(usize::MAX),
                ));
            }
            ["model", m] => model = String::from(*m),
            ["why", w] => why = String::from(*w),
            ["part", index, ty, id, first, last, content, used, name] => {
                parts.push(Part {
                    index: u32::try_from(num(index, "a partition number")?)
                        .map_err(|_| String::from("a partition number is too big"))?,
                    type_guid: guid(ty, "a type")?,
                    guid: guid(id, "a partition GUID")?,
                    first: num(first, "a first sector")?,
                    last: num(last, "a last sector")?,
                    name: String::from(*name),
                    content: content_of(content)
                        .ok_or_else(|| format!("{content} is not a kind of partition"))?,
                    used_bytes: if *used == "-" {
                        None
                    } else {
                        Some(num(used, "a used size")?)
                    },
                });
            }
            _ => return Err(format!("a line of the disk does not read: {line}")),
        }
    }
    let (id, sector_size, sectors, layout, count) =
        head.ok_or_else(|| String::from("the disk has no header line"))?;
    if parts.len() != count {
        return Err(format!(
            "the disk says {count} partitions and lists {}",
            parts.len()
        ));
    }
    let layout = match layout.as_str() {
        "empty" => Layout::Empty,
        "unrecognized" => Layout::Unrecognized,
        "damaged" => Layout::Damaged(why),
        other => match (
            other.strip_prefix("gpt:").and_then(unhex),
            other.strip_prefix("cutshort:").and_then(unhex),
        ) {
            (Some(disk_guid), _) => Layout::Gpt {
                disk_guid,
                partitions: parts,
            },
            (_, Some(disk_guid)) => Layout::CutShort {
                disk_guid,
                partitions: parts,
            },
            _ => return Err(format!("{other} is not a kind of table")),
        },
    };
    Ok(Disk {
        id,
        model,
        sector_size,
        sectors,
        layout,
    })
}

/// The planner's sizes as one line.
pub fn encode_settings(s: &Settings) -> String {
    format!(
        "settings\t{}\t{}\t{}\t{}\t{}\t{}\n",
        s.headroom_min_bytes,
        s.headroom_percent,
        s.esp_bytes,
        s.min_esp_bytes,
        s.min_data_bytes,
        s.align_bytes
    )
}

fn settings_of(f: &[&str]) -> Result<Settings, String> {
    let n = |i: usize| num(f.get(i).copied().unwrap_or(""), "a size");
    Ok(Settings {
        headroom_min_bytes: n(1)?,
        headroom_percent: n(2)?,
        esp_bytes: n(3)?,
        min_esp_bytes: n(4)?,
        min_data_bytes: n(5)?,
        align_bytes: n(6)?,
    })
}

/// The protected list as lines, or just the locked line if it would not fit in `budget` bytes (fail closed: everything is protected).
pub fn encode_protection(p: &Protection, budget: usize) -> String {
    let mut out = String::new();
    let word = if p.is_locked() { "locked" } else { "open" };
    let lines = |kind: &str, list: &[Guid]| -> String {
        list.iter()
            .map(|g| format!("protect\t{word}\t{kind}\t{}\n", hex(g)))
            .collect()
    };
    out.push_str(&format!("protect\t{word}\tflag\t-\n"));
    out.push_str(&lines("listed", p.listed()));
    out.push_str(&lines("default", p.by_default_listed()));
    if out.len() > budget {
        return String::from("protect\tlocked\tflag\t-\n");
    }
    out
}

/// Everything `encode_settings` and `encode_protection` said, read back.
///
/// # Errors
/// A sentence for the first line that is wrong.
pub fn decode_environment(text: &str) -> Result<(Settings, Protection), String> {
    let mut settings = None;
    let (mut listed, mut by_default, mut locked) = (Vec::new(), Vec::new(), false);
    for line in text.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        match f.as_slice() {
            ["settings", ..] => settings = Some(settings_of(&f)?),
            ["protect", state, kind, g] => {
                locked |= *state == "locked";
                match *kind {
                    "listed" => listed.push(guid(g, "a protected partition")?),
                    "default" => by_default.push(guid(g, "a protected partition")?),
                    _ => {}
                }
            }
            _ => return Err(format!("a line of the environment does not read: {line}")),
        }
    }
    let settings = settings.ok_or_else(|| String::from("the environment has no sizes"))?;
    let protection = Protection::from_parts(&listed, &by_default, locked)
        .map_err(|e: PlanError| format!("{e}"))?;
    Ok((settings, protection))
}
