# Reverse proxy and access from outside your home

> 🇧🇷 [Leia em português](../proxy-reverso.md)

Rustyfin works behind a reverse proxy (nginx, Caddy, Traefik...), which provides HTTPS and an address like
`https://media.example.com`. The Jellyfin apps only need that address.

## What changes: the client's IP

Several rules depend on the client being on the **local network**: the `/admin` panel, signing in as a user **without a
password** and covers without a token. Behind a proxy, the connection always comes from the proxy, and without care every
visitor from the internet would look like they are on the local network. That is why the server follows these rules:

1. **Only the proxies in `RUSTYFIN_TRUSTED_PROXIES` may report the client's IP**, through `X-Forwarded-For` (or
   `X-Real-IP`). With several hops, the first address from right to left that is not one of your proxies wins; whatever
   the client writes on the left does not count.
2. **Proxy headers coming from an untrusted sender** (`X-Forwarded-For`, `X-Real-IP`, `Forwarded`...) make the request
   count as **from the internet**. If you forget to configure it, the result is a closed panel, never an open one. The
   log warns once, asking you to add the proxy's address to `RUSTYFIN_TRUSTED_PROXIES`.
3. **A trusted proxy that does not report the client** also leaves the request as external. The proxy must send
   `X-Forwarded-For` or `X-Real-IP` (the examples below do).

```text
RUSTYFIN_TRUSTED_PROXIES=192.168.1.10          # a proxy on another device, or the PC's own network IP
RUSTYFIN_TRUSTED_PROXIES=172.28.0.10           # proxy in another Docker container: its fixed IP (see the note below)
```

> **Proxy in a Docker container:** give the proxy a **fixed IP** on a network you created (`ipam` in compose) and trust
> **only that IP**, not the whole network. Direct access to Rustyfin's published port arrives with the network's
> *gateway* IP (for example `172.28.0.1`); if the whole network is trusted, that direct access becomes a "proxy without
> headers" and the panel is refused even for you on `localhost`.

> **Proxy on the same PC:** point `proxy_pass` at the **PC's network IP** (`http://192.168.1.10:8096`) and trust that IP,
> instead of trusting `127.0.0.1`. That way, whoever opens `http://localhost:8096/admin` directly on the PC is still
> recognized as local (and the tray icon can still shut the server down gracefully).

## Proxy inside the local network (the most common case at home)

If the proxy is also on your network and devices reach it through an internal name (local DNS pointing
`media.example.com` at the proxy's IP), **clients are still on the local network**: the proxy passes their IP in
`X-Forwarded-For`, and with the proxy in `RUSTYFIN_TRUSTED_PROXIES` everything works as with direct access (panel,
passwordless sign-in, covers). Without the variable, the server does not trust the header and **treats everything that
goes through the proxy as coming from the internet**: the app connects, but users without a password cannot sign in,
covers disappear and the panel does not open through that address. The log warns on the first request. The panel also
opens through the direct address (`http://server-IP:8096/admin`).

In this scenario, the **"Could not connect to server" failure happens before sign-in**, that is, before any Rustyfin
rule. It is almost always the certificate (an internal name with a certificate from your own authority, which iOS and
TVs do not know, or a certificate without the full chain) or the proxy pointing at the wrong destination. Run
`tools/testar_proxy.py` from a device on the same network.

## What stays local-only, on purpose

- **The `/admin` panel and `/Library/VirtualFolders`** do not open from the internet. Administer through the local
  network or a VPN (WireGuard, Tailscale) that puts you on your home network.
- **Passwordless sign-in:** users without a password only sign in from the local network. **Set a password for every
  user who will connect from outside.**
- **Covers without a token** only for the local network; from outside, the app must be signed in.

## Before opening it to the internet

1. A password on **every** user (panel → Users). The server limits attempts per user and real IP.
2. HTTPS on the proxy (Caddy and Traefik get the certificate on their own; with nginx, use yours).
3. Only port 443 (and 80, if the proxy renews certificates through it) on the router, pointing at the **proxy**, never
   at Rustyfin's port 8096.
4. Remember that the public user list (`/Users/Public`) shows user names, as in Jellyfin.

## nginx

```nginx
# in http { ... }: keeps the WebSocket (/socket) connection when the client asks for an upgrade
map $http_upgrade $connection_upgrade { default upgrade; '' close; }

server {
    listen 443 ssl http2;
    server_name media.example.com;
    # ssl_certificate / ssl_certificate_key ...

    client_max_body_size 20m;          # profile picture upload

    location / {
        proxy_pass http://192.168.1.10:8096;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;   # overwrite: only the IP nginx saw
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;

        # Video: no buffering, and time for ffmpeg to produce the first HLS segment
        proxy_buffering off;
        proxy_request_buffering off;
        proxy_read_timeout 600s;
        proxy_send_timeout 600s;
    }
}
```

## Caddy

```caddy
media.example.com {
    reverse_proxy 192.168.1.10:8096 {
        flush_interval -1
    }
}
```

Caddy already sends `X-Forwarded-For` (with the IP it saw), gets the certificate on its own and supports WebSocket.

## Traefik (Docker)

```yaml
services:
  rustyfin:
    # ... (the service from the project's compose file)
    environment:
      RUSTYFIN_TRUSTED_PROXIES: 172.28.0.10        # Traefik's fixed IP on a Docker network with ipam (not the whole network)
    labels:
      - traefik.enable=true
      - traefik.http.routers.media.rule=Host(`media.example.com`)
      - traefik.http.routers.media.entrypoints=websecure
      - traefik.http.routers.media.tls.certresolver=letsencrypt
      - traefik.http.services.media.loadbalancer.server.port=8096
```

Traefik sends `X-Forwarded-For` by default. If there is another proxy (such as Cloudflare) in front of it, configure
`forwardedHeaders.trustedIPs` on Traefik's *entrypoint* with that proxy's IPs; otherwise it drops the incoming header.

## Nginx Proxy Manager

Widely used at home and with Docker. In the *Proxy Host*:

- **Forward Hostname / IP** and **Port**: the PC's network IP and `8096` (or the container name, if they are on the same
  Docker network). For **Scheme**, `http`.
