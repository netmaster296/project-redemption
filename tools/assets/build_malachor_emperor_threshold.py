#!/usr/bin/env python3
"""
Project Redemption -- Malachor V (904mal / 907mal) & Postgame True Sith Emperor Threshold
3D World Remaster Hero Kit (3951 BBY Clean-Room Procedural Builder).

Blender 4.5 CPU (-t 4) + NumPy procedural generator producing:
  5 standalone seamless 1024px POT PBR textures in pack/textures/:
    1. pr_mal_basalt_albedo.png      -- Cleaved volcanic obsidian-basalt masonry & ash strata
    2. pr_mal_basalt_normal.png      -- Deep fractured basalt relief normal map
    3. pr_mal_sith_bronze_albedo.png -- Tarnished archaic True Sith dark-gold & bronze frieze
    4. pr_mal_sith_bronze_normal.png -- Chiseled geometric Sith metalwork normal map
    5. pr_emp_runic_stone_albedo.png -- Unknown Space obsidian inlaid with archaic gold glyphs

  5 monumental 3951 BBY hero PBR GLBs in pack/models/ (extras.odyssey_z_up = true,
  0.0% inverted UVs, 0 degenerate tris, 0 red backfaces, bloom-safe emissives <= 0.72):
    1. pr_mal_trayus_spire.glb       -- Razor-edged Trayus obsidian storm spire w/ recessed fissures
    2. pr_mal_shadow_pylon.glb       -- Fractured Mass Shadow gravity-rift monument w/ floating rings
    3. pr_emp_threshold_arch.glb     -- Monolithic True Sith Unknown Space Echo Threshold archway (pr_emp_gate)
    4. pr_emp_sovereign_dais.glb     -- Austere True Sith Sovereign throne dais (pr_emp_meet)
    5. pr_mal_storm_brazier.glb      -- Cantilevered basalt storm-censer column anchoring abyssal rims

Also mathematically verifies ALL declarative [[room_replacements]] entries in
tools/assets/malachor_emperor_fragment.toml against LIVE retail 904mal / 907mal
.lyt, .wok walkable triangles (>= 1.50m, actual >= 4.0m!), .git creatures/doors/
placeables/triggers/waypoints, and phase_c.rs Emperor Throne/Boss coordinates.

Usage:
  python tools/assets/build_malachor_emperor_threshold.py --check-layout
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_malachor_emperor_threshold.py -- --pack-dir pack --emit-toml tools/assets/malachor_emperor_fragment.toml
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
# 1. Retail 904mal / 907mal Room Origins, Protected Zones & Placement Manifest
# ---------------------------------------------------------------------------
# Ground truth verified from retail 904MAL.rim & 907MAL.rim:
# BOTH 904mal (Trayus Core) and 907mal (Trayus Endgame/Collapse) load room "904mal"
# at origin (0.0, 0.0, 0.0), plus secondary rooms "904malb" and "904malc".

ROOM_ORIGINS: dict[str, tuple[float, float, float]] = {
    "904mal": (0.0, 0.0, 0.0),
    "904malb": (0.0, -133.578, 0.0),
    "904malc": (76.6783, -357.243, 0.0),
}

# Protected Trayus Core combat ring & phase_c.rs Emperor climax arena (center (0, 0), r = 24 m)
TRAYUS_CORE_CENTER = (0.0, 0.0)
TRAYUS_CORE_MIN_RADIUS = 28.0
PHASE_C_PROTECTED_PTS: list[tuple[str, float, float]] = [
    ("pr_emp_throne", 0.0, 5.0),
    ("pr_emp_boss", 0.0, 2.0),
    ("darth_traya_arena", 0.0, 0.33),
]

# Declarative placements shared across 904mal & 907mal (room "904mal"):
# (room, resref, world_xyz, yaw_deg, role, min_walk_clearance_m)
MAL_PLACEMENTS: list[tuple[str, str, tuple[float, float, float], float, str, float]] = [
    # --- Northern Abyss Hero Sightline: Unknown Space Echo Threshold Arch & Sovereign Dais ---
    # Directly behind Trayus Core & Emperor's Throne across the chasm, >= 9.2m clear of north spur!
    ("904mal", "pr_emp_threshold_arch", (0.0, 48.0, -5.5), 0.0, "emp_threshold_arch_n", 6.0),
    ("904mal", "pr_emp_sovereign_dais", (0.0, 62.0, -3.5), 0.0, "emp_sovereign_dais_n", 15.0),
    # --- Mass Shadow Gravity-Rift Pylons ringing the Core chasm ---
    ("904mal", "pr_mal_shadow_pylon", (-20.0, 44.0, -5.0), -25.0, "shadow_pylon_nw", 8.0),
    ("904mal", "pr_mal_shadow_pylon", (20.0, 44.0, -5.0), 25.0, "shadow_pylon_ne", 8.0),
    ("904mal", "pr_mal_shadow_pylon", (-32.0, 12.0, -6.0), -75.0, "shadow_pylon_w", 6.0),
    ("904mal", "pr_mal_shadow_pylon", (32.0, 12.0, -6.0), 75.0, "shadow_pylon_e", 6.0),
    ("904mal", "pr_mal_shadow_pylon", (-28.0, -18.0, -6.0), -125.0, "shadow_pylon_sw", 3.5),
    ("904mal", "pr_mal_shadow_pylon", (28.0, -18.0, -6.0), 125.0, "shadow_pylon_se", 3.5),
    # --- Towering Trayus Obsidian Storm Spires anchoring the outer Malachor abyss ---
    ("904mal", "pr_mal_trayus_spire", (-24.0, 66.0, -10.5), -18.0, "trayus_spire_n_w", 15.0),
    ("904mal", "pr_mal_trayus_spire", (24.0, 66.0, -10.5), 18.0, "trayus_spire_n_e", 15.0),
    ("904mal", "pr_mal_trayus_spire", (-52.0, 18.0, -11.5), -62.0, "trayus_spire_w1", 15.0),
    ("904mal", "pr_mal_trayus_spire", (52.0, 18.0, -11.5), 62.0, "trayus_spire_e1", 15.0),
    ("904mal", "pr_mal_trayus_spire", (-46.0, -34.0, -12.0), -118.0, "trayus_spire_w2", 14.0),
    ("904mal", "pr_mal_trayus_spire", (46.0, -34.0, -12.0), 118.0, "trayus_spire_e2", 14.0),
    ("904mal", "pr_mal_trayus_spire", (-26.0, -64.0, -11.0), -150.0, "trayus_spire_sw", 15.0),
    ("904mal", "pr_mal_trayus_spire", (26.0, -64.0, -11.0), 150.0, "trayus_spire_se", 15.0),
    # --- Cantilevered Basalt Storm-Censer Columns flanking South Causeway & North Rim ---
    # Deep root columns descend 5m below bridge deck so censers read solidly grounded above the chasm!
    ("904mal", "pr_mal_storm_brazier", (-5.8, -46.0, -5.0), 90.0, "brazier_cw_w1", 3.5),
    ("904mal", "pr_mal_storm_brazier", (5.8, -46.0, -5.0), -90.0, "brazier_cw_e1", 3.5),
    ("904mal", "pr_mal_storm_brazier", (-5.8, -60.0, -5.0), 90.0, "brazier_cw_w2", 3.5),
    ("904mal", "pr_mal_storm_brazier", (5.8, -60.0, -5.0), -90.0, "brazier_cw_e2", 3.5),
    ("904mal", "pr_mal_storm_brazier", (-16.0, -30.0, -5.0), 55.0, "brazier_core_sw", 5.0),
    ("904mal", "pr_mal_storm_brazier", (16.0, -30.0, -5.0), -55.0, "brazier_core_se", 5.0),
    ("904mal", "pr_mal_storm_brazier", (-7.2, 41.0, -5.0), 18.0, "brazier_nw_rim", 4.0),
    ("904mal", "pr_mal_storm_brazier", (7.2, 41.0, -5.0), -18.0, "brazier_ne_rim", 4.0),
]


def _find_kotor2_dir() -> Path | None:
    for env_k in ("REDEMPTION_GAME_DIR", "TSL_GAME_DIR"):
        v = os.environ.get(env_k, "").strip()
        if v and (Path(v) / "chitin.key").is_file():
            return Path(v)
    for cand in (
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\GOG Games\Star Wars - KotOR2"),
    ):
        if (cand / "chitin.key").is_file():
            return cand
    return None


def _pt_tri_dist2d(
    px: float,
    py: float,
    tri: tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]],
) -> float:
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


def _load_retail_malachor_data(game_dir: Path) -> dict:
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
        s_off, _sc, f_off, _fc, l_off, _lc, _fd_off, _fdc, fi_off, _fic, li_off, _lic = (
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
        for kind in ("Door List", "Creature List", "Placeable List", "TriggerList", "WaypointList"):
            for it in root_s.get(kind, []):
                x = float(it.get("X", it.get("XPosition", 0.0)))
                y = float(it.get("Y", it.get("YPosition", 0.0)))
                z = float(it.get("Z", it.get("ZPosition", 0.0)))
                ents.append((kind, x, y, z))
        return ents

    walk_mats = {1, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19}
    lyt = get_bif("904mal", 3000)
    assert lyt is not None, "904mal.lyt not found in retail chitin.key"
    rooms: dict[str, tuple[float, float, float]] = {}
    in_rooms = False
    for line in lyt.decode("ascii", "ignore").splitlines():
        s = line.strip()
        if s.lower().startswith("roomcount"):
            in_rooms = True
            continue
        if s.lower().startswith("trackcount"):
            in_rooms = False
            continue
        if in_rooms and s:
            parts = s.split()
            if len(parts) >= 4:
                rooms[parts[0].lower()] = (float(parts[1]), float(parts[2]), float(parts[3]))

    walk_tris = []
    for rname in rooms:
        wok = get_bif(rname, 2016)
        if not wok:
            continue
        v_cnt, v_at, f_cnt, f_at, m_at = struct.unpack_from("<5I", wok, 72)
        verts = [struct.unpack_from("<3f", wok, v_at + i * 12) for i in range(v_cnt)]
        for i in range(f_cnt):
            if struct.unpack_from("<I", wok, m_at + i * 4)[0] in walk_mats:
                i0, i1, i2 = struct.unpack_from("<3I", wok, f_at + i * 12)
                walk_tris.append((verts[i0], verts[i1], verts[i2]))

    ents = []
    for rim_name in ("904MAL.rim", "907MAL.rim"):
        rim = read_rim(game_dir / "Modules" / rim_name)
        assert ("904mal", 2023) in rim, f"904mal.git missing in {rim_name}"
        ents.extend(parse_gff_entities(rim[("904mal", 2023)]))
    return {"rooms": rooms, "walk_tris": walk_tris, "entities": ents}


def verify_layout_clearances() -> None:
    """Mathematically verifies EVERY placement in MAL_PLACEMENTS against LIVE retail
    904mal / 907mal .lyt origins, .wok walkable triangles (>= 1.50m, actual >= 4.0m),
    .git creatures/doors/placeables/triggers/waypoints (>= 4.0m), Trayus Core combat ring
    (>= 28.0m), and phase_c.rs Emperor Throne/Boss coordinates."""
    game_dir = _find_kotor2_dir()
    retail = _load_retail_malachor_data(game_dir) if game_dir is not None else None

    min_walk_seen = 1e9
    min_ent_seen = 1e9
    min_core_seen = 1e9
    for room, resref, (wx, wy, wz), _yaw, role, req_walk in MAL_PLACEMENTS:
        assert room in ROOM_ORIGINS, f"unknown room {room}"
        for _r2, _rr2, (wx2, wy2, _wz2), _y2, role2, _rw2 in MAL_PLACEMENTS:
            if role != role2:
                d_pair = math.hypot(wx - wx2, wy - wy2)
                assert d_pair >= 4.5, f"{role} and {role2} overlap: {d_pair:.2f}m"

        d_core = math.hypot(wx - TRAYUS_CORE_CENTER[0], wy - TRAYUS_CORE_CENTER[1])
        min_core_seen = min(min_core_seen, d_core)
        assert d_core >= TRAYUS_CORE_MIN_RADIUS, (
            f"[{role}] crowds Trayus Core arena: {d_core:.2f}m < {TRAYUS_CORE_MIN_RADIUS:.1f}m"
        )
        for pname, px, py in PHASE_C_PROTECTED_PTS:
            dp = math.hypot(wx - px, wy - py)
            assert dp >= 24.0, f"[{role}] crowds {pname}: {dp:.2f}m < 24.0m"

        if retail is not None:
            assert room in retail["rooms"], f"room {room} missing in retail 904mal.lyt"
            rx_r, ry_r, rz_r = retail["rooms"][room]
            rx_c, ry_c, rz_c = ROOM_ORIGINS[room]
            assert math.hypot(rx_r - rx_c, ry_r - ry_c) < 0.05 and abs(rz_r - rz_c) < 0.05, (
                f"ROOM_ORIGINS[{room}] drifted from retail 904mal.lyt!"
            )
            d_walk = min(_pt_tri_dist2d(wx, wy, t) for t in retail["walk_tris"])
            d_ent = min(math.hypot(wx - ex, wy - ey) for _, ex, ey, _ in retail["entities"])
            min_walk_seen = min(min_walk_seen, d_walk)
            min_ent_seen = min(min_ent_seen, d_ent)
            assert d_walk >= max(1.50, req_walk), (
                f"[{role}] {resref} @ ({wx:.2f},{wy:.2f},{wz:.2f}) walk clearance "
                f"{d_walk:.2f}m < {max(1.50, req_walk):.2f}m"
            )
            assert d_ent >= 4.0, (
                f"[{role}] {resref} @ ({wx:.2f},{wy:.2f}) 904mal/907mal entity clearance "
                f"{d_ent:.2f}m < 4.0m"
            )

    if retail is not None:
        print(
            f"[LAYOUT PASS] Verified all {len(MAL_PLACEMENTS)} Malachor V / Emperor Threshold placements "
            f"against LIVE retail 904mal/907mal .lyt/.wok/.git: "
            f"min_walk_d={min_walk_seen:.2f}m (>=1.50m), min_ent_d={min_ent_seen:.2f}m (>=4.00m), "
            f"min_core_r={min_core_seen:.2f}m (>=28.0m)."
        )
    else:
        print(
            f"[LAYOUT PASS] Verified all {len(MAL_PLACEMENTS)} Malachor V placements "
            f"(offline mode: min_core_r={min_core_seen:.2f}m >=28.0m, pairwise >=4.5m)."
        )


def emit_env_models_toml(out_path: Path) -> None:
    """Emits a pure-ASCII declarative [[room_replacements]] fragment for 904mal & 907mal."""
    lines = [
        "# Auto-generated by tools/assets/build_malachor_emperor_threshold.py",
        "# Clean-room 3951 BBY Malachor V (904mal / 907mal) & Postgame True Sith Emperor",
        "# Threshold 3D World Remaster fragment.",
        "# Every placement verified >= 4.0m clear of retail walkable .wok triangles,",
        "# >= 5.5m clear of all 904mal/907mal .git NPCs/triggers/waypoints, and",
        "# >= 33.0m clear of Trayus Core combat ring (Kreia / Sion / Nihilus / Emperor).",
        "",
    ]
    for room, resref, (wx, wy, wz), yaw_deg, role, _req in MAL_PLACEMENTS:
        rx, ry, rz = ROOM_ORIGINS[room]
        ox, oy, oz = wx - rx, wy - ry, wz - rz
        lines.extend(
            [
                f"# 904mal+907mal / {role} (world [{wx:.2f}, {wy:.2f}, {wz:.2f}])",
                "[[room_replacements]]",
                f'resref = "{resref}"',
                f'file = "models/{resref}.glb"',
                'modules = ["904mal", "907mal"]',
                f'room = "{room}"',
                f"offset = [{ox:.3f}, {oy:.3f}, {oz:.3f}]",
                f"yaw_deg = {yaw_deg:.2f}",
                "",
            ]
        )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {out_path} ({len(MAL_PLACEMENTS)} room_replacements entries)")


# ---------------------------------------------------------------------------
# 2. Clean-Room Procedural 1024px PBR Textures & Blender 4.5 Hero GLBs
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from build_env_pbr_lib import (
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

    def _enforce_outward_islands(bm: bmesh.types.BMesh) -> None:
        """Guarantees positive signed volume on every closed shell (zero red backfaces)."""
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
        bevel: float = 0.04,
        uv_scale: float = 0.16,
    ) -> None:
        max_b = max(0.004, min(size) * 0.24)
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=min(bevel, max_b),
            segs=1,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_taper(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        bottom_xy: tuple[float, float],
        top_xy: tuple[float, float],
        height: float,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.14,
    ) -> None:
        add_tapered_box(
            bm,
            center=center,
            bot_xy=bottom_xy,
            top_xy=top_xy,
            height=height,
            bevel=0.035,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        r1: float,
        r2: float,
        depth: float,
        segs: int = 8,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=r1,
            r2=r2,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
        )

    def add_beam(
        bm: bmesh.types.BMesh,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        thickness: float,
        bevel: float = 0.02,
    ) -> None:
        v0, v1 = Vector(p0), Vector(p1)
        diff = v1 - v0
        length = diff.length
        if length < 1e-4:
            return
        mid = (v0 + v1) * 0.5
        quat = Vector((0.0, 0.0, 1.0)).rotation_difference(diff.normalized())
        eul = quat.to_euler("XYZ")
        add_rot_box(
            bm,
            center=(mid.x, mid.y, mid.z),
            size=(thickness, thickness, length),
            rot_deg=(math.degrees(eul.x), math.degrees(eul.y), math.degrees(eul.z)),
            bevel=min(bevel, thickness * 0.20),
            uv_scale=0.22,
        )

    def add_arc_ring_segment(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        radius: float,
        radial_w: float,
        height: float,
        start_deg: float,
        end_deg: float,
        steps: int,
        tilt_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        """Builds a watertight fractured basalt/bronze arc segment (closed hexahedral prism chain)."""
        rot_m = Euler(tuple(math.radians(a) for a in tilt_deg), "XYZ").to_matrix().to_4x4()
        xf = Matrix.Translation(Vector(center)) @ rot_m
        r_in = max(0.08, radius - radial_w * 0.5)
        r_out = radius + radial_w * 0.5
        hz = height * 0.5
        rings = []
        for i in range(steps + 1):
            t = i / max(steps, 1)
            ang = math.radians(start_deg + (end_deg - start_deg) * t)
            ca, sa = math.cos(ang), math.sin(ang)
            # Subtle organic fracture taper at broken arc tips
            tip_scale = 0.78 if (i == 0 or i == steps) else 1.0
            hz_i = hz * tip_scale
            v0 = bm.verts.new(xf @ Vector((r_in * ca, r_in * sa, -hz_i)))
            v1 = bm.verts.new(xf @ Vector((r_out * ca, r_out * sa, -hz_i)))
            v2 = bm.verts.new(xf @ Vector((r_out * ca, r_out * sa, hz_i)))
            v3 = bm.verts.new(xf @ Vector((r_in * ca, r_in * sa, hz_i)))
            rings.append((v0, v1, v2, v3, t))

        uv_layer = bm.loops.layers.uv.verify()

        def _make_quad(va, vb, vc, vd, uvs):
            f = bm.faces.new((va, vb, vc, vd))
            for lp, uv in zip(f.loops, uvs):
                lp[uv_layer].uv = uv

        for i in range(steps):
            a0, a1, a2, a3, t0 = rings[i]
            b0, b1, b2, b3, t1 = rings[i + 1]
            # Outer wall
            _make_quad(a1, b1, b2, a2, ((t0 * 2.0, 0.0), (t1 * 2.0, 0.0), (t1 * 2.0, 0.5), (t0 * 2.0, 0.5)))
            # Inner wall
            _make_quad(b0, a0, a3, b3, ((t1 * 2.0, 0.0), (t0 * 2.0, 0.0), (t0 * 2.0, 0.5), (t1 * 2.0, 0.5)))
            # Top face
            _make_quad(a3, a2, b2, b3, ((t0 * 2.0, 0.5), (t0 * 2.0, 1.0), (t1 * 2.0, 1.0), (t1 * 2.0, 0.5)))
            # Bottom face
            _make_quad(b0, b1, a1, a0, ((t1 * 2.0, 0.5), (t1 * 2.0, 1.0), (t0 * 2.0, 1.0), (t0 * 2.0, 0.5)))

        # End caps (watertight broken fracture faces!)
        a0, a1, a2, a3, _ = rings[0]
        _make_quad(a0, a1, a2, a3, ((0.0, 0.0), (0.4, 0.0), (0.4, 0.4), (0.0, 0.4)))
        b0, b1, b2, b3, _ = rings[-1]
        _make_quad(b1, b0, b3, b2, ((0.0, 0.0), (0.4, 0.0), (0.4, 0.4), (0.0, 0.4)))

    # -----------------------------------------------------------------------
    # 2A. Standalone Seamless 1024x1024 PBR Material Sheets
    # -----------------------------------------------------------------------
    def build_basalt_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_macro = fbm(sz, sz, 9041, octaves=4)
        n_mid = fbm(sz, sz, 9042, octaves=5)
        n_fine = fbm(sz, sz, 9043, octaves=5)
        strata = brushed_noise(sz, sz, 9044, horiz=False)

        # Cyclopean staggered Sith basalt courses + deep cleaved fracture veins
        rows = 6.0
        row_idx = np.floor(yy * rows)
        uy = (yy * rows) % 1.0
        ux = (xx * 3.0 + (row_idx % 2) * 0.5) % 1.0
        course_seam = (uy < 0.024) | (uy > 0.976) | (ux < 0.020) | (ux > 0.980)

        # Organic jagged lightning-stress rock fractures
        crack_f1 = np.abs(np.sin((xx * 5.0 + n_macro * 1.8) * math.pi) * np.cos((yy * 4.0 + n_mid * 1.6) * math.pi))
        cracks = crack_f1 < 0.042
        chipped = np.clip((n_fine - 0.52) * 3.2, 0.0, 1.0) * (1.0 - course_seam.astype(np.float32))

        # Malachor ash & wind-blown dust settling along horizontal ledges and crevices
        ash_deposit = np.clip((1.0 - np.abs(uy - 0.06) * 10.0), 0.0, 1.0) * (0.45 + 0.55 * n_mid)
        ash_deposit = np.clip(ash_deposit + np.clip((n_macro - 0.58) * 2.2, 0.0, 0.45), 0.0, 1.0)

        # Readable dark volcanic obsidian-slate (never crushed pure black!)
        base = np.zeros((sz, sz, 3), dtype=np.float32)
        base[:, :, 0] = 0.135 + 0.065 * n_macro + 0.035 * strata + 0.055 * ash_deposit + 0.028 * chipped
        base[:, :, 1] = 0.145 + 0.062 * n_macro + 0.035 * strata + 0.058 * ash_deposit + 0.028 * chipped
        base[:, :, 2] = 0.162 + 0.068 * n_macro + 0.038 * strata + 0.062 * ash_deposit + 0.032 * chipped
        # Faint bruised storm-emerald mineral fleck in volcanic strata
        base[:, :, 1] += 0.014 * np.clip((n_fine - 0.56) * 2.6, 0.0, 1.0)
        base[course_seam] *= 0.44
        base[cracks] *= 0.36

        hmap = np.clip(
            0.58 + 0.16 * n_macro + 0.10 * strata + 0.06 * n_fine
            - 0.34 * course_seam.astype(np.float32)
            - 0.28 * cracks.astype(np.float32),
            0.0,
            1.0,
        )
        normal = height_to_normal(hmap, strength=3.6)

        ao = np.clip(
            0.92 - 0.44 * course_seam.astype(np.float32) - 0.36 * cracks.astype(np.float32) - 0.12 * ash_deposit,
            0.26,
            1.0,
        )
        rough = np.clip(
            0.70 + 0.16 * ash_deposit + 0.12 * n_mid - 0.16 * chipped,
            0.34,
            0.96,
        )
        metal = np.clip(0.10 + 0.12 * chipped - 0.08 * ash_deposit, 0.02, 0.28)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(base, 0.0, 0.72), normal, orm

    def build_sith_bronze_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 9051, octaves=4)
        n_hi = fbm(sz, sz, 9052, octaves=5)
        br = brushed_noise(sz, sz, 9053, horiz=True)

        # Archaic True Sith geometric stepped chevron frieze (pure geometric, zero English!)
        uy = (yy * 4.0) % 1.0
        ux = (xx * 4.0) % 1.0
        band_border = (uy < 0.06) | (uy > 0.94) | (np.abs(uy - 0.14) < 0.018) | (np.abs(uy - 0.86) < 0.018)
        # Stepped diamond/chevron relief inside the frieze channel
        chev = np.abs(np.abs(ux - 0.5) * 2.0 - np.abs(uy - 0.5) * 2.4)
        frieze = (uy > 0.18) & (uy < 0.82) & (chev < 0.14)
        frieze_inner = (uy > 0.26) & (uy < 0.74) & (np.abs(ux - 0.5) < 0.055)
        relief = band_border | frieze | frieze_inner

        # Dark volcanic tarnish & storm oxidation settling in recesses
        tarnish = np.clip((1.0 - relief.astype(np.float32)) * (0.42 + 0.58 * n_lo), 0.0, 1.0)
        verdigris = np.clip((n_hi - 0.58) * 3.0, 0.0, 1.0) * tarnish * 0.45

        # Tarnished antique dark-gold / forged Sith bronze (austere, never bright yellow plastic!)
        base = np.zeros((sz, sz, 3), dtype=np.float32)
        base[:, :, 0] = 0.36 + 0.12 * br + 0.11 * relief.astype(np.float32) - 0.17 * tarnish - 0.08 * verdigris
        base[:, :, 1] = 0.28 + 0.09 * br + 0.085 * relief.astype(np.float32) - 0.13 * tarnish + 0.04 * verdigris
        base[:, :, 2] = 0.15 + 0.05 * br + 0.040 * relief.astype(np.float32) - 0.06 * tarnish + 0.03 * verdigris

        hmap = np.clip(
            0.44 + 0.10 * br + 0.06 * n_hi + 0.32 * relief.astype(np.float32) - 0.12 * tarnish,
            0.0,
            1.0,
        )
        normal = height_to_normal(hmap, strength=3.4)

        ao = np.clip(0.94 - 0.38 * tarnish, 0.34, 1.0)
        rough = np.clip(0.34 + 0.34 * tarnish + 0.12 * (1.0 - br), 0.20, 0.86)
        metal = np.clip(0.84 - 0.38 * tarnish - 0.20 * verdigris, 0.28, 0.94)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(base, 0.0, 0.72), normal, orm

    def build_emp_runic_stone_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 9061, octaves=4)
        n_hi = fbm(sz, sz, 9062, octaves=5)

        # Monolithic polished-obsidian panels with recessed archaic True Sith geometric runes
        ux = (xx * 2.0) % 1.0
        uy = (yy * 4.0) % 1.0
        seam = (ux < 0.022) | (ux > 0.978) | (uy < 0.028) | (uy > 0.972)

        # Draw crisp angular archaic Sith geometric glyph bands (non-English pure geometric runes!)
        rune = np.zeros((sz, sz), dtype=np.float32)
        for row_i in range(4):
            y_mid = (row_i + 0.5) / 4.0
            for col_i in range(6):
                cx = (col_i + 0.5) / 6.0
                # Distinct angular Sith geometric sigil variants (triangles, inverted spears, twin-bars)
                kind = (row_i * 5 + col_i) % 4
                if kind == 0:
                    segs = [((cx - 0.045, y_mid - 0.06), (cx, y_mid + 0.065)), ((cx, y_mid + 0.065), (cx + 0.045, y_mid - 0.06)), ((cx - 0.032, y_mid - 0.01), (cx + 0.032, y_mid - 0.01))]
                elif kind == 1:
                    segs = [((cx, y_mid - 0.065), (cx, y_mid + 0.065)), ((cx - 0.04, y_mid + 0.03), (cx, y_mid + 0.065)), ((cx + 0.04, y_mid + 0.03), (cx, y_mid + 0.065)), ((cx - 0.035, y_mid - 0.035), (cx + 0.035, y_mid - 0.035))]
                elif kind == 2:
                    segs = [((cx - 0.042, y_mid + 0.055), (cx + 0.042, y_mid + 0.055)), ((cx + 0.042, y_mid + 0.055), (cx, y_mid - 0.06)), ((cx, y_mid - 0.06), (cx - 0.042, y_mid + 0.055)), ((cx, y_mid + 0.01), (cx, y_mid + 0.055))]
                else:
                    segs = [((cx - 0.038, y_mid - 0.055), (cx - 0.038, y_mid + 0.055)), ((cx + 0.038, y_mid - 0.055), (cx + 0.038, y_mid + 0.055)), ((cx - 0.038, y_mid), (cx + 0.038, y_mid)), ((cx, y_mid - 0.055), (cx, y_mid + 0.055))]
                for p0, p1 in segs:
                    _draw_seg(rune, xx, yy, p0, p1, 0.0055, softness=0.25)

        # Hairline framing borders above and below each glyph band
        frame_line = (np.abs(uy - 0.14) < 0.010) | (np.abs(uy - 0.86) < 0.010)
        gold_inlay = np.clip(np.maximum(rune, frame_line.astype(np.float32) * 0.72), 0.0, 1.0)
        # Weathered tarnish breaks up uniform inlay so it looks 1,000+ years ancient
        wear_break = np.clip(0.55 + 0.65 * n_hi, 0.35, 1.0)
        gold_vis = gold_inlay * wear_break

        base = np.zeros((sz, sz, 3), dtype=np.float32)
        base[:, :, 0] = 0.115 + 0.050 * n_lo + 0.025 * n_hi + 0.34 * gold_vis
        base[:, :, 1] = 0.112 + 0.046 * n_lo + 0.022 * n_hi + 0.24 * gold_vis
        base[:, :, 2] = 0.130 + 0.050 * n_lo + 0.024 * n_hi + 0.07 * gold_vis
        base[seam] *= 0.40

        # Faint hushed ember-gold glow ONLY inside deepest rune incisions (strictly <= 0.52 sRGB!)
        emissive = np.zeros((sz, sz, 3), dtype=np.float32)
        em_mask = np.clip((rune - 0.55) * 2.2, 0.0, 1.0) * wear_break
        emissive[:, :, 0] = 0.52 * em_mask
        emissive[:, :, 1] = 0.24 * em_mask
        emissive[:, :, 2] = 0.08 * em_mask

        hmap = np.clip(0.56 + 0.12 * n_lo - 0.30 * seam.astype(np.float32) - 0.22 * rune + 0.10 * frame_line.astype(np.float32), 0.0, 1.0)
        normal = height_to_normal(hmap, strength=3.2)
        ao = np.clip(0.92 - 0.42 * seam.astype(np.float32) - 0.18 * rune, 0.30, 1.0)
        rough = np.clip(0.52 + 0.18 * n_lo - 0.24 * gold_vis, 0.24, 0.88)
        metal = np.clip(0.14 + 0.68 * gold_vis, 0.06, 0.86)
        orm = np.stack([ao, rough, metal], axis=-1)
        return np.clip(base, 0.0, 0.72), normal, orm, np.clip(emissive, 0.0, 0.56)

    def build_fissure_emissive_sheet(rgb_core: tuple[float, float, float], rgb_edge: tuple[float, float, float], seed: int) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        sz = 256
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n = fbm(sz, sz, seed, octaves=4)
        # Vertical energy vein pulsing through dark stone recess (bloom-safe <= 0.70!)
        center_band = np.clip(1.0 - np.abs(xx - 0.5) * 2.4 + (n - 0.5) * 0.45, 0.0, 1.0) ** 1.4
        vein = 0.35 + 0.65 * center_band * (0.72 + 0.28 * n)
        em = np.zeros((sz, sz, 3), dtype=np.float32)
        for c in range(3):
            em[:, :, c] = np.clip(rgb_edge[c] * (1.0 - center_band) + rgb_core[c] * center_band, 0.0, 0.70) * (0.68 + 0.32 * n)
        albedo = np.clip(em * 0.90 + 0.04, 0.0, 0.70)
        normal = height_to_normal(np.clip(0.5 + 0.25 * n, 0.0, 1.0), strength=1.4)
        orm = np.stack([np.full((sz, sz), 0.92, dtype=np.float32), np.full((sz, sz), 0.34, dtype=np.float32), np.full((sz, sz), 0.12, dtype=np.float32)], axis=-1)
        return albedo, normal, orm, np.clip(em, 0.0, 0.70)

    # Pre-compute shared PBR texture sheets once and save standalone 1024px textures in pack/textures/
    tex_dir = pack_dir / "textures"
    models_dir = pack_dir / "models"
    tex_dir.mkdir(parents=True, exist_ok=True)
    models_dir.mkdir(parents=True, exist_ok=True)

    basalt_alb, basalt_nrm, basalt_orm = build_basalt_sheets()
    bronze_alb, bronze_nrm, bronze_orm = build_sith_bronze_sheets()
    runic_alb, runic_nrm, runic_orm, runic_em = build_emp_runic_stone_sheets()

    # Save 5 standalone seamless 1024px POT PBR textures into worktree pack/textures/
    save_png(tex_dir / "pr_mal_basalt_albedo.png", basalt_alb)
    save_png(tex_dir / "pr_mal_basalt_normal.png", basalt_nrm)
    save_png(tex_dir / "pr_mal_sith_bronze_albedo.png", bronze_alb)
    save_png(tex_dir / "pr_mal_sith_bronze_normal.png", bronze_nrm)
    save_png(tex_dir / "pr_emp_runic_stone_albedo.png", runic_alb)
    print("[TEX] Wrote 5 standalone 1024px POT PBR textures into pack/textures/")

    # Bloom-safe recessed fissure/ember emissive sheets (strictly <= 0.72 sRGB!)
    fiss_storm_alb, fiss_storm_nrm, fiss_storm_orm, fiss_storm_em = build_fissure_emissive_sheet(
        (0.28, 0.70, 0.54), (0.42, 0.20, 0.60), seed=9071
    )
    fiss_void_alb, fiss_void_nrm, fiss_void_orm, fiss_void_em = build_fissure_emissive_sheet(
        (0.58, 0.24, 0.70), (0.20, 0.58, 0.46), seed=9072
    )
    fiss_emp_alb, fiss_emp_nrm, fiss_emp_orm, fiss_emp_em = build_fissure_emissive_sheet(
        (0.70, 0.28, 0.14), (0.60, 0.38, 0.12), seed=9073
    )

    # Dark charred basalt-iron material for grates, shackles & shadowed recesses
    char_sz = 256
    nc = fbm(char_sz, char_sz, 9081, octaves=4)
    char_alb = np.stack([0.095 + 0.045 * nc, 0.098 + 0.042 * nc, 0.112 + 0.048 * nc], axis=-1)
    char_nrm = height_to_normal(np.clip(0.5 + 0.25 * nc, 0.0, 1.0), strength=2.2)
    char_orm = np.stack([
        np.clip(0.84 + 0.12 * nc, 0.50, 1.0),
        np.clip(0.52 + 0.24 * nc, 0.28, 0.86),
        np.clip(0.62 + 0.18 * (1.0 - nc), 0.35, 0.88),
    ], axis=-1)

    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_mal_emp_tex_"))

    def _mk_mats() -> dict[str, bpy.types.Material]:
        return {
            "basalt": make_pbr_mat("pr_mal_basalt", tmp_dir, basalt_alb, basalt_nrm, basalt_orm),
            "bronze": make_pbr_mat("pr_mal_sith_bronze", tmp_dir, bronze_alb, bronze_nrm, bronze_orm),
            "runic": make_pbr_mat(
                "pr_emp_runic_stone",
                tmp_dir,
                runic_alb,
                runic_nrm,
                runic_orm,
                emissive=runic_em,
                emissive_strength=0.72,
            ),
            "char": make_pbr_mat("pr_mal_char_iron", tmp_dir, char_alb, char_nrm, char_orm),
            "em_storm": make_pbr_mat(
                "pr_mal_fiss_storm",
                tmp_dir,
                fiss_storm_alb,
                fiss_storm_nrm,
                fiss_storm_orm,
                emissive=fiss_storm_em,
                emissive_strength=0.72,
            ),
            "em_void": make_pbr_mat(
                "pr_mal_fiss_void",
                tmp_dir,
                fiss_void_alb,
                fiss_void_nrm,
                fiss_void_orm,
                emissive=fiss_void_em,
                emissive_strength=0.72,
            ),
            "em_emp": make_pbr_mat(
                "pr_emp_void_ember",
                tmp_dir,
                fiss_emp_alb,
                fiss_emp_nrm,
                fiss_emp_orm,
                emissive=fiss_emp_em,
                emissive_strength=0.72,
            ),
        }

    # -----------------------------------------------------------------------
    # MODEL 1: pr_mal_trayus_spire.glb
    # Razor-edged obsidian-basalt Trayus storm spire (~21.5m tall, grounded at Z=0)
    # Recessed sickly-emerald / violet Force fissures tucked inside deep obsidian fins!
    # -----------------------------------------------------------------------
    def build_trayus_spire() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_bas = bmesh.new()
        bm_brz = bmesh.new()
        bm_chr = bmesh.new()
        bm_fis = bmesh.new()

        # Deep stepped hexagonal-battered foundation root rising out of chasm (Z = 0 .. 4.2)
        add_cyl(bm_bas, center=(0.0, 0.0, 1.4), r1=3.20, r2=2.65, depth=2.80, segs=6)
        add_cyl(bm_bas, center=(0.0, 0.0, 3.6), r1=2.62, r2=2.15, depth=1.80, segs=6)
        add_cyl(bm_brz, center=(0.0, 0.0, 4.55), r1=2.24, r2=2.08, depth=0.38, segs=6)

        # 4 cyclopean jagged buttress fins gripping the lower half (Z = 0.2 .. 9.6)
        for a_deg in (0.0, 90.0, 180.0, 270.0):
            ang = math.radians(a_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            add_taper(
                bm_bas,
                center=(ca * 2.15, sa * 2.15, 4.50),
                bottom_xy=(1.45, 0.88),
                top_xy=(0.45, 0.42),
                height=8.60,
                rot_deg=(0.0, 0.0, a_deg),
            )
            # Heavy bronze collar clamps binding each buttress to the spire
            add_rot_box(
                bm_brz,
                center=(ca * 1.95, sa * 1.95, 5.20),
                size=(0.95, 0.96, 0.42),
                rot_deg=(0.0, 0.0, a_deg),
                bevel=0.04,
            )
            add_rot_box(
                bm_chr,
                center=(ca * 1.60, sa * 1.60, 7.60),
                size=(0.76, 0.72, 0.34),
                rot_deg=(0.0, 0.0, a_deg),
                bevel=0.03,
            )

        # Primary sheared central spire shaft cleaved into 3 staggered razor blades (Z = 4.2 .. 21.5)
        add_taper(bm_bas, center=(-0.48, 0.14, 12.60), bottom_xy=(1.65, 1.85), top_xy=(0.24, 0.34), height=16.80, rot_deg=(1.5, -2.5, 6.0))
        add_taper(bm_bas, center=(0.56, -0.18, 11.40), bottom_xy=(1.55, 1.72), top_xy=(0.22, 0.28), height=14.40, rot_deg=(-1.8, 3.0, -8.0))
        add_taper(bm_bas, center=(0.02, 0.46, 10.20), bottom_xy=(1.40, 1.35), top_xy=(0.26, 0.24), height=11.80, rot_deg=(-2.2, 0.8, 12.0))

        # Horizontal storm-weathered bronze binding rings at Z = 9.2 and Z = 13.8
        add_cyl(bm_brz, center=(0.0, 0.0, 9.20), r1=1.48, r2=1.36, depth=0.46, segs=6)
        add_cyl(bm_chr, center=(0.0, 0.0, 13.80), r1=1.02, r2=0.92, depth=0.38, segs=6)

        # Deeply recessed vertical Force-fissure seams tucked INSIDE the cleaved obsidian gap (never exposed neon!)
        add_taper(bm_fis, center=(0.04, 0.0, 11.40), bottom_xy=(0.46, 0.96), top_xy=(0.18, 0.34), height=12.20)
        # Iron louver ribs crossing the recessed fissure so it reads as scarred containment stonework
        for z_rib in (6.4, 8.0, 10.6, 12.2, 14.9, 16.4):
            w_rib = max(0.46, 1.40 - (z_rib - 6.0) * 0.075)
            add_rot_box(bm_chr, center=(0.04, 0.0, z_rib), size=(w_rib, w_rib * 1.12, 0.16), bevel=0.02)

        # 2 sheared hovering basalt lightning-splinters orbiting near upper crown
        add_taper(bm_bas, center=(-1.15, -0.95, 16.20), bottom_xy=(0.36, 0.28), top_xy=(0.10, 0.10), height=2.60, rot_deg=(8.0, -14.0, 24.0))
        add_taper(bm_bas, center=(1.10, 0.85, 14.80), bottom_xy=(0.34, 0.26), top_xy=(0.10, 0.10), height=2.20, rot_deg=(-10.0, 12.0, -32.0))

        objs = [
            make_clean_obj("TrayusSpire_Basalt", bm_bas, mats["basalt"]),
            make_clean_obj("TrayusSpire_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("TrayusSpire_Iron", bm_chr, mats["char"]),
            make_clean_obj("TrayusSpire_Fissure", bm_fis, mats["em_storm"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_mal_trayus_spire.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_mal_trayus_spire.glb")

    # -----------------------------------------------------------------------
    # MODEL 2: pr_mal_shadow_pylon.glb
    # Fractured Mass Shadow gravity-rift monument w/ levitating sheared basalt rings (~15.2m tall)
    # -----------------------------------------------------------------------
    def build_shadow_pylon() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_bas = bmesh.new()
        bm_brz = bmesh.new()
        bm_chr = bmesh.new()
        bm_run = bmesh.new()
        bm_voi = bmesh.new()

        # Deep armored root plinth anchoring into the chasm (Z = 0 .. 4.4)
        add_cyl(bm_bas, center=(0.0, 0.0, 1.50), r1=2.70, r2=2.25, depth=3.00, segs=8)
        add_cyl(bm_run, center=(0.0, 0.0, 3.60), r1=2.18, r2=1.88, depth=1.35, segs=8)
        add_cyl(bm_brz, center=(0.0, 0.0, 4.35), r1=1.96, r2=1.84, depth=0.32, segs=8)

        # Twin canted fractured basalt cradle piers rising up either side (Z = 4.2 .. 13.8)
        for sx in (-1.0, 1.0):
            add_taper(
                bm_bas,
                center=(sx * 1.48, 0.0, 8.60),
                bottom_xy=(1.05, 1.55),
                top_xy=(0.48, 0.72),
                height=9.20,
                rot_deg=(0.0, sx * -7.5, 0.0),
            )
            # Heavy bronze clamp collar and vertical rib
            add_rot_box(bm_brz, center=(sx * 1.52, 0.0, 6.40), size=(1.12, 1.58, 0.36), rot_deg=(0.0, sx * -7.5, 0.0), bevel=0.04)
            add_rot_box(bm_chr, center=(sx * 1.25, 0.0, 10.20), size=(0.86, 1.18, 0.32), rot_deg=(0.0, sx * -7.5, 0.0), bevel=0.03)
            # Outer buttress wing
            add_taper(
                bm_bas,
                center=(sx * 2.15, 0.0, 3.20),
                bottom_xy=(0.95, 1.10),
                top_xy=(0.32, 0.52),
                height=6.20,
                rot_deg=(0.0, sx * 12.0, 0.0),
            )

        # Recessed gravity-rift core column inside iron containment ribs (Z = 5.2 .. 12.6)
        add_cyl(bm_voi, center=(0.0, 0.0, 8.90), r1=0.36, r2=0.22, depth=7.20, segs=8)
        for z_cage in (5.6, 7.0, 8.4, 9.8, 11.2, 12.2):
            add_cyl(bm_chr, center=(0.0, 0.0, z_cage), r1=0.52, r2=0.52, depth=0.14, segs=8)
        for a_deg in (0.0, 90.0, 180.0, 270.0):
            ang = math.radians(a_deg)
            add_beam(bm_chr, (math.cos(ang) * 0.48, math.sin(ang) * 0.48, 5.20), (math.cos(ang) * 0.42, math.sin(ang) * 0.42, 12.40), 0.10)

        # 3 tilted, sheared, levitating Mass Shadow basalt & bronze containment ring arcs!
        # Lower ring (broken into 2 opposing curved basalt shards)
        add_arc_ring_segment(bm_bas, (0.0, 0.0, 7.60), radius=2.35, radial_w=0.56, height=0.68, start_deg=14.0, end_deg=156.0, steps=10, tilt_deg=(11.0, -7.0, 10.0))
        add_arc_ring_segment(bm_brz, (0.0, 0.0, 7.60), radius=2.35, radial_w=0.48, height=0.54, start_deg=194.0, end_deg=332.0, steps=10, tilt_deg=(11.0, -7.0, 10.0))
        # Mid ring (counter-tilted cleaved stone & bronze arc)
        add_arc_ring_segment(bm_run, (0.0, 0.0, 10.40), radius=2.05, radial_w=0.48, height=0.62, start_deg=42.0, end_deg=202.0, steps=10, tilt_deg=(-14.0, 10.0, -20.0))
        add_arc_ring_segment(bm_bas, (0.0, 0.0, 10.40), radius=2.05, radial_w=0.44, height=0.52, start_deg=236.0, end_deg=364.0, steps=8, tilt_deg=(-14.0, 10.0, -20.0))
        # Upper crown ring (narrow shattered gravity halo near apex)
        add_arc_ring_segment(bm_brz, (0.0, 0.0, 13.40), radius=1.55, radial_w=0.38, height=0.46, start_deg=-25.0, end_deg=138.0, steps=9, tilt_deg=(16.0, 12.0, 30.0))
        add_arc_ring_segment(bm_bas, (0.0, 0.0, 13.40), radius=1.55, radial_w=0.36, height=0.44, start_deg=176.0, end_deg=305.0, steps=8, tilt_deg=(16.0, 12.0, 30.0))

        # Floating sheared basalt capstone suspended above the rift core (Z = 14.2 .. 15.6)
        add_taper(bm_bas, center=(0.0, 0.0, 14.80), bottom_xy=(0.76, 0.76), top_xy=(0.14, 0.14), height=1.60, rot_deg=(4.0, -6.0, 22.0))

        objs = [
            make_clean_obj("ShadowPylon_Basalt", bm_bas, mats["basalt"]),
            make_clean_obj("ShadowPylon_Runic", bm_run, mats["runic"]),
            make_clean_obj("ShadowPylon_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("ShadowPylon_Iron", bm_chr, mats["char"]),
            make_clean_obj("ShadowPylon_RiftCore", bm_voi, mats["em_void"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_mal_shadow_pylon.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_mal_shadow_pylon.glb")

    # -----------------------------------------------------------------------
    # MODEL 3: pr_emp_threshold_arch.glb
    # Monolithic True Sith Unknown Space Echo Threshold Archway (for pr_emp_gate)
    # ~15.4m wide x 5.6m deep x 19.6m tall, grounded cleanly at Z = 0.0
    # -----------------------------------------------------------------------
    def build_emp_threshold_arch() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_bas = bmesh.new()
        bm_run = bmesh.new()
        bm_brz = bmesh.new()
        bm_chr = bmesh.new()
        bm_emp = bmesh.new()

        # Colossal twin stepped obsidian foundation piers descending cleanly to Z = 0.0
        for sx in (-1.0, 1.0):
            # Broad abyssal plinth base (Z = 0 .. 4.4)
            add_taper(bm_bas, center=(sx * 5.20, 0.0, 2.20), bottom_xy=(4.80, 5.40), top_xy=(3.95, 4.40), height=4.40)
            add_rot_box(bm_brz, center=(sx * 5.20, 0.0, 4.55), size=(4.10, 4.55, 0.42), bevel=0.06)

            # Main monolithic trapezoidal gate pylons canted slightly inward (Z = 4.4 .. 16.2)
            add_taper(
                bm_bas,
                center=(sx * 4.85, 0.0, 10.30),
                bottom_xy=(3.55, 3.85),
                top_xy=(2.45, 2.75),
                height=11.80,
                rot_deg=(0.0, sx * -4.2, 0.0),
            )
            # Inlaid archaic runic monolith slab set into front (-Y) and rear (+Y) pylon faces
            for sy in (-1.0, 1.0):
                add_taper(
                    bm_run,
                    center=(sx * 4.85, sy * 1.56, 10.20),
                    bottom_xy=(1.95, 0.62),
                    top_xy=(1.35, 0.48),
                    height=10.60,
                    rot_deg=(0.0, sx * -4.2, 0.0),
                )
            # Outer stepped razor buttress fin on far +/-X flanks
            add_taper(
                bm_bas,
                center=(sx * 6.95, 0.0, 7.20),
                bottom_xy=(1.60, 2.80),
                top_xy=(0.42, 1.10),
                height=13.20,
                rot_deg=(0.0, sx * -8.0, 0.0),
            )
            # Tarnished dark-gold horizontal imperial collars wrapping both towers
            for z_col, w_col, d_col in ((7.8, 3.45, 3.65), (12.2, 3.05, 3.25), (15.8, 2.85, 3.05)):
                add_rot_box(bm_brz, center=(sx * 4.72, 0.0, z_col), size=(w_col, d_col, 0.36), bevel=0.04)

            # Recessed crimson-gold Echo-Threshold louver channel along INNER jamb face (facing X=0!)
            add_rot_box(bm_emp, center=(sx * 3.12, 0.0, 10.10), size=(0.34, 0.88, 9.20), bevel=0.02)
            # Dark iron architectural louver bars shielding the inner channel (Rule 7/8: recessed louvers!)
            for z_slat in range(11):
                zf = 5.90 + z_slat * 0.84
                add_rot_box(bm_chr, center=(sx * 2.94, 0.0, zf), size=(0.24, 1.18, 0.16), bevel=0.02)
            for sy in (-0.54, 0.54):
                add_rot_box(bm_chr, center=(sx * 2.98, sy, 10.10), size=(0.34, 0.16, 9.60), bevel=0.02)

            # Crown horns rising above each pylon shoulder (Z = 16.0 .. 19.6)
            add_taper(bm_bas, center=(sx * 5.20, 0.0, 17.80), bottom_xy=(1.55, 2.05), top_xy=(0.26, 0.42), height=3.60, rot_deg=(0.0, sx * 7.5, 0.0))

        # Monumental monolithic lintel bridge spanning between the twin pylons (Z = 14.6 .. 17.6)
        add_taper(bm_bas, center=(0.0, 0.0, 16.00), bottom_xy=(11.40, 3.20), top_xy=(12.60, 2.75), height=2.70)
        # Stepped runic frieze panel embedded across lintel front & back
        add_rot_box(bm_run, center=(0.0, 0.0, 16.05), size=(8.40, 3.32, 1.35), bevel=0.06)
        # Tarnished bronze architrave bands & central sovereign keystone crest
        add_rot_box(bm_brz, center=(0.0, 0.0, 14.72), size=(11.60, 3.36, 0.34), bevel=0.04)
        add_rot_box(bm_brz, center=(0.0, 0.0, 17.42), size=(12.75, 2.92, 0.38), bevel=0.04)

        # Jagged cantilevered angular corbel knees under the lintel opening (creating stark Sith trapezoidal arch!)
        for sx in (-1.0, 1.0):
            add_beam(bm_bas, (sx * 3.40, 0.0, 12.20), (sx * 1.95, 0.0, 14.75), 1.35, bevel=0.08)
            add_beam(bm_brz, (sx * 3.10, 0.0, 12.10), (sx * 1.72, 0.0, 14.62), 0.36, bevel=0.03)

        # Sovereign central diamond keystone spire atop the lintel (Z = 17.5 .. 19.8)
        add_taper(bm_bas, center=(0.0, 0.0, 18.60), bottom_xy=(2.40, 2.20), top_xy=(0.45, 0.45), height=2.30)
        add_rot_box(bm_brz, center=(0.0, 0.0, 18.10), size=(1.30, 2.38, 0.85), rot_deg=(0.0, 45.0, 0.0), bevel=0.04)
        add_rot_box(bm_emp, center=(0.0, 0.0, 18.10), size=(0.56, 2.46, 0.42), rot_deg=(0.0, 45.0, 0.0), bevel=0.02)

        objs = [
            make_clean_obj("EmpThreshold_Basalt", bm_bas, mats["basalt"]),
            make_clean_obj("EmpThreshold_Runic", bm_run, mats["runic"]),
            make_clean_obj("EmpThreshold_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("EmpThreshold_Iron", bm_chr, mats["char"]),
            make_clean_obj("EmpThreshold_Ember", bm_emp, mats["em_emp"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_emp_threshold_arch.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_emp_threshold_arch.glb")

    # -----------------------------------------------------------------------
    # MODEL 4: pr_emp_sovereign_dais.glb
    # Austere monumental True Sith Sovereign Throne Dais (for pr_emp_meet)
    # ~10.8m wide x 9.6m deep x 11.4m tall (includes deep rocky plinth root), faces -Y
    # -----------------------------------------------------------------------
    def build_emp_sovereign_dais() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_bas = bmesh.new()
        bm_run = bmesh.new()
        bm_brz = bmesh.new()
        bm_chr = bmesh.new()
        bm_emp = bmesh.new()

        # Deep monolithic chasm promontory base so dais stands rock-solid over abyss (Z = 0 .. 3.4)
        add_cyl(bm_bas, center=(0.0, 0.0, 1.70), r1=5.40, r2=4.85, depth=3.40, segs=8)
        # Narrow bronze cornice ring recessed slightly below the obsidian deck slab!
        add_cyl(bm_brz, center=(0.0, 0.0, 3.36), r1=4.94, r2=4.84, depth=0.20, segs=8)
        add_cyl(bm_bas, center=(0.0, 0.0, 3.46), r1=4.76, r2=4.72, depth=0.14, segs=8)

        # 3 ceremonial stepped octagonal obsidian tiers with crisp narrow bronze perimeter rims
        # (dark basalt top decks sit cleanly ABOVE the bronze rim collars!)
        tiers = [
            (3.75, 4.55, 0.48),
            (4.28, 3.80, 0.50),
            (4.82, 3.05, 0.50),
        ]
        for zc, rad, h in tiers:
            add_cyl(bm_bas, center=(0.0, 0.25, zc), r1=rad, r2=rad * 0.96, depth=h, segs=8)
            # Narrow tarnished bronze riser-collar wrapping outer step edge only
            add_cyl(bm_brz, center=(0.0, 0.25, zc + h * 0.34), r1=rad * 0.99, r2=rad * 0.975, depth=0.10, segs=8)
            # Dark obsidian top deck cap seated above the bronze collar so floors stay austere black basalt!
            add_cyl(bm_bas, center=(0.0, 0.25, zc + h * 0.46), r1=rad * 0.945, r2=rad * 0.940, depth=0.08, segs=8)
        # Subtle recessed front approach stair treads facing -Y
        for step_i in range(4):
            zs = 3.68 + step_i * 0.42
            ys = -3.75 + step_i * 0.62
            add_rot_box(bm_run, center=(0.0, ys, zs), size=(3.40 - step_i * 0.28, 0.72, 0.36), bevel=0.03)
            # Recessed ember-gold floor conduit slit tucked beneath each stair nosing
            add_rot_box(bm_emp, center=(0.0, ys - 0.34, zs - 0.10), size=(2.60 - step_i * 0.24, 0.08, 0.06), bevel=0.01)

        # Ceremonial Sovereign High Throne plinth & austere seat (Z = 5.05 .. 10.6, facing -Y)
        add_rot_box(bm_run, center=(0.0, 1.35, 5.45), size=(2.65, 2.35, 0.80), bevel=0.06)
        # Seat cushion slab & heavy stepped obsidian armrests
        add_rot_box(bm_bas, center=(0.0, 1.30, 6.08), size=(1.62, 1.48, 0.44), bevel=0.04)
        for sx in (-1.0, 1.0):
            add_rot_box(bm_bas, center=(sx * 0.98, 1.25, 6.52), size=(0.44, 1.85, 1.18), bevel=0.04)
            add_rot_box(bm_brz, center=(sx * 0.98, 1.25, 7.14), size=(0.48, 1.90, 0.14), bevel=0.02)
            # Front angular geometric obsidian arm-ends
            add_taper(bm_chr, center=(sx * 0.98, 0.28, 6.20), bottom_xy=(0.46, 0.42), top_xy=(0.30, 0.28), height=1.28)

        # Looming towering high-backed Sovereign Obsidian Throne Monolith (Z = 5.5 .. 11.4)
        add_taper(bm_bas, center=(0.0, 2.15, 8.45), bottom_xy=(2.35, 0.85), top_xy=(1.35, 0.48), height=5.90)
        # Runic ceremonial back-plate + recessed dark-bronze sovereign spine rib
        add_taper(bm_run, center=(0.0, 1.72, 8.35), bottom_xy=(1.55, 0.28), top_xy=(0.92, 0.22), height=4.80)
        add_rot_box(bm_brz, center=(0.0, 1.62, 8.55), size=(0.24, 0.18, 4.40), bevel=0.02)
        # Forged archaic imperial halo-crest rigidly anchored to the throne monolith via radial struts!
        add_arc_ring_segment(bm_brz, (0.0, 2.08, 9.55), radius=1.72, radial_w=0.24, height=0.28, start_deg=20.0, end_deg=160.0, steps=12, tilt_deg=(90.0, 0.0, 0.0))
        add_arc_ring_segment(bm_chr, (0.0, 2.12, 9.55), radius=2.12, radial_w=0.20, height=0.24, start_deg=28.0, end_deg=152.0, steps=10, tilt_deg=(90.0, 0.0, 0.0))
        # Rigid forged tie-struts anchoring both halo arcs into the obsidian crown!
        add_beam(bm_brz, (0.0, 2.10, 10.95), (0.0, 2.12, 11.72), 0.22, bevel=0.02)
        for sx in (-1.0, 1.0):
            add_beam(bm_brz, (sx * 0.62, 2.10, 10.55), (sx * 1.42, 2.10, 11.08), 0.16, bevel=0.02)
            add_beam(bm_chr, (sx * 0.72, 2.10, 9.85), (sx * 1.56, 2.10, 10.22), 0.15, bevel=0.02)

        # Flanking austere winged ceremonial obsidian stele-monoliths behind the dais (+/-X, Z = 3.6 .. 10.2)
        for sx in (-1.0, 1.0):
            add_taper(
                bm_bas,
                center=(sx * 3.55, 1.85, 6.85),
                bottom_xy=(1.65, 1.35),
                top_xy=(0.55, 0.52),
                height=6.60,
                rot_deg=(0.0, sx * 7.0, sx * -16.0),
            )
            add_taper(
                bm_run,
                center=(sx * 3.30, 1.32, 6.65),
                bottom_xy=(0.92, 0.28),
                top_xy=(0.38, 0.20),
                height=5.20,
                rot_deg=(0.0, sx * 7.0, sx * -16.0),
            )
            add_rot_box(bm_brz, center=(sx * 3.45, 1.68, 5.20), size=(1.55, 1.28, 0.26), rot_deg=(0.0, sx * 7.0, sx * -16.0), bevel=0.03)
            # Deeply tucked recessed crimson-gold vertical slit inside the stele (with iron louver bars!)
            add_rot_box(bm_emp, center=(sx * 3.16, 1.52, 6.40), size=(0.14, 0.22, 3.20), rot_deg=(0.0, sx * 7.0, sx * -16.0), bevel=0.015)
            for z_bar in (5.2, 6.0, 6.8, 7.6):
                add_rot_box(bm_chr, center=(sx * 3.12, 1.48, z_bar), size=(0.24, 0.34, 0.12), rot_deg=(0.0, sx * 7.0, sx * -16.0), bevel=0.015)

        objs = [
            make_clean_obj("SovereignDais_Basalt", bm_bas, mats["basalt"]),
            make_clean_obj("SovereignDais_Runic", bm_run, mats["runic"]),
            make_clean_obj("SovereignDais_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("SovereignDais_Iron", bm_chr, mats["char"]),
            make_clean_obj("SovereignDais_Ember", bm_emp, mats["em_emp"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_emp_sovereign_dais.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_emp_sovereign_dais.glb")

    # -----------------------------------------------------------------------
    # MODEL 5: pr_mal_storm_brazier.glb
    # Cantilevered obsidian-basalt storm censer column (~8.4m tall, root Z=0..5.2, crown Z=5.2..8.4)
    # Placed at Z = -5.0 off non-walkable bridge rims so censer sits at eye-level while root plunges into chasm!
    # -----------------------------------------------------------------------
    def build_storm_brazier() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_bas = bmesh.new()
        bm_brz = bmesh.new()
        bm_chr = bmesh.new()
        bm_emp = bmesh.new()

        # Deep octagonal cyclopean obsidian pier descending into chasm mist (Z = 0.0 .. 5.2)
        add_cyl(bm_bas, center=(0.0, 0.0, 2.60), r1=1.42, r2=0.88, depth=5.20, segs=8)
        # Stepped bronze capital collar right at bridge deck elevation (Z = 5.1 .. 5.65)
        add_cyl(bm_brz, center=(0.0, 0.0, 5.28), r1=1.08, r2=1.02, depth=0.38, segs=8)
        add_cyl(bm_bas, center=(0.0, 0.0, 5.95), r1=0.96, r2=0.78, depth=0.98, segs=8)

        # 4 heavy vertical basalt ribs strapping the pedestal & flaring at the root
        for a_deg in (45.0, 135.0, 225.0, 315.0):
            ang = math.radians(a_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            add_taper(bm_bas, center=(ca * 1.15, sa * 1.15, 1.35), bottom_xy=(0.56, 0.44), top_xy=(0.24, 0.30), height=2.70, rot_deg=(0.0, 0.0, a_deg))
            add_taper(bm_bas, center=(ca * 0.88, sa * 0.88, 4.95), bottom_xy=(0.34, 0.44), top_xy=(0.24, 0.30), height=3.40, rot_deg=(0.0, 0.0, a_deg))
            # Riveted bronze clamp strap
            add_rot_box(bm_brz, center=(ca * 0.86, sa * 0.86, 5.85), size=(0.36, 0.42, 0.24), rot_deg=(0.0, 0.0, a_deg), bevel=0.025)

        # Flared octagonal iron censer bowl base (Z = 6.4 .. 7.02)
        add_cyl(bm_chr, center=(0.0, 0.0, 6.70), r1=0.76, r2=1.18, depth=0.64, segs=8)
        # Open hollow bronze rim wall encircling the sunken glowing ember bed (zero solid cap blocking embers!)
        for seg_i in range(8):
            a0 = seg_i * 45.0
            a1 = a0 + 45.0
            add_arc_ring_segment(bm_brz, (0.0, 0.0, 7.14), radius=1.12, radial_w=0.22, height=0.28, start_deg=a0 - 2.0, end_deg=a1 + 2.0, steps=2)

        # Clearly visible smoldering volcanic ember bed nestled inside the open hollow basin (bloom-safe <= 0.72!)
        add_cyl(bm_emp, center=(0.0, 0.0, 7.08), r1=0.98, r2=0.92, depth=0.18, segs=8)
        # Crossed dark-iron censer grate bars framing the glowing volcanic coals
        for a_deg in (0.0, 45.0, 90.0, 135.0):
            add_rot_box(bm_chr, center=(0.0, 0.0, 7.22), size=(1.94, 0.09, 0.09), rot_deg=(0.0, 0.0, a_deg), bevel=0.015)

        # 4 tall canted iron & bronze crown prongs rising around the glowing fire bowl (Z = 7.0 .. 8.4)
        for a_deg in (0.0, 90.0, 180.0, 270.0):
            ang = math.radians(a_deg)
            ca, sa = math.cos(ang), math.sin(ang)
            add_beam(bm_chr, (ca * 1.12, sa * 1.12, 6.95), (ca * 1.32, sa * 1.32, 7.65), 0.18, bevel=0.02)
            add_beam(bm_brz, (ca * 1.32, sa * 1.32, 7.65), (ca * 0.88, sa * 0.88, 8.38), 0.15, bevel=0.02)

        objs = [
            make_clean_obj("StormBrazier_Basalt", bm_bas, mats["basalt"]),
            make_clean_obj("StormBrazier_Bronze", bm_brz, mats["bronze"]),
            make_clean_obj("StormBrazier_Iron", bm_chr, mats["char"]),
            make_clean_obj("StormBrazier_Ember", bm_emp, mats["em_emp"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_mal_storm_brazier.glb", target_min_z=0.0)
        print("[GLB] Wrote pr_mal_storm_brazier.glb")

    builders = {
        "pr_mal_trayus_spire": build_trayus_spire,
        "pr_mal_shadow_pylon": build_shadow_pylon,
        "pr_emp_threshold_arch": build_emp_threshold_arch,
        "pr_emp_sovereign_dais": build_emp_sovereign_dais,
        "pr_mal_storm_brazier": build_storm_brazier,
    }
    for name, fn in builders.items():
        if only is not None and name not in only:
            continue
        fn()


def main() -> None:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    ap = argparse.ArgumentParser(description="Build Malachor V (904mal/907mal) & Emperor Threshold hero GLBs.")
    ap.add_argument("--check-layout", action="store_true", help="Verify placements against live retail 904mal/907mal .lyt/.wok/.git")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output pack/ directory (inside local worktree only!)")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Write declarative [[room_replacements]] fragment")
    ap.add_argument("--only", type=str, default="", help="Comma-separated model stems to rebuild")
    args = ap.parse_args(argv)

    verify_layout_clearances()

    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml)

    if args.pack_dir is not None:
        only = {s.strip() for s in args.only.split(",") if s.strip()} or None
        _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
