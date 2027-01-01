# Performance: Rustyfin × Jellyfin

> 🇧🇷 [Leia em português](../desempenho.md)

Comparison measured on **November 17 and 18, 2026** with Rustyfin **v0.17.5** and Jellyfin **12.4.0** (that day's
`latest` image), with the harness in [`tools/bench/`](../../tools/bench/README.md) and the raw results in
[`tools/bench/results/`](../../tools/bench/results/). The numbers come from one machine and one full run, not a
statistical study: read the [caveats](#caveats) before quoting them.

## Native benchmark (v0.59.0+)

The [native harness](../../tools/bench/README.md#benchmark-nativo-e-estabilidade-v0590)
complements the Docker comparison: it uses synthetic media and temporary data, checks
HTTP Range, HLS remux/transcode and progressive streaming, verifies session cleanup,
and records JSON measurements during idle, load and recovery. It also offers an
embedded Direct Play profile.

Runs can repeat cycles for 8 or 24 hours. CI only runs a short smoke test; there are no new
comparative numbers, universal memory/latency limits, or verified Android/OpenWrt stability
claims in this release. CPU/RSS measure the server process, excluding FFmpeg. Synthetic cycles
do not represent uninterrupted real-world playback. Historical results below still apply
to the versions stated above.

## Summary

Same library (18 real videos, ~30 GB), one system at a time, in two container profiles: **roomy** (4 CPUs, 4 GB) and
**constrained** (1 CPU, 512 MB, the case of a NAS or mini PC). In bold, whichever does better.

| | Roomy: Rustyfin | Roomy: Jellyfin | Constrained: Rustyfin | Constrained: Jellyfin |
|---|---|---|---|---|
| Docker image | **791 MB** | 2,490 MB | **791 MB** | 2,490 MB |
| Startup until the API answers | **0.6 s** | 6.0 s | **0.5 s** | 3.9 s |
| Warm restart | **0.8 s** | 2.6 s | **0.6 s** | 6.2 s |
| Idle memory (library indexed) | **11 MiB** | 391 MiB | **9 MiB** | 374 MiB |
| 1st scan of 30 GB (completed) | **3.0 s** | 57.7 s | **3.0 s** | 56.0 s |
| Rescan without changes | **0.14 s** | 6.1 s | **0.11 s** | 7.5 s |
| API, 1 connection (p50, 5 routes) | **1.4 to 2.1 ms** | 12 to 32 ms | **1.4 to 2.1 ms** | 17 to 39 ms |
| API, 50 connections, `Items/{id}` | **2,353 req/s** | 54 req/s | **2,175 req/s** | 49 req/s |
| Direct Play, 1 stream | **182 MB/s** | 78 MB/s | **182 MB/s** | 91 MB/s |
| Direct Play, 20 streams (aggregate) | **224 MB/s** | 206 MB/s | **221 MB/s** | 194 MB/s |
| Transcoding, 1 session (× real time) | **14.0×** | 12.2× | **3.3×** | 2.6× |
| Transcoding, 2 simultaneous sessions | **4.6×** each | 3.2× each | not measured | not measured |
| Transcoding, 4 simultaneous sessions | 1.27× each | 1.27× each | not measured | not measured |
| Scan of 1,000 clips in one folder | **14.7 s** | 412.7 s | not measured | not measured |
| Scan of 3,000 clips in one folder | **45.7 s** | did not finish | not measured | not measured |
| New file shows up (1,000 clips) | **0.8 s** | 3.9 s | not measured | not measured |
| Memory after 5 min of mixed load | **27 MiB** | 392 MiB | not measured | not measured |

**In the constrained profile Rustyfin wins at everything that was measured**, and that is where the difference matters
most: Jellyfin uses 374 MiB at idle within a 512 MiB limit, takes 56 s to index the same library (vs 3 s) and restarts in
6.2 s (vs 0.6 s). In the roomy profile Rustyfin wins at everything and only ties on transcoding with 4 simultaneous
sessions.

## Where Rustyfin does not win

**Transcoding with 4 simultaneous sessions and 4 CPUs: a tie** (1.27× each). Both saturate the CPU with `libx264`;
Rustyfin uses less memory (950 MiB vs 1,507 MiB). In everything else measured, Rustyfin is ahead.

## Fixes made because of this benchmark

The comparison was made to find weak spots, and these were fixed:

- **1st scan of a library of large files: 286 s vs 58 s (v0.17.3).** It was a regression from v0.13.0: the feature that
  keeps history when files are moved computed the SHA-256 of the whole file during the scan, that is, it read the 30 GB.
  Now the scan only computes the hash when it decides something (a changed file that already had a hash, or a new file
  with the size or name of an item that disappeared) and the rest is filled in the background, one file at a time. The
  cost is a short window after the first scan in which a moved file has no hash yet: it does not match by content; if the
  title is the same and there is only one candidate, the item (with watched and favorite, without the position) goes
  with it, instead of silently losing the history.
- **Four simultaneous HLS sessions: 2 out of 4 failed (v0.17.4).** The ffmpeg of a closed session kept holding the slot
  until the 90 s cleanup, and the client got a 503. Now `Sessions/Playing/Stopped` frees the slot right away and, with
  the limit full, a session stopped for more than 12 s gives up its slot.
- **Transcoding speed: 2.97× with 1 session (v0.17.4).** x264 now uses the same motion search settings as Jellyfin
  (`subme=0`, `me=hex`, `rc_lookahead=10`), reaching 14.0×. `-sc_threshold 0` and the Main profile, which Jellyfin uses,
  were also tested: they do not speed up this file and were not adopted.
- **Warm restart: 3.6 s vs Jellyfin's 2.6 s (v0.17.5).** The server did not handle `SIGTERM`: as PID 1 in the container
  it ignored it, and `docker stop` only ended it with `SIGKILL` after the timeout (exit code 137). Startup took only
  0.55 s; the rest was waiting. Now `SIGTERM` and `SIGINT` end the transcodes, close the database and exit with code 0,
  and the restart dropped to 0.8 s.
- **Scanning many small folders** (before `5490b99`): listing the folder once per video made the scan quadratic (1,000
  clips took 212 s and 3,000 never finished). Each folder is now listed once.

> **Measurement fix.** An earlier version of this page credited Jellyfin with 5.42× and later 20.5× on transcoding,
> because the harness counted 6 s per segment and Jellyfin uses 3 s segments: it downloaded 18 s of video and was
> credited with 36 s. The calculation now adds up the real duration (`#EXTINF`) and both download the same amount of
> video.

## Optimized release profile (v0.22.5)

`Cargo.toml` now builds the final binary with `lto = "fat"`, `codegen-units = 1` and `strip = "symbols"`.
`panic = "abort"` was left out on purpose: Tokio isolates a task's panic and the server stays up, while aborting would
bring the whole process down. Measured on November 18, 2026, roomy profile (4 CPUs, 4 GB), Rustyfin only, the same
library of 18 videos, **two runs of each image, alternating** (base, optimized, base, optimized). Results in
[`tools/bench/results/`](../../tools/bench/results/) (`release-*.json`).

| | Before | After | Change |
|---|---|---|---|
| Binary | 18.0 MB | **10.8 MB** | -40% |
| Docker image | 860 MB | **852 MB** | -8 MB |
| API, 10 connections, `UserViews` (req/s) | 2,309 | **2,685** | +16% |
| API, 50 connections, `Items?Recursive` (req/s) | 1,011 | **1,125** | +11% |
| API, 50 connections, `Latest` (req/s) | 687 | **773** | +13% |
| API, 50 connections, `UserViews` (req/s) | 2,295 | **2,526** | +10% |
| API, 1 connection (p50) | 1.4 to 2.1 ms | 1.4 to 2.0 ms | -1% to -3% |
| Direct Play, 1 stream | 177 MB/s | 182 MB/s | +3% |
| Transcoding, 1 session (× real time) | 13.9× | 13.8× | no change |
| Idle memory (indexed) | 10.7 MiB | 10.7 MiB | no change |
| Startup and warm restart | 0.5 s and 0.6 s | 0.6 s and 0.6 s | no change |

The gain is **modest and concentrated in the API under concurrency**: the average of the routes with 10 and 50
connections is about +7%, but several routes stay within the noise between the two runs (`Items/{id}` and
`Shows/Seasons` with 50 connections vary less than 1%, with noise of up to 10%). Transcoding does not change, because
`ffmpeg` does the work, and neither do memory and single-connection latency. The peak memory measured by the container
during the initial scan (cgroup) fluctuated between runs of the optimized image (204 and 319 MiB, vs 53 and 57 MiB), but
the process's resident memory was the same for both images (about 12 MiB after the scan); the container's number
includes the file cache and the `ffprobe` processes. The cost is a slower build.

## Why Rustyfin does better

- **Memory and image:** a single Rust binary, with no garbage collection and no .NET stack.
- **API:** simple SQLite queries, with no service layer between the route and the database. The difference grows with
  concurrency.
- **Direct Play:** reads in 256 KB blocks without copying the file into memory.
- **Scan:** each folder is listed only once, and the content hash, which costs a full read, is only computed when it
  decides something.

## Methodology

- **Machine:** i7-11800H (8 cores, 16 threads), 32 GB of RAM, Docker Desktop with WSL2 (16 CPUs and 15.5 GiB visible).
- **One system at a time**, each in a container with the same limits: **roomy** (`--cpus 4 --memory 4g`) and
  **constrained** (`--cpus 1 --memory 512m`). A fresh data volume for each start.
- **Same library**, mounted read-only: 18 real videos (~30 GB, 8 movies and 1 show) and, for scale, 1,000 and 3,000
  2-second clips (copies of the same file) in a single folder.
- **No online metadata** on either (compares the engine, not the network). On Jellyfin: no internet providers, no
  real-time monitor, no chapter images and no trickplay. On Rustyfin: no folder watcher.
- **Warm file cache** inside Docker's VM before each system (the start and end of each video, and the movie used in the
  streaming tests), so the first one to run does not pay for cold reads from the Windows disk.
- **Repetitions:** 4 runs, discarding the first, and the median of the remaining 3 (API and streaming); 3 runs for
  transcoding.
- **Transcoding:** the client profile limits the bitrate to 700 kbps (below the file, which has ~1 Mbps) so both
  **re-encode** the H.264 video to HLS in one quality. Without that, Jellyfin just copies the video, which is not the
  same work. Each session downloads 36 s of video (the real duration of the segments, added up from `#EXTINF`: 6 s on
  Rustyfin and 3 s on Jellyfin); the "speed" is those 36 s divided by the total time. Jellyfin uses its own
  `jellyfin-ffmpeg`; Rustyfin uses the Debian image's `ffmpeg`.
- **Stability:** 5 minutes of mixed load (2 file readers, browsing through the API and a transcode on repeat). Memory is
  measured **at idle, before and after**, because during the load `docker stats` adds up the `ffmpeg` processes.
- **Scan:** the time counts from the scan request until the expected number of items shows up in the API (and until the
  task finishes).

## Caveats

- **One machine, one full run.** There is variation between runs: in other runs Rustyfin's Direct Play was between 132
  and 195 MB/s and Jellyfin's between 57 and 95 MB/s.
- **Different runs per system.** Rustyfin was measured in full on v0.17.4 (only the warm restart was redone on v0.17.5,
  after the `SIGTERM` fix); Jellyfin, which did not change, was measured on the same day in earlier runs (and its
  transcoding scenario was redone after the measurement fix).
- **Constrained profile:** does not measure scale (1,000 and 3,000 clips), transcoding with 2 and 4 sessions or
  stability. With 1 CPU and 512 MB, transcoding hits the memory limit on both.
- "RAM" is the container's cgroup (`docker stats`), which includes child processes such as `ffmpeg`.
- "Warm restart" is the full `docker restart` until the API answers, that is, it includes the time Docker takes to end
  the process.
- Jellyfin did not finish scanning 3,000 clips within 15 minutes (the test's limit); the real number is higher.
- Jellyfin uses its own `jellyfin-ffmpeg` and 3 s segments; Rustyfin uses the Debian image's `ffmpeg` and 6 s segments.
  Speed is measured over the same amount of video, not the same number of segments.
- **Hardware acceleration** is not part of this comparison (Docker Desktop does not pass the GPU through); the
  measurements on a real Intel GPU are in [playback](playback.md#hardware-acceleration).
- **Not measured:** subtitles, HDR, comparable ABR (Jellyfin has a single quality in this profile), TMDB, libraries with
  lots of metadata and the real clients (Moonfin, Swiftfin, Findroid).

## Full results

<details>
<summary>Tables for the roomy and constrained profiles</summary>

### Roomy profile

| Metric | Rustyfin | Jellyfin | Rustyfin's advantage |
|---|---|---|---|
| Docker image (MB) | 791 | 2,490 | 3.1× |
| Startup until it answers (s, fresh volume) | 0.6 | 6.0 | 10.8× |
| Warm restart (s) | 0.8 | 2.6 | 3.4× |
| Idle RAM, empty library (MiB) | 5 | 191 | 36.4× |
| Idle RAM, indexed library (MiB) | 11 | 391 | 34.8× |
| Idle CPU, indexed (%) | 0.0 | 0.5 |  |

**Library**

| Metric | Rustyfin | Jellyfin | Advantage |
|---|---|---|---|
| 1st scan of 18 real videos: visible in the API (s) | 1.0 | 38.5 | 39.6× |
| 1st scan: completed (s) | 3.0 | 57.7 | 19.1× |
| Peak RAM during the scan (MiB) | 203 | 462 | 2.3× |
| Rescan without changes (s) | 0.14 | 6.07 | 42.4× |
| Scan of 1000 clips (s) | 14.7 | 412.7 | 28.1× |
|   peak RAM with 1000 clips (MiB) | 57 | 289 | 5.1× |
|   list 50 items with 1000 clips (ms, p50) | 3.5 | 31.0 | 8.8× |
| Scan of 3000 clips (s) | 45.7 | did not finish within the test's limit |  |
|   peak RAM with 3000 clips (MiB) | 70 | 352 | 5.0× |
|   list 50 items with 3000 clips (ms, p50) | 7.1 | — |  |
| New file shows up (s, with 1000 clips) | 0.8 | 3.9 | 5.0× |

**API (p50 in ms and requests per second; median of 3 runs)**

| Route | Connections | Rustyfin p50 | Jellyfin p50 | Rustyfin req/s | Jellyfin req/s |
|---|---|---|---|---|---|
| `UserViews` | 1 | 1.5 | 17.1 | 316 | 45 |
| `Items?Recursive` | 1 | 2.1 | 29.3 | 232 | 38 |
| `Items/{id}` | 1 | 1.4 | 31.8 | 284 | 30 |
| `Latest` | 1 | 2.0 | 17.1 | 212 | 45 |
| `Shows/Seasons` | 1 | 1.6 | 12.1 | 277 | 56 |
| `UserViews` | 10 | 3.2 | 46.1 | 2,828 | 193 |
| `Items?Recursive` | 10 | 5.0 | 55.1 | 1,480 | 171 |
| `Items/{id}` | 10 | 3.1 | 114.2 | 2,472 | 81 |
| `Latest` | 10 | 5.7 | 46.0 | 1,202 | 208 |
| `Shows/Seasons` | 10 | 3.2 | 35.0 | 2,475 | 257 |
| `UserViews` | 50 | 7.0 | 242.2 | 2,741 | 196 |
| `Items?Recursive` | 50 | 28.8 | 293.0 | 1,120 | 164 |
| `Items/{id}` | 50 | 6.5 | 840.6 | 2,353 | 54 |
| `Latest` | 50 | 58.3 | 325.7 | 790 | 138 |
| `Shows/Seasons` | 50 | 7.7 | 232.6 | 2,344 | 198 |

**Direct Play**

| Metric | Rustyfin | Jellyfin | Advantage |
|---|---|---|---|
| Time to first byte (ms) | 4.8 | 13.7 | 2.9× |
| 1-stream throughput (MB/s) | 182 | 78 | 2.3× |
| 64 KB seek, p50 (ms) | 4.0 | 9.2 | 2.3× |
| 64 KB seek, p95 (ms) | 24.9 | 28.6 | 1.2× |
| 5 simultaneous streams, aggregate throughput (MB/s) | 261 | 200 | 1.3× |
| 10 simultaneous streams, aggregate throughput (MB/s) | 254 | 205 | 1.2× |
| 20 simultaneous streams, aggregate throughput (MB/s) | 224 | 206 | 1.1× |

**HLS transcoding (H.264, one quality; 36 s of video)**

| Sessions | System | OK | 1st segment (s) | Speed per session (× real time) | Max CPU (%) | Max RAM (MiB) |
|---|---|---|---|---|---|---|
| 1 | Rustyfin | 1/1 | 0.6 | 13.98 | 363 | 256 |
| 1 | Jellyfin | 1/1 | 0.7 | 12.17 | 389 | 665 |
| 2 | Rustyfin | 2/2 | 1.7 | 4.63 | 398 | 486 |
| 2 | Jellyfin | 2/2 | 1.9 | 3.24 | 405 | 952 |
| 4 | Rustyfin | 4/4 | 5.1 | 1.27 | 406 | 950 |
| 4 | Jellyfin | 4/4 | 4.9 | 1.27 | 404 | 1,507 |
| 1 (ABR, 2 qualities) | Rustyfin | 1/1 | 0.7 | 14.28 | 336 | 257 |

**Stability (Rustyfin, 5 min of mixed load)**: idle RAM 28 → 27 MiB (peak during the load 266), 1378 API requests,
0 errors.

**Stability (Jellyfin, 5 min of mixed load)**: idle RAM 398 → 392 MiB (peak during the load 1,666), 450 API requests,
0 errors.

### Constrained profile

| Metric | Rustyfin | Jellyfin | Rustyfin's advantage |
|---|---|---|---|
| Docker image (MB) | 791 | 2,490 | 3.1× |
| Startup until it answers (s, fresh volume) | 0.5 | 3.9 | 7.6× |
| Warm restart (s) | 0.6 | 6.2 | 10.1× |
| Idle RAM, empty library (MiB) | 5 | 180 | 37.7× |
| Idle RAM, indexed library (MiB) | 9 | 374 | 41.1× |
| Idle CPU, indexed (%) | 0.0 | 0.4 |  |

**Library**

| Metric | Rustyfin | Jellyfin | Advantage |
|---|---|---|---|
| 1st scan of 18 real videos: visible in the API (s) | 2.7 | 37.8 | 13.9× |
| 1st scan: completed (s) | 3.0 | 56.0 | 18.5× |
| Peak RAM during the scan (MiB) | 121 | 444 | 3.7× |
| Rescan without changes (s) | 0.11 | 7.53 | 65.7× |

**API (p50 in ms and requests per second; median of 3 runs)**

| Route | Connections | Rustyfin p50 | Jellyfin p50 | Rustyfin req/s | Jellyfin req/s |
|---|---|---|---|---|---|
| `UserViews` | 1 | 1.5 | 17.1 | 223 | 44 |
| `Items?Recursive` | 1 | 2.1 | 29.1 | 181 | 38 |
| `Items/{id}` | 1 | 1.4 | 38.8 | 220 | 28 |
| `Latest` | 1 | 2.0 | 29.1 | 187 | 41 |
| `Shows/Seasons` | 1 | 1.5 | 17.6 | 222 | 47 |
| `UserViews` | 10 | 3.2 | 135.3 | 1,928 | 70 |
| `Items?Recursive` | 10 | 6.6 | 151.2 | 753 | 63 |
| `Items/{id}` | 10 | 3.2 | 211.0 | 2,055 | 45 |
| `Latest` | 10 | 6.6 | 121.4 | 614 | 77 |
| `Shows/Seasons` | 10 | 3.5 | 100.2 | 1,398 | 97 |
| `UserViews` | 50 | 13.1 | 678.6 | 2,139 | 73 |
| `Items?Recursive` | 50 | 68.4 | 749.9 | 767 | 67 |
| `Items/{id}` | 50 | 10.6 | 997.7 | 2,175 | 49 |
| `Latest` | 50 | 85.3 | 609.3 | 604 | 81 |
| `Shows/Seasons` | 50 | 15.6 | 478.9 | 1,252 | 103 |

**Direct Play**

| Metric | Rustyfin | Jellyfin | Advantage |
|---|---|---|---|
| Time to first byte (ms) | 11.8 | 12.1 | 1.0× |
| 1-stream throughput (MB/s) | 182 | 91 | 2.0× |
| 64 KB seek, p50 (ms) | 4.1 | 9.6 | 2.3× |
| 64 KB seek, p95 (ms) | 27.5 | 30.7 | 1.1× |
| 5 simultaneous streams, aggregate throughput (MB/s) | 255 | 206 | 1.2× |
| 10 simultaneous streams, aggregate throughput (MB/s) | 260 | 202 | 1.3× |
| 20 simultaneous streams, aggregate throughput (MB/s) | 221 | 194 | 1.1× |

**HLS transcoding (H.264, one quality; 36 s of video)**

| Sessions | System | OK | 1st segment (s) | Speed per session (× real time) | Max CPU (%) | Max RAM (MiB) |
|---|---|---|---|---|---|---|
| 1 | Rustyfin | 1/1 | 2.1 | 3.31 | 100 | 253 |
| 1 | Jellyfin | 1/1 | 2.2 | 2.60 | 100 | 510 |
| 1 (ABR, 2 qualities) | Rustyfin | 1/1 | 1.9 | 3.53 | 100 | 254 |

</details>
