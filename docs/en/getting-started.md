# Getting started

> 🇧🇷 [Leia em português](../primeiros-passos.md)

This guide takes you from zero to watching a movie on your phone or TV in about ten minutes. It uses **Docker**, which is
the recommended way: the image already ships `ffmpeg` and the Intel GPU drivers, and nothing is installed on your system.

## What you need

| Item | Detail |
|---|---|
| **Docker** with Compose | Docker Desktop (Windows and macOS) or Docker Engine (Linux). Check with `docker compose version` |
| **A folder with videos** | Movies and shows anywhere on the PC or on a network drive |
| **A compatible app** | Moonfin, Swiftfin or Findroid, on a phone or TV, on the **same network** as the server |
| Memory | About 10 MB at idle, which fits on any PC or mini PC |

## 1. Download and configure

```bash
git clone https://github.com/mensonones/rustyfin.git
cd rustyfin
cp .env.example .env
```

Open the `.env` file and replace the IP with **your PC's IP on the network** (`ipconfig` on Windows, `ip addr` on Linux):

```env
RUSTYFIN_PUBLIC_URL=http://192.168.1.10:8096
```

This is the address the server announces to apps during automatic discovery. Inside Docker the server cannot know the
PC's IP, so you have to tell it.

Server messages (logs, errors) and TMDB metadata are in English by default. For Portuguese, set `RUSTYFIN_LANG=pt-BR`
in the same file.

## 2. Show your media to the container

The container only sees the folders that **you mount as a volume**. This is the number one cause of "the library is
empty". Pick one of these:

**A. Put the videos in `./media`**, inside the project folder. Nothing else to change.

**B. Mount a folder that already exists on the PC** (the most common case). Create a `docker-compose.override.yml` file
next to `docker-compose.yml` (it is not tracked by git):

```yaml
services:
  rustyfin:
    volumes:
      # Windows
      - "D:/Videos:/mnt/videos:ro"
      # Linux or macOS
      # - "/mnt/disk/videos:/mnt/videos:ro"
```

`:ro` mounts it read-only: Rustyfin **never changes or deletes** your files. Mount a "parent" folder (for example
`D:/Videos`) so you can pick any subfolder later without editing the file again.

## 3. Start the server

```bash
docker compose up -d --build
```

The first run builds the image (a few minutes). After that, startup takes less than a second. To confirm:

```bash
docker compose logs -f rustyfin
```

You should see the SQLite database initialized and the watched folders. To leave the log, press `Ctrl C`: the server
keeps running.

On Windows, if the Firewall asks, allow access on the **private network**. The ports are `8096/tcp` (the app) and
`7359/udp` (automatic discovery).

## 4. Create the libraries

Open **http://localhost:8096/admin** in the PC's browser. The panel opens in English; the language button in the
top bar switches it to Portuguese.

![Admin panel, Libraries tab](../assets/en-libraries.jpg)

1. In **Libraries**, click **New library**.
2. Choose the type (**Movies**, **Shows** or **Anime**, see [anime](anime.md)), give it a name and choose the folder.
   The picker shows the *container's* file system; browse to `/mnt/videos` (or whatever path you mounted).
3. Save. The scan starts right away and titles start showing up. A large library takes seconds, not minutes.
4. Open the **Collection** tab to check the result: it lists every movie and episode, with episodes grouped by show and
   movies by collection, and shows what is missing (metadata, cover, subtitle). If a title shows up with the wrong name,
   rename the file (see the patterns below) and the scan fixes it.

