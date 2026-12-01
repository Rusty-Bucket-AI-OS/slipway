// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A plan on the bus** (see [`crate::wire`]): the window sends the plan it made, and the kernel's installer service rebuilds it **from the
//! disk as the kernel reads it**. Nothing the window says is taken on trust: a partition the plan erases is found on the kernel's own copy of
//! the table by its unique GUID and must be where the plan says (and is cleared through the protected list, so a protected one is refused); a
//! partition the plan makes has the name and the type its role gives it; the confirmation (the warning) is worked out from what the steps do (their kinds), not from the `r`/`x` flag or the sentence the window sent.
//!
//! ```text
//! plan<TAB>SETUP<TAB>DISK<TAB>DISK_GUID|-<TAB>TABLE_GUID<TAB>RB_BYTES<TAB>MODEL
//! step<TAB>r|x<TAB>SENTENCE<TAB>erase<TAB>REF;REF...           REF: GUID:FIRST:LAST
//! step<TAB>r|x<TAB>SENTENCE<TAB>delete<TAB>REF
//! step<TAB>r|x<TAB>SENTENCE<TAB>shrink<TAB>REF<TAB>NEW_LAST
//! step<TAB>r|x<TAB>SENTENCE<TAB>create<TAB>esp|data<TAB>FIRST<TAB>LAST<TAB>GUID
//! step<TAB>r|x<TAB>SENTENCE<TAB>reuse<TAB>REF<TAB>esp|data<TAB>FIRST<TAB>LAST<TAB>GUID
//! step<TAB>r|x<TAB>SENTENCE<TAB>format<TAB>esp|data        step<TAB>r|x<TAB>SENTENCE<TAB>copy        step<TAB>r|x<TAB>SENTENCE<TAB>bootentry
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rb_block::Guid;

use crate::disk::{Disk, Layout, Part, type_guid_of};
use crate::error::PlanError;
use crate::ids::{RB_DATA_NAME, RB_EFI_NAME};
use crate::offer::SetupKind;
use crate::protect::{Cleared, Protection};
use crate::step::{NewPart, Plan, Role, Step, StepKind};
use crate::wire::{clean, hex, unhex};

const SETUPS: [(&str, SetupKind); 9] = [
    ("beside-windows", SetupKind::BesideWindows),
    ("beside-linux", SetupKind::BesideLinux),
    ("beside-both", SetupKind::BesideBoth),
    ("beside-other", SetupKind::BesideOther),
    ("replace-windows", SetupKind::ReplaceWindows),
    ("whole-disk", SetupKind::WholeDisk),
    ("advanced", SetupKind::Advanced),
    ("reinstall-keep", SetupKind::ReinstallKeep),
    ("reinstall-wipe", SetupKind::ReinstallWipe),
];

fn role_code(r: Role) -> &'static str {
    match r {
        Role::Esp => "esp",
        Role::Data => "data",
    }
}

fn role_of(code: &str) -> Result<Role, String> {
    match code {
        "esp" => Ok(Role::Esp),
        "data" => Ok(Role::Data),
        other => Err(format!("{other} is not a kind of new partition")),
    }
}

fn reference(c: &Cleared) -> String {
    format!("{}:{}:{}", hex(&c.guid), c.first, c.last)
}

fn new_part(p: &NewPart) -> String {
    format!(
        "{}\t{}\t{}\t{}",
        role_code(p.role),
        p.first,
        p.last,
        hex(&p.guid)
    )
}

/// The plan as lines: the first is the header, the rest are the steps in order.
pub fn encode_plan(plan: &Plan) -> Vec<String> {
    let setup = SETUPS
        .iter()
        .find(|(_, k)| *k == plan.setup)
        .map_or("advanced", |(c, _)| c);
    let mut out = alloc::vec![format!(
        "plan\t{setup}\t{}\t{}\t{}\t{}\t{}",
        clean(&plan.disk_id),
        plan.disk_guid.map_or(String::from("-"), |g| hex(&g)),
        hex(&plan.table_guid),
        plan.rb_bytes,
        clean(&plan.disk_model)
    )];
    for s in &plan.steps {
        let kind = match &s.kind {
            StepKind::EraseTable(all) => format!(
                "erase\t{}",
                all.iter().map(reference).collect::<Vec<_>>().join(";")
            ),
            StepKind::Delete(c) => format!("delete\t{}", reference(c)),
            StepKind::Shrink { target, new_last } => {
                format!("shrink\t{}\t{new_last}", reference(target))
            }
            StepKind::Create(p) => format!("create\t{}", new_part(p)),
            StepKind::Reuse { target, part } => {
                format!("reuse\t{}\t{}", reference(target), new_part(part))
            }
            StepKind::Format(r) => format!("format\t{}", role_code(*r)),
            StepKind::CopySystem => String::from("copy"),
            StepKind::BootEntry => String::from("bootentry"),
        };
        out.push(format!(
            "step\t{}\t{}\t{kind}",
            if s.reversible { 'r' } else { 'x' },
            clean(&s.text)
        ));
    }
    out
}

fn n(text: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .map_err(|_| format!("{text} is not a number"))
}

fn g(text: &str) -> Result<Guid, String> {
    unhex(text).ok_or_else(|| format!("{text} is not a GUID"))
}

