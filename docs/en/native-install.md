# Native install (without Docker)

> 🇧🇷 [Leia em português](../instalacao-nativa.md)

Rustyfin is a single binary. You can run it **directly on Windows, Linux or macOS**, without Docker. This page shows how,
on all three systems, and how to have it start on its own as a service.

## Docker or native?

| | Docker | Native |
|---|---|---|
| Install | One command; `ffmpeg` and the drivers come in the image | You install `ffmpeg` |
| Update | `git pull` and `docker compose up -d --build` | Download the new binary |
| **Intel GPU on Windows** | **Does not work** (Docker Desktop does not pass it through) | **Quick Sync works** |
| Intel/AMD GPU on Linux | Works with `tools/gpu-setup.sh` | Works (VAAPI) |
| Isolation | Container | Runs under your account or as a service user |

In short: **on Windows with an Intel GPU, running natively transcodes 1.6× faster and uses about 20× less CPU**; in every
other case, Docker is the simplest. To measure on your machine, use the [profile script](choosing-a-profile.md). If
Docker is fine for you, start with [getting started](getting-started.md).

## What you need

| Item | What for | Required? |
|---|---|---|
| The Rustyfin binary | The server | Yes |
| `ffmpeg` and `ffprobe` | Transcoding, reading codecs, thumbnails, embedded subtitles | No, but without them there is only Direct Play |

**Installing ffmpeg**

| System | Command |
|---|---|
| Windows | `winget install Gyan.FFmpeg` (open a new terminal afterwards so the `PATH` takes effect) |
| macOS | `brew install ffmpeg` |
| Debian, Ubuntu, Raspberry Pi OS | `sudo apt install ffmpeg` |
| Fedora | `sudo dnf install ffmpeg` (enable RPM Fusion if the package does not exist) |
| Arch | `sudo pacman -S ffmpeg` |

If `ffmpeg` is not on the `PATH`, point to it with `RUSTYFIN_FFMPEG` (`ffprobe` must be in the same folder or on the
`PATH`). When starting without it, the log tells you how to install it.

## 1. Get the binary

