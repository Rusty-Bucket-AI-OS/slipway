// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Block deltas: building them, applying them as they stream in, and refusing every damaged one.

mod common;

use common::{BLOCK, delta_for, sha, version};
use rb_update::delta::{self, HEADER_LEN};
use rb_update::error::UpdateError;
use rb_update::manifest::Manifest;
use rb_update::patch::{BaseRead, PatchError, PatchOut, PatchParams, Patcher};

/// `len` bytes that do not repeat, so every block differs from every other.
fn body(tag: u8, len: usize) -> Vec<u8> {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15 ^ u64::from(tag));
    (0..len).map(|_| r.below(256) as u8).collect()
}

/// A small, seeded generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % limit.max(1) as u64) as usize
    }
}

struct Base(Vec<u8>);

impl BaseRead for Base {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), PatchError> {
        let o = offset as usize;
        buf.copy_from_slice(self.0.get(o..o + buf.len()).ok_or(PatchError::Base)?);
        Ok(())
    }
}

#[derive(Default)]
struct Out(Vec<(u64, Vec<u8>)>);

impl PatchOut for Out {
    fn write(&mut self, offset: u64, data: &[u8]) -> Result<(), PatchError> {
        self.0.push((offset, data.to_vec()));
        Ok(())
    }
}

impl Out {
    fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::new();
        for (o, d) in &self.0 {
            assert_eq!(*o as usize, v.len(), "blocks are written in order, once");
            v.extend_from_slice(d);
        }
        v
    }
}

fn params<'a>(base: &[u8], new: &[u8], blocks: &'a [u8]) -> PatchParams<'a> {
    PatchParams {
        block_size: BLOCK as u32,
        new_len: new.len() as u64,
        base_len: base.len() as u64,
        blocks,
        expected: sha(new),
    }
}

fn apply(
    base: &[u8],
    new: &[u8],
    delta: &[u8],
    blocks: &[u8],
    chunk: usize,
) -> Result<Vec<u8>, PatchError> {
    let mut p = Patcher::new(
        params(base, new, blocks),
        Base(base.to_vec()),
        Out::default(),
    );
    for piece in delta.chunks(chunk.max(1)) {
        p.feed(piece)?;
    }
    let (_, out) = p.finish()?;
    Ok(out.bytes())
}

/// A new image that shares most blocks with `base`: some changed, some moved, a different length.
fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut new = base.to_vec();
    for _ in 0..rng.below(4) {
        let b = rng.below(new.len() / BLOCK + 1) * BLOCK;
        for i in b..(b + BLOCK).min(new.len()) {
            new[i] ^= 0xa5;
        }
    }
    if rng.below(3) == 0 && new.len() > 3 * BLOCK {
        let moved: Vec<u8> = new.drain(..BLOCK).collect();
        new.extend_from_slice(&moved);
    }
    match rng.below(3) {
        0 => new.truncate(new.len().saturating_sub(rng.below(700))),
        1 => new.extend((0..rng.below(1300)).map(|i| i as u8)),
        _ => {}
    }
    if new.is_empty() { vec![1] } else { new }
}

#[test]
fn a_delta_rebuilds_the_new_image_in_any_chunking() {
    let mut rng = Rng(0x5eed_de17a);
    println!("seed {:#x}", rng.0);
    for round in 0..120 {
        let base = body((round % 7) as u8, 200 + rng.below(9000));
        let new = mutate(&mut rng, &base);
        let built = delta::diff(&base, &new, BLOCK);
        for chunk in [1, 5, 31, 512, 100_000] {
            assert_eq!(
                apply(&base, &new, &built.delta, &built.blocks, chunk),
                Ok(new.clone()),
                "round {round} chunk {chunk}"
            );
        }
    }
}

