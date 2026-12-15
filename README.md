<div align="center">
  <img width="120" src="assets/icon.png" alt="Nexa logo">
  <h1>Nexa</h1>
  <p>A Windows desktop library for organizing images and videos.</p>
  <p>
    <a href="https://github.com/Envo1d/nexa/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Envo1d/nexa?color=blueviolet"></a>
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4">
    <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-green"></a>
    <img alt="Built with Rust and GPUI" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange">
  </p>
</div>

Nexa brings your media library, incoming files and metadata into one workspace. It is a native **Rust** application built with **GPUI**, stores library records in SQLite and supports optional synchronization of filenames and folders with saved metadata.

Version 3 replaces the earlier 2.x implementation and keeps its settings, catalog and media folders. The previous sources remain available in the Git history; the original application is at **[Envo1d/media-viewer](https://github.com/Envo1d/media-viewer)**.

## Features

- **Library browsing:** grid and list layouts, favorites, multi-selection, file details, date sorting and natural filename sorting.
- **Metadata search:** suggestions for copyrights, artists, characters and tags, with semicolon-separated search terms.
- **Metadata editing:** copyrights, an artist, copyright-qualified characters, tags and video titles for individual files or selections, plus reusable presets.
- **Tags workspace:** browse and rename dictionaries and delete entries with confirmation.
- **Stage inbox:** scan an incoming folder and distribute files to Library through a metadata wizard.
- **Optional disk synchronization:** reconcile filenames and directory structure with metadata, with recovery and retry.
- **Viewer:** images (including GIF and animated WebP) and native video playback.
- **Optional FFmpeg decoding:** Nexa can use FFmpeg for H.264 and HEVC video. It is not bundled: the app offers once, on first start, to download an LGPL shared FFmpeg build (it can also be installed later in Settings > Data > Video), or it uses a compatible FFmpeg 9.1 shared build already on `PATH`. FFmpeg is a separate project licensed under the LGPL (<https://ffmpeg.org/legal.html>). Without it the video engine falls back to the platform decoders.
- **Duplicates and library health:** content duplicate search and catalog health checks.
- **Native file actions:** open, reveal in Explorer, copy paths, recycle and share.
- **Backups:** restorable catalog backups and readable metadata exports.
- **Desktop updates:** signed update feeds verified against SHA-256 package hashes, installed by an independent update window.
- **Single instance and window persistence:** a second launch activates the running window; size and position are remembered.

## Installation

Download `Nexa-win-x64-Setup.exe` from **[GitHub Releases](https://github.com/Envo1d/nexa/releases/latest)** and run it. Setup installs for the current Windows user using Velopack. Installed 2.x versions update in place and keep their data.

## Getting Started

1. Open Nexa and go to **Settings**.
2. Choose your **Library** folder and, optionally, a **Stage** folder for incoming media.
3. In **Indexing**, scan Library and Stage. Enable scanning on startup if desired.
4. Browse, search metadata, mark favorites and edit file metadata.
5. Use Stage's distribution wizard to add incoming files to Library.
6. Enable **Sync with disk** if Nexa should organize physical filenames and folders.

## Development

Windows development requires Rust stable with the MSVC toolchain (Microsoft C++ Build Tools) and **NASM** on `PATH` for the native AV1 decoder. The video engine's optional FFmpeg decoder additionally needs **LLVM** (libclang; set `LIBCLANG_PATH` to its `bin` folder if the build cannot find it) and FFmpeg's headers: run `scripts/setup-ffmpeg-dev.ps1` once, it downloads the pinned ones to `target/build-tools/ffmpeg-dev`, which `.cargo/config.toml` passes to the build. FFmpeg itself is not shipped: Nexa offers to download it on first start.

```powershell
git clone https://github.com/Envo1d/nexa.git
cd nexa
cargo run --locked -- --dev
```

The repository root is a virtual Cargo workspace: the application (`crates/nexa`), its libraries and the update-feed signer live in `crates/`.

Launch modes:

- `--dev` (default for debug builds): isolated `dev` settings, logs, cache and catalog under the NexaNew folders.
- `--demo`: a session-only demo library with bundled previews; nothing is read from or written to application storage.
- `--production` (default for release builds): the real NexaNew settings and catalog.
- `--preview <files...>`: open up to 64 local media files in the viewer.

The catalog database is created and migrated at startup from `crates/nexa-catalog/migrations/`, with SQLx-compatible history.

### Validation

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked -- --test-threads=1
node --test scripts/github-release.test.mjs scripts/verify-update-signature.test.mjs
```

### Windows Installer Builds

```powershell
./scripts/build-windows.ps1
```

Installer builds require .NET 8, NASM and the updater signing key matching `updater.pub`. The script builds the release executable, downloads a pinned, checksum-verified Velopack CLI into `target/`, packages `Nexa-win-x64-Setup.exe` and signs the update feed with the bundled `nexa-sign` tool. It reads the key from `%LOCALAPPDATA%\NexaNew\signing\updater.key`, `-SigningKeyPath`, or `NEXA_SIGNING_PRIVATE_KEY` / `NEXA_SIGNING_PRIVATE_KEY_PATH` (password: `NEXA_SIGNING_PRIVATE_KEY_PASSWORD`). Artifacts are written to `target/release/bundle/velopack/<version>/`.

`cargo run --locked -p nexa-sign -- generate` creates a new key pair in `%LOCALAPPDATA%\NexaNew\signing\` (`--output-dir` overrides it): `updater.key`, `updater.pub` and a random password in `updater.password.txt`. It never overwrites existing files. Back up the key and password, copy the new `updater.pub` over the repository file and update the CI secrets. Copies installed with the previous public key reject feeds signed with the new key and must be reinstalled manually.

### Releases

The `[workspace.package]` version in the root `Cargo.toml` is the release version. Pushing to `main` runs the Windows release workflow when that version is higher than the latest stable release: it runs the tests, builds, signs and publishes a **pre-release** that installed copies do not receive. Publish a stable release (delivered to every installation) with a manual run using `channel: stable`, or by marking a verified pre-release as the latest release on GitHub. CI requires the `NEXA_SIGNING_PRIVATE_KEY` repository secret and its optional `NEXA_SIGNING_PRIVATE_KEY_PASSWORD`.

## Feedback

Report bugs and request features through **[GitHub Issues](https://github.com/Envo1d/nexa/issues)**. Include the application version and steps to reproduce the issue.

## License

Nexa is distributed under the **[MIT License](LICENSE)**. Copyright (c) 2026 Envo1d. Third-party notices: [NOTICE](NOTICE).
