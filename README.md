# Slipway

Slipway puts Rusty Bucket AI OS on a USB stick from Windows. It downloads the newest stable release, checks its
signatures against the pinned release key, writes the stick and reads it back.

Downloads: <https://software.rustybucket.ai/slipway/latest/slipway-latest-windows-x64.exe>

## Build

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release -p rb-stickwriter-win --target x86_64-pc-windows-gnu   # needs x86_64-w64-mingw32-gcc as the linker
```

The program is `target/x86_64-pc-windows-gnu/release/slipway.exe`.

This repository is exported from the Rusty Bucket source; changes land there first. License: MPL-2.0. The bundled
Space Grotesk font is under the SIL Open Font License (see `assets/fonts/space-grotesk/`).
