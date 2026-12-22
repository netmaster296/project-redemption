// Project Redemption Co-op Master Lobby Directory — Cloudflare Worker (free tier ready).
//
// Implements the exact same `/api/v1/lobbies` REST API as `redemption-lobby`.
// Deploy with a Durable Object binding (`LOBBIES`) for consistent global state, or use
// `redemption-lobby` on any VPS / Fly.io / Docker host.
//
// wrangler.toml snippet:
//   name = "redemption-lobby"
//   main = "lobby-worker.js"
//   compatibility_date = "2026-01-01"
//   [[durable_objects.bindings]]
//   name = "LOBBIES"
//   class_name = "LobbyDirectory"
//   [[migrations]]
//   tag = "v1"
//   new_sqlite_classes = ["LobbyDirectory"]

const TTL_MS = 45_000;
const MAX_LOBBIES = 500;
const MAX_PER_IP = 4;

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, X-Lobby-Token",
  "Content-Type": "application/json",
};

function json(obj, status = 200) {
  return new Response(JSON.stringify(obj), { status, headers: CORS });
}

function sanitizeHex(s) {
  return String(s || "").trim().replace(/[^0-9a-fA-F]/g, "").slice(0, 32).toLowerCase();
}

function clampText(s, max) {
  return String(s || "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, max);
}

export class LobbyDirectory {
  constructor() {
    this.lobbies = new Map();
  }

  prune() {
    const cutoff = Date.now() - TTL_MS;
    for (const [id, entry] of this.lobbies) {
      if (entry.updatedAt < cutoff) this.lobbies.delete(id);
    }
  }

  async fetch(request) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS });
    }
    this.prune();
    const url = new URL(request.url);
    const path = url.pathname;

    if (request.method === "GET" && path === "/health") {
      return json({ ok: true, lobbies: this.lobbies.size });
    }

    if (request.method === "GET" && path === "/api/v1/lobbies") {
      const list = Array.from(this.lobbies.values())
        .sort((a, b) => a.lobby_name.toLowerCase().localeCompare(b.lobby_name.toLowerCase()))
        .map(({ token, updatedAt, public_ip, ...pub }) => ({
          ...pub,
          address: public_ip.includes(":") ? `[${public_ip}]:${pub.tcp_port}` : `${public_ip}:${pub.tcp_port}`,
        }));
      return json({ lobbies: list });
    }

    if (request.method === "POST" && path === "/api/v1/lobbies") {
      let body;
      try {
        body = await request.json();
      } catch {
        return json({ ok: false, error: "invalid JSON" }, 400);
      }
      const lobby_id = sanitizeHex(body.lobby_id);
      const tcp_port = Number(body.tcp_port) | 0;
      if (!lobby_id) return json({ ok: false, error: "missing lobby_id" }, 400);
      if (tcp_port < 1 || tcp_port > 65535) return json({ ok: false, error: "invalid tcp_port" }, 400);

      const clientIp =
        request.headers.get("CF-Connecting-IP") ||
        (request.headers.get("X-Forwarded-For") || "").split(",")[0].trim() ||
        "127.0.0.1";

      const existing = this.lobbies.get(lobby_id);
      let token;
      if (existing) {
        if (existing.token !== String(body.token || "")) {
          return json({ ok: false, error: "lobby_id already registered with another token" }, 403);
        }
        token = existing.token;
      } else {
        if (this.lobbies.size >= MAX_LOBBIES) {
          return json({ ok: false, error: "directory at capacity" }, 503);
        }
        let sameIp = 0;
        for (const e of this.lobbies.values()) {
          if (e.public_ip === clientIp) sameIp++;
        }
        if (sameIp >= MAX_PER_IP) {
          return json({ ok: false, error: "too many lobbies from this IP" }, 429);
        }
        const bytes = new Uint8Array(16);
        crypto.getRandomValues(bytes);
        token = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
      }

      this.lobbies.set(lobby_id, {
        lobby_id,
        token,
        public_ip: clientIp,
        tcp_port,
        lobby_name: clampText(body.lobby_name || "Co-op Lobby", 64),
        host_name: clampText(body.host_name || "Host", 48),
        module: clampText(body.module || "", 32),
        players: Math.max(1, Math.min(16, Number(body.players) || 1)),
        max_players: Math.max(2, Math.min(16, Number(body.max_players) || 3)),
        has_password: Boolean(body.has_password),
        hotjoin: body.hotjoin !== false,
        fingerprint: sanitizeHex(body.fingerprint || "0"),
        build: clampText(body.build || "", 64),
        protocol: Math.max(1, Math.min(65535, Number(body.protocol) || 3)),
        updatedAt: Date.now(),
      });
      return json({ ok: true, lobby_id, token, public_ip: clientIp });
    }

    if (request.method === "DELETE" && path.startsWith("/api/v1/lobbies/")) {
      const lobby_id = sanitizeHex(path.slice("/api/v1/lobbies/".length));
      const existing = this.lobbies.get(lobby_id);
      if (!existing) return json({ ok: false, error: "lobby not found" }, 404);
      const token = request.headers.get("X-Lobby-Token") || "";
      if (existing.token !== token) return json({ ok: false, error: "invalid token" }, 403);
      this.lobbies.delete(lobby_id);
      return json({ ok: true });
    }

    return json({ ok: false, error: "not found" }, 404);
  }
}

export default {
  async fetch(request, env) {
    const id = env.LOBBIES.idFromName("global");
    return env.LOBBIES.get(id).fetch(request);
  },
};