#[test]
fn a_small_change_makes_a_small_delta() {
    let base = body(3, 64 * BLOCK);
    let mut new = base.clone();
    new[10 * BLOCK + 5] ^= 1;
    new[40 * BLOCK] ^= 1;
    let built = delta::diff(&base, &new, BLOCK);
    // Two data blocks, three copy runs, a header.
    assert!(
        built.delta.len() < 2 * BLOCK + 80,
        "{} bytes",
        built.delta.len()
    );
    assert_eq!(built.blocks.len(), 64 * 32);
    assert_eq!(
        apply(&base, &new, &built.delta, &built.blocks, 4096),
        Ok(new.clone())
    );
    // Identical images: one copy.
    let same = delta::diff(&base, &base, BLOCK);
    assert_eq!(same.delta.len(), HEADER_LEN + 9);
    // Nothing in common: the delta is the image plus a little.
    let other = body(99, 8 * BLOCK);
    assert!(delta::diff(&base, &other, BLOCK).delta.len() <= other.len() + HEADER_LEN + 9);
}

/// AUD-2026-11-14-45: a delta reads the old image and writes the new one in 64 KiB pieces, not one block per request.
#[test]
fn a_delta_reads_and_writes_in_big_pieces_not_block_by_block() {
    struct Counted(Base, usize);
    impl BaseRead for Counted {
        fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), PatchError> {
            self.1 += 1;
            self.0.read(offset, buf)
        }
    }
    let base = body(4, 512 * BLOCK);
    let mut new = base.clone();
    new[100 * BLOCK + 3] ^= 1;
    let built = delta::diff(&base, &new, BLOCK);
    let mut p = Patcher::new(
        params(&base, &new, &built.blocks),
        Counted(Base(base.clone()), 0),
        Out::default(),
    );
    p.feed(&built.delta).expect("the delta applies");
    let (read, out) = p.finish().expect("it finishes");
    let pieces = new.len().div_ceil(rb_update::install::CHUNK);
    assert_eq!(out.bytes(), new);
    assert!(
        out.0.len() <= pieces + 1,
        "{} writes for {pieces} pieces",
        out.0.len()
    );
    assert!(read.1 <= pieces + 2, "{} reads for {pieces} pieces", read.1);
}

fn good() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let base = body(1, 10 * BLOCK + 100);
    let mut new = base.clone();
    new[2 * BLOCK] ^= 1;
    new.extend_from_slice(&[7; 300]);
    let built = delta::diff(&base, &new, BLOCK);
    (base, new, built.delta, built.blocks)
}

#[test]
fn damage_to_the_delta_is_caught_and_nothing_unverified_is_written() {
    let (base, new, delta, blocks) = good();
    assert_eq!(apply(&base, &new, &delta, &blocks, 64), Ok(new.clone()));
    // Every single byte of the delta changed in turn: refused, or (if the change cannot matter) the
    // output is still exactly the new image. Never a different image.
    for at in 0..delta.len() {
        let mut bad = delta.clone();
        bad[at] ^= 0x01;
        if let Ok(out) = apply(&base, &new, &bad, &blocks, 4096) {
            assert_eq!(out, new, "byte {at}");
        }
        let mut p = Patcher::new(
            params(&base, &new, &blocks),
            Base(base.clone()),
            Out::default(),
        );
        let _ = bad.chunks(4096).try_for_each(|c| p.feed(c));
    }
    // A changed data byte is a block mismatch, and the blocks before it were fine.
    let at = delta.len() - 10;
    let mut bad = delta.clone();
    bad[at] ^= 1;
    let mut out = Out::default();
    let mut p = Patcher::new(
        params(&base, &new, &blocks),
        Base(base.clone()),
        std::mem::take(&mut out),
    );
    let r = p.feed(&bad).and_then(|()| p.finish().map(|_| ()));
    assert!(matches!(r, Err(PatchError::BlockMismatch(_))), "{r:?}");
}

