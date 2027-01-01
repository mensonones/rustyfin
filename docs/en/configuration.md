# Configuration

> 🇧🇷 [Leia em português](../configuracao.md)

Rustyfin is configured in two ways, which combine:

1. **Environment variables**, read at startup. With Docker they live in `docker-compose.yml` and `.env`.
2. **Panel settings** (`/admin`), stored in the database and applied immediately, without restarting.

For settings that exist in both places, **the value saved in the panel wins** over the environment variable.

## Environment variables

### Server

| Variable | Default | Description |
|---|---|---|
| `RUSTYFIN_HOST` | `0.0.0.0` | Listen address. Use `127.0.0.1` to accept local connections only |
| `RUSTYFIN_PORT` | `8096` | HTTP port |
| `RUSTYFIN_SERVER_NAME` | `Rustyfin Local` | Name shown in apps and in automatic discovery (also editable in the panel) |
| `RUSTYFIN_SERVER_ID` | fixed | Server ID. Only change it if you run more than one instance on the same network |
| `RUSTYFIN_PUBLIC_URL` | detected IP | Address announced in discovery. **Required with Docker** (e.g. `http://192.168.1.10:8096`), because the container does not know the PC's IP |
| `RUSTYFIN_DISCOVERY` | `true` | Answers the apps' automatic discovery (UDP 7359) |
| `RUSTYFIN_WEB_DIR` | empty | Folder containing the `jellyfin-web` distribution. When set, the server serves the frontend at `/web/` and redirects `/` to it. With Docker, mount the folder in the container and set its internal path |
| `RUSTYFIN_JELLYFIN_VERSION` | `10.9.0` without the web UI or `10.10.0` with it | API version reported to clients by `/System/Info/Public` and `/System/Info` |
| `RUSTYFIN_LANG` | `en` | Language of server messages (logs, API errors, tray): `en` or `pt-BR`. The system language is not used |
| `RUST_LOG` | `rustyfin=info,tower_http=debug` | Log level. At INFO, logs the method, path without query, `Range`, status and latency until HTTP response headers |

### Jellyfin Web

Use a dedicated folder for the built `jellyfin-web` distribution, with `index.html` at the root.
Files in this folder are public. For a native installation, set `RUSTYFIN_WEB_DIR` to the folder path
and restart the service. For Docker, create or update `docker-compose.override.yml` next to the main Compose file:

```yaml
services:
  rustyfin:
    volumes:
      - ./jellyfin-web:/opt/jellyfin-web:ro
```

Set `RUSTYFIN_WEB_DIR=/opt/jellyfin-web` in `.env`, run `docker compose up -d` and open
`http://localhost:8096/web/` on the server machine.

With the folder configured, Rustyfin reports `10.10.0`, the minimum accepted by `jellyfin-web 10.11.11`.
If you host that web UI separately, set `RUSTYFIN_JELLYFIN_VERSION=10.10.0` on Rustyfin.
To specify a version, use three integers
separated by dots, without signs, suffixes or leading zeros. The first must be positive.
An unset or empty variable uses the default. An invalid value logs a warning and also uses the default.
This setting only changes the version reported to clients. The panel shows the installed Rustyfin version.

### Data and libraries

