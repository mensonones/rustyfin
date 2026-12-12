# Guide for an LLM: find and recommend Rustyfin's run profile

> 🇧🇷 [Leia em português](../guia-llm.md)

This guide is for an **AI assistant** (Claude, Codex or another) helping a person decide **how to run Rustyfin on their
machine**: Docker or native, with or without a GPU. Follow the steps in order. The decision must come from **a real
measurement**, not from assumptions.

> Read [choosing a profile](choosing-a-profile.md) first: it explains the four profiles and includes a measured example.

## 0. Rules

1. **Measure before recommending.** If you cannot run commands, ask the person to run the script and paste the JSON.
   Never make up numbers or claim a GPU works without the test.
2. **Ask for permission** before downloading any file (for example `ffmpeg` for Windows) and state its name, source and
   size. Download it to a temporary folder, never into the repository, and delete it afterwards.
3. **The script does not change the machine.** It only writes to the system's temporary folder (`rustyfin-perfil`).
   Changing Rustyfin's configuration (`.env`, compose, variables) is a later step, done only with the person's approval.
4. **Say what was not measured.** "Unavailable" profiles carry a reason in the JSON: pass it on, without hiding it.
5. Do not send the JSON to external services. It contains the person's CPU and GPU model.

## 1. Gather the context (a single question, if anything is missing)

Find out, by looking at the machine or asking: **operating system** (Windows, Linux, macOS), **whether Docker is
installed**, **which GPU** (Intel, AMD, NVIDIA or none) and **what the server is for** (just watching, or several devices
at once). The script detects almost everything on its own; the last question is for the wording of the answer.

## 2. Prepare and run

Prerequisites: Python 3.8+. For Docker, the Rustyfin image must exist (`docker compose build`). The native profiles need
an `ffmpeg`: on Linux and macOS the one on the `PATH` works; **on Windows**, a `win64-gpl` build from the `FFmpeg-Builds`
project with `h264_qsv` (ask for permission to download it, ~150 MB).

```bash
# at the repository root
python tools/perfil/escolher_perfil.py --json --out result.json
# Windows, with the downloaded ffmpeg:
python tools/perfil/escolher_perfil.py --ffmpeg-dir <ffmpeg-folder>\bin --json --out result.json
```

It takes about two minutes. Useful options: `--docker-cpus 2` (simulates a NAS), `--sem-docker` (skip Docker),
`--sem-nativo` (skip native), `--image <name>`, `--duracao <s>` (duration). If Docker is `Docker Desktop`, know
beforehand that it **does not pass the Intel GPU through** (Windows and macOS).

## 3. Read the JSON

The JSON keys are in Portuguese; their meaning is on the right.

```text
ambiente.so, .cpu, .nucleos, .memoria_gib, .placas_de_video[]   the machine (OS, CPU, cores, memory GiB, video cards)
ambiente.docker.disponivel / .desktop / .cpus                   Docker (available / Desktop / CPUs)
perfis.<name>.disponivel                                        true if it was measured
perfis.<name>.motivo                                            why not (when disponivel = false)
perfis.<name>.x_tempo_real          speed as a multiple of real time (median)
perfis.<name>.nucleos_ocupados      CPU spent by ffmpeg, in cores
perfis.<name>.cpu_pct_do_sistema    the same, as % of the machine
perfis.<name>.sessoes_simultaneas_estimadas   theoretical ceiling of simultaneous sessions (integer part of the speed)
perfis.<name>.variacao_pct          best vs worst run
recomendacao.perfil                 one of the profiles above, or null
recomendacao.motivo, .como_aplicar, .alternativa_sem_gpu   reason, how to apply, alternative without a GPU
notas[]                             warnings (for example, Rustyfin image missing)
```

`<name>` is one of: `docker-cpu`, `docker-gpu`, `docker-nvidia`, `nativo-cpu`, `nativo-gpu`, `nativo-nvidia`. The NVIDIA
ones only show up if the script finds an NVIDIA card.

## 4. Check the quality of the measurement

- `variacao_pct` above **15%** on any profile: the machine was busy. Ask the person to close whatever is heavy and run it
  again before concluding.
- `recomendacao.perfil` equal to `null`: nothing could be measured. Read each `motivo` and fix the first one (usually the
  Docker image or `ffmpeg` is missing).
- If `nativo-cpu` is much faster than `docker-cpu` (more than 10%), Docker probably has few CPUs (check
  `ambiente.docker.cpus`) or a slow disk; say so.

## 5. How the recommendation is decided

The script applies these rules; you should reproduce them to explain the result:

1. The **GPU wins** if it is at least **10% faster** than the best CPU profile, **or** if it reaches at least **85% of
   the speed** using **half the cores or fewer**.
2. Among CPU profiles, **Docker wins** when it reaches **90% or more** of native speed (it is simpler to install and
   maintain).
3. With no GPU measured, the fastest CPU profile wins, with rule 2.

Cases you should recognize:

| Measured situation | Answer |
|---|---|
| Windows, Intel GPU, `nativo-gpu` available and faster | Run **natively on Windows** with Quick Sync. Docker Desktop does not use the Intel GPU |
| Linux, Intel or AMD GPU, `docker-gpu` available | Docker with `tools/gpu-setup.sh`. Mention that VAAPI on Linux has not yet been validated on a real GPU by the project |
| `docker-gpu` unavailable on Linux | See `motivo`: no `/dev/dri` or no permission. `docker compose exec rustyfin sh /app/gpu-check.sh` diagnoses it |
| NVIDIA only, or no GPU | Usually `docker-cpu`: with NVIDIA the server decodes on the CPU and only encodes on the GPU, so the gain tends to be small. Use the `docker-nvidia` or `nativo-nvidia` measurement to confirm; if NVIDIA wins, say that the server has no full pipeline for it |
| `docker-cpu` ≈ `nativo-cpu` | Docker. Quote the measured difference |
| Little CPU (NAS) | Run with `--docker-cpus <n>` and show `sessoes_simultaneas_estimadas` |

## 6. Answer

Use this short format, filled in with the **numbers from the JSON**:

```text
I recommend: <profile>.

Measured on your machine (<cpu>, <gpu>), 1080p H.264 scaled down to 720p:
- <profile A>: <x>× real time, <n> CPU cores
- <profile B>: ...
- unavailable: <profile> (<reason>)

Why: <recomendacao.motivo, in one sentence>.
How to apply: <steps from choosing-a-profile.md for that profile>.
Caveats: tested with a synthetic video and one session; <what was not measured>.
```

Then offer to apply it (with the person's approval) and **check the result**: Rustyfin's log should show
`Hardware acceleration active: <encoder>` for GPU profiles, or `encoder libx264` for CPU ones.

## 7. What this test does not cover

One transcode at a time and one kind of video (1080p H.264). AV1 videos, burned-in image subtitles and HDR leave part of
the work on the CPU even with a GPU, and the gain drops; several simultaneous sessions also depend on the server's limit
(`RUSTYFIN_MAX_TRANSCODES`). For the server's full performance use [`tools/bench/`](../../tools/bench/README.md) and, to
validate the GPU end to end, [`tools/gpu_test/`](../../tools/gpu_test/README.md). To decide whether to run Rustyfin
instead of Jellyfin, see [migrating from Jellyfin](migrating-from-jellyfin.md).
