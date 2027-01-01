# Rustyfin on OpenWrt and embedded Linux (experimental)

The `linux-aarch64-musl` package (ARM64, static ELF) may work on Linux systems without glibc, such as OpenWrt. The existing `linux-armv7` package uses musl hard-float on 32-bit ARMv7. **No MIPS build or guarantee for every firmware/CPU.** Native ARM64 Linux CI is not a substitute for testing on a real router.

## Before installing

- Use an ARM64 device (`uname -m` prints `aarch64`) or compatible hard-float ARMv7. No firmware replacement is needed.
- Prefer starting with 512 MiB RAM or more, a USB drive with a Linux filesystem (e.g. ext4), and a spare router. This is a starting recommendation, not a measured requirement; monitor RAM, temperature, latency and routing stability.
- Verify the package, hash and attestation as described in [native installation](native-install.md). From v0.56.0, ARM64 musl has its own package alongside ARM64 GNU.
- Install a compatible `ffprobe` from the firmware's package repository if available. Without it, media codec/duration metadata may be incomplete. Serving original files does not require FFmpeg.

## Low-resource profile

`packaging/embedded/rustyfin.env.example` also works on regular Linux: set data and media directories, export the example variables and launch the binary under an unprivileged account. The profile sets four SQLite connections, two Tokio worker threads, one concurrent file probe, disables file watching, periodic scans (initial/manual scans remain), AniList and trickplay, and sets a 64 MiB recreatable-cache budget. Existing scan settings in the database override the environment: on migration, set the scan interval to 0 in the panel.

`RUSTYFIN_DIRECT_PLAY_ONLY=1` prevents launching FFmpeg, including remux, transcoding, preparation, subtitle extraction/conversion and thumbnail creation. Original artwork, existing caches and unconverted external subtitles remain available. Clients must support the file's container and codecs; incompatible files may fail. This is not a global memory/disk cap; permanent data, metadata and caches outside this budget can grow. Existing installations keep their defaults.

## procd service (manual)

1. Mount external storage at `/mnt/rustyfin` and verify the actual mount (not just a directory): `grep ' /mnt/rustyfin ' /proc/mounts`. Do not continue without it.
2. Create a dedicated `rustyfin` service group and account with a nonzero UID and no login. For example, if shadow account tools are installed from your firmware's official repository:

   ```sh
   groupadd -r rustyfin
   useradd -r -M -g rustyfin -s /bin/false rustyfin
   id rustyfin
   ```

3. In the unpacked release directory, as administrator, copy files onto the **mounted drive**:

   ```sh
   mkdir -p /mnt/rustyfin/bin /mnt/rustyfin/data /mnt/rustyfin/media
   cp rustyfin /mnt/rustyfin/bin/
   chmod 755 /mnt/rustyfin/bin/rustyfin
   chown rustyfin:rustyfin /mnt/rustyfin/data
   chmod 700 /mnt/rustyfin/data
   cp packaging/openwrt/rustyfin.init /etc/init.d/rustyfin
   chmod 755 /etc/init.d/rustyfin
   # First installation only: preserve existing settings.
   umask 077
   test -e /etc/config/rustyfin || cp packaging/openwrt/rustyfin.config /etc/config/rustyfin
   chmod 600 /etc/config/rustyfin
   ```

4. Give the service account read access to media (and traversal rights on parent directories). Generate a unique ID once (`tr -d '-' </proc/sys/kernel/random/uuid`). Edit `/etc/config/rustyfin` to set `server_id` and `enabled '1'`. The default host is loopback only. For LAN clients, configure the router's explicit private IP in `host` and a strong `admin_password`. Do not type passwords on the command line. The service does not open firewall ports or change routing; keep the port inaccessible from WAN. Also configure the separate Jellyfin Admin user password in the panel. `media_dirs` accepts comma-separated absolute paths, defaulting to `/mnt/rustyfin/media`. Never use system directories as media.

5. Start and inspect:

   ```sh
   /etc/init.d/rustyfin start
   /etc/init.d/rustyfin status
   logread -e rustyfin
   ```

   Access `http://LAN-IP:8097/admin` after configuring host and password; on loopback, use local access. Verify **Direct Play only** in the panel. Trigger a manual scan after adding files. Once stable, enable autostart with `/etc/init.d/rustyfin enable`. If USB storage is not mounted at boot, the service refuses to start: mount it and start manually.

6. Stop with `/etc/init.d/rustyfin stop` before unmounting; disable with `/etc/init.d/rustyfin disable`. To update, stop first, preserve the data directory and make an [offline backup](configuration.md). Removing the service does not require deleting media or configuration.

## Additional protection against drive disconnects

From v0.57.0, set `option require_marker '1'` in `/etc/config/rustyfin` **after** creating `.rustyfin-media` in every actually mounted media root (e.g. `touch /mnt/rustyfin/media/.rustyfin-media`). Restart the service. The option is disabled by default to avoid blocking existing installations without markers. See [removable media protection](configuration.md#protecting-removable-and-network-media) for details and limitations.

## Pending validation

CI: the ARM64 musl build checks ELF architecture and absence of dynamic loader/libraries, starts the server, probes synthetic media with a simulated FFprobe, negotiates Direct Play, confirms HTTP 206/Range and ensures FFmpeg is never called. procd is tested with simulated functions. Boot, USB mounts, actual resource use, long playback and routing impact still require real OpenWrt hardware.