| Variable | Default | Description |
|---|---|---|
| `RUSTYFIN_DATA_DIR` | empty | Single folder for the database (`rustyfin.db`), cache (`cache/`), and user data (`userdata/`), created if missing. Meant for the [native install](native-install.md) and services. Without it, `./rustyfin.db` and `./cache` are used (the folder the server was started from) |
| `DATABASE_URL` | `sqlite://rustyfin.db?mode=rwc` | SQLite database (WAL mode) |
| `RUSTYFIN_MEDIA_DIRS` | `/media`, the user's Videos, `./media` | Comma-separated media folders. **Only used on the first run**, to create the "Movies" and "Shows" libraries; after that the database is the source of truth |
| `RUSTYFIN_CACHE_DIR` | `./cache` | Thumbnails, resized images, extracted subtitles, pictures and HLS sessions |
| `RUSTYFIN_USER_DATA_DIR` | `DATA_DIR/userdata` or sibling `<cache>.userdata` | Profile pictures and downloaded subtitles. Must be separate from the cache; include in backups |
| `RUSTYFIN_CACHE_MAX_BYTES` | `536870912` (512 MiB) | Soft quota for video thumbnails, resized images and extracted subtitles. Cleanup every 5 minutes when idle, oldest modification first; `0` disables cleanup |
| `RUSTYFIN_TRICKPLAY_MAX_BYTES` | `536870912` (512 MiB) | Budget for new seek thumbnails; existing advertised sets are preserved. `0` disables new generation |
| `RUSTYFIN_SCAN_INTERVAL_SECS` | `300` | Periodic automatic scan (`0` turns it off; `POST /Library/Refresh` always works). Editable in the panel |
| `RUSTYFIN_DIRECT_PLAY_ONLY` | `false` | Opt-in mode that prevents running FFmpeg, including remux/transcode, thumbnails and subtitle conversion; FFprobe remains enabled |
| `RUSTYFIN_DB_MAX_CONNECTIONS` | `10` | SQLite pool limit, accepts 2–10 (invalid values use the default) |
| `RUSTYFIN_SCAN_CONCURRENCY` | cores (2 to 8) | Files analyzed in parallel (`ffprobe`), explicit values 1 to 32; maximum 60 seconds per probe |
| `RUSTYFIN_SCAN_REQUIRE_MARKER` | `false` | When enabled, requires a regular `.rustyfin-media` file at each root to protect the catalog from unmounts |
| `RUSTYFIN_WATCH` | `true` | Watches folders for file system events. The periodic scan stays as a fallback, useful on network drives |

### Playback

