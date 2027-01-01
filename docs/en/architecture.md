# Architecture

> 🇧🇷 [Leia em português](../arquitetura.md)

Rustyfin is **a single binary** (`rustyfin`) on top of a library of the same name. It combines an HTTP server
(Axum/Tokio), a SQLite database in WAL mode and `ffmpeg` as an external process.

```
 Jellyfin apps ──HTTP──▶  Axum (src/api)  ──▶  SQLite (WAL)
 (Moonfin, ...)              │    │
                             │    └──────────▶  ffmpeg / ffprobe  (child processes)
 /admin panel ───────────────┘
                              ▲
   scanner + watcher ─────────┘   TMDB / AniList (HTTPS, reqwest)
```

The code (module names, comments, database tables and the panel's JSON fields) is written in Portuguese. This page gives
the English meaning next to each name.

## Code structure

| Path | Responsibility |
|---|---|
| `src/main.rs` | Startup: logs, configuration, database, background tasks and HTTP server |
| `src/lib.rs` | Declares the library's modules |
| `src/config.rs` | Environment variables |
| `src/settings.rs` | Settings editable at runtime (panel), stored in the database |
| `src/i18n.rs` | Language of server messages (English, or `pt-BR` with `RUSTYFIN_LANG`) |
| `src/db.rs` | SQLite connection, table creation and migration |
| `src/libraries.rs` | Libraries and folders; the "most specific folder" rule |
| `src/scanner.rs` | Scan, `ffprobe`, local images, show and season identity |
| `src/library.rs` | Automatic scan loop and folder watching (`notify`) |
| `src/parser.rs` | Parses file and folder names (title, year, season, episode) |
| `src/metadata.rs` | TMDB: search, cast, studios, rating, trailers, collections and images |
| `src/colecoes.rs` | TMDB movie collections (The Hunger Games...): links each movie to its collection |
| `src/users.rs` | Users, passwords (Argon2), tokens, sessions and per-library permissions |
| `src/discovery.rs` | Automatic discovery (UDP 7359) |
| `src/models.rs` | Jellyfin contract DTOs (PascalCase) |
| `src/transcode/` | Direct Play/Remux/Transcode decision, ffmpeg arguments (software, VAAPI and Quick Sync), encoder selection at startup, processes and HLS sessions |
| `src/api/` | Routes: items, shows, images, streaming, transcoding, subtitles, users, panel |
| `src/bin/rustyfin-tray.rs` | Windows tray icon: starts the server without a window, keeps it running and offers the menu (Windows only) |
| `src/shutdown.rs` | Internal graceful shutdown signal, used by the `/admin/api/desligar` ("shut down") route |
| `build.rs` | Embeds the icon (the logo) and version information in the Windows executables |
| `packaging/` | Service installers (Windows, Linux, macOS) and the `rustyfin.env` template; shipped inside each release's packages |
| `src/admin.html` | Admin panel (single page, embedded in the binary, English and Portuguese) |
| `src/assets/fontes/` | Geist and Geist Mono fonts (OFL), embedded and served at `/assets/fontes/` without authentication |
| `tests/` | Router integration tests |
| `tools/client_probe.py` | Simulates a Jellyfin app's flow against a running server |

## Flow of a request

1. The router (`api::build_router`) applies CORS, request logging and **authentication**: every route requires a token,
   except the [public ones](users-and-security.md#what-does-not-require-a-token).
2. The handler extracts the user (`CurrentUser`), checks access to the item's library and queries SQLite.
3. Media responses **do not load the file into memory**: they use `ReaderStream` with chunked reads.
4. Heavy or blocking work (folder scans, password hashing) runs in `spawn_blocking`; external processes use
   `tokio::process` with `kill_on_drop`.

## Database

SQLite with `journal_mode = WAL`, created and migrated at startup (`db::init_db`), without an external migration tool.

| Table | Content |
|---|---|
| `items` | One row per video file: path, container, duration, codecs, tracks (JSON), show identification, library, TMDB data |
| `series`, `season_art` | Show and season data and images (the `Series`/`Season` items are **virtual**, derived from the episodes) |
| `colecoes` | Name, overview and art of TMDB movie collections; each movie points to its collection in `items.colecao_id` (the `BoxSet` items are virtual) |
| `playback_state` | Progress, watched, favorite and play count, **per user and item** |
| `libraries`, `library_paths` | Libraries and their folders |
| `users`, `user_libraries`, `access_tokens` | Accounts, per-library access and one token per device |
| `people` | Picture (TMDB path) of each cast member |
| `settings` | Panel settings |

Item IDs are v5 UUIDs of the file path, so re-indexing does not change them. Show and season IDs are v5 UUIDs of the
normalized name (and year, when there is one).

## Disk cache (`RUSTYFIN_CACHE_DIR`)

| Folder | Content |
|---|---|
| `thumbs/` | Video frames used as cover and backdrop |
| `resized/` | Images resized on demand |
| `tmdb/` | Images downloaded from TMDB (including people's pictures) |
| `subs/` | Extracted subtitles |
| `transcodes/` | HLS sessions (deleted at startup and when idle) |

## Permanent user data (`RUSTYFIN_USER_DATA_DIR`)

| Folder | Content |
|---|---|
| `legendas/` | OpenSubtitles subtitles: those picked in the apps (`manuais/`) and automatic ones for read-only folders |
| `avatars/` | Users' profile pictures |

From 0.53.0, these files are copied from the old cache at startup, leaving the old copies intact. Keep both the database and user-data directory in backups.

## Scan

1. `library::spawn_autoscan` runs at every interval, at startup, on demand (`/Library/Refresh`) and when the watcher
   detects file changes.
2. `scanner::run_scan` lists the videos in each folder (in `spawn_blocking`) and processes several files in parallel
   (`ffprobe`), with a bounded number of tasks and a 60-second timeout per probe. Unchanged files (size and date) only update their name and images.
3. Before discarding missing items, the scanner tries to recognize moved files by their content. It only reconciles paths
   or removes items after a full scan, to keep the catalog if a folder becomes unavailable.
4. Then `metadata::enrich_pending` queries TMDB (in parallel batches) and missing thumbnails are generated in the
   background.

### Identity of moved files

Each video gets a SHA-256 fingerprint stored in SQLite. Reads are sequential, in blocks, and the fingerprint is computed
in the background after the first scan (see [performance](performance.md)). Later scans reuse the fingerprint as long as
the size and modification date stay the same.

After a video is moved, the next scan keeps its ID if it finds a single missing cataloged source and a single new
destination with the same fingerprint. Progress and favorites stay attached to the ID. The destination takes the
permissions of the library it was found in. Run at least one scan before moving files that were already cataloged.

Copies that were already indexed separately keep their own IDs. Matching only happens during a full scan. Re-encoded or
edited files, or files with changed internal metadata, have a different fingerprint.

### What happens to history when a file changes

Everything is resolved during the scan, without a queue or review screen:

- **Moved or renamed, with the same content, to a single new path:** the item stays the same (ID, progress, watched and
  favorites).
- **Same path, different content (a replaced edition):** the item stays; watched and favorite stay, and the **resume
  position is reset**, because the other edition's timing does not apply.
- **A file that disappeared and a single candidate with the same title, compatible year or show, season and episode,
  but different content, for an item someone already watched, favorited or stopped halfway through:** the item moves to
  the new path, with watched and favorite and without the position.
- **Copies and ambiguous matches** (two destinations with the same content, two candidates for the same title): no
  history changes owner on its own; each file keeps its own.

Subtitle adjustments and the play count do not follow a content change. Up to 0.29.x there was a review queue in the
panel, with resume mapping between editions and audio comparison; it was removed in 0.30.0, to keep the focus on
playback.

## Design decisions

- **Compatibility above all:** the DTOs follow Jellyfin's contract and, where a client requires a specific behavior (such
  as the `mov` container for Samsung TVs), the server reproduces it.
- **Lightweight by construction:** no garbage collection, one connection per concern, disk caches and on-demand images.
- **No runtime dependency besides `ffmpeg`:** the TMDB and AniList HTTP client is `reqwest` with `rustls` and bundled
  root certificates, so nothing else is needed on the system (including Android).
- **Errors at the edges:** `?` and `Result` inside; `StatusCode` in the handlers. No `unwrap()` in routes.

## Resource priority (0.54.0+)

Activity is detected through authenticated HTTP video bodies, HLS sessions and recent playback reports/observations (up to two minutes without updates). Reported pauses and stops release priority if no other streams remain active. This is cooperative: scanning and metadata stop admitting new work at their boundaries, hashing yields between chunks and trickplay cancels current generation. Already-started FFprobe and thumbnails can finish within their timeouts. On-demand artwork requests remain available. This does not reserve CPU or guarantee playback latency.

Automatic cleanup runs independently of scans, measuring only selected regenerable files in `thumbs`, `resized` and `subs`. It deletes the oldest by modification time, not access time, avoiding files less than 60 seconds old. The soft quota may temporarily be exceeded during heavy use or playback. The separate trickplay budget limits new generation (including temporary sheets, checked every second), without deleting existing advertised sets. It is not a global disk quota: user data, referenced TMDB artwork, HLS and prepared versions are excluded.

## On-demand diagnostics (0.55.0+)

History is bounded to 128 groups in memory: a tracing layer reads only level/category metadata, and middleware counts 5xx responses. No raw data is stored. An async lock serializes samples and reuses the last reading for 5 s (process) or 30 s (disk/cache); cache walks start only while idle and have timeouts. No telemetry loop, additional storage or new crate; unavailable metrics remain null. Linux/Android use procfs and `getconf CLK_TCK` when available; Unix uses `df -Pk`.
