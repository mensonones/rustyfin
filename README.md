<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.png">
  <img src="docs/assets/logo.png" alt="Rustyfin" width="240">
</picture>

### Ultralight media server in Rust, compatible with the Jellyfin apps

[![Tests](https://github.com/mensonones/rustyfin/actions/workflows/rust-tests.yml/badge.svg)](https://github.com/mensonones/rustyfin/actions/workflows/rust-tests.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.94+](https://img.shields.io/badge/rust-1.94%2B-orange.svg)](https://www.rust-lang.org/)
[![Version](https://img.shields.io/github/v/tag/mensonones/rustyfin?label=version&color=success)](CHANGELOG.md)

**English** · [Português](README.pt-BR.md)

[Quick start](#quick-start) ·
[Why use it](#why-use-it) ·
[Features](#features) ·
[Compatibility](#compatibility) ·
[Documentation](#documentation) ·
[Contributing](#contributing)

</div>

---

**Rustyfin** is a media server for your local network. It speaks the Jellyfin API, so the apps you already use
(**Moonfin**, **Swiftfin**, **Findroid**) work unchanged. In exchange, it is a single Rust binary with SQLite that starts
in seconds and uses **a few dozen megabytes of memory**.

| | Rustyfin | Jellyfin 12.4 |
|---|---|---|
| Idle memory (library indexed) | 11 MiB (9 MiB with 1 CPU) | 391 MiB (374 MiB) |
| Docker image | 791 MB | 2.49 GB |
| Startup until the API answers | 0.6 s | 6.0 s |
| Warm restart | 0.8 s | 2.6 s |
| 1st scan of 30 GB | 3.0 s | 57.7 s |
| API, 1 connection (p50) | 1.4 to 2.1 ms | 12 to 32 ms |
| Direct Play, 1 stream | 182 MB/s | 78 MB/s |
| Transcoding, 1 session | 14.0× real time | 12.2× |
| Scan of 1,000 files in one folder | 15 s | 413 s |

> Measured on November 17 and 18, 2026 (Rustyfin v0.17.5, 4 CPUs, same library, no online metadata). In a container with
> **1 CPU and 512 MB** Rustyfin also wins at everything that was measured. Only transcoding with 4 simultaneous sessions
> is a tie. Numbers, methodology, caveats and the fixes made because of the test are in
> [docs/en/performance.md](docs/en/performance.md).

## Why use it

- **Truly lightweight.** About 10 MB of memory at idle and under a second to start. Runs unnoticed on a mini PC, a NAS
  or next to other services.
- **Your usual apps.** Moonfin, Swiftfin and Findroid connect as they would to Jellyfin. Nothing to install on the
  phone or TV.
- **Three-command install**, with Docker, `ffmpeg` and Intel GPU drivers already in the image. No database to set up,
  no plugin to install.
- **Intel and AMD GPUs without headaches.** A script turns on Quick Sync or VAAPI; if the GPU fails, the server falls
  back to the CPU on its own.
- **Features Jellyfin does not have:** [subtitle adjustment](docs/en/playback.md#fixing-an-srt-track) in the panel, and
  favorites and "watched" that [follow the file](docs/en/architecture.md#what-happens-to-history-when-a-file-changes)
  when it is moved or replaced.
- **Your files stay untouched.** Mount the folders read-only and the server only reads.

Want to know what changes and what is missing? Read [Migrating from Jellyfin](docs/en/migrating-from-jellyfin.md): it
tells you when switching is **not** worth it.

## Features

**Library**
- Automatic, parallel scanning, plus real-time folder watching (new files show up in seconds).
- Movies and shows (Show → Season → Episode), with "Continue watching", "Next up" and unwatched counts.
- **TMDB** metadata (optional): overview, rating, genres, cast with pictures, studios, content rating, trailers and art.
  Movies from the same collection (The Hunger Games, Harry Potter...) show up together in the **Collections** folder.
  Local images (`poster.jpg`, `fanart.jpg`, `folder.jpg`) take priority.
- Understands common file names: `Movie (2020).mkv`, `Show S01E02.mkv`, `Show/Season 1/...`.

**Playback**
- **Direct Play** with `Range` (instant seeking), on-demand **Remux** and **Transcode**, chosen from the `DeviceProfile`
  the app sends.
- **HLS** (MPEG-TS and fMP4) with free seeking, two qualities (ABR) and HDR to SDR conversion.
- [Hardware acceleration](docs/en/playback.md#hardware-acceleration) with Intel or AMD GPUs (VAAPI on Linux, Quick Sync
  on Windows), decoding and encoding on the GPU: detected automatically, with automatic fallback to the CPU. Measured on
  an Intel UHD: ~11× real time using ~21% of the CPU, vs ~7× and ~85% with `libx264`.
- SRT/ASS/VTT subtitles, external or embedded; image subtitles (PGS/DVD) are burned into the video.
- [SRT subtitle adjustment](docs/en/playback.md#fixing-an-srt-track) in the panel, with a fixed delay and a progressive
  drift fixed from two points.
- [pt-BR subtitles from OpenSubtitles](docs/en/playback.md#pt-br-subtitles-from-opensubtitles) (optional): downloaded
  automatically for titles without subtitles and saved as `Movie.pt-BR.srt`.
- [Manual subtitle search](docs/en/playback.md#manual-search-from-the-apps) from the app itself (such as Moonfin), in any
  language, with the same OpenSubtitles key.

**Administration**
- Web panel at `/admin`, in **English and Portuguese**, with light/dark theme, a command palette (Ctrl K) and warnings
  about what needs attention: libraries, users and permissions, connected devices and settings, without restarting.
- [History when a file is moved or replaced](docs/en/architecture.md#what-happens-to-history-when-a-file-changes):
  favorites and "watched" follow the title.
- Multiple users, each with their own progress and favorites, per-library access and a profile picture.
- Automatic network discovery (UDP 7359): the app finds the server on its own.
- Server messages (logs, API errors, the Windows tray) in English, or in Portuguese with `RUSTYFIN_LANG=pt-BR`.

## Compatibility

| Client | Status |
|---|---|
| **Moonfin** for Android | Tested: sign-in, libraries, Direct Play, HLS, subtitles and automatic discovery |
| **Moonfin** for Samsung (Tizen) | Tested: Direct Play and seeking |
| **Jellyfin for Roku** | Compatibility fixes; playback reported by Ben Manwaring on a Roku TV (not independently validated) |
| **Swiftfin**, **Findroid** | Expected to work, not validated on a device yet |
| Simulator (`tools/client_probe.py`) | 63 routes of a Jellyfin app's flow answer correctly |

See [docs/en/clients.md](docs/en/clients.md) for step-by-step instructions for each app and their quirks.

## Quick start

You need **Docker** and a folder with videos. The image already includes `ffmpeg`.

```bash
git clone https://github.com/mensonones/rustyfin.git
cd rustyfin
cp .env.example .env       # replace the IP with your PC's in RUSTYFIN_PUBLIC_URL
docker compose up -d --build
```

Then:

1. **Show your videos to the container.** It only sees folders mounted as volumes. Create a
   `docker-compose.override.yml` with `- "D:/Videos:/mnt/videos:ro"` under `volumes` (or put the files in `./media`).
2. Set `RUSTYFIN_ADMIN_PASSWORD` in a `.env` file and run `docker compose up -d`. Open **http://localhost:8096/admin**
   (any user name, that password), create the libraries and point them at `/mnt/videos`.
3. In the app, add `http://<pc-ip>:8096` (or use automatic discovery) and sign in as **`Admin`**, with the password you
   set for it in `/admin` → **Users**.

The full walkthrough, with Windows, firewall, password, TMDB, GPU, updates and backup, is in
**[Getting started](docs/en/getting-started.md)**.

**Which profile is best on your machine?** `python tools/perfil/escolher_perfil.py` measures Docker and native, with and
without GPU, and recommends one ([how to read it](docs/en/choosing-a-profile.md)). On Windows with an Intel GPU, running
natively (without Docker) with Quick Sync was 1.6× faster and used about 20× less CPU.

**Intel or AMD GPU on Linux:** run `sh tools/gpu-setup.sh` before `docker compose up -d`
([details](docs/en/playback.md#hardware-acceleration)). Docker Desktop on Windows does not pass the Intel GPU through;
running Rustyfin natively on Windows, Quick Sync works ([how](docs/en/playback.md#windows)).

### Without Docker (Windows, Linux, macOS)

Rustyfin is a single binary: you can run it directly on the system and install it as a service, with installers for
Windows (scheduled task), Linux (systemd) and macOS (launchd). On Windows, the Rustyfin icon sits in the system tray
(open the panel, view the log, restart and exit) and, with an Intel GPU, it is the fastest path (Quick Sync).
See **[Native install](docs/en/native-install.md)**.

### Building

Requires Rust 1.94 or newer and, to transcode and read codecs, `ffmpeg`/`ffprobe` on the `PATH`.

```bash
cargo run --release
```

## Admin panel

![Libraries tab, with the collection scan on the side](docs/assets/en-libraries.jpg)

Libraries, collection, users, sessions, settings and diagnostics, with light and dark theme and a command palette
(`Ctrl K`). The panel is in English, with a switch to Portuguese in the top bar.
It is only reachable from the local network and can require a password. Details in
[docs/en/users-and-security.md](docs/en/users-and-security.md).

### Collection

![Collection tab, with status filters, search and the list of titles](docs/assets/en-collection.png)

The **Collection** tab lists every movie and episode the scan found, with each one's cover, and shows what is missing:
metadata, cover, subtitle and fingerprint. Filter by problem, search by title or path and run the subtitle adjustment
straight from the row. It is the way to find a misread name or a missing cover without opening the app.

## Documentation

| Document | Content |
|---|---|
| [Getting started](docs/en/getting-started.md) | From zero to the first movie: Docker, folders, panel, app, updates and backup |
| [Migrating from Jellyfin](docs/en/migrating-from-jellyfin.md) | What you gain, what you lose and how to test side by side |
| [Configuration](docs/en/configuration.md) | Environment variables, panel settings, folders, TMDB and file names |
| [Reverse proxy](docs/en/reverse-proxy.md) | Access from outside your home with nginx, Caddy or Traefik, HTTPS and what stays local-only |
| [Anime](docs/en/anime.md) | Anime library type: how to organize folders, AniList and Japanese audio |
| [Users and security](docs/en/users-and-security.md) | Accounts, passwords, tokens, sessions, per-library access and what is public |
| [Code signing and antivirus](docs/en/code-signing.md) | Why Windows may block the `.exe`, how to check the file and the signing plan |
| [Native install](docs/en/native-install.md) | Windows, Linux and macOS without Docker: binary, ffmpeg, service, GPU and ports |
| [OpenWrt / embedded Linux](docs/en/openwrt.md) | Experimental service, static ARM package and low-resource Direct Play profile |
| [Server on Android](docs/en/android.md) | APK (arm64, 16 KB), native administration, catalog browsing and artwork viewer, background power profiles and watchdog recovery |
| [Choosing a profile](docs/en/choosing-a-profile.md) | Docker or native, with or without GPU: what to measure, what to choose and the script that decides |
| [LLM guide](docs/en/llm-guide.md) | Procedure for an AI assistant to measure the machine and recommend the profile |
| [Playback](docs/en/playback.md) | Direct Play, remux, transcode, HLS, subtitles and HDR |
| [Clients](docs/en/clients.md) | How to connect each app and what was tested |
| [Architecture](docs/en/architecture.md) | Modules, the flow of a request, database and caches |
| [API](docs/en/api.md) | Supported Jellyfin routes and the panel API |
| [Troubleshooting](docs/en/troubleshooting.md) | Discovery in Docker, TV, permissions, performance |
| [Performance](docs/en/performance.md) | Comparison with Jellyfin and methodology |
| [Development](docs/en/development.md) | Build, tests, code structure and versions |
| [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) | What exists, what is missing and the version history (in Portuguese) |

## Contributing

Contributions are welcome, in English or Portuguese. Read the [contribution guide](CONTRIBUTING.md) (commit and version
conventions) and the [development guide](docs/en/development.md). AI agents follow [`AGENTS.md`](AGENTS.md).

```bash
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

## License and credits

Distributed under the [MIT](LICENSE) license.

Rustyfin is an independent project and is **not affiliated with or endorsed by** the Jellyfin project. It implements a
compatible subset of the public API to work with the ecosystem's apps.
Metadata comes from TMDB: *this product uses the TMDB API but is not endorsed or certified by TMDB*.

<div align="center">

<sub>Made with 🦀 Rust, Axum, Tokio and SQLite</sub>

</div>
