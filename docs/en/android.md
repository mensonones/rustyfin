# Rustyfin on Android (media server on a smartphone)

> 🇧🇷 [Leia em português](../android.md)

This guide documents the steps to build, package and run **Rustyfin** natively on an Android smartphone (ARM64 /
`aarch64`, tested on a Galaxy S23 FE with Android 16) using the project in [`packaging/android`](../../packaging/android).

---

## 1. Architecture on Android

To run with native performance and without being killed by Android 15/16 power management:

1. **Native binary in `jniLibs` (`librustyfin.so`)**:
   - On Android 10+, SELinux blocks `execve()` on files written to the app's data folder (`filesDir`).
   - Packaging the Rust executable as `app/src/main/jniLibs/arm64-v8a/librustyfin.so` with
     `packaging.jniLibs.useLegacyPackaging = true` and `android:extractNativeLibs="true"` makes the system extract the
     binary to `applicationInfo.nativeLibraryDir` with execute permission.
2. **Foreground Service (`mediaPlayback`), states, network and logs**:
   - `RustyfinService` uses `foregroundServiceType="mediaPlayback"` (which is not subject to the 6-hour limit imposed on
     the `dataSync` type on Android 15/16).
   - Holds a `PowerManager.PARTIAL_WAKE_LOCK` in every power profile while the server runs, even when idle, renewing it every 30 s (15-minute safety timeout). **Eco** requests Wi-Fi locks only with recent sessions; **Balanced** and **Performance** request them while running, except without recent sessions when below 20% battery and unplugged. Thermal protection (`>= 45 °C` or `THERMAL_STATUS_SEVERE`) releases Wi-Fi locks and reduces server work, but keeps the CPU lock for reachability. Continuous `WifiManager.MulticastLock` supports UDP `7359` discovery; all locks are released when stopping. Idle power consumption can increase.
   - Requests `WIFI_MODE_FULL_HIGH_PERF` through Android 13 (API 33, hardware-dependent) and `WIFI_MODE_FULL_LOW_LATENCY` on Android 10+. Android 14+ replaces HIGH_PERF with LOW_LATENCY, which is not effective with the screen off. The battery optimization exemption helps with Doze; the app requests it once automatically and shows its actual status in Settings > Power profile, where users can request it again. This does not guarantee that Wi-Fi power saving is disabled on every device.
   - Tracks service states (`PARADO`, `INICIANDO`, `ATIVO`, `RECUPERANDO`, `PARANDO`): announces RUNNING only after a 2xx response from `/System/Ping`, with a 60 s readiness timeout after launching the executable. The watchdog checks loopback every 30 s (three consecutive failures trigger recovery), and detects exits of the native process independently of stdout.
   - Recovery cancels old monitors, terminates the previous process and retries after 5, 10 and 20 s, at most three times. The retry budget resets only after 5 min of healthy pings or a manual start. **Stop server** cancels recovery and leaves the service stopped when the UI is recreated or reopened. If retries are exhausted, the user must start manually. The watchdog uses localhost only; it neither restarts on Wi-Fi loss alone nor bypasses an Android-imposed stop.
   - It watches Wi-Fi/Ethernet network changes (`AmbienteServidor` with `ConnectivityManager.NetworkCallback`) to update
     the displayed address and notification automatically.
   - It rotates the on-disk log file (`RegistroServidor`: `rustyfin.log` → `rustyfin.log.1`, 512 KB limit) while keeping
     the last 120 lines in memory.
3. **Direct storage access and independent libraries**:
   - With `MANAGE_EXTERNAL_STORAGE`, the Rust binary reads `/sdcard/...` directly through `std::fs`, `walkdir` and
     `inotify` without going through slow SAF wrappers.
   - The SQLite database (`/admin`) is the source of truth for libraries. In the UI (`MainActivity`), the libraries card
     lists **all** the server's libraries, including those created in `/admin` (refreshed every 5 s while the app is
     open). With none, it offers **Movies** and **Shows**. Each library supports multiple folders (**Add folder**) or
     atomic replacement (**Replace**, via `PUT /admin/api/folders/paths` with a confirmation dialog and concurrent edit
     detection). The folder picker uses `ActivityResultContracts.OpenDocumentTree()` and converts the URI
     (`primary:Folder` → `/sdcard/Folder`, external volumes → `/storage/<id>/Folder`). The app's screens follow the phone's language (English or Portuguese); the server itself speaks English.

