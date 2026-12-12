# Code signing and antivirus (Windows)

> 🇧🇷 [Leia em português](../assinatura-de-codigo.md)

## Current situation

**Rustyfin's Windows executables are not digitally signed yet.** This has three effects:

| Windows protection | What happens to an unsigned `.exe` |
|---|---|
| **SmartScreen** | Shows "Windows protected your PC". You can continue through **More info → Run anyway** |
| **Smart App Control** | **Blocks** the program and offers no "run anyway". It shows up as "An Application Control policy has blocked this file" (error 4551) |
| **Microsoft Defender and other antivirus** | May flag a new program without reputation as suspicious (a false positive), especially ones written in Rust, which are less common |

Smart App Control, when active (it may be on, especially on fresh Windows 11 installs), only lets programs run if they
are signed by an authority Microsoft recognizes or have good reputation. That is what blocked the setup and the test
binaries during development.

## How to check that the file is the published one

Each package on the [releases page](https://github.com/mensonones/rustyfin/releases) has a `.sha256` next to it. Compare:

```powershell
Get-FileHash .\Rustyfin-Setup-0.25.0-x64.exe -Algorithm SHA256     # Windows
```

```bash
sha256sum -c rustyfin-v0.25.0-linux-x86_64.tar.gz.sha256            # Linux
shasum -a 256 -c rustyfin-v0.25.0-macos-arm64.tar.gz.sha256         # macOS
```

The value must match the one in the `.sha256` file. `rustyfin.exe` also carries version information (right-click →
**Properties → Details**: product "Rustyfin", version, description and the MIT license). And the code is open: you can
build it yourself (`cargo build --release --locked`).

## If Windows blocked the program

1. **SmartScreen:** click **More info** and then **Run anyway**.
2. **Smart App Control:** there is no button to allow a file. The ways out are:
   - **Use Docker**, which does not depend on the Windows `.exe` (see [getting started](getting-started.md));
   - **Wait for the signed version** (see the plan below);
   - turn off Smart App Control in **Windows Security → App & browser control**. That is your decision and it is
     **irreversible** (it only comes back by reinstalling Windows), so it is not our recommendation.

   Note: a `rustyfin.exe` you build yourself is not signed either, and Smart App Control may block it.

## If the antivirus flagged the file (false positive)

- Check the SHA-256 (above). If it matches, the file is the published one.
- **Microsoft Defender:** submit the file at <https://www.microsoft.com/wdsi/filesubmission>, stating that you believe
  it should not be detected. Microsoft analyzes it and updates the definitions.
- **Other antivirus:** use the vendor's false positive form. Uploading the file to
  [VirusTotal](https://www.virustotal.com/) shows which engines detect it.
- Open an *issue* with the antivirus name and the detection name, so the project can follow up.

What the project does to reduce this: open source code built on GitHub Actions from the tag (`--locked`), no executable
packers, version information in the `.exe`, SHA-256 for each package and a setup that installs for your user only,
without asking for administrator rights.

## Plan: free signing through the SignPath Foundation

The [SignPath Foundation](https://signpath.org/) signs open source projects for free, with the certificate issued in its
own name. A certificate recognized by Windows is what lifts the Smart App Control block and ends the SmartScreen warning
(which may still show up for a while, until the file builds reputation).

| Their requirement | Rustyfin's status |
|---|---|
| OSI-approved open source license, with no parallel commercial license | MIT |
| Maintained project, already released in the form that will be signed | Releases published on GitHub |
| Documented functionality | This repository |
| No proprietary code and no malware | Yes |
| Product and version information in the binary | Done (`build.rs`) and checked in CI |
| "Code signing policy" section on the project's site | Text ready below, to publish after approval |
| Two-factor authentication for signers | To do, on the GitHub account |
| Free account application | **To do, by the maintainer** at <https://signpath.org/apply> |

Each release goes through manual approval at SignPath, and accepting the project is their decision. If it is accepted,
the release workflow sends the executable for signing and uses the signed file in the packages and the setup. Without
signing, everything else keeps working, with the warnings above.

### Signing policy text (for the README, after approval)

> ## Code signing policy
>
> Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).
>
> - **Who signs:** the repository maintainer (github.com/mensonones), who approves each release manually.
> - **What is signed:** `rustyfin.exe` and `Rustyfin-Setup-X.Y.Z-x64.exe` built by GitHub Actions from a tag, without
>   manual changes.
> - **Privacy:** Rustyfin does not send information to other systems unless the person who installs or operates it asks
>   for it (for example, when configuring a TMDB key for metadata, or when choosing to download ffmpeg in the setup).