| Variable | Default | Description |
|---|---|---|
| `RUSTYFIN_PRIORITIZE_PLAYBACK` | `true` | Cooperatively defer background work during playback; `false` disables prioritization |
| `RUSTYFIN_FFMPEG` | `ffmpeg` | ffmpeg executable |
| `RUSTYFIN_MAX_TRANSCODES` | automatic | Simultaneous transcodes; extra ones get a 503. With no value (here or in the panel) the server derives it from the hardware: **4 with a GPU**, otherwise **half the CPUs, from 2 to 8** (honors Docker's `--cpus`). A value saved in the panel wins over the environment |
| `RUSTYFIN_VIDEO_ENCODER` | `auto` | Video encoder: `auto` (Intel/AMD GPU through VAAPI when available, otherwise `libx264`), `libx264`, `h264_vaapi`, `h264_qsv` (experimental). See [hardware acceleration](playback.md#hardware-acceleration) |
| `RUSTYFIN_PREPARO_MAX_BYTES` | `2147483648` (2 GiB) | Maximum size of the [prepared versions](playback.md#audio-and-prepared-versions) cache (progressive MP4 generated at the administrator's request). `0` prevents new preparations |
| `RUSTYFIN_HWACCEL_DEVICE` | `/dev/dri/renderD128` | GPU render device for `h264_vaapi` and `h264_qsv` (Linux) |
| `RUSTYFIN_HWACCEL_DECODE` | `true` | The GPU also decodes H.264 and HEVC. `false` keeps decoding on the CPU |

### Access

| Variable | Default | Description |
|---|---|---|
| `RUSTYFIN_ADMIN_PASSWORD` | empty | Extra panel password (HTTP Basic, any user name). Useful before creating an administrator with a password |
| `RUSTYFIN_TRUSTED_PROXIES` | empty | IPs or networks (comma-separated) of the reverse proxies the server trusts to learn the client's real IP (`192.168.1.10` or `172.28.0.10`, the exact proxy IP, not the whole network). Without it, requests with `X-Forwarded-For` are treated as coming from the internet. See [reverse proxy](reverse-proxy.md) |
| `RUSTYFIN_TRICKPLAY` | `true` | `0` turns off generation of [seek thumbnails](playback.md#seek-thumbnails-trickplay) |
| `RUSTYFIN_TRICKPLAY_WIDTH` | `320` | Width of new thumbnails, 160 or 320 px. |
| `RUSTYFIN_TRICKPLAY_INTERVAL_SECS` | `10` | Whole-second interval between 5 and 60 s for new thumbnails. |
| `RUSTYFIN_QUICK_CONNECT` | `true` | `0` turns off [Quick Connect](users-and-security.md#quick-connect) (signing in on the TV with a code) |
| `RUSTYFIN_IMAGENS_ANONIMAS` | `true` | Covers and backdrops open without a token for local network clients (required for Moonfin on Samsung TVs). `false` requires a token for images, and covers disappear in apps that do not send one. See [users and security](users-and-security.md) |
| `RUSTYFIN_TOKEN_TTL_DAYS` | `0` (never) | Days without use before a device loses its sign-in and goes back to the login screen |

### Metadata (TMDB)

| Variable | Default | Description |
|---|---|---|
| `TMDB_API_KEY` | empty | TMDB v3 key or v4 token. Without it, no online metadata is fetched. Also editable in the panel |
| `RUSTYFIN_TMDB_LANGUAGE` | `en-US`, or `pt-BR` with `RUSTYFIN_LANG=pt-BR` | Metadata language (e.g. `en-US`, `fr-FR`). The content rating uses the language's country (`pt-BR` → Brazil) and falls back to the US |
| `RUSTYFIN_TMDB_BASE_URL` | `https://api.themoviedb.org/3` | API address (useful in tests) |
| `RUSTYFIN_TMDB_IMAGE_BASE` | `https://image.tmdb.org/t/p` | Image address |
| `RUSTYFIN_ANILIST` | on | `0` turns off fetching anime metadata from AniList (only Anime libraries use it; see [anime](anime.md)) |
| `RUSTYFIN_ANILIST_URL` | `https://graphql.anilist.co` | AniList API address (useful in tests) |
| `RUSTYFIN_OPENSUBTITLES_API_KEY` | — | Turns on the automatic download of Brazilian Portuguese subtitles and the manual search from the apps, via OpenSubtitles (see [playback](playback.md#pt-br-subtitles-from-opensubtitles)). The value saved in the panel takes priority |
| `RUSTYFIN_OPENSUBTITLES_USERNAME` / `RUSTYFIN_OPENSUBTITLES_PASSWORD` | — | OpenSubtitles account: uses the account's download quota, larger than the anonymous one. The value saved in the panel takes priority |
| `RUSTYFIN_OPENSUBTITLES_URL` | `https://api.opensubtitles.com/api/v1` | OpenSubtitles API address (useful in tests) |

The server queries TMDB over HTTPS on its own (`reqwest` with bundled certificates), without depending on `curl` or
OpenSSL on the system.

Movies from the same TMDB collection (The Hunger Games, Harry Potter...) show up grouped in the apps, in the
**Collections** folder, and in the panel's **Collection** tab. Two movies of the collection in the library are enough;
titles that already had metadata get their collections on the next scan, which fetches each movie's details once more.

## Panel settings

In **Settings**:

- **Server:** name, automatic scan interval and simultaneous transcode limit.
- **TMDB:** API key and language.

Invalid values are rejected with a message, without saving anything.

The panel's own language is a per-browser choice: it opens in English and can be switched to Portuguese with the
language button in the top bar.

## Docker

```yaml
services:
  rustyfin:
    build: .
    ports:
      - "8096:8096"        # HTTP
      - "7359:7359/udp"    # automatic discovery
    volumes:
      - ./data:/data       # SQLite database and cache
      - ./media:/media     # your media
```

The `docker-compose.override.yml` file (ignored by git) is the place to mount folders from your PC without exposing
personal paths in the repository.

### Using folders from your PC in Docker

The container only sees what is **mounted as a volume**; that is why the panel's folder picker shows the *container's*
file system (`/media`, `/mnt/...`). This is the same as Jellyfin in Docker. To use a Windows folder:

1. In `docker-compose.override.yml`, under `volumes`, add (read-only):
   `- "C:/Users/YOUR_USER/Videos:/mnt/videos:ro"`
2. Run `docker compose up -d` and, in `/admin` → Libraries, choose `/mnt/videos` (or a subfolder).

Tip: mount a "parent" folder (for example `C:/Users/YOUR_USER/Downloads:/mnt/downloads:ro`) so you can pick any of its
subfolders without editing the compose file again.

## Libraries

- Each library is of type **Movies** or **Shows** (or [Anime](anime.md)) and has one or more folders. Creating,
  renaming and changing folders triggers an immediate scan.
- A file belongs to the library of the **most specific folder** that contains it. Deleting a library does not delete
  files.
- The same operations exist in the Jellyfin API (`POST/DELETE /Library/VirtualFolders`, `.../Paths`, `.../Name`) and in
  `POST /Library/Refresh`.

## File and folder names

| Pattern | Example |
|---|---|
| Movie with year | `Movie (2020).mkv`, `The.Matrix.1999.1080p.BluRay.mkv` |
| Episode | `Show S01E02.mkv`, `Show 1x04.mkv`, `Show Temporada 1 Episódio 2.mkv` |
| By folders | `Show/Season 1/S01E02.mkv` |

Release terms (`1080p`, `BluRay`, `x264`...) are ignored. The year, when present in the file name or in the show's
folder name, separates shows with the same name: `Ghosts (2019)` and `Ghosts (2021)` are different shows.

### Local images

| For | File |
|---|---|
| Movie | `<name>.jpg`, `<name>-poster.jpg`, `<name>-fanart.jpg` or, if the movie is alone in its folder, `poster.jpg`/`cover.jpg`/`folder.jpg` and `fanart.jpg`/`backdrop.jpg` |
| Show | `poster.jpg` and `backdrop.jpg` (or `fanart.jpg`) in the show's folder |
| Season | `folder.jpg` in the season's folder (`Show/Season 1/folder.jpg`) |

Without a local or TMDB image, the server grabs a frame from the video itself.

### Subtitles

`.srt` files with the same name as the video (`Movie.srt` next to `Movie.mkv`) are detected during the scan.
See also [playback](playback.md#subtitles).

## Optional requirements on the `PATH`

- `ffmpeg` and `ffprobe`: duration, codecs, tracks, thumbnails, subtitles, remux and transcode. Without them, the server
  keeps working in Direct Play and the media fields stay empty.


## Protecting removable and network media

For storage that may disappear while its mount-point directory still exists, enable `RUSTYFIN_SCAN_REQUIRE_MARKER=1` before starting the server. While each actual drive/share is mounted, create an empty regular file called `.rustyfin-media` directly inside **every configured media root** (including nested roots), e.g. `touch /mnt/media/.rustyfin-media`. Do not place the marker on the underlying unmounted directory. No marker contents are needed; a symbolic link is not accepted.

Without a marker or accessible root, Rustyfin skips that root (even when an ancestor is scanned) and suspends orphan removal and automatic reassociation for an incomplete enumeration. It rechecks roots before reassociation, before indexing each root and before orphan removal. Healthy roots can still be indexed; indexing errors also block orphan cleanup. When the actual volume returns, run a scan. A genuine deletion is processed normally when the marker and all roots remain available.

The marker policy is opt-in for existing installations, configurable via environment or the OpenWrt service's `require_marker` option. The Android and web panels warn about incomplete scans even without the marker policy; Android does not currently expose a native marker-policy toggle. The web admin API reports the last result; it resets on restart. This is best-effort protection, not a filesystem snapshot or a substitute for backup: a disconnection between checks, or a marker placed on an incorrect volume, may not be detected.
