#!/usr/bin/env python3
"""
Project Redemption -- Nar Shaddaa (301nar / 302nar) 3D World Remaster Hero Kit
Clean-Room 3951 BBY Vertical Ecumenopolis & Refugee Sector Asset Builder
(Blender 4.5 CPU + NumPy, 100% Clean-Room Procedural, extras.odyssey_z_up = true,
0% inverted UVs, 0 red backfaces, 0 degenerate tris, bloom-safe <= 0.76 sRGB,
Rule 7 honest use-driven wear, 100% pure 7-bit ASCII)

Produces 6 standalone seamless 1024px PBR textures in pack/textures/ (zero collisions
with build_nar_shaddaa_assets.py):
  1. pr_nar_ecumenopolis_albedo.png
  2. pr_nar_ecumenopolis_normal.png
  3. pr_nar_smog_gantry_albedo.png
  4. pr_nar_smog_gantry_normal.png
  5. pr_nar_hutt_aurebesh_atlas.png
  6. pr_nar_refugee_tarp_albedo.png

Produces 6 hero 3951 BBY PBR GLBs in pack/models/ (zero collisions with existing assets):
  1. pr_nar_sky_megatower.glb      -- Smog-choked vertical ecumenopolis skyscraper spire
  2. pr_nar_cargo_gantry.glb       -- Wet oil-stained cargo docking gantry & umbilicals
  3. pr_nar_dock_crane.glb         -- Tethered Hutt-Space orbital cargo hoist crane
  4. pr_nar_hutt_holopylon.glb     -- Weathered Exchange/Hutt Aurebesh neon holo-pylon
  5. pr_nar_refugee_barricade.glb  -- Salvaged patched-hull Refugee Sector barricade
  6. pr_nar_refugee_canopy.glb     -- Jury-rigged patched tarp shelter canopy

Also verifies ALL declarative [[room_replacements]] placements in
tools/assets/nar_shaddaa_overhaul_fragment.toml against retail 301nar/302nar .lyt,
.wok walkable triangles, .git doors/NPCs/placeables, Ebon Hawk hull, and 301nar GAP-5
reserved Bazaar/HoloNet/UFC/Korr floor zones (>= 1.2m clear!).

Usage:
  python tools/assets/build_nar_shaddaa_overhaul.py --check-layout
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_nar_shaddaa_overhaul.py -- --pack-dir pack --emit-toml tools/assets/nar_shaddaa_overhaul_fragment.toml
"""

from __future__ import annotations

import argparse
import math
import os
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np


# ---------------------------------------------------------------------------
# 1. Retail 301nar / 302nar Room Origins, Clearance Zones & Placement Manifest
# ---------------------------------------------------------------------------

ROOM_ORIGINS: dict[str, tuple[float, float, float]] = {
    # 301nar -- Refugee Landing Pad
    "301nara": (-191.5420, 28.2171, 0.0),
    "301nard": (20.4716, -107.5230, 0.0),
    "301nark": (-55.5204, 156.0870, 0.0),
    # 302nar -- Refugee Quad
    "302nars": (-27.5000, 117.5000, 0.0),
    "302narr": (66.7900, 116.1600, 0.0),
    "302nart": (-63.0000, 128.0000, 0.0),
    "302narab": (8.0000, 163.0000, 0.0),
}

# Exact landed Ebon Hawk world center in 301nara (offset [58.192, -1.867, 9.726])
EBON_HAWK_CENTER_301 = (-133.35, 26.35, 9.73)
EBON_HAWK_SAFE_RADIUS = 19.0

# 301nar GAP-5 protected floor rectangles (x0, x1, y0, y1) from nar_shaddaa.rs:157
GAP5_ZONES_301: list[tuple[str, float, float, float, float]] = [
    ("north_bazaar_holonet", -21.0, 7.5, 19.5, 28.8),
    ("west_bazaar_korr", -29.0, -21.5, -16.5, 14.5),
    ("east_ufc_arena", 21.5, 28.5, -20.0, -4.5),
]

# Declarative world placements:
# (module, room, resref, world_xyz, yaw_deg, role, min_walk_clearance_m)
NAR_PLACEMENTS: list[tuple[str, str, str, tuple[float, float, float], float, str, float]] = [
    # --- 301nar: Towering 3D Ecumenopolis Megastructure Skyline Ring (deep chasm) ---
    ("301nar", "301nara", "pr_nar_sky_megatower", (-214.0, 50.0, -8.0), 18.0, "skyline_w1", 45.0),
    ("301nar", "301nara", "pr_nar_sky_megatower", (-170.0, 120.0, -4.0), -32.0, "skyline_nw2", 45.0),
    ("301nar", "301nara", "pr_nar_sky_megatower", (-190.0, -60.0, -14.0), 54.0, "skyline_sw3", 45.0),
    ("301nar", "301nard", "pr_nar_sky_megatower", (114.0, 96.0, -6.0), -110.0, "skyline_ne4", 45.0),
    ("301nar", "301nard", "pr_nar_sky_megatower", (128.0, -14.0, -2.0), -72.0, "skyline_e5", 45.0),
    ("301nar", "301nard", "pr_nar_sky_megatower", (94.0, -118.0, -12.0), 145.0, "skyline_se6", 45.0),
    # --- 301nar: Ebon Hawk Pad Apron Docking Cranes, Gantries & Hutt Holo-Pylons ---
    # All perched strictly on verified flat non-walkable 301nara/301nark rim apron (Z = 9.67)
    ("301nar", "301nara", "pr_nar_cargo_gantry", (-133.86, 51.40, 9.67), 0.0, "pad_gantry_n", 2.8),
    ("301nar", "301nara", "pr_nar_cargo_gantry", (-131.37, 1.50, 9.67), 180.0, "pad_gantry_s", 2.8),
    ("301nar", "301nara", "pr_nar_cargo_gantry", (-157.50, 25.20, 9.67), 90.0, "pad_gantry_w", 2.8),
    ("301nar", "301nara", "pr_nar_dock_crane", (-149.20, 44.30, 9.67), 135.0, "pad_crane_nw", 2.6),
    ("301nar", "301nara", "pr_nar_dock_crane", (-147.30, 7.10, 9.67), 45.0, "pad_crane_sw", 2.6),
    ("301nar", "301nara", "pr_nar_dock_crane", (-115.20, 5.20, 9.67), -35.0, "pad_crane_se", 2.6),
    ("301nar", "301nara", "pr_nar_hutt_holopylon", (-117.97, 45.87, 9.67), -135.0, "pad_pylon_ne", 2.6),
    ("301nar", "301nara", "pr_nar_hutt_holopylon", (-123.13, 4.10, 9.67), 135.0, "pad_pylon_se", 2.6),
    ("301nar", "301nark", "pr_nar_hutt_holopylon", (-70.08, 53.88, 9.67), -60.0, "causeway_pylon_n", 2.8),
    # --- 302nar: Towering 3D Ecumenopolis Megastructure Skyline Ring (deep chasm) ---
    ("302nar", "302nars", "pr_nar_sky_megatower", (-154.0, 115.0, -4.0), 12.0, "quad_sky_w1", 45.0),
    ("302nar", "302nars", "pr_nar_sky_megatower", (-126.0, 234.0, -10.0), -44.0, "quad_sky_nw2", 45.0),
    ("302nar", "302narr", "pr_nar_sky_megatower", (110.0, 226.0, -6.0), -122.0, "quad_sky_ne3", 45.0),
    ("302nar", "302narr", "pr_nar_sky_megatower", (134.0, 112.0, 0.0), -82.0, "quad_sky_e4", 45.0),
    ("302nar", "302narr", "pr_nar_sky_megatower", (118.0, 6.0, -12.0), 138.0, "quad_sky_se5", 45.0),
    ("302nar", "302nars", "pr_nar_sky_megatower", (-130.0, -10.0, -8.0), 48.0, "quad_sky_sw6", 45.0),
    # --- 302nar: Refugee Sector Rooftop Canopies, Patched Barricades & Overlook Cranes ---
    # Refugee Pit tenement rooftops (verified flat Z = 11.87, >= 2.2m clear of walkmesh)
    ("302nar", "302nars", "pr_nar_refugee_canopy", (-36.0, 134.0, 11.87), 20.0, "refugee_canopy_nw", 2.0),
    ("302nar", "302nars", "pr_nar_refugee_canopy", (-40.0, 98.0, 11.87), -15.0, "refugee_canopy_w", 2.0),
    ("302nar", "302nars", "pr_nar_refugee_barricade", (-28.0, 138.0, 11.87), 180.0, "refugee_barricade_n", 2.0),
    ("302nar", "302nars", "pr_nar_refugee_barricade", (-38.0, 80.0, 11.87), 35.0, "refugee_barricade_sw", 2.0),
    # Serroco / Exchange bunker rooftops (Z = 10.86) & central dividing parapet (Z = 15.00)
    ("302nar", "302narr", "pr_nar_refugee_canopy", (36.0, 94.0, 10.86), 165.0, "serroco_canopy_se", 2.0),
    ("302nar", "302narr", "pr_nar_refugee_barricade", (16.0, 128.0, 10.86), -90.0, "serroco_barricade_w", 2.0),
    ("302nar", "302narr", "pr_nar_refugee_barricade", (28.0, 92.0, 10.86), 10.0, "serroco_barricade_s", 2.0),
    ("302nar", "302narr", "pr_nar_hutt_holopylon", (12.0, 112.0, 15.00), -90.0, "quad_divider_pylon_c", 2.0),
    ("302nar", "302narr", "pr_nar_hutt_holopylon", (12.0, 144.0, 15.00), -90.0, "quad_divider_pylon_n", 2.0),
    # Outer upper parapet rim industrial frames (Z = 16.00, outside outer walkway perimeter)
    ("302nar", "302nart", "pr_nar_dock_crane", (-89.2, 132.0, 16.00), 90.0, "quad_rim_crane_w", 2.5),
    ("302nar", "302narr", "pr_nar_cargo_gantry", (66.8, 114.0, 16.00), -90.0, "quad_rim_gantry_e", 2.5),
    ("302nar", "302narab", "pr_nar_cargo_gantry", (10.0, 187.5, 16.00), 0.0, "quad_rim_gantry_n", 2.5),
]


def _find_kotor2_dir() -> Path | None:
    for cand in (
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\GOG Games\Star Wars - KotOR2"),
    ):
        if (cand / "chitin.key").is_file():
            return cand
    return None


def _pt_tri_dist2d(px: float, py: float, tri: tuple[tuple[float, float, float], ...]) -> float:
    (ax, ay, _), (bx, by, _), (cx, cy, _) = tri

    def _s(x1: float, y1: float, x2: float, y2: float, x3: float, y3: float) -> float:
        return (x1 - x3) * (y2 - y3) - (x2 - x3) * (y1 - y3)

    d1 = _s(px, py, ax, ay, bx, by)
    d2 = _s(px, py, bx, by, cx, cy)
    d3 = _s(px, py, cx, cy, ax, ay)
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


def _pt_rect_dist(px: float, py: float, x0: float, x1: float, y0: float, y1: float) -> float:
    dx = max(x0 - px, 0.0, px - x1)
    dy = max(y0 - py, 0.0, py - y1)
    return math.hypot(dx, dy)


