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
const MAX_BODY_BYTES = 16 * 1024;
const RATE_WINDOW_MS = 10_000;
const RATE_MAX_REQUESTS = 120;
const MAX_RATE_IPS = 4096;
const HEX_ID_RE = /^[0-9a-fA-F]{1,32}$/;
const STORAGE_PREFIX = "lobby:";

const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, X-Lobby-Token",
  "Content-Type": "application/json",
  "X-Content-Type-Options": "nosniff",
  "Content-Security-Policy": "default-src 'none'",
  "Cache-Control": "no-store",
};

function json(obj, status = 200) {
  return new Response(JSON.stringify(obj), { status, headers: CORS });
}

function validateHexId(s) {
  if (typeof s !== "string") return null;
  const trimmed = s.trim();
  if (!HEX_ID_RE.test(trimmed)) return null;
  return trimmed.toLowerCase();
}

function clampText(s, max) {
  return String(s ?? "")
    .replace(/[\u0000-\u001f\u007f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, "")
    .trim()
    .slice(0, max);
}

function isValidIpv4(ip) {
  const parts = ip.split(".");
  if (parts.length !== 4) return false;
  for (const part of parts) {
    if (!/^(0|[1-9][0-9]{0,2})$/.test(part)) return false;
    const n = Number(part);
    if (n < 0 || n > 255) return false;
  }
  return true;
}

function isValidIpv6(ip) {
  if (!ip || ip.length > 45 || !/^[0-9a-fA-F:.]+$/.test(ip)) return false;
  const halves = ip.split("::");
  if (halves.length > 2) return false;

  const parseGroups = (side) => {
    if (!side) return [];
    const tokens = side.split(":");
    const groups = [];
    for (let i = 0; i < tokens.length; i++) {
      const tok = tokens[i];
      if (tok.includes(".")) {
        if (i !== tokens.length - 1 || !isValidIpv4(tok)) return null;
        groups.push("0", "0");
      } else if (/^[0-9a-fA-F]{1,4}$/.test(tok)) {
        groups.push(tok);
      } else {
        return null;
      }
    }
    return groups;
  };

  if (halves.length === 1) {
    const g = parseGroups(halves[0]);
    return g !== null && g.length === 8;
  }
  const left = parseGroups(halves[0]);
  const right = parseGroups(halves[1]);
  if (left === null || right === null) return false;
  return left.length + right.length < 8;
}

function isValidIp(ip) {
  if (typeof ip !== "string") return false;
  const s = ip.trim();
  return isValidIpv4(s) || isValidIpv6(s);
}

function resolveClientIp(request, env) {
  const cfIp = request.headers.get("CF-Connecting-IP");
  if (cfIp && isValidIp(cfIp)) return cfIp.trim();

  if (env && env.TRUST_XFF === "1") {
    const xff = (request.headers.get("X-Forwarded-For") || "").split(",")[0].trim();
    if (xff && isValidIp(xff)) return xff;
  }
  return "127.0.0.1";
}

function parseStrictInt(val, defaultVal, min, max, required = false) {
  if (val === undefined || val === null) {
    return required ? null : defaultVal;
  }
  if (typeof val !== "number" || !Number.isInteger(val)) {
    return null;
  }
  if (val < min || val > max) {
    return required ? null : Math.max(min, Math.min(max, val));
  }
  return val;
}

function constantTimeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string") return false;
  const enc = new TextEncoder();
  const ba = enc.encode(a);
  const bb = enc.encode(b);
  if (ba.length !== bb.length) return false;
  if (typeof crypto !== "undefined" && crypto.subtle && typeof crypto.subtle.timingSafeEqual === "function") {
    return crypto.subtle.timingSafeEqual(ba, bb);
  }
  let diff = 0;
  for (let i = 0; i < ba.length; i++) {
    diff |= ba[i] ^ bb[i];
  }
  return diff === 0;
}

export class LobbyDirectory {
  constructor(state, env) {
    this.state = state || null;
    this.env = env || null;
    this.lobbies = new Map();
    this.rateLimits = new Map();
    this._loaded = false;
    this._loading = null;
  }

  async ensureLoaded() {
    if (this._loaded || !this.state || !this.state.storage) {
      this._loaded = true;
      return;
    }
    if (!this._loading) {
      const load = async () => {
        const stored = await this.state.storage.list({ prefix: STORAGE_PREFIX });
        for (const [key, entry] of stored) {
          if (entry && typeof entry === "object" && typeof entry.lobby_id === "string") {
            this.lobbies.set(key.slice(STORAGE_PREFIX.length), entry);
          }
        }
        this._loaded = true;
      };
      this._loading = typeof this.state.blockConcurrencyWhile === "function"
        ? this.state.blockConcurrencyWhile(load)
        : load();
    }
    await this._loading;
  }

  checkRateLimit(ip) {
    const now = Date.now();
    if (this.rateLimits.size >= MAX_RATE_IPS && !this.rateLimits.has(ip)) {
      for (const [k, rec] of this.rateLimits) {
        if (now - rec.start >= RATE_WINDOW_MS) this.rateLimits.delete(k);
      }
      if (this.rateLimits.size >= MAX_RATE_IPS) return false;
    }
    const rec = this.rateLimits.get(ip);
    if (!rec || now - rec.start >= RATE_WINDOW_MS) {
      this.rateLimits.set(ip, { start: now, count: 1 });
      return true;
    }
    if (rec.count >= RATE_MAX_REQUESTS) return false;
    rec.count += 1;
    return true;
  }

