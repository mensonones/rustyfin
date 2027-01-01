# Supply-chain security

> [Leia em português](../seguranca-cadeia-suprimentos.md)

These controls reduce distribution pipeline risk; they do not guarantee that a package is free
from malicious code or unknown vulnerabilities. Rustyfin does not run these tools during playback.

## CI and release controls

- External Actions are pinned to full commit SHAs rather than mutable tags. The Linux build
  container is pinned by digest. Changes to these values must be reviewed.
- Before downloading crates, `tools/ci/verificar-lock.py` allows only crates.io entries with
  a SHA-256 checksum and the single local package `rustyfin`. `cargo-deny` also checks the resolved
  dependency sources. Git, other registries and additional local dependencies require a policy review.
- `cargo-audit` checks RustSec and fails on known vulnerabilities. Informational warnings
  (such as maintenance status) are reported for review; no vulnerability exceptions are added.
  `cargo-deny` complements it with `sources` checks, not a complete license policy.
- Audits run on PRs, main pushes, weekly and on demand. Release calls the same audit for the exact
  source SHA and blocks builds and publication on failure. The job receives no secrets and has read permissions.
- The audit and SBOM executables use fixed official releases (cargo-audit 0.23.0, cargo-deny 0.22.3,
  cargo-cyclonedx 0.5.10). The reviewed SHA-256 values are in `tools/ci/instalar-ferramentas-seguranca.sh`.
  The script verifies each asset before extracting or running the executable.
  When updating, check the official release asset and digest and review the change in a PR.
- Crate download (`cargo fetch --locked`) is separated from compilation (`cargo build --frozen`).
  Android fetches dependencies for all targets in the lockfile, including those needed by the host
  during cross-compilation. PR CI builds and links the arm64 binary with the same NDK and 16 KB
  alignment as release, without signing or secrets.
  Linux installs Rust 1.94.0 into the digest-pinned image during preparation and retains
  Docker `--network none` and read-only sources. Windows, macOS and the Android Rust build
  use Cargo offline mode, not an operating-system network sandbox. Build scripts can still open
  network connections there; Gradle, SDK/NDK provisioning, FFmpeg source retrieval, and packaging
  tools still have online steps.

## SBOM and provenance

`rustyfin-rust.cdx.json` is the Cargo project SBOM (CycloneDX 1.5), covering all features and targets.
It inventories Rust dependencies rather than every component of each APK or installer: Gradle libraries,
FFmpeg/x264, OS libraries and build tools are outside its scope. Release includes the SBOM's SHA-256
in `release-source.json` and its GitHub provenance attestation. Attestation links artifacts to their
workflow, but is not evidence that they are vulnerability-free or reproducibly built.

See [Native installation](native-install.md) for verification instructions.
Use the SBOM as input to automated analysis and verify the artifact attestations as well.

## Dependency fixes

Version 0.52.0 upgrades SQLx to 0.9.1 and requires Rust 1.94 to build.
Dynamic SQL queries continue to bind external parameters; a test queries the actual bundled
SQLite version and requires at least 3.54.0. Patched versions are recorded in Cargo.lock.

## Maintenance and local tests

On Linux x86_64 with Python 3.11+, Cargo, curl, tar, jq and Git:

```sh
python3 -m unittest discover -s tools/ci -p 'test_*.py'
python3 tools/ci/verificar-lock.py Cargo.lock
bash tools/ci/instalar-ferramentas-seguranca.sh /tmp/rustyfin-security-bin
export PATH="/tmp/rustyfin-security-bin:$PATH"
cargo audit --file Cargo.lock
cargo fetch --locked
cargo deny --locked --offline check sources
CARGO_NET_OFFLINE=true cargo cyclonedx --format json --spec-version 1.5 --target all --all-features --override-filename rustyfin-rust.cdx
git diff --exit-code -- Cargo.toml Cargo.lock
```

Investigate audit failures, update compatible dependencies and run tests before releasing.
An advisory does not itself demonstrate exploitation.
