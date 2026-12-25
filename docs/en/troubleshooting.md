# Troubleshooting

> 🇧🇷 [Leia em português](../solucao-de-problemas.md)

For more detail, raise the log level: `RUST_LOG=rustyfin=debug` (with Docker, in the compose file's `environment`) and
read it with `docker compose logs -f`. Server messages are in English; `RUSTYFIN_LANG=pt-BR` switches them to
Portuguese.

## The app cannot find the server

| Symptom | Likely cause and solution |
|---|---|
| It does not show up in automatic discovery | With **Docker**, set `RUSTYFIN_PUBLIC_URL` to the PC's IP (e.g. `http://192.168.1.10:8096`) and publish port `7359/udp`. Make sure the app and the server are on the same network |
| The server does not start and the log says port 8096 is busy (or `AddrInUse`) | Another program uses the port: another media server or Rustyfin in Docker. Stop the other service, or change `RUSTYFIN_PORT` in `rustyfin.env` and restart. In the apps, use the address with the new port. On Windows, the tray icon shows the warning when you hover over it |
| It used to show up and disappeared | Moonfin **hides servers it already saved** from the discovered list. Remove the old server in the app |
| It does not connect even when typing the IP | On Windows, [check the network profile and test from the phone's browser](clients.md#connecting-by-ip-on-windows). The connection uses `8096/tcp` and discovery uses `7359/udp` |
| It connects on the PC, but not on the phone | Use the network IP (`192.168...`), not `localhost`; check that the phone is on the same Wi-Fi and that the router's client isolation is off |

## Sign-in

| Symptom | Solution |
|---|---|
| "Too many attempts" | Wait 5 minutes. 5 wrong passwords block the address and the user for that long |
| `Admin` cannot sign in from outside the network | On purpose: accounts without a password only sign in from the local network. Set a password |
| The app went back to the sign-in screen | The session was ended (panel → Sessions), the password changed or the token expired (`RUSTYFIN_TOKEN_TTL_DAYS`) |
| I forgot the administrator password | Through the panel, from the local network: if there is no administrator password and no `RUSTYFIN_ADMIN_PASSWORD`, the panel opens without a password and lets you reset it. Otherwise, set `RUSTYFIN_ADMIN_PASSWORD` and restart |

## Library

| Symptom | Solution |
|---|---|
| The library is empty | With Docker, the folder must be **mounted as a volume** and the library must point to the path **inside the container**. Check `/admin` → Libraries and Status |
| A new file does not show up | Watching takes a few seconds; use "Scan now". On network drives, the file event may not arrive: the periodic scan is the fallback |
| Wrong title or no cover | Rename it to `Movie (2020).mkv` or `Show S01E02.mkv` (see [names](configuration.md#file-and-folder-names)); without a TMDB key there is only local metadata |
| Two shows mixed together / one show split in two | The year separates shows with the same name. If only some episodes have the year, use the same folder and the same pattern for all of them |
| Adjusting a subtitle answers that the fingerprint is still being computed | After the first scan the server computes each file's hash in the background, one at a time (30 GB takes a few minutes). Until then that action answers 409. The panel (`/admin/api/status`, `scan.signaturesPending`) shows how many are left; try again when it reaches zero |
| I lost progress after changing folders | Progress is per item. An unavailable folder does **not** wipe the catalog; if the file really disappeared, the item is removed |

## Playback

| Symptom | Solution |
|---|---|
| Slow to start on a Samsung TV | See [clients](clients.md#moonfin-for-samsung-tizen). Check the logs (`RUST_LOG=rustyfin=debug`) for whether the plan was Direct Play or HLS |
| Seeking jumps back to the start | That happened with HLS playlists that only grew; full transcodes now allow free seeking. With copied video (remux), seeking is limited to the part already produced |
| "Unsupported media" | The file needs transcoding and `ffmpeg` is not available: see Status → ffmpeg |
| 503 error when playing | The simultaneous transcode limit was reached (`RUSTYFIN_MAX_TRANSCODES`, also in the panel) |
| Slow transcoding | `libx264` runs on the CPU. With an Intel or AMD GPU on Linux, pass `/dev/dri` through to the container and the `auto` encoder uses it (see [hardware acceleration](playback.md#hardware-acceleration)). The log says which encoder is in use and why the GPU was rejected |
| The GPU is not used (the log says `encoder libx264`) | Run `docker compose exec rustyfin sh /app/gpu-check.sh`: it shows whether the device exists, whether there is permission and whether encoding works. Without `/dev/dri`, run `sh tools/gpu-setup.sh`. On Docker Desktop (Windows) the Intel GPU does not reach the container: run Rustyfin natively on Windows |
| The log says it is retrying in software | ffmpeg with the GPU failed in a session and the server fell back to the CPU. ffmpeg's error shows up right above it in the log; if it keeps happening, set `RUSTYFIN_VIDEO_ENCODER=libx264` and report it |
| Broken covers and backdrops on a Samsung TV (Moonfin) | The TV requests images without a token. Check that `RUSTYFIN_IMAGENS_ANONIMAS` is not `false` and that the server sees the TV as local network (behind a proxy it sees the proxy's IP). With `RUST_LOG=rustyfin=debug`, the log shows every refused request (`401`) with the path and the device |
| No subtitles | An SRT must have the same name as the video. Image subtitles (PGS/DVD) only show up burned in, which forces a transcode |
| Moonfin says "No subtitle provider is set up on the server" when searching | The server is older than 0.47.0: update it. Then the OpenSubtitles key must be set in the panel |
| Subtitle search in the app fails or is not offered | It is for administrators only and needs the OpenSubtitles key. For anime, tick the language in **Subtitle Download Languages** in Moonfin; otherwise it may search in Japanese |

## Metadata (TMDB)

| Symptom | Solution |
|---|---|
| No online metadata | Set the key in `/admin` → Settings (or `TMDB_API_KEY`). Status shows "configured" |
| The logs say the key was rejected | Use TMDB's **v3** key (32 characters) or **v4** token |
| No connection | Check that the server has internet access. The lookup is retried on the next cycle |

If generated covers remain after setting the key, look for the TMDB lines in the log (enriched items, or no connection).
To check access to the API without exposing the key, run
`curl.exe -4 -I https://api.themoviedb.org/3/configuration` on Windows. An HTTP `401` response in this test is expected
because the request was made without credentials. After the connection is back, start a scan in the panel to fetch the
pending metadata.

## Panel

| Symptom | Solution |
|---|---|
| 403 when opening `/admin` | Access is local network only (and, if there is an administrator password, it requires sign-in). Behind a proxy, the server sees the proxy's IP |
| The folder picker only shows `/media` | With Docker it shows the **container's** folders. Mount the PC folder as a volume |
| The panel is in the wrong language | Use the language button in the top bar (EN / PT). The choice is saved in the browser |

## Performance

- The scan runs several `ffprobe` processes in parallel; on a slow disk or network, reduce it with
  `RUSTYFIN_SCAN_CONCURRENCY`.
- On Windows with Docker, mounting `C:\` is slow because of WSL2; copying the media into WSL improves reads.

Still stuck? Open an *issue* with the version (`/System/Info/Public`), the app and the relevant log excerpt.