  async prune() {
    const cutoff = Date.now() - TTL_MS;
    const expired = [];
    for (const [id, entry] of this.lobbies) {
      if (entry.updatedAt < cutoff) {
        this.lobbies.delete(id);
        expired.push(STORAGE_PREFIX + id);
      }
    }
    if (expired.length > 0 && this.state && this.state.storage) {
      await this.state.storage.delete(expired);
    }
  }

  async alarm() {
    await this.ensureLoaded();
    await this.prune();
    if (this.lobbies.size > 0 && this.state && this.state.storage && typeof this.state.storage.setAlarm === "function") {
      await this.state.storage.setAlarm(Date.now() + TTL_MS);
    }
  }

  async fetch(request) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS });
    }
    await this.ensureLoaded();
    await this.prune();

    const clientIp = resolveClientIp(request, this.env);
    if (!this.checkRateLimit(clientIp)) {
      return json({ ok: false, error: "rate limit exceeded" }, 429);
    }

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
      const clHeader = request.headers.get("Content-Length");
      if (clHeader !== null) {
        if (!/^\d+$/.test(clHeader.trim())) {
          return json({ ok: false, error: "invalid Content-Length" }, 400);
        }
        if (Number(clHeader.trim()) > MAX_BODY_BYTES) {
          return json({ ok: false, error: "request too large" }, 413);
        }
      }

      let raw;
      try {
        raw = await request.text();
      } catch {
        return json({ ok: false, error: "invalid body" }, 400);
      }
      if (new TextEncoder().encode(raw).length > MAX_BODY_BYTES) {
        return json({ ok: false, error: "request too large" }, 413);
      }

      let body;
      try {
        body = JSON.parse(raw);
      } catch {
        return json({ ok: false, error: "invalid JSON" }, 400);
      }
      if (!body || typeof body !== "object" || Array.isArray(body)) {
        return json({ ok: false, error: "JSON body must be an object" }, 400);
      }

      if (typeof body.lobby_id !== "string" || body.lobby_id.trim() === "") {
        return json({ ok: false, error: "missing lobby_id" }, 400);
      }
      const lobby_id = validateHexId(body.lobby_id);
      if (!lobby_id) {
        return json({ ok: false, error: "invalid lobby_id" }, 400);
      }

      const tcp_port = parseStrictInt(body.tcp_port, null, 1, 65535, true);
      if (tcp_port === null) {
        return json({ ok: false, error: "invalid tcp_port" }, 400);
      }

      const max_players = parseStrictInt(body.max_players, 3, 2, 16, false);
      if (max_players === null) {
        return json({ ok: false, error: "invalid max_players" }, 400);
      }
      const players = parseStrictInt(body.players, 1, 1, max_players, false);
      if (players === null) {
        return json({ ok: false, error: "invalid players" }, 400);
      }
      const protocol = parseStrictInt(body.protocol, 3, 1, 65535, false);
      if (protocol === null) {
        return json({ ok: false, error: "invalid protocol" }, 400);
      }

      let fingerprint = "0";
      if (body.fingerprint !== undefined && body.fingerprint !== null && body.fingerprint !== "") {
        const fp = validateHexId(body.fingerprint);
        if (!fp) {
          return json({ ok: false, error: "invalid fingerprint" }, 400);
        }
        fingerprint = fp;
      }

      const existing = this.lobbies.get(lobby_id);
      let token;
      if (existing) {
        const supplied = typeof body.token === "string" ? body.token : "";
        if (!constantTimeEqual(existing.token, supplied)) {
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

      const entry = {
        lobby_id,
        token,
        public_ip: clientIp,
        tcp_port,
        lobby_name: clampText(typeof body.lobby_name === "string" ? body.lobby_name : "", 64) || "Co-op Lobby",
        host_name: clampText(typeof body.host_name === "string" ? body.host_name : "", 48) || "Host",
        module: clampText(typeof body.module === "string" ? body.module : "", 32),
        players,
        max_players,
        has_password: Boolean(body.has_password),
        hotjoin: body.hotjoin !== false,
        fingerprint,
        build: clampText(typeof body.build === "string" ? body.build : "", 64),
        protocol,
        updatedAt: Date.now(),
      };
      this.lobbies.set(lobby_id, entry);
      if (this.state && this.state.storage) {
        await this.state.storage.put(STORAGE_PREFIX + lobby_id, entry);
        if (typeof this.state.storage.setAlarm === "function") {
          const curAlarm = typeof this.state.storage.getAlarm === "function" ? await this.state.storage.getAlarm() : null;
          if (!curAlarm) {
            await this.state.storage.setAlarm(Date.now() + TTL_MS);
          }
        }
      }
      return json({ ok: true, lobby_id, token, public_ip: clientIp });
    }

    if (request.method === "DELETE" && path.startsWith("/api/v1/lobbies/")) {
      const rawId = path.slice("/api/v1/lobbies/".length);
      const lobby_id = validateHexId(rawId);
      if (!lobby_id) {
        return json({ ok: false, error: "invalid lobby_id" }, 400);
      }
      const existing = this.lobbies.get(lobby_id);
      if (!existing) return json({ ok: false, error: "lobby not found" }, 404);
      const token = request.headers.get("X-Lobby-Token") || "";
      if (!constantTimeEqual(existing.token, token)) return json({ ok: false, error: "invalid token" }, 403);
      this.lobbies.delete(lobby_id);
      if (this.state && this.state.storage) {
        await this.state.storage.delete(STORAGE_PREFIX + lobby_id);
      }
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