Files need reasonable names: `Movie (2020).mkv`, `Show S01E02.mkv` or `Show/Season 1/...`. See all the patterns in
[configuration](configuration.md#file-and-folder-names).

**Tip:** panel shortcuts. `Ctrl K` opens the command palette (go to a tab, start a scan) and the sun and moon button
toggles between light and dark theme.

## 5. Connect the app

1. On the phone or TV, open the app and add the server. It should show up by itself through automatic discovery; if not,
   type `http://<pc-ip>:8096`.
2. Sign in as the **`Admin`** user, with the password set for it in `/admin` → **Users**.
3. Pick a movie and press play.

Step by step for each app and their quirks: [clients](clients.md). If the server does not show up, see
[troubleshooting](troubleshooting.md#the-app-cannot-find-the-server).

## 6. What to do next

None of these steps is required, but they are worth it:

| Step | Why | How |
|---|---|---|
| **Set a password** for `Admin` | Without it, `Admin` only works on the server's own machine | `/admin` → **Users** |
| **Create one user per person** | Each one gets their own progress, favorites and "continue watching", and can be limited to some libraries (a kids profile with only Movies, for example) | `/admin` → **Users** → **New user** |
| **Enable TMDB metadata** | Overview, rating, cast, covers and episode names. It is free | Key in `/admin` → **Settings**, or `TMDB_API_KEY` in `.env` |
| **Turn on the GPU** (Intel or AMD, Linux) | Transcodes without loading the CPU and serves more screens at once | [Hardware acceleration](#hardware-acceleration) |
| **Note what the panel warns about** | The top bar only shows what needs attention: missing FFmpeg, panel without a password, pending fingerprints | Chips next to the command palette |

## Hardware acceleration

On a **Linux** PC or server with an Intel (or AMD) GPU, once:

```bash
sh tools/gpu-setup.sh
docker compose up -d
```

The script detects the GPU and writes the configuration to `.env`. Look for the hardware acceleration line in the log.
Without a GPU, or if something fails, the server falls back to the CPU on its own, without errors.

Not sure it is worth it? `python tools/perfil/escolher_perfil.py` measures Docker and native, with and without GPU, and
recommends one ([how to read it](choosing-a-profile.md)).

On **Docker Desktop (Windows or macOS)** the GPU does not reach the container. On Windows, running Rustyfin directly
(without Docker) enables Quick Sync: see [Windows](playback.md#windows). Details, diagnostics and measured numbers in
[playback](playback.md#hardware-acceleration).

## Maintenance

### Viewing logs, restarting and stopping

```bash
docker compose logs -f rustyfin     # follow
docker compose restart rustyfin     # restart (answers again in under 1 s)
docker compose stop rustyfin        # stop
docker compose down                 # remove the container (data stays in ./data)
```

### Updating

```bash
git pull
docker compose up -d --build
```

The database schema is updated automatically at startup. Check the version at
`http://<pc-ip>:8096/System/Info/Public` and the changes in the [Changelog](../../CHANGELOG.md) (in Portuguese).

### Backup and restore

In the default Docker setup, the database, settings, progress, favorites, artwork and permanent user data live in `./data`. Keep video libraries outside this backup directory. With Python 3 and the 0.55.0 or later source checkout, run on the host **with the server stopped**:

```bash
docker compose stop rustyfin
python3 tools/backup.py create ./data ./data-backup
python3 tools/backup.py verify ./data-backup
docker compose start rustyfin
```

To recover, stop the server and run `python3 tools/backup.py restore ./data-backup ./data-restored`. The destination must be new; verify the copy, keep the original directory as a fallback, and only then replace the data directory or point the configuration to the restored data. Preserve any absolute paths stored in the database. The tool includes committed SQLite WAL transactions, checks database integrity and verifies SHA-256 file hashes; it does not encrypt or authenticate the manifest. Keep backups private.

As of 0.53.0, avatars and downloaded subtitles live in `data/cache.userdata` by default in Docker (or `userdata/` inside `RUSTYFIN_DATA_DIR`). Preserve this folder and back up any external directories configured by `DATABASE_URL`, `RUSTYFIN_CACHE_DIR` or `RUSTYFIN_USER_DATA_DIR` separately, as well as subtitles alongside media. If the database has a different relative name, use `--database`. The tool does not follow symbolic links. There is no native Android import/export; use it only where data files are accessible and the server is stopped.

### Running without Docker

Full guide for Windows, Linux and macOS, with service installers: [native install](native-install.md). Summary:

If you prefer, Rustyfin is a single binary. You need Rust 1.85+ to build it, and `ffmpeg` and `ffprobe` on the `PATH`
to transcode and read codecs:

```bash
cargo run --release
```

The same environment variables apply. The full list is in [configuration](configuration.md#environment-variables).

## Accessing from outside your home

Rustyfin was designed for the **home network**. To watch away from home:

- The simplest and safest way is a **VPN** (Tailscale, WireGuard) into your network: the app works as if it were at
  home, without exposing anything to the internet.
- If you do expose the server, use **HTTPS through a reverse proxy** ([how](reverse-proxy.md)), set **strong passwords**
  on every user (accounts without a password are refused outside the local network) and read
  [users and security](users-and-security.md).

## Next steps

| I want to... | Read |
|---|---|
| See every server option | [Configuration](configuration.md) |
| Understand Direct Play, HLS, subtitles and HDR | [Playback](playback.md) |
| Come from Jellyfin and know what changes | [Migrating from Jellyfin](migrating-from-jellyfin.md) |
| Choose between Docker, native and GPU | [Choosing a profile](choosing-a-profile.md) |
| Solve a problem | [Troubleshooting](troubleshooting.md) |
