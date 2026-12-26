# Users and security

> 🇧🇷 [Leia em português](../usuarios-e-seguranca.md)

## Accounts

- On the first run, the **`Admin`** user is created **without a password**. Set a password in `/admin` → **Users**.
- Each user has their **own progress, favorites and "continue watching"**.
- Each user can access **all libraries** or only some of them (for example, a kids profile with only Movies).
- There is always at least **one active administrator** left: the server refuses to delete, disable or demote the last
  one.
- A user can be **disabled** (cannot sign in).
- Each user can have a **profile picture** (JPEG, PNG, WebP or GIF, up to 8 MB), uploaded from the app or the panel.

## Passwords and sign-in

- Passwords are stored with **Argon2**.
- Each sign-in creates a **per-device token**. The token is revoked when the password changes, the account is disabled,
  the user signs out or an administrator ends the session.
- **5 wrong passwords** block new attempts from that address and user for 5 minutes.
- **Accounts without a password:** regular users only sign in from the local network; an **administrator** without one,
  only on the server's own machine (and never when `RUSTYFIN_ADMIN_PASSWORD` is set).
- Idle devices can expire with `RUSTYFIN_TOKEN_TTL_DAYS` (by default, they never expire).

## Sessions and devices

`/admin` → **Sessions** shows the connected devices (name, app, user and last use). You can end one session or all of
them; an ended device goes back to the sign-in screen. The token is never shown or returned by the API.

## Admin panel

The panel (`/admin`) and the Jellyfin library routes (`/Library/VirtualFolders*`) follow these rules:

1. They only accept clients from a **private network or loopback** (10.x, 172.16-31.x, 192.168.x, 127.x, link-local,
   local IPv6).
2. If there is an **administrator with a password** or `RUSTYFIN_ADMIN_PASSWORD`, they require sign-in: HTTP Basic with
   an administrator's user name and password, or the token of an administrator signed in to the app.
3. With no password at all, the panel only opens on the server's own machine. With Docker your browser does not count as
   that machine: set `RUSTYFIN_ADMIN_PASSWORD`.
4. Requests from another page (`Origin` differing from `Host`) are refused; behind a proxy, keep the `Host` header.

Behind a *reverse proxy*, the server learns the client's real IP only through the proxies you list in
`RUSTYFIN_TRUSTED_PROXIES`; a request with proxy headers from someone not on the list is treated as coming from the
internet (no panel, no passwordless sign-in and no anonymous images). See [reverse proxy](reverse-proxy.md).

## What does not require a token

For the apps to work, some routes are public:

| Route | Reason |
|---|---|
| `GET /System/Info/Public`, `/System/Ping`, `/Branding/*`, `/QuickConnect/Enabled` | Discovery and the connection screen |
| `GET /`, `/web/*` | Redirect and public web UI files, only when `RUSTYFIN_WEB_DIR` is set |
| `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect`, `POST /Users/AuthenticateWithQuickConnect` | Quick Connect (see below) |
| `GET /Users/Public`, `POST /Users/AuthenticateByName` | Sign-in screen |
| User avatars (`/Users/{id}/Images/*`) | Apps load avatars on the sign-in screen |
| Covers and backdrops (`/Items/{id}/Images/*`), local network only | Apps that use `<img>` do not send a token (see below) |

Everything else (listings, details, streaming, playback, user administration) requires a valid token, accepted in
`Authorization: MediaBrowser Token="..."`, `X-Emby-Token`, `X-MediaBrowser-Token` or `api_key`/`ApiKey` in the URL.

**Covers and backdrops** (`GET /Items/{id}/Images/...`) open without a token **for local network clients**. Apps that
load images with `<img>`, such as Moonfin on Samsung TVs, cannot send headers, and Jellyfin also serves images without
sign-in. From outside the local network, or with `RUSTYFIN_IMAGENS_ANONIMAS=false`, images require a token. Only images
are open: listings, details, streaming and the rest still require a token. Since an anonymous image has no user,
per-library access does not filter covers: anyone on the local network who knows a title's ID can see its cover. For
HLS, the server includes `api_key` in the playlist and segment URLs for players that do not resend headers. Playback URLs
contain a credential and must be treated as private.

This is a **home network** server. If you expose it to the internet, use HTTPS through a *reverse proxy*, set strong
passwords and configure the proxy to leave the query string out of its logs.

## Logs

The request log only records the method and the path. Tokens and `api_key` values from URLs do not go into the logs.

## Reporting a security issue

Open an *issue* in the repository without details that would allow exploiting the flaw and ask for a private contact.

## Quick Connect

Sign in to an app (the TV, for example) without typing a user name and password with the remote: the app shows a
**six-digit code**, and you authorize it on a device that is already signed in (in an app that has a Quick Connect
screen, such as the official Jellyfin app) or in the panel, under **Users → Sign in on the TV with a code**. The app then
receives the sign-in of the user who authorized it.

- The code **is valid for 10 minutes** and works for **a single sign-in**; requests are kept in memory only (they
  disappear on restart).
- Requesting a code does not require sign-in, but **nothing gets in without someone authorizing it**: without the
  authorization, the app's secret is not exchanged for a token. Do not type a code you did not see appear on your own TV.
- There are limits: 5 pending requests per address and 100 for the whole server.
- An administrator can authorize for another user; other users only for themselves.
- To turn it off, `RUSTYFIN_QUICK_CONNECT=0`.
