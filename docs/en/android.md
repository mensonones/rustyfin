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
   - Manages `PowerManager.PARTIAL_WAKE_LOCK` (always with a 15-minute safety timeout) and `WifiManager.WIFI_MODE_FULL_LOW_LATENCY` on demand according to the selected power profile (**Eco**, **Balanced**, or **Performance**), releasing locks when idle and triggering automatic thermal throttling on overheating (`>= 45 °C` or `THERMAL_STATUS_SEVERE`).
   - It explicitly tracks service states (`PARADO`, `INICIANDO`, `ATIVO`, `PARANDO`): it only marks the server as
     **RUNNING** after an HTTP 200 response from `/System/Ping`, and safely supports stopping/canceling during startup.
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

- `RUSTYFIN_TRICKPLAY=0` (avoids generating hundreds of seek thumbnails in the background)
- `RUSTYFIN_MAX_TRANSCODES=1` (limits simultaneous transcodes on the CPU)
- `RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download` (editable with the visual picker in the app)

> **Updates:** starting with 0.37.1, the release APK is always signed with the same key. If you have an earlier
> version installed, uninstall the app once before installing 0.37.1 (older versions were signed with a different key
> in each release, and Android refuses to update). Uninstalling erases the app's database (libraries, users and
> progress); media folders are not touched.

On the app screen (Material Design 3 interface with 4 tabs):

- **Home:** start/stop controls, server address updated automatically when switching Wi-Fi/Ethernet (tap to copy or use **Share**), **QR Code** to connect other devices, library overview (movies, shows, episodes, users), and battery/temperature/encoder status.
- **Libraries:** every library in `/admin`, with **Scan now**, **New library** creation, and multi-folder management (**Add folder**, **Replace** with confirmation, and **Remove**).
- **Sessions:** connected devices, transcoding summary, and **Disconnect** / **Disconnect all** controls.
- **Settings:** battery & performance profiles (**Eco**, **Balanced**, **Performance**), experimental video encoder selector (**Software `libx264`** or **MediaCodec HW** with automatic fallback to `libx264`), optional **Jellyfin Web** folder (`RUSTYFIN_WEB_DIR`), announced Jellyfin API compatibility version (`RUSTYFIN_JELLYFIN_VERSION`), inline editing for server name, scan interval, and max simultaneous transcodes; TMDB and OpenSubtitles status; users list; one-tap **Test connectivity & clients** (local API, LAN, UDP `7359`, Jellyfin client routes, active video encoder, and `/web/`) with copyable report; and disk-rotated **Server logs** (up to 512 KB) with **Copy last 100 lines**.

---

## 6. Quick test through ADB (without the APK)

If you just want to test the bare binary directly on a device connected over USB (without the Foreground Service):

```powershell
adb shell mkdir -p /data/local/tmp/rustyfin-app/data
adb push target\aarch64-linux-android\release\rustyfin /data/local/tmp/rustyfin-app/rustyfin
adb shell "chmod +x /data/local/tmp/rustyfin-app/rustyfin"
adb shell "cd /data/local/tmp/rustyfin-app && RUSTYFIN_DATA_DIR=/data/local/tmp/rustyfin-app/data RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download RUSTYFIN_TRICKPLAY=0 ./rustyfin"
```