> **About GPU / TPU / NPU on a smartphone**: the phone's TPU/NPU is meant for AI inference and plays no part in the HTTP
> server or in video encoding. For the best performance and the least heat and battery drain, favor **Direct Play** and
> **Remux** (`-c:v copy`).

---

## 2. Prerequisites on the PC

- **Rust** with the Android ARM64 target:
  ```bash
  rustup target add aarch64-linux-android
  ```
- **Android SDK** (`platforms/android-36` or newer) and **Android NDK** (tested with NDK `27.1.12297006`).
- **Java 17 or 21** and **Gradle 8.14.9** (or the wrapper).
- **ADB** connected to the device (`adb devices -l`).

---

## 3. Building Rustyfin for Android (`aarch64`) with 16 KB alignment

Devices with Android 15/16 require every `PT_LOAD` segment of files in `jniLibs/` to have **16 KB page alignment
(`16384`)**. Without it, the system shows a compatibility warning when the app opens.

### On Windows (PowerShell)

```powershell
Set-Location "C:\path\to\rustyfin"
$ndk = "$env:LOCALAPPDATA\Android\Sdk\ndk\27.1.12297006\toolchains\llvm\prebuilt\windows-x86_64\bin"

$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$ndk\aarch64-linux-android28-clang.cmd"
$env:CC_aarch64_linux_android = "$ndk\aarch64-linux-android28-clang.cmd"
$env:AR_aarch64_linux_android = "$ndk\llvm-ar.exe"
$env:RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

cargo build --release --target aarch64-linux-android --bin rustyfin
```

### On Linux / macOS

```bash
NDK="$ANDROID_HOME/ndk/27.1.12297006/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK/aarch64-linux-android28-clang"
export CC_aarch64_linux_android="$NDK/aarch64-linux-android28-clang"
export AR_aarch64_linux_android="$NDK/llvm-ar"
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

cargo build --release --target aarch64-linux-android --bin rustyfin
```

### Checking the ELF alignment

```powershell
& "$ndk\llvm-readobj.exe" --program-headers target\aarch64-linux-android\release\rustyfin | Select-String -Pattern "Type:|Alignment:" -Context 0,1
```

Every `PT_LOAD` block must show `Alignment: 16384`.

Copy the binary into the Android project:

```powershell
Copy-Item target\aarch64-linux-android\release\rustyfin packaging\android\app\src\main\jniLibs\arm64-v8a\librustyfin.so -Force
```

---

**Data in updates (0.53.0+):** profile photos and downloaded subtitles move from the old cache to `files/data/userdata` in the app’s private storage. The first startup copies the referenced files without deleting the originals. Update the APK in place; do not clear app data or delete the old cache before verifying the migration.

## 4. (Optional) Bundling `ffmpeg` and `ffprobe` for thumbnails, analysis and remux

Without `ffmpeg`/`ffprobe`, Rustyfin works in **Direct Play**, but videos stay *"not analyzed"* and clients such as
Moonfin do not receive `ImageTags` / `BackdropImageTags`. To enable full analysis, thumbnails
(`/Items/{id}/Images/Primary`) and remux/transcode:

1. **Use binaries built for Android Bionic (NDK)**, never static Linux binaries (`musl`/`glibc`), because the
   `seccomp-bpf` filter of Android apps kills static Linux binaries with **`SIGSYS` (exit code `159`)**.
2. **Make sure the `PT_LOAD` segments have 16 KB alignment** (e.g. `ffmpeg-9.0/bin/ffmpeg` and `ffmpeg-9.0/bin/ffprobe`
   from the `hzw1199/Android-FFmpeg-Prebuilt` repository, which have `Alignment: 16384` and only use Android system
   libraries).
3. **If the binary you pick depends on `libc++_shared.so`**, copy the NDK's `libc++_shared.so` into
   `jniLibs/arm64-v8a/` and set `LD_LIBRARY_PATH` to `nativeLibraryDir`.
4. Copy the executables as `packaging/android/app/src/main/jniLibs/arm64-v8a/libffmpeg.so` and `libffprobe.so`.
   `RustyfinService` detects both automatically and exports `RUSTYFIN_FFMPEG` and `RUSTYFIN_FFPROBE`.

> **About TMDB**: since version `0.36.1`, Rustyfin uses `reqwest` with bundled `rustls` + `webpki-roots`, so fetching
> TMDB metadata and covers works natively on Android without depending on `curl`.

