# Playback

> 🇧🇷 [Leia em português](../reproducao.md)

When an app is about to play an item, it sends the server its `DeviceProfile` (containers, codecs and bitrate limit the
device accepts) in `POST /Items/{id}/PlaybackInfo`. Rustyfin compares the profile with the file and picks the cheapest
way to deliver it.

## The three modes

| Mode | When | Cost |
|---|---|---|
| **Direct Play** | The device accepts the container, video and audio as they are and the bitrate fits the limit | None: the file is served with HTTP `Range` |
| **Remux** | The video is accepted, but the audio or the container is not (e.g. HEVC + DTS) | Low: the video is **copied** and only the audio/container change |
| **Transcode** | The video codec is not accepted or the file's bitrate exceeds the client's limit | High: the video is re-encoded to H.264 |

Without `ffmpeg`, the server stays in Direct Play only. The simultaneous transcode limit is `RUSTYFIN_MAX_TRANSCODES`
(extra ones get a 503); with no value, the server derives it from the hardware (see
[hardware acceleration](#hardware-acceleration)).

Besides codecs, the server honors the device's `CodecProfiles`: bit depth, level, profile, HDR and audio channels (not
width and height yet, since transcoding does not scale). When remuxing to MPEG-TS, only H.264, HEVC or MPEG-2 video and
AAC, AC3, E-AC3 or MP3 audio are copied. Converted audio is stereo AAC, or up to 5.1 when the app declares
`MaxAudioChannels` above 2.

## Direct Play

- Answers `Range` with `206`, handles invalid ranges with `416` and reports `Accept-Ranges`, `Content-Range`,
  `Last-Modified` and `ETag`. Reads happen in 256 KB blocks, without loading the file into memory.
- MP4, M4V and MOV files are reported to the client as the `mov` container, as Jellyfin does. The Samsung TV player only
  reads these files in chunks (index at the end of the file, several connections) when the URL ends in `.mov`.

## HLS

When the client's profile asks for HLS, delivery goes `master.m3u8` → `main.m3u8` → 6-second segments.

- **MPEG-TS** by default; **fMP4** when the profile asks for MP4 with the HLS protocol.
- **Full transcode:** the playlist is **VOD**, with every segment listed from the start, and segments are produced on
  demand. When seeking forward or back to a point `ffmpeg` will not reach, it is restarted exactly at the requested
  segment. An idle session that was closed is recreated when a segment is requested.
- **Remux:** since the cuts depend on the file's keyframes, the playlist grows as `ffmpeg` produces it, and seeking is
  limited to the part already produced.
- **ABR:** when HLS re-encodes a video 360 pixels tall or more and there are 2 Mbps or more for the video, the player
  gets two qualities (original and half the height) to adapt the bitrate. Both come out of a single process.
- Idle HLS sessions are closed after 90 seconds and deleted. The server confirms process exit before reusing its slot or folder. A renamed folder is deleted in the background. If renaming fails, the folder is preserved and a new EVENT session at that path is rejected until it can be cleaned. A new playlist request can retry an initial EVENT failure once, only if no playlist was produced.

## Progressive stream

Profiles that do not use HLS get a progressive stream (MKV, fragmented MP4 or TS) through a pipe. The process dies along
with the client's connection. Each attempt has up to 20 s to produce initial output before HTTP 200. A hardware encoder buffers up to 16 KiB of initial output to detect failure even after writing container headers. If it fails and process exit is confirmed, the server tries `libx264` once with the same slot and parameters. Remux never becomes a transcode.

After bytes have been sent, the encoder cannot be switched within the same HTTP body: a failure interrupts the stream and the client needs a new request. There is no timeout during normal playback.

## Subtitles

| Source | How it is delivered |
|---|---|
| `.srt` file next to the video (`Movie.srt` or `Movie.pt-BR.srt`) | External track, detected during the scan. `Movie.pt-BR.srt` (also `.pt`, `.por`, `.pob`) takes priority and is announced as Portuguese |
| Embedded text (SRT, ASS, mov_text, WebVTT) | Extracted by `ffmpeg` on demand as SRT, VTT or ASS and cached; announced as `External` |
| Embedded image (PGS, DVD) | **Burned into the video** when selected, which forces a transcode |
| Embedded ASS/SSA (full styling) | **Burned into video** only when the client requests `SubtitleProfiles.Method=Encode` and FFmpeg provides the libass `subtitles` filter |

The subtitle route is `/Videos/{id}/{source}/Subtitles/{n}/Stream.{srt|vtt|ass}`. Forced tracks and each track's title
are reported to the apps.

Styled ASS/SSA is opt-in and requires video decode, filter, and encode. It preserves the
styling and fonts available to libass, restores the original timeline after a seek, and validates
the subtitle track against the authorized item. Without libass, the server does not advertise
`DeliveryMethod=Encode` for ASS/SSA; external delivery remains available. The Android bundled
FFmpeg does not currently include libass; its build and validation remain a separate step.
The initial implementation is for embedded ASS/SSA, not ASS sidecars.

Experimental probe: `python tools/ci/smoke-ass-burn.py` creates synthetic tracks and checks
styled pixels after seeking in a filename that needs filter escaping. Run Rust tests and
validate real HLS in Docker before releasing.

### pt-BR subtitles from OpenSubtitles

Optional and off by default. With an [OpenSubtitles](https://www.opensubtitles.com/consumers) key (create a *consumer*),
the server downloads **Brazilian Portuguese** subtitles on its own for movies and episodes that have none yet. Set it
up in **Settings → pt-BR subtitles (OpenSubtitles)** in the panel: the key and, optionally, the account username and
password (the account quota is larger than the anonymous one, per IP). It also works in the Android app. The
environment variables still apply when the panel is blank:

```env
RUSTYFIN_OPENSUBTITLES_API_KEY=your-key
RUSTYFIN_OPENSUBTITLES_USERNAME=user
RUSTYFIN_OPENSUBTITLES_PASSWORD=password
```

- **When:** after each scan, up to 25 items at a time, from the most recently added to the oldest.
- **Skipped:** titles with an embedded Portuguese subtitle (forced ones don't count) and titles with any `.srt` next to
  the video. A `Movie.srt` without a language in the name counts as an existing subtitle.
- **How it picks:** it searches by TMDB ID (movie, or show + season + episode) and by the file hash, and prefers the
  subtitle made for the same file, then one without descriptions for the hearing impaired, then the most downloaded.
  Without a TMDB ID, it only accepts a subtitle with a matching hash. Automatic translations (machine or AI) and
  foreign-parts-only subtitles are discarded.
- **Where it saves:** to `Movie.pt-BR.srt`, next to the video. If the folder is read-only (a `:ro` Docker mount), the
  subtitle goes to `cache/legendas/` and stays linked to the title. An existing subtitle is never replaced.
- **Quota:** OpenSubtitles limits downloads per day. When the quota runs out, the server stops until midnight (UTC),
  when it is renewed. Titles without a result are searched again after 7 days.
- **Sync:** without a matching hash, the subtitle may be early or late. Adjust it in
  [Fixing an SRT track](#fixing-an-srt-track).
- **Privacy:** only the TMDB IDs, season, episode and file hash are sent.

### Manual search from the apps

With the same key, administrators can search for and pick a subtitle in the app itself (in Moonfin, **Subtitles →
Download**), in any language. Each pick becomes one more external track, kept in `cache/legendas/manuais/`: nothing in
the media folders is changed. With no result by TMDB ID and hash, the title is searched by name. The search sends the
language and the same data as the automatic download; in that second case, the title name too.

### Fixing an SRT track

In **Diagnostics → Adjust SRT subtitle**, search for the title and select an external or embedded SRT track. In
**Fixed delay**, use a positive value to delay the track and a negative one to bring it forward. In **Progressive
drift**, enter when two lines start in the original subtitle and in the video. Check the preview at both points and
save.

The adjustment is stored in SQLite per item and track, and applies to every user. Reopen playback in the app to fetch the
updated track. **Remove adjustment** goes back to serving the original timing. Rustyfin leaves the file untouched and
ignores the adjustment if the source's fingerprint changes. The editor accepts UTF-8 SRT up to 2 MiB. The video preview
depends on the browser supporting the original file.

## Hardware acceleration

Transcoding uses `libx264` (CPU) by default. With an **Intel GPU** (Quick Sync) or an **AMD** one, Rustyfin uses the GPU
to decode and encode, which frees the CPU and serves more sessions at once.

The default encoder is `auto`: at startup the server looks for the GPU, encodes a test frame and, if that works, uses it;
otherwise it stays on the CPU (`libx264`), without errors. The log shows the decision (for example
`Hardware acceleration active: h264_qsv (decodes and encodes on the GPU)`), and the panel shows the encoder in use.

| Where Rustyfin runs | Encoder picked by `auto` | What is needed |
|---|---|---|
| **Linux or Docker on Linux** | `h264_vaapi` | GPU passed through to the container (see below); the image already ships the Intel drivers |
| **Windows (native, no Docker)** | `h264_qsv` (Quick Sync, through D3D11) | an `ffmpeg` with QSV in `RUSTYFIN_FFMPEG` and `ffprobe` next to it |
| **Docker Desktop on Windows or WSL2** | `libx264` | nothing: Docker Desktop does not pass the Intel GPU through (Jellyfin cannot either) |

**How to turn it on in Docker (Linux):** run this once, in the project folder:

```bash
sh tools/gpu-setup.sh
docker compose up -d
```

The script detects the GPU (`/dev/dri/renderD*`), finds the group that owns it and writes `RENDER_GID` and `COMPOSE_FILE`
to `.env`, with [`docker-compose.gpu.yml`](../../docker-compose.gpu.yml), which passes `/dev/dri` through to the container
and adds that group (`group_add`). It can be run again safely. Then look for the `Hardware acceleration active` line in
the log. To check the GPU inside the container:
`docker compose exec rustyfin vainfo --display drm --device /dev/dri/renderD128`. The image ships the Intel drivers
(`iHD` for Gen9 onwards and Arc, `i965` for older ones).

If the GPU exists but the container has no permission (the `group_add` is missing), the log warns you and says which
group to add, and the server carries on in software.

**Diagnostics:** `docker compose exec rustyfin sh /app/gpu-check.sh` tests the device, the permission, `vainfo`,
encoding and decoding on the GPU, measures the speed against `libx264` and prints a summary to paste into an issue. It
changes nothing.

**Session limit:** with `RUSTYFIN_MAX_TRANSCODES` unset, the server chooses how many simultaneous transcodes to accept
from the hardware: 4 with a GPU, otherwise half the CPUs (from 2 to 8). The value in use shows up in the log and the
panel.

**How it works:** with 8-bit H.264 or 8/10-bit HEVC (4:2:0) video, the GPU decodes, converts the format and encodes
without the frames going through the CPU. Burned-in subtitles, HDR to SDR and ABR need the frames on the CPU: in those
cases, and for codecs the GPU does not decode (10-bit H.264, VP9, AV1...), ffmpeg decodes and filters on the CPU and only
then sends the frames to the GPU for encoding. Copied video (remux) never uses the GPU. At startup the server tests
decoding with a sample video; if it fails, the GPU only encodes.

**If the GPU fails mid-playback:** when ffmpeg with the GPU exits with an error in an HLS session, the server redoes the
session in software (`libx264`) at the same point, logs a warning and the player gets the segment without noticing (it
just takes a little longer). In progressive streaming, automatic fallback is available only at startup, before bytes are sent (see above).

**Options:** `RUSTYFIN_VIDEO_ENCODER=h264_vaapi` forces VAAPI, and `h264_qsv` uses Quick Sync (on Linux, VAAPI is the
simplest path, with the same result on an Intel GPU). If the chosen encoder does not work, the server logs the reason and
falls back to `libx264`. `RUSTYFIN_HWACCEL_DECODE=false` keeps decoding on the CPU, and `RUSTYFIN_HWACCEL_DEVICE` picks
another device. NVIDIA (`h264_nvenc`) can be used through the same encoder mechanism, but it is not the focus and is not
tested.

**Measured result** (Intel UHD Tiger Lake, native Rustyfin on Windows, 3 minutes of a 1080p movie scaled down to
700 kbps):

| Mode | Speed | System CPU |
|---|---|---|
| `libx264` | ≈ 7× real time | ≈ 85% |
| Quick Sync, encoding only on the GPU | ≈ 6.7× | ≈ 52% |
| Quick Sync, decoding and encoding on the GPU | ≈ 11.5× | ≈ 21% |

### Windows

- **Docker Desktop (WSL2):** the Intel GPU is not passed through to the container (only `/dev/dxg`, which serves
  NVIDIA). Rustyfin detects this, warns in the log and transcodes in software. Jellyfin has the same limitation.
- **NVIDIA on Docker Desktop:** `--gpus all` works with WSL 2
  ([documentation](https://docs.docker.com/desktop/features/gpu/), NVIDIA only). `h264_nvenc` runs inside the container,
  but without a gain: decoding stays on the CPU (measured 5.2× vs 5.1×).
- **Rustyfin natively on Windows:** Quick Sync works. You need an Intel GPU with an up-to-date driver, an `ffmpeg` with
  QSV (for example the `win64-gpl` builds from the `FFmpeg-Builds` project, used in the tests) with `ffprobe` in the same
  folder, and:

  ```powershell
  $env:RUSTYFIN_FFMPEG = "C:\ffmpeg\bin\ffmpeg.exe"
  $env:PATH = "C:\ffmpeg\bin;" + $env:PATH      # the scanner calls ffprobe through the PATH
  $env:RUSTYFIN_MEDIA_DIRS = "D:\Movies"
  .\rustyfin.exe
  ```

  The `auto` encoder picks `h264_qsv` and the log shows `Hardware acceleration active: h264_qsv`. The device comes from
  D3D11 (`vendor_id=0x8086`), so on laptops with both Intel and NVIDIA GPUs, Quick Sync uses the Intel one.

**What was tested on a real Intel GPU** (`tools/gpu_test/gpu_test.py` repeats all of this on your machine, see
[its README](../../tools/gpu_test/README.md)) (native Rustyfin on Windows, Quick Sync, synthetic 1080p videos): 8- and
10-bit H.264, 8- and 10-bit HEVC, HDR10 with conversion to SDR, VP9, exact 6 s HLS segments, seeking to any point, ABR
with two qualities, fMP4 segments, progressive stream, three simultaneous sessions (4.8× each using ~34% of the CPU, vs
2.5× each and ~97% with `libx264`) and the fallback to software with a failing GPU. 4K, AV1, interlaced video and a
burned-in image subtitle (PGS) were tested too:

| Source (1080p, except 4K) | `libx264` | Quick Sync | How the GPU works |
|---|---|---|---|
| 4K H.264 and HEVC | 2.3× | **3.1×** | decodes and encodes on the GPU |
| AV1 | **8.8×** | 4.4× | decodes on the CPU, encodes on the GPU (the GPU does not decode AV1 on this Gen12) |
| Interlaced H.264 | **12.9×** | 8.9× | decodes and encodes on the GPU |
| Burned-in PGS subtitle (H.264 / HEVC) | 3.3× / 4.0× | 3.1× / 4.1× | decodes on the CPU, filters on the CPU, encodes on the GPU |

The burned-in subtitle showed up in the video in both cases (the rectangle's region turned white, ~253 vs ~130 without
the subtitle). In the cases where the CPU decodes, Quick Sync does not gain speed on a strong CPU (here, 16 threads); the
gain is in saving CPU (around half). The numbers are for a single session, not several at once.

> **Validation status:** Quick Sync was exercised on a real Intel GPU. VAAPI on Linux is covered by tests of the
> commands and fallbacks and has not been exercised on a real GPU yet. If you test on a Linux machine with an Intel or
> AMD GPU, run `docker compose exec rustyfin sh /app/gpu-check.sh` and report the summary in an issue.

## HDR

When re-encoding PQ or HLG HDR video, `ffmpeg` (with the `zscale` and `tonemap` filters) converts it to SDR BT.709. With
copied video, HDR is kept.

## Images

- Local or TMDB covers and backdrops; without them, a frame of the video, generated in the background after each scan.
- `maxWidth`, `maxHeight`, `quality`, and `format` (`webp`/`jpg`) resize and convert to **WebP** on demand (also auto-negotiated via `Accept: image/webp`), with a disk cache, `ETag`, `Vary: Accept`, and `304` responses.
- **Client cache:** images are sent with `Cache-Control: private, max-age=86400`. The app keeps each cover for a day
  without asking the server, which avoids repeating requests when scrolling a grid or going back to a screen, and then
  revalidates with the `ETag`. A cover replaced in the folder shows up within a day (or when the app's cache is cleared).

## Playback state

Progress, "watched", favorites and play count are stored **per user** through `Sessions/Playing`, `.../Progress` and
`.../Stopped`. An item counts as watched once it passes 90% of its duration.

## Audio and subtitle language

Each user can have **language preferences**, which the server applies when playback starts, telling the app the
`DefaultAudioStreamIndex` and `DefaultSubtitleStreamIndex` tracks (the app may ignore the hint if the user picks another
track). They are edited in the panel (`/admin` → **Users** → **Permissions**) or in the app itself, under **Settings →
Playback** (apps that write `UserConfiguration`: the Jellyfin app and clients based on it).

| Option | Effect |
|---|---|
| Audio language + turning off "play default audio track" | The first audio track in that language. With "play default audio track" on (Jellyfin's default), the language does not rule and the file's default track wins |
| Subtitles: **File default** | The server does not suggest anything; the file's default or forced track wins |
| Subtitles: **Smart** | Subtitles in the chosen language only when the audio that will play is in another language; with the audio already in that language, none |
| Subtitles: **Forced only** | Only the forced subtitle (lines in another language), preferably in the chosen language |
| Subtitles: **Always** | Always a subtitle, preferably the full one in the chosen language |
| Subtitles: **Never** | No subtitles |

Languages match by equivalence: `pt`, `pt-BR`, `por` and `pob` are the same, as are `ja` and `jpn`, `en` and `eng`.
Users who chose nothing get Japanese audio and Portuguese subtitles (Smart) in [anime](anime.md) libraries.

## Seek thumbnails (trickplay)

When dragging the progress bar, the Jellyfin apps show the scene at each position. Rustyfin generates these thumbnails on
its own: by default, **one every 10 seconds**, 320 pixels wide, in sheets of 10 x 10 thumbnails (JPEG), stored in
`<cache>/trickplay/<id>/<width>/`. Item details announce the actual width and interval in `Trickplay`;
sheets are served at `GET /Videos/{id}/Trickplay/{width}/{n}.jpg`.

Starting with v0.60.0, new generations can use a smaller profile (for instance, on a Linux NAS):

```sh
RUSTYFIN_TRICKPLAY_WIDTH=160
RUSTYFIN_TRICKPLAY_INTERVAL_SECS=30
RUSTYFIN_TRICKPLAY_MAX_BYTES=67108864
```

Configure these variables in the service environment (in Docker, in `.env`) and restart the server. Accepted
widths are 160 and 320 px and whole-second intervals range from 5 to 60. Invalid values fall back to their defaults.
A 160 px thumbnail has about a quarter of the pixels at the same aspect ratio; at 30 s, there are a third as
many thumbnails as at 10 s. Actual storage/CPU savings depend on the video and compression and have not been
measured on devices. Previously advertised sets remain valid with their original parameters; changing settings
does not trigger regeneration. Direct Play only mode prevents new generations even with these options.

- **In the background and without getting in the way of viewers:** after each scan, the server generates the pending
  titles **one at a time**, with a single ffmpeg thread (keyframes only, which is fast), and **waits while any transcode
  session is running**. Newest first. A two-hour movie takes from seconds to a few minutes, depending on the format.
- **They only show up when ready:** a title without sheets does not announce `Trickplay`, and the app shows no preview.
  Videos under two minutes get no thumbnails.
- **Always in sync with the file:** if the file is replaced (different size or duration), the sheets are deleted and
  redone; if it only moved folders, they are kept. Folders of titles that no longer exist are cleaned up.
- **Space:** about 3 to 8 MB per hour of video in the default profile, depending on content. The quota limits
  new generation without deleting existing sets. `RUSTYFIN_TRICKPLAY=0` turns generation off.
- A title where ffmpeg failed (or without video) stays without thumbnails until the file changes; the reason shows up in
  the log as seek thumbnails not generated.

## Chapters and skipping intro and credits

Rustyfin reads the file's chapters (MKV and MP4 with chapters) during the scan and returns them in the item details.
When a chapter's **name** indicates a part to skip, it becomes a segment in `GET /MediaSegments/{id}`, and the Jellyfin
apps that support segments (such as Android TV 0.18 and clients based on it) show the skip button:

| Segment | Recognized chapter names |
|---|---|
| `Intro` | `Intro`, `Opening`, `Abertura`, `OP`, `OP1`, `Main Title` |
| `Outro` | `Credits`, `Créditos`, `Ending`, `End Credits`, `Encerramento`, `Outro`, `ED`, `ED1`, `Closing` |
| `Recap` | `Recap`, `Previously`, `Anteriormente`, `Resumo` |
| `Preview` | `Preview`, `Next Time`, `Prévia`, `Teaser`, `Próximo` |

The name must match whole, or be followed only by a number (`Opening 1`): "Introduction to the Dragon" is not an intro.
Each segment runs from the start of the chapter to the start of the next one (or the end of the video), and consecutive
chapters of the same type (`ED1`, `ED2`) form a single one.

- **Files without named chapters** (most downloads) have no skip button. Detecting the repeated intro through the audio
  is the next step on the [roadmap](../../ROADMAP.md#-foco-em-reprodução-prioridades) (in Portuguese).
- On the first startup after updating, titles that were already indexed are inspected again, a single time, to read the
  chapters. You can edit an MKV's chapters with MKVToolNix, or add `[CHAPTER]` to an ffmpeg metadata file, and the next
  scan reflects the change once the file is modified.

## Audio and prepared versions

Subtitle adjustment only works after the file's hash has been computed in the background (right after the first scan it
is still pending and the panel tells you to try again).

In **Diagnostics → Recommended versions**, the server recommends a progressive MP4 after two reported sessions with the
same eligible configuration. The preparation uses the default audio track, H.264 and AAC. The default cache is 2 GiB,
adjustable with `RUSTYFIN_PREPARO_MAX_BYTES`. If a session reports activity, the preparation stops the conversion and
starts again when the server is idle. The original file is left untouched. Recommendations and running jobs are kept in
memory. The finished version is used for new compatible playbacks that start from the beginning.
