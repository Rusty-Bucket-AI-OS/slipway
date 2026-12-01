// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Embeds `app.manifest` (administrator rights, Windows 10 and 11, per-monitor DPI) in the Windows program, and does
//! nothing for any other target. For `-gnu`, `app.rc` is compiled with windres (`$WINDRES`, else
//! `x86_64-w64-mingw32-windres`) to a COFF object linked into the binary; for `-msvc`, the linker embeds the manifest
//! itself.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    match env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            let manifest = dir.join("app.manifest");
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
                manifest.display()
            );
            println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
        }
        _ => gnu(&dir),
    }
}

/// Compiles `app.rc` to a COFF object and links it into the binary.
fn gnu(dir: &std::path::Path) {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap_or_default()).join("app-manifest.o");
    let windres = env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".to_string());
    let status = Command::new(&windres)
        .current_dir(dir)
        .args(["--input", "app.rc", "--output-format=coff", "--output"])
        .arg(&out)
        .status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", out.display()),
        Ok(s) => {
            panic!("{windres} failed ({s}): the manifest (administrator rights) can't be embedded")
        }
        Err(e) => {
            panic!("{windres} could not run ({e}): install mingw-w64's binutils or set WINDRES")
        }
    }
}