#[test]
fn a_damaged_base_or_block_map_is_caught() {
    let (base, new, delta, blocks) = good();
    let mut bad_base = base.clone();
    bad_base[3 * BLOCK + 1] ^= 1;
    let mut p = Patcher::new(params(&base, &new, &blocks), Base(bad_base), Out::default());
    let r = p.feed(&delta).and_then(|()| p.finish().map(|_| ()));
    assert!(matches!(r, Err(PatchError::BlockMismatch(3))), "{r:?}");
    let mut bad_blocks = blocks.clone();
    bad_blocks[40] ^= 1;
    assert!(matches!(
        apply(&base, &new, &delta, &bad_blocks, 512),
        Err(PatchError::BlockMismatch(1))
    ));
    // The whole-output hash is the manifest's, separately from the blocks.
    let mut p = params(&base, &new, &blocks);
    p.expected = [0; 32];
    let mut patcher = Patcher::new(p, Base(base.clone()), Out::default());
    patcher.feed(&delta).expect("feed");
    assert!(matches!(patcher.finish(), Err(PatchError::WholeMismatch)));
}

#[test]
fn headers_and_operations_that_lie_are_refused() {
    let (base, new, delta, blocks) = good();
    let try_with = |edit: &dyn Fn(&mut Vec<u8>)| {
        let mut d = delta.clone();
        edit(&mut d);
        apply(&base, &new, &d, &blocks, 4096)
    };
    assert_eq!(try_with(&|d| d[0] = b'X'), Err(PatchError::BadMagic));
    assert_eq!(
        try_with(&|d| d[4] = 2),
        Err(PatchError::UnsupportedVersion(2))
    );
    assert_eq!(try_with(&|d| d[6] = 1), Err(PatchError::BadHeader));
    assert_eq!(
        try_with(&|d| d[9] = 4),
        Err(PatchError::BadHeader),
        "block size"
    );
    assert_eq!(
        try_with(&|d| d[12] ^= 1),
        Err(PatchError::BadHeader),
        "new length"
    );
    assert_eq!(
        try_with(&|d| d[20] ^= 1),
        Err(PatchError::BadHeader),
        "base length"
    );
    assert_eq!(
        try_with(&|d| d[28..32].copy_from_slice(&1000u32.to_le_bytes())),
        Err(PatchError::TooManyOps)
    );
    assert_eq!(try_with(&|d| d[HEADER_LEN] = 9), Err(PatchError::BadOp));
    assert_eq!(
        try_with(&|d| d.truncate(d.len() - 1)),
        Err(PatchError::BadLength)
    );
    assert_eq!(
        try_with(&|d| d.push(0)),
        Err(PatchError::BadLength),
        "bytes after the end"
    );
    assert_eq!(try_with(&|d| d.truncate(10)), Err(PatchError::BadLength));
    // A copy outside the old image, with no overflow however large the numbers.
    let hand = |ops: &[u8], count: u32| {
        let mut d = delta[..28].to_vec();
        d.extend_from_slice(&count.to_le_bytes());
        d.extend_from_slice(ops);
        apply(&base, &new, &d, &blocks, 1 << 20)
    };
    let copy = |first: u32, n: u32| {
        let mut v = vec![1u8];
        v.extend_from_slice(&first.to_le_bytes());
        v.extend_from_slice(&n.to_le_bytes());
        v
    };
    assert_eq!(hand(&copy(0, 0), 1), Err(PatchError::BadOp));
    assert_eq!(hand(&copy(11, 1), 1), Err(PatchError::CopyOutOfRange));
    assert_eq!(hand(&copy(0, 12), 1), Err(PatchError::CopyOutOfRange));
    assert_eq!(
        hand(&copy(u32::MAX, u32::MAX), 1),
        Err(PatchError::CopyOutOfRange)
    );
    assert_eq!(
        hand(&[2, 0, 0, 0, 0], 1),
        Err(PatchError::BadOp),
        "an empty data operation"
    );
    // More output than the new image holds.
    let mut data = vec![2u8];
    data.extend_from_slice(&6000u32.to_le_bytes());
    data.extend_from_slice(&[0; 6000]);
    assert_eq!(hand(&data, 1), Err(PatchError::TooLong));
}

