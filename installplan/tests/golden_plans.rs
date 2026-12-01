// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Golden plans for realistic layouts: what is offered and the plan behind each ready offer.

mod common;

use common::layouts::*;
use installplan::{Availability, Counter, Machine, NoResize, Offer, Planner, Protection, Settings};

fn describe(machine: &Machine, protection: &Protection) -> String {
    let settings = Settings::default();
    let planner = Planner::new(machine, &settings, protection, &NoResize);
    let mut out = String::new();
    for offer in planner.offers() {
        out.push_str(&format!("== {} [{}] ==\n", offer.title, offer.disk));
        match &offer.availability {
            Availability::Ready => {
                out.push_str("ready\n");
                let plan = planner
                    .plan(&offer, None, &mut Counter::default())
                    .expect("a ready offer plans");
                out.push_str(&plan.to_text());
            }
            Availability::Unavailable(why) => out.push_str(&format!("unavailable: {why}\n")),
            Availability::Refused(why) => out.push_str(&format!("refused: {why}\n")),
        }
        out.push('\n');
    }
    out
}

fn machine(d: installplan::Disk) -> Machine {
    Machine { disks: vec![d] }
}

#[test]
fn the_dev_nuc() {
    common::golden("nuc", &describe(&nuc_machine(), &nuc_protection()));
}

#[test]
fn a_windows_only_laptop_with_no_free_space() {
    common::golden(
        "windows_full",
        &describe(&machine(windows_laptop(0)), &Protection::default()),
    );
}

#[test]
fn a_windows_only_laptop_with_free_space() {
    common::golden(
        "windows_free",
        &describe(&machine(windows_laptop(100)), &Protection::default()),
    );
}

#[test]
fn a_linux_only_laptop() {
    common::golden(
        "linux",
        &describe(&machine(linux_laptop()), &Protection::default()),
    );
}

#[test]
fn a_dual_boot_machine() {
    common::golden(
        "dual_boot",
        &describe(&machine(dual_boot()), &Protection::default()),
    );
}

#[test]
fn an_empty_disk() {
    common::golden(
        "empty",
        &describe(&machine(empty_disk()), &Protection::default()),
    );
}

#[test]
fn offers_never_lie() {
    // Every offer marked ready plans, every other one does not.
    let settings = Settings::default();
    for m in [
        nuc_machine(),
        machine(windows_laptop(0)),
        machine(linux_laptop()),
        machine(dual_boot()),
        machine(empty_disk()),
    ] {
        let prot = nuc_protection();
        let planner = Planner::new(&m, &settings, &prot, &NoResize);
        for o in planner.offers() {
            let r = planner.plan(&o, None, &mut Counter::default());
            assert_eq!(
                r.is_ok(),
                o.availability == Availability::Ready,
                "{} on {}",
                o.title,
                o.disk
            );
            let _: &Offer = &o;
        }
    }
}