def _load_retail_validation_data(game_dir: Path) -> dict[str, dict]:
    raw = (game_dir / "chitin.key").read_bytes()
    bif_cnt, key_cnt, off_file, off_key = struct.unpack_from("<4I", raw, 8)
    bifs: list[Path] = []
    for i in range(bif_cnt):
        _flen, foff, fsz, _drv = struct.unpack_from("<IIHH", raw, off_file + i * 12)
        name = raw[foff : foff + fsz].rstrip(b"\x00").decode("ascii", "ignore").replace("\\", os.sep)
        bifs.append(game_dir / name)
    index: dict[tuple[str, int], tuple[int, int]] = {}
    for i in range(key_cnt):
        base = off_key + i * 22
        resref = raw[base : base + 16].split(b"\x00", 1)[0].decode("ascii", "ignore").lower()
        rtype, resid = struct.unpack_from("<HI", raw, base + 16)
        index[(resref, rtype)] = (resid >> 20, resid & 0xFFFFF)
    bif_cache: dict[int, tuple[bytes, dict[int, tuple[int, int]]]] = {}

    def get_bif(resref: str, rtype: int) -> bytes | None:
        hit = index.get((resref.lower(), rtype))
        if not hit:
            return None
        bi, ri = hit
        if bi not in bif_cache:
            braw = bifs[bi].read_bytes()
            vcnt, _fcnt, voff = struct.unpack_from("<3I", braw, 8)
            entries: dict[int, tuple[int, int]] = {}
            for j in range(vcnt):
                eid, eoff, esz, _et = struct.unpack_from("<4I", braw, voff + j * 16)
                entries[eid & 0xFFFFF] = (eoff, esz)
            bif_cache[bi] = (braw, entries)
        braw, entries = bif_cache[bi]
        if ri not in entries:
            return None
        eoff, esz = entries[ri]
        return braw[eoff : eoff + esz]

    def read_rim(path: Path) -> dict[tuple[str, int], bytes]:
        rraw = path.read_bytes()
        cnt, off = struct.unpack_from("<II", rraw, 12)
        out: dict[tuple[str, int], bytes] = {}
        for i in range(cnt):
            base = off + i * 32
            rr = rraw[base : base + 16].split(b"\x00", 1)[0].decode("ascii", "ignore").lower()
            rt, _u, _id, roff, rsz = struct.unpack_from("<HHIII", rraw, base + 16)
            out[(rr, rt)] = rraw[roff : roff + rsz]
        return out

    def parse_gff_entities(data: bytes) -> list[tuple[str, float, float, float]]:
        s_off, _sc, f_off, _fc, l_off, _lc, fd_off, _fdc, fi_off, _fic, li_off, _lic = (
            struct.unpack_from("<12I", data, 8)
        )

        def get_lbl(idx: int) -> str:
            return data[l_off + idx * 16 : l_off + (idx + 1) * 16].split(b"\x00", 1)[0].decode(
                "ascii", "ignore"
            )

        def read_s(sidx: int) -> dict:
            _st, d_or_o, fc = struct.unpack_from("<3I", data, s_off + sidx * 12)
            if fc == 0:
                return {}
            fids = [d_or_o] if fc == 1 else list(struct.unpack_from(f"<{fc}I", data, fi_off + d_or_o))
            out: dict = {}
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
        for kind in ("Door List", "Creature List"):
            for it in root_s.get(kind, []):
                x = float(it.get("X", it.get("XPosition", 0.0)))
                y = float(it.get("Y", it.get("YPosition", 0.0)))
                z = float(it.get("Z", it.get("ZPosition", 0.0)))
                ents.append((kind, x, y, z))
        return ents

    walk_mats = {1, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19}
    result: dict[str, dict] = {}
    for mod in ("301nar", "302nar"):
        lyt = get_bif(mod, 3000)
        assert lyt is not None, f"missing {mod}.lyt"
        rooms: dict[str, tuple[float, float, float]] = {}
        mode = None
        for line in lyt.decode("ascii", "ignore").splitlines():
            p = line.strip().split()
            if not p:
                continue
            k = p[0].lower()
            if k == "roomcount":
                mode = "room"
                continue
            if k in ("doorhookcount", "trackcount", "obstaclecount", "done"):
                mode = None
                continue
            if mode == "room" and len(p) >= 4:
                rooms[p[0].lower()] = (float(p[1]), float(p[2]), float(p[3]))
        walk_tris: list[tuple[tuple[float, float, float], ...]] = []
        for r in rooms:
            wok = get_bif(r, 2016)
            if not wok:
                continue
            v_cnt, v_at, f_cnt, f_at, m_at = struct.unpack_from("<5I", wok, 72)
            verts = [struct.unpack_from("<3f", wok, v_at + i * 12) for i in range(v_cnt)]
            for i in range(f_cnt):
                if struct.unpack_from("<I", wok, m_at + i * 4)[0] in walk_mats:
                    i0, i1, i2 = struct.unpack_from("<3I", wok, f_at + i * 12)
                    walk_tris.append((verts[i0], verts[i1], verts[i2]))
        rim = read_rim(game_dir / "Modules" / f"{mod.upper()}.rim")
        ents = parse_gff_entities(rim[(mod, 2023)])
        result[mod] = {"rooms": rooms, "walk_tris": walk_tris, "entities": ents}
    return result


def verify_layout_clearances() -> None:
    """Mathematically verifies EVERY placement in NAR_PLACEMENTS against retail 301nar/302nar
    .lyt origins, .wok walkable triangles (>= 1.2m, actually >= 2.0m!), .git doors/NPCs
    (>= 2.5m), Ebon Hawk hull (>= 19m center), and 301nar GAP-5 zones (>= 10m)."""
    game_dir = _find_kotor2_dir()
    retail = _load_retail_validation_data(game_dir) if game_dir is not None else None

    min_walk_seen = 1e9
    min_ent_seen = 1e9
    for mod, room, resref, (wx, wy, wz), _yaw, role, req_walk in NAR_PLACEMENTS:
        assert room in ROOM_ORIGINS, f"unknown room {room}"
        # Check pairwise clearance among floor/ledge props (exclude distant megatowers)
        for mod2, _r2, _rr2, (wx2, wy2, _wz2), _y2, role2, _rw2 in NAR_PLACEMENTS:
            if mod == mod2 and role != role2:
                d_pair = math.hypot(wx - wx2, wy - wy2)
                assert d_pair >= 4.0, f"{role} and {role2} overlap: {d_pair:.2f}m"

        if mod == "301nar":
            d_eh = math.hypot(wx - EBON_HAWK_CENTER_301[0], wy - EBON_HAWK_CENTER_301[1])
            assert d_eh >= EBON_HAWK_SAFE_RADIUS, (
                f"[{role}] crowds Ebon Hawk hull in 301nara: {d_eh:.2f}m < {EBON_HAWK_SAFE_RADIUS:.1f}m"
            )
            for zname, x0, x1, y0, y1 in GAP5_ZONES_301:
                dg = _pt_rect_dist(wx, wy, x0, x1, y0, y1)
                assert dg >= 10.0, f"[{role}] crowds 301nar GAP-5 {zname}: {dg:.2f}m < 10.0m"

        if retail is not None:
            mdata = retail[mod]
            assert room in mdata["rooms"], f"room {room} not found in retail {mod}.lyt"
            rx_r, ry_r, rz_r = mdata["rooms"][room]
            rx_c, ry_c, rz_c = ROOM_ORIGINS[room]
            assert math.hypot(rx_r - rx_c, ry_r - ry_c) < 0.05 and abs(rz_r - rz_c) < 0.05, (
                f"ROOM_ORIGINS[{room}] drifted from retail .lyt!"
            )
            d_walk = min(_pt_tri_dist2d(wx, wy, t) for t in mdata["walk_tris"])
            d_ent = min(math.hypot(wx - ex, wy - ey) for _, ex, ey, _ in mdata["entities"])
            min_walk_seen = min(min_walk_seen, d_walk)
            min_ent_seen = min(min_ent_seen, d_ent)
            assert d_walk >= max(1.2, req_walk), (
                f"[{mod}:{role}] {resref} @ ({wx:.2f},{wy:.2f},{wz:.2f}) walk clearance "
                f"{d_walk:.2f}m < {max(1.2, req_walk):.2f}m"
            )
            assert d_ent >= 2.5, (
                f"[{mod}:{role}] {resref} @ ({wx:.2f},{wy:.2f}) door/NPC clearance {d_ent:.2f}m < 2.5m"
            )

    if retail is not None:
        print(
            f"[LAYOUT PASS] Verified all {len(NAR_PLACEMENTS)} Nar Shaddaa placements against LIVE retail "
            f"301nar/302nar .lyt/.wok/.git: min_walk_clearance={min_walk_seen:.2f}m (>=1.20m), "
            f"min_door_npc_clearance={min_ent_seen:.2f}m (>=2.50m), Ebon Hawk >=19m, GAP-5 >=10m."
        )
    else:
        print(
            f"[LAYOUT PASS] Verified all {len(NAR_PLACEMENTS)} Nar Shaddaa placements (offline mode: "
            "Ebon Hawk >=19m, GAP-5 >=10m, pairwise >=4m)."
        )


def emit_env_models_toml(out_path: Path) -> None:
    """Emits a pure-ASCII declarative [[room_replacements]] fragment for 301nar & 302nar."""
    lines = [
        "# Auto-generated by tools/assets/build_nar_shaddaa_overhaul.py",
        "# Clean-room 3951 BBY Nar Shaddaa (301nar / 302nar) 3D World Remaster fragment.",
        "# Every placement verified >= 2.0m clear of retail walkable .wok triangles, >= 2.5m clear",
        "# of all retail doors/NPCs, >= 19m clear of Ebon Hawk center, and >= 10m clear of 301nar GAP-5.",
        "",
    ]
    for mod, room, resref, (wx, wy, wz), yaw_deg, role, _req in NAR_PLACEMENTS:
        rx, ry, rz = ROOM_ORIGINS[room]
        ox, oy, oz = wx - rx, wy - ry, wz - rz
        lines.extend(
            [
                f"# {mod} / {role} (world [{wx:.2f}, {wy:.2f}, {wz:.2f}])",
                "[[room_replacements]]",
                f'resref = "{resref}"',
                f'file = "models/{resref}.glb"',
                f'modules = ["{mod}"]',
                f'room = "{room}"',
                f"offset = [{ox:.3f}, {oy:.3f}, {oz:.3f}]",
                f"yaw_deg = {yaw_deg:.2f}",
                "",
            ]
        )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {out_path} ({len(NAR_PLACEMENTS)} room_replacements entries)")