> **About thumbnails**: on very short videos (under ~5 seconds), the default `5.0s` seek used while the duration is not
> indexed yet may go past the end of the video and return 404 for that particular thumbnail.

---

## 5. Building the APK and installing through ADB

Adjust `sdk.dir` in `packaging/android/local.properties` if needed and build the APK:

```powershell
Set-Location packaging\android
gradle assembleDebug --no-daemon
```

Install it on the phone, grant full file access and open the app:

```powershell
adb install -r app\build\outputs\apk\debug\app-debug.apk
adb shell appops set com.rustyfin.server MANAGE_EXTERNAL_STORAGE allow
adb shell am start -n com.rustyfin.server/.MainActivity
```

The server starts automatically on port **`8097`** with the variables recommended for a smartphone:

- `RUSTYFIN_TRICKPLAY=0` by default (avoids generating hundreds of seek thumbnails in the background). Starting with v0.60.0, while the server is stopped, **Settings → Battery & performance → Enable seek thumbnails** opts into 160 px every 30 s and a 64 MiB budget for new generations. This setting persists and applies on the next start. Generation can still consume CPU/battery and heat the device; leave it off if battery life is the priority. Disabling preserves previous sheets. Physical validation of battery use and client previews is still pending.
- `RUSTYFIN_MAX_TRANSCODES=1` (limits simultaneous transcodes on the CPU)
- `RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download` (editable with the visual picker in the app)

> **Updates:** starting with 0.37.1, the release APK is always signed with the same key. If you have an earlier
> version installed, uninstall the app once before installing 0.37.1 (older versions were signed with a different key
> in each release, and Android refuses to update). Uninstalling erases the app's database (libraries, users and
> progress); media folders are not touched.

On the app screen (Material Design 3 interface with 5 tabs):

- **Home:** start/stop controls, server address updated automatically when switching Wi-Fi/Ethernet (tap to copy or use **Share**), **QR Code** to connect other devices, library overview (movies, shows, episodes, users), and battery/temperature/encoder status. As of 0.55.0, also shows Rustyfin process RSS/CPU, free disk, regenerable cache and playback/HLS/event counts; unavailable values appear as “—”. Categorized history is on the web Diagnostics tab.
- **Libraries:** every library in `/admin`, with **Scan now**, **New library** creation, and multi-folder management (**Add folder**, **Replace** with confirmation, and **Remove**), rename and delete libraries (with confirmation; media files are not deleted).
- **Catalog:** paginated browsing (20 titles), search by title, series or path, library and missing-data filters, episode grouping by series and technical details. Displays existing cover and backdrop artwork when available; tap a thumbnail to open it fullscreen, then close with the X or Back. Does not load videos or fetch artwork from external providers.
- **Sessions:** connected devices, transcoding summary, and **Disconnect** / **Disconnect all** controls.
- **Settings:** battery & performance profiles (**Eco**, **Balanced**, **Performance**), experimental video encoder selector (**Software `libx264`** or **MediaCodec HW** with automatic fallback to `libx264`), optional **Jellyfin Web** folder (`RUSTYFIN_WEB_DIR`), announced Jellyfin API compatibility version (`RUSTYFIN_JELLYFIN_VERSION`), inline editing for server name, scan interval, and max simultaneous transcodes; native TMDB (key and language) and OpenSubtitles (key, username and password) configuration with confirmed removal; native user management (create, rename, password, permissions, disable/delete) and Quick Connect; one-tap **Test connectivity & clients** (local API, LAN, UDP `7359`, Jellyfin client routes, active video encoder, and `/web/`) with copyable report; and disk-rotated **Server logs** (up to 512 KB) with **Copy last 100 lines**. The log card scrolls independently of the screen, including at its bounds. Automatic following only occurs near the end and pauses while dragging or selecting text.

---

## 6. Quick test through ADB (without the APK)

If you just want to test the bare binary directly on a device connected over USB (without the Foreground Service):

```powershell
adb shell mkdir -p /data/local/tmp/rustyfin-app/data
adb push target\aarch64-linux-android\release\rustyfin /data/local/tmp/rustyfin-app/rustyfin
adb shell "chmod +x /data/local/tmp/rustyfin-app/rustyfin"
adb shell "cd /data/local/tmp/rustyfin-app && RUSTYFIN_DATA_DIR=/data/local/tmp/rustyfin-app/data RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download RUSTYFIN_TRICKPLAY=0 ./rustyfin"
```


