# Choosing a run profile

> 🇧🇷 [Leia em português](../escolher-perfil.md)

Rustyfin runs in six ways (the four main ones below plus two NVIDIA variants), and the difference between them is
**speed and CPU usage** when transcoding:

| Profile | What it is |
|---|---|
| `docker-cpu` | Docker container, transcoding on the CPU (`libx264`) |
| `docker-gpu` | Docker container with the GPU passed through (Linux, VAAPI) |
| `nativo-cpu` | The binary running natively on the system, on the CPU |
| `nativo-gpu` | The binary running natively on the system with the GPU (Windows: Quick Sync; Linux: VAAPI) |
| `docker-nvidia`, `nativo-nvidia` | With an NVIDIA GPU (NVENC): in Docker through `--gpus all`, or natively |

(`nativo` means native; the profile names are the ones the script prints.)

For playback without transcoding (Direct Play) the choice **changes nothing**: the server just hands over the file.

## The short answer

| Your machine | Recommended profile | Why |
|---|---|---|
| **Windows with an Intel GPU** | **`nativo-gpu`** (no Docker) | Docker Desktop does not pass the Intel GPU through to the container. Natively on Windows, Quick Sync works |
| **Linux with an Intel or AMD GPU** | `docker-gpu` | Docker passes `/dev/dri` through; `sh tools/gpu-setup.sh` turns it on. (Validated only at the command level, not yet on a real Linux GPU) |
| **No GPU, or NVIDIA only** | `docker-cpu` | Docker loses little to native (see below) and is much simpler. NVIDIA works in Docker, but does not speed things up today (see below) |
| **Only plays without transcoding** | `docker-cpu` | It does not matter; Docker is the easiest |

If your machine is different or you want numbers, **run the script** (below). It measures and recommends.

## Measured on a real machine

Windows 11 laptop, Intel Core i7-11800H (16 threads) with an Intel UHD GPU (and an NVIDIA RTX 3060, not used), Docker
Desktop. Test: 30 s of 1080p H.264 video scaled down to 720p at 4 Mbps, median of 3 runs
([full output](../../tools/perfil/exemplos/i7-11800h-uhd-windows.json)).

| Profile | Speed | CPU cores busy | Status |
|---|---|---|---|
| `docker-cpu` | 5.1× real time | 11.8 of 16 | works |
| `docker-gpu` | | | **unavailable**: Docker Desktop does not pass the Intel GPU through |
| `docker-nvidia` | 5.2× | 9.5 of 16 | works, no gain |
| `nativo-cpu` | 5.2× | 14.5 of 16 | works |
| **`nativo-gpu`** | **8.2×** | **0.6 of 16** | **the best** |

- **Quick Sync (native) is 1.6× faster and uses about 20 times less CPU.** It leaves the machine free for other things
  and serves more screens at once.
- **Docker vs native, on the CPU, is practically the same** (5.1× vs 5.2×): Docker costs about 3% in speed. That is why,
  without a GPU, it is worth staying on Docker.
- **NVIDIA in Docker:** the [Docker Desktop documentation](https://docs.docker.com/desktop/features/gpu/) only covers
  NVIDIA GPUs on Windows with WSL 2 (`--gpus all`), and **nothing about Intel GPUs**. Tested: `h264_nvenc` runs inside
  the container on this machine, but gives 5.2× (vs 5.1× on the CPU), because the server decodes and scales the video on
  the CPU and only encodes on the NVIDIA card. A full GPU pipeline (`-hwaccel cuda`, `scale_cuda`) was slower (3.7×)
  inside Docker Desktop, because of GPU virtualization in WSL 2. That is why NVIDIA does not pay off here, and the server
  has no dedicated pipeline for it.
- **On this machine, the right choice is running Rustyfin natively on Windows with Quick Sync**, not through Docker.

The GPU does not win at everything. With AV1 sources or burned-in image subtitles, decoding or the filter stays on the
CPU and the speed gain disappears on a strong CPU (the CPU savings remain). See the table in
[playback](playback.md#windows). The script measures the most common case, 1080p H.264.

## How to measure on your machine

You need Python 3.8+ and, for Docker, the Rustyfin image (`docker compose build`). For the native profiles, an `ffmpeg`
(on Windows, a `win64-gpl` build from the `FFmpeg-Builds` project, with `h264_qsv`).

```bash
# Linux or macOS (uses the ffmpeg on the PATH and Docker)
python tools/perfil/escolher_perfil.py

# Windows (point to the ffmpeg.exe folder)
python tools/perfil/escolher_perfil.py --ffmpeg-dir C:\ffmpeg\bin

# Simulates a NAS: limits the container to 2 CPUs
python tools/perfil/escolher_perfil.py --docker-cpus 2

# JSON only, for a script or an LLM to read (see the LLM guide)
python tools/perfil/escolher_perfil.py --json --out result.json
```

What it does, without changing anything on your system: it generates a test video in a temporary folder, measures every
profile the machine allows (one warm-up run and three measured runs, as a median) and prints the table and the
recommendation. It takes about two minutes. Docker and GPUs that do not exist show up as "unavailable", with the reason.
The script's output is in Portuguese; the fields are explained below.

How to read the output:

| Field | Meaning |
|---|---|
| Speed (`x_tempo_real`) | How many seconds of video come out per second of wall-clock time. 5× is five times faster than real time |
| Busy cores | CPU spent by `ffmpeg` (sum of all cores). The lower, the more is left for everything else |
| Variation | Difference between the best and the worst run. Above 15%, the machine was busy: run it again |

## How to apply the chosen profile

- **`docker-cpu`:** [getting started](getting-started.md). No extra configuration.
- **`docker-gpu` (Linux):** `sh tools/gpu-setup.sh` and `docker compose up -d`. Details in
  [hardware acceleration](playback.md#hardware-acceleration).
- **`nativo-gpu` or `nativo-cpu`:** [native install](native-install.md), with service installers for Windows, Linux and
  macOS. On Windows: [playback → Windows](playback.md#windows). In short: build with `cargo build --release`, point
  `RUSTYFIN_FFMPEG` at `ffmpeg.exe` and run the binary. The `auto` encoder picks Quick Sync. Check the log for the line
  `Hardware acceleration active: h264_qsv`.

## Limits of this measurement

- It is **one synthetic video**, 1080p H.264, one transcode at a time. Multiple sessions, HEVC, AV1 and burned-in
  subtitles behave differently; full performance numbers are in [performance](performance.md).
- The CPU measured is the `ffmpeg` process's. Work the GPU driver does outside it is not counted; that is why system
  usage in a full test (about 21%) is higher than the 0.6 cores above.
- NVIDIA: the script measures `docker-nvidia` and `nativo-nvidia` when it finds an NVIDIA card, but the server only has
  a full GPU pipeline for Intel and AMD (decoding and encoding on the GPU). With NVIDIA, decoding stays on the CPU.
- How many sessions the server accepts at once is a separate limit (`RUSTYFIN_MAX_TRANSCODES`, default 4 with a GPU and
  half the CPUs without one).

Want an LLM to do this for you? Hand it the [LLM guide](llm-guide.md).
