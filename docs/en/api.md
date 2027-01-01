# API

> 🇧🇷 [Leia em português](../api.md)

Rustyfin implements a subset of the Jellyfin 10.9 HTTP API and, on top of it, a small API for the panel. JSON uses
**PascalCase** and durations are in **ticks** (1 s = 10,000,000 ticks). Item IDs are 32-character hexadecimal strings
(UUID without hyphens); clients may send them with hyphens and in upper case, which the server normalizes.

## Authentication

Every route requires a token, except the [public ones](users-and-security.md#what-does-not-require-a-token). Accepted
forms:

- `Authorization: MediaBrowser Client="...", Device="...", DeviceId="...", Version="...", Token="..."` header
- `X-Emby-Authorization` header using the same `MediaBrowser` format
- `X-Emby-Token` or `X-MediaBrowser-Token` headers
- `api_key` or `ApiKey` URL parameter

The `userId` some routes carry in the path is ignored: the token's user always applies.

Error messages in responses (`{"Message": "..."}` and refusal texts) follow the server's language (`RUSTYFIN_LANG`;
English by default). A request can ask for another one with the `X-Rustyfin-Lang: en` or `pt-BR` header, as the panel does.

## Jellyfin routes

### System and discovery

| Route | Note |
|---|---|
| `GET /System/Info/Public`, `GET /System/Info` | `Version` gives the [version reported to clients](configuration.md#jellyfin-web). Only the first route is public |
| `GET /System/Ping`, `GET /System/Endpoint` | Ping is public. Network information requires a token |
| `GET /Branding/Configuration`, `GET /Branding/Css` | Public |
| `GET /QuickConnect/Enabled` | `true`, or `false` with `RUSTYFIN_QUICK_CONNECT=0` |
| `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect?secret=` | No sign-in: the app asks for a code (`Code`, `Secret`) and polls until `Authenticated` becomes true. Requests are valid for 10 minutes; at most 5 per address (`429`) and 100 in total (`503`) |
| `GET /Videos/{id}/Trickplay/{width}/{n}.jpg` | Sheet `n` (from 0) of the seek thumbnails, JPEG, with sign-in (header or `api_key`). `404` if the title has no sheets yet. The item details announce them in `Trickplay` (`Width`, `Height`, `TileWidth`, `TileHeight`, `ThumbnailCount`, `Interval`, `Bandwidth`, per media source ID and width) |
| `POST /QuickConnect/Authorize?code=&userId=` | With sign-in: authorizes the code for the user themselves, or for another one (`userId`) if they are an administrator. Unknown or expired code: `404` |
| `POST /Users/AuthenticateWithQuickConnect` | Body `{ "Secret": "..." }`: exchanges the authorized secret for a token (single use; without authorization, `401`) |
| `GET /socket` | WebSocket accepted; messages are ignored |
| `GET /Playback/BitrateTest` | Bandwidth test |
| `GET /System/Configuration/encoding` | Encoding configuration (read only) |

### Users

| Route | Note |
|---|---|
| `GET /Users/Public` | Profiles for the sign-in screen (without disabled ones) |
| `POST /Users/AuthenticateByName` | Sign-in; returns the device's token |
| `GET /Users`, `GET /Users/Me`, `GET /Users/{id}` | User data |
| `POST /Users/New`, `DELETE /Users/{id}` | Administrators only |
| `POST /Users/{id}/Password` | Password change |
| `POST /Users/{id}/Policy` | Policy (`IsAdministrator`, `IsDisabled`, `IsHidden`, `EnableAllFolders`, `EnabledFolders`) |
| `POST /Users/Configuration`, `POST /Users/{id}/Configuration` | Playback preferences: `AudioLanguagePreference`, `PlayDefaultAudioTrack`, `SubtitleLanguagePreference` and `SubtitleMode` (`Default`, `Smart`, `OnlyForced`, `Always` or `None`). The first is the user's own; the second, theirs or an administrator's. An invalid value answers `400`. The values come back in `Configuration` from `/Users/Me` |
| `GET/POST/DELETE /Users/{id}/Images/Primary` | Profile picture: GET is public; POST and DELETE only for the user themselves or an administrator. Body: image or base64 (JPEG, PNG, WebP, GIF, up to 8 MB) |
| `POST /Sessions/Logout`, `GET /Sessions`, `POST /Sessions/Capabilities[/Full]` | Device session |

### Library and items

| Route | Note |
|---|---|
| `GET /UserViews`, `GET /Users/{id}/Views`, `GET /Library/MediaFolders` | The user's libraries |
| `GET /Items`, `GET /Users/{id}/Items` | Listing with paging, sorting and filters: `ParentId`, `IncludeItemTypes`, `SearchTerm`, `Filters`, `IsPlayed`, `Genres`, `Years`, `OfficialRatings`, `SeasonId`... |
| `GET /Items/{id}`, `GET /Users/{id}/Items/{id}` | Details of a movie, episode, show, season, collection or library |
| `GET /Items/Latest`, `GET /UserItems/Resume` | Recently added and "continue watching" |
| `GET /Items/Filters`, `GET /Items/Filters2` | Available genres, ratings and years |
| `GET /Genres`, `GET /Studios`, `GET /Persons` | Real lists, with `SearchTerm`, `StartIndex`, `Limit` and `PersonTypes` (kept for up to 60 s per library scope and rebuilt at the end of each scan) |
| `GET /Shows/{id}/Seasons`, `GET /Shows/{id}/Episodes`, `GET /Shows/NextUp` | Shows |
| `POST /Items/{id}/Refresh`, `POST /Library/Refresh` | Triggers a scan |
| `GET/POST/DELETE /Library/VirtualFolders...` | Libraries and folders (local network; see [security](users-and-security.md#admin-panel)). `collectionType` accepts `movies`, `tvshows` and `anime`; anime shows up as `tvshows` in `CollectionType` (the real type goes in `RustyfinType`) |

Lists Rustyfin does not model answer **empty**: `Items/{id}/Ancestors`, `LocalTrailers`, `SpecialFeatures`, `Intros`,
`Similar` and `ThemeMedia`.

`GET /MediaSegments/{id}` returns the skippable parts (`Intro`, `Outro`, `Recap` and `Preview`) derived from the file's
chapters, with `StartTicks` and `EndTicks`; `includeSegmentTypes` filters (repeated or comma-separated). An item without
chapters, or not re-read yet, returns an empty list, and a nonexistent item, `404`. The item details (`GET /Items/{id}`)
include `Chapters` (`Name` and `StartPositionTicks`) when the file has chapters.

**Collections.** Movies from the same TMDB collection (The Hunger Games, Harry Potter...) form a `BoxSet` item, as in
Jellyfin, when at least two of them are in libraries the user can see. `BoxSet` items live in the virtual
**Collections** folder (`CollectionFolder` with `CollectionType` `boxsets`), which shows up in `/UserViews` only when
there is at least one collection; `/Items?ParentId={folder}` lists them, and so does `IncludeItemTypes=BoxSet` (with the
`ParentId` of a movie library, only collections with two movies in it). `/Items?ParentId={collection}` returns the movies
in release order. The movies stay in the movie library. The cover and backdrop are the collection's on TMDB or, without
them, the first movie's.

### Images (token required)

| Route | Note |
|---|---|
| `GET /Items/{id}/Images/Primary[/{index}]` | Cover. Also serves a person's picture (`People[].Id`) |
| `GET /Items/{id}/Images/Backdrop[/{index}]` | Backdrop |
| Parameters | `maxWidth`, `maxHeight`, `quality`, `format` (`webp`/`jpg`), and automatic `Accept: image/webp` negotiation; responses include `ETag`, `Vary: Accept`, and `304` |

### Playback

| Route | Note |
|---|---|
| `POST /Items/{id}/PlaybackInfo` | Receives the `DeviceProfile` and returns the sources and the decision (Direct Play, Remux or Transcode) |
| `GET /Videos/{id}/stream[.{ext}]`, `GET /Audio/{id}/stream`, `GET /Items/{id}/Download` | File with `Range` (`206`/`416`) or a progressive stream when `transcode=` is present |
| `GET /Videos/{id}/master.m3u8`, `main.m3u8`, `low.m3u8` | HLS. The URLs generated by the playlists include `api_key` |
| `GET /Videos/{id}/hls/{key}/{file}` | Segments and init file. They require a token and access to the video's library |
| `GET /Videos/{id}/{source}/Subtitles/{n}/[{ticks}/]Stream.{srt\|vtt\|ass}` | Extracted text subtitles |
| `GET /Items/{id}/RemoteSearch/Subtitles/{language}` | Manual search on OpenSubtitles (`por`, `eng`, `jpn`...; `pob` for Brazil only). `IsPerfectMatch=true` returns only those matching the file. Administrators only; without a key it answers `400` |
| `POST /Items/{id}/RemoteSearch/Subtitles/{subtitle}` | Downloads the chosen result (the `Id` from the search) as one more external track of the title. Answers `204`, or `429` when the quota is used up |
| `POST /Sessions/Playing`, `.../Progress`, `.../Stopped`, `.../Ping` | Progress and end of playback |
| `POST/DELETE /UserPlayedItems/{id}`, `/Users/{id}/PlayedItems/{id}` | Watched |
| `POST/DELETE /UserFavoriteItems/{id}`, `/Users/{id}/FavoriteItems/{id}` | Favorite |
| `GET/POST /DisplayPreferences/{id}` | GET returns the defaults. POST returns `204` without saving changes |
| `GET /Artists`, `GET /SyncPlay/List`, `GET /Search/Hints` | Compatibility responses with empty `Items`, `[]` and empty `SearchHints`, respectively |

## Panel API

Used by `/admin`. The panel opens on Libraries, where it shows the last scan and lets you start another. The Diagnostics
tab gathers the collection totals and the state of the services. It follows the same access rules as the panel (local
network and, if there is one, an administrator password). Route and field names are in Portuguese; the English meaning is
given in the description.

| Route | Description |
|---|---|
| `GET /admin` | Panel page; `/admin/favicon[-dark].png` and `/admin/logo[-dark].png` are the icons (light and dark) |
| `GET /admin/api/status` | Installed Rustyfin version (`version`), counts, `ffmpeg`, TMDB, discovery, last scan (`lastComplete`: null before the first result; `unavailableRoots`: inaccessible roots or missing markers; `requireMarker`: protection enabled), `scan.signaturesPending` (pending hashes) |
| `GET /admin/api/diagnostico` | Local resources, uptime, sessions and recent events, without log contents |
| `GET /admin/api/acervo?busca=&biblioteca=&problema=&pagina=&porPagina=` | Collection (`acervo`): movies and episodes, 50 per page by default (`porPagina`, per page, from 10 to 200), with `selos` (badges) per title (metadata, cover, subtitle, fingerprint, analyzed) and a `resumo` (summary) with counts for the whole collection. `busca` (search) looks in the title, the show and the path; `biblioteca` (library) is the ID; `problema` (problem) is `metadados`, `capa`, `legenda`, `assinatura` or `analise` (metadata, cover, subtitle, fingerprint, analysis). Search, filtering and paging run on the server, never on data already downloaded. Invalid values answer 400 and a nonexistent library, 404 |
| `GET /admin/api/acervo/{id}/capa` | The title's cover (`capa`) for the panel's thumbnails, without a token: local image, TMDB or a video frame. Accepts `maxWidth`, `maxHeight` and `quality` |
| `GET /admin/api/preparos` | Lists suggested MP4 conversions (`preparos`, preparations) and their state |
| `POST /admin/api/preparos/{key}` | Requests the preparation of a recommended version |
| `GET /admin/api/legendas/{id}` | Lists the title's adjustable SRT tracks (`legendas`, subtitles) |
| `GET/PUT/DELETE /admin/api/legendas/{id}/{index}` | Reads, saves or removes the track's adjustment. `PUT` receives the `versao` (version) from the GET and the `ajuste` (adjustment) object |
| `POST /admin/api/legendas/{id}/{index}/previa` | Receives the same body as the PUT and returns synchronized samples and WebVTT (preview) |
| `GET /admin/api/legendas/{id}/video` | Original video for the preview in the panel, with Range support |
| `GET /admin/api/reproducao/titulos?busca=...` | Up to 20 movies and episodes matching the title (`reproducao`, playback) |
| `GET /admin/api/reproducao/perfis` | Local profiles seen in `PlaybackInfo`, with the latest decision per device |
| `POST /admin/api/reproducao/simular` | Receives `itemId`, up to two IDs in `perfis` (profiles), optional `audioIndex` and `legendaIndex`. Returns the plan per profile and the title's tracks (simulate) |
| `POST /admin/api/scan` | Starts an immediate scan |
| `POST /admin/api/desligar` | Shuts the server down gracefully (stops transcodes and closes the database). **Only accepts the computer itself** (`127.0.0.1`), even with administration open to the local network; the Windows tray icon uses this route. Answers `202` |
| `GET /admin/api/browse?path=...` | Lists the subfolders of a path (folder picker) |
| `GET/PUT /admin/api/settings` | Server name, scan interval, transcodes, TMDB key and language, OpenSubtitles key and account (the password is never returned) |
| `GET/POST/DELETE /admin/api/folders`, `POST/PUT/DELETE .../folders/paths`, `.../folders/name` | Libraries and folders (`PUT` replaces atomically) |
| `GET/POST /admin/api/users`, `DELETE /admin/api/users/{id}` | Users |
| `POST /admin/api/users/{id}/password`, `/policy`, `/rename` | Password, permissions and name |
| `POST /admin/api/quickconnect/authorize` | Authorizes a Quick Connect code for a user (`code`, `userId`); local network only |
| `POST /admin/api/users/{id}/playback` | Audio and subtitle preferences (`audioLanguage`, `playDefaultAudio`, `subtitleLanguage`, `subtitleMode`) |
| `POST/DELETE /admin/api/users/{id}/avatar` | Profile picture (body: the image bytes) |
| `GET /admin/api/sessions`, `DELETE /admin/api/sessions[/{id}]` | Connected devices and recent playback (`playback` object or `null`); end one or all sessions |

**Playback monitor:** `playback` includes `titulo` (title), `itemId`, `positionTicks`, `durationTicks`, `isPaused`, `videoCodec`, `audioCodec`, `sourceBitrate`, `modo` (`direct_play`, `remux`, `transcode`, `preparado` or `null`), `protocolo`, `origemModo` (`servidor` for server or `cliente` for client) and `plano` (negotiated plan, not confirmation). Bitrate estimates the source file in bits/s, not network throughput. Requires playing/progress reports; the latest playback per token expires after 120 s without reports. No persistent history.

Validation errors return `400` with `{"Message": "..."}`.

## Verification tool

`python tools/client_probe.py http://127.0.0.1:8096` walks through an app's flow and marks `FALHA` (failure) on any
route without a response. The integration tests in `tests/` cover authentication, the sign-in list and sessions.

The diagnostics use the profiles clients send when calling `PlaybackInfo` with a device ID. Up to 32 profiles are kept in
memory, each with its latest decision. Restarting the server clears this data. The simulation uses the same calculation
as `PlaybackInfo` and does not start FFmpeg. The plan is a prediction based on the capabilities the client declared.

Adjustments are in milliseconds. Send `{"modo":"atraso","ms":1500}` for a fixed delay. For a progressive drift, use
`modo: "doisPontos"` (two points) and the fields `originalAMs`, `corrigidoAMs`, `originalBMs` and `corrigidoBMs`
(original and corrected times of points A and B). If the source changed since it was read, the write returns HTTP 409.

## Local observability (0.55.0+)

`GET /admin/api/diagnostico` follows panel access rules and returns `Cache-Control: no-store`. Fields: `uptimeSeconds`, `resources` (`rssBytes`, `cpuPercent`, `diskFreeBytes`, `regenerableCacheBytes`, `trickplayBytes`), `sessions` (`playing`, `paused`, `hls`), `playbackPriority`, `failureCount`, `failures` and `historyLimit`. CPU measures the server process (100% = one core), not FFmpeg; the first sample and unsupported metrics are `null`. Cache may show the last idle reading; disk refers to the cache volume. Sessions are recent reports and server-maintained HLS sessions, not an exact viewer count.

`failures` includes up to 128 groups, newest first, each with `timestamp` (Unix seconds), `categoria` (category), `nivel` (level), `status` (HTTP or `null`) and `vezes` (occurrences). Identical consecutive events within 60 s are grouped. `failureCount` counts events, not unique incidents. Only predefined categories of WARN/ERROR enabled by the log filter and HTTP 5xx are captured; no messages, URLs, tokens or IDs. Volatile history, no external telemetry.