- Turn on **Websockets Support** and **Block Common Exploits** (optional). Do not turn on **Cache Assets**.
- **SSL** tab: a valid certificate for the name, with **Force SSL** and **HTTP/2**.
- **Advanced** tab (paste into *Custom Nginx Configuration*):

```nginx
proxy_buffering off;
proxy_request_buffering off;
proxy_read_timeout 600s;
proxy_send_timeout 600s;
client_max_body_size 20m;
```

NPM already sends `X-Forwarded-For` and `X-Real-IP`. In `RUSTYFIN_TRUSTED_PROXIES`, put the IP (or, on a Docker network,
something like `172.28.0.10`, the container's fixed IP) **from which NPM connects to Rustyfin**.

## Networks where everything must go through port 443

On networks that only allow outbound port 443 (companies, schools, or rules like "TVs and machines only talk 443 to the
servers"), everything must go through the proxy, and Rustyfin already behaves that way: the app uses **a single HTTPS
origin** (API, images, video and WebSocket, all at the same address and port). There is no second port, and nothing
opens a direct connection to the server. The only thing left out is automatic discovery (UDP 7359), which does not go
through a proxy: type the address in the app.

## In the apps

Use the proxy's full address (`https://media.example.com`, without a port and without a trailing slash). Automatic
discovery (UDP) only works on the local network and does not go through a proxy. `RUSTYFIN_PUBLIC_URL` is only used for
discovery and does not need to change.

The iOS app (Jellyfin and Swiftfin) only shows **"Could not connect to server"** for any failure: DNS, invalid
certificate, a proxy returning 502 or some other page, a redirect. To find out which, run this from a device outside the
network, with the same address:

```bash
python tools/testar_proxy.py https://media.example.com
python tools/testar_proxy.py https://media.example.com --usuario ana --senha 'my-password'   # also sign-in, Range and WebSocket
```

It repeats what the app does (DNS, TLS, `/System/Info/Public`, sign-in, a `Range` request and the WebSocket) and tells
you, for each failure, what usually causes it. Four causes account for most cases:

1. A **certificate** iOS does not accept (self-signed, different name, missing the full chain). The app refuses silently.
2. **The proxy answers for another site** (the wrong virtual host returns the proxy's default page, or a 404).
3. **502/504**: the proxy cannot reach Rustyfin (wrong destination IP or port, or another Docker network).
4. **A service in front** (Cloudflare, WAF, basic auth on the proxy): the app does not send cookies or pass challenges.

## Limits

- A **subpath** (`https://example.com/media/`) is not supported: the panel and the HLS playlists use absolute paths. Use
  a subdomain.
- The proxy must not cache responses from `/Videos`, `/Audio` or `/Items/.../Images` (they are per user).

## If something goes wrong

| Symptom | Likely cause |
|---|---|
| The iOS app says "Could not connect to server" | Run `python tools/testar_proxy.py https://your-address`: it tells you whether it is DNS, the certificate, the proxy (502) or the wrong site |
| The panel answers that it is only available on the local network, even for you | The proxy is not in `RUSTYFIN_TRUSTED_PROXIES` (see the warning in the log), or it does not send `X-Forwarded-For` |
| No user without a password can sign in from outside | That is on purpose: set a password |
| Video stalls at the start or cuts off | `proxy_buffering off` and high `proxy_read_timeout` values in nginx |
| The app does not connect over WebSocket | `Upgrade` and `Connection` are missing on the proxy |