/// A `GUID:FIRST:LAST` reference, found on the real disk and cleared through the protected list.
fn clear(
    text: &str,
    disk: &Disk,
    protection: &Protection,
    advanced: bool,
) -> Result<Cleared, String> {
    let mut f = text.split(':');
    let (guid, first, last) = (
        g(f.next().unwrap_or(""))?,
        n(f.next().unwrap_or(""))?,
        n(f.next().unwrap_or(""))?,
    );
    let part: &Part = disk
        .partitions()
        .iter()
        .find(|p| p.guid == guid)
        .ok_or_else(|| String::from("The plan names a partition that is not on the disk."))?;
    if part.first != first || part.last != last {
        return Err(format!(
            "The plan has partition {} (\"{}\") somewhere else than it is on the disk.",
            part.index, part.name
        ));
    }
    let cleared = match protection.clear(part) {
        Err(PlanError::NotPicked { .. }) if advanced => protection.clear_picked(part),
        other => other,
    };
    cleared.map_err(|e| format!("{e}"))
}

fn made(role: Role, f: &[&str]) -> Result<NewPart, String> {
    let [first, last, guid] = f else {
        return Err(String::from("a new partition has the wrong fields"));
    };
    Ok(NewPart {
        role,
        first: n(first)?,
        last: n(last)?,
        guid: g(guid)?,
        type_guid: type_guid_of(role == Role::Esp),
        name: String::from(match role {
            Role::Esp => RB_EFI_NAME,
            Role::Data => RB_DATA_NAME,
        }),
    })
}

fn step_kind(f: &[&str], disk: &Disk, prot: &Protection, adv: bool) -> Result<StepKind, String> {
    let c = |t: &str| clear(t, disk, prot, adv);
    Ok(match f {
        ["erase", list] => StepKind::EraseTable(
            list.split(';')
                .filter(|r| !r.is_empty())
                .map(c)
                .collect::<Result<_, _>>()?,
        ),
        ["delete", r] => StepKind::Delete(c(r)?),
        ["shrink", r, last] => StepKind::Shrink {
            target: c(r)?,
            new_last: n(last)?,
        },
        ["create", role, rest @ ..] => StepKind::Create(made(role_of(role)?, rest)?),
        ["reuse", r, role, rest @ ..] => StepKind::Reuse {
            target: c(r)?,
            part: made(role_of(role)?, rest)?,
        },
        ["format", role] => StepKind::Format(role_of(role)?),
        ["copy"] => StepKind::CopySystem,
        ["bootentry"] => StepKind::BootEntry,
        _ => return Err(String::from("a step of the plan does not read")),
    })
}

/// Whether a step can be undone, from **what it does** and the disk as the kernel reads it: never from the flag or the sentence the window
/// sent. Erasing a table that holds anything (or that cannot be read, so nobody can tell), deleting, shrinking, and reusing a partition
/// (the reinstall's re-making of its own `RB-EFI` too: the old system is gone at its first write, AUD-2026-11-15-155) all destroy
/// something; the steps that only make or fill the plan's own new partitions do not.
fn undoable(kind: &StepKind, disk: &Disk) -> bool {
    match kind {
        StepKind::EraseTable(_) => {
            disk.partitions().is_empty() && !matches!(disk.layout, Layout::Unrecognized)
        }
        StepKind::Delete(_) | StepKind::Shrink { .. } | StepKind::Reuse { .. } => false,
        StepKind::Create(_) | StepKind::Format(_) | StepKind::CopySystem | StepKind::BootEntry => {
            true
        }
    }
}

/// Rebuilds the plan from its lines against `disks` (the machine as the reader of the table sees it now) and `protection`.
///
/// # Errors
/// A sentence for a person: a line that does not read, a partition that is not on the disk or is somewhere else, one that is protected.
pub fn decode_plan(
    lines: &[String],
    disks: &[Disk],
    protection: &Protection,
) -> Result<Plan, String> {
    let (head, steps) = lines
        .split_first()
        .ok_or_else(|| String::from("The plan is empty."))?;
    let f: Vec<&str> = head.split('\t').collect();
    let [
        "plan",
        setup,
        disk_id,
        disk_guid,
        table_guid,
        rb_bytes,
        model,
    ] = f.as_slice()
    else {
        return Err(String::from("The plan has no header."));
    };
    let setup = SETUPS
        .iter()
        .find(|(c, _)| c == setup)
        .map(|(_, k)| *k)
        .ok_or_else(|| format!("{setup} is not a kind of setup"))?;
    let disk = disks
        .iter()
        .find(|d| d.id == *disk_id)
        .ok_or_else(|| format!("There is no disk {disk_id}."))?;
    let advanced = setup == SetupKind::Advanced;
    let mut out: Vec<Step> = Vec::new();
    for line in steps {
        let f: Vec<&str> = line.split('\t').collect();
        let ["step", rev, text, rest @ ..] = f.as_slice() else {
            return Err(String::from("a line of the plan is not a step"));
        };
        // (The window's `r`/`x` is read and dropped: what gives a plan its warning is what its steps do.)
        let _ = rev;
        let kind = step_kind(rest, disk, protection, advanced)?;
        out.push(Step {
            reversible: undoable(&kind, disk),
            kind,
            text: String::from(*text),
        });
    }
    let table = g(table_guid)?;
    let disk_guid = if *disk_guid == "-" {
        None
    } else {
        Some(g(disk_guid)?)
    };
    let plan = Plan::build(
        setup,
        disk_id,
        model,
        disk_guid,
        Some(table),
        n(rb_bytes)?,
        out,
    );
    if plan.table_guid != table {
        return Err(String::from(
            "The plan's disk GUID and table GUID disagree.",
        ));
    }
    plan.check(protection).map_err(|e| format!("{e}"))?;
    Ok(plan)
}
