# Development

> 🇧🇷 [Leia em português](../desenvolvimento.md)

This guide is for people who will change the code. For the commit and version conventions, see
[CONTRIBUTING.md](../../CONTRIBUTING.md); for AI agents, [AGENTS.md](../../AGENTS.md) (both in Portuguese).

The code base (names, comments and commit messages) is written in Portuguese. Contributions in English are welcome in
issues and pull requests; the maintainer adapts the wording if needed.

## Requirements

- **Rust 1.85 or newer** (2024 edition), with `rustup`.
- `ffmpeg` and `ffprobe` on the `PATH`, to exercise transcoding, subtitles and thumbnails.
- Docker, to run the server as it is distributed (the image includes `ffmpeg`).
- Python 3.8 or newer, for the commit hook and for `tools/client_probe.py`.

## Build and run

```bash
cargo run                       # development
cargo build --release           # optimized binary in target/release/rustyfin

docker compose up -d --build    # as the server is distributed
docker compose logs -f
```

> Always test through Docker before finishing a change: that is where the real `ffmpeg` is available and where the
> behavior reaches the apps.

## Checks

```bash
cargo check
cargo clippy --locked --all-targets -- -D warnings   # the project must have no warnings
cargo test --locked                                  # unit and integration tests
```

| Type | Where | What it covers |
|---|---|---|
| Unit | in the file itself (`#[cfg(test)]`) | Name parser, playback decision, ffmpeg arguments, Range, users, filters |
| Integration | `tests/` | The full router with a temporary SQLite: public routes, required token, sessions, file identity, subtitle adjustment and prepared versions |
| An app's flow | `tools/client_probe.py` | A Jellyfin client's sequence against a running server |
| GPU | `tools/gpu-check.sh` | Hardware acceleration diagnostics inside the container (see [playback](playback.md#hardware-acceleration)) |
| GPU (native) | `tools/gpu_test/gpu_test.py` | Formats, HDR, ABR, seeking, image subtitles, 4K, AV1 and the fallback to software with Quick Sync or VAAPI, outside Docker ([how to run](../../tools/gpu_test/README.md)) |

```bash
python tools/client_probe.py http://127.0.0.1:8096
```

Clippy runs with `all` and `pedantic` as warnings (2024 edition); the few exceptions are commented in `Cargo.toml`. CI
(GitHub Actions) runs Clippy with `-D warnings` and the tests.

SQLx uses `default-features = false` and enables `sqlite`, `runtime-tokio` and `derive` for the embedded SQLite, the
Tokio integration and `#[derive(FromRow)]`. This configuration keeps the optional MySQL and PostgreSQL drivers out of
`Cargo.lock`.

## Structure

See the [architecture](architecture.md#code-structure). In short: `src/lib.rs` exposes the modules, `src/main.rs` only
initializes, `src/api/` has the routes and `src/transcode/` handles playback. Files that grow past ~700 lines become a
module directory.

## Code rules

The architecture rules are in [RUST_STANDARDS.md](../../RUST_STANDARDS.md). The main ones:

1. No `unwrap()`/`expect()` in handlers or background tasks.
2. Never block the Tokio runtime (`spawn_blocking` for synchronous work).
3. Never load a whole video into memory: `ReaderStream` and `Range`.
4. Jellyfin DTOs with `#[serde(rename_all = "PascalCase")]`; durations in ticks.
5. Axum 0.7 routes use `:param` (not `{param}`).
6. SQLite always in WAL mode.

## Server messages and translations

User-facing server messages (logs, API errors, the tray menu) go through `src/i18n.rs`: write both versions with
`t!("Portuguese text", "English text")` (or `tf!` when the text has `format!` arguments). The language is chosen once at
startup (English, or Portuguese with `RUSTYFIN_LANG=pt-BR`); the panel asks for its own on each request with the `X-Rustyfin-Lang`
header. Unit tests run in Portuguese; integration tests pin Portuguese with `rustyfin::i18n::definir`.

In the admin panel (`src/admin.html`), JavaScript uses `t('Portuguese text', ...args)` (with `{0}`, `{1}`...) and
`tf(n, one, many)` for plurals; the English translation goes in the `I18N` dictionary at the top of the script. Static
HTML is translated automatically when its text is in the dictionary; a fragment with markup (`<strong>`, `<code>`) gets
`data-i18n="key"` and its English version in `I18N_HTML`. Keep `docs/` and `docs/en/` in sync.

## Adding a route

1. Write the handler in `src/api/<area>.rs`, with `CurrentUser` when you need the user and `users::item_allowed` to honor
   per-library access.
2. Register the route in `api::build_router` (`src/api/mod.rs`). If it is public, adjust `is_public` in
   `src/api/auth.rs`.
3. Cover it with a unit test and, if it touches authentication or user lists, with a test in `tests/`.
4. Document it in [api.md](api.md) (and in the Portuguese [api.md](../api.md)).

## Database

Tables are created and migrated in `db::init_db`. For a new column, use `add_column_if_missing`; there is no external
migration tool. Derived values (such as TMDB data for old items) are filled in the background.

## Versions and release

- Semantic versioning: PATCH for fixes, MINOR for features (in the `0.x` series, breaking changes also bump the MINOR).
- Group the changes in the [CHANGELOG](../../CHANGELOG.md), update the version in `Cargo.toml` and `Cargo.lock` and
  create an annotated `vX.Y.Z` tag on the version commit.
- The version commit uses `chore(release): prepara a versão X.Y.Z`.
- **Publishing a release:** after pushing the tag (`git push origin vX.Y.Z`), trigger
  [`release.yml`](../../.github/workflows/release.yml) manually under **Actions → Release → Run workflow**. It
  automatically picks the latest `v*` tag (or an optional tag input), skips cleanly if a release for that tag already
  exists, builds packages for Windows, Linux (x86_64 and aarch64), macOS (arm64 and x86_64), and Android (arm64) with
  `.sha256` checksums, and creates the GitHub release with the notes from the matching CHANGELOG section. Check the
  `[X.Y.Z]` section before pushing the tag.

## Project images

The logo (`logo.png`, with a transparent background, and `logo-dark.png`, with light text for dark themes) and the icons
are in `docs/assets/`. `src/assets/` holds the versions embedded in the binary (panel icon, light and dark).
