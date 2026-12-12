# Anime

> 🇧🇷 [Leia em português](../anime.md)

A library of type **Anime** works like a shows library for the Jellyfin apps (they see it as `tvshows`), with three
differences: AniList metadata, Japanese audio by default and the same folder layout as shows.

## How to organize the folders

Rustyfin reads file and folder names; it needs no special pattern beyond the one used for shows:

```text
Anime/
  Sousou no Frieren (2023)/
    Season 01/
      Sousou no Frieren - S01E01 - The Journey's End.mkv
      Sousou no Frieren - S01E02.mkv
    Specials/
      Sousou no Frieren - S00E01 - OVA.mkv
```

- **One folder per show**, with the year in parentheses when there is more than one work with the same name. The year
  helps pick the right work on AniList.
- **`SxxEyy` in the file name.** Groups in brackets (`[SubsPlease]`) and release tags (`1080p`, `x265`) are ignored.
  Specials and OVAs go in `Season 00` or `Specials` (`S00E01`).
- **The folder name is the show name**: it is what gets searched on AniList, so prefer the romaji or English title
  (`Sousou no Frieren` or `Frieren: Beyond Journey's End`).
- Absolute numbering (`Title - 105.mkv`, without a season) is **not** understood: rename it to `S01E105` or split it by
  season. To ask an AI assistant to do this, give it the examples above.
- Anime movies go in the Movies library (or, if the folder is anime only, they show up in the same library).

## Metadata (AniList)

For each show in an Anime library, Rustyfin queries [AniList](https://anilist.co) (public API, **no account or key**)
and fills in **only what TMDB did not provide**: overview (in English, which is how AniList provides it), cover,
backdrop, genres, rating and studio. Whatever TMDB already filled in, such as a localized overview, is not replaced.
Episodes keep the TMDB data, when there is any: AniList has no per-episode data.

- The match compares the show name with the AniList titles (romaji, English, native and synonyms) and uses the year as a
  tiebreaker. Without a reliable match, the show stays without data instead of getting another anime's data. Try again
  after renaming the folder; shows without data are queried again every 7 days.
- Fansub season numbering does not always match AniList's, where each season is usually a separate work. That is why the
  data is the show's (the first season), not each season's.
- **Privacy:** only the show names of Anime libraries are sent to AniList. To send nothing, set `RUSTYFIN_ANILIST=0`.

## Default audio and subtitle

For titles in an Anime library, for users who **have not chosen** an audio or subtitle language, the server tells the app
to use **Japanese audio** and, if the audio that will play is not Portuguese, **Portuguese subtitles** (the full track,
not the forced one). It is the "Smart" mode with Japanese and Portuguese. The app may ignore the hint if the user picks
another track, and any choice the user makes in [audio and subtitle language](playback.md#audio-and-subtitle-language)
replaces this default.
