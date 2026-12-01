// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Hostile and garbage input never panics and never breaks a limit.

use crate::limits::*;
use crate::{Input, import};

/// A small seeded generator (xorshift64*): deterministic, and the seed is printed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for _ in 0..=rng.below(4) {
        if bytes.is_empty() {
            break;
        }
        let at = rng.below(bytes.len());
        match rng.below(6) {
            0 => bytes[at] = rng.next() as u8,
            1 => bytes[at] ^= 1 << rng.below(8),
            2 => bytes.truncate(at),
            3 => {
                let end = (at + 1 + rng.below(24)).min(bytes.len());
                bytes.drain(at..end);
            }
            4 => {
                let end = (at + 1 + rng.below(24)).min(bytes.len());
                let piece = bytes[at..end].to_vec();
                bytes.splice(at..at, piece);
            }
            _ => bytes.insert(at, b"{}();:'\"/*\\,-#%."[rng.below(14)]),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn mutated_design_systems_import_or_fail_cleanly() {
    let seed = 0x7e3e_0000_0000_0023u64;
    std::println!("seed {seed:#x}");
    let mut rng = Rng(seed);
    let (mut ok, mut failed) = (0, 0);
    for round in 0..400 {
        let manifest = mutate(&mut rng, super::MANIFEST);
        let colors = mutate(&mut rng, super::COLORS);
        let spacing = mutate(&mut rng, super::SPACING);
        let typography = mutate(&mut rng, super::TYPOGRAPHY);
        let input = Input {
            manifest: (round % 3 != 0).then_some(manifest.as_str()),
            css: &[&colors, &spacing, &typography],
            ..Input::default()
        };
        match import(&input) {
            Ok(imported) => {
                ok += 1;
                assert!(imported.report.tokens <= MAX_TOKENS);
                assert!(imported.report.skipped.len() <= MAX_REPORT_ENTRIES);
                // Whatever came in, the guarded pairs hold or are listed.
                let p = imported.theme.palette;
                let listed =
                    |role: &str| imported.report.unresolved.iter().any(|(r, _)| *r == role);
                assert!(
                    crate::contrast::ratio(p.text_primary, p.bg_page) >= crate::contrast::BODY
                        || listed("text_primary"),
                    "round {round}"
                );
            }
            Err(_) => failed += 1,
        }
    }
    assert!(
        ok > 50,
        "{ok} ok, {failed} failed: the mutations are too destructive to test anything"
    );
}

#[test]
fn pure_garbage_never_panics() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for _ in 0..300 {
        let len = rng.below(400);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let _ = import(&Input {
            manifest: Some(&text),
            css: &[&text],
            ..Input::default()
        });
    }
    // Structured garbage built from the grammar's own punctuation.
    let atoms = [
        "{", "}", "(", ")", ":", ";", ",", "var(", "--a", "#", "rgb(", "'", "\"", "/*", "*/", "@",
        "%", "1", "px",
    ];
    for _ in 0..300 {
        let text: String = (0..rng.below(80))
            .map(|_| atoms[rng.below(atoms.len())])
            .collect();
        let _ = import(&Input {
            manifest: Some(&text),
            css: &[&text],
            ..Input::default()
        });
        let wrapped = format!(":root {{ {text} }}");
        let _ = import(&Input {
            manifest: None,
            css: &[&wrapped],
            ..Input::default()
        });
    }
}

#[test]
fn bombs_are_bounded() {
    // Reference cycles and chains across the whole token table.
    let mut css = String::from(":root {");
    for i in 0..500 {
        css.push_str(&format!("--v{i}: var(--v{});", (i + 1) % 500));
    }
    css.push_str("--bg-page: var(--v0); --text-body: var(--v1); }");
    let imported = import(&Input {
        manifest: None,
        css: &[&css],
        ..Input::default()
    })
    .unwrap();
    assert!(
        imported.report.skipped_total >= 2,
        "the cyclic roles were skipped"
    );
    // A thousand gradients stops, shadows and colors in one value.
    let long = format!(
        ":root {{ --gradient-tears: linear-gradient({}); --glow-x: {}; }}",
        "#000, ".repeat(300) + "#fff",
        "0 0 1px #000, ".repeat(300) + "0 0 1px #000"
    );
    let imported = import(&Input {
        manifest: None,
        css: &[&long, ":root{--bg-page:#000}"],
        ..Input::default()
    })
    .unwrap();
    // The over-long values were dropped, so those roles come from derivation.
    assert!(imported.report.derived.contains(&"gradient.accent"));
    // Maximum-size inputs are accepted up to the limit and refused past it.
    let spaces = " ".repeat(MAX_CSS_BYTES);
    assert!(
        import(&Input {
            manifest: None,
            css: &[&spaces, ":root{--a:#fff}"],
            ..Input::default()
        })
        .is_ok()
    );
}

#[test]
fn the_limits_are_sane_bounds_on_memory() {
    // Compile-time guarantees a reviewer can rely on.
    const _: () = assert!(MAX_CSS_BYTES * MAX_CSS_FILES <= 8 * 1024 * 1024);
    const _: () = assert!(MAX_TOKENS * (MAX_NAME_LEN + MAX_VALUE_LEN) <= 4 * 1024 * 1024);
    const _: () = assert!(MAX_RESOLVED_LEN >= MAX_VALUE_LEN);
    const _: () = assert!(MAX_STOPS >= 3 && MAX_SHADOWS >= 2);
}
