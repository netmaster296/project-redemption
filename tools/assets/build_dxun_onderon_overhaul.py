#!/usr/bin/env python3
"""
Project Redemption -- Wave 5B: Dxun (401..404dxn) & Onderon Iziz (501..506ond)
3D World Remaster Hero Prop Kit, Seamless PBR Texture Sheets & Verified Layout Generator.

Builds 6 clean-room weathered 3951 BBY hero GLBs (native Odyssey +Z-up, 512px POT
embedded PBR PNGs with Albedo + Normal + ORM/AO, bloom-safe emissives <= 0.70,
0.0% inverted UVs, 0 degenerate tris, 0 red backfaces, min_z = 0.0, Canon Aurebesh
with zero English text):
  1. pack/models/pr_dxn_mando_beacon.glb    -- Mandalorian Clan Ordo jungle perimeter relay
  2. pack/models/pr_dxn_sith_obelisk.glb    -- Ancient Freedon Nadd mossy cracked Sith monolith
  3. pack/models/pr_dxn_supply_cache.glb    -- Rain-slick Mandalorian field war-crate bunker
  4. pack/models/pr_ond_iziz_barricade.glb  -- Iziz Royal Guard checkpoint barricade (Canon Aurebesh)
  5. pack/models/pr_ond_bazaar_canopy.glb   -- Sun-bleached Onderon woven market pavilion
  6. pack/models/pr_ond_plaza_lantern.glb   -- Cast-bronze Iziz royal plaza brazier/lantern

Also saves 6 reusable 512x512 POT PBR texture PNGs under pack/textures/pr_{dxn,ond}_*.png
and verifies + emits tools/assets/dxun_onderon_overhaul_fragment.toml live against
retail Steam KOTOR II .lyt/.wok/.git + all Phase A-D / Lane B modded spawns.

Usage:
  Plain Python layout check + TOML emit:
    python tools/assets/build_dxun_onderon_overhaul.py --check-layout --emit-toml tools/assets/dxun_onderon_overhaul_fragment.toml

  Blender 4.5 CPU-only full GLB + texture + TOML build:
    "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python tools/assets/build_dxun_onderon_overhaul.py -- --pack-dir pack --emit-toml tools/assets/dxun_onderon_overhaul_fragment.toml
"""

from __future__ import annotations

import argparse
import math
import os
import struct
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

import numpy as np

# ---------------------------------------------------------------------------
# Paths, Retail Game Data Constants & Modded Protected Spawn Coordinates
# ---------------------------------------------------------------------------

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
DEFAULT_GAME_DIR = Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II")

WALK_MATS = {1, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19}

# Modded Phase A-D & Lane B spawn coordinates in Dxun/Onderon that MUST remain >= 6.0m clear
MODDED_PROTECTED: dict[str, list[tuple[str, float, float, float]]] = {
    "401dxn": [
        ("Keldar_Ordo", 22.22, -105.35, 64.25),
        ("Dxun_Force_Rift", -102.00, -133.00, 42.22),
        ("Dxun_Sith_Vanguard", -108.00, -135.50, 42.50),
    ],
    "502ond": [
        ("Taren_Hal", -5.68, 15.26, 10.00),
        ("Korv_Vex", 39.10, -3.23, 10.00),
        ("Krag_Merchant", 28.00, -38.00, 10.00),
        ("IGBC_Relay", 31.00, -45.00, 10.00),
        ("Raider_Drax", 29.50, -46.50, 10.00),
        ("Swoop_Pit_A", 18.00, -44.00, 10.00),
        ("Swoop_Pit_B", 18.00, -40.00, 10.00),
        ("Swoop_Pit_C", 15.50, -42.00, 10.00),
    ],
    "503ond": [
        ("Holo_Synth_Stage", 108.00, 102.00, 0.00),
        ("Nilo_Fizz", 110.00, 103.60, 0.00),
    ],
}

# Module -> layout/GIT resref mapping (404dxn uses 400dxn.lyt / 400dxn.git in retail)
MODULE_LYT_MAP: dict[str, str] = {
    "401dxn": "401dxn",
    "402dxn": "402dxn",
    "403dxn": "403dxn",
    "404dxn": "400dxn",
    "501ond": "501ond",
    "502ond": "502ond",
    "503ond": "503ond",
    "504ond": "504ond",
    "506ond": "506ond",
}


@dataclass(frozen=True)
class PlacementSpec:
    module: str
    room: str
    resref: str
    world_xyz: tuple[float, float, float]
    yaw_deg: float
    note: str


# 34 live-verified non-obstructive perimeter placements across 401..404dxn & 501..504/506ond
# (505ond Sky Ramp turret sequence intentionally kept prop-free, atmosphere-only in Rust)
PLACEMENTS: tuple[PlacementSpec, ...] = (
    # --- 401dxn: Dxun Jungle Landing & Approach (5 props) ---
    PlacementSpec("401dxn", "401dxna", "pr_dxn_mando_beacon", (-123.35, -94.16, 43.35), 114.0, "Landing approach Clan Ordo perimeter relay"),
    PlacementSpec("401dxn", "401dxnb", "pr_dxn_sith_obelisk", (-44.26, -159.78, 44.20), 167.7, "Jungle ridge Freedon Nadd monolith"),
    PlacementSpec("401dxn", "401dxnd", "pr_dxn_supply_cache", (-46.68, -77.35, 53.21), -14.6, "Forward Mandalorian trail drop-cache"),
    PlacementSpec("401dxn", "401dxne", "pr_dxn_mando_beacon", (22.34, -87.42, 65.23), 50.9, "Upper ridge sensor relay well clear of Keldar Ordo"),
    PlacementSpec("401dxn", "401dxnh", "pr_dxn_sith_obelisk", (79.27, -0.14, 89.29), -10.3, "High canopy Sith ruin marker"),
    # --- 402dxn: Dxun Deep Jungle (5 props) ---
    PlacementSpec("402dxn", "402dxnc", "pr_dxn_mando_beacon", (43.63, 146.44, 19.72), -65.8, "Jungle trailhead Mandalorian relay"),
    PlacementSpec("402dxn", "402dxne", "pr_dxn_sith_obelisk", (-55.95, 100.34, 0.05), 0.0, "Moss-draped jungle clearing monolith"),
    PlacementSpec("402dxn", "402dxnj", "pr_dxn_supply_cache", (58.22, 1.08, 0.80), 225.2, "Mandalorian patrol field ordnance cache"),
    PlacementSpec("402dxn", "402dxnm", "pr_dxn_sith_obelisk", (108.07, 8.38, 0.68), 235.1, "Ancient Sith approach obelisk"),
    PlacementSpec("402dxn", "402dxnt", "pr_dxn_mando_beacon", (-92.12, -94.49, 10.97), 184.4, "Western jungle patrol perimeter totem"),
    # --- 403dxn: Dxun Mandalorian Camp (4 props) ---
    PlacementSpec("403dxn", "403dxna", "pr_dxn_mando_beacon", (-12.49, 1.49, 24.59), 244.1, "Camp entrance Clan Ordo comms totem"),
    PlacementSpec("403dxn", "403dxnb", "pr_dxn_supply_cache", (-87.42, 48.98, 25.55), 96.4, "West camp war-crate munitions shelter"),
    PlacementSpec("403dxn", "403dxnd", "pr_dxn_supply_cache", (-6.07, 91.08, 25.17), 163.5, "Battle circle perimeter field supply bunker"),
    PlacementSpec("403dxn", "403dxne", "pr_dxn_mando_beacon", (-4.89, 166.91, 23.90), 16.8, "Basilisk pad edge telemetry beacon"),
    # --- 404dxn: Dxun Mandalorian Cache (uses 400dxn.lyt, 2 props) ---
    PlacementSpec("404dxn", "400dxn", "pr_dxn_supply_cache", (-9.88, -6.14, -0.18), 90.0, "Vault west perimeter ordnance bunker"),
    PlacementSpec("404dxn", "400dxn", "pr_dxn_mando_beacon", (9.87, -2.47, -0.18), 270.0, "Vault east perimeter sensor relay"),
    # --- 501ond: Onderon Iziz Spaceport (3 props) ---
    PlacementSpec("501ond", "501ondc", "pr_ond_iziz_barricade", (41.76, 110.25, 12.75), -66.1, "Spaceport customs military checkpoint barricade"),
    PlacementSpec("501ond", "501ondc", "pr_ond_plaza_lantern", (-31.38, 90.21, 12.75), 92.4, "Landing pad west bronze plaza brazier"),
    PlacementSpec("501ond", "501onde", "pr_ond_plaza_lantern", (-43.21, 135.77, 12.75), -36.1, "Spaceport concourse cast-bronze street lantern"),
    # --- 502ond: Onderon Iziz Merchant Quarter (5 props, all >= 40m clear of modded spawns!) ---
    PlacementSpec("502ond", "502onda", "pr_ond_bazaar_canopy", (7.70, -101.15, 10.00), 177.0, "South merchant plaza sun-bleached bazaar canopy"),
    PlacementSpec("502ond", "502onda", "pr_ond_plaza_lantern", (11.59, -83.54, 10.00), -89.4, "Merchant lane cast-bronze brazier"),
    PlacementSpec("502ond", "502onda", "pr_ond_iziz_barricade", (75.57, -46.36, 9.99), 270.0, "East quarter military checkpoint barricade"),
    PlacementSpec("502ond", "502ondb", "pr_ond_bazaar_canopy", (88.67, 22.28, 10.69), 270.0, "North market terrace woven pavilion"),
    PlacementSpec("502ond", "502ondb", "pr_ond_iziz_barricade", (9.88, 57.02, 10.00), 0.0, "North gate Iziz Royal Guard barricade"),
    # --- 503ond: Onderon Iziz Cantina (2 tasteful interior braziers, clear of Stage & Nilo Fizz) ---
    PlacementSpec("503ond", "503ondb", "pr_ond_plaza_lantern", (126.41, 101.58, 0.00), 180.0, "Cantina east alcove bronze standing brazier"),
    PlacementSpec("503ond", "503onde", "pr_ond_plaza_lantern", (120.25, 99.75, 0.00), 225.0, "Cantina central perimeter bronze brazier"),
    # --- 504ond: Onderon Iziz Western Square (4 props) ---
    PlacementSpec("504ond", "504ondb", "pr_ond_iziz_barricade", (-37.23, 118.79, 19.25), -90.0, "Upper sky-ramp terrace Royal Guard barricade"),
    PlacementSpec("504ond", "504ondb", "pr_ond_bazaar_canopy", (-75.03, 117.11, 19.25), 90.0, "Western overlook woven merchant canopy"),
    PlacementSpec("504ond", "504ondd", "pr_ond_plaza_lantern", (-48.53, 8.26, 0.00), 90.0, "Lower square street bronze lantern"),
    PlacementSpec("504ond", "504ondf", "pr_ond_iziz_barricade", (17.50, -33.78, 0.00), -90.0, "South square militia defense barricade"),
    # --- 506ond: Onderon Iziz Royal Palace (4 props) ---
    PlacementSpec("506ond", "506onda", "pr_ond_plaza_lantern", (-6.85, 33.19, 0.00), 90.0, "Palace grand entrance west royal brazier"),
    PlacementSpec("506ond", "506onda", "pr_ond_plaza_lantern", (6.84, 33.19, 0.00), -90.0, "Palace grand entrance east royal brazier"),
    PlacementSpec("506ond", "506ondb", "pr_ond_iziz_barricade", (13.65, 53.57, 0.00), 180.0, "Palace courtyard Royal Guard defensive barricade"),
    PlacementSpec("506ond", "506ondd", "pr_ond_plaza_lantern", (28.96, 177.79, 0.00), 270.0, "Inner palace colonnade bronze brazier"),
)

# Half-depth footprint along local -Y/radius for geometric walkmesh clearance verification
PROP_FOOTPRINT_RADIUS: dict[str, float] = {
    "pr_dxn_mando_beacon": 0.90,
    "pr_dxn_sith_obelisk": 0.95,
    "pr_dxn_supply_cache": 0.95,
    "pr_ond_iziz_barricade": 0.65,
    "pr_ond_bazaar_canopy": 1.15,
    "pr_ond_plaza_lantern": 0.55,
}


# ---------------------------------------------------------------------------
# Fast Live Retail KOTOR II .lyt / .wok / .git Clearance Verifier & TOML Emitter
# ---------------------------------------------------------------------------

