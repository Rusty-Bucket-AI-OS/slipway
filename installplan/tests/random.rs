// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Seeded random layouts: whatever the layout, the protected list and the person's picks, every
//! plan that is made is sound, every one that is not has a reason, and a plan applied to an image
//! leaves every partition it does not name byte-for-byte as it was. `RANDOM_SEED` replays a failure.

mod common;

use common::{Item, K, assert_sound, disk, guid_of, image};
use installplan::disk::Disk;
use installplan::{
    AdvancedChoices, Availability, Counter, DataChoice, EspChoice, Machine, NoResize, Planner,
    Protection, ResizeBackend, Settings, apply,
};
use rb_block::Table;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

struct Half;

impl ResizeBackend for Half {
    fn shrink_floor(&self, d: &Disk, p: &installplan::Part) -> Option<u64> {
        Some(p.sectors() * u64::from(d.sector_size) / 2)
    }
}

const KINDS: [K; 8] = [
    K::EspWindows,
    K::EspLinux,
    K::Msr,
    K::Ntfs,
    K::Recovery,
    K::Ext4,
    K::Btrfs,
    K::Swap,
];

fn random_disk(r: &mut Rng) -> Disk {
    let total = 40_000 + r.below(30_000);
    let mut items = Vec::new();
    let mut left = total - 200;
    for i in 0..r.below(8) {
        let kind = KINDS[r.below(8) as usize];
        let size = (8 + r.below(9000)) / 8 * 8;
        if size + 64 > left {
            break;
        }
        let used = if r.below(4) == 0 {
            None
        } else {
            Some(size * 512 * r.below(80) / 100)
        };
        items.push(Item::P("part", kind, size, used, 0x50 + i as u8));
        left -= size;
        if r.below(3) == 0 {
            let gap = r.below(4000) / 8 * 8;
            if gap + 64 < left {
                items.push(Item::Gap(gap));
                left -= gap;
            }
        }
    }
    disk("d0", "Random disk", total, 64, &items)
}

#[test]
fn random_layouts_always_give_sound_plans() {
    let seed = std::env::var("RANDOM_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5eed_1a57_0001_u64);
    println!("RANDOM_SEED={seed}");
    let mut r = Rng(seed | 1);
    let s = common::layouts::small_settings();
    let (mut made, mut applied) = (0, 0);
    for round in 0..60 {
        let d = random_disk(&mut r);
        let guids: Vec<_> = d
            .partitions()
            .iter()
            .filter(|_| r.below(3) == 0)
            .map(|p| p.guid)
            .collect();
        let prot = Protection::new(&guids).expect("few");
        let m = Machine {
            disks: vec![d.clone()],
        };
        let backend: &dyn ResizeBackend = if r.below(2) == 0 { &Half } else { &NoResize };
        let planner = Planner::new(&m, &s, &prot, backend);
        let mut plans = Vec::new();
        for offer in planner.offers() {
            let slider_max = offer.slider.as_ref().map(|x| x.max_rb_bytes);
            for want in [
                None,
                slider_max,
                offer.slider.as_ref().map(|x| x.min_rb_bytes),
            ] {
                let result = planner.plan(&offer, want, &mut Counter::default());
                match (&offer.availability, result) {
                    (Availability::Ready, Ok(plan)) => plans.push(plan),
                    (Availability::Ready, Err(e)) => {
                        panic!("round {round}: a ready offer failed: {e}")
                    }
                    (_, Ok(_)) => panic!("round {round}: an offer that is not ready planned"),
                    (_, Err(_)) => {}
                }
            }
        }
        let parts = d.partitions().to_vec();
        if !parts.is_empty() {
            for _ in 0..6 {
                let erase: Vec<_> = parts
                    .iter()
                    .filter(|_| r.below(3) == 0)
                    .map(|p| p.guid)
                    .collect();
                let pick =
                    |r: &mut Rng| guid_of(parts[r.below(parts.len() as u64) as usize].guid[0]);
                let esp = if r.below(3) == 0 {
                    EspChoice::Reuse(pick(&mut r))
                } else {
                    EspChoice::New
                };
                let data = if r.below(4) == 0 {
                    DataChoice::Reuse(pick(&mut r))
                } else {
                    DataChoice::New {
                        bytes: None,
                        at: None,
                    }
                };
                let choices = AdvancedChoices { erase, esp, data };
                if let Ok(plan) = planner.advanced("d0", &choices, &mut Counter::default()) {
                    plans.push(plan);
                }
            }
        }
        let base = image(&d);
        for plan in plans {
            made += 1;
            assert_sound(&d, &plan, &prot, &s);
            let mut img = base.clone();
            let before = base.bytes();
            if apply(&mut img, &plan, &prot).is_err() {
                assert_eq!(
                    img.bytes(),
                    before,
                    "round {round}: a failed apply wrote something"
                );
                continue;
            }
            applied += 1;
            let table = Table::read(&mut img).expect("valid table after apply");
            let changed: Vec<_> = plan.changed().iter().map(|c| (c.first, c.last)).collect();
            for p in d.partitions() {
                if prot.is_protected(p) || !changed.contains(&(p.first, p.last)) {
                    let (a, b) = (p.first as usize * 512, (p.last as usize + 1) * 512);
                    assert_eq!(
                        &img.bytes()[a..b],
                        &before[a..b],
                        "round {round}: {} changed",
                        p.name
                    );
                    assert!(
                        table
                            .partitions
                            .iter()
                            .any(|t| t.guid == p.guid && t.first == p.first && t.last == p.last)
                    );
                }
            }
        }
    }
    println!("{made} plans made, {applied} applied");
    assert!(made > 100 && applied > 50, "{made} {applied}");
    let _ = Settings::default();
}