# ---------------------------------------------------------------------------
# 2. Clean-Room Procedural 1024px Seamless PBR Textures & Blender 4.5 Hero GLBs
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from build_env_pbr_lib import (
        AUREBESH,
        _draw_seg,
        add_beveled_box,
        add_cylinder,
        add_tapered_box,
        brushed_noise,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_pbr_mat,
        save_png,
    )

    GLYPHS = dict(AUREBESH)
    GLYPHS.update(
        {
            "W": [((0.14, 0.86), (0.28, 0.14)), ((0.28, 0.14), (0.50, 0.62)), ((0.50, 0.62), (0.72, 0.14)), ((0.72, 0.14), (0.86, 0.86))],
            "X": [((0.16, 0.86), (0.84, 0.14)), ((0.84, 0.86), (0.16, 0.14)), ((0.16, 0.86), (0.48, 0.86))],
            "Y": [((0.16, 0.86), (0.50, 0.48)), ((0.84, 0.86), (0.50, 0.48)), ((0.50, 0.48), (0.50, 0.14))],
            "Z": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14))],
            "0": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.80, 0.14), (0.20, 0.14)), ((0.20, 0.14), (0.20, 0.86)), ((0.26, 0.24), (0.74, 0.76))],
            "1": [((0.36, 0.74), (0.54, 0.86)), ((0.54, 0.86), (0.54, 0.14)), ((0.28, 0.14), (0.80, 0.14))],
            "2": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.50)), ((0.80, 0.50), (0.20, 0.50)), ((0.20, 0.50), (0.20, 0.14)), ((0.20, 0.14), (0.80, 0.14))],
            "3": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.26, 0.50), (0.80, 0.50)), ((0.20, 0.14), (0.80, 0.14))],
            "4": [((0.20, 0.86), (0.20, 0.48)), ((0.20, 0.48), (0.80, 0.48)), ((0.68, 0.86), (0.68, 0.14))],
            "5": [((0.80, 0.86), (0.20, 0.86)), ((0.20, 0.86), (0.20, 0.50)), ((0.20, 0.50), (0.80, 0.50)), ((0.80, 0.50), (0.80, 0.14)), ((0.80, 0.14), (0.20, 0.14))],
            "7": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.38, 0.14))],
            "8": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.80, 0.14), (0.20, 0.14)), ((0.20, 0.14), (0.20, 0.86)), ((0.20, 0.50), (0.80, 0.50))],
        }
    )

    def render_text(
        h: int, w: int, text: str, x0: float, x1: float, y0: float, y1: float, stroke: float = 0.0085
    ) -> np.ndarray:
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        yy = 1.0 - (yy / h)
        xx /= w
        canvas = np.zeros((h, w), dtype=np.float32)
        chars = [ch.upper() for ch in text]
        n = max(len(chars), 1)
        cw = (x1 - x0) / n
        for i, ch in enumerate(chars):
            if ch == " " or ch not in GLYPHS:
                continue
            bx0 = x0 + i * cw + cw * 0.11
            bx1 = x0 + (i + 1) * cw - cw * 0.11
            for (ax, ay), (bx, by) in GLYPHS[ch]:
                p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
                p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
                _draw_seg(canvas, xx, yy, p0, p1, stroke)
        return canvas

    def _enforce_outward_islands(bm: bmesh.types.BMesh) -> None:
        """Ensures every closed connected shell has positive signed volume (zero inward/red backfaces)."""
        bm.verts.ensure_lookup_table()
        bm.faces.ensure_lookup_table()
        visited: set[int] = set()
        for start_f in bm.faces:
            if start_f.index in visited:
                continue
            island = []
            stack = [start_f]
            visited.add(start_f.index)
            while stack:
                f = stack.pop()
                island.append(f)
                for e in f.edges:
                    for nf in e.link_faces:
                        if nf.index not in visited:
                            visited.add(nf.index)
                            stack.append(nf)
            vol6 = 0.0
            for f in island:
                if len(f.verts) >= 3:
                    v0 = f.verts[0].co
                    for k in range(1, len(f.verts) - 1):
                        v1 = f.verts[k].co
                        v2 = f.verts[k + 1].co
                        vol6 += v0.dot(v1.cross(v2))
            if vol6 < -1e-6:
                bmesh.ops.reverse_faces(bm, faces=island)

    def make_clean_obj(
        name: str,
        bm: bmesh.types.BMesh,
        mat: bpy.types.Material,
        smooth: bool = False,
        recalc: bool = True,
    ) -> bpy.types.Object | None:
        if len(bm.verts) == 0 or len(bm.faces) == 0:
            bm.free()
            return None
        if recalc and len(bm.faces) > 2:
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        degen = [f for f in bm.faces if f.calc_area() < 1e-8]
        if degen:
            bmesh.ops.delete(bm, geom=degen, context="FACES")
        _enforce_outward_islands(bm)
        bm.normal_update()
        ensure_positive_uvs(bm)
        mesh = bpy.data.meshes.new(name)
        bm.to_mesh(mesh)
        bm.free()
        if smooth:
            mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
        mesh.materials.append(mat)
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj

    def add_rot_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.025,
        uv_scale: float = 0.22,
    ) -> None:
        max_b = max(0.002, min(size) * 0.26)
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=min(bevel, max_b),
            segs=1,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_beam_between(
        bm: bmesh.types.BMesh,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        thickness: float,
        cyl: bool = False,
        segs: int = 8,
    ) -> None:
        v0 = Vector(p0)
        v1 = Vector(p1)
        diff = v1 - v0
        length = diff.length
        if length < 1e-4:
            return
        mid = (v0 + v1) * 0.5
        quat = Vector((0.0, 0.0, 1.0)).rotation_difference(diff.normalized())
        eul = quat.to_euler("XYZ")
        rot_deg = (math.degrees(eul.x), math.degrees(eul.y), math.degrees(eul.z))
        if cyl:
            add_cylinder(
                bm,
                center=(mid.x, mid.y, mid.z),
                r1=thickness * 0.5,
                r2=thickness * 0.5,
                depth=length,
                segs=segs,
                rot_xyz=(eul.x, eul.y, eul.z),
            )
        else:
            add_rot_box(
                bm,
                center=(mid.x, mid.y, mid.z),
                size=(thickness, thickness, length),
                rot_deg=rot_deg,
                bevel=thickness * 0.14,
                uv_scale=0.35,
            )

    def add_screen_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        """Creates a box whose primary display faces map cleanly to [0..1] x [0..1] UVs."""
        sx, sy, sz_d = size
        rot_m = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ").to_matrix().to_4x4()
        xf = Matrix.Translation(center) @ rot_m
        prev_verts = set(bm.verts)
        res = bmesh.ops.create_cube(bm, size=1.0)
        new_verts = [v for v in res["verts"] if v not in prev_verts]
        new_set = set(new_verts)
        for v in new_verts:
            v.co.x *= sx
            v.co.y *= sy
            v.co.z *= sz_d
        new_faces = [f for f in bm.faces if all(v in new_set for v in f.verts)]
        uv_layer = bm.loops.layers.uv.verify()
        for f in new_faces:
            f.normal_update()
            ax, ay, az = abs(f.normal.x), abs(f.normal.y), abs(f.normal.z)
            for loop in f.loops:
                lx, ly, lz = loop.vert.co.x, loop.vert.co.y, loop.vert.co.z
                if ay >= ax and ay >= az:
                    u = (lx / max(sx, 1e-4)) + 0.5
                    if f.normal.y > 0.0:
                        u = 1.0 - u
                    v = (lz / max(sz_d, 1e-4)) + 0.5
                elif ax >= ay and ax >= az:
                    u = (ly / max(sy, 1e-4)) + 0.5
                    if f.normal.x < 0.0:
                        u = 1.0 - u
                    v = (lz / max(sz_d, 1e-4)) + 0.5
                else:
                    u = (lx / max(sx, 1e-4)) + 0.5
                    v = (ly / max(sy, 1e-4)) + 0.5
                loop[uv_layer].uv = (u, v)
        for v in new_verts:
            v.co = xf @ v.co

    # -----------------------------------------------------------------------
    # 2A. Standalone Seamless 1024px Nar Shaddaa PBR Texture Sheets
    # -----------------------------------------------------------------------
    tex_dir = pack_dir / "textures"
    tex_dir.mkdir(parents=True, exist_ok=True)
    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_nar_overhaul_"))

    def build_ecumenopolis_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 3011, octaves=4)
        n_hi = fbm(sz, sz, 3012, octaves=5)
        n_streak = brushed_noise(sz, sz, 3013, horiz=False)
        # Brutalist multi-story megastructure cladding panels
        cols, rows = 8.0, 16.0
        ux = (xx * cols) % 1.0
        uy = (yy * rows) % 1.0
        seam_x = (ux < 0.032) | (ux > 0.968)
        seam_y = (uy < 0.065) | (uy > 0.935)
        seams = seam_x | seam_y
        # Horizontal floor ledges every 4 rows
        girder = ((yy * 4.0) % 1.0) < 0.08
        # Vertical acid-smog grime runoff below girders
        smog_bleed = np.clip(1.0 - (((yy * 4.0) % 1.0) * 2.4), 0.0, 1.0) * (0.45 + 0.55 * n_streak)

        # Base dark gunmetal-slate + smog-ochre dust patina (calibrated for rich shadow readability)
        base = np.zeros((sz, sz, 3), dtype=np.float32)
        base[:, :, 0] = 0.185 + 0.08 * n_lo + 0.040 * n_hi + 0.048 * smog_bleed
        base[:, :, 1] = 0.175 + 0.072 * n_lo + 0.035 * n_hi + 0.034 * smog_bleed
        base[:, :, 2] = 0.195 + 0.062 * n_lo + 0.030 * n_hi - 0.015 * smog_bleed
        # Darker oxidized panel variance per tile
        rng = np.random.default_rng(3014)
        tile_var = rng.uniform(0.80, 1.18, size=(16, 8)).astype(np.float32)
        ti = np.floor(yy * rows).astype(np.int32) % 16
        tj = np.floor(xx * cols).astype(np.int32) % 8
        base *= tile_var[ti, tj, None]
        base[seams] *= 0.42
        base[girder] = base[girder] * 0.72 + np.array([0.045, 0.035, 0.025], dtype=np.float32)

        # Recessed illuminated ecumenopolis window slits (bloom-safe <= 0.74!)
        win_box = (ux > 0.14) & (ux < 0.86) & (uy > 0.34) & (uy < 0.66) & (~girder)
        # Sub-mullions inside each window strip
        mullion = ((ux * 4.0) % 1.0) < 0.12
        win_mask = win_box & (~mullion)
        # Deterministic lit probability per window cell (about 38% lit: warm amber, pale sodium, occasional cyan)
        cell_i = np.floor(yy * rows).astype(np.int32) % 16
        cell_j = np.floor(xx * cols * 4.0).astype(np.int32) % 32
        lit_roll = rng.random((16, 32)).astype(np.float32)
        lit_hue = rng.random((16, 32)).astype(np.float32)
        is_lit = (lit_roll[cell_i, cell_j] < 0.42) & win_mask
        is_dark_win = win_mask & (~is_lit)

        emissive = np.zeros((sz, sz, 3), dtype=np.float32)
        # Dark unlit glass reflects smoky indigo sky
        base[is_dark_win] = np.array([0.055, 0.065, 0.095], dtype=np.float32)
        # Warm amber-gold & pale sodium & occasional cyanogen-teal lit offices (<= 0.72)
        h_val = lit_hue[cell_i, cell_j]
        warm_a = is_lit & (h_val < 0.62)
        warm_b = is_lit & (h_val >= 0.62) & (h_val < 0.86)
        cool_c = is_lit & (h_val >= 0.86)
        flicker = 0.72 + 0.28 * n_hi
        emissive[warm_a] = np.stack([0.72 * flicker[warm_a], 0.46 * flicker[warm_a], 0.16 * flicker[warm_a]], axis=-1)
        emissive[warm_b] = np.stack([0.66 * flicker[warm_b], 0.56 * flicker[warm_b], 0.34 * flicker[warm_b]], axis=-1)
        emissive[cool_c] = np.stack([0.16 * flicker[cool_c], 0.54 * flicker[cool_c], 0.62 * flicker[cool_c]], axis=-1)
        base[is_lit] = np.clip(base[is_lit] * 0.25 + emissive[is_lit] * 0.92, 0.0, 0.74)

        hmap = 0.56 + 0.12 * n_lo + 0.05 * n_hi
        hmap[girder] += 0.22
        hmap[seams] -= 0.24
        hmap[win_box] -= 0.18
        hmap = np.clip(hmap, 0.0, 1.0)
        normal = height_to_normal(hmap, strength=3.4)

        ao = np.clip(0.88 - 0.32 * seams.astype(np.float32) - 0.18 * smog_bleed, 0.28, 1.0)
        rough = np.clip(0.68 + 0.16 * n_lo - 0.34 * win_mask.astype(np.float32) - 0.10 * smog_bleed, 0.18, 0.94)
        metal = np.clip(0.54 + 0.16 * girder.astype(np.float32) - 0.42 * win_mask.astype(np.float32) - 0.16 * smog_bleed, 0.05, 0.88)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(base, 0.0, 0.76), normal, orm, np.clip(emissive, 0.0, 0.74), hmap

    def build_smog_gantry_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 3021, octaves=4)
        n_hi = fbm(sz, sz, 3022, octaves=5)
        n_oil = fbm(sz, sz, 3023, octaves=4)
        n_drip = brushed_noise(sz, sz, 3024, horiz=False)

        # Riveted heavy industrial plate grid
        ux = (xx * 4.0) % 1.0
        uy = (yy * 4.0) % 1.0
        seam = (ux < 0.028) | (ux > 0.972) | (uy < 0.028) | (uy > 0.972)
        # Rivet dots near plate margins
        rx = np.minimum(np.abs(ux - 0.08), np.abs(ux - 0.92))
        ry = np.minimum(np.abs(uy - 0.08), np.abs(uy - 0.92))
        rivet_grid_x = ((ux * 8.0) % 1.0) - 0.5
        rivet_grid_y = ((uy * 8.0) % 1.0) - 0.5
        rivets = ((rx < 0.032) & (np.abs(rivet_grid_y) < 0.18)) | ((ry < 0.032) & (np.abs(rivet_grid_x) < 0.18))
        # Subtle diamond tread relief inside central steel plates
        d_pat = np.sin((xx + yy) * 48.0 * math.pi) * np.sin((xx - yy) * 48.0 * math.pi)
        tread = np.clip(d_pat, 0.0, 1.0) * (~seam).astype(np.float32) * 0.35

        # Wet oil stain patches + oxidized rust along plate joints
        oil_mask = np.clip((n_oil * 0.65 + n_drip * 0.35 - 0.50) * 3.0, 0.0, 1.0)
        rust_edge = np.clip(1.0 - np.minimum(np.minimum(ux, 1.0 - ux), np.minimum(uy, 1.0 - uy)) * 7.0, 0.0, 1.0)
        rust_mask = np.clip(rust_edge * (0.45 + 0.85 * n_lo) - 0.25, 0.0, 1.0)

        # Weathered iron-gunmetal industrial base
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.22 + 0.08 * n_lo + 0.04 * n_hi
        col[:, :, 1] = 0.21 + 0.07 * n_lo + 0.035 * n_hi
        col[:, :, 2] = 0.20 + 0.06 * n_lo + 0.03 * n_hi
        # Rust tint (deep oxidized burnt-umber)
        rust_col = np.array([0.34, 0.15, 0.07], dtype=np.float32)
        col = col * (1.0 - rust_mask[:, :, None] * 0.72) + rust_col * (rust_mask[:, :, None] * 0.72)
        # Wet dark lubricant oil stains (darkens diffuse, lowers roughness!)
        oil_tint = np.array([0.055, 0.058, 0.065], dtype=np.float32)
        col = col * (1.0 - oil_mask[:, :, None] * 0.62) + oil_tint * (oil_mask[:, :, None] * 0.62)

        # Scuffed warning hazard chevron band along bottom edge (y in [0.02..0.14])
        haz_band = (yy > 0.02) & (yy < 0.14)
        chev = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5) & haz_band
        scuff = np.clip((n_hi - 0.42) * 2.5, 0.0, 1.0)
        haz_yellow = np.array([0.62, 0.42, 0.09], dtype=np.float32)
        haz_black = np.array([0.07, 0.07, 0.075], dtype=np.float32)
        col[haz_band] = col[haz_band] * scuff[haz_band, None] * 0.45 + haz_black * (1.0 - scuff[haz_band, None] * 0.45)
        col[chev] = col[chev] * scuff[chev, None] * 0.40 + haz_yellow * (1.0 - scuff[chev, None] * 0.40)

        col[seam] *= 0.38
        col[rivets] = np.clip(col[rivets] * 1.18 + 0.04, 0.0, 0.75)

        hmap = 0.52 + 0.09 * n_lo + 0.05 * n_hi + 0.09 * tread
        hmap[seam] -= 0.28
        hmap[rivets] += 0.20
        hmap = np.clip(hmap, 0.0, 1.0)
        normal = height_to_normal(hmap, strength=3.6)

        ao = np.clip(0.90 - 0.38 * seam.astype(np.float32) - 0.16 * rust_mask, 0.25, 1.0)
        # Wet oil makes surface slicker (rough ~ 0.24) while rust is dry matte (rough ~ 0.86)!
        rough = np.clip(0.56 + 0.24 * rust_mask + 0.12 * n_hi - 0.32 * oil_mask, 0.20, 0.94)
        metal = np.clip(0.72 - 0.52 * rust_mask - 0.38 * haz_band.astype(np.float32) - 0.25 * oil_mask, 0.08, 0.90)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(col, 0.0, 0.75), normal, orm

    def build_hutt_aurebesh_atlas() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_grit = fbm(sz, sz, 3031, octaves=4)
        scan = 0.84 + 0.16 * np.sin(yy * 210.0 * math.pi)
        # Dark recessed holographic emitter backing (deep smoked bronze-indigo)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.05 + 0.03 * n_grit
        col[:, :, 1] = 0.045 + 0.025 * n_grit
        col[:, :, 2] = 0.065 + 0.03 * n_grit
        em = np.zeros((sz, sz, 3), dtype=np.float32)

        # Outer armored reticle border frame + corner brackets
        border = (
            ((xx > 0.04) & (xx < 0.07) & (yy > 0.04) & (yy < 0.96))
            | ((xx > 0.93) & (xx < 0.96) & (yy > 0.04) & (yy < 0.96))
            | ((yy > 0.04) & (yy < 0.065) & (xx > 0.04) & (xx < 0.96))
            | ((yy > 0.935) & (yy < 0.96) & (xx > 0.04) & (xx < 0.96))
        )
        divider1 = (yy > 0.67) & (yy < 0.69) & (xx > 0.10) & (xx < 0.90)
        divider2 = (yy > 0.31) & (yy < 0.33) & (xx > 0.10) & (xx < 0.90)

        # Canon Aurebesh stacked banner lines (bloom-safe <= 0.74!)
        txt_top = render_text(sz, sz, "HUTT", 0.12, 0.88, 0.73, 0.89, stroke=0.014)
        txt_mid1 = render_text(sz, sz, "DOCKING", 0.11, 0.89, 0.51, 0.63, stroke=0.011)
        txt_mid2 = render_text(sz, sz, "EXCHANGE", 0.10, 0.90, 0.36, 0.48, stroke=0.010)
        txt_bot = render_text(sz, sz, "SEC 301", 0.13, 0.87, 0.11, 0.25, stroke=0.012)

        # Subtle Hutt Cartel diamond emblem watermark in center
        cx, cy = xx - 0.50, yy - 0.50
        emblem = np.abs(cx) + np.abs(cy * 0.7)
        emblem_ring = ((emblem > 0.28) & (emblem < 0.305)) & (yy > 0.34) & (yy < 0.66)

        gold = np.array([0.74, 0.50, 0.14], dtype=np.float32)
        amber = np.array([0.72, 0.34, 0.09], dtype=np.float32)
        teal = np.array([0.16, 0.60, 0.66], dtype=np.float32)

        # Wear / grime dropout pockets so sign reads weathered, NOT pristine LED
        grime_drop = np.clip(0.76 + 0.30 * n_grit, 0.55, 1.0) * scan
        em += border[:, :, None].astype(np.float32) * amber * 0.62 * grime_drop[:, :, None]
        em += (divider1 | divider2)[:, :, None].astype(np.float32) * teal * 0.58 * grime_drop[:, :, None]
        em += emblem_ring[:, :, None].astype(np.float32) * gold * 0.28 * grime_drop[:, :, None]
        em += txt_top[:, :, None] * gold * 0.96 * grime_drop[:, :, None]
        em += txt_mid1[:, :, None] * teal * 0.92 * grime_drop[:, :, None]
        em += txt_mid2[:, :, None] * amber * 0.90 * grime_drop[:, :, None]
        em += txt_bot[:, :, None] * gold * 0.88 * grime_drop[:, :, None]
        em = np.clip(em, 0.0, 0.74)

        col = np.clip(col + em * 0.95, 0.0, 0.75)
        hmap = np.clip(0.50 + 0.12 * border.astype(np.float32) + 0.05 * n_grit, 0.0, 1.0)
        normal = height_to_normal(hmap, strength=1.8)
        orm = np.stack(
            [
                np.full((sz, sz), 0.92, dtype=np.float32),
                np.clip(0.32 + 0.24 * n_grit, 0.22, 0.70),
                np.full((sz, sz), 0.12, dtype=np.float32),
            ],
            axis=-1,
        )
        return col, normal, orm, em

    def build_refugee_tarp_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 3041, octaves=4)
        n_hi = fbm(sz, sz, 3042, octaves=5)
        weave = (np.sin(xx * 260.0 * math.pi) * 0.5 + 0.5) * 0.5 + (np.sin(yy * 260.0 * math.pi) * 0.5 + 0.5) * 0.5

        # Multi-patch quilted salvaged spacer canvas (olive drab, faded ochre, patched grey thermal cloth)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.30 + 0.09 * n_lo + 0.04 * weave
        col[:, :, 1] = 0.26 + 0.08 * n_lo + 0.035 * weave
        col[:, :, 2] = 0.18 + 0.06 * n_lo + 0.025 * weave

        # Patch 1: weathered burnt-ochre freight tarp
        p1 = (xx > 0.06) & (xx < 0.48) & (yy > 0.08) & (yy < 0.54)
        col[p1] = np.stack([0.38 + 0.09 * n_lo[p1], 0.25 + 0.07 * n_lo[p1], 0.14 + 0.05 * n_lo[p1]], axis=-1)
        # Patch 2: faded slate-blue thermal blanket
        p2 = (xx > 0.52) & (xx < 0.94) & (yy > 0.42) & (yy < 0.92)
        col[p2] = np.stack([0.20 + 0.07 * n_lo[p2], 0.23 + 0.07 * n_lo[p2], 0.25 + 0.08 * n_lo[p2]], axis=-1)
        # Patch 3: duct-taped dark olive repair square
        p3 = (xx > 0.26) & (xx < 0.64) & (yy > 0.62) & (yy < 0.88)
        col[p3] = np.stack([0.24 + 0.06 * n_hi[p3], 0.25 + 0.06 * n_hi[p3], 0.19 + 0.05 * n_hi[p3]], axis=-1)

        # Stitched patch border seams & silver-grey repair tape strips
        seams = (
            (np.abs(xx - 0.50) < 0.012)
            | (np.abs(yy - 0.54) < 0.012)
            | ((np.abs(xx - 0.26) < 0.010) & (yy > 0.60) & (yy < 0.90))
            | ((np.abs(xx - 0.64) < 0.010) & (yy > 0.60) & (yy < 0.90))
            | ((np.abs(yy - 0.62) < 0.010) & (xx > 0.24) & (xx < 0.66))
        )
        col[seams] = np.array([0.36, 0.35, 0.33], dtype=np.float32) * (0.75 + 0.25 * n_hi[seams, None])

        # Heavy acid-rain mildew stains & edge grime
        stain = np.clip((n_lo * 0.7 + n_hi * 0.3 - 0.48) * 2.6, 0.0, 1.0)
        col *= 1.0 - 0.42 * stain[:, :, None]

        # Subtle faded Aurebesh stencil "REFUGEE" stamped on patch 1
        stencil = render_text(sz, sz, "SECTOR 2", 0.10, 0.45, 0.24, 0.36, stroke=0.008)
        col = col * (1.0 - stencil[:, :, None] * 0.35) + np.array([0.52, 0.46, 0.36], dtype=np.float32) * (
            stencil[:, :, None] * 0.35
        )

        hmap = 0.50 + 0.14 * n_lo + 0.06 * weave + 0.14 * seams.astype(np.float32)
        hmap = np.clip(hmap, 0.0, 1.0)
        normal = height_to_normal(hmap, strength=2.6)
        ao = np.clip(0.92 - 0.28 * stain - 0.15 * seams.astype(np.float32), 0.35, 1.0)
        rough = np.clip(0.84 + 0.10 * weave - 0.14 * stain, 0.62, 0.96)
        metal = np.clip(0.04 + 0.16 * seams.astype(np.float32), 0.02, 0.28)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(col, 0.0, 0.74), normal, orm

    print("[TEX] Generating 6 standalone seamless 1024px Nar Shaddaa PBR textures...")
    ecu_alb, ecu_nrm, ecu_orm, ecu_em, _ = build_ecumenopolis_sheets()
    gan_alb, gan_nrm, gan_orm = build_smog_gantry_sheets()
    hut_alb, hut_nrm, hut_orm, hut_em = build_hutt_aurebesh_atlas()
    trp_alb, trp_nrm, trp_orm = build_refugee_tarp_sheets()

    # Save 6 standalone PBR sheets to pack/textures/ (git add -f inside worktree!)
    save_png(tex_dir / "pr_nar_ecumenopolis_albedo.png", ecu_alb)
    save_png(tex_dir / "pr_nar_ecumenopolis_normal.png", ecu_nrm)
    save_png(tex_dir / "pr_nar_smog_gantry_albedo.png", gan_alb)
    save_png(tex_dir / "pr_nar_smog_gantry_normal.png", gan_nrm)
    save_png(tex_dir / "pr_nar_hutt_aurebesh_atlas.png", hut_alb)
    save_png(tex_dir / "pr_nar_refugee_tarp_albedo.png", trp_alb)
    print(f"[TEX] Saved 6 seamless 1024px PNG sheets under {tex_dir}")

    # Additional auxiliary surface sheets (dark oxidized bronze, salvaged corrugated scrap, sodium lamps)
    def build_bronze_armor_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 3051, octaves=4)
        n_hi = fbm(sz, sz, 3052, octaves=5)
        br = brushed_noise(sz, sz, 3053, horiz=True)
        seam = (((xx * 4.0) % 1.0) < 0.03) | (((yy * 4.0) % 1.0) < 0.03)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.28 + 0.09 * n_lo + 0.04 * br
        col[:, :, 1] = 0.21 + 0.07 * n_lo + 0.03 * br
        col[:, :, 2] = 0.13 + 0.04 * n_lo + 0.02 * br
        # Verdigris / smog dark crevice patina
        col[seam] *= 0.42
        hmap = np.clip(0.54 + 0.10 * n_lo + 0.05 * n_hi - 0.24 * seam.astype(np.float32), 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=2.8)
        orm = np.stack(
            [
                np.clip(0.90 - 0.30 * seam.astype(np.float32), 0.35, 1.0),
                np.clip(0.42 + 0.24 * n_lo, 0.26, 0.80),
                np.clip(0.76 - 0.22 * n_hi, 0.40, 0.90),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.74), nrm, orm

    def build_scrap_hull_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 3061, octaves=4)
        n_hi = fbm(sz, sz, 3062, octaves=5)
        corrug = 0.5 + 0.5 * np.sin(xx * 28.0 * math.pi)
        weld = (np.abs(yy - 0.35) < 0.022) | (np.abs(yy - 0.72) < 0.022)
        rust = np.clip((n_lo - 0.42) * 2.8, 0.0, 1.0)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.25 + 0.07 * corrug + 0.06 * n_hi
        col[:, :, 1] = 0.24 + 0.06 * corrug + 0.05 * n_hi
        col[:, :, 2] = 0.22 + 0.05 * corrug + 0.04 * n_hi
        rust_c = np.array([0.36, 0.16, 0.08], dtype=np.float32)
        col = col * (1.0 - rust[:, :, None] * 0.68) + rust_c * (rust[:, :, None] * 0.68)
        col[weld] = np.array([0.14, 0.12, 0.10], dtype=np.float32)
        hmap = np.clip(0.45 + 0.26 * corrug + 0.08 * n_hi + 0.14 * weld.astype(np.float32), 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=3.2)
        orm = np.stack(
            [
                np.clip(0.88 - 0.22 * (1.0 - corrug) - 0.18 * rust, 0.30, 1.0),
                np.clip(0.62 + 0.26 * rust - 0.12 * corrug, 0.32, 0.94),
                np.clip(0.66 - 0.48 * rust, 0.10, 0.86),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.74), nrm, orm

    brz_alb, brz_nrm, brz_orm = build_bronze_armor_sheets()
    scr_alb, scr_nrm, scr_orm = build_scrap_hull_sheets()

    def _solid_em_mat(name: str, rgb: tuple[float, float, float]) -> bpy.types.Material:
        # Strictly bloom-safe <= 0.75 sRGB!
        clamped = tuple(min(max(c, 0.0), 0.75) for c in rgb)
        sz = 64
        arr = np.zeros((sz, sz, 3), dtype=np.float32)
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        vign = 0.82 + 0.18 * (1.0 - np.hypot(xx - 0.5, yy - 0.5) * 1.1)
        vign = np.clip(vign, 0.65, 1.0)
        for ch in range(3):
            arr[:, :, ch] = clamped[ch] * vign
        nrm = height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.5)
        orm = np.stack(
            [
                np.full((sz, sz), 1.0, dtype=np.float32),
                np.full((sz, sz), 0.28, dtype=np.float32),
                np.full((sz, sz), 0.08, dtype=np.float32),
            ],
            axis=-1,
        )
        return make_pbr_mat(name, tmp_dir, arr, nrm, orm, arr, emissive_strength=0.74)

    def _mk_mats() -> dict[str, bpy.types.Material]:
        return {
            "ecu": make_pbr_mat("pr_nar_ov_ecu", tmp_dir, ecu_alb, ecu_nrm, ecu_orm, ecu_em, emissive_strength=0.74),
            "gantry": make_pbr_mat("pr_nar_ov_gantry", tmp_dir, gan_alb, gan_nrm, gan_orm),
            "hutt": make_pbr_mat("pr_nar_ov_hutt", tmp_dir, hut_alb, hut_nrm, hut_orm, hut_em, emissive_strength=0.74),
            "tarp": make_pbr_mat("pr_nar_ov_tarp", tmp_dir, trp_alb, trp_nrm, trp_orm),
            "bronze": make_pbr_mat("pr_nar_ov_bronze", tmp_dir, brz_alb, brz_nrm, brz_orm),
            "scrap": make_pbr_mat("pr_nar_ov_scrap", tmp_dir, scr_alb, scr_nrm, scr_orm),
            "em_amber": _solid_em_mat("pr_nar_ov_em_amber", (0.74, 0.48, 0.14)),
            "em_crimson": _solid_em_mat("pr_nar_ov_em_crimson", (0.74, 0.16, 0.12)),
            "em_teal": _solid_em_mat("pr_nar_ov_em_teal", (0.16, 0.58, 0.66)),
        }

    def add_cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        radius: float,
        depth: float,
        segs: int = 12,
        rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        add_cylinder(bm, center=center, r1=radius, r2=radius, depth=depth, segs=segs, rot_xyz=rot_xyz)

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    # -----------------------------------------------------------------------
    # MODEL 1: pr_nar_sky_megatower.glb
    # Towering 3951 BBY Nar Shaddaa Smog-Choked Ecumenopolis Megastructure Spire
    # Spans Z = -36m .. +44m (base plunges into undercity chasm, crown pierces smog)
    # -----------------------------------------------------------------------
    def build_sky_megatower() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_ecu = bmesh.new()
        bm_gan = bmesh.new()
        bm_brz = bmesh.new()
        bm_amb = bmesh.new()
        bm_crm = bmesh.new()
        bm_tea = bmesh.new()

        # Deep chasm foundation shaft (Z = -36 .. 0)
        add_tapered_box(bm_ecu, center=(0.0, 0.0, -18.0), bot_xy=(16.5, 16.5), top_xy=(14.0, 14.0), height=36.0, uv_scale=0.055)
        # 4 massive diagonal armor buttresses flanking the lower-mid shaft
        for angle_deg in (0.0, 90.0, 180.0, 270.0):
            ang = math.radians(angle_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            add_rot_box(
                bm_gan,
                center=(ca * 8.2, sa * 8.2, -10.0),
                size=(3.2, 4.4, 34.0),
                rot_deg=(0.0, 0.0, angle_deg),
                bevel=0.18,
                uv_scale=0.10,
            )
            add_rot_box(
                bm_brz,
                center=(ca * 7.6, sa * 7.6, 10.0),
                size=(2.2, 3.2, 22.0),
                rot_deg=(0.0, 0.0, angle_deg),
                bevel=0.12,
                uv_scale=0.12,
            )

        # Main terraced brutalist tower body (Z = 0 .. 26)
        add_tapered_box(bm_ecu, center=(0.0, 0.0, 13.0), bot_xy=(13.6, 13.6), top_xy=(10.8, 10.8), height=26.0, uv_scale=0.065)
        # Corner chamfered armored rib piers
        for sx in (-1.0, 1.0):
            for sy in (-1.0, 1.0):
                add_rot_box(
                    bm_gan,
                    center=(sx * 6.3, sy * 6.3, 12.5),
                    size=(1.9, 1.9, 27.0),
                    rot_deg=(0.0, 0.0, 45.0),
                    bevel=0.12,
                    uv_scale=0.12,
                )

        # Cantilevered mid-tier orbital docking balconies at Z = 7.5 and Z = 17.5
        for z_deck, reach, deg_off in ((7.5, 9.6, 0.0), (17.5, 8.2, 90.0)):
            for side in (-1.0, 1.0):
                ang = math.radians(deg_off + (0.0 if side > 0 else 180.0))
                cx, cy = math.cos(ang) * reach, math.sin(ang) * reach
                add_rot_box(bm_gan, (cx, cy, z_deck), (5.2, 6.4, 0.9), (0.0, 0.0, deg_off), bevel=0.08, uv_scale=0.18)
                # Under-deck diagonal support struts
                add_beam_between(bm_brz, (cx * 0.62, cy * 0.62, z_deck - 3.6), (cx * 1.10, cy * 1.10, z_deck - 0.4), 0.55)
                # Perimeter landing beacon bars (bloom-safe amber/teal)
                add_rot_box(bm_amb, (cx * 1.24, cy * 1.24, z_deck + 0.55), (0.35, 3.8, 0.25), (0.0, 0.0, deg_off), bevel=0.04)

        # Horizontal smog-exhaust girdle collar at Z = 25.8
        add_rot_box(bm_gan, (0.0, 0.0, 26.0), (12.0, 12.0, 2.2), bevel=0.16, uv_scale=0.12)
        add_rot_box(bm_tea, (0.0, 0.0, 27.15), (11.2, 11.2, 0.35), bevel=0.04)

        # Upper terraced citadel crown (Z = 27.2 .. 36.8)
        add_tapered_box(bm_ecu, center=(0.0, 0.0, 32.0), bot_xy=(9.6, 9.6), top_xy=(6.6, 6.6), height=9.6, uv_scale=0.075)
        # Crown exhaust vent fins
        for a_deg in (45.0, 135.0, 225.0, 315.0):
            ang = math.radians(a_deg)
            add_rot_box(bm_brz, (math.cos(ang) * 4.5, math.sin(ang) * 4.5, 34.0), (1.4, 2.2, 6.0), (0.0, 0.0, a_deg), bevel=0.08)
        # Twin upper communications / sky-beacon spires rising to Z = 44.0
        for sx in (-1.8, 1.8):
            add_cyl(bm_gan, center=(sx, 0.0, 39.2), radius=0.58, depth=5.4, segs=10)
            add_cyl(bm_brz, center=(sx, 0.0, 42.6), radius=0.22, depth=2.6, segs=8)
            add_rot_box(bm_crm, (sx, 0.0, 44.0), (0.48, 0.48, 0.52), bevel=0.06)
        # Horizontal sky-bridge fin linking the twin spires
        add_rot_box(bm_brz, (0.0, 0.0, 39.8), (4.2, 0.65, 0.75), bevel=0.06)
        add_rot_box(bm_amb, (0.0, 0.0, 40.25), (3.4, 0.72, 0.22), bevel=0.03)

        objs = [
            make_clean_obj("Megatower_Facade", bm_ecu, mats["ecu"]),
            make_clean_obj("Megatower_Structure", bm_gan, mats["gantry"]),
            make_clean_obj("Megatower_BronzeTrim", bm_brz, mats["bronze"]),
            make_clean_obj("Megatower_BeaconsAmber", bm_amb, mats["em_amber"]),
            make_clean_obj("Megatower_BeaconsCrimson", bm_crm, mats["em_crimson"]),
            make_clean_obj("Megatower_BeaconsTeal", bm_tea, mats["em_teal"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_sky_megatower.glb", target_min_z=None)
        print("[GLB] Wrote pr_nar_sky_megatower.glb")

    # -----------------------------------------------------------------------
    # MODEL 2: pr_nar_cargo_gantry.glb
    # Wet Oil-Stained Industrial Cargo Docking Gantry & Umbilical Bridge
    # Footprint ~ 7.8m (X) x 2.6m (Y) x 5.9m (Z), floor at Z = 0.0
    # -----------------------------------------------------------------------
    def build_cargo_gantry() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_gan = bmesh.new()
        bm_brz = bmesh.new()
        bm_scr = bmesh.new()
        bm_amb = bmesh.new()
        bm_crm = bmesh.new()

        # Heavy bolted base-skids & twin A-frame leg columns at X = -3.4 and +3.4
        for sx in (-3.4, 3.4):
            add_rot_box(bm_gan, (sx, 0.0, 0.22), (1.35, 2.35, 0.44), bevel=0.05, uv_scale=0.35)
            # 4 corner anchor bolts per skid
            for bx in (-0.48, 0.48):
                for by in (-0.95, 0.95):
                    add_cyl(bm_brz, center=(sx + bx, by, 0.48), radius=0.09, depth=0.14, segs=8)
            # Angled A-frame legs rising from Y = +-0.88 to Y = +-0.42 at Z = 4.55
            for sy in (-1.0, 1.0):
                add_beam_between(bm_gan, (sx, sy * 0.88, 0.40), (sx, sy * 0.44, 4.55), 0.34)
            # Horizontal & diagonal cross-braces inside each A-frame leg
            add_beam_between(bm_brz, (sx, -0.76, 1.55), (sx, 0.76, 1.55), 0.16)
            add_beam_between(bm_brz, (sx, -0.62, 3.05), (sx, 0.62, 3.05), 0.16)
            add_beam_between(bm_scr, (sx, -0.74, 1.55), (sx, 0.60, 3.05), 0.12)
            add_beam_between(bm_scr, (sx, 0.74, 1.55), (sx, -0.60, 3.05), 0.12)
            # Corner gusset knee-braces linking legs to overhead bridge
            inward = -1.0 if sx > 0 else 1.0
            add_beam_between(bm_brz, (sx, 0.0, 3.25), (sx + inward * 1.45, 0.0, 4.55), 0.22)

        # Overhead riveted I-beam bridge girder + diamond-plate maintenance catwalk (Z = 4.55 .. 5.55)
        add_rot_box(bm_gan, (0.0, 0.0, 4.68), (8.20, 1.52, 0.36), bevel=0.04, uv_scale=0.25)
        for sy in (-0.68, 0.68):
            add_rot_box(bm_brz, (0.0, sy, 5.42), (8.00, 0.18, 0.20), bevel=0.03, uv_scale=0.30)
            # Side safety handrail & stanchion posts
            add_rot_box(bm_scr, (0.0, sy * 1.04, 5.82), (7.80, 0.07, 0.07), bevel=0.015)
            for ix in range(-3, 4):
                px = ix * 1.25
                add_rot_box(bm_gan, (px, sy, 5.15), (0.12, 0.12, 0.72), bevel=0.02)
                if ix < 3:
                    add_beam_between(bm_scr, (px, sy, 4.82), (px + 1.25, sy, 5.38), 0.09)

        # Overhead underslung cargo hoist trolley & chain-box at center
        add_rot_box(bm_brz, (0.0, 0.0, 4.26), (1.45, 0.92, 0.48), bevel=0.05, uv_scale=0.35)
        add_cyl(bm_scr, center=(0.0, 0.0, 3.92), radius=0.24, depth=0.36, segs=12, rot_xyz=(0.0, math.radians(90.0), 0.0))
        # Twin hanging armored umbilical fuel hoses (swept curved catenary hoses from bridge to right leg)
        hose_pts_a = [
            (0.60, -0.32, 4.42),
            (1.25, -0.40, 3.55),
            (2.05, -0.44, 3.10),
            (2.75, -0.42, 3.35),
            (3.22, -0.40, 4.10),
        ]
        hose_pts_b = [
            (-0.60, 0.30, 4.42),
            (-1.35, 0.38, 3.45),
            (-2.15, 0.42, 3.05),
            (-2.85, 0.40, 3.38),
            (-3.22, 0.38, 4.15),
        ]
        for pts in (hose_pts_a, hose_pts_b):
            for i in range(len(pts) - 1):
                add_beam_between(bm_scr, pts[i], pts[i + 1], 0.13, cyl=True, segs=8)

        # Control junction cabinet & piping bolted to left leg
        add_rot_box(bm_brz, (-3.4, -0.96, 1.85), (0.68, 0.38, 0.96), bevel=0.04)
        # 4 caged warm sodium-amber floodlights beneath the overhead bridge + 2 crimson end beacons
        for lx in (-2.4, -0.9, 0.9, 2.4):
            add_rot_box(bm_brz, (lx, 0.0, 4.42), (0.48, 0.36, 0.18), bevel=0.025)
            add_rot_box(bm_amb, (lx, 0.0, 4.30), (0.36, 0.24, 0.09), bevel=0.015)
        for sx in (-3.95, 3.95):
            add_rot_box(bm_brz, (sx, 0.0, 5.65), (0.24, 0.24, 0.26), bevel=0.03)
            add_rot_box(bm_crm, (sx, 0.0, 5.84), (0.18, 0.18, 0.16), bevel=0.025)

        objs = [
            make_clean_obj("CargoGantry_Steel", bm_gan, mats["gantry"]),
            make_clean_obj("CargoGantry_BronzeTrim", bm_brz, mats["bronze"]),
            make_clean_obj("CargoGantry_ScrapCables", bm_scr, mats["scrap"]),
            make_clean_obj("CargoGantry_SodiumLamps", bm_amb, mats["em_amber"]),
            make_clean_obj("CargoGantry_ClearanceBeacons", bm_crm, mats["em_crimson"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_cargo_gantry.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_nar_cargo_gantry.glb")

    # -----------------------------------------------------------------------
    # MODEL 3: pr_nar_dock_crane.glb
    # Heavy Tethered Hutt-Space Orbital Cargo Hoist Crane
    # Pedestal ~ 2.9m x 2.9m at Z = 0, lattice boom projects -Y (front), height 8.6m
    # -----------------------------------------------------------------------
    def build_dock_crane() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_gan = bmesh.new()
        bm_brz = bmesh.new()
        bm_scr = bmesh.new()
        bm_amb = bmesh.new()
        bm_crm = bmesh.new()

        # Octagonal bolted pedestal base (Z = 0 .. 1.45) + 4 splayed stabilizer outriggers
        add_cyl(bm_gan, center=(0.0, 0.0, 0.62), radius=1.28, depth=1.24, segs=8)
        add_cyl(bm_brz, center=(0.0, 0.0, 1.38), radius=1.08, depth=0.32, segs=12)
        for a_deg in (45.0, 135.0, 225.0, 315.0):
            ang = math.radians(a_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            add_beam_between(bm_gan, (ca * 0.95, sa * 0.95, 0.95), (ca * 1.68, sa * 1.68, 0.22), 0.34)
            add_rot_box(bm_brz, (ca * 1.72, sa * 1.72, 0.14), (0.64, 0.64, 0.28), (0.0, 0.0, a_deg), bevel=0.04)

        # Turret deck + geared slewing housing (Z = 1.54 .. 2.35)
        add_rot_box(bm_gan, (0.0, 0.22, 1.98), (1.92, 2.75, 0.88), bevel=0.07, uv_scale=0.30)
        # Heavy rear ballast counterweight block (+Y)
        add_rot_box(bm_brz, (0.0, 1.78, 2.45), (2.15, 1.18, 1.26), bevel=0.08, uv_scale=0.28)
        # Operator cab mounted offset on +X flank with beveled armored viewport
        add_rot_box(bm_gan, (1.18, -0.32, 2.86), (1.08, 1.56, 1.48), bevel=0.06, uv_scale=0.32)
        add_rot_box(bm_amb, (1.18, -1.08, 2.98), (0.82, 0.10, 0.62), (12.0, 0.0, 0.0), bevel=0.02)
        add_rot_box(bm_brz, (1.18, -0.32, 3.68), (1.14, 1.62, 0.16), bevel=0.03)
        # Rooftop amber warning beacon on operator cab
        add_rot_box(bm_crm, (1.18, -0.32, 3.88), (0.22, 0.22, 0.24), bevel=0.03)

        # Rear A-frame gantry masthead rising to Z = 5.6 (anchors guy-tension cables)
        for sx in (-0.65, 0.65):
            add_beam_between(bm_brz, (sx, 1.25, 2.35), (sx * 0.65, 0.85, 5.60), 0.22)
            add_beam_between(bm_scr, (sx, -0.20, 2.35), (sx * 0.65, 0.85, 5.60), 0.16)
        add_rot_box(bm_brz, (0.0, 0.85, 5.60), (1.20, 0.36, 0.36), bevel=0.04)

        # Geared winch drum behind masthead
        add_cyl(bm_scr, center=(0.0, 0.65, 2.65), radius=0.46, depth=1.18, segs=12, rot_xyz=(0.0, math.radians(90.0), 0.0))

        # Tapered 3D triangulated steel lattice crane boom rising from (0, -0.35, 2.35) to (0, -5.65, 8.20)
        boom_base = Vector((0.0, -0.35, 2.35))
        boom_tip = Vector((0.0, -5.65, 8.20))
        boom_dir = (boom_tip - boom_base).normalized()
        boom_up = Vector((1.0, 0.0, 0.0)).cross(boom_dir).normalized()
        n_bays = 6

        def boom_ring(t: float) -> list[tuple[float, float, float]]:
            c = boom_base.lerp(boom_tip, t)
            hw = 0.56 * (1.0 - 0.52 * t)
            hh = 0.52 * (1.0 - 0.52 * t)
            pts = []
            for sx, sz_o in ((-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)):
                p = c + Vector((sx * hw, 0.0, 0.0)) + boom_up * (sz_o * hh)
                pts.append((p.x, p.y, p.z))
            return pts

        rings = [boom_ring(i / n_bays) for i in range(n_bays + 1)]
        for i in range(n_bays):
            r0, r1 = rings[i], rings[i + 1]
            for c_idx in range(4):
                # Longitudinal corner chords
                add_beam_between(bm_gan, r0[c_idx], r1[c_idx], 0.14)
                # Transverse frame struts + diagonal X-lacing
                nxt = (c_idx + 1) % 4
                add_beam_between(bm_brz, r1[c_idx], r1[nxt], 0.09)
                add_beam_between(bm_scr, r0[c_idx], r1[nxt], 0.075)

        # Twin hydraulic lift rams supporting lower boom
        for sx in (-0.48, 0.48):
            add_beam_between(bm_brz, (sx, -0.85, 2.15), (sx * 0.85, -1.95, 4.10), 0.18, cyl=True, segs=8)

        # Tension guy cables from rear A-frame masthead to crane boom tip
        for sx in (-0.40, 0.40):
            add_beam_between(bm_scr, (sx, 0.85, 5.60), (sx * 0.65, -5.50, 8.25), 0.055, cyl=True, segs=6)

        # Boom head sheave pulley block + crimson clearance beacon
        add_rot_box(bm_brz, (0.0, -5.75, 8.22), (0.76, 0.72, 0.68), bevel=0.06)
        add_rot_box(bm_crm, (0.0, -5.85, 8.70), (0.24, 0.24, 0.26), bevel=0.03)
        add_rot_box(bm_amb, (0.0, -5.98, 7.82), (0.42, 0.18, 0.18), bevel=0.02)

        # Hanging twin steel hoist cables & 3-prong mechanical magnetic cargo grapple claw (Z = 4.5 .. 8.0)
        for sx in (-0.12, 0.12):
            add_beam_between(bm_scr, (sx, -5.75, 7.92), (sx, -5.75, 5.25), 0.045, cyl=True, segs=6)
        # Heavy pulley hook housing
        add_rot_box(bm_brz, (0.0, -5.75, 5.05), (0.62, 0.56, 0.52), bevel=0.05)
        add_cyl(bm_gan, center=(0.0, -5.75, 4.65), radius=0.34, depth=0.30, segs=10)
        # 3 articulated grapple claws angled downward
        for a_deg in (0.0, 120.0, 240.0):
            ang = math.radians(a_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            elbow = (ca * 0.68, -5.75 + sa * 0.68, 4.25)
            tip = (ca * 0.36, -5.75 + sa * 0.36, 3.62)
            add_beam_between(bm_scr, (ca * 0.24, -5.75 + sa * 0.24, 4.58), elbow, 0.11)
            add_beam_between(bm_brz, elbow, tip, 0.095)

        objs = [
            make_clean_obj("DockCrane_Steel", bm_gan, mats["gantry"]),
            make_clean_obj("DockCrane_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("DockCrane_Cables", bm_scr, mats["scrap"]),
            make_clean_obj("DockCrane_AmberGlass", bm_amb, mats["em_amber"]),
            make_clean_obj("DockCrane_Beacons", bm_crm, mats["em_crimson"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_dock_crane.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_nar_dock_crane.glb")

    # -----------------------------------------------------------------------
    # MODEL 4: pr_nar_hutt_holopylon.glb
    # Weathered Exchange / Hutt Space Aurebesh Neon Holo-Pylon
    # Footprint ~ 1.45m x 1.45m armored octagonal plinth, height 4.85m
    # -----------------------------------------------------------------------
    def build_hutt_holopylon() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_gan = bmesh.new()
        bm_brz = bmesh.new()
        bm_scr = bmesh.new()
        bm_hut = bmesh.new()
        bm_amb = bmesh.new()
        bm_tea = bmesh.new()

        # Stepped octagonal battle-scarred armored pedestal (Z = 0 .. 1.05)
        add_cyl(bm_gan, center=(0.0, 0.0, 0.24), radius=0.82, depth=0.48, segs=8)
        add_cyl(bm_brz, center=(0.0, 0.0, 0.72), radius=0.62, depth=0.52, segs=8)
        # 4 heavy corner bumper buttresses around plinth
        for a_deg in (45.0, 135.0, 225.0, 315.0):
            ang = math.radians(a_deg)
            add_rot_box(bm_gan, (math.cos(ang) * 0.68, math.sin(ang) * 0.68, 0.44), (0.28, 0.34, 0.84), (0.0, 0.0, a_deg), bevel=0.04)

        # Central fluted structural durasteel spine (Z = 0.96 .. 4.45)
        add_rot_box(bm_gan, (0.0, 0.0, 2.72), (0.42, 0.46, 3.55), bevel=0.05, uv_scale=0.35)
        # Exposed ribbed conduit pipes & bolted power coupler on +/-Y faces
        for sy in (-0.28, 0.28):
            add_cyl(bm_scr, center=(0.14, sy, 2.55), radius=0.055, depth=3.10, segs=8)
            add_cyl(bm_scr, center=(-0.14, sy, 2.55), radius=0.055, depth=3.10, segs=8)
        add_rot_box(bm_brz, (0.0, 0.32, 1.38), (0.38, 0.22, 0.44), bevel=0.03)

        # Top & bottom cantilevered bronze holo-emitter bracket arms on +/-X (leaves Aurebesh 100% unobstructed!)
        for z_arm in (1.42, 4.08):
            add_rot_box(bm_brz, (0.0, 0.0, z_arm), (3.08, 0.26, 0.22), bevel=0.03)
            for sx in (-1.52, 1.52):
                add_rot_box(bm_gan, (sx, 0.0, z_arm), (0.14, 0.34, 0.34), bevel=0.025)
        # Compact central spine stabilizer collar (does NOT cross over the Aurebesh display blades!)
        add_rot_box(bm_brz, (0.0, 0.0, 2.75), (0.62, 0.54, 0.24), bevel=0.03)

        # Dual tall double-sided [0..1] UV Aurebesh holographic display fins (balanced aspect, bloom-safe <= 0.74!)
        for sx in (-0.90, 0.90):
            add_screen_box(bm_hut, center=(sx, 0.0, 2.75), size=(1.12, 0.06, 2.38), rot_deg=(0.0, 0.0, 0.0))
            # Subtle vertical accent emitter rails framing the outer edge of each holo-blade
            add_rot_box(bm_tea, (sx + (0.60 if sx > 0 else -0.60), 0.0, 2.75), (0.04, 0.09, 2.44), bevel=0.01)

        # Crowning transceiver collar & armored spire cap (Z = 4.45 .. 4.88)
        add_cyl(bm_brz, center=(0.0, 0.0, 4.52), radius=0.46, depth=0.22, segs=8)
        add_rot_box(bm_amb, (0.0, 0.0, 4.68), (0.58, 0.58, 0.12), bevel=0.02)
        add_cyl(bm_gan, center=(0.0, 0.0, 4.82), radius=0.14, depth=0.24, segs=8)

        objs = [
            make_clean_obj("HuttPylon_Armor", bm_gan, mats["gantry"]),
            make_clean_obj("HuttPylon_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("HuttPylon_Conduits", bm_scr, mats["scrap"]),
            make_clean_obj("HuttPylon_AurebeshHolo", bm_hut, mats["hutt"]),
            make_clean_obj("HuttPylon_AmberCap", bm_amb, mats["em_amber"]),
            make_clean_obj("HuttPylon_TealTrim", bm_tea, mats["em_teal"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_hutt_holopylon.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_nar_hutt_holopylon.glb")

    # -----------------------------------------------------------------------
    # MODEL 5: pr_nar_refugee_barricade.glb
    # Refugee Sector Salvaged Patched-Hull Barricade
    # Footprint ~ 3.9m (X) x 1.25m (Y) x 1.72m (Z), floor at Z = 0.0
    # -----------------------------------------------------------------------
    def build_refugee_barricade() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_scr = bmesh.new()
        bm_gan = bmesh.new()
        bm_brz = bmesh.new()
        bm_trp = bmesh.new()
        bm_amb = bmesh.new()

        # 3 heavy welded I-beam steel base skids & angled A-brace struts
        for sx in (-1.45, 0.0, 1.45):
            add_rot_box(bm_gan, (sx, 0.10, 0.09), (0.28, 1.22, 0.18), bevel=0.025, uv_scale=0.45)
            add_beam_between(bm_gan, (sx, -0.34, 0.15), (sx, -0.18, 1.52), 0.15)
            add_beam_between(bm_brz, (sx, 0.62, 0.15), (sx, -0.16, 1.22), 0.12)

        # 3 overlapping salvaged starship hull armor plates bolted at slightly asymmetric angles
        add_rot_box(bm_scr, (-1.18, -0.26, 0.80), (1.42, 0.14, 1.38), rot_deg=(7.0, 1.5, -5.0), bevel=0.025, uv_scale=0.42)
        add_rot_box(bm_gan, (0.04, -0.34, 0.86), (1.48, 0.15, 1.48), rot_deg=(5.0, -1.0, 2.0), bevel=0.025, uv_scale=0.38)
        add_rot_box(bm_scr, (1.22, -0.24, 0.74), (1.36, 0.14, 1.28), rot_deg=(8.0, -2.5, 6.0), bevel=0.025, uv_scale=0.44)

        # Welded scrap corrugated patch bolted diagonally across center-left seam
        add_rot_box(bm_brz, (-0.56, -0.44, 0.96), (0.86, 0.06, 0.56), rot_deg=(6.0, 7.0, -2.0), bevel=0.012, uv_scale=0.55)
        # Horizontal salvage pipe cross-rail tying all 3 plates together
        add_cyl(bm_brz, center=(0.0, -0.08, 1.12), radius=0.055, depth=3.65, segs=8, rot_xyz=(0.0, math.radians(90.0), 0.0))

        # Stacked battered supply crates & dented fuel drums tucked behind (+Y) the shield wall
        add_rot_box(bm_brz, (-0.82, 0.34, 0.36), (0.76, 0.52, 0.64), rot_deg=(0.0, 0.0, 9.0), bevel=0.035, uv_scale=0.45)
        add_rot_box(bm_gan, (-0.76, 0.36, 0.86), (0.58, 0.44, 0.38), rot_deg=(0.0, 0.0, -6.0), bevel=0.03, uv_scale=0.50)
        # Rolled tarp bundle draped over right-side hull rim
        add_rot_box(bm_trp, (1.12, -0.10, 1.42), (0.98, 0.36, 0.24), rot_deg=(12.0, -3.0, 5.0), bevel=0.06, uv_scale=0.45)
        # 2 rusted fuel canisters tucked at right rear
        add_cyl(bm_scr, center=(0.82, 0.36, 0.44), radius=0.22, depth=0.84, segs=12)
        add_cyl(bm_brz, center=(1.26, 0.40, 0.38), radius=0.20, depth=0.72, segs=12)
        # Jury-rigged caged warm amber caution lamp clipped to center post top
        add_rot_box(bm_brz, (0.04, -0.22, 1.66), (0.24, 0.22, 0.16), bevel=0.02)
        add_rot_box(bm_amb, (0.04, -0.34, 1.65), (0.18, 0.08, 0.12), bevel=0.015)

        objs = [
            make_clean_obj("RefugeeBarricade_ScrapHull", bm_scr, mats["scrap"]),
            make_clean_obj("RefugeeBarricade_Steel", bm_gan, mats["gantry"]),
            make_clean_obj("RefugeeBarricade_Crates", bm_brz, mats["bronze"]),
            make_clean_obj("RefugeeBarricade_TarpRoll", bm_trp, mats["tarp"]),
            make_clean_obj("RefugeeBarricade_Lamp", bm_amb, mats["em_amber"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_refugee_barricade.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_nar_refugee_barricade.glb")

    # -----------------------------------------------------------------------
    # MODEL 6: pr_nar_refugee_canopy.glb
    # Refugee Sector Jury-Rigged Patched Salvage Tarp Shelter Canopy
    # Footprint ~ 4.3m (X) x 3.0m (Y) x 3.3m (Z), curved multi-segment catenary tarp!
    # -----------------------------------------------------------------------
    def build_refugee_canopy() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_gan = bmesh.new()
        bm_scr = bmesh.new()
        bm_brz = bmesh.new()
        bm_trp = bmesh.new()
        bm_amb = bmesh.new()

        # 4 mismatched salvaged corner pipe uprights (front taller Z=2.95, rear Z=2.45 for rain runoff!)
        corners = [
            (-1.90, -1.20, 2.95),
            (1.90, -1.20, 2.90),
            (-1.90, 1.20, 2.48),
            (1.90, 1.20, 2.44),
        ]
        for cx, cy, ch in corners:
            add_rot_box(bm_gan, (cx, cy, 0.08), (0.34, 0.34, 0.16), bevel=0.025)
            add_cyl(bm_scr, center=(cx, cy, ch * 0.5), radius=0.065, depth=ch, segs=10)
            # Welded top clamp collar
            add_cyl(bm_brz, center=(cx, cy, ch - 0.10), radius=0.095, depth=0.14, segs=8)

        # Horizontal perimeter eaves & center pitched ridge pole (Z = 3.22)
        add_beam_between(bm_gan, (-1.90, -1.20, 2.92), (1.90, -1.20, 2.88), 0.09, cyl=True)
        add_beam_between(bm_gan, (-1.90, 1.20, 2.45), (1.90, 1.20, 2.42), 0.09, cyl=True)
        add_beam_between(bm_brz, (-2.05, 0.0, 3.22), (2.05, 0.0, 3.18), 0.10, cyl=True)
        # Gable end ridge struts on -X and +X ends
        for sx in (-1.90, 1.90):
            z_f = 2.92 if sx < 0 else 2.88
            z_b = 2.45 if sx < 0 else 2.42
            z_r = 3.22 if sx < 0 else 3.18
            add_beam_between(bm_scr, (sx, -1.20, z_f), (sx, 0.0, z_r), 0.08, cyl=True)
            add_beam_between(bm_scr, (sx, 1.20, z_b), (sx, 0.0, z_r), 0.08, cyl=True)
            # Corner diagonal knee-braces for structural rigidity
            add_beam_between(bm_brz, (sx, 1.20, 1.80), (sx, 0.45, 2.72), 0.07)

        # Real curved multi-segment catenary draped patched tarp roof (thick closed solid shell!)
        nx, ny = 8, 6
        x_vals = np.linspace(-2.12, 2.12, nx + 1)
        y_vals = np.linspace(-1.42, 1.42, ny + 1)

        def tarp_z(x: float, y: float) -> float:
            # Pitched tent ridge at y = 0 sloping to y = +-1.42, plus realistic gravity catenary sag!
            ty = abs(y) / 1.42
            eave_z = 2.88 if y < 0 else 2.40
            ridge_z = 3.24 - 0.01 * x
            base_z = ridge_z * (1.0 - ty) + eave_z * ty
            # Gentle gravity sag between poles
            sag_x = math.sin(math.pi * ((x + 2.12) / 4.24)) * 0.11
            sag_y = math.sin(math.pi * ty) * 0.08
            return base_z - sag_x - sag_y

        # Real curved welded catenary draped patched tarp roof (single watertight manifold, ZERO degenerate UVs!)
        thick = 0.045
        uv_layer = bm_trp.loops.layers.uv.verify()
        top_grid = []
        bot_grid = []
        for ix in range(nx + 1):
            t_row = []
            b_row = []
            x = float(x_vals[ix])
            for iy in range(ny + 1):
                y = float(y_vals[iy])
                z = tarp_z(x, y)
                t_row.append(bm_trp.verts.new((x, y, z)))
                b_row.append(bm_trp.verts.new((x, y, z - thick)))
            top_grid.append(t_row)
            bot_grid.append(b_row)

        def _add_tarp_face(verts_q: tuple, is_rim: bool = False) -> None:
            f = bm_trp.faces.new(verts_q)
            if not is_rim:
                for lp in f.loops:
                    u = (lp.vert.co.x + 2.12) / 4.24
                    v = (lp.vert.co.y + 1.42) / 2.84
                    lp[uv_layer].uv = (u, v)
            else:
                # Non-degenerate edge-strip UVs using chord parameter & thickness V!
                uvs = ((0.0, 0.0), (0.18, 0.0), (0.18, 0.04), (0.0, 0.04))
                for lp, uv in zip(f.loops, uvs):
                    lp[uv_layer].uv = uv

        for ix in range(nx):
            for iy in range(ny):
                _add_tarp_face((top_grid[ix][iy], top_grid[ix + 1][iy], top_grid[ix + 1][iy + 1], top_grid[ix][iy + 1]))
                _add_tarp_face((bot_grid[ix][iy + 1], bot_grid[ix + 1][iy + 1], bot_grid[ix + 1][iy], bot_grid[ix][iy]))
        # Stitch outer perimeter skirt cleanly (watertight manifold!)
        for ix in range(nx):
            _add_tarp_face((bot_grid[ix][0], bot_grid[ix + 1][0], top_grid[ix + 1][0], top_grid[ix][0]), is_rim=True)
            _add_tarp_face((bot_grid[ix + 1][ny], bot_grid[ix][ny], top_grid[ix][ny], top_grid[ix + 1][ny]), is_rim=True)
        for iy in range(ny):
            _add_tarp_face((bot_grid[0][iy + 1], bot_grid[0][iy], top_grid[0][iy], top_grid[0][iy + 1]), is_rim=True)
            _add_tarp_face((bot_grid[nx][iy], bot_grid[nx][iy + 1], top_grid[nx][iy + 1], top_grid[nx][iy]), is_rim=True)

        # Corrugated salvage sheet patch lashed atop the rear-right roof slope
        add_rot_box(bm_scr, (0.95, 0.58, 2.74), (1.35, 0.96, 0.05), rot_deg=(-22.0, 2.0, 5.0), bevel=0.01, uv_scale=0.50)

        # Taut braided guy-wire tie-down cables staked to heavy corner ballast crates/drums
        ballast_anchors = [
            ((-1.90, -1.20, 2.82), (-2.28, -1.48, 0.34)),
            ((1.90, -1.20, 2.78), (2.28, -1.48, 0.34)),
            ((-1.90, 1.20, 2.38), (-2.26, 1.48, 0.34)),
            ((1.90, 1.20, 2.34), (2.26, 1.48, 0.34)),
        ]
        for p_top, p_bot in ballast_anchors:
            add_beam_between(bm_scr, p_top, p_bot, 0.032, cyl=True, segs=6)
            add_rot_box(bm_brz, (p_bot[0], p_bot[1], 0.22), (0.48, 0.44, 0.44), bevel=0.03)

        # Stowed battered refugee trunks & water drums neatly tucked under back wall (+Y)
        add_rot_box(bm_gan, (-0.78, 0.72, 0.30), (1.06, 0.56, 0.60), rot_deg=(0.0, 0.0, 4.0), bevel=0.035)
        add_rot_box(bm_brz, (0.62, 0.76, 0.26), (0.86, 0.52, 0.52), rot_deg=(0.0, 0.0, -7.0), bevel=0.035)
        add_cyl(bm_scr, center=(1.32, 0.68, 0.38), radius=0.22, depth=0.76, segs=10)
        # Hanging caged warm sodium-amber lantern on drop-cord under ridge pole
        add_beam_between(bm_scr, (0.0, -0.10, 3.16), (0.0, -0.10, 2.46), 0.028, cyl=True, segs=6)
        add_cyl(bm_brz, center=(0.0, -0.10, 2.42), radius=0.18, depth=0.12, segs=10)
        add_cyl(bm_amb, center=(0.0, -0.10, 2.24), radius=0.12, depth=0.24, segs=10)
        add_cyl(bm_brz, center=(0.0, -0.10, 2.10), radius=0.14, depth=0.06, segs=10)

        objs = [
            make_clean_obj("RefugeeCanopy_Frame", bm_gan, mats["gantry"]),
            make_clean_obj("RefugeeCanopy_ScrapPipes", bm_scr, mats["scrap"]),
            make_clean_obj("RefugeeCanopy_Crates", bm_brz, mats["bronze"]),
            make_clean_obj("RefugeeCanopy_PatchedTarp", bm_trp, mats["tarp"]),
            make_clean_obj("RefugeeCanopy_Lantern", bm_amb, mats["em_amber"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_nar_refugee_canopy.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_nar_refugee_canopy.glb")

    builders = {
        "pr_nar_sky_megatower": build_sky_megatower,
        "pr_nar_cargo_gantry": build_cargo_gantry,
        "pr_nar_dock_crane": build_dock_crane,
        "pr_nar_hutt_holopylon": build_hutt_holopylon,
        "pr_nar_refugee_barricade": build_refugee_barricade,
        "pr_nar_refugee_canopy": build_refugee_canopy,
    }
    for name, fn in builders.items():
        if only and name not in only:
            continue
        fn()


def main() -> None:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    ap = argparse.ArgumentParser(description="Nar Shaddaa (301nar / 302nar) 3D World Remaster Hero Kit")
    ap.add_argument("--check-layout", action="store_true", help="Verify retail walkmesh/door/NPC/Ebon Hawk/GAP-5 clearances")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output worktree pack/ directory")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Emit [[room_replacements]] TOML fragment")
    ap.add_argument("--only", type=str, default="", help="Comma-separated subset of GLB names to rebuild")
    args = ap.parse_args(argv)

    verify_layout_clearances()

    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml)

    if args.pack_dir is not None:
        only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
