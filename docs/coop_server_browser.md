# Project Redemption Co-op Server Browser & Master Lobby Directory

Project Redemption supports drop-in **Replica Co-op** with a built-in in-game **Server Browser**, **LAN / VPN auto-discovery**, **password-protected lobbies**, **live Hotjoin**, **automatic UPnP router port-forwarding**, and an optional **Public Master Lobby Directory** for internet play.

## In-Game Flow (`redemption.exe`)

1. Launch `redemption.exe` and click **Co-op** on the Main Menu.
2. **Hosting a game:**
   - Open **Lobby Settings** to configure:
     - **Lobby Name** (displayed in the Server Browser)
     - **Password** (optional — verified via domain-separated SHA-256 hash; never sent in plaintext over discovery beacons or HTTP directory listings)
     - **Hotjoin** (`Enabled` or `Locked` — hosts can also press **`F8`** live in-game at any time to lock or reopen hotjoin)
     - **Listing** (`Public + LAN` or `LAN Only`)
     - **UPnP Forward** (`On` or `Off` — automatically requests a TCP port mapping from your router's UPnP IGD gateway while hosting, and removes it on exit)
     - **Directory URL** (optional `http://` or `https://` URL of a master lobby directory server)
   - Click **Host a New Game** (starts Character Creation and hosts `001ebo` immediately) or **Host from Save** (loads any existing save with hotjoin enabled).
3. **Joining a game:**
   - Open **Server Browser**.
   - Live lobbies on your **LAN** or **virtual LAN** (Radmin VPN, Tailscale, ZeroTier, Hamachi) appear automatically via UDP discovery port `5122` (`[LAN]`).
   - Public internet lobbies appear automatically (`[NET]`) via the built-in default community directory (`https://redemption-lobby.project-redemption.workers.dev`). You can also override **Directory URL** in **Lobby Settings** to point at your own self-hosted `redemption-lobby` instance, or toggle **Listing: LAN Only** / set a **Password (`LOCK`)** for private sessions.
   - Click a lobby (or enter/paste a **Direct IP**), enter the **Password** if the lobby shows `LOCK`, and click **Join Selected Lobby**.
   - If you don't have a guest character yet and the host has no free party companion, Character Creation opens automatically so your custom hero drops straight into the host's live session.

## Ports & Networking

| Port | Protocol | Purpose |
| :--- | :--- | :--- |
| `5121` (configurable) | TCP | Replica co-op gameplay, save download, password verification, hotjoin |
| `5122` | UDP | Local LAN / VPN server browser discovery beacons (`PRCB` / `PRCQ`) |
| `5123` (default) | TCP (HTTP) | Optional self-hosted `redemption-lobby` public directory server |

## Running a Public Master Lobby Directory (Phase 2)

Project Redemption ships pre-configured with a free, lightweight community directory at **`https://redemption-lobby.project-redemption.workers.dev`** (zero game traffic passes through it—only JSON lobby listings with 45-second TTLs; actual gameplay stays 100% peer-to-peer over TCP `5121`). You can also self-host your own directory at any time:

The master directory is an ultra-lightweight listing service (hosts send 15-second heartbeats; clients poll `GET /api/v1/lobbies`). Game traffic still connects peer-to-peer to the host's TCP port (`5121`).

### Option A: Self-Host `redemption-lobby` (Zero Dependencies, Rust)

Build and run the included binary on any VPS, home server, or LAN box:

```bash
cargo build --release -p tsl-lobby
./target/release/redemption-lobby --bind 0.0.0.0:5123
```

CLI flags:
- `--bind ADDR:PORT` — listen address (default `0.0.0.0:5123`)
- `--ttl SECONDS` — prune silent lobbies after `SECONDS` (default `45`)
- `--max-lobbies N` — global cap (default `512`)
- `--max-per-ip N` — per-IP anti-spam cap (default `8`)
- `--no-proxy-headers` — ignore `CF-Connecting-IP` / `X-Forwarded-For` when not behind a reverse proxy

Players paste `http://<your-server>:5123` (or `https://<your-domain>` behind nginx/Caddy) into **Co-op -> Lobby Settings -> Directory URL** (or pass `--coop-directory URL`).

### Option B: Free Global HTTPS via Cloudflare Workers (`docs/lobby-worker.js`)

[`docs/lobby-worker.js`](lobby-worker.js) implements the exact same REST API (`GET /health`, `GET /api/v1/lobbies`, `POST /api/v1/lobbies`, `DELETE /api/v1/lobbies/<id>`) using a single Durable Object with zero external packages.

1. Create a `wrangler.toml` pointing to `docs/lobby-worker.js` with a Durable Object binding `LOBBIES` (`class_name = "LobbyDirectory"`).
2. Run `npx wrangler deploy`.
3. Paste the resulting `https://<worker>.workers.dev` URL into **Co-op -> Lobby Settings -> Directory URL** (or pass `--coop-directory https://<worker>.workers.dev`).

## REST API Contract

- `GET /health` -> `{"ok":true,"lobbies":N}`
- `GET /api/v1/lobbies` -> `{"lobbies":[{"lobby_id", "address", "lobby_name", "host_name", "module", "players", "max_players", "tcp_port", "has_password", "hotjoin", "fingerprint", "build", "protocol"}, ...]}`
- `POST /api/v1/lobbies` -> registers or refreshes a lobby; returns `{"lobby_id", "token", "address", "ttl_secs"}` (caller IP is auto-detected from the connection or reverse-proxy header).
- `DELETE /api/v1/lobbies/<lobby_id>` (with `X-Lobby-Token: <token>`) -> removes the lobby immediately on clean host shutdown.
