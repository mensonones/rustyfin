# Migrating from Jellyfin

> 🇧🇷 [Leia em português](../migrando-do-jellyfin.md)

Rustyfin speaks the same API the Jellyfin apps use, so **your apps stay the same**. What changes is the server: a single
binary that starts in under a second and uses about 10 MB of memory, instead of ~400 MB.

This page tells you, without embellishment, **what you gain, what you lose and how to switch**, so you can decide with
your eyes open. The numbers come from the [performance comparison](performance.md).

## Is it worth switching?

### Switch if you...

- use Jellyfin only to **watch movies and shows** on your network, with Moonfin, Swiftfin or Findroid;
- run on a **mini PC, NAS, small VM or memory-constrained container** and want the server to be "invisible";
- want to **restart and update without waiting** (0.8 s vs 2.6 s warm) and **scan the library fast** (30 GB in 3 s vs
  58 s; 1,000 files in one folder in 15 s vs 413 s);
- have an **Intel GPU** and want hardware transcoding without configuring anything beyond running a script.

### Stay on Jellyfin if you...

- depend on **plugins** (Trakt, Intro Skipper, OpenSubtitles etc.): Rustyfin has no plugin system;
- use **live TV, recording (DVR), DLNA or SyncPlay**: none of that exists here;
- need an **NVIDIA GPU**: the focus is Intel and AMD; NVIDIA is not tested;
- need **many users and internet access** with the full ecosystem of accounts, quotas and Quick Connect: Rustyfin is a
  home network server;
- depend on **chapter images** (chapters, the skip intro and credits button and seek thumbnails exist; chapter images do
  not).

If your list of "must haves" fits in the first list, it is worth a try. And trying costs nothing, because both can run
**side by side** (see below).

## What Rustyfin has that Jellyfin does not

| Feature | What it does |
|---|---|
| **[SRT subtitle adjustment](playback.md#fixing-an-srt-track)** | Fix a fixed delay or a progressive drift in a subtitle straight from the panel, without editing the file |
| **[History that follows the file](architecture.md#what-happens-to-history-when-a-file-changes)** | Moved or replaced a movie? Favorites and "watched" go with it, without a review screen |
| **[Prepared versions](playback.md#audio-and-prepared-versions)** | The server recommends converting to MP4 whatever always ends up transcoding, and does it while idle |
| **[Diagnostics before Play](playback.md)** | Compare the playback plan (Direct Play, remux or transcode) of two devices for the same title |
| **`/admin` panel** | Light and dark theme, command palette (`Ctrl K`), English and Portuguese, and warnings only about what needs attention |

## How to switch without risk

You can try Rustyfin **without turning off or changing Jellyfin**.

1. **Install it alongside.** Follow [getting started](getting-started.md). Change the port if Jellyfin already uses 8096,
   for example `8097:8096` in `ports`, and adjust `RUSTYFIN_PUBLIC_URL`. If both are running, automatic discovery
   (UDP 7359) may show both or only one: add Rustyfin by typing the address.
2. **Point it at the same folders, read-only.** Mount the same media folder with `:ro` (`D:/Videos:/mnt/videos:ro`).
   Rustyfin only reads the files. The two servers live together without getting in each other's way.
3. **Recreate the users.** In `/admin` → **Users**. Passwords, progress and favorites **are not imported** from
   Jellyfin: each server keeps its own.
4. **Add the server in the same app.** Apps accept multiple servers. Use it for a week; if you like it, turn Jellyfin
   off.
5. **Metadata.** Put in your TMDB key (the one you already use works) in `/admin` → **Settings**. Local covers
   (`poster.jpg`, `fanart.jpg`, `folder.jpg`) are respected.

## Quick equivalents

| In Jellyfin | In Rustyfin |
|---|---|
| Dashboard → Libraries | `/admin` → **Libraries** |
| Dashboard → Users | `/admin` → **Users** (Argon2 passwords, per-library access, picture) |
| Dashboard → Devices | `/admin` → **Sessions** |
| Dashboard → Playback → Transcoding | `RUSTYFIN_VIDEO_ENCODER` and `RUSTYFIN_MAX_TRANSCODES` ([hardware acceleration](playback.md#hardware-acceleration)) |
| Dashboard → Control panel / Logs | `/admin` → **Diagnostics** and `docker compose logs -f` |
| `/config` volume | `./data` (database and cache) |
| `/media` volume | Any mounted folder, preferably `:ro` |
| Update the image | `git pull && docker compose up -d --build` |

## How much we know works

The apps were tested on real devices: Moonfin (Android and Samsung Tizen) is validated; Swiftfin and Findroid should
work, but have not been validated yet. The list is in [clients](clients.md). If you test an app that is not there, tell
us in an *issue*: it helps everyone.