#[test]
fn a_delta_is_only_a_hint_the_output_is_always_checked() {
    // A well-formed delta for a different image than the block map describes produces nothing.
    let base = body(1, 4 * BLOCK);
    let a = mutate(&mut Rng(1), &base);
    let b = mutate(&mut Rng(2), &base);
    let (da, ba) = (delta::diff(&base, &a, BLOCK), delta::diff(&base, &b, BLOCK));
    if a != b && a.len() == b.len() {
        assert!(apply(&base, &b, &da.delta, &ba.blocks, 4096).is_err());
    }
}

#[test]
fn manifest_version_3_carries_deltas_and_a_manifest_without_them_is_still_version_3() {
    const PLAIN: &[u8] = include_bytes!("golden/manifest-components.txt");
    const V2: &[u8] = include_bytes!("golden/manifest-v3.txt");
    // A manifest with no deltas is version 3 too, and is written back byte for byte.
    let m1 = Manifest::parse(PLAIN).expect("components only");
    assert!(m1.deltas.is_empty() && m1.to_bytes() == PLAIN);
    let (m, _, _) = common::update_20();
    assert_eq!(Manifest::parse(V2), Ok(m.clone()));
    assert_eq!(
        m.to_bytes(),
        V2,
        "the writer changed the manifest's bytes: bump the version and regenerate the golden files (no migrations before 1.0, ADR-0058)"
    );
    assert!(String::from_utf8_lossy(V2).starts_with("rb-update-manifest 3\n"));
    assert_eq!(m.delta_for("kernel").map(|d| d.block_size), Some(512));
    assert!(m.delta_for("nothing").is_none());
}

#[test]
fn malformed_delta_lines_are_refused() {
    let text = String::from_utf8(include_bytes!("golden/manifest-v3.txt").to_vec()).expect("text");
    let kernel_line = text
        .lines()
        .find(|l| l.starts_with("delta kernel"))
        .expect("line")
        .to_string();
    let f: Vec<&str> = kernel_line.split(' ').collect();
    let edits: Vec<(String, &str)> = vec![
        (
            text.replace("manifest 3", "manifest 1"),
            "a delta in a version 1 manifest",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace("delta kernel 512", "delta kernel 500"),
            ),
            "block size not a power of two",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace("delta kernel 512", "delta kernel 256"),
            ),
            "block size too small",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace("delta kernel 512", "delta kernel 4194304"),
            ),
            "block size too big",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace("delta kernel", "delta ghost"),
            ),
            "delta for no component",
        ),
        (
            text.replace(&kernel_line, &format!("{kernel_line}\n{kernel_line}")),
            "two deltas for a component",
        ),
        (
            text.replace(&kernel_line, &f[..8].join(" ")),
            "a missing field",
        ),
        (
            text.replace(&kernel_line, &format!("{kernel_line} extra")),
            "an extra field",
        ),
        (
            text.replace(&kernel_line, &kernel_line.replace(f[4], "0")),
            "base size zero",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace(f[3], "18446744073709551615"),
            ),
            "base range overflows",
        ),
        (
            text.replace(
                &kernel_line,
                &kernel_line.replace(f[5], &f[5].to_uppercase()),
            ),
            "upper-case hash",
        ),
        (
            text.replace(&kernel_line, &kernel_line.replace(f[6], "0")),
            "delta size zero",
        ),
        (
            format!("{text}component late 5 {}\n", "0".repeat(64)),
            "a component after the deltas",
        ),
    ];
    for (t, what) in edits {
        assert!(Manifest::parse(t.as_bytes()).is_err(), "{what}");
    }
    let _ = (UpdateError::BadHeader, version(0, 0, 0), delta_for);
}
