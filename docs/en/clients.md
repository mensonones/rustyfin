# Clients

> 🇧🇷 [Leia em português](../clientes.md)

Rustyfin implements part of the Jellyfin 10.9 client API. This page records what was
**actually tested** and the quirks of each one.

## Status

| Client | Platform | Status |
|---|---|---|
| **Moonfin 3.x** | Android | Tested on a device: connection, sign-in, home, libraries, shows (season → episode), "Next up", Direct Play with seeking, HLS by bitrate limit, SRT subtitles, mark as watched and automatic discovery |
| **Moonfin for Tizen 3.1** | Samsung (Tizen 6) | Tested on a TV: sign-in, Direct Play and seeking. Seeking in HLS has not been tested on the TV yet |
| **Swiftfin** | iOS, tvOS | Not validated on a device yet |
| **Findroid** | Android | Not validated on a device yet |
| **Jellyfin Web 10.11.11** | Browser | Tested with Rustyfin running in Docker and reporting `10.10.0`. Sign-in, libraries, item details, playback and pause of an MP4 with H.264 and AAC |
| **Jellyfin Media Player 1.12.0** | Desktop | Requires the [web UI](configuration.md#jellyfin-web) at `/web/index.html`. Validation in the desktop app is pending |
| Client simulator | `tools/client_probe.py` | Discovery, sign-in, home screen, libraries, item details, playback with `Range`, marking items as watched and adding favorites |

Routes and features the server does not implement (plugins, SyncPlay, DLNA, games...) answer with empty lists or `404`,
which the apps handle without errors. `Moonfin/*` and `Plugins/*` return `404` on purpose, because the server plugin is
not installed.

## How to connect

1. Find the PC's IP (`ipconfig` on Windows, `ip addr` on Linux).
2. On Windows, allow the executable (or Docker) in the Firewall for the **private network**; the ports are `8096/tcp`
   and `7359/udp`.
3. In the app, add the server `http://<pc-ip>:8096` (or pick it from automatic discovery).
4. Sign in with a user. The initial `Admin` has no password: set one in `/admin` → **Users** before signing in from another device.

The phone or TV must be **on the same network** as the server.

### Connecting by IP on Windows

If Rustyfin opens on the PC but the phone cannot connect by IP, check the connection's profile on Windows. The firewall
rules created by the installer only apply to the **Private** profile. If the connection is on the **Public** profile,
those rules do not allow access.

On your home network or another trusted network, go to **Settings → Network & Internet**, open the properties of the
**Ethernet** or **Wi-Fi** connection the PC is using and select **Private network** under **Network profile type**.

In the phone's browser, open `http://<pc-ip>:8096/System/Info/Public` using the server's IP and port. If a JSON response
shows up, use the same address and port in the app, without the `/System/Info/Public` path.

### Automatic discovery

The server answers the UDP broadcast `who is JellyfinServer?` on port 7359 with its name and address.

- With **Docker**, set `RUSTYFIN_PUBLIC_URL` (for example `http://192.168.1.10:8096` in `.env`), because the container
  does not know the PC's IP.
- Moonfin **hides servers it already saved from the discovered list**. If the server does not show up, remove the old
  one.

## Quirks

### Moonfin for Samsung (Tizen)

- The TV's player only plays MP4 files well when the URL ends in `.mov` (the server already reports that), and only reads
  in chunks when the server does **not** send `DirectStreamUrl`. Rustyfin follows the same behavior as Jellyfin.
- The TV loads covers and backdrops with `<img>`, which **does not send a token**. The server serves them without a
  token to the local network (`RUSTYFIN_IMAGENS_ANONIMAS`, on by default); without that, covers show up broken.
- The TV sends its own profile ("Moonfin Tizen 6"); with `RUST_LOG=rustyfin=debug` the log shows the profile received
  and the decision made.
- If Direct Play fails, the app falls back to HLS after a while: slow to start and, if the file is re-encoded, with the
  full playlist to allow seeking.

### Moonfin for Android

- It shows the home highlights using each item's backdrop (`Backdrop`): without one, the server grabs a frame from the
  video.
- It uses a WebSocket at `/socket`; the server accepts it and ignores the messages.

### Any app

- To play, the app must be able to reach the server through the address **it** used to connect.
- Tokens are per device: changing the password or ending the session in the panel takes the device back to the sign-in
  screen.

Found an app that does not work? See [troubleshooting](troubleshooting.md) and open an *issue* with the app, the version
and the log excerpt.