class _RetailArchive:
    def __init__(self, game_dir: Path) -> None:
        self.game_dir = game_dir
        raw = (game_dir / "chitin.key").read_bytes()
        bif_cnt, key_cnt, off_file, off_key = struct.unpack_from("<4I", raw, 8)
        self.bifs: list[Path] = []
        for i in range(bif_cnt):
            _flen, foff, fsz, _drv = struct.unpack_from("<IIHH", raw, off_file + i * 12)
            name = raw[foff : foff + fsz].rstrip(b"\x00").decode("ascii", "ignore").replace("\\", os.sep)
            self.bifs.append(game_dir / name)
        self.index: dict[tuple[str, int], tuple[int, int]] = {}
        for i in range(key_cnt):
            base = off_key + i * 22
            rr = raw[base : base + 16].split(b"\x00", 1)[0].decode("ascii", "ignore").lower()
            rt, rid = struct.unpack_from("<HI", raw, base + 16)
            self.index[(rr, rt)] = (rid >> 20, rid & 0xFFFFF)
        self._bif_cache: dict[int, tuple[bytes, dict[int, tuple[int, int]]]] = {}

    def get(self, resref: str, rtype: int) -> bytes | None:
        hit = self.index.get((resref.lower(), rtype))
        if not hit:
            return None
        bi, ri = hit
        if bi not in self._bif_cache:
            braw = self.bifs[bi].read_bytes()
            vcnt, _fcnt, voff = struct.unpack_from("<3I", braw, 8)
            entries: dict[int, tuple[int, int]] = {}
            for j in range(vcnt):
                eid, eoff, esz, _et = struct.unpack_from("<4I", braw, voff + j * 16)
                entries[eid & 0xFFFFF] = (eoff, esz)
            self._bif_cache[bi] = (braw, entries)
        braw, entries = self._bif_cache[bi]
        if ri not in entries:
            return None
        eoff, esz = entries[ri]
        return braw[eoff : eoff + esz]

    def read_rim_git(self, mod: str, lyt_name: str) -> bytes | None:
        rim_path = self.game_dir / "Modules" / f"{mod.upper()}.rim"
        if not rim_path.is_file():
            return None
        rraw = rim_path.read_bytes()
        cnt, off = struct.unpack_from("<II", rraw, 12)
        target = lyt_name.lower()
        for i in range(cnt):
            base = off + i * 32
            rr = rraw[base : base + 16].split(b"\x00", 1)[0].decode("ascii", "ignore").lower()
            rt, _u, _id, roff, rsz = struct.unpack_from("<HHIII", rraw, base + 16)
            if rr == target and rt == 2023:
                return rraw[roff : roff + rsz]
        return None


def _parse_lyt_rooms(lyt_bytes: bytes) -> dict[str, tuple[float, float, float]]:
    rooms: dict[str, tuple[float, float, float]] = {}
    mode = None
    for line in lyt_bytes.decode("ascii", "ignore").splitlines():
        p = line.strip().split()
        if not p:
            continue
        k = p[0].lower()
        if k == "roomcount":
            mode = "room"
            continue
        if k in ("doorhookcount", "trackcount", "obstaclecount", "done", "donelayout"):
            mode = None
            continue
        if mode == "room" and len(p) >= 4:
            rooms[p[0].lower()] = (float(p[1]), float(p[2]), float(p[3]))
    return rooms


def _parse_gff_entities(data: bytes) -> list[tuple[str, float, float, float]]:
    s_off, _sc, f_off, _fc, l_off, _lc, _fd, _fdc, fi_off, _fic, li_off, _lic = struct.unpack_from("<12I", data, 8)

    def get_lbl(idx: int) -> str:
        return data[l_off + idx * 16 : l_off + (idx + 1) * 16].split(b"\x00", 1)[0].decode("ascii", "ignore")

    def read_s(sidx: int) -> dict:
        _st, d_or_o, fc = struct.unpack_from("<3I", data, s_off + sidx * 12)
        if fc == 0:
            return {}
        fids = [d_or_o] if fc == 1 else list(struct.unpack_from(f"<{fc}I", data, fi_off + d_or_o))
        out = {}
        for fid in fids:
            ftype, lidx, dval = struct.unpack_from("<3I", data, f_off + fid * 12)
            lbl = get_lbl(lidx)
            if ftype == 8:
                out[lbl] = struct.unpack("<f", struct.pack("<I", dval))[0]
            elif ftype == 15:
                lcnt = struct.unpack_from("<I", data, li_off + dval)[0]
                sids = list(struct.unpack_from(f"<{lcnt}I", data, li_off + dval + 4))
                out[lbl] = [read_s(si) for si in sids]
        return out

    root_s = read_s(0)
    ents: list[tuple[str, float, float, float]] = []
    for kind in ("Door List", "Creature List", "Placeable List", "TriggerList"):
        for it in root_s.get(kind, []):
            x = float(it.get("X", it.get("XPosition", 0.0)))
            y = float(it.get("Y", it.get("YPosition", 0.0)))
            z = float(it.get("Z", it.get("ZPosition", 0.0)))
            ents.append((kind, x, y, z))
    return ents


def _pt_tri_dist2d(px: float, py: float, tri: tuple) -> float:
    (ax, ay, _), (bx, by, _), (cx, cy, _) = tri
    d1 = (px - bx) * (ay - by) - (ax - bx) * (py - by)
    d2 = (px - cx) * (by - cy) - (bx - cx) * (py - cy)
    d3 = (px - ax) * (cy - ay) - (cx - ax) * (py - ay)
    if not (((d1 < 0) or (d2 < 0) or (d3 < 0)) and ((d1 > 0) or (d2 > 0) or (d3 > 0))):
        return 0.0
    best = 1e18
    for (x1, y1, _), (x2, y2, _) in ((tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])):
        dx, dy = x2 - x1, y2 - y1
        l2 = dx * dx + dy * dy
        t = 0.0 if l2 < 1e-12 else max(0.0, min(1.0, ((px - x1) * dx + (py - y1) * dy) / l2))
        d = math.hypot(px - (x1 + t * dx), py - (y1 + t * dy))
        if d < best:
            best = d
    return best


def verify_layout_clearances(game_dir: Path = DEFAULT_GAME_DIR) -> dict[tuple[str, str], tuple[float, float, float]]:
    """Verifies EVERY placement live against retail .lyt/.wok/.git & modded spawns.
    Returns (module, room) -> room_origin mapping for exact offset computation."""
    if not (game_dir / "chitin.key").is_file():
        raise FileNotFoundError(f"Retail KOTOR II chitin.key not found at {game_dir}")

    arc = _RetailArchive(game_dir)
    room_origins: dict[tuple[str, str], tuple[float, float, float]] = {}
    mod_walk_tris: dict[str, list[tuple]] = {}
    mod_ents: dict[str, list[tuple[str, float, float, float]]] = {}

    for mod, lyt_name in MODULE_LYT_MAP.items():
        lyt = arc.get(lyt_name, 3000)
        if lyt is None:
            raise RuntimeError(f"Missing retail layout {lyt_name}.lyt for {mod}")
        rooms = _parse_lyt_rooms(lyt)
        all_walk: list[tuple] = []
        for rname, origin in rooms.items():
            room_origins[(mod, rname)] = origin
            wok = arc.get(rname, 2016)
            if not wok:
                continue
            vc, va, fc, fa, ma = struct.unpack_from("<5I", wok, 72)
            verts = [struct.unpack_from("<3f", wok, va + i * 12) for i in range(vc)]
            for fi in range(fc):
                mat = struct.unpack_from("<I", wok, ma + fi * 4)[0]
                if mat in WALK_MATS:
                    i0, i1, i2 = struct.unpack_from("<3I", wok, fa + fi * 12)
                    all_walk.append((verts[i0], verts[i1], verts[i2]))
        mod_walk_tris[mod] = all_walk
        git_bytes = arc.read_rim_git(mod, lyt_name)
        mod_ents[mod] = _parse_gff_entities(git_bytes) if git_bytes else []

    min_walk_d = 999.0
    min_edge_d = 999.0
    min_ent_d = 999.0
    min_mod_d = 999.0
    min_pair_d = 999.0

    for idx, p in enumerate(PLACEMENTS):
        key = (p.module, p.room.lower())
        if key not in room_origins:
            raise AssertionError(f"Placement #{idx}: room {p.room} missing from {p.module} LYT!")
        wx, wy, wz = p.world_xyz
        d_walk = min(_pt_tri_dist2d(wx, wy, tri) for tri in mod_walk_tris[p.module])
        fp_r = PROP_FOOTPRINT_RADIUS[p.resref]
        d_edge = d_walk - fp_r
        d_ent = min((math.hypot(wx - ex, wy - ey) for _, ex, ey, _ in mod_ents[p.module]), default=99.0)
        d_mod = min((math.hypot(wx - mx, wy - my) for _, mx, my, _ in MODDED_PROTECTED.get(p.module, [])), default=99.0)

        min_walk_d = min(min_walk_d, d_walk)
        min_edge_d = min(min_edge_d, d_edge)
        min_ent_d = min(min_ent_d, d_ent)
        min_mod_d = min(min_mod_d, d_mod)

        if d_walk < 2.00:
            raise AssertionError(f"{p.module}/{p.room}/{p.resref} too close to walkable WOK: {d_walk:.2f}m < 2.00m")
        if d_edge < 1.15:
            raise AssertionError(f"{p.module}/{p.room}/{p.resref} footprint edge too close to WOK: {d_edge:.2f}m < 1.15m")
        if d_ent < 4.50:
            raise AssertionError(f"{p.module}/{p.room}/{p.resref} too close to retail GIT entity: {d_ent:.2f}m < 4.50m")
        if d_mod < 6.00:
            raise AssertionError(f"{p.module}/{p.room}/{p.resref} too close to modded spawn: {d_mod:.2f}m < 6.00m")

        for j in range(idx + 1, len(PLACEMENTS)):
            q = PLACEMENTS[j]
            if q.module != p.module:
                continue
            dp = math.hypot(wx - q.world_xyz[0], wy - q.world_xyz[1])
            min_pair_d = min(min_pair_d, dp)
            if dp < 5.00:
                raise AssertionError(f"{p.module} props #{idx} & #{j} overlap: {dp:.2f}m < 5.00m")

    print(
        f"[LAYOUT OK] {len(PLACEMENTS)} placements across {len(MODULE_LYT_MAP)} modules verified live: "
        f"min_walk_d={min_walk_d:.2f}m (min_footprint_edge={min_edge_d:.2f}m), "
        f"min_git_ent_d={min_ent_d:.2f}m, min_modded_d={min_mod_d:.2f}m, min_pair_d={min_pair_d:.2f}m"
    )
    return room_origins


def emit_env_models_toml(out_path: Path, room_origins: dict[tuple[str, str], tuple[float, float, float]]) -> None:
    lines = [
        "# Auto-generated by tools/assets/build_dxun_onderon_overhaul.py",
        "# Wave 5B: Dxun (401..404dxn) & Onderon Iziz (501..504ond, 506ond) 3D World Remaster.",
        "# All coordinates live-verified against retail KOTOR II .lyt/.wok/.git & Phase A-D modded spawns.",
        "# 505ond (Sky Ramp turret cutscene) intentionally kept prop-free (atmosphere-only in dxun_onderon_env.rs).",
        "",
    ]
    for p in PLACEMENTS:
        rx, ry, rz = room_origins[(p.module, p.room.lower())]
        ox = p.world_xyz[0] - rx
        oy = p.world_xyz[1] - ry
        oz = p.world_xyz[2] - rz
        lines.extend([
            f"# {p.module} ({p.room}): {p.note}",
            "[[room_replacements]]",
            f'resref = "{p.resref}"',
            f'file = "models/{p.resref}.glb"',
            f'modules = ["{p.module}"]',
            f'room = "{p.room.lower()}"',
            f"offset = [{ox:.3f}, {oy:.3f}, {oz:.3f}]",
            f"yaw_deg = {p.yaw_deg:.2f}",
            "",
        ])
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {len(PLACEMENTS)} [[room_replacements]] entries to {out_path}")


# ---------------------------------------------------------------------------
# Procedural Texture Synthesis & Canon Aurebesh (Extends build_env_pbr_lib)
# ---------------------------------------------------------------------------