**Ready to download:** the [releases page](https://github.com/mensonones/rustyfin/releases) has one package per system
(`windows-x86_64`, `linux-x86_64`, `linux-aarch64`, `linux-aarch64-musl`, `linux-armv7`, `macos-arm64`, `macos-x86_64`), with the binary and the service
installers. Check the `.sha256` next to it. *(Packages are built by the release workflow; for versions before
v0.24.0, build it yourself.)*

**Provenance verification (v0.50.0 and later):** download the `release-source.json` manifest from the same release.
With the [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify), verify the downloaded artifacts and manifest,
then compare the source commit and hashes in the manifest with the selected tag and artifacts. Example for ARMv7:

```sh
gh attestation verify rustyfin-v0.50.0-linux-armv7.tar.gz --repo mensonones/rustyfin --signer-workflow mensonones/rustyfin/.github/workflows/release.yml
gh attestation verify release-source.json --repo mensonones/rustyfin --signer-workflow mensonones/rustyfin/.github/workflows/release.yml
sha256sum -c rustyfin-v0.50.0-linux-armv7.tar.gz.sha256
```

**Or build it** (Rust 1.94 or newer):

```bash
git clone https://github.com/mensonones/rustyfin.git
cd rustyfin
cargo build --release          # the binary ends up in target/release/rustyfin (rustyfin.exe on Windows)
```

## 2. Run it right away

```bash
./rustyfin                     # Linux, macOS (target/release/rustyfin if you built it)
.\rustyfin.exe                 # Windows
```

Open **http://localhost:8096/admin**. The rest works the same as with Docker: [getting started](getting-started.md) from
step 4. The media folders are the computer's own (no volume to mount): choose them directly in the panel's picker.

By default the database (`rustyfin.db`) and the cache live in the **folder you started** the program from. To keep them
in a fixed place, set `RUSTYFIN_DATA_DIR`:

```bash
RUSTYFIN_DATA_DIR=/var/lib/rustyfin ./rustyfin              # Linux, macOS
$env:RUSTYFIN_DATA_DIR = "$env:LOCALAPPDATA\Rustyfin\dados"; .\rustyfin.exe     # Windows (PowerShell)
```

The folder is created if it does not exist; `DATABASE_URL` and `RUSTYFIN_CACHE_DIR`, if set, still apply. Server
messages (log, tray) are in English; set `RUSTYFIN_LANG=pt-BR` for Portuguese. All the
variables are in [configuration](configuration.md#environment-variables).

## 3. Start on its own, as a service

The installers come in the package (and in [`packaging/`](../../packaging/)). They all read the configuration from a
`rustyfin.env` file, in the same `KEY=VALUE` format as Docker's `.env`, and keep the data in a folder of their own. The
template is [`packaging/rustyfin.env.example`](../../packaging/rustyfin.env.example).

### Windows

No administrator needed: the server starts **when you sign in to your account** (scheduled task) and restarts on its own
if it crashes. What keeps it running is the **Rustyfin icon in the system tray** (`rustyfin-tray.exe`, with the
project's logo): it starts the server without a console window, restarts it if it crashes and offers this menu
(right-click, or double-click to open the panel):

| Menu item | What it does |
|---|---|
| Open the panel | Opens `http://localhost:<port>/admin` in the browser |
| View the log | Opens `rustyfin.log` |
| Open the data folder | Opens the database and cache folder |
| Restart the server | Stops it (gracefully) and starts it again |
| Exit | Shuts the server down and removes the tray icon |

Hovering over the icon shows whether the server is running and on which port. Without the icon (`-SemBandeja`), the
server starts through a hidden script, as before. The tray menu is in English, or in Portuguese with `RUSTYFIN_LANG=pt-BR` in `rustyfin.env`.

> Windows executables are **not signed yet**: SmartScreen may warn and Smart App Control may block them. See
> [code signing and antivirus](code-signing.md) for the ways out.

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\instalar.ps1 -Binario .\rustyfin.exe
```

- Everything goes into `%LOCALAPPDATA%\Rustyfin`: `rustyfin.exe`, `rustyfin.env` (the configuration), `dados` (the data)
  and `rustyfin.log`. For another folder, use `-Pasta C:\Rustyfin`. If the server crashes, it starts again after 5
  seconds. To change the port or other options, edit `rustyfin.env` and restart
  (`Stop-ScheduledTask Rustyfin; Start-ScheduledTask Rustyfin`).
- If the phone or TV cannot find the server, open the ports on the private network (this needs a PowerShell **run as
  administrator**): `.\packaging\windows\instalar.ps1 -Binario .\rustyfin.exe -Firewall`.
- In the graphical setup wizard, the firewall rule is created directly with `netsh`, asking for elevation only for that
  step, and on an update it uses the port already configured in `rustyfin.env`. If a step fails, the wizard tells you
  which one.
- `-SomenteMostrar` lists what the installer would do, without changing anything. `-Remover` removes the task and the
  binary and keeps the data; `-Remover -ApagarDados` deletes everything.
- **Intel GPU (Quick Sync):** install an `ffmpeg` with `h264_qsv` (`winget install Gyan.FFmpeg` works). The `auto`
  encoder picks Quick Sync and the log shows `Hardware acceleration active: h264_qsv`. See
  [playback → Windows](playback.md#windows).

**Updating or repairing (graphical wizard):** when you open the new setup over an existing install, it shows the
installed and the new version and switches to update mode: it does not ask again for media folders or the port (the
configuration, database, libraries and users are kept) and checks what is already configured. The ffmpeg screen only
shows up if `RUSTYFIN_FFMPEG` in `rustyfin.env` is not configured, or points to a file that no longer exists (or has no
`ffprobe` next to it); in that case you can use what was found, download it again or leave it for later, and only that
line of `rustyfin.env` changes. Running the same version again performs a repair; a version older than the installed one
warns you before continuing. Without the wizard screens, ffmpeg is only touched if you pass `/FFMPEG=`.

To update with the command-line installer, run it again with the new binary.

> If PowerShell is opened from inside a packaged app (MSIX), Windows may redirect `%LOCALAPPDATA%` to a private folder of
> that app, which the scheduled task cannot see. In that case use `-Pasta` with a path outside `AppData`, such as
> `C:\Rustyfin`.

### Linux (systemd)

```bash
sudo sh packaging/linux/instalar.sh ./rustyfin
```

- Installs to `/usr/local/bin/rustyfin`, creates the `rustyfin` user (no login), keeps the data in `/var/lib/rustyfin`
  and the configuration in `/etc/rustyfin/rustyfin.env`, and enables the service. Logs: `journalctl -u rustyfin -f`.
- **Permissions:** the data folder is `0750` and the files `0600`, for the `rustyfin` user only, because the database
  stores password hashes and session tokens. If you update from a version before 0.25.4 on a machine with other users,
  the installer fixes the permissions and warns you; end the sessions and change the passwords as a precaution.
- **The `rustyfin` user must be able to read your media folders** (for example, `chmod -R o+rX` on the folder, or a
  shared group).
- **Intel or AMD GPU (VAAPI):** the installer adds the user to the `render` and `video` groups, and the `auto` encoder
  uses the GPU if there is one. Test with `vainfo` (`sudo apt install vainfo`); without a driver, the server transcodes
  on the CPU, without errors.
- Updating: run the installer again with the new binary. Removing: `sudo sh packaging/linux/instalar.sh --desinstalar`
  (keeps the data; add `--apagar-dados` to delete it).
- Without systemd (Alpine, containers, NAS): run the binary directly, with `RUSTYFIN_DATA_DIR`, under your system's
  service manager.

### macOS (launchd)

```bash
sh packaging/macos/instalar.sh ./rustyfin
```

- Installs an agent that starts **when you sign in to your account** and restarts if it crashes. Everything lives in
  `~/Library/Application Support/Rustyfin` (binary, `rustyfin.env`, `dados` and `rustyfin.log`).
- If macOS blocks the downloaded binary ("unidentified developer"), the installer already removes the quarantine flag;
  if it still blocks it, open **System Settings → Privacy & Security** and allow it.
- GPU: macOS has neither VAAPI nor Quick Sync. `auto` uses the CPU; the `h264_videotoolbox` encoder exists in
  Homebrew's `ffmpeg`, but Rustyfin **has not tested it**.

### Other systems (Raspberry Pi, FreeBSD, NAS)

For ARM64 systems without glibc, use the separate `linux-aarch64-musl` package (v0.56+). See [OpenWrt and embedded Linux](openwrt.md) for the experimental profile and service.

The `linux-aarch64` package works for Raspberry Pi and other 64-bit ARM boards. The `linux-armv7` package targets 32-bit ARMv7 Linux (static musl hard-float binary); the build was validated in CI and emulated execution was reported by the contributor. Real hardware is not yet independently validated. Install FFmpeg separately if available; Direct Play does not require it. For FreeBSD and others, build with
`cargo build --release` and run the binary with `RUSTYFIN_DATA_DIR`. GPU transcoding depends on the system's `ffmpeg`
and driver.

## Network and ports

| Port | Use |
|---|---|
| `8096/tcp` | The app and the panel |
| `7359/udp` | Automatic discovery for the apps |

**Default port and another port:** the default is **8096**, the one the apps expect. The Windows setup asks for the port
(pre-filled with 8096) and **checks that it is free**: if another media server or Rustyfin in Docker is using it, it
warns you and suggests the next free one. To change it later, edit `RUSTYFIN_PORT` in `rustyfin.env` and restart (in the
apps, use the address with the new port). Running Docker and native Rustyfin at the same time requires different ports.
If the server cannot listen on the port, the tray icon says the port is busy when you hover over it and `rustyfin.log`
explains why.

Outside Docker the server **detects the network IP on its own**; it does not need `RUSTYFIN_PUBLIC_URL` (only if it
picks the wrong network adapter). On Windows, the Firewall asks the first time: allow it on the **private network**.

## Common problems

| Symptom | Solution |
|---|---|
| "Address already in use" at startup | Something is already on port 8096 (another Rustyfin, Jellyfin). Change it with `RUSTYFIN_PORT` |
| Only Direct Play, no transcoding | `ffmpeg` was not found; look for the `ffmpeg not found` line in the log, which tells you how to install it |
| The library is empty (Linux) | The service user cannot read the media folder: fix the permissions |
| The service does not start | Windows: `Get-Content $env:LOCALAPPDATA\Rustyfin\rustyfin.log`; Linux: `journalctl -u rustyfin`; macOS: `rustyfin.log` |
| More help | [Troubleshooting](troubleshooting.md) |

> **Validation status:** the server was exercised natively on **Windows** (including Quick Sync, with
> `RUSTYFIN_DATA_DIR`) and on Linux inside Docker. The Windows installer was exercised for real (install, update, restart
> after a crash and remove), and the Linux and macOS ones only for syntax; the per-system packages are built by GitHub
> Actions and have not had a real run yet. If something fails, open an *issue* with the system, the version and the log
> excerpt.