### Screen-off playback validation

On physical devices (preferably Android 14+ and Android 10–13):

1. Grant storage access and battery exemption; check its status in Settings. Deny/revoke it in a separate test and verify that the button can request it again without repeated automatic prompts.
2. In Balanced mode, test Direct Play and HLS for at least 60 minutes with the server screen off. Check HTTP logs on failure; also start a new session after 30 minutes idle.
3. Repeat in Eco and Performance. The Wi-Fi lock can be released in idle Eco mode, but the CPU lock should stay held while the server is running.
4. Stop during energy evaluation or repeat restart cycles. Check `adb shell dumpsys power` and `adb shell dumpsys wifi` for Rustyfin locks after stopping and starting again.
5. Test thermal protection under controlled conditions without deliberately heating the device: performance Wi-Fi locks should be released and server thermal limits applied. Exemption does not guarantee high-performance Wi-Fi on Android 14+.

Profile unit tests: from `packaging/android`, run `./gradlew :app:testDebugUnitTest` (or `gradle :app:testDebugUnitTest` with an installed Gradle).


### Watchdog validation

Run the policy unit tests in `PoliticaRecuperacaoTest.kt` with `gradle -p packaging/android :app:testDebugUnitTest`. They cover consecutive failures, exponential backoff, retry budget, stable recovery and manual start.

On a test device with the APK installed:

1. With a debugging tool, terminate only the native Rust process (not the Android service). Verify RECOVERING, a retry in 5 s, RUNNING, and new playback.
2. Simulate a live but unresponsive local API; one or two failures must not restart the process, the third should. Also test a process that never becomes ready; the startup timeout must prevent an indefinite STARTING state.
3. During backoff, press **Stop server** in the app or notification and wait more than 20 s. No new attempt should occur and recreating/reopening the UI must not start it. Manually start again using the button.
4. Repeat failures before 5 min of stability: the fourth failure should exhaust the retry budget and stop the service. Verify there are no competing native processes.
5. Disconnect and reconnect Wi-Fi while the local API remains healthy. The native process must not restart. Repeat screen-off playback to validate recovery alongside power management.

Recovery restores availability for new requests; it does not guarantee seamless resumption of an interrupted stream. Android can still stop the whole app and impose screen-off Wi-Fi restrictions.

### Native administration: device verification

1. Under Settings → Users, create a regular test user, rename it and set a password. Verify client sign-in.
2. Under Manage → Permissions, restrict library access; disable and re-enable the account. Verify the client and web panel. The server must reject disabling, deleting or demoting the last administrator.
3. Start Quick Connect on the TV/client, enter its six-digit code in the app, select a user and authorize. Also test an expired code.
4. Create a test library, add a folder, rename and delete the library. Verify the media files are unchanged. To test conflicts, change the library or policy in the web panel while a native dialog is open.
5. Stop the server: native operations should be unavailable. The web panel remains available for avatars, playback preferences and other advanced features.

Operations reuse the authenticated API on `127.0.0.1`, without a proxy, new permissions or WebView. Passwords are not shown or persisted by the form.


### Metadata and catalog: device verification

- Under Settings → Metadata, configure TMDB and OpenSubtitles. Existing secrets are never populated; leave the key and password blank to preserve them. Clearing the username removes it. Explicit confirmed removal clears the TMDB key or all three OpenSubtitles credentials. The server requests a scan after settings change. Verify the settings in the web panel. The indicators show whether a key is configured, not whether the remote service accepted it.
- Conflict detection compares public fields and masked keys returned by the API; it cannot detect every change to a secret that remains configured. The app sends only edited fields and does not overwrite unrelated server settings.
- In Catalog, search titles/series/paths, choose a library and missing-data filter, and page forward/back. The summary is for the entire catalog; the result count matches the filters. Open Details to see the path, codecs, resolution, duration and size. Episodes are grouped by series within each page. The catalog is not a media player.
- Check titles with a cover, backdrop, both, or neither; tap each image and close using X and Back. The viewer preserves aspect ratio. Missing or invalid files show an unavailable state. The app uses one sequential thumbnail queue and one preview queue, accepts up to 12 MiB per temporary file and decodes sampled images (256 px in the list, 1600 px in the viewer); it does not run FFmpeg for this artwork.
- Leave the tab during a request and return; old results must be discarded. Stop the server while viewing Catalog and verify browsing is unavailable. Catalog requests do not run every five seconds; the interface retains no more than a single results page.