def _build_dxn_ond_texture_pack(textures_dir: Path | None) -> dict[str, dict]:
    """Generates crisp 512x512 POT weathered 3951 BBY PBR texture sets (Albedo + Normal + ORM
    + bloom-safe Emissive <= 0.70) for all Dxun & Onderon hero props, optionally saving 6
    standalone reusable PBR sheets into pack/textures/."""
    if str(SCRIPT_DIR) not in sys.path:
        sys.path.insert(0, str(SCRIPT_DIR))
    from build_env_pbr_lib import AUREBESH, _draw_seg, brushed_noise, fbm, height_to_normal, save_png

    # Extend Canon Aurebesh table with authentic Yirt (Y) and Zerek (Z) so IZIZ ROYAL GUARD
    # renders 100% pure Canon Star Wars Aurebesh with ZERO missing glyphs and ZERO English letters!
    full_aurebesh = dict(AUREBESH)
    # Yirt (Y): angular forked chevron-wedge with upper-left bar
    full_aurebesh["Y"] = [
        ((0.16, 0.86), (0.36, 0.14)),
        ((0.36, 0.14), (0.84, 0.14)),
        ((0.84, 0.14), (0.64, 0.86)),
        ((0.16, 0.86), (0.50, 0.86)),
        ((0.50, 0.86), (0.50, 0.48)),
    ]
    # Zerek (Z): distinct angular ascending hook with stepped base bar (non-Latin)
    full_aurebesh["Z"] = [
        ((0.16, 0.14), (0.84, 0.14)),
        ((0.16, 0.14), (0.16, 0.54)),
        ((0.16, 0.54), (0.82, 0.86)),
        ((0.82, 0.86), (0.82, 0.46)),
        ((0.48, 0.36), (0.82, 0.46)),
    ]

    def draw_aurebesh(h: int, w: int, text: str, x0: float, x1: float, y0: float, y1: float, stroke: float = 0.008) -> np.ndarray:
        yy_g, xx_g = np.mgrid[0:h, 0:w].astype(np.float32)
        yy_g = 1.0 - (yy_g / h)
        xx_g /= w
        canvas = np.zeros((h, w), dtype=np.float32)
        chars = [c.upper() for c in text]
        n = max(len(chars), 1)
        cw = (x1 - x0) / n
        for i, ch in enumerate(chars):
            if ch == " ":
                continue
            if ch not in full_aurebesh:
                raise KeyError(f"Missing Canon Aurebesh glyph for '{ch}'")
            bx0 = x0 + i * cw + cw * 0.10
            bx1 = x0 + (i + 1) * cw - cw * 0.10
            for (ax, ay), (bx, by) in full_aurebesh[ch]:
                p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
                p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
                _draw_seg(canvas, xx_g, yy_g, p0, p1, stroke)
        return canvas

    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    n1 = fbm(S, S, 401, 5)
    n2 = fbm(S, S, 409, 4)
    n3 = fbm(S, S, 503, 5)
    br_h = brushed_noise(S, S, 419, horiz=True)
    br_v = brushed_noise(S, S, 431, horiz=False)

    # Panel seams + corner rivets for Mandalorian durasteel armor plates
    seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
    seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(yy - 0.25) < 0.004) | (np.abs(yy - 0.75) < 0.004)).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
    rivets = np.zeros((S, S), dtype=np.float32)
    for rx in (0.048, 0.50, 0.952):
        for ry in (0.048, 0.952):
            d = np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2)
            rivets = np.maximum(rivets, np.clip(1.0 - d / 0.015, 0.0, 1.0))
    rain_streak = np.clip((n2 - 0.44) * 2.3, 0.0, 1.0) * (0.35 + 0.65 * br_v)
    chips = np.clip((n1 - 0.66) * 4.2, 0.0, 1.0) * (1.0 - seams)
    moss_drip = np.clip((n3 - 0.56) * 2.8, 0.0, 1.0) * np.clip(yy * 1.4 - 0.2, 0.0, 1.0)

    specs: dict[str, dict] = {}

    # 1. Mandalorian Clan Ordo Rain-Slick Olive-Grey Beskar Alloy (512px)
    h_mo = np.clip(0.56 + 0.11 * br_h + 0.07 * n1 - 0.44 * seams + 0.24 * rivets, 0.0, 1.0)
    mo_rgb = np.stack([
        (0.20 + 0.07 * br_h - 0.07 * seams - 0.05 * rain_streak) * (1.0 - chips) + 0.46 * chips - 0.05 * moss_drip,
        (0.25 + 0.08 * br_h - 0.07 * seams - 0.04 * rain_streak) * (1.0 - chips) + 0.48 * chips + 0.04 * moss_drip,
        (0.21 + 0.06 * br_h - 0.06 * seams - 0.04 * rain_streak) * (1.0 - chips) + 0.50 * chips - 0.06 * moss_drip,
    ], axis=-1)
    mo_orm = np.stack([
        np.clip(0.95 - 0.46 * seams - 0.14 * rain_streak - 0.10 * moss_drip, 0.34, 1.0),
        np.clip(0.42 + 0.16 * (1.0 - br_h) - 0.16 * rain_streak - 0.20 * chips + 0.26 * moss_drip, 0.18, 0.88),
        np.clip(0.56 + 0.34 * chips - 0.18 * rain_streak - 0.42 * moss_drip, 0.10, 0.94),
    ], axis=-1)
    mo_rgb = np.clip(mo_rgb, 0.0, 1.0).astype(np.float32)
    mo_nrm = height_to_normal(h_mo, 2.8)
    specs["mando_olive"] = dict(albedo=mo_rgb, normal=mo_nrm, orm=mo_orm)

    # 2. Battle-Scarred Mandalorian Clan Ordo Crimson-Ochre Accent Plate (512px)
    mando_glyph = draw_aurebesh(S, S, "ORDO", 0.16, 0.84, 0.42, 0.60, stroke=0.010) * (1.0 - seams)
    cr_rgb = np.stack([
        (0.42 + 0.09 * br_h - 0.10 * seams - 0.07 * rain_streak) * (1.0 - chips) + 0.52 * chips + 0.28 * mando_glyph,
        (0.16 + 0.05 * br_h - 0.06 * seams - 0.04 * rain_streak) * (1.0 - chips) + 0.53 * chips + 0.24 * mando_glyph,
        (0.12 + 0.04 * br_h - 0.05 * seams - 0.03 * rain_streak) * (1.0 - chips) + 0.55 * chips + 0.16 * mando_glyph,
    ], axis=-1)
    cr_orm = np.stack([
        np.clip(0.94 - 0.46 * seams - 0.14 * rain_streak, 0.34, 1.0),
        np.clip(0.48 + 0.16 * (1.0 - br_h) - 0.22 * chips, 0.20, 0.86),
        np.clip(0.44 + 0.44 * chips - 0.14 * rain_streak, 0.12, 0.92),
    ], axis=-1)
    specs["mando_crimson"] = dict(albedo=np.clip(cr_rgb, 0.0, 1.0).astype(np.float32), normal=mo_nrm, orm=cr_orm)

    # 3. Dark Forged Wet Gunmetal / Structural Struts (512px)
    h_gm = np.clip(0.52 + 0.14 * br_h + 0.12 * n1 - 0.22 * seams, 0.0, 1.0)
    gm_rgb = np.stack([
        0.14 + 0.07 * br_h + 0.05 * n1 - 0.04 * rain_streak,
        0.155 + 0.07 * br_h + 0.05 * n1 - 0.03 * rain_streak,
        0.175 + 0.08 * br_h + 0.05 * n1 - 0.03 * rain_streak,
    ], axis=-1)
    gm_orm = np.stack([
        np.clip(0.90 - 0.30 * seams - 0.12 * rain_streak, 0.38, 1.0),
        np.clip(0.34 + 0.20 * (1.0 - br_h) - 0.10 * rain_streak, 0.18, 0.78),
        np.clip(0.82 - 0.14 * rain_streak, 0.48, 0.94),
    ], axis=-1)
    specs["dxn_gunmetal"] = dict(albedo=np.clip(gm_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_gm, 2.4), orm=gm_orm)

    # 4. Corrugated Monsoon-Weathered Bunker Roof Steel (512px)
    corr = np.sin(xx * math.tau * 18.0) * 0.5 + 0.5
    rust_c = np.clip((n2 - 0.52) * 2.6, 0.0, 1.0)
    h_co = np.clip(0.35 + 0.45 * corr + 0.10 * n1 - 0.08 * rust_c, 0.0, 1.0)
    co_rgb = np.stack([
        0.22 + 0.08 * corr + 0.14 * rust_c - 0.04 * rain_streak,
        0.23 + 0.08 * corr + 0.05 * rust_c - 0.04 * rain_streak,
        0.24 + 0.08 * corr - 0.03 * rust_c - 0.03 * rain_streak,
    ], axis=-1)
    co_orm = np.stack([
        np.clip(0.76 + 0.22 * corr - 0.12 * rust_c, 0.38, 1.0),
        np.clip(0.36 + 0.34 * rust_c - 0.10 * rain_streak, 0.18, 0.90),
        np.clip(0.76 - 0.48 * rust_c, 0.14, 0.90),
    ], axis=-1)
    specs["dxn_corrugated"] = dict(albedo=np.clip(co_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_co, 3.2), orm=co_orm)

    # 5. Ancient Freedon Nadd Wet Carved Sith Basalt Stone (512px)
    ch_h = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.468).astype(np.float32)
    chev = (np.abs(((xx * 3.0 + np.abs(yy * 4.0 - 2.0)) % 1.0) - 0.5) < 0.042).astype(np.float32) * ((yy > 0.20) & (yy < 0.80)).astype(np.float32)
    carve = np.maximum(ch_h, chev)
    moss_s = np.clip((n3 - 0.54) * 2.8, 0.0, 1.0) * (0.45 + 0.55 * carve)
    h_sb = np.clip(0.56 + 0.18 * n1 + 0.08 * n2 - 0.42 * carve + 0.08 * moss_s, 0.0, 1.0)
    sb_rgb = np.stack([
        0.11 + 0.07 * n1 - 0.04 * carve + 0.05 * moss_s,
        0.125 + 0.075 * n1 - 0.04 * carve + 0.14 * moss_s,
        0.13 + 0.07 * n1 - 0.03 * carve + 0.03 * moss_s,
    ], axis=-1)
    sb_orm = np.stack([
        np.clip(0.92 - 0.50 * carve - 0.16 * (1.0 - n1), 0.28, 1.0),
        np.clip(0.50 + 0.18 * (1.0 - n1) + 0.28 * moss_s, 0.30, 0.94),
        np.clip(0.08 * (1.0 - moss_s), 0.0, 0.12),
    ], axis=-1)
    sb_rgb = np.clip(sb_rgb, 0.0, 1.0).astype(np.float32)
    sb_nrm = height_to_normal(h_sb, 3.2)
    specs["sith_basalt"] = dict(albedo=sb_rgb, normal=sb_nrm, orm=sb_orm)

    # 6. Velvety Wet Dxun Jungle Moss & Clinging Vine Bark (512px)
    h_ms = np.clip(0.45 + 0.28 * n1 + 0.18 * n3, 0.0, 1.0)
    ms_rgb = np.stack([
        0.09 + 0.08 * n1 + 0.04 * n2,
        0.20 + 0.13 * n1 + 0.06 * n3,
        0.08 + 0.05 * n2,
    ], axis=-1)
    ms_orm = np.stack([
        np.clip(0.72 + 0.26 * n1, 0.36, 1.0),
        np.clip(0.76 + 0.18 * (1.0 - n3), 0.58, 0.96),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    specs["dxn_jungle_moss"] = dict(albedo=np.clip(ms_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_ms, 2.8), orm=ms_orm)

    # 7. Wet Waxed Olive Field Tarp (512px)
    weave_t = (np.sin(xx * math.tau * 64.0) * np.sin(yy * math.tau * 64.0) * 0.5 + 0.5) * 0.12
    h_tp = np.clip(0.50 + 0.16 * n2 + weave_t, 0.0, 1.0)
    tp_rgb = np.stack([
        0.19 + 0.06 * n1 + 0.03 * weave_t,
        0.22 + 0.07 * n1 + 0.03 * weave_t,
        0.15 + 0.05 * n2 + 0.02 * weave_t,
    ], axis=-1)
    tp_orm = np.stack([
        np.clip(0.84 + 0.16 * n2, 0.48, 1.0),
        np.clip(0.66 + 0.18 * (1.0 - n1), 0.48, 0.90),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    specs["dxn_wet_tarp"] = dict(albedo=np.clip(tp_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_tp, 2.2), orm=tp_orm)

    # 8. Sun-Baked Onderon Iziz Carved Golden-Ochre Sandstone Ashlar (512px)
    row_i = np.floor(yy * 4.0)
    x_stagger = (xx * 2.0 + 0.5 * (row_i % 2.0)) % 1.0
    y_blk = (yy * 4.0) % 1.0
    mortar = ((np.abs(x_stagger - 0.5) > 0.476) | (np.abs(y_blk - 0.5) > 0.462)).astype(np.float32)
    strata = np.sin(yy * math.tau * 14.0 + n2 * 4.5) * 0.5 + 0.5
    h_os = np.clip(0.58 + 0.16 * n1 + 0.08 * strata - 0.46 * mortar, 0.0, 1.0)
    os_rgb = np.stack([
        0.66 + 0.12 * n1 + 0.06 * strata - 0.18 * mortar,
        0.52 + 0.10 * n1 + 0.05 * strata - 0.15 * mortar,
        0.34 + 0.08 * n2 + 0.03 * strata - 0.11 * mortar,
    ], axis=-1)
    os_orm = np.stack([
        np.clip(0.94 - 0.46 * mortar - 0.10 * (1.0 - n1), 0.36, 1.0),
        np.clip(0.76 + 0.16 * mortar + 0.08 * (1.0 - n1), 0.58, 0.96),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    os_rgb = np.clip(os_rgb, 0.0, 1.0).astype(np.float32)
    os_nrm = height_to_normal(h_os, 3.0)
    specs["ond_sandstone"] = dict(albedo=os_rgb, normal=os_nrm, orm=os_orm)

    # 9. Hammered Cast Royal Onderon Antique Bronze (512px)
    verdigris = np.clip((n3 - 0.64) * 3.0, 0.0, 1.0)
    h_ob = np.clip(0.54 + 0.14 * br_h + 0.12 * n2 - 0.08 * verdigris, 0.0, 1.0)
    ob_rgb = np.stack([
        (0.56 + 0.14 * br_h - 0.10 * (1.0 - n1)) * (1.0 - 0.45 * verdigris) + 0.16 * verdigris,
        (0.41 + 0.11 * br_h - 0.08 * (1.0 - n1)) * (1.0 - 0.30 * verdigris) + 0.34 * verdigris,
        (0.20 + 0.06 * br_h - 0.05 * (1.0 - n1)) * (1.0 - 0.30 * verdigris) + 0.28 * verdigris,
    ], axis=-1)
    ob_orm = np.stack([
        np.clip(0.88 + 0.12 * n1 - 0.18 * verdigris, 0.46, 1.0),
        np.clip(0.26 + 0.22 * (1.0 - br_h) + 0.36 * verdigris, 0.16, 0.86),
        np.clip(0.88 - 0.52 * verdigris, 0.26, 0.94),
    ], axis=-1)
    specs["ond_bronze"] = dict(albedo=np.clip(ob_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_ob, 2.2), orm=ob_orm)

    # 10. Oiled Sun-Weathered Onderon Cedar Timber (512px)
    grain = np.sin(xx * math.tau * 22.0 + n1 * 6.0) * 0.5 + 0.5
    h_wd = np.clip(0.50 + 0.18 * grain + 0.12 * br_v, 0.0, 1.0)
    wd_rgb = np.stack([
        0.26 + 0.10 * grain + 0.05 * br_v,
        0.17 + 0.07 * grain + 0.04 * br_v,
        0.11 + 0.04 * grain + 0.03 * br_v,
    ], axis=-1)
    wd_orm = np.stack([
        np.clip(0.84 + 0.16 * grain, 0.48, 1.0),
        np.clip(0.66 + 0.20 * (1.0 - grain), 0.46, 0.92),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    specs["ond_timber"] = dict(albedo=np.clip(wd_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_wd, 2.4), orm=wd_orm)

    # 11. Sun-Bleached Woven Onderon Bazaar Pavilion Fabric (512px)
    # Warm terracotta, saffron-ochre, and deep burgundy woven stripes + canvas warp/weft!
    warp = np.sin(xx * math.tau * 96.0) * 0.5 + 0.5
    weft = np.sin(yy * math.tau * 96.0) * 0.5 + 0.5
    weave = 0.5 * warp + 0.5 * weft
    stripe_band = ((yy * 5.0) % 1.0)
    is_burg = ((stripe_band > 0.12) & (stripe_band < 0.28)).astype(np.float32)
    is_saff = ((stripe_band > 0.56) & (stripe_band < 0.78)).astype(np.float32)
    bleach = 0.86 + 0.14 * n1
    # Base sun-bleached warm cream-sand linen, overlaid with terracotta/burgundy & saffron stripes
    base_r = 0.72 * (1.0 - is_burg - is_saff) + 0.44 * is_burg + 0.68 * is_saff
    base_g = 0.60 * (1.0 - is_burg - is_saff) + 0.16 * is_burg + 0.42 * is_saff
    base_b = 0.42 * (1.0 - is_burg - is_saff) + 0.13 * is_burg + 0.16 * is_saff
    stitch_seam = (np.abs((xx * 3.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
    fab_rgb = np.stack([
        base_r * bleach * (0.90 + 0.10 * weave) - 0.12 * stitch_seam,
        base_g * bleach * (0.90 + 0.10 * weave) - 0.10 * stitch_seam,
        base_b * bleach * (0.90 + 0.10 * weave) - 0.08 * stitch_seam,
    ], axis=-1)
    h_fb = np.clip(0.50 + 0.18 * weave + 0.08 * n2 - 0.26 * stitch_seam, 0.0, 1.0)
    fb_orm = np.stack([
        np.clip(0.90 - 0.30 * stitch_seam - 0.10 * (1.0 - weave), 0.44, 1.0),
        np.clip(0.84 + 0.12 * (1.0 - weave), 0.72, 0.96),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    specs["ond_bazaar_fabric"] = dict(albedo=np.clip(fab_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_fb, 2.2), orm=fb_orm)

    # 12. Woven Sun-Bleached Burlap Sandbags & Spice Amphorae Pottery (512px)
    h_bg = np.clip(0.50 + 0.22 * weave + 0.12 * n1, 0.0, 1.0)
    bg_rgb = np.stack([
        0.54 + 0.10 * n1 + 0.05 * weave,
        0.46 + 0.09 * n1 + 0.04 * weave,
        0.33 + 0.07 * n2 + 0.03 * weave,
    ], axis=-1)
    bg_orm = np.stack([
        np.clip(0.84 + 0.16 * weave, 0.46, 1.0),
        np.clip(0.86 + 0.10 * (1.0 - weave), 0.74, 0.96),
        np.full((S, S), 0.02, dtype=np.float32),
    ], axis=-1)
    specs["ond_sandbag"] = dict(albedo=np.clip(bg_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(h_bg, 2.4), orm=bg_orm)

    lathe_p = np.sin(yy * math.tau * 20.0) * 0.08 + np.sin(yy * math.tau * 4.0) * 0.10
    pt_rgb = np.stack([
        0.54 + 0.10 * n1 + 0.04 * lathe_p,
        0.30 + 0.07 * n1 + 0.03 * lathe_p,
        0.18 + 0.05 * n2 + 0.02 * lathe_p,
    ], axis=-1)
    pt_orm = np.stack([
        np.clip(0.88 + 0.10 * n2, 0.50, 1.0),
        np.clip(0.64 + 0.18 * (1.0 - n1), 0.44, 0.90),
        np.full((S, S), 0.03, dtype=np.float32),
    ], axis=-1)
    specs["ond_pottery"] = dict(albedo=np.clip(pt_rgb, 0.0, 1.0).astype(np.float32), normal=height_to_normal(np.clip(0.5 + lathe_p + 0.12 * n1, 0, 1), 2.4), orm=pt_orm)

    # 13. Canon Aurebesh Iziz Royal Guard Checkpoint Signboard (512px, ZERO English text!)
    # Row 0 (top of image) has v_up = 1.0, row S-1 (bottom) has v_up = 0.0.
    v_up = 1.0 - yy
    bdr = ((xx < 0.045) | (xx > 0.955) | (v_up < 0.045) | (v_up > 0.955)).astype(np.float32)
    inner_bdr = (
        ((np.abs(xx - 0.075) < 0.010) | (np.abs(xx - 0.925) < 0.010)
         | (np.abs(v_up - 0.075) < 0.010) | (np.abs(v_up - 0.925) < 0.010))
        & (xx > 0.065) & (xx < 0.935) & (v_up > 0.065) & (v_up < 0.935)
    ).astype(np.float32)
    # Geometric winged Onderon Royal Crest diamond emblem at top center
    crest = np.zeros((S, S), dtype=np.float32)
    crest_segs = [
        ((0.50, 0.89), (0.58, 0.81)), ((0.58, 0.81), (0.50, 0.73)),
        ((0.50, 0.73), (0.42, 0.81)), ((0.42, 0.81), (0.50, 0.89)),
        ((0.39, 0.83), (0.20, 0.86)), ((0.39, 0.79), (0.24, 0.77)),
        ((0.61, 0.83), (0.80, 0.86)), ((0.61, 0.79), (0.76, 0.77)),
    ]
    for p0, p1 in crest_segs:
        _draw_seg(crest, xx, v_up, p0, p1, 0.010)
    # 3 crisp lines of pure Canon Aurebesh: IZIZ / ROYAL / GUARD
    aur_1 = draw_aurebesh(S, S, "IZIZ", 0.22, 0.78, 0.54, 0.68, stroke=0.012)
    aur_2 = draw_aurebesh(S, S, "ROYAL", 0.14, 0.86, 0.34, 0.48, stroke=0.011)
    aur_3 = draw_aurebesh(S, S, "GUARD", 0.14, 0.86, 0.14, 0.28, stroke=0.011)
    glyph_mask = np.clip(crest + aur_1 + aur_2 + aur_3 + inner_bdr, 0.0, 1.0)
    dust_s = np.clip((n2 - 0.50) * 2.2, 0.0, 1.0) * 0.22
    # Deep oxidized dark bronze backing plate with embossed warm-gold Aurebesh lettering
    sign_r = (0.14 + 0.05 * br_h + 0.20 * bdr) * (1.0 - glyph_mask) + 0.74 * glyph_mask + 0.22 * dust_s
    sign_g = (0.11 + 0.04 * br_h + 0.14 * bdr) * (1.0 - glyph_mask) + 0.56 * glyph_mask + 0.17 * dust_s
    sign_b = (0.08 + 0.03 * br_h + 0.06 * bdr) * (1.0 - glyph_mask) + 0.24 * glyph_mask + 0.10 * dust_s
    sign_rgb = np.clip(np.stack([sign_r, sign_g, sign_b], axis=-1), 0.0, 1.0).astype(np.float32)
    h_sg = np.clip(0.46 + 0.10 * br_h + 0.22 * bdr + 0.28 * glyph_mask, 0.0, 1.0)
    sg_orm = np.stack([
        np.clip(0.92 - 0.24 * bdr - 0.12 * dust_s, 0.44, 1.0),
        np.clip(0.54 - 0.24 * glyph_mask + 0.22 * dust_s, 0.22, 0.88),
        np.clip(0.62 + 0.28 * glyph_mask - 0.20 * dust_s, 0.24, 0.92),
    ], axis=-1)
    specs["ond_aurebesh_sign"] = dict(albedo=sign_rgb, normal=height_to_normal(h_sg, 2.6), orm=sg_orm)

    # 14-16. Bloom-Safe Emissive Accents (ALL <= 0.70 emissive_strength + ORM + Normal!)
    E = 128
    ye, xe = np.mgrid[0:E, 0:E].astype(np.float32) / E
    ne = fbm(E, E, 613, 4)
    em_orm = np.stack([
        np.full((E, E), 0.95, dtype=np.float32),
        np.clip(0.28 + 0.16 * ne, 0.18, 0.55),
        np.full((E, E), 0.10, dtype=np.float32),
    ], axis=-1)
    em_nrm = height_to_normal(np.clip(0.5 + 0.14 * ne, 0, 1), 1.4)

    # Mandalorian warm amber beacon lens (emissive_strength = 0.68)
    ma_rgb = np.clip(np.stack([0.84 + 0.08 * ne, 0.52 + 0.08 * ne, 0.16 + 0.04 * ne], axis=-1), 0, 1).astype(np.float32)
    specs["em_mando_amber"] = dict(
        albedo=ma_rgb, normal=em_nrm, orm=em_orm, emissive=ma_rgb, emissive_strength=0.68,
        extras={"pulse_hz": 0.65},
    )
    # Ancient Sith recessed ember rune channel (restrained crimson-amber, emissive_strength = 0.64)
    se_rgb = np.clip(np.stack([0.78 + 0.08 * ne, 0.20 + 0.06 * ne, 0.08 + 0.03 * ne], axis=-1), 0, 1).astype(np.float32)
    specs["em_sith_ember"] = dict(
        albedo=se_rgb, normal=em_nrm, orm=em_orm, emissive=se_rgb, emissive_strength=0.64,
        extras={"pulse_hz": 0.38},
    )
    # Onderon warm hearth-gold brazier core (emissive_strength = 0.70)
    oe_rgb = np.clip(np.stack([0.86 + 0.06 * ne, 0.56 + 0.08 * ne, 0.18 + 0.05 * ne], axis=-1), 0, 1).astype(np.float32)
    specs["em_ond_ember"] = dict(
        albedo=oe_rgb, normal=em_nrm, orm=em_orm, emissive=oe_rgb, emissive_strength=0.70,
        extras={"pulse_hz": 0.85},
    )

    # Save 6 standalone reusable 512x512 POT PBR texture PNGs into pack/textures/
    if textures_dir is not None:
        textures_dir.mkdir(parents=True, exist_ok=True)
        exports = {
            "pr_dxn_mando_armor_albedo.png": mo_rgb,
            "pr_dxn_sith_basalt_albedo.png": sb_rgb,
            "pr_dxn_sith_basalt_normal.png": sb_nrm,
            "pr_ond_sandstone_albedo.png": os_rgb,
            "pr_ond_sandstone_normal.png": os_nrm,
            "pr_ond_iziz_aurebesh_sign.png": sign_rgb,
        }
        for fname, arr in exports.items():
            out_png = textures_dir / fname
            save_png(out_png, arr)
            print(f"[TEX] Wrote {out_png.name} ({arr.shape[1]}x{arr.shape[0]} POT)")

    return specs


# ---------------------------------------------------------------------------
# Blender 4.5 Clean-Room 3D Hero Prop Builders (6 GLBs)
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    if str(SCRIPT_DIR) not in sys.path:
        sys.path.insert(0, str(SCRIPT_DIR))
    from build_env_pbr_lib import (
        add_beveled_box,
        add_clasp_latch,
        add_cylinder,
        add_lathe,
        add_louver_vent,
        add_octa_prism,
        add_swept_polyline,
        add_tapered_box,
        add_torus_ring,
        add_tube_between,
        auto_box_uv,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        make_mesh_obj,
        make_pbr_mat,
    )

    models_dir = pack_dir / "models"
    textures_dir = pack_dir / "textures"
    models_dir.mkdir(parents=True, exist_ok=True)
    specs = _build_dxn_ond_texture_pack(textures_dir)
    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_dxn_ond_tex_"))

    def make_mats() -> dict[str, bpy.types.Material]:
        return {k: make_pbr_mat(f"pr_dxnond_{k}", tmp_dir, **v) for k, v in specs.items()}

    def add_sign_panel(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        width: float,
        height: float,
        thick: float = 0.032,
        rot_z_deg: float = 0.0,
    ) -> None:
        """Watertight double-sided signboard slab with exact upright 0..1 UVs on BOTH front (-Y)
        and rear (+Y) faces and non-degenerate edge bevel UVs (0% inverted UVs, 0 backfaces!)."""
        sub = bmesh.new()
        uv_layer = sub.loops.layers.uv.verify()
        hw, hh, ht = width * 0.5, height * 0.5, thick * 0.5
        # 8 corners
        v_flb = sub.verts.new(Vector((-hw, -ht, -hh)))
        v_frb = sub.verts.new(Vector((+hw, -ht, -hh)))
        v_frt = sub.verts.new(Vector((+hw, -ht, +hh)))
        v_flt = sub.verts.new(Vector((-hw, -ht, +hh)))
        v_blb = sub.verts.new(Vector((-hw, +ht, -hh)))
        v_brb = sub.verts.new(Vector((+hw, +ht, -hh)))
        v_brt = sub.verts.new(Vector((+hw, +ht, +hh)))
        v_blt = sub.verts.new(Vector((-hw, +ht, +hh)))

        # Front (-Y): upright left-to-right when viewed from -Y
        f_front = sub.faces.new((v_flb, v_frb, v_frt, v_flt))
        for lp, uv in zip(f_front.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
            lp[uv_layer].uv = uv
        # Back (+Y): upright left-to-right when viewed from +Y
        f_back = sub.faces.new((v_brb, v_blb, v_blt, v_brt))
        for lp, uv in zip(f_back.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
            lp[uv_layer].uv = uv
        # 4 narrow perimeter border faces mapped onto bronze border strip (0.01..0.04)
        rim_faces = [
            (v_blb, v_flb, v_flt, v_blt),
            (v_frb, v_brb, v_brt, v_frt),
            (v_flt, v_frt, v_brt, v_blt),
            (v_blb, v_brb, v_frb, v_flb),
        ]
        for q in rim_faces:
            rf = sub.faces.new(q)
            for lp, uv in zip(rf.loops, ((0.01, 0.01), (0.04, 0.01), (0.04, 0.04), (0.01, 0.04))):
                lp[uv_layer].uv = uv

        m = Matrix.Translation(Vector(center)) @ Euler((0.0, 0.0, math.radians(rot_z_deg)), "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        tmp = bpy.data.meshes.new("_tmp_sign")
        sub.to_mesh(tmp)
        sub.free()
        bm.from_mesh(tmp)
        bpy.data.meshes.remove(tmp)

    # -----------------------------------------------------------------------
    # MODEL 1: pr_dxn_mando_beacon.glb
    # Mandalorian Clan Ordo Jungle Perimeter Sensor / Comms Relay Totem
    # Footprint ~ 1.65m x 1.65m x 3.65m tall
    # -----------------------------------------------------------------------
    def build_dxn_mando_beacon() -> None:
        clear_scene()
        mats = make_mats()
        bm_ol = bmesh.new()
        bm_cr = bmesh.new()
        bm_gm = bmesh.new()
        bm_ms = bmesh.new()
        bm_em = bmesh.new()

        # Central mossy basalt ballast base anchor + dark octagonal generator housing
        add_octa_prism(bm_ms, (0.0, 0.0, 0.14), (1.10, 1.10), 0.28, chamfer=0.28, bevel=0.025)
        add_octa_prism(bm_gm, (0.0, 0.0, 0.44), (0.86, 0.86), 0.36, chamfer=0.24, bevel=0.018)
        add_octa_prism(bm_ol, (0.0, 0.0, 0.92), (0.72, 0.72), 0.64, chamfer=0.24, top_scale=0.86, bevel=0.016)
        add_louver_vent(bm_gm, bm_ol, (0.0, -0.35, 0.92), 0.34, 0.34, depth=0.04, n_slats=5)
        add_louver_vent(bm_gm, bm_ol, (0.0, 0.35, 0.92), 0.34, 0.34, depth=0.04, n_slats=5, rot_xyz=(0.0, 0.0, math.pi))

        # 3 heavy splayed armored Mandalorian tripod outrigger legs (120 deg apart)
        for i in range(3):
            ang = math.radians(i * 120.0 + 30.0)
            ca, sa = math.cos(ang), math.sin(ang)
            foot_xy = (0.78 * ca, 0.78 * sa)
            knee_xy = (0.58 * ca, 0.58 * sa)
            hip_xy = (0.32 * ca, 0.32 * sa)
            # Ground anchor pad + spike claw
            add_beveled_box(bm_gm, (foot_xy[0], foot_xy[1], 0.07), (0.30, 0.24, 0.14), bevel=0.018, rot_xyz=(0.0, 0.0, ang))
            add_beveled_box(bm_ms, (foot_xy[0] * 0.95, foot_xy[1] * 0.95, 0.04), (0.36, 0.30, 0.08), bevel=0.015, rot_xyz=(0.0, 0.0, ang))
            add_swept_polyline(
                bm_ol,
                [(foot_xy[0], foot_xy[1], 0.12), (knee_xy[0], knee_xy[1], 0.56), (hip_xy[0], hip_xy[1], 1.18)],
                0.12, 0.10,
            )
            add_tube_between(bm_gm, (foot_xy[0] * 0.85, foot_xy[1] * 0.85, 0.16), (hip_xy[0] * 1.05, hip_xy[1] * 1.05, 0.62), 0.036, segs=8)

        # Tapered central reinforced mast column + riveted structural collar bands
        add_tapered_box(bm_gm, (0.0, 0.0, 1.98), (0.42, 0.42), (0.28, 0.28), 1.56, bevel=0.015)
        for zc, sc in ((1.36, 0.48), (1.88, 0.42), (2.42, 0.36)):
            add_octa_prism(bm_ol, (0.0, 0.0, zc), (sc, sc), 0.12, chamfer=0.25, bevel=0.012)

        # Sloped front Clan Ordo Crimson-Ochre armored chevron shield plate (-Y hero side)
        add_tapered_box(bm_cr, (0.0, -0.24, 1.95), (0.56, 0.10), (0.42, 0.08), 0.84, bevel=0.014, rot_xyz=(-0.06, 0.0, 0.0))
        add_beveled_box(bm_gm, (0.0, -0.28, 1.95), (0.44, 0.04, 0.08), bevel=0.008)
        # Side transceiver battery pods
        for sx in (-0.30, 0.30):
            add_beveled_box(bm_ol, (sx, 0.04, 1.72), (0.20, 0.32, 0.56), bevel=0.016)
            add_cylinder(bm_gm, (sx, 0.04, 2.04), 0.055, 0.045, 0.16, segs=10)
            add_beveled_box(bm_cr, (sx * 1.12, 0.04, 1.72), (0.06, 0.22, 0.36), bevel=0.010)

        # Top sensor turret head + hooded bloom-safe amber status beacon dome
        add_octa_prism(bm_gm, (0.0, 0.0, 2.84), (0.46, 0.46), 0.24, chamfer=0.26, bevel=0.014)
        add_cylinder(bm_em, (0.0, 0.0, 3.04), 0.13, 0.11, 0.20, segs=14)
        # Protective vertical beacon cage ribs + rain hood cap
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_tube_between(bm_gm, (0.16 * math.cos(a), 0.16 * math.sin(a), 2.92), (0.15 * math.cos(a), 0.15 * math.sin(a), 3.18), 0.018, segs=6)
        add_cylinder(bm_ol, (0.0, 0.0, 3.20), 0.22, 0.08, 0.12, segs=12)

        # Articulated Mandalorian slotted parabolic comm-relay dish angled skyward (-Y / +Z),
        # offset cleanly forward of the upper turret head for crisp side silhouette clearance
        dish_center = Vector((0.0, -0.39, 2.58))
        dish_rot = (0.88, 0.0, 0.0)
        add_tube_between(bm_gm, (0.0, -0.10, 2.54), (0.0, -0.34, 2.57), 0.052, segs=10)
        add_lathe(
            bm_ol,
            [(0.06, -0.10), (0.20, -0.06), (0.42, 0.06), (0.46, 0.10), (0.43, 0.12), (0.37, 0.07), (0.18, -0.02), (0.04, -0.04)],
            segs=20, center=tuple(dish_center), rot_xyz=dish_rot, cap_bottom=True, cap_top=True,
        )
        m_dish = Matrix.Translation(dish_center) @ Euler(dish_rot, "XYZ").to_matrix().to_4x4()
        rim_ctr = m_dish @ Vector((0.0, 0.0, 0.10))
        add_torus_ring(bm_cr, tuple(rim_ctr), 0.43, 0.022, major_segs=20, minor_segs=8, rot_xyz=dish_rot)
        # Dish dipole feed horn + 3 tripod feed struts
        p_tip = m_dish @ Vector((0.0, 0.0, 0.34))
        add_cylinder(bm_gm, tuple(p_tip), 0.045, 0.025, 0.12, segs=10, rot_xyz=dish_rot)
        for k in range(3):
            a = math.radians(k * 120.0)
            p_rim = m_dish @ Vector((0.36 * math.cos(a), 0.36 * math.sin(a), 0.07))
            add_tube_between(bm_gm, tuple(p_rim), tuple(p_tip), 0.014, segs=6)

        # Dual whip telemetry antennas rising cleanly to Z = 3.65m
        add_tube_between(bm_gm, (-0.18, 0.16, 2.90), (-0.22, 0.22, 3.65), 0.018, segs=8, r1=0.008)
        add_tube_between(bm_gm, (0.18, 0.16, 2.90), (0.21, 0.20, 3.48), 0.016, segs=8, r1=0.008)

        objs = [
            make_mesh_obj("MandoBeacon_OliveArmor", bm_ol, mats["mando_olive"], smooth=False),
            make_mesh_obj("MandoBeacon_ClanCrimson", bm_cr, mats["mando_crimson"], smooth=False),
            make_mesh_obj("MandoBeacon_Gunmetal", bm_gm, mats["dxn_gunmetal"], smooth=False),
            make_mesh_obj("MandoBeacon_MossBallast", bm_ms, mats["dxn_jungle_moss"], smooth=False),
            make_mesh_obj("MandoBeacon_AmberLens", bm_em, mats["em_mando_amber"], smooth=True),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_dxn_mando_beacon.glb", target_min_z=0.0)
        print(f"[GLB] pr_dxn_mando_beacon.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    # -----------------------------------------------------------------------
    # MODEL 2: pr_dxn_sith_obelisk.glb
    # Ancient Freedon Nadd Moss-Draped Cracked Sith Jungle Monolith
    # Footprint ~ 1.85m x 1.85m x 4.40m tall
    # -----------------------------------------------------------------------
    def build_dxn_sith_obelisk() -> None:
        clear_scene()
        mats = make_mats()
        bm_bs = bmesh.new()
        bm_ms = bmesh.new()
        bm_bz = bmesh.new()
        bm_em = bmesh.new()

        # 3-tiered stepped octagonal ancient carved Sith basalt plinth
        add_octa_prism(bm_bs, (0.0, 0.0, 0.16), (1.82, 1.82), 0.32, chamfer=0.28, bevel=0.025)
        add_octa_prism(bm_bs, (0.0, 0.0, 0.48), (1.46, 1.46), 0.34, chamfer=0.26, top_scale=0.94, bevel=0.022)
        add_octa_prism(bm_bs, (0.0, 0.0, 0.80), (1.16, 1.16), 0.32, chamfer=0.24, top_scale=0.90, bevel=0.020)

        # 4 angled carved basalt corner buttress fins anchoring the monolith shaft
        for k in range(4):
            ang = math.radians(k * 90.0 + 45.0)
            ca, sa = math.cos(ang), math.sin(ang)
            add_tapered_box(
                bm_bs, (0.64 * ca, 0.64 * sa, 0.72),
                (0.28, 0.42), (0.16, 0.16), 0.92,
                bevel=0.016, rot_xyz=(0.0, 0.0, ang),
            )

        # Lower obelisk monolith shaft (Z = 0.94 .. 2.52) with chamfered Sith bevels
        add_octa_prism(bm_bs, (0.0, 0.0, 1.72), (0.94, 0.94), 1.56, chamfer=0.22, top_scale=0.84, bevel=0.018)
        # Solid recessed basalt inner fracture core bridging Z = 2.44 .. 2.64 (deep shadow fissure, ZERO floating air gap!)
        add_octa_prism(bm_bs, (0.01, -0.005, 2.54), (0.64, 0.64), 0.22, chamfer=0.24, bevel=0.012)
        # Upper obelisk shaft above deep ancient tectonic fissure (Z = 2.56 .. 3.74, 2.5 deg ancient tilt!)
        add_octa_prism(
            bm_bs, (0.02, -0.01, 3.16), (0.78, 0.78), 1.18,
            chamfer=0.22, top_scale=0.76, bevel=0.018, rot_xyz=(0.025, -0.02, 0.04),
        )
        # Wedged fallen basalt rubble blocks resting solidly around the plinth base
        add_beveled_box(bm_bs, (0.74, -0.62, 0.14), (0.34, 0.28, 0.26), bevel=0.028, rot_xyz=(0.08, 0.12, 0.62))
        add_beveled_box(bm_bs, (-0.72, 0.56, 0.12), (0.28, 0.24, 0.22), bevel=0.024, rot_xyz=(-0.10, 0.08, -0.40))

        # Tarnished antique Sith bronze collar bands + fractured pyramidal apex capstone (to Z = 4.40)
        add_octa_prism(bm_bz, (0.0, 0.0, 0.98), (1.02, 1.02), 0.10, chamfer=0.24, bevel=0.010)
        add_octa_prism(bm_bz, (0.02, -0.01, 3.74), (0.64, 0.64), 0.12, chamfer=0.24, bevel=0.010, rot_xyz=(0.025, -0.02, 0.04))
        add_tapered_box(
            bm_bs, (0.03, -0.02, 4.10), (0.58, 0.58), (0.06, 0.06), 0.62,
            bevel=0.012, rot_xyz=(0.025, -0.02, 0.04),
        )

        # Recessed ancient Sith ember rune inlays on all 4 cardinal faces (flush with wall taper, <= 0.64!)
        for k in range(4):
            ang = math.radians(k * 90.0)
            ca, sa = math.cos(ang), math.sin(ang)
            # Lower rune strip sloping cleanly along wall taper (r=0.455 at z=1.18 -> r=0.405 at z=2.28)
            add_tube_between(bm_em, (0.452 * ca, 0.452 * sa, 1.18), (0.406 * ca, 0.406 * sa, 2.26), 0.036, segs=6)
            add_beveled_box(bm_bz, (0.455 * ca, 0.455 * sa, 1.16), (0.06, 0.22, 0.07), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
            add_beveled_box(bm_bz, (0.408 * ca, 0.408 * sa, 2.28), (0.06, 0.20, 0.07), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
            # Upper rune glyph strip above fracture (r=0.370 at z=2.76 -> r=0.320 at z=3.56)
            add_tube_between(bm_em, (0.370 * ca + 0.02, 0.370 * sa - 0.01, 2.76), (0.318 * ca + 0.02, 0.318 * sa - 0.01, 3.56), 0.030, segs=6)

        # Sculpted 3D velvety wet jungle moss cushions tucked snug along plinth ledges (100% grounded manifold!)
        moss_patches = [
            ((-0.52, -0.44, 0.34), (0.58, 0.42, 0.14), (0.08, -0.10, 0.42)),
            ((0.46, 0.48, 0.33), (0.54, 0.44, 0.14), (-0.06, 0.08, -0.35)),
            ((-0.44, 0.36, 0.66), (0.44, 0.34, 0.12), (0.06, 0.12, 0.25)),
            ((0.42, -0.36, 0.66), (0.42, 0.32, 0.12), (-0.08, -0.08, -0.50)),
            ((-0.26, -0.22, 2.54), (0.26, 0.22, 0.09), (0.06, -0.06, 0.35)),
        ]
        for ctr, sz, rot in moss_patches:
            add_beveled_box(bm_ms, ctr, sz, bevel=0.04, segs=2, rot_xyz=rot)

        # 3 thick gnarled clinging jungle vines hugging the obelisk corners tightly (zero protruding ends!)
        vine_paths = [
            [(-0.74, -0.38, 0.10), (-0.60, -0.34, 0.48), (-0.46, -0.28, 0.96), (-0.39, -0.10, 1.56), (-0.32, 0.18, 2.18), (-0.24, 0.24, 2.54)],
            [(0.70, 0.34, 0.10), (0.58, 0.28, 0.52), (0.44, 0.20, 1.05), (0.35, -0.14, 1.72), (0.26, -0.30, 2.34), (0.14, -0.28, 2.74)],
            [(-0.20, 0.74, 0.10), (-0.16, 0.58, 0.56), (0.10, 0.44, 1.18), (0.34, 0.30, 1.78), (0.32, 0.08, 2.28)],
        ]
        for vpath in vine_paths:
            for j in range(len(vpath) - 1):
                r_seg = 0.052 - 0.005 * j
                add_tube_between(bm_ms, vpath[j], vpath[j + 1], r_seg, segs=8, r1=max(r_seg - 0.005, 0.024))

        objs = [
            make_mesh_obj("SithObelisk_Basalt", bm_bs, mats["sith_basalt"], smooth=False),
            make_mesh_obj("SithObelisk_JungleMossVines", bm_ms, mats["dxn_jungle_moss"], smooth=True),
            make_mesh_obj("SithObelisk_BronzeTrim", bm_bz, mats["ond_bronze"], smooth=False),
            make_mesh_obj("SithObelisk_EmberRunes", bm_em, mats["em_sith_ember"], smooth=False),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_dxn_sith_obelisk.glb", target_min_z=0.0)
        print(f"[GLB] pr_dxn_sith_obelisk.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    # -----------------------------------------------------------------------
    # MODEL 3: pr_dxn_supply_cache.glb
    # Rain-Slick Mandalorian Field War-Crate Bunker / Munitions Cache
    # Footprint ~ 2.55m x 1.75m x 2.35m tall
    # -----------------------------------------------------------------------
    def build_dxn_supply_cache() -> None:
        clear_scene()
        mats = make_mats()
        bm_ol = bmesh.new()
        bm_cr = bmesh.new()
        bm_gm = bmesh.new()
        bm_co = bmesh.new()
        bm_bz = bmesh.new()
        bm_tp = bmesh.new()
        bm_em = bmesh.new()

        # Heavy slotted gunmetal ground skid pallet deck (min_z = 0.0)
        add_beveled_box(bm_gm, (0.0, 0.0, 0.08), (2.40, 1.56, 0.16), bevel=0.018)
        for sx in (-0.98, 0.0, 0.98):
            add_beveled_box(bm_gm, (sx, 0.0, 0.03), (0.18, 1.62, 0.06), bevel=0.010)
        for sy in (-0.76, 0.76):
            add_beveled_box(bm_ol, (0.0, sy, 0.13), (2.34, 0.08, 0.08), bevel=0.010)

        # 4 corner steel shelter uprights (front Z=2.22, rear Z=1.92 for monsoon slope!)
        posts = [
            (-1.12, -0.68, 2.22),
            (1.12, -0.68, 2.22),
            (-1.12, 0.68, 1.92),
            (1.12, 0.68, 1.92),
        ]
        for px, py, ph in posts:
            add_beveled_box(bm_gm, (px, py, ph * 0.5), (0.11, 0.11, ph), bevel=0.012)
            add_beveled_box(bm_bz, (px, py, 0.22), (0.16, 0.16, 0.12), bevel=0.012)
        # Perimeter eaves, cross-purlins & rear rain-guard rail
        add_tube_between(bm_gm, (-1.16, -0.68, 2.20), (1.16, -0.68, 2.20), 0.045, segs=8)
        add_tube_between(bm_gm, (-1.16, 0.68, 1.90), (1.16, 0.68, 1.90), 0.045, segs=8)
        for sx in (-1.12, -0.36, 0.36, 1.12):
            add_tube_between(bm_gm, (sx, -0.74, 2.22), (sx, 0.74, 1.90), 0.040, segs=8)
        # Side diagonal wind-braces
        for sx in (-1.12, 1.12):
            add_tube_between(bm_gm, (sx, 0.68, 1.34), (sx, 0.08, 2.02), 0.032, segs=6)
        # Corrugated sloped dark steel rain-shelter roof canopy
        add_beveled_box(bm_co, (0.0, 0.0, 2.12), (2.54, 1.72, 0.07), bevel=0.012, rot_xyz=(-0.21, 0.0, 0.0), uv_scale=0.55)
        # Bundled rolled wet field tarp strapped along the back roof beam
        add_cylinder(bm_tp, (0.0, 0.64, 1.98), 0.14, 0.14, 2.12, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        for sx in (-0.75, 0.0, 0.75):
            add_torus_ring(bm_gm, (sx, 0.64, 1.98), 0.145, 0.016, major_segs=14, minor_segs=6, rot_xyz=(0.0, math.pi * 0.5, 0.0))

        # Stacked Mandalorian war-munitions chests & crimson ordnance crate inside shelter
        # Lower-left large Clan Ordo olive ordnance chest
        add_octa_prism(bm_ol, (-0.54, 0.02, 0.54), (1.06, 0.88), 0.76, chamfer=0.14, bevel=0.018)
        add_beveled_box(bm_gm, (-0.54, 0.02, 0.94), (1.10, 0.92, 0.08), bevel=0.012)
        add_clasp_latch(bm_gm, bm_bz, (-0.82, -0.43, 0.68), w=0.09, h=0.16)
        add_clasp_latch(bm_gm, bm_bz, (-0.26, -0.43, 0.68), w=0.09, h=0.16)
        # Upper angled crimson munitions crate stacked atop left chest
        add_octa_prism(bm_cr, (-0.50, 0.06, 1.24), (0.78, 0.64), 0.52, chamfer=0.16, bevel=0.016, rot_xyz=(0.0, 0.0, 0.14))
        add_clasp_latch(bm_gm, bm_bz, (-0.52, -0.27, 1.24), w=0.08, h=0.14, rot_xyz=(0.0, 0.0, 0.14))
        # Center-right compact dark steel battery crate
        add_octa_prism(bm_gm, (0.34, 0.16, 0.44), (0.64, 0.64), 0.56, chamfer=0.16, bevel=0.015, rot_xyz=(0.0, 0.0, -0.06))
        add_beveled_box(bm_ol, (0.34, 0.16, 0.74), (0.66, 0.66, 0.06), bevel=0.010, rot_xyz=(0.0, 0.0, -0.06))

        # Twin pressurized ribbed fuel/tibanna cylinders racked on right side (+X)
        for cy in (-0.26, 0.24):
            add_lathe(
                bm_cr if cy < 0 else bm_ol,
                [(0.18, 0.16), (0.20, 0.22), (0.20, 0.92), (0.16, 1.04), (0.07, 1.12), (0.07, 1.20)],
                segs=14, center=(0.82, cy, 0.0),
            )
            add_torus_ring(bm_bz, (0.82, cy, 0.44), 0.205, 0.016, major_segs=14, minor_segs=6)
            add_torus_ring(bm_bz, (0.82, cy, 0.78), 0.205, 0.016, major_segs=14, minor_segs=6)
            add_cylinder(bm_bz, (0.82, cy, 1.22), 0.055, 0.055, 0.05, segs=10)

        # Hanging hooded caged amber field work-lamp under front roof eave
        add_tube_between(bm_gm, (0.0, -0.58, 2.18), (0.0, -0.58, 1.94), 0.022, segs=6)
        add_cylinder(bm_gm, (0.0, -0.58, 1.92), 0.15, 0.06, 0.09, segs=12)
        add_cylinder(bm_em, (0.0, -0.58, 1.80), 0.075, 0.065, 0.15, segs=12)
        add_cylinder(bm_bz, (0.0, -0.58, 1.71), 0.085, 0.085, 0.03, segs=12)

        objs = [
            make_mesh_obj("SupplyCache_OliveCrates", bm_ol, mats["mando_olive"], smooth=False),
            make_mesh_obj("SupplyCache_CrimsonAmmo", bm_cr, mats["mando_crimson"], smooth=False),
            make_mesh_obj("SupplyCache_SteelFrame", bm_gm, mats["dxn_gunmetal"], smooth=False),
            make_mesh_obj("SupplyCache_CorrugatedRoof", bm_co, mats["dxn_corrugated"], smooth=False),
            make_mesh_obj("SupplyCache_BrassFittings", bm_bz, mats["ond_bronze"], smooth=False),
            make_mesh_obj("SupplyCache_RolledTarp", bm_tp, mats["dxn_wet_tarp"], smooth=True),
            make_mesh_obj("SupplyCache_WorkLamp", bm_em, mats["em_mando_amber"], smooth=True),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_dxn_supply_cache.glb", target_min_z=0.0)
        print(f"[GLB] pr_dxn_supply_cache.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    # -----------------------------------------------------------------------
    # MODEL 4: pr_ond_iziz_barricade.glb
    # Onderon Iziz Military Checkpoint Barricade (Canon Aurebesh IZIZ / ROYAL / GUARD)
    # Footprint ~ 2.75m x 1.15m x 1.95m tall
    # -----------------------------------------------------------------------
    def build_ond_iziz_barricade() -> None:
        clear_scene()
        mats = make_mats()
        bm_ss = bmesh.new()
        bm_bz = bmesh.new()
        bm_gm = bmesh.new()
        bm_bg = bmesh.new()
        bm_sg = bmesh.new()
        bm_em = bmesh.new()

        # Heavy carved Iziz sandstone Jersey-barrier base blocks (3 stepped masonry segments)
        add_tapered_box(bm_ss, (-0.72, 0.0, 0.36), (0.98, 0.78), (0.94, 0.48), 0.72, bevel=0.022)
        add_tapered_box(bm_ss, (0.28, 0.0, 0.36), (1.02, 0.78), (0.98, 0.48), 0.72, bevel=0.022)
        # Heavy sandstone right-wing anchor pillar for the Royal Guard Aurebesh checkpoint signpost
        add_octa_prism(bm_ss, (1.04, 0.0, 0.46), (0.58, 0.68), 0.92, chamfer=0.22, bevel=0.020)
        add_octa_prism(bm_bz, (1.04, 0.0, 0.96), (0.62, 0.72), 0.10, chamfer=0.22, bevel=0.012)
        # Decorative carved sandstone plinth footing trim
        add_beveled_box(bm_ss, (-0.22, 0.0, 0.07), (2.12, 0.88, 0.14), bevel=0.018)

        # Bolted sloped dark gunmetal & cast-bronze Royal Guard armored blast shield breastwork
        add_tapered_box(bm_gm, (-0.22, -0.02, 0.98), (1.92, 0.24), (1.84, 0.14), 0.56, bevel=0.014, rot_xyz=(0.14, 0.0, 0.0))
        # Bronze armored cap rail + 4 riveted vertical gusset ribs + firing slit hood
        add_beveled_box(bm_bz, (-0.22, 0.02, 1.28), (1.90, 0.20, 0.08), bevel=0.012)
        for rx in (-1.02, -0.48, 0.04, 0.58):
            add_tapered_box(bm_bz, (rx, -0.14, 0.94), (0.10, 0.20), (0.08, 0.10), 0.62, bevel=0.010)
            add_beveled_box(bm_bz, (rx, -0.34, 0.34), (0.12, 0.16, 0.44), bevel=0.012)
        # Center Royal Guard emblem shield boss on front blast plate (-Y)
        add_octa_prism(bm_bz, (-0.22, -0.16, 0.98), (0.44, 0.10), 0.40, chamfer=0.30, bevel=0.010, rot_xyz=(0.14, 0.0, 0.0))

        # 3 angled forward anti-speeder forged iron cheval-de-frise spikes along -Y toe
        for sx in (-0.84, -0.22, 0.40):
            add_tube_between(bm_gm, (sx, -0.22, 0.12), (sx, -0.58, 0.52), 0.040, segs=8, r1=0.010)
            add_beveled_box(bm_gm, (sx, -0.32, 0.10), (0.16, 0.26, 0.10), bevel=0.010)

        # Stacked sun-bleached burlap sandbags & rear power-cell ammo crate tucked behind +Y lip
        bag_specs = [
            ((-0.82, 0.40, 0.14), (0.56, 0.30, 0.22), 0.06),
            ((-0.24, 0.42, 0.14), (0.58, 0.30, 0.22), -0.05),
            ((-0.52, 0.38, 0.34), (0.54, 0.28, 0.20), 0.04),
            ((0.36, 0.42, 0.14), (0.54, 0.30, 0.22), 0.08),
        ]
        for ctr, sz, rz in bag_specs:
            add_beveled_box(bm_bg, ctr, sz, bevel=0.055, segs=2, rot_xyz=(0.0, 0.0, rz))
        add_octa_prism(bm_gm, (0.42, 0.36, 0.42), (0.46, 0.34), 0.36, chamfer=0.16, bevel=0.012, rot_xyz=(0.0, 0.0, -0.10))

        # Tall upright bronze checkpoint signpost frame on right sandstone pillar (+X = 1.04)
        for dx in (-0.34, 0.34):
            add_beveled_box(bm_bz, (1.04 + dx, 0.0, 1.42), (0.06, 0.08, 0.88), bevel=0.008)
        add_beveled_box(bm_bz, (1.04, 0.0, 1.84), (0.76, 0.10, 0.07), bevel=0.010)
        add_beveled_box(bm_bz, (1.04, 0.0, 1.02), (0.76, 0.10, 0.07), bevel=0.010)
        # Double-sided framed Canon Aurebesh plaque: IZIZ / ROYAL / GUARD (ZERO English!)
        add_sign_panel(bm_sg, (1.04, 0.0, 1.43), width=0.64, height=0.74, thick=0.042, rot_z_deg=0.0)
        # Hooded warm amber checkpoint caution lamp atop signpost
        add_cylinder(bm_bz, (1.04, 0.0, 1.90), 0.085, 0.085, 0.06, segs=12)
        add_cylinder(bm_em, (1.04, 0.0, 1.98), 0.065, 0.055, 0.12, segs=12)
        add_cylinder(bm_bz, (1.04, 0.0, 2.06), 0.095, 0.025, 0.06, segs=12)

        objs = [
            make_mesh_obj("IzizBarricade_Sandstone", bm_ss, mats["ond_sandstone"], smooth=False),
            make_mesh_obj("IzizBarricade_RoyalBronze", bm_bz, mats["ond_bronze"], smooth=False),
            make_mesh_obj("IzizBarricade_BlastSteel", bm_gm, mats["dxn_gunmetal"], smooth=False),
            make_mesh_obj("IzizBarricade_Sandbags", bm_bg, mats["ond_sandbag"], smooth=True),
            make_mesh_obj("IzizBarricade_AurebeshSign", bm_sg, mats["ond_aurebesh_sign"], smooth=False),
            make_mesh_obj("IzizBarricade_AmberLamp", bm_em, mats["em_ond_ember"], smooth=True),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_ond_iziz_barricade.glb", target_min_z=0.0)
        print(f"[GLB] pr_ond_iziz_barricade.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    # -----------------------------------------------------------------------
    # MODEL 5: pr_ond_bazaar_canopy.glb
    # Sun-Bleached Woven Onderon Iziz Open-Air Market Pavilion
    # Footprint ~ 3.50m x 2.20m x 3.20m tall (watertight catenary canopy!)
    # -----------------------------------------------------------------------
    def build_ond_bazaar_canopy() -> None:
        clear_scene()
        mats = make_mats()
        bm_ss = bmesh.new()
        bm_wd = bmesh.new()
        bm_bz = bmesh.new()
        bm_fb = bmesh.new()
        bm_pt = bmesh.new()
        bm_em = bmesh.new()

        # 4 carved Onderon sandstone octagonal pedestals + oiled cedar columns + bronze capitals
        corners = [
            (-1.58, -0.94, 2.74),
            (1.58, -0.94, 2.74),
            (-1.58, 0.94, 2.48),
            (1.58, 0.94, 2.48),
        ]
        for cx, cy, ch in corners:
            add_octa_prism(bm_ss, (cx, cy, 0.22), (0.38, 0.38), 0.44, chamfer=0.28, top_scale=0.88, bevel=0.018)
            add_cylinder(bm_bz, (cx, cy, 0.47), 0.14, 0.12, 0.08, segs=12)
            add_cylinder(bm_wd, (cx, cy, 0.48 + (ch - 0.48) * 0.5), 0.085, 0.075, ch - 0.48, segs=12)
            add_cylinder(bm_bz, (cx, cy, ch - 0.06), 0.12, 0.14, 0.14, segs=12)
            # Decorative cast-bronze spire finial crowning each corner post
            add_lathe(bm_bz, [(0.09, ch + 0.02), (0.06, ch + 0.10), (0.08, ch + 0.16), (0.015, ch + 0.30)], segs=10, center=(cx, cy, 0.0))

        # Horizontal perimeter eaves, arched front timber valance beam & pitched central ridge pole
        add_beveled_box(bm_wd, (0.0, -0.94, 2.72), (3.30, 0.11, 0.12), bevel=0.012)
        add_beveled_box(bm_wd, (0.0, 0.94, 2.46), (3.30, 0.11, 0.12), bevel=0.012)
        add_beveled_box(bm_wd, (0.0, 0.0, 3.06), (3.42, 0.12, 0.13), bevel=0.012)
        # Side roof rafters & curved Onderon cast-bronze arched knee-brackets
        for sx in (-1.58, 1.58):
            add_tube_between(bm_wd, (sx, -0.96, 2.72), (sx, 0.0, 3.06), 0.052, segs=8)
            add_tube_between(bm_wd, (sx, 0.96, 2.46), (sx, 0.0, 3.06), 0.052, segs=8)
            # Arched decorative bronze knee braces inside front & back posts
            inward = -1.0 if sx > 0 else 1.0
            add_swept_polyline(
                bm_bz,
                [(sx, -0.94, 2.12), (sx + inward * 0.16, -0.94, 2.42), (sx + inward * 0.44, -0.94, 2.66)],
                0.055, 0.055,
            )
            add_swept_polyline(
                bm_bz,
                [(sx, 0.94, 1.92), (sx + inward * 0.16, 0.94, 2.20), (sx + inward * 0.44, 0.94, 2.42)],
                0.055, 0.055,
            )

        # Watertight 3D solid thick curved catenary woven Onderon awning (ZERO degenerate UVs, ZERO backfaces!)
        nx, ny = 10, 8
        x_vals = np.linspace(-1.74, 1.74, nx + 1)
        y_vals = np.linspace(-1.10, 1.10, ny + 1)

        def canopy_z(x: float, y: float) -> float:
            ty = abs(y) / 1.10
            eave_z = 2.74 if y < 0 else 2.48
            ridge_z = 3.12
            base_z = ridge_z * (1.0 - ty) + eave_z * ty
            # Natural woven fabric gravity catenary sag between posts
            sag_x = math.sin(math.pi * ((x + 1.74) / 3.48)) * 0.085
            sag_y = math.sin(math.pi * ty) * 0.065
            return base_z - sag_x - sag_y

        thick = 0.044
        uv_layer = bm_fb.loops.layers.uv.verify()
        top_g, bot_g = [], []
        for ix in range(nx + 1):
            t_row, b_row = [], []
            xv = float(x_vals[ix])
            for iy in range(ny + 1):
                yv = float(y_vals[iy])
                zv = canopy_z(xv, yv)
                t_row.append(bm_fb.verts.new(Vector((xv, yv, zv))))
                b_row.append(bm_fb.verts.new(Vector((xv, yv, zv - thick))))
            top_g.append(t_row)
            bot_g.append(b_row)

        def add_fab_quad(q: tuple, is_rim: bool = False) -> None:
            f = bm_fb.faces.new(q)
            if not is_rim:
                for lp in f.loops:
                    u = (lp.vert.co.x + 1.74) / 3.48
                    v = (lp.vert.co.y + 1.10) / 2.20
                    lp[uv_layer].uv = (u, v)
            else:
                for lp, uv in zip(f.loops, ((0.0, 0.0), (0.16, 0.0), (0.16, 0.05), (0.0, 0.05))):
                    lp[uv_layer].uv = uv

        for ix in range(nx):
            for iy in range(ny):
                add_fab_quad((top_g[ix][iy], top_g[ix + 1][iy], top_g[ix + 1][iy + 1], top_g[ix][iy + 1]))
                add_fab_quad((bot_g[ix][iy + 1], bot_g[ix + 1][iy + 1], bot_g[ix + 1][iy], bot_g[ix][iy]))
        for ix in range(nx):
            add_fab_quad((bot_g[ix][0], bot_g[ix + 1][0], top_g[ix + 1][0], top_g[ix][0]), is_rim=True)
            add_fab_quad((bot_g[ix + 1][ny], bot_g[ix][ny], top_g[ix][ny], top_g[ix + 1][ny]), is_rim=True)
        for iy in range(ny):
            add_fab_quad((bot_g[0][iy + 1], bot_g[0][iy], top_g[0][iy], top_g[0][iy + 1]), is_rim=True)
            add_fab_quad((bot_g[nx][iy], bot_g[nx][iy + 1], top_g[nx][iy + 1], top_g[nx][iy]), is_rim=True)

        # Draped woven front & rear valance trim panels hanging cleanly along eaves (solid beveled strips)
        for ix in range(5):
            vx = -1.32 + ix * 0.66
            add_beveled_box(bm_fb, (vx, -1.07, 2.54), (0.60, 0.036, 0.24), bevel=0.008)
            add_beveled_box(bm_fb, (vx, 1.07, 2.28), (0.60, 0.036, 0.22), bevel=0.008)

        # Rear tucked Onderon merchant stall counter + terracotta spice amphorae + rolled textiles (+Y)
        add_beveled_box(bm_wd, (0.0, 0.56, 0.42), (2.36, 0.64, 0.84), bevel=0.018)
        add_beveled_box(bm_ss, (0.0, 0.56, 0.88), (2.46, 0.72, 0.08), bevel=0.014)
        # 3 lathe-turned terracotta spice amphorae & bowls on & beside the merchant counter
        # Non-zero delta-Z across lip steps guarantees 0 degenerate cylindrical UVs!
        amph_prof = [(0.11, 0.0), (0.19, 0.14), (0.21, 0.30), (0.14, 0.46), (0.08, 0.54), (0.11, 0.60), (0.09, 0.612), (0.06, 0.52)]
        add_lathe(bm_pt, amph_prof, segs=16, center=(-1.05, 0.46, 0.0))
        add_lathe(bm_pt, [(r * 0.78, z * 0.78) for r, z in amph_prof], segs=16, center=(-0.72, 0.54, 0.92))
        add_lathe(bm_pt, [(r * 0.68, z * 0.68) for r, z in amph_prof], segs=16, center=(-0.38, 0.58, 0.92))
        # Rolled woven spice-market carpets displayed along right side of counter
        for rx, ry, rz in ((0.46, 0.56, 1.01), (0.68, 0.58, 1.01), (0.57, 0.57, 1.18)):
            add_cylinder(bm_fb, (rx, ry, rz), 0.10, 0.10, 0.64, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.12))

        # Hanging pierced cast-bronze open-cage bazaar lantern under ridge pole
        add_tube_between(bm_bz, (0.0, -0.14, 3.04), (0.0, -0.14, 2.50), 0.018, segs=6)
        add_lathe(bm_bz, [(0.04, 2.50), (0.18, 2.40), (0.16, 2.365), (0.10, 2.352)], segs=12, center=(0.0, -0.14, 0.0))
        add_lathe(bm_bz, [(0.15, 2.10), (0.12, 2.04), (0.06, 1.98), (0.018, 1.92)], segs=12, center=(0.0, -0.14, 0.0))
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_tube_between(
                bm_bz,
                (0.145 * math.cos(a), -0.14 + 0.145 * math.sin(a), 2.38),
                (0.135 * math.cos(a), -0.14 + 0.135 * math.sin(a), 2.08),
                0.014, segs=6,
            )
        add_cylinder(bm_em, (0.0, -0.14, 2.23), 0.092, 0.082, 0.22, segs=12)

        objs = [
            make_mesh_obj("BazaarCanopy_SandstonePlinths", bm_ss, mats["ond_sandstone"], smooth=False),
            make_mesh_obj("BazaarCanopy_CedarFrame", bm_wd, mats["ond_timber"], smooth=False),
            make_mesh_obj("BazaarCanopy_BronzeAccents", bm_bz, mats["ond_bronze"], smooth=False),
            make_mesh_obj("BazaarCanopy_WovenAwning", bm_fb, mats["ond_bazaar_fabric"], smooth=True),
            make_mesh_obj("BazaarCanopy_SpiceAmphorae", bm_pt, mats["ond_pottery"], smooth=True),
            make_mesh_obj("BazaarCanopy_LanternCore", bm_em, mats["em_ond_ember"], smooth=True),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_ond_bazaar_canopy.glb", target_min_z=0.0)
        print(f"[GLB] pr_ond_bazaar_canopy.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    # -----------------------------------------------------------------------
    # MODEL 6: pr_ond_plaza_lantern.glb
    # Cast-Bronze Iziz Royal Street Brazier / Lantern
    # Footprint ~ 1.05m x 1.05m x 3.15m tall
    # -----------------------------------------------------------------------
    def build_ond_plaza_lantern() -> None:
        clear_scene()
        mats = make_mats()
        bm_ss = bmesh.new()
        bm_bz = bmesh.new()
        bm_gm = bmesh.new()
        bm_em = bmesh.new()

        # Grounded stepped octagonal carved Iziz sandstone architectural plinth
        add_octa_prism(bm_ss, (0.0, 0.0, 0.14), (1.02, 1.02), 0.28, chamfer=0.30, bevel=0.020)
        add_octa_prism(bm_ss, (0.0, 0.0, 0.44), (0.76, 0.76), 0.34, chamfer=0.30, top_scale=0.86, bevel=0.018)
        # Recessed bronze corner collar plates around plinth waist
        for k in range(4):
            ang = math.radians(k * 90.0)
            add_beveled_box(bm_bz, (0.35 * math.cos(ang), 0.35 * math.sin(ang), 0.42), (0.06, 0.24, 0.24), bevel=0.008, rot_xyz=(0.0, 0.0, ang))

        # Lathe-turned cast-bronze royal column with collared waist rings & flared lotus brazier bowl
        col_prof = [
            (0.32, 0.60), (0.28, 0.70), (0.18, 0.80), (0.15, 1.18),
            (0.20, 1.24), (0.20, 1.30), (0.14, 1.36), (0.125, 1.88),
            (0.18, 1.96), (0.14, 2.04), (0.26, 2.12), (0.36, 2.22),
            (0.32, 2.26), (0.22, 2.18),
        ]
        add_lathe(bm_bz, col_prof, segs=16)

        # 4 scrolled Onderon royal volute buttress ribs curving up from plinth to lotus brazier collar
        # Radial up_hint=(ca, sa, 0) keeps every cross-section 100% twist-free (ZERO pinched backfaces!)
        for k in range(4):
            ang = math.radians(k * 90.0 + 45.0)
            ca, sa = math.cos(ang), math.sin(ang)
            add_swept_polyline(
                bm_bz,
                [
                    (0.34 * ca, 0.34 * sa, 0.62),
                    (0.28 * ca, 0.28 * sa, 1.04),
                    (0.22 * ca, 0.22 * sa, 1.54),
                    (0.24 * ca, 0.24 * sa, 1.96),
                    (0.33 * ca, 0.33 * sa, 2.22),
                ],
                0.055, 0.048,
                up_hint=(ca, sa, 0.0),
            )

        # Darkened wrought-iron inner hearth fire-bowl + glowing warm ember core (<= 0.70)
        add_cylinder(bm_gm, (0.0, 0.0, 2.22), 0.24, 0.20, 0.14, segs=14)
        add_lathe(
            bm_em,
            [(0.14, 2.28), (0.17, 2.40), (0.16, 2.58), (0.11, 2.70), (0.03, 2.74)],
            segs=14,
        )

        # 4-sided ornate cast-bronze lantern cage ribs + protective mid-rings + Onderon crown finial
        for k in range(4):
            ang = math.radians(k * 90.0 + 45.0)
            ca, sa = math.cos(ang), math.sin(ang)
            add_swept_polyline(
                bm_bz,
                [
                    (0.32 * ca, 0.32 * sa, 2.22),
                    (0.28 * ca, 0.28 * sa, 2.48),
                    (0.26 * ca, 0.26 * sa, 2.72),
                    (0.16 * ca, 0.16 * sa, 2.86),
                ],
                0.048, 0.042,
                up_hint=(ca, sa, 0.0),
            )
        add_torus_ring(bm_bz, (0.0, 0.0, 2.48), 0.27, 0.022, major_segs=16, minor_segs=8)
        add_torus_ring(bm_bz, (0.0, 0.0, 2.74), 0.24, 0.024, major_segs=16, minor_segs=8)
        # Vented pagoda royal crown roof & pointed Onderon spire finial (to Z = 3.16)
        add_lathe(
            bm_bz,
            [(0.34, 2.76), (0.28, 2.84), (0.18, 2.92), (0.09, 2.98), (0.05, 3.04), (0.015, 3.16)],
            segs=12,
        )

        objs = [
            make_mesh_obj("PlazaLantern_SandstonePlinth", bm_ss, mats["ond_sandstone"], smooth=False),
            make_mesh_obj("PlazaLantern_CastBronze", bm_bz, mats["ond_bronze"], smooth=True),
            make_mesh_obj("PlazaLantern_IronBowl", bm_gm, mats["dxn_gunmetal"], smooth=False),
            make_mesh_obj("PlazaLantern_EmberCore", bm_em, mats["em_ond_ember"], smooth=True),
        ]
        bmin, bmax = export_odyssey_glb([o for o in objs if o], models_dir / "pr_ond_plaza_lantern.glb", target_min_z=0.0)
        print(f"[GLB] pr_ond_plaza_lantern.glb | size=({bmax[0]-bmin[0]:.2f}, {bmax[1]-bmin[1]:.2f}, {bmax[2]-bmin[2]:.2f})")

    builders = {
        "pr_dxn_mando_beacon": build_dxn_mando_beacon,
        "pr_dxn_sith_obelisk": build_dxn_sith_obelisk,
        "pr_dxn_supply_cache": build_dxn_supply_cache,
        "pr_ond_iziz_barricade": build_ond_iziz_barricade,
        "pr_ond_bazaar_canopy": build_ond_bazaar_canopy,
        "pr_ond_plaza_lantern": build_ond_plaza_lantern,
    }
    for name, fn in builders.items():
        if only and name not in only:
            continue
        fn()


def main() -> None:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    ap = argparse.ArgumentParser(description="Dxun (401..404dxn) & Onderon Iziz (501..506ond) 3D World Remaster Kit")
    ap.add_argument("--check-layout", action="store_true", help="Verify retail walkmesh/GIT/modded clearances live")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output worktree pack/ directory for GLBs & textures")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Emit [[room_replacements]] TOML fragment")
    ap.add_argument("--only", type=str, default="", help="Comma-separated subset of GLB names to rebuild")
    args = ap.parse_args(argv)

    room_origins = verify_layout_clearances()

    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml, room_origins)

    if args.pack_dir is not None:
        only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
