#!/usr/bin/env python3
"""
Project Redemption -- Citadel Orbital Off-Grid Modules 099, 118, 132, 063
Clean-Room 3951 BBY Walk-Around 3D PBR Interior Room Builder (V2 Polish)
(Blender 4.5 CPU + NumPy, 100% Clean-Room Procedural, extras.odyssey_z_up = true,
0% inverted UVs, 0 red backfaces, 0 degenerate tris, bloom-safe <= 0.76 sRGB,
Rule 7 honest use-driven wear, 100% pure 7-bit ASCII)

Produces 4 distinct walk-around interior GLBs strictly inside the worktree pack/models/:
  1. pr_cit_mod099.glb -- Module 099: Undercity Salvage & Exchange Black-Market Slip
     Anchor: (-240.0, -160.0, 13.1400), walkable 24m x 22m (X in [-12..+12], Y in [-10..+12]).
  2. pr_cit_mod118.glb -- Module 118: Ithorian Atmospheric Relay Pod
     Anchor: (-240.0, +210.0, 13.1400), walkable 24m x 24m (X in [-12..+12], Y in [-12..+12]).
  3. pr_cit_mod132.glb -- Module 132: TSF Orbital Interdiction Checkpost
     Anchor: (+240.0, +210.0, 13.1400), 2-zone command deck + patrol refuel gantry bay.
  4. pr_cit_mod063.glb -- Module 063: Czerka Bonded Cargo Vault & Black-Budget Lab
     Anchor: (+360.0, -160.0, 13.1400), 2-zone magnetic container vault + stasis lab.

Cutaway QA Support:
  Roof shells, ceiling light bars, and south entrance exterior facades use the uniform prefix
  `Cutaway_` (`Cutaway_Roof`, `Cutaway_RoofTrim`, `Cutaway_RoofLamps`, `Cutaway_SouthWall`) so
  rooms stay 100% watertight by default in-engine while `meshscope --hide "Cutaway_"` reveals
  clean, unobstructed interior cutaway views with zero floating ceiling lamps!

Usage:
  python tools/assets/build_citadel_offgrid_modules.py --check-layout
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_citadel_offgrid_modules.py -- --pack-dir pack --emit-toml tools/assets/citadel_offgrid_modules.toml
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import numpy as np

# ---------------------------------------------------------------------------
# 1. Verified Non-Overlapping Spatial Ground Truth (Synced 1:1 with citadel_offgrid_rooms.rs)
# ---------------------------------------------------------------------------

OFFGRID_Z = 13.1400

ANCHOR_MOD099 = (-240.0, -160.0, OFFGRID_Z)
ANCHOR_MOD118 = (-240.0, +210.0, OFFGRID_Z)
ANCHOR_MOD132 = (+240.0, +210.0, OFFGRID_Z)
ANCHOR_MOD063 = (+360.0, -160.0, OFFGRID_Z)

# Existing retail + custom room world envelopes (x_min, x_max, y_min, y_max)
FORBIDDEN_WORLD_ENVELOPES: list[tuple[str, float, float, float, float]] = [
    ("vanilla_201tel", -190.5, 127.5, -51.5, 89.5),
    ("vanilla_202tel", -43.5, 127.0, -71.0, 38.5),
    ("pr_tsf_wing_202tel", -134.0, -106.0, 66.0, 108.0),
    ("pr_cit_yard_m074", 201.4, 238.6, -154.6, -115.4),
]

ROOM_SPECS: dict[str, dict] = {
    "pr_cit_mod099": {
        "title": "Module 099 -- Undercity Salvage & Exchange Black-Market Slip",
        "anchor": ANCHOR_MOD099,
        "local_bounds": (-13.6, +13.6, -11.4, +13.2),
        "walk_zones": [(-12.0, +12.0, -10.0, +12.0)],
        "targets": [
            ("M099_ENTRY", 0.0, -7.8, 1.30),
            ("M099_EXIT", 0.0, -9.4, 0.70),
            ("M099_NPC_KESS", -4.8, -2.2, 1.50),
            ("M099_TERMINAL", +4.8, -2.2, 1.50),
            ("M099_LAUNCH", 0.0, +1.8, 1.50),
            ("M099_SKIFF_VIEW_W", -7.2, +6.0, 0.90),
            ("M099_SKIFF_VIEW_E", +7.2, +6.0, 0.90),
        ],
        "colliders": [
            [-9.60, -2.40, 1.70, 3.20, 0.0, 0.0, 2.80],
            [-10.20, -7.60, 1.20, 1.40, 0.0, 0.0, 2.30],
            [+9.60, -2.60, 1.70, 3.40, 0.0, 0.0, 2.90],
            [+9.80, -7.80, 1.40, 1.40, 8.0, 0.0, 1.85],
            [0.00, +7.60, 5.80, 3.40, 0.0, 0.0, 3.80],
        ],
        "promenade": [(0.0, float(y)) for y in range(-8, 3)],
    },
    "pr_cit_mod118": {
        "title": "Module 118 -- Ithorian Atmospheric Relay Pod",
        "anchor": ANCHOR_MOD118,
        "local_bounds": (-13.6, +13.6, -13.6, +13.6),
        "walk_zones": [(-12.0, +12.0, -12.0, +12.0)],
        "targets": [
            ("M118_ENTRY", 0.0, -9.2, 1.30),
            ("M118_EXIT", 0.0, -11.2, 0.70),
            ("M118_NPC_MOOMO", -3.8, -3.6, 1.50),
            ("M118_TERMINAL", 0.0, -1.6, 1.40),
            ("M118_LAUNCH", +3.8, -3.6, 1.50),
            ("M118_GLOBE_WEST", -5.2, +3.0, 1.20),
            ("M118_GLOBE_EAST", +5.2, +3.0, 1.20),
            ("M118_NADIR_VIEW", 0.0, +8.4, 1.20),
        ],
        "colliders": [
            [0.00, +3.00, 2.45, 2.45, 0.0, 0.0, 4.40],
            [-9.40, -5.80, 1.55, 1.55, 0.0, 0.0, 4.60],
            [-9.40, +0.40, 1.55, 1.55, 0.0, 0.0, 4.60],
            [-9.40, +6.60, 1.55, 1.55, 0.0, 0.0, 4.60],
            [+9.40, -5.80, 1.55, 1.55, 0.0, 0.0, 4.60],
            [+9.40, +0.40, 1.55, 1.55, 0.0, 0.0, 4.60],
            [+9.40, +6.60, 1.55, 1.55, 0.0, 0.0, 4.60],
            [-4.60, +9.80, 1.35, 1.15, 0.0, 0.0, 3.60],
            [+4.60, +9.80, 1.35, 1.15, 0.0, 0.0, 3.60],
        ],
        "promenade": [(0.0, float(y)) for y in range(-10, -1)]
        + [(-5.0, float(y)) for y in range(-4, 8)]
        + [(+5.0, float(y)) for y in range(-4, 8)],
    },
    "pr_cit_mod132": {
        "title": "Module 132 -- TSF Orbital Interdiction Checkpost",
        "anchor": ANCHOR_MOD132,
        "local_bounds": (-14.4, +14.4, -13.4, +15.2),
        "walk_zones": [(-11.0, +11.0, -12.0, +2.0), (-13.0, +13.0, +2.0, +14.0)],
        "targets": [
            ("M132_ENTRY", 0.0, -9.4, 1.30),
            ("M132_EXIT", 0.0, -11.3, 0.70),
            ("M132_NPC_HALD", -4.4, -4.6, 1.50),
            ("M132_TERMINAL", +4.4, -4.6, 1.50),
            ("M132_LAUNCH", 0.0, +4.4, 1.50),
            ("M132_GANTRY_CTR", 0.0, +9.0, 1.50),
        ],
        "colliders": [
            [0.00, -4.40, 2.15, 2.15, 0.0, 0.0, 2.60],
            [-9.20, -5.20, 1.35, 3.60, 0.0, 0.0, 2.40],
            [+9.20, -5.20, 1.35, 3.60, 0.0, 0.0, 2.40],
            [-8.80, +2.00, 2.20, 0.65, 0.0, 0.0, 5.00],
            [+8.80, +2.00, 2.20, 0.65, 0.0, 0.0, 5.00],
            [-10.20, +8.60, 2.20, 4.20, 0.0, 0.0, 3.80],
            [+10.20, +8.60, 2.20, 4.20, 0.0, 0.0, 3.80],
        ],
        "promenade": [(-4.2, float(y)) for y in range(-9, 12)]
        + [(+4.2, float(y)) for y in range(-9, 12)]
        + [(0.0, float(y)) for y in range(2, 12)],
    },
    "pr_cit_mod063": {
        "title": "Module 063 -- Czerka Bonded Cargo Vault & Black-Budget Lab",
        "anchor": ANCHOR_MOD063,
        "local_bounds": (-13.6, +13.6, -13.4, +15.4),
        "walk_zones": [(-12.0, +12.0, -12.0, +2.0), (-10.0, +10.0, +2.0, +14.0)],
        "targets": [
            ("M063_ENTRY", 0.0, -9.4, 1.30),
            ("M063_EXIT", 0.0, -11.3, 0.70),
            ("M063_NPC_SOL", -4.2, -3.2, 1.50),
            ("M063_LAUNCH", +4.2, -3.2, 1.50),
            ("M063_TERMINAL", 0.0, +9.2, 1.50),
            ("M063_LAB_ARCH", 0.0, +2.0, 1.50),
        ],
        "colliders": [
            [-9.40, -7.60, 1.80, 2.40, 0.0, 0.0, 4.20],
            [+9.40, -7.60, 1.80, 2.40, 0.0, 0.0, 4.20],
            [-9.40, -1.80, 1.80, 2.40, 0.0, 0.0, 4.20],
            [+9.40, -1.80, 1.80, 2.40, 0.0, 0.0, 4.20],
            [-8.20, +2.00, 3.20, 0.65, 0.0, 0.0, 5.60],
            [+8.20, +2.00, 3.20, 0.65, 0.0, 0.0, 5.60],
            [-6.80, +6.20, 1.55, 1.55, 0.0, 0.0, 4.60],
            [+6.80, +6.20, 1.55, 1.55, 0.0, 0.0, 4.60],
            [-6.80, +10.60, 1.55, 1.55, 0.0, 0.0, 4.60],
            [+6.80, +10.60, 1.55, 1.55, 0.0, 0.0, 4.60],
            [0.00, +12.80, 4.00, 0.85, 0.0, 0.0, 3.20],
        ],
        "promenade": [(0.0, float(y)) for y in range(-9, 11)],
    },
}


def _dist_point_to_obb(
    px: float, py: float, cx: float, cy: float, hx: float, hy: float, yaw_deg: float
) -> float:
    ang = math.radians(-yaw_deg)
    dx, dy = px - cx, py - cy
    lx = dx * math.cos(ang) - dy * math.sin(ang)
    ly = dx * math.sin(ang) + dy * math.cos(ang)
    qx = max(abs(lx) - hx, 0.0)
    qy = max(abs(ly) - hy, 0.0)
    return math.hypot(qx, qy)


def _envelope_gap(
    a: tuple[float, float, float, float], b: tuple[float, float, float, float]
) -> float:
    dx = max(b[0] - a[1], a[0] - b[1], 0.0)
    dy = max(b[2] - a[3], a[2] - b[3], 0.0)
    return math.hypot(dx, dy)


def _point_in_walk_zones(px: float, py: float, zones: list[tuple[float, float, float, float]]) -> bool:
    return any(x0 <= px <= x1 and y0 <= py <= y1 for (x0, x1, y0, y1) in zones)


def verify_layout_clearances() -> None:
    """Mathematically verifies >= 95 m separation from vanilla 201tel/202tel/pr_tsf_wing/pr_cit_yard
    and >= 100 m pairwise between all 4 off-grid rooms, plus full interior collider clearances."""
    world_envs: dict[str, tuple[float, float, float, float]] = {}
    for key, spec in ROOM_SPECS.items():
        ax, ay, _ = spec["anchor"]
        lx0, lx1, ly0, ly1 = spec["local_bounds"]
        env = (ax + lx0, ax + lx1, ay + ly0, ay + ly1)
        world_envs[key] = env

        for fname, fx0, fx1, fy0, fy1 in FORBIDDEN_WORLD_ENVELOPES:
            gap = _envelope_gap(env, (fx0, fx1, fy0, fy1))
            assert gap >= 95.0, f"[{key}] overlaps or crowds {fname}! gap={gap:.2f}m < 95.0m"

        for tname, tx, ty, min_r in spec["targets"]:
            assert _point_in_walk_zones(tx, ty, spec["walk_zones"]), (
                f"[{key}] Target {tname} ({tx},{ty}) lies outside walkable zones!"
            )
            for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(spec["colliders"]):
                d = _dist_point_to_obb(tx, ty, cx, cy, hx, hy, yaw_deg)
                assert d >= min_r, (
                    f"[{key}] Collider #{idx} ({cx},{cy}) crowds {tname} ({tx},{ty}): {d:.2f}m < {min_r:.2f}m"
                )

        for px, py in spec["promenade"]:
            assert _point_in_walk_zones(px, py, spec["walk_zones"]), (
                f"[{key}] Promenade sample ({px},{py}) outside walkable zone!"
            )
            for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(spec["colliders"]):
                d = _dist_point_to_obb(px, py, cx, cy, hx, hy, yaw_deg)
                assert d >= 1.40, (
                    f"[{key}] Promenade blocked at ({px:.1f},{py:.1f}) by collider #{idx}: {d:.2f}m"
                )

    keys = list(world_envs.keys())
    for i in range(len(keys)):
        for j in range(i + 1, len(keys)):
            gap = _envelope_gap(world_envs[keys[i]], world_envs[keys[j]])
            assert gap >= 100.0, f"[{keys[i]}] vs [{keys[j]}] too close: {gap:.2f}m < 100.0m"

    print(
        "[LAYOUT PASS] All 4 off-grid rooms verified >=95m clear of 201tel/202tel/pr_tsf_wing/pr_cit_yard "
        "and >=100m pairwise; every collider, NPC, console, and walkway cleared."
    )


def emit_env_models_toml(out_path: Path) -> None:
    """Emits a clean pure-ASCII declarative env_models.toml fragment for all 4 off-grid modules."""
    lines = [
        "# Auto-generated by tools/assets/build_citadel_offgrid_modules.py",
        "# Clean-room 3951 BBY walk-around room GLBs for Citadel Orbital Modules 099, 118, 132, 063",
        "# World anchors synced 1:1 with engine/sim/src/citadel_offgrid_rooms.rs (Z = 13.1400):",
        f"#   pr_cit_mod099 = [{ANCHOR_MOD099[0]:.1f}, {ANCHOR_MOD099[1]:.1f}, {ANCHOR_MOD099[2]:.4f}]  (Undercity Salvage & Exchange Slip)",
        f"#   pr_cit_mod118 = [{ANCHOR_MOD118[0]:.1f}, {ANCHOR_MOD118[1]:.1f}, {ANCHOR_MOD118[2]:.4f}]  (Ithorian Atmospheric Relay Pod)",
        f"#   pr_cit_mod132 = [{ANCHOR_MOD132[0]:.1f}, {ANCHOR_MOD132[1]:.1f}, {ANCHOR_MOD132[2]:.4f}]  (TSF Orbital Interdiction Checkpost)",
        f"#   pr_cit_mod063 = [{ANCHOR_MOD063[0]:.1f}, {ANCHOR_MOD063[1]:.1f}, {ANCHOR_MOD063[2]:.4f}]  (Czerka Bonded Cargo Vault & Lab)",
        "",
        "[models]",
        'pr_cit_mod099 = "models/pr_cit_mod099.glb"',
        'pr_cit_mod118 = "models/pr_cit_mod118.glb"',
        'pr_cit_mod132 = "models/pr_cit_mod132.glb"',
        'pr_cit_mod063 = "models/pr_cit_mod063.glb"',
        "",
    ]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {out_path}")


# ---------------------------------------------------------------------------
# 2. Clean-Room Blender 4.5 + NumPy Procedural PBR Builders (V2 Polish)
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix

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
            "6": [((0.80, 0.86), (0.20, 0.86)), ((0.20, 0.86), (0.20, 0.14)), ((0.20, 0.14), (0.80, 0.14)), ((0.80, 0.14), (0.80, 0.52)), ((0.80, 0.52), (0.20, 0.52))],
            "8": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.80, 0.14), (0.20, 0.14)), ((0.20, 0.14), (0.20, 0.86)), ((0.20, 0.50), (0.80, 0.50))],
            "9": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.20, 0.86), (0.20, 0.48)), ((0.20, 0.48), (0.80, 0.48)), ((0.24, 0.14), (0.80, 0.14))],
        }
    )

    def render_text(
        h: int, w: int, text: str, x0: float, x1: float, y0: float, y1: float, stroke: float = 0.009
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
        """Verifies every closed connected shell has positive signed volume (zero inward/red backfaces)."""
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
            # Compute signed 6x tetrahedral volume of this connected island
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
        uv_scale: float = 0.18,
    ) -> None:
        max_b = max(0.002, min(size) * 0.28)
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=min(bevel, max_b),
            segs=1,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_screen_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        """Creates a flat display/sign panel whose local faces map cleanly to [0..1] x [0..1] UVs."""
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
                    v_c = (lz / max(sz_d, 1e-4)) + 0.5
                    if f.normal.y > 0.0:
                        u = 1.0 - u
                elif ax >= az:
                    u = (ly / max(sy, 1e-4)) + 0.5
                    v_c = (lz / max(sz_d, 1e-4)) + 0.5
                    if f.normal.x < 0.0:
                        u = 1.0 - u
                else:
                    u = (lx / max(sx, 1e-4)) + 0.5
                    v_c = (ly / max(sy, 1e-4)) + 0.5
                loop[uv_layer].uv = (u, v_c)
        for v in new_verts:
            v.co = xf @ v.co

    def add_rot_cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        r1: float,
        r2: float,
        depth: float,
        segs: int = 20,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.35,
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=r1,
            r2=r2,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            cyl_uv=False,
            uv_scale=uv_scale,
        )

    def add_sphere(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        radius: float,
        segs: int = 16,
        rings: int = 10,
        uv_scale: float = 0.55,
        spherical_uv: bool = False,
    ) -> None:
        res = bmesh.ops.create_uvsphere(
            bm,
            u_segments=segs,
            v_segments=rings,
            radius=radius,
            matrix=Matrix.Translation(center),
        )
        verts = set(res["verts"])
        faces = [f for f in bm.faces if all(v in verts for v in f.verts)]
        if faces:
            bmesh.ops.recalc_face_normals(bm, faces=faces)
            uv_layer = bm.loops.layers.uv.verify()
            cx, cy, cz = center
            for f in faces:
                n = f.normal
                ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
                for loop in f.loops:
                    co = loop.vert.co
                    if spherical_uv:
                        dx, dy, dz = co.x - cx, co.y - cy, co.z - cz
                        u = 0.5 + math.atan2(dy, dx) / math.tau
                        v = 0.5 + math.asin(max(-1.0, min(1.0, dz / max(radius, 1e-4)))) / math.pi
                        loop[uv_layer].uv = (u, v)
                    elif az >= ax and az >= ay:
                        loop[uv_layer].uv = (co.x * uv_scale, co.y * uv_scale)
                    elif ax >= ay:
                        loop[uv_layer].uv = (co.y * uv_scale, co.z * uv_scale)
                    else:
                        loop[uv_layer].uv = (co.x * uv_scale, co.z * uv_scale)

    def add_ring_torus_approx(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        major_r: float,
        tube_r: float,
        segs: int = 24,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        rot_m = Euler(tuple(math.radians(a) for a in rot_deg), "XYZ").to_matrix().to_4x4()
        cx, cy, cz = center
        chord = 2.0 * major_r * math.sin(math.pi / segs) * 1.05
        for i in range(segs):
            a = (i + 0.5) * math.tau / segs
            lx = major_r * math.cos(a)
            ly = major_r * math.sin(a)
            p_world = rot_m @ Matrix.Translation((lx, ly, 0.0)).to_translation()
            seg_rot = (rot_m @ Euler((0.0, 0.0, a + math.pi * 0.5), "XYZ").to_matrix().to_4x4()).to_euler("XYZ")
            add_beveled_box(
                bm,
                center=(cx + p_world.x, cy + p_world.y, cz + p_world.z),
                size=(chord, tube_r * 2.0, tube_r * 2.0),
                bevel=tube_r * 0.32,
                segs=1,
                rot_xyz=(seg_rot.x, seg_rot.y, seg_rot.z),
                uv_scale=0.65,
            )

    def add_arched_rib(
        bm: bmesh.types.BMesh,
        y_pos: float,
        half_span: float,
        spring_z: float,
        crown_z: float,
        thick_x: float,
        thick_y: float,
        segs: int = 10,
    ) -> None:
        for i in range(segs):
            t0 = math.pi * (i / segs)
            t1 = math.pi * ((i + 1) / segs)
            x0, z0 = -half_span * math.cos(t0), spring_z + (crown_z - spring_z) * math.sin(t0)
            x1, z1 = -half_span * math.cos(t1), spring_z + (crown_z - spring_z) * math.sin(t1)
            xm, zm = 0.5 * (x0 + x1), 0.5 * (z0 + z1)
            seg_len = math.hypot(x1 - x0, z1 - z0) * 1.07
            pitch_y = -math.atan2(z1 - z0, x1 - x0)
            add_beveled_box(
                bm,
                center=(xm, y_pos, zm),
                size=(seg_len, thick_y, thick_x),
                bevel=min(thick_x, thick_y) * 0.22,
                segs=1,
                rot_xyz=(0.0, pitch_y, 0.0),
                uv_scale=0.25,
            )

    def make_panel_tex(
        sz: int,
        seed: int,
        base_rgb: tuple[float, float, float],
        seam_freq: float,
        wear_tint: tuple[float, float, float],
        rough_base: float,
        metal_base: float,
        grime_bottom: float = 0.24,
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Monumental 3951 BBY architectural armor bulkhead PBR maps (large plates, beveled seams, rivets, wear)."""
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        br = brushed_noise(sz, sz, seed=seed, horiz=True)
        nf = fbm(sz, sz, seed=seed + 7, octaves=5)
        ng = fbm(sz, sz, seed=seed + 19, octaves=4)

        fx = (xx * seam_freq) % 1.0
        fy = (yy * seam_freq) % 1.0
        seam = ((fx < 0.016) | (fx > 0.984) | (fy < 0.016) | (fy > 0.984)).astype(np.float32)
        sub_seam = ((np.abs(fy - 0.50) < 0.006) & (fx > 0.05) & (fx < 0.95)).astype(np.float32)
        all_seam = np.maximum(seam, sub_seam * 0.65)
        edge_chip = (
            ((fx < 0.040) | (fx > 0.960) | (fy < 0.040) | (fy > 0.960)).astype(np.float32)
            * (1.0 - seam)
            * np.clip((nf - 0.42) * 3.2, 0.0, 1.0)
        )
        rivets = np.zeros((sz, sz), dtype=np.float32)
        for rx in (0.06, 0.50, 0.94):
            for ry in (0.06, 0.94):
                d = np.sqrt((fx - rx) ** 2 + (fy - ry) ** 2)
                rivets = np.maximum(rivets, np.clip(1.0 - d / 0.015, 0.0, 1.0))

        grime = np.clip((grime_bottom - yy) / max(grime_bottom, 0.05), 0.0, 1.0) * (0.35 + 0.65 * ng)
        scuff = np.clip((ng - 0.54) * 2.4, 0.0, 1.0)

        h = np.clip(0.55 + 0.10 * br + 0.06 * nf - 0.38 * all_seam + 0.22 * rivets - 0.07 * scuff, 0.0, 1.0)
        alb = np.stack(
            [
                np.clip(
                    base_rgb[c] * (1.0 - 0.52 * edge_chip)
                    + wear_tint[c] * (0.52 * edge_chip)
                    + (0.06 * br + 0.05 * nf - 0.045)
                    - 0.11 * all_seam
                    - 0.09 * grime
                    - 0.04 * scuff,
                    0.05,
                    0.75,
                )
                for c in range(3)
            ],
            axis=-1,
        )
        orm = np.stack(
            [
                np.clip(0.96 - 0.42 * all_seam - 0.18 * grime, 0.38, 1.0),
                np.clip(rough_base + 0.17 * (1.0 - br) + 0.16 * all_seam + 0.14 * grime - 0.12 * edge_chip, 0.16, 0.92),
                np.clip(metal_base - 0.22 * all_seam - 0.20 * grime + 0.18 * edge_chip, 0.05, 0.94),
            ],
            axis=-1,
        )
        return alb.astype(np.float32), height_to_normal(h, 2.4), orm.astype(np.float32)

    def make_sign_mat(
        name: str,
        tmp_dir: Path,
        label: str,
        bg_rgb: tuple[float, float, float],
        fg_rgb: tuple[float, float, float],
        border_rgb: tuple[float, float, float],
    ) -> bpy.types.Material:
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        nf = fbm(sz, sz, seed=(abs(hash(name)) % 9000) + 101, octaves=4)
        img = np.full((sz, sz, 3), bg_rgb, dtype=np.float32)
        img[::4, :, :] *= 1.18
        img[:12, :, :] = border_rgb
        img[-12:, :, :] = border_rgb
        img[:, :12, :] = border_rgb
        img[:, -12:, :] = border_rgb
        mask = render_text(sz, sz, label, 0.07, 0.93, 0.26, 0.74, stroke=0.009)
        img[mask > 0.35] = fg_rgb
        img = np.clip(img, 0.0, 0.72)
        bezel = np.clip(np.minimum(np.minimum(xx, 1.0 - xx), np.minimum(yy, 1.0 - yy)) / 0.06, 0.0, 1.0)
        scan = 0.5 + 0.5 * np.sin(yy * math.tau * 32.0)
        h_s = np.clip(0.45 + 0.16 * (1.0 - bezel) + 0.12 * mask + 0.08 * scan + 0.08 * nf, 0.0, 1.0)
        orm = np.stack(
            [
                np.clip(0.86 + 0.14 * bezel, 0.65, 1.0),
                np.clip(0.24 + 0.18 * (1.0 - bezel) + 0.12 * nf - 0.08 * mask, 0.14, 0.62),
                np.clip(0.08 + 0.24 * (1.0 - bezel), 0.04, 0.42),
            ],
            axis=-1,
        )
        return make_pbr_mat(
            name,
            tmp_dir,
            img,
            normal=height_to_normal(h_s, 2.6),
            orm=orm,
            emissive=np.clip(img * 0.92, 0.0, 0.72),
            emissive_strength=0.68,
        )

    def make_emissive_field_mat(
        name: str,
        tmp_dir: Path,
        rgb_a: tuple[float, float, float],
        rgb_b: tuple[float, float, float],
        alpha: float = 0.42,
        bands: float = 14.0,
        double_sided: bool = True,
    ) -> bpy.types.Material:
        sz = 256
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        w = 0.5 + 0.5 * np.sin(yy * math.tau * bands + np.sin(xx * math.tau * 3.0) * 0.6)
        w_x = 0.5 + 0.5 * np.sin(xx * math.tau * 8.0 + np.cos(yy * math.tau * 4.0) * 0.5)
        gx = np.abs((xx * 8.0) % 1.0 - 0.5)
        gy = np.abs((yy * 8.0) % 1.0 - 0.5)
        grid = ((gx > 0.46) | (gy > 0.46)).astype(np.float32)
        grid_soft = np.clip((np.maximum(gx, gy) - 0.36) / 0.14, 0.0, 1.0)
        rgb = np.stack(
            [
                np.clip(rgb_a[c] * (1.0 - w) + rgb_b[c] * w + 0.08 * grid, 0.02, 0.72)
                for c in range(3)
            ],
            axis=-1,
        )
        a_chan = np.clip(alpha + 0.14 * w + 0.16 * grid, 0.18, 0.85)[..., None]
        rgba = np.concatenate([rgb, a_chan], axis=-1).astype(np.float32)
        h_field = np.clip(0.50 + 0.22 * w + 0.14 * w_x + 0.14 * grid_soft, 0.0, 1.0)
        orm = np.stack(
            [
                np.clip(0.88 + 0.12 * w, 0.72, 1.0),
                np.clip(0.14 + 0.18 * (1.0 - w) + 0.12 * grid_soft, 0.10, 0.54),
                np.clip(0.04 + 0.16 * grid_soft + 0.06 * w_x, 0.02, 0.30),
            ],
            axis=-1,
        )
        return make_pbr_mat(
            name,
            tmp_dir,
            rgba,
            normal=height_to_normal(h_field, 3.6),
            orm=orm,
            emissive=np.clip(rgb * 0.94, 0.0, 0.72),
            emissive_strength=0.70,
            alpha_mode="BLEND",
            double_sided=double_sided,
        )

    def make_lamp_mat(name: str, tmp_dir: Path, rgb: tuple[float, float, float]) -> bpy.types.Material:
        sz = 128
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        glow = 0.78 + 0.22 * np.cos((xx - 0.5) * math.pi) * np.cos((yy - 0.5) * math.pi)
        flute = 0.5 + 0.5 * np.sin(xx * math.tau * 10.0)
        alb = np.stack([np.clip(rgb[c] * glow, 0.04, 0.72) for c in range(3)], axis=-1).astype(np.float32)
        orm = np.stack(
            [
                np.clip(0.88 + 0.12 * glow, 0.70, 1.0),
                np.clip(0.18 + 0.16 * (1.0 - glow) + 0.08 * flute, 0.12, 0.48),
                np.clip(0.06 + 0.10 * (1.0 - glow), 0.04, 0.24),
            ],
            axis=-1,
        )
        return make_pbr_mat(
            name,
            tmp_dir,
            alb,
            normal=height_to_normal(np.clip(0.5 + 0.20 * flute + 0.12 * glow, 0.0, 1.0), 3.0),
            orm=orm,
            emissive=np.clip(alb * 0.96, 0.0, 0.72),
            emissive_strength=0.72,
        )

    # =========================================================================
    # MODULE 099: Undercity Salvage & Exchange Black-Market Slip
    # =========================================================================
    def build_mod099(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        n_oil = fbm(sz, sz, seed=991, octaves=5)
        n_fine = fbm(sz, sz, seed=997, octaves=4)

        grate = (((xx * 8.0) % 1.0 < 0.05) | ((yy * 8.0) % 1.0 < 0.05)).astype(np.float32)
        oil = np.clip((n_oil - 0.48) * 2.5, 0.0, 1.0)
        h_dk = np.clip(0.54 + 0.10 * n_fine - 0.28 * grate - 0.08 * oil, 0.0, 1.0)
        alb_dk = np.stack(
            [
                np.clip(0.26 + 0.05 * n_fine - 0.07 * grate - 0.10 * oil, 0.06, 0.48),
                np.clip(0.24 + 0.05 * n_fine - 0.07 * grate - 0.09 * oil, 0.06, 0.46),
                np.clip(0.23 + 0.05 * n_fine - 0.06 * grate - 0.08 * oil, 0.06, 0.44),
            ],
            axis=-1,
        )
        orm_dk = np.stack(
            [
                np.clip(0.95 - 0.36 * grate, 0.44, 1.0),
                np.clip(0.60 - 0.34 * oil + 0.14 * n_fine, 0.16, 0.90),
                np.clip(0.66 - 0.20 * grate - 0.16 * oil, 0.22, 0.84),
            ],
            axis=-1,
        )
        mat_deck = make_pbr_mat("M099_OilDeck", tmp_dir, alb_dk, height_to_normal(h_dk, 2.6), orm_dk)

        alb_blk, nrm_blk, orm_blk = make_panel_tex(
            sz, 9902, (0.29, 0.28, 0.29), 2.0, (0.48, 0.30, 0.20), 0.54, 0.70, grime_bottom=0.32
        )
        mat_bulkhead = make_pbr_mat("M099_SalvageWall", tmp_dir, alb_blk, nrm_blk, orm_blk)

        alb_crim, nrm_crim, orm_crim = make_panel_tex(
            sz, 9903, (0.54, 0.14, 0.12), 2.0, (0.36, 0.36, 0.38), 0.46, 0.44, grime_bottom=0.20
        )
        mat_crimson = make_pbr_mat("M099_ExchangeCrimson", tmp_dir, alb_crim, nrm_crim, orm_crim)

        alb_rust, nrm_rust, orm_rust = make_panel_tex(
            sz, 9904, (0.38, 0.25, 0.16), 3.0, (0.50, 0.34, 0.22), 0.64, 0.60, grime_bottom=0.28
        )
        mat_rust = make_pbr_mat("M099_RustIron", tmp_dir, alb_rust, nrm_rust, orm_rust)

        stripe = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5).astype(np.float32)
        stripe_wave = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 10.0)
        tread_99 = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 16.0) * np.sin((xx - yy) * math.tau * 16.0)
        scuff = np.clip((n_oil - 0.52) * 3.0, 0.0, 1.0)
        alb_haz = np.stack(
            [
                np.clip((0.66 * stripe + 0.07 * (1.0 - stripe)) * (1.0 - 0.42 * scuff) + 0.24 * scuff, 0.05, 0.70),
                np.clip((0.46 * stripe + 0.07 * (1.0 - stripe)) * (1.0 - 0.42 * scuff) + 0.20 * scuff, 0.05, 0.52),
                np.clip((0.09 * stripe + 0.07 * (1.0 - stripe)) * (1.0 - 0.32 * scuff) + 0.18 * scuff, 0.05, 0.28),
            ],
            axis=-1,
        )
        orm_haz = np.stack(
            [
                np.clip(0.92 - 0.12 * (1.0 - tread_99), 0.65, 1.0),
                np.clip(0.56 + 0.18 * n_fine - 0.14 * scuff, 0.30, 0.88),
                np.clip(0.24 + 0.38 * scuff + 0.10 * tread_99, 0.15, 0.76),
            ],
            axis=-1,
        )
        h_haz99 = np.clip(0.45 + 0.22 * tread_99 + 0.10 * stripe_wave + 0.12 * n_fine - 0.10 * scuff, 0.0, 1.0)
        mat_hazard = make_pbr_mat("M099_Hazard", tmp_dir, alb_haz, height_to_normal(h_haz99, 4.0), orm_haz)

        heat = np.clip(np.sin(yy * math.pi) ** 2, 0.0, 1.0)
        br_sk = brushed_noise(sz, sz, seed=9915, horiz=False)
        sx_sk = (xx * 4.0) % 1.0
        sy_sk = (yy * 4.0) % 1.0
        bevel_sk = np.clip(np.minimum(sx_sk, 1.0 - sx_sk) / 0.08, 0.0, 1.0) * np.clip(
            np.minimum(sy_sk, 1.0 - sy_sk) / 0.08, 0.0, 1.0
        )
        rib_sk = 0.5 + 0.5 * np.sin(xx * math.tau * 8.0) * np.sin(yy * math.tau * 6.0)
        h_skiff = np.clip(0.38 + 0.28 * bevel_sk + 0.14 * br_sk + 0.12 * rib_sk + 0.10 * n_fine, 0.0, 1.0)
        alb_skiff = np.stack(
            [
                np.clip(0.24 - 0.06 * heat + 0.05 * n_fine - 0.06 * (1.0 - bevel_sk), 0.08, 0.42),
                np.clip(0.25 - 0.03 * heat + 0.05 * n_fine - 0.06 * (1.0 - bevel_sk), 0.08, 0.44),
                np.clip(0.30 + 0.08 * heat + 0.05 * n_fine - 0.05 * (1.0 - bevel_sk), 0.10, 0.52),
            ],
            axis=-1,
        )
        orm_skiff = np.stack(
            [
                np.clip(0.76 + 0.24 * bevel_sk, 0.52, 1.0),
                np.clip(0.28 + 0.18 * (1.0 - br_sk) + 0.16 * (1.0 - bevel_sk), 0.16, 0.68),
                np.clip(0.88 - 0.18 * (1.0 - bevel_sk) - 0.08 * heat, 0.58, 0.94),
            ],
            axis=-1,
        )
        mat_skiff = make_pbr_mat("M099_SkiffHull", tmp_dir, alb_skiff, height_to_normal(h_skiff, 3.8), orm_skiff)

        mat_placard = make_sign_mat("M099_ExchangePlacard", tmp_dir, "SLIP 099", (0.12, 0.03, 0.03), (0.74, 0.24, 0.18), (0.68, 0.20, 0.14))
        mat_tuner_holo = make_sign_mat("M099_TunerHolo", tmp_dir, "TUNE ECM", (0.04, 0.08, 0.11), (0.72, 0.48, 0.18), (0.64, 0.22, 0.16))
        mat_lamp = make_lamp_mat("M099_AmberCageLamp", tmp_dir, (0.74, 0.44, 0.15))
        mat_field = make_emissive_field_mat("M099_BaffleField", tmp_dir, (0.68, 0.18, 0.12), (0.74, 0.42, 0.16), alpha=0.38, bands=16.0)

        mats = {
            "deck": mat_deck,
            "bulkhead": mat_bulkhead,
            "crimson": mat_crimson,
            "rust": mat_rust,
            "hazard": mat_hazard,
            "skiff": mat_skiff,
            "placard": mat_placard,
            "holo": mat_tuner_holo,
            "lamp": mat_lamp,
            "field": mat_field,
        }
        bms = {k: bmesh.new() for k in mats}
        bm_roof = bmesh.new()
        bm_roof_trim = bmesh.new()
        bm_roof_lamps = bmesh.new()
        bm_south = bmesh.new()
        bm_south_trim = bmesh.new()

        # Walkable oil-stained salvage deck strictly flush at Z = 0.000
        add_rot_box(bms["deck"], (0.0, +1.0, -0.10), (24.6, 22.6, 0.20), bevel=0.01, uv_scale=0.22)
        add_rot_box(bms["hazard"], (-2.9, -3.5, 0.008), (0.22, 11.2, 0.016), bevel=0.004, uv_scale=0.45)
        add_rot_box(bms["hazard"], (+2.9, -3.5, 0.008), (0.22, 11.2, 0.016), bevel=0.004, uv_scale=0.45)

        # Perimeter Bulkheads (West, East, North) + Exterior Orbital Salvage Exoskeleton Ribs & Fuel Tanks!
        add_rot_box(bms["bulkhead"], (-12.30, +1.0, 3.10), (0.60, 22.6, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (+12.30, +1.0, 3.10), (0.60, 22.6, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (-9.40, +12.30, 3.10), (6.40, 0.60, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (+9.40, +12.30, 3.10), (6.40, 0.60, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (0.0, +12.30, 5.45), (13.0, 0.60, 1.50), bevel=0.04, uv_scale=0.14)
        # Exterior industrial exoskeleton ribs, crimson hull band & cylindrical coolant pods!
        for sx in (-12.82, +12.82):
            add_rot_box(bms["crimson"], (sx, +1.0, 3.10), (0.45, 22.0, 0.62), bevel=0.03)
            for ry in (-8.0, -3.5, +1.0, +5.5, +10.0):
                add_rot_box(bms["rust"], (sx, ry, 3.10), (0.62, 0.65, 6.35), bevel=0.04)
            add_rot_cyl(bms["skiff"], (sx * 1.02, -5.8, 1.85), 0.42, 0.42, 3.80, segs=14, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["rust"], (sx * 1.02, +7.8, 1.85), 0.42, 0.42, 3.80, segs=14, rot_deg=(90.0, 0.0, 0.0))

        # Interior crimson wainscot, steel ribs & overhead salvage pipe bundles
        for sx in (-11.92, +11.92):
            add_rot_box(bms["crimson"], (sx, +1.0, 0.65), (0.18, 21.8, 1.15), bevel=0.02)
            add_rot_cyl(bms["rust"], (sx * 0.985, +1.0, 4.45), 0.16, 0.16, 21.6, segs=12, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["skiff"], (sx * 0.985, +1.0, 4.00), 0.11, 0.11, 21.6, segs=12, rot_deg=(90.0, 0.0, 0.0))
        for ry in (-7.5, -3.5, +0.5, +4.5, +8.5):
            add_rot_box(bms["rust"], (-11.75, ry, 3.10), (0.52, 0.56, 6.00), bevel=0.03)
            add_rot_box(bms["rust"], (+11.75, ry, 3.10), (0.52, 0.56, 6.00), bevel=0.03)

        # South Smuggler Airlock Bulkhead Wall + Exterior Docking Collar (Cutaway group!)
        add_rot_box(bm_south, (0.0, -10.30, 3.10), (24.6, 0.60, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bm_south_trim, (0.0, -10.78, 2.25), (5.40, 0.65, 4.50), bevel=0.05)
        add_rot_box(bm_south_trim, (0.0, -10.78, 5.10), (24.8, 0.45, 0.55), bevel=0.03)
        # Interior Airlock Frame (remains visible during cutaway!)
        add_rot_box(bms["rust"], (-1.85, -9.82, 1.75), (0.48, 0.45, 3.50), bevel=0.03)
        add_rot_box(bms["rust"], (+1.85, -9.82, 1.75), (0.48, 0.45, 3.50), bevel=0.03)
        add_rot_box(bms["crimson"], (0.0, -9.80, 3.45), (4.30, 0.55, 0.52), bevel=0.03)
        add_screen_box(bms["placard"], (0.0, -9.48, 3.45), (2.80, 0.08, 0.36))
        add_rot_box(bms["hazard"], (0.0, -9.40, 0.012), (3.60, 0.50, 0.024), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["lamp"], (-1.56, -9.58, 1.70), (0.08, 0.08, 2.20), bevel=0.01)
        add_rot_box(bms["lamp"], (+1.56, -9.58, 1.70), (0.08, 0.08, 2.20), bevel=0.01)

        # Roof Slab, Exterior Salvage Radiator Spine, Girders & Ceiling Lamps (ALL in Cutaway_!)
        add_rot_box(bm_roof, (0.0, +1.0, 6.35), (25.4, 23.4, 0.32), bevel=0.03, uv_scale=0.14)
        # Rooftop salvage radiator spine & crane motor housing
        add_rot_box(bm_roof_trim, (0.0, +1.0, 6.82), (16.5, 4.80, 0.72), bevel=0.05)
        for rx in (-6.5, -3.2, 0.0, +3.2, +6.5):
            add_rot_box(bm_roof_trim, (rx, +7.6, 6.95), (0.55, 6.20, 0.90), bevel=0.04)
        for ry in (-6.5, -2.5, +1.5, +5.5, +9.5):
            add_rot_box(bm_roof, (0.0, ry, 5.98), (23.8, 0.46, 0.42), bevel=0.02)
            add_rot_box(bm_roof_lamps, (0.0, ry + 1.2, 5.66), (9.5, 0.24, 0.10), bevel=0.01)

        # --- HERO 1: West Illicit Ship-Tuner Workbench & Diagnostic Engine Bay (X=-9.6, Y=-2.4) ---
        add_rot_box(bms["rust"], (-9.60, -2.40, 0.46), (2.80, 5.80, 0.92), bevel=0.04, uv_scale=0.35)
        add_rot_box(bms["skiff"], (-9.60, -2.40, 0.96), (2.92, 5.92, 0.10), bevel=0.02, uv_scale=0.35)
        add_rot_box(bms["bulkhead"], (-10.75, -2.40, 1.75), (0.34, 4.20, 1.30), bevel=0.03)
        add_screen_box(bms["holo"], (-10.54, -2.40, 1.75), (0.08, 3.80, 1.02))
        add_rot_box(bms["crimson"], (-9.50, -2.40, 2.74), (1.80, 4.80, 0.24), bevel=0.03)
        add_rot_box(bms["lamp"], (-9.50, -2.40, 2.58), (1.10, 4.10, 0.08), bevel=0.01)
        for oy in (-1.40, +1.25):
            add_rot_cyl(bms["skiff"], (-9.25, -2.40 + oy, 1.36), 0.28, 0.22, 1.65, segs=18, rot_deg=(90.0, 0.0, 14.0))
            add_rot_cyl(bms["crimson"], (-9.25, -2.40 + oy, 1.36), 0.31, 0.31, 0.24, segs=18, rot_deg=(90.0, 0.0, 14.0))
        add_rot_box(bms["rust"], (-10.65, -7.60, 1.12), (1.20, 2.40, 2.24), bevel=0.03)
        for dy in (-0.55, +0.55):
            add_rot_cyl(bms["crimson"], (-9.55, -7.60 + dy, 0.52), 0.36, 0.36, 1.04, segs=16)

        # --- HERO 2: East Exchange Contraband Crate Cage & Holo-Placards (X=+9.6, Y=-2.6) ---
        for dy in (-3.2, -1.0, +1.2, +3.2):
            add_rot_box(bms["rust"], (+8.10, -2.60 + dy, 1.55), (0.18, 0.18, 3.10), bevel=0.02)
        add_rot_box(bms["crimson"], (+8.10, -2.60, 3.05), (0.28, 6.60, 0.26), bevel=0.02)
        add_rot_box(bms["rust"], (+9.75, -3.90, 0.65), (2.40, 2.40, 1.30), (0, 0, 5.0), 0.04, uv_scale=0.35)
        add_rot_box(bms["crimson"], (+9.75, -3.90, 1.55), (1.70, 1.70, 0.54), (0, 0, -4.0), 0.03, uv_scale=0.35)
        add_rot_box(bms["bulkhead"], (+9.75, -1.10, 0.72), (2.50, 2.30, 1.44), (0, 0, -6.0), 0.04, uv_scale=0.35)
        add_rot_box(bms["hazard"], (+9.75, -1.10, 1.66), (1.85, 1.55, 0.48), (0, 0, 7.0), 0.03, uv_scale=0.45)
        for py in (-4.4, -0.8):
            add_rot_box(bms["crimson"], (+11.82, py, 3.55), (0.18, 3.10, 1.55), bevel=0.02)
            add_screen_box(bms["placard"], (+11.70, py, 3.55), (0.08, 2.80, 1.28))
        add_rot_box(bms["rust"], (+9.80, -7.80, 0.58), (2.45, 2.45, 1.16), (0, 0, 8.0), 0.04, uv_scale=0.35)
        add_rot_box(bms["crimson"], (+9.80, -7.80, 1.42), (1.60, 1.55, 0.56), (0, 0, 14.0), 0.03, uv_scale=0.35)

        # --- HERO 3: North Caged Smuggler Skiff Berth & Stripped Black-Market Skiff (X=0, Y=+7.6) ---
        add_rot_box(bms["hazard"], (0.0, +4.35, 0.012), (11.6, 0.36, 0.024), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["hazard"], (-5.65, +7.60, 0.012), (0.36, 6.60, 0.024), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["hazard"], (+5.65, +7.60, 0.012), (0.36, 6.60, 0.024), bevel=0.005, uv_scale=0.45)
        for cx in (-5.55, +5.55):
            for cy in (+4.55, +7.60, +10.65):
                add_rot_box(bms["rust"], (cx, cy, 2.05), (0.28, 0.28, 4.10), bevel=0.02)
            add_rot_box(bms["crimson"], (cx, +7.60, 4.15), (0.34, 6.45, 0.32), bevel=0.02)
            add_rot_box(bms["rust"], (cx, +7.60, 1.35), (0.14, 6.30, 0.14), bevel=0.01)
            add_rot_box(bms["rust"], (cx, +7.60, 2.65), (0.14, 6.30, 0.14), bevel=0.01)
            # Diagonal cage cross-bracing struts
            add_rot_box(bms["rust"], (cx, +6.08, 2.00), (0.12, 3.80, 0.12), (42.0, 0.0, 0.0), 0.01)
            add_rot_box(bms["rust"], (cx, +9.12, 2.00), (0.12, 3.80, 0.12), (-42.0, 0.0, 0.0), 0.01)
        add_rot_box(bms["rust"], (0.0, +7.60, 4.35), (11.6, 0.52, 0.42), bevel=0.03)
        add_rot_box(bms["crimson"], (-1.6, +7.60, 3.92), (1.30, 0.90, 0.45), bevel=0.03)
        add_rot_box(bms["deck"], (0.0, +7.60, 0.08), (4.60, 5.40, 0.16), bevel=0.02)
        for sx in (-1.55, +1.55):
            for sy in (+5.85, +9.35):
                add_rot_box(bms["hazard"], (sx, sy, 0.42), (0.45, 0.55, 0.84), bevel=0.02, uv_scale=0.45)
        # Weathered Black-Market Smuggler Skiff Hull
        add_tapered_box(bms["skiff"], (0.0, +7.60, 1.28), (2.40, 4.80), (1.55, 3.20), 0.88, bevel=0.06)
        add_tapered_box(bms["crimson"], (0.0, +5.15, 1.18), (1.85, 1.90), (0.65, 1.10), 0.56, bevel=0.04)
        add_rot_box(bms["skiff"], (-2.45, +8.10, 1.18), (2.80, 1.65, 0.22), (0, -8.0, 16.0), 0.03, uv_scale=0.35)
        add_rot_box(bms["skiff"], (+2.45, +8.10, 1.18), (2.80, 1.65, 0.22), (0, +8.0, -16.0), 0.03, uv_scale=0.35)
        add_rot_box(bms["crimson"], (-3.55, +8.55, 1.32), (0.18, 1.50, 0.72), (0, 0, 14.0), 0.02)
        add_rot_box(bms["crimson"], (+3.55, +8.55, 1.32), (0.18, 1.50, 0.72), (0, 0, -14.0), 0.02)
        for ex in (-1.05, +1.05):
            add_rot_cyl(bms["rust"], (ex, +9.85, 1.32), 0.44, 0.36, 1.45, segs=18, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["lamp"], (ex, +10.52, 1.32), 0.28, 0.28, 0.14, segs=16, rot_deg=(90.0, 0.0, 0.0))
        add_tapered_box(bms["bulkhead"], (0.0, +6.65, 1.88), (1.35, 1.95), (0.85, 1.15), 0.52, bevel=0.04)

        # North Smuggler Baffled Orbital Containment Slip Portal
        add_rot_box(bms["crimson"], (-6.15, +11.95, 2.40), (0.45, 0.55, 4.80), bevel=0.03)
        add_rot_box(bms["crimson"], (+6.15, +11.95, 2.40), (0.45, 0.55, 4.80), bevel=0.03)
        add_rot_box(bms["crimson"], (0.0, +11.95, 4.72), (12.8, 0.55, 0.42), bevel=0.03)
        add_rot_box(bms["field"], (0.0, +12.18, 2.38), (11.9, 0.12, 4.45), bevel=0.01)

        objs = []
        for k, bm in bms.items():
            o = make_clean_obj(f"Mod099_{k}", bm, mats[k], smooth=(k in ("skiff", "field")))
            if o is not None:
                objs.append(o)
        for cname, cbm, cmat in [
            ("Cutaway_Roof", bm_roof, mats["bulkhead"]),
            ("Cutaway_RoofTrim", bm_roof_trim, mats["rust"]),
            ("Cutaway_RoofLamps", bm_roof_lamps, mats["lamp"]),
            ("Cutaway_SouthWall", bm_south, mats["bulkhead"]),
            ("Cutaway_SouthTrim", bm_south_trim, mats["crimson"]),
        ]:
            o = make_clean_obj(cname, cbm, cmat)
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    # =========================================================================
    # MODULE 118: Ithorian Atmospheric Relay Pod (Sealed Bio-Dome Vault!)
    # =========================================================================
    def build_mod118(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        nf = fbm(sz, sz, seed=1181, octaves=5)
        nm = fbm(sz, sz, seed=1187, octaves=4)

        alb_cer, nrm_cer, orm_cer = make_panel_tex(
            sz, 1182, (0.60, 0.58, 0.52), 2.0, (0.46, 0.42, 0.34), 0.38, 0.24, grime_bottom=0.20
        )
        mat_ceramic = make_pbr_mat("M118_BioCeramic", tmp_dir, alb_cer, nrm_cer, orm_cer)

        alb_brz, nrm_brz, orm_brz = make_panel_tex(
            sz, 1183, (0.52, 0.40, 0.24), 2.0, (0.28, 0.46, 0.38), 0.34, 0.82, grime_bottom=0.18
        )
        mat_bronze = make_pbr_mat("M118_BioBronze", tmp_dir, alb_brz, nrm_brz, orm_brz)

        tx_fl = (xx * 4.0) % 1.0
        ty_fl = (yy * 4.0) % 1.0
        tile_s = ((tx_fl < 0.022) | (ty_fl < 0.022)).astype(np.float32)
        tile_bev = np.clip(np.minimum(tx_fl, 1.0 - tx_fl) / 0.10, 0.0, 1.0) * np.clip(
            np.minimum(ty_fl, 1.0 - ty_fl) / 0.10, 0.0, 1.0
        )
        stone_grain = 0.5 + 0.5 * np.sin(xx * math.tau * 20.0 + nf * 4.0) * np.sin(yy * math.tau * 20.0 + nm * 4.0)
        h_fl = np.clip(0.34 + 0.30 * tile_bev + 0.18 * stone_grain + 0.12 * nf - 0.20 * tile_s, 0.0, 1.0)
        alb_fl = np.stack(
            [
                np.clip(0.29 + 0.06 * nm - 0.08 * tile_s - 0.03 * (1.0 - tile_bev), 0.06, 0.52),
                np.clip(0.32 + 0.06 * nm - 0.08 * tile_s - 0.03 * (1.0 - tile_bev), 0.07, 0.54),
                np.clip(0.30 + 0.05 * nm - 0.07 * tile_s - 0.03 * (1.0 - tile_bev), 0.06, 0.50),
            ],
            axis=-1,
        )
        orm_fl = np.stack(
            [
                np.clip(0.80 + 0.18 * tile_bev - 0.24 * tile_s, 0.44, 1.0),
                np.clip(0.42 + 0.18 * nf + 0.12 * (1.0 - tile_bev), 0.24, 0.84),
                np.clip(0.26 + 0.26 * (1.0 - tile_bev), 0.12, 0.65),
            ],
            axis=-1,
        )
        mat_deck = make_pbr_mat("M118_ConservatoryFloor", tmp_dir, alb_fl, height_to_normal(h_fl, 4.2), orm_fl)

        leaf_n = fbm(sz, sz, seed=1189, octaves=5)
        vein = np.abs(np.sin(xx * math.tau * 8.0 + leaf_n * 3.0))
        alb_fol = np.stack(
            [
                np.clip(0.11 + 0.09 * leaf_n + 0.04 * vein, 0.04, 0.32),
                np.clip(0.33 + 0.18 * leaf_n + 0.06 * vein, 0.14, 0.62),
                np.clip(0.15 + 0.08 * leaf_n, 0.06, 0.32),
            ],
            axis=-1,
        )
        orm_fol = np.stack(
            [np.clip(0.65 + 0.35 * leaf_n, 0.45, 1.0), np.clip(0.60 + 0.18 * (1.0 - leaf_n), 0.36, 0.88), np.full((sz, sz), 0.02, dtype=np.float32)],
            axis=-1,
        )
        mat_foliage = make_pbr_mat("M118_FloraCanopy", tmp_dir, alb_fol, height_to_normal(0.5 + 0.28 * leaf_n, 2.8), orm_fol)

        alb_soil = np.stack(
            [np.clip(0.20 + 0.08 * nf, 0.06, 0.36), np.clip(0.15 + 0.06 * nf, 0.05, 0.28), np.clip(0.10 + 0.05 * nf, 0.04, 0.22)],
            axis=-1,
        )
        orm_soil = np.stack(
            [np.clip(0.70 + 0.28 * nf, 0.45, 1.0), np.clip(0.78 + 0.14 * nm, 0.55, 0.96), np.full((sz, sz), 0.02, dtype=np.float32)],
            axis=-1,
        )
        mat_soil = make_pbr_mat("M118_SoilBark", tmp_dir, alb_soil, height_to_normal(0.5 + 0.24 * nf, 2.5), orm_soil)

        # Custom Holographic Telos IV Planetary Texture (emerald restoration zones + sapphire oceans + orbital grid!)
        p_cont = fbm(sz, sz, seed=1185, octaves=5)
        is_land = np.clip((p_cont - 0.47) * 5.0, 0.0, 1.0)
        lat_grid = (np.abs((yy * 10.0) % 1.0 - 0.5) > 0.47).astype(np.float32)
        lon_grid = (np.abs((xx * 16.0) % 1.0 - 0.5) > 0.47).astype(np.float32)
        grid_t = np.maximum(lat_grid, lon_grid)
        globe_rgb = np.stack(
            [
                np.clip(0.06 * (1.0 - is_land) + 0.14 * is_land + 0.10 * grid_t, 0.04, 0.72),
                np.clip(0.42 * (1.0 - is_land) + 0.66 * is_land + 0.14 * grid_t, 0.12, 0.74),
                np.clip(0.68 * (1.0 - is_land) + 0.34 * is_land + 0.14 * grid_t, 0.14, 0.75),
            ],
            axis=-1,
        )
        globe_rgba = np.concatenate([globe_rgb, np.clip(0.68 + 0.20 * grid_t, 0.55, 0.90)[..., None]], axis=-1).astype(np.float32)
        orm_gl = np.stack(
            [
                np.clip(0.86 + 0.14 * is_land, 0.70, 1.0),
                np.clip(0.16 + 0.20 * is_land + 0.08 * grid_t, 0.12, 0.52),
                np.clip(0.04 + 0.14 * grid_t, 0.02, 0.26),
            ],
            axis=-1,
        )
        mat_telos_globe = make_pbr_mat(
            "M118_TelosPlanetHolo",
            tmp_dir,
            globe_rgba,
            normal=height_to_normal(np.clip(0.45 + 0.26 * p_cont + 0.14 * grid_t, 0.0, 1.0), 3.4),
            orm=orm_gl,
            emissive=np.clip(globe_rgb * 0.94, 0.0, 0.72),
            emissive_strength=0.70,
            alpha_mode="BLEND",
            double_sided=True,
        )

        mat_glass = make_emissive_field_mat("M118_HydroGlass", tmp_dir, (0.28, 0.54, 0.48), (0.42, 0.66, 0.58), alpha=0.25, bands=8.0)
        mat_holo = make_emissive_field_mat("M118_ShieldHolo", tmp_dir, (0.14, 0.64, 0.54), (0.18, 0.58, 0.72), alpha=0.48, bands=16.0)
        mat_grow_lamp = make_lamp_mat("M118_WarmGrowLamp", tmp_dir, (0.75, 0.62, 0.34))
        mat_sign = make_sign_mat("M118_RelaySign", tmp_dir, "RELAY 118", (0.04, 0.11, 0.09), (0.28, 0.74, 0.54), (0.58, 0.46, 0.26))

        mats = {
            "deck": mat_deck,
            "ceramic": mat_ceramic,
            "bronze": mat_bronze,
            "foliage": mat_foliage,
            "soil": mat_soil,
            "glass": mat_glass,
            "holo": mat_holo,
            "planet": mat_telos_globe,
            "lamp": mat_grow_lamp,
            "sign": mat_sign,
        }
        bms = {k: bmesh.new() for k in mats}
        bm_roof = bmesh.new()
        bm_roof_brz = bmesh.new()
        bm_roof_glass = bmesh.new()
        bm_south = bmesh.new()
        bm_south_brz = bmesh.new()

        # Walkable Conservatory Deck strictly flush at Z = 0.000
        add_rot_box(bms["deck"], (0.0, 0.0, -0.10), (24.6, 24.6, 0.20), bevel=0.01, uv_scale=0.18)
        add_ring_torus_approx(bms["bronze"], (0.0, +3.0, 0.008), 3.65, 0.07, segs=24)
        add_rot_box(bms["bronze"], (-2.1, -5.5, 0.008), (0.14, 11.2, 0.016), bevel=0.004)
        add_rot_box(bms["bronze"], (+2.1, -5.5, 0.008), (0.14, 11.2, 0.016), bevel=0.004)

        # Full-height sealed Conservatory Walls (Z = 0..5.8m, then stepped chamfered clerestory up to Z = 7.75m!)
        add_rot_box(bms["ceramic"], (-12.30, 0.0, 2.90), (0.60, 24.6, 5.80), bevel=0.04, uv_scale=0.13)
        add_rot_box(bms["ceramic"], (+12.30, 0.0, 2.90), (0.60, 24.6, 5.80), bevel=0.04, uv_scale=0.13)
        add_rot_box(bms["ceramic"], (-8.50, +12.30, 2.90), (7.60, 0.60, 5.80), bevel=0.04, uv_scale=0.13)
        add_rot_box(bms["ceramic"], (+8.50, +12.30, 2.90), (7.60, 0.60, 5.80), bevel=0.04, uv_scale=0.13)
        add_rot_box(bms["ceramic"], (0.0, +12.30, 5.20), (10.0, 0.60, 1.40), bevel=0.04, uv_scale=0.13)
        # Exterior curved bronze bio-buttresses & vertical ribs along West/East/North!
        for sx in (-12.75, +12.75):
            add_rot_box(bms["bronze"], (sx, 0.0, 2.95), (0.45, 24.0, 0.45), bevel=0.03)
            for ry in (-8.5, -2.8, +3.0, +8.8):
                add_rot_box(bms["bronze"], (sx, ry, 2.90), (0.62, 0.62, 5.95), bevel=0.04)
        for cx, cy, yaw in [(-11.4, -11.4, 45.0), (+11.4, -11.4, -45.0), (-11.4, +11.4, -45.0), (+11.4, +11.4, 45.0)]:
            add_rot_box(bms["bronze"], (cx, cy, 2.90), (2.40, 0.68, 5.80), (0, 0, yaw), 0.04)
        for ry in (-8.5, -2.8, +3.0, +8.8):
            add_rot_box(bms["bronze"], (-11.82, ry, 2.75), (0.48, 0.54, 5.50), bevel=0.04)
            add_rot_box(bms["bronze"], (+11.82, ry, 2.75), (0.48, 0.54, 5.50), bevel=0.04)

        # South Pressurized Bio-Airlock Wall + Exterior Bio-Docking Collar (Cutaway group!)
        add_rot_box(bm_south, (0.0, -12.30, 2.90), (24.6, 0.60, 5.80), bevel=0.04, uv_scale=0.13)
        add_rot_box(bm_south_brz, (0.0, -12.76, 2.35), (5.60, 0.62, 4.70), bevel=0.05)
        add_rot_box(bm_south_brz, (0.0, -12.72, 5.45), (24.8, 0.42, 0.48), bevel=0.03)
        # Interior South Bio-Airlock Frame (stays visible inside cutaway!)
        add_rot_box(bms["bronze"], (-1.85, -11.82, 1.85), (0.46, 0.45, 3.70), bevel=0.04)
        add_rot_box(bms["bronze"], (+1.85, -11.82, 1.85), (0.46, 0.45, 3.70), bevel=0.04)
        add_rot_box(bms["ceramic"], (0.0, -11.80, 3.60), (4.50, 0.55, 0.56), bevel=0.04)
        add_screen_box(bms["sign"], (0.0, -11.48, 3.60), (3.10, 0.08, 0.38))
        add_rot_box(bms["lamp"], (-1.54, -11.58, 1.75), (0.08, 0.08, 2.40), bevel=0.01)
        add_rot_box(bms["lamp"], (+1.54, -11.58, 1.75), (0.08, 0.08, 2.40), bevel=0.01)

        # 100% SEALED Stepped Bio-Dome Conservatory Canopy (ZERO open roof gap! Entirely inside Cutaway_!)
        # Lower perimeter clerestory curb sealing Z=5.65..7.25 cleanly on all 4 sides + translucent skylight band!
        add_tapered_box(bm_roof, (0.0, 0.0, 6.55), (25.2, 25.2), (20.4, 20.4), 1.65, bevel=0.08, uv_scale=0.14)
        # Upper octagonal bio-dome conservatory crown with bronze ribs & central skylight oculus!
        add_tapered_box(bm_roof_brz, (0.0, 0.0, 7.62), (19.6, 19.6), (13.4, 13.4), 0.72, bevel=0.06, uv_scale=0.20)
        add_rot_cyl(bm_roof_glass, (0.0, +1.5, 8.12), 5.60, 4.40, 0.65, segs=16)
        add_ring_torus_approx(bm_roof_brz, (0.0, +1.5, 8.05), 5.50, 0.24, segs=16)
        for ry in (-8.5, -2.8, +3.0, +8.8):
            add_arched_rib(bm_roof_brz, ry, 12.2, 5.45, 7.45, 0.38, 0.44, segs=10)

        # --- HERO 1: Centerpiece Holographic Telos IV Restoration-Shield Telemetry Globe (0, +3.0) ---
        add_rot_cyl(bms["ceramic"], (0.0, +3.0, 0.24), 2.35, 2.18, 0.48, segs=24)
        add_rot_cyl(bms["bronze"], (0.0, +3.0, 0.68), 2.02, 1.82, 0.42, segs=24)
        add_rot_cyl(bms["ceramic"], (0.0, +3.0, 1.04), 1.55, 1.38, 0.34, segs=24)
        for deg in (0.0, 90.0, 180.0, 270.0):
            rad = math.radians(deg)
            fx, fy = 1.92 * math.sin(rad), +3.0 - 1.92 * math.cos(rad)
            add_rot_box(bms["bronze"], (fx, fy, 0.88), (0.95, 0.56, 0.72), (20.0, 0.0, deg), 0.03)
            add_screen_box(bms["sign"], (fx * 1.02, fy, 1.24), (0.76, 0.32, 0.06), (20.0, 0.0, deg))
        # Planetary Telos IV holographic sphere with continents/oceans + orbital shield-grid arcs!
        add_sphere(bms["planet"], (0.0, +3.0, 2.95), radius=1.28, segs=24, rings=14, spherical_uv=True)
        add_ring_torus_approx(bms["holo"], (0.0, +3.0, 2.95), 1.78, 0.055, segs=28, rot_deg=(24.0, 12.0, 0.0))
        add_ring_torus_approx(bms["holo"], (0.0, +3.0, 2.95), 2.08, 0.045, segs=28, rot_deg=(-18.0, 28.0, 35.0))
        add_ring_torus_approx(bms["lamp"], (0.0, +3.0, 1.24), 1.28, 0.055, segs=24)
        add_rot_cyl(bms["holo"], (0.0, +3.0, 1.78), 0.55, 0.28, 0.98, segs=16)

        # --- HERO 2: 6 Towering Hydroponic Flora Cylinders (3 West X=-9.4, 3 East X=+9.4) ---
        for sx in (-9.4, +9.4):
            for idx_y, cy in enumerate((-5.8, +0.4, +6.6)):
                add_rot_cyl(bms["ceramic"], (sx, cy, 0.38), 1.48, 1.38, 0.76, segs=20)
                add_rot_cyl(bms["bronze"], (sx, cy, 0.84), 1.42, 1.42, 0.18, segs=20)
                add_rot_cyl(bms["soil"], (sx, cy, 0.96), 1.18, 0.98, 0.26, segs=16)
                # Gnarled flared Bafforr sapling trunk + 4 terraced boughs & layered angled leaf fronds!
                add_rot_cyl(bms["soil"], (sx, cy, 1.88), 0.26, 0.12, 1.82, segs=12)
                for br_i in range(4):
                    ba = math.radians(br_i * 90.0 + idx_y * 37.0)
                    bx = sx + 0.44 * math.cos(ba)
                    by = cy + 0.44 * math.sin(ba)
                    bz = 2.25 + 0.28 * (br_i % 2)
                    add_rot_cyl(bms["soil"], (bx, by, bz), 0.08, 0.04, 0.92, segs=8, rot_deg=(32.0 * math.sin(ba), -32.0 * math.cos(ba), 0.0))
                    # Flattened organic terraced foliage pad (reads like Ithorian Bafforr canopy, not round balls!)
                    add_tapered_box(
                        bms["foliage"],
                        (sx + 0.52 * math.cos(ba), cy + 0.52 * math.sin(ba), bz + 0.44),
                        (0.95, 0.95),
                        (0.42, 0.42),
                        0.36,
                        bevel=0.06,
                        uv_scale=0.65,
                    )
                add_tapered_box(bms["foliage"], (sx, cy, 3.22), (1.18, 1.18), (0.48, 0.48), 0.44, bevel=0.08, uv_scale=0.65)
                # Arching sword-fern frond ring around base mulch
                for f_i in range(6):
                    fa = math.radians(f_i * 60.0 + idx_y * 22.0)
                    add_rot_box(
                        bms["foliage"],
                        (sx + 0.62 * math.cos(fa), cy + 0.62 * math.sin(fa), 1.24),
                        (0.58, 0.22, 0.08),
                        (0.0, -24.0, math.degrees(fa)),
                        0.02,
                        uv_scale=0.8,
                    )
                add_rot_cyl(bms["glass"], (sx, cy, 2.45), 1.28, 1.28, 3.10, segs=20)
                for r_i in range(4):
                    ra = math.radians(r_i * 90.0 + 45.0)
                    add_rot_box(bms["bronze"], (sx + 1.32 * math.cos(ra), cy + 1.32 * math.sin(ra), 2.45), (0.14, 0.14, 3.25), (0, 0, r_i * 90.0 + 45.0), 0.02)
                add_rot_cyl(bms["ceramic"], (sx, cy, 4.18), 1.44, 1.18, 0.42, segs=20)
                add_rot_cyl(bms["lamp"], (sx, cy, 3.94), 1.08, 1.08, 0.10, segs=20)
            add_rot_cyl(bms["bronze"], (sx, +0.4, 4.55), 0.16, 0.16, 13.4, segs=12, rot_deg=(90.0, 0.0, 0.0))

        # --- HERO 3: North Nadir Telos IV Restoration-Shield Beaming Aperture & Twin Emitters ---
        for ex in (-4.60, +4.60):
            add_rot_cyl(bms["ceramic"], (ex, +9.80, 0.90), 1.12, 0.88, 1.80, segs=16)
            add_rot_cyl(bms["bronze"], (ex, +9.80, 2.25), 0.84, 0.42, 0.98, segs=16)
            add_rot_cyl(bms["holo"], (ex, +9.80, 3.05), 0.36, 0.36, 0.72, segs=16)
            add_ring_torus_approx(bms["bronze"], (ex, +9.80, 2.95), 0.62, 0.07, segs=18)
        add_rot_box(bms["bronze"], (-4.75, +11.95, 2.40), (0.45, 0.55, 4.80), bevel=0.03)
        add_rot_box(bms["bronze"], (+4.75, +11.95, 2.40), (0.45, 0.55, 4.80), bevel=0.03)
        add_rot_box(bms["bronze"], (0.0, +11.95, 4.65), (9.90, 0.55, 0.45), bevel=0.03)
        add_rot_box(bms["holo"], (0.0, +12.16, 2.38), (9.10, 0.12, 4.35), bevel=0.01)

        objs = []
        for k, bm in bms.items():
            o = make_clean_obj(f"Mod118_{k}", bm, mats[k], smooth=(k in ("glass", "holo", "planet")))
            if o is not None:
                objs.append(o)
        for cname, cbm, cmat, sm in [
            ("Cutaway_Roof", bm_roof, mats["ceramic"], False),
            ("Cutaway_RoofTrim", bm_roof_brz, mats["bronze"], False),
            ("Cutaway_RoofGlass", bm_roof_glass, mats["glass"], True),
            ("Cutaway_SouthWall", bm_south, mats["ceramic"], False),
            ("Cutaway_SouthTrim", bm_south_brz, mats["bronze"], False),
        ]:
            o = make_clean_obj(cname, cbm, cmat, smooth=sm)
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    # =========================================================================
    # MODULE 132: TSF Orbital Interdiction Checkpost
    # =========================================================================
    def build_mod132(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        nf = fbm(sz, sz, seed=1321, octaves=5)

        alb_slate, nrm_slate, orm_slate = make_panel_tex(
            sz, 1322, (0.25, 0.34, 0.44), 2.0, (0.48, 0.52, 0.58), 0.46, 0.72, grime_bottom=0.24
        )
        mat_slate = make_pbr_mat("M132_TsfSlate", tmp_dir, alb_slate, nrm_slate, orm_slate)

        alb_trim, nrm_trim, orm_trim = make_panel_tex(
            sz, 1323, (0.56, 0.38, 0.16), 2.0, (0.38, 0.40, 0.42), 0.42, 0.58, grime_bottom=0.18
        )
        mat_trim = make_pbr_mat("M132_TsfOchre", tmp_dir, alb_trim, nrm_trim, orm_trim)

        grate = (((xx * 8.0) % 1.0 < 0.05) | ((yy * 8.0) % 1.0 < 0.05)).astype(np.float32)
        h_dk = np.clip(0.54 + 0.08 * nf - 0.28 * grate, 0.0, 1.0)
        alb_dk = np.stack(
            [
                np.clip(0.20 + 0.05 * nf - 0.06 * grate, 0.05, 0.42),
                np.clip(0.23 + 0.05 * nf - 0.06 * grate, 0.06, 0.46),
                np.clip(0.28 + 0.06 * nf - 0.06 * grate, 0.07, 0.50),
            ],
            axis=-1,
        )
        orm_dk = np.stack(
            [np.clip(0.95 - 0.36 * grate, 0.44, 1.0), np.clip(0.48 + 0.16 * nf, 0.26, 0.84), np.clip(0.72 - 0.22 * grate, 0.32, 0.88)],
            axis=-1,
        )
        mat_deck = make_pbr_mat("M132_CommandDeck", tmp_dir, alb_dk, height_to_normal(h_dk, 2.4), orm_dk)

        stripe = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5).astype(np.float32)
        stripe_w132 = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 10.0)
        tread_132 = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 16.0) * np.sin((xx - yy) * math.tau * 16.0)
        alb_haz = np.stack(
            [
                np.clip(0.64 * stripe + 0.08 * (1.0 - stripe), 0.06, 0.68),
                np.clip(0.46 * stripe + 0.09 * (1.0 - stripe), 0.06, 0.52),
                np.clip(0.12 * stripe + 0.12 * (1.0 - stripe), 0.06, 0.28),
            ],
            axis=-1,
        )
        orm_haz = np.stack(
            [
                np.clip(0.90 + 0.10 * tread_132, 0.70, 1.0),
                np.clip(0.52 + 0.18 * nf - 0.10 * tread_132, 0.28, 0.84),
                np.clip(0.24 + 0.20 * (1.0 - stripe) + 0.10 * tread_132, 0.14, 0.64),
            ],
            axis=-1,
        )
        h_haz132 = np.clip(0.45 + 0.22 * tread_132 + 0.12 * stripe_w132 + 0.10 * nf, 0.0, 1.0)
        mat_hazard = make_pbr_mat("M132_Hazard", tmp_dir, alb_haz, height_to_normal(h_haz132, 4.0), orm_haz)

        radar = np.full((sz, sz, 3), [0.02, 0.07, 0.12], dtype=np.float32)
        radar[::4, :, :] *= 1.25
        dist_r = np.sqrt((xx - 0.5) ** 2 + (yy - 0.56) ** 2)
        for rr in (0.14, 0.26, 0.38):
            radar[np.abs(dist_r - rr) < 0.008] = [0.16, 0.58, 0.74]
        txt_r = render_text(sz, sz, "TSF 132", 0.14, 0.86, 0.08, 0.24, stroke=0.009)
        radar[txt_r > 0.35] = [0.72, 0.52, 0.18]
        scan_r = 0.5 + 0.5 * np.sin(yy * math.tau * 32.0)
        orm_em = np.stack(
            [
                np.clip(0.88 + 0.12 * scan_r, 0.72, 1.0),
                np.clip(0.22 + 0.16 * nf + 0.06 * scan_r, 0.14, 0.54),
                np.clip(0.08 + 0.12 * (1.0 - scan_r), 0.04, 0.28),
            ],
            axis=-1,
        )
        mat_radar = make_pbr_mat(
            "M132_RadarScreen",
            tmp_dir,
            np.clip(radar, 0, 0.72),
            height_to_normal(np.clip(0.5 + 0.14 * scan_r + 0.12 * txt_r, 0.0, 1.0), 2.8),
            orm_em,
            emissive=np.clip(radar * 0.92, 0, 0.72),
            emissive_strength=0.68,
        )
        mat_sign = make_sign_mat("M132_TsfSign", tmp_dir, "TSF 132", (0.04, 0.08, 0.13), (0.24, 0.68, 0.76), (0.72, 0.50, 0.16))
        mat_amber = make_lamp_mat("M132_AmberAlertBeacon", tmp_dir, (0.75, 0.48, 0.14))
        mat_cyan = make_emissive_field_mat("M132_SensorHolo", tmp_dir, (0.12, 0.52, 0.72), (0.22, 0.68, 0.76), alpha=0.46, bands=16.0)

        mats = {
            "deck": mat_deck,
            "slate": mat_slate,
            "trim": mat_trim,
            "hazard": mat_hazard,
            "radar": mat_radar,
            "sign": mat_sign,
            "amber": mat_amber,
            "cyan": mat_cyan,
        }
        bms = {k: bmesh.new() for k in mats}
        bm_roof = bmesh.new()
        bm_roof_trim = bmesh.new()
        bm_roof_lamps = bmesh.new()
        bm_south = bmesh.new()
        bm_south_trim = bmesh.new()

        add_rot_box(bms["deck"], (0.0, -5.0, -0.10), (22.6, 14.6, 0.20), bevel=0.01, uv_scale=0.20)
        add_rot_box(bms["deck"], (0.0, +8.0, -0.10), (26.6, 12.6, 0.20), bevel=0.01, uv_scale=0.20)
        add_ring_torus_approx(bms["trim"], (0.0, -4.4, 0.008), 3.10, 0.065, segs=24)
        add_rot_box(bms["hazard"], (0.0, +2.0, 0.012), (13.0, 0.55, 0.024), bevel=0.005, uv_scale=0.45)

        # Zone 1 Side Bulkheads + Exterior TSF Armor Buttresses
        add_rot_box(bms["slate"], (-11.30, -5.0, 2.50), (0.60, 14.6, 5.00), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["slate"], (+11.30, -5.0, 2.50), (0.60, 14.6, 5.00), bevel=0.04, uv_scale=0.14)
        for sx in (-11.78, +11.78):
            add_rot_box(bms["trim"], (sx, -5.0, 2.65), (0.42, 14.2, 0.52), bevel=0.03)
            for ry in (-9.5, -5.0, -0.5):
                add_rot_box(bms["slate"], (sx, ry, 2.50), (0.62, 0.68, 5.15), bevel=0.04)
        for sx in (-10.92, +10.92):
            add_rot_box(bms["trim"], (sx, -5.0, 0.55), (0.16, 13.8, 1.00), bevel=0.02)
        for ry in (-9.5, -5.5, -1.5):
            add_rot_box(bms["slate"], (-10.76, ry, 2.50), (0.48, 0.52, 4.90), bevel=0.03)
            add_rot_box(bms["slate"], (+10.76, ry, 2.50), (0.48, 0.52, 4.90), bevel=0.03)

        # South Checkpost Airlock Wall + Exterior Security Docking Collar (Cutaway!)
        add_rot_box(bm_south, (0.0, -12.30, 2.50), (22.6, 0.60, 5.00), bevel=0.04, uv_scale=0.14)
        add_rot_box(bm_south_trim, (0.0, -12.76, 2.15), (5.40, 0.62, 4.30), bevel=0.05)
        add_rot_box(bm_south_trim, (0.0, -12.72, 4.55), (22.8, 0.42, 0.45), bevel=0.03)
        add_rot_box(bms["slate"], (-1.85, -11.82, 1.75), (0.50, 0.48, 3.50), bevel=0.03)
        add_rot_box(bms["slate"], (+1.85, -11.82, 1.75), (0.50, 0.48, 3.50), bevel=0.03)
        add_rot_box(bms["trim"], (0.0, -11.80, 3.48), (4.40, 0.55, 0.50), bevel=0.03)
        add_screen_box(bms["sign"], (0.0, -11.48, 3.48), (2.90, 0.08, 0.34))
        add_rot_box(bms["amber"], (-1.85, -11.52, 3.88), (0.28, 0.28, 0.28), bevel=0.03)
        add_rot_box(bms["amber"], (+1.85, -11.52, 3.88), (0.28, 0.28, 0.28), bevel=0.03)

        # Zone 1 & Zone 2 Roofs + Rooftop Orbital Transponder Sensor Array Spire + Ceiling Lamps (ALL Cutaway_!)
        add_rot_box(bm_roof, (0.0, -5.0, 5.15), (23.2, 14.8, 0.32), bevel=0.03, uv_scale=0.14)
        add_rot_box(bm_roof, (0.0, +8.0, 7.55), (27.2, 12.8, 0.32), bevel=0.03, uv_scale=0.14)
        # Rooftop TSF 360-degree Orbital Sensor Array Dish & Transponder Spire!
        add_rot_cyl(bm_roof_trim, (0.0, -4.4, 5.75), 2.40, 1.85, 0.90, segs=12)
        add_rot_cyl(bm_roof, (0.0, -4.4, 7.15), 0.55, 0.30, 2.20, segs=12)
        add_ring_torus_approx(bm_roof_trim, (0.0, -4.4, 7.60), 2.25, 0.14, segs=20, rot_deg=(12.0, 0.0, 0.0))
        add_rot_box(bm_roof_trim, (0.0, +8.0, 7.95), (20.0, 4.20, 0.55), bevel=0.04)
        for ry in (-8.5, -4.4, -0.5):
            add_rot_box(bm_roof, (0.0, ry, 4.86), (21.6, 0.42, 0.32), bevel=0.02)
            add_rot_box(bm_roof_lamps, (0.0, ry, 4.66), (8.6, 0.20, 0.08), bevel=0.01)
        for gy in (+5.0, +8.6, +12.0):
            add_rot_box(bm_roof, (0.0, gy, 7.12), (25.6, 0.55, 0.55), bevel=0.03)
            add_rot_box(bm_roof_lamps, (0.0, gy, 6.80), (14.0, 0.22, 0.08), bevel=0.01)

        # --- HERO 1: Centerpiece 360-Degree Orbital Sensor Array Holotable (X=0, Y=-4.4) ---
        add_rot_cyl(bms["slate"], (0.0, -4.4, 0.42), 2.10, 1.92, 0.84, segs=8)
        add_rot_cyl(bms["trim"], (0.0, -4.4, 0.92), 1.98, 1.88, 0.18, segs=8)
        add_rot_cyl(bms["deck"], (0.0, -4.4, 1.04), 1.68, 1.56, 0.10, segs=16)
        add_ring_torus_approx(bms["cyan"], (0.0, -4.4, 1.68), 1.52, 0.050, segs=28)
        add_ring_torus_approx(bms["cyan"], (0.0, -4.4, 1.86), 0.96, 0.045, segs=24, rot_deg=(14.0, 0.0, 0.0))
        add_rot_cyl(bms["cyan"], (0.0, -4.4, 1.52), 0.36, 0.24, 0.82, segs=16)
        for b_i in range(8):
            ba = math.radians(b_i * 45.0 + 18.0)
            bx = 1.36 * math.cos(ba)
            by = -4.4 + 1.36 * math.sin(ba)
            add_rot_box(bms["amber"], (bx, by, 1.78 + 0.16 * (b_i % 2)), (0.14, 0.14, 0.14), (0, 0, 45.0), 0.02)

        # --- HERO 2: West & East Banked TSF Tactical Dispatch Consoles ---
        for sx, sign_x in ((-9.20, -1.0), (+9.20, +1.0)):
            add_rot_box(bms["slate"], (sx, -5.20, 0.50), (2.20, 6.80, 1.00), bevel=0.04)
            add_rot_box(bms["trim"], (sx, -5.20, 1.04), (2.28, 6.88, 0.08), bevel=0.02)
            add_rot_box(bms["slate"], (sx + sign_x * 0.65, -5.20, 1.52), (0.36, 5.60, 0.92), bevel=0.03)
            add_screen_box(bms["radar"], (sx + sign_x * 0.44, -5.20, 1.52), (0.08, 5.20, 0.72))
            add_rot_box(bms["trim"], (sx + sign_x * 1.48, -5.20, 3.05), (0.20, 6.20, 1.85), bevel=0.03)
            add_screen_box(bms["radar"], (sx + sign_x * 1.35, -5.20, 3.05), (0.08, 5.80, 1.55))

        # Transition Armored Security Archway (Y = +2.0)
        add_rot_box(bms["slate"], (-8.80, +2.00, 2.50), (4.40, 1.20, 5.00), bevel=0.04)
        add_rot_box(bms["slate"], (+8.80, +2.00, 2.50), (4.40, 1.20, 5.00), bevel=0.04)
        add_rot_box(bms["slate"], (-12.00, +2.00, 3.70), (2.60, 0.70, 7.40), bevel=0.04)
        add_rot_box(bms["slate"], (+12.00, +2.00, 3.70), (2.60, 0.70, 7.40), bevel=0.04)
        add_rot_box(bms["slate"], (0.0, +2.00, 6.25), (26.0, 0.85, 2.30), bevel=0.04)
        add_rot_box(bms["trim"], (0.0, +1.82, 4.90), (14.2, 0.85, 0.56), bevel=0.03)
        add_screen_box(bms["sign"], (0.0, +1.36, 4.90), (5.80, 0.08, 0.42))
        for bx in (-5.6, +5.6):
            add_rot_box(bms["amber"], (bx, +1.32, 4.90), (0.42, 0.24, 0.34), bevel=0.02)

        # --- HERO 3: Zone 2 Patrol Refuel & Rearm Gantry Bay ---
        add_rot_box(bms["slate"], (-13.30, +8.0, 3.70), (0.60, 12.6, 7.40), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["slate"], (+13.30, +8.0, 3.70), (0.60, 12.6, 7.40), bevel=0.04, uv_scale=0.14)
        for sx in (-13.78, +13.78):
            add_rot_box(bms["trim"], (sx, +8.0, 3.85), (0.42, 12.2, 0.55), bevel=0.03)
            for ry in (+4.5, +8.5, +12.5):
                add_rot_box(bms["slate"], (sx, ry, 3.70), (0.62, 0.72, 7.55), bevel=0.04)
        for sx, inward in ((-10.20, +1.0), (+10.20, -1.0)):
            add_rot_box(bms["slate"], (sx, +8.60, 0.90), (4.00, 8.00, 1.80), bevel=0.04)
            add_rot_box(bms["hazard"], (sx + inward * 2.04, +8.60, 1.76), (0.16, 8.05, 0.16), bevel=0.01, uv_scale=0.45)
            add_rot_box(bms["trim"], (sx + inward * 1.92, +8.60, 2.75), (0.12, 7.80, 0.12), bevel=0.01)
            for py in (+5.0, +8.6, +12.2):
                add_rot_box(bms["trim"], (sx + inward * 1.92, py, 2.28), (0.14, 0.14, 0.98), bevel=0.01)
            for fy in (+6.6, +10.6):
                add_rot_cyl(bms["trim"], (sx - inward * 0.85, fy, 2.72), 0.56, 0.56, 1.85, segs=16)
                add_rot_box(bms["slate"], (sx + inward * 0.55, fy, 3.20), (2.40, 0.28, 0.28), bevel=0.02)
            # Refuel telemetry console on gantry deck
            add_screen_box(bms["radar"], (sx + inward * 0.85, +8.60, 2.45), (0.16, 1.60, 0.95))
            add_rot_box(bms["amber"], (sx + inward * 1.65, +4.95, 3.45), (0.38, 0.38, 0.42), bevel=0.03)
        add_rot_box(bms["hazard"], (-5.2, +8.4, 0.012), (0.28, 9.6, 0.024), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["hazard"], (+5.2, +8.4, 0.012), (0.28, 9.6, 0.024), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["slate"], (-10.30, +14.15, 3.70), (6.00, 0.80, 7.40), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["slate"], (+10.30, +14.15, 3.70), (6.00, 0.80, 7.40), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["slate"], (0.0, +14.15, 6.65), (26.6, 0.80, 1.50), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["trim"], (0.0, +13.72, 5.82), (15.2, 0.38, 0.38), bevel=0.03)
        for bx in (-6.0, 0.0, +6.0):
            add_rot_box(bms["amber"], (bx, +13.52, 5.56), (0.90, 0.22, 0.18), bevel=0.02)
        add_rot_box(bms["cyan"], (0.0, +14.05, 2.95), (14.4, 0.14, 5.65), bevel=0.01)

        objs = []
        for k, bm in bms.items():
            o = make_clean_obj(f"Mod132_{k}", bm, mats[k], smooth=(k in ("cyan",)))
            if o is not None:
                objs.append(o)
        for cname, cbm, cmat in [
            ("Cutaway_Roof", bm_roof, mats["slate"]),
            ("Cutaway_RoofTrim", bm_roof_trim, mats["trim"]),
            ("Cutaway_RoofLamps", bm_roof_lamps, mats["amber"]),
            ("Cutaway_SouthWall", bm_south, mats["slate"]),
            ("Cutaway_SouthTrim", bm_south_trim, mats["trim"]),
        ]:
            o = make_clean_obj(cname, cbm, cmat)
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    # =========================================================================
    # MODULE 063: Czerka Bonded Cargo Vault & Black-Budget Lab
    # =========================================================================
    def build_mod063(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        nf = fbm(sz, sz, seed=631, octaves=5)

        alb_gun, nrm_gun, orm_gun = make_panel_tex(
            sz, 632, (0.30, 0.31, 0.34), 2.0, (0.50, 0.52, 0.54), 0.34, 0.80, grime_bottom=0.14
        )
        mat_gunmetal = make_pbr_mat("M063_CzkGunmetal", tmp_dir, alb_gun, nrm_gun, orm_gun)

        alb_brs, nrm_brs, orm_brs = make_panel_tex(
            sz, 633, (0.58, 0.48, 0.27), 2.0, (0.66, 0.58, 0.40), 0.28, 0.88, grime_bottom=0.12
        )
        mat_brass = make_pbr_mat("M063_CzkBrass", tmp_dir, alb_brs, nrm_brs, orm_brs)

        tile = (((xx * 5.0) % 1.0 < 0.022) | ((yy * 5.0) % 1.0 < 0.022)).astype(np.float32)
        h_dk = np.clip(0.55 + 0.06 * nf - 0.22 * tile, 0.0, 1.0)
        alb_dk = np.stack(
            [
                np.clip(0.18 + 0.04 * nf - 0.05 * tile, 0.05, 0.38),
                np.clip(0.19 + 0.04 * nf - 0.05 * tile, 0.05, 0.40),
                np.clip(0.22 + 0.04 * nf - 0.05 * tile, 0.06, 0.42),
            ],
            axis=-1,
        )
        orm_dk = np.stack(
            [np.clip(0.96 - 0.30 * tile, 0.52, 1.0), np.clip(0.32 + 0.16 * nf, 0.20, 0.66), np.clip(0.45 - 0.15 * tile, 0.18, 0.68)],
            axis=-1,
        )
        mat_deck = make_pbr_mat("M063_VaultFloor", tmp_dir, alb_dk, height_to_normal(h_dk, 2.0), orm_dk)

        stripe = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5).astype(np.float32)
        stripe_w63 = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 10.0)
        tread_63 = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 16.0) * np.sin((xx - yy) * math.tau * 16.0)
        alb_rg = np.stack(
            [
                np.clip(0.64 * stripe + 0.58 * (1.0 - stripe) - 0.05 * nf, 0.12, 0.70),
                np.clip(0.14 * stripe + 0.46 * (1.0 - stripe) - 0.04 * nf, 0.06, 0.54),
                np.clip(0.10 * stripe + 0.15 * (1.0 - stripe) - 0.03 * nf, 0.05, 0.24),
            ],
            axis=-1,
        )
        orm_rg = np.stack(
            [
                np.clip(0.90 + 0.10 * tread_63, 0.70, 1.0),
                np.clip(0.40 + 0.16 * nf - 0.10 * tread_63, 0.24, 0.74),
                np.clip(0.32 + 0.24 * (1.0 - stripe) + 0.10 * tread_63, 0.18, 0.72),
            ],
            axis=-1,
        )
        h_rg63 = np.clip(0.45 + 0.22 * tread_63 + 0.12 * stripe_w63 + 0.10 * nf, 0.0, 1.0)
        mat_redgold = make_pbr_mat("M063_RedGoldHazard", tmp_dir, alb_rg, height_to_normal(h_rg63, 4.0), orm_rg)

        alb_cr, nrm_cr, orm_cr = make_panel_tex(
            sz, 634, (0.37, 0.36, 0.31), 2.0, (0.54, 0.46, 0.32), 0.48, 0.50, grime_bottom=0.20
        )
        mat_crate = make_pbr_mat("M063_BondedCrate", tmp_dir, alb_cr, nrm_cr, orm_cr)

        mat_stasis = make_emissive_field_mat("M063_StasisField", tmp_dir, (0.20, 0.58, 0.68), (0.64, 0.52, 0.24), alpha=0.44, bands=12.0)
        mat_sign = make_sign_mat("M063_VaultSign", tmp_dir, "VAULT 063", (0.10, 0.04, 0.04), (0.72, 0.56, 0.22), (0.64, 0.16, 0.12))
        mat_lab_holo = make_sign_mat("M063_LabScreen", tmp_dir, "CZK LAB", (0.04, 0.06, 0.09), (0.74, 0.32, 0.18), (0.66, 0.52, 0.22))
        mat_lamp = make_lamp_mat("M063_ClinicalLamp", tmp_dir, (0.70, 0.72, 0.74))

        mats = {
            "deck": mat_deck,
            "gunmetal": mat_gunmetal,
            "brass": mat_brass,
            "redgold": mat_redgold,
            "crate": mat_crate,
            "stasis": mat_stasis,
            "sign": mat_sign,
            "holo": mat_lab_holo,
            "lamp": mat_lamp,
        }
        bms = {k: bmesh.new() for k in mats}
        bm_roof = bmesh.new()
        bm_roof_brs = bmesh.new()
        bm_roof_lamps = bmesh.new()
        bm_south = bmesh.new()
        bm_south_brs = bmesh.new()

        add_rot_box(bms["deck"], (0.0, -5.0, -0.10), (24.6, 14.6, 0.20), bevel=0.01, uv_scale=0.18)
        add_rot_box(bms["deck"], (0.0, +8.0, -0.10), (20.6, 12.6, 0.20), bevel=0.01, uv_scale=0.18)
        add_rot_box(bms["redgold"], (-3.4, -5.0, 0.010), (0.24, 12.4, 0.020), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["redgold"], (+3.4, -5.0, 0.010), (0.24, 12.4, 0.020), bevel=0.005, uv_scale=0.45)
        add_rot_box(bms["redgold"], (0.0, +2.0, 0.012), (9.8, 0.56, 0.024), bevel=0.005, uv_scale=0.45)

        # Perimeter Armored Corporate Vault Walls + Exterior Vault Locking Buttresses & Cryo-Coolers
        add_rot_box(bms["gunmetal"], (-12.30, -5.0, 2.80), (0.60, 14.6, 5.60), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (+12.30, -5.0, 2.80), (0.60, 14.6, 5.60), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (-10.30, +8.0, 3.10), (0.60, 12.6, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (+10.30, +8.0, 3.10), (0.60, 12.6, 6.20), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (0.0, +14.30, 3.10), (21.2, 0.60, 6.20), bevel=0.04, uv_scale=0.14)
        for sx in (-12.78, +12.78):
            add_rot_box(bms["brass"], (sx, -5.0, 2.90), (0.44, 14.2, 0.52), bevel=0.03)
            for ry in (-9.6, -4.8, -0.2):
                add_rot_box(bms["gunmetal"], (sx, ry, 2.80), (0.64, 0.68, 5.75), bevel=0.04)
        for sx in (-10.78, +10.78):
            add_rot_box(bms["redgold"], (sx, +8.0, 3.20), (0.42, 12.2, 0.48), bevel=0.03)
            for ry in (+4.6, +8.4, +12.2):
                add_rot_box(bms["brass"], (sx, ry, 3.10), (0.62, 0.64, 6.35), bevel=0.04)

        for ry in (-9.6, -4.8, -0.2):
            add_rot_box(bms["brass"], (-11.86, ry, 2.80), (0.36, 0.44, 5.45), bevel=0.03)
            add_rot_box(bms["brass"], (+11.86, ry, 2.80), (0.36, 0.44, 5.45), bevel=0.03)
        for ry in (+4.6, +8.4, +12.2):
            add_rot_box(bms["brass"], (-9.86, ry, 3.10), (0.36, 0.44, 6.00), bevel=0.03)
            add_rot_box(bms["brass"], (+9.86, ry, 3.10), (0.36, 0.44, 6.00), bevel=0.03)

        # South Armored Vault Wall + Exterior Brass Bank-Vault Collar (Cutaway!)
        add_rot_box(bm_south, (0.0, -12.30, 2.80), (24.6, 0.60, 5.60), bevel=0.04, uv_scale=0.14)
        add_rot_box(bm_south_brs, (0.0, -12.78, 2.40), (5.80, 0.65, 4.80), bevel=0.05)
        add_rot_box(bm_south_brs, (0.0, -12.72, 5.15), (24.8, 0.44, 0.48), bevel=0.03)
        add_rot_box(bms["brass"], (-1.95, -11.80, 1.85), (0.52, 0.50, 3.70), bevel=0.04)
        add_rot_box(bms["brass"], (+1.95, -11.80, 1.85), (0.52, 0.50, 3.70), bevel=0.04)
        add_rot_box(bms["brass"], (0.0, -11.80, 3.62), (4.65, 0.56, 0.54), bevel=0.04)
        add_screen_box(bms["sign"], (0.0, -11.46, 3.62), (3.10, 0.08, 0.36))
        add_rot_box(bms["redgold"], (0.0, -11.42, 0.012), (3.80, 0.52, 0.024), bevel=0.005, uv_scale=0.45)

        # Ceilings, Rooftop Cryo-Stasis Heat-Exchanger Stacks & Clinical Light Bars (ALL Cutaway_!)
        add_rot_box(bm_roof, (0.0, -5.0, 5.75), (25.2, 14.8, 0.32), bevel=0.03, uv_scale=0.14)
        add_rot_box(bm_roof, (0.0, +8.0, 6.35), (21.2, 12.8, 0.32), bevel=0.03, uv_scale=0.14)
        add_rot_box(bm_roof_brs, (0.0, -5.0, 6.18), (18.0, 5.20, 0.55), bevel=0.04)
        for sx in (-6.80, +6.80):
            for cy in (+6.20, +10.60):
                add_rot_cyl(bm_roof_brs, (sx, cy, 6.95), 1.28, 1.05, 0.92, segs=12)
        for ry in (-8.5, -4.5, -0.5):
            add_rot_box(bm_roof, (0.0, ry, 5.46), (23.6, 0.44, 0.34), bevel=0.02)
            add_rot_box(bm_roof_lamps, (0.0, ry, 5.24), (10.5, 0.24, 0.08), bevel=0.01)
        for ry in (+5.5, +9.5):
            add_rot_box(bm_roof, (0.0, ry, 6.02), (19.6, 0.44, 0.36), bevel=0.02)
            add_rot_box(bm_roof_lamps, (0.0, ry, 5.78), (9.5, 0.26, 0.08), bevel=0.01)

        # --- HERO 1: West & East Towering Magnetic Container Racks ---
        for sx in (-9.40, +9.40):
            for cy in (-7.60, -1.80):
                for dx in (-1.55, +1.55):
                    for dy in (-2.15, +2.15):
                        add_rot_box(bms["gunmetal"], (sx + dx, cy + dy, 2.05), (0.22, 0.22, 4.10), bevel=0.02)
                for sz_h in (0.14, 1.95, 3.85):
                    add_rot_box(bms["brass"], (sx, cy, sz_h), (3.35, 4.55, 0.16), bevel=0.02)
                for cz in (1.02, 2.88):
                    add_rot_box(bms["crate"], (sx, cy - 1.05, cz), (2.75, 1.75, 1.48), bevel=0.05, uv_scale=0.30)
                    add_rot_box(bms["redgold"], (sx, cy - 1.05, cz), (2.82, 0.22, 1.54), bevel=0.02, uv_scale=0.45)
                    add_rot_box(bms["crate"], (sx, cy + 1.05, cz), (2.65, 1.65, 1.44), (0, 0, 2.5), 0.05, uv_scale=0.30)
                    add_rot_box(bms["brass"], (sx, cy + 1.05, cz), (2.72, 0.20, 1.50), (0, 0, 2.5), 0.02)

        # Transition Vault Archway into Restricted Black-Budget Lab
        add_rot_box(bms["gunmetal"], (-8.20, +2.00, 2.80), (6.40, 1.25, 5.60), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (+8.20, +2.00, 2.80), (6.40, 1.25, 5.60), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["gunmetal"], (0.0, +2.00, 5.15), (21.0, 0.85, 2.10), bevel=0.04, uv_scale=0.14)
        add_rot_box(bms["brass"], (0.0, +1.80, 4.20), (10.8, 0.90, 0.56), bevel=0.04)
        add_screen_box(bms["sign"], (0.0, +1.32, 4.20), (4.80, 0.08, 0.38))

        # --- HERO 2: 4 Cylindrical Stasis Containment Chambers (Zone 2 Lab) ---
        for sx in (-6.80, +6.80):
            for cy in (+6.20, +10.60):
                add_rot_cyl(bms["gunmetal"], (sx, cy, 0.34), 1.48, 1.38, 0.68, segs=8)
                add_rot_cyl(bms["brass"], (sx, cy, 0.78), 1.42, 1.34, 0.22, segs=16)
                add_rot_cyl(bms["stasis"], (sx, cy, 2.38), 1.12, 1.12, 3.00, segs=20)
                add_rot_cyl(bms["gunmetal"], (sx, cy, 2.38), 0.44, 0.32, 1.72, segs=12)
                add_ring_torus_approx(bms["brass"], (sx, cy, 2.38), 0.62, 0.06, segs=16, rot_deg=(28.0, 0.0, 0.0))
                add_ring_torus_approx(bms["lamp"], (sx, cy, 1.65), 0.72, 0.04, segs=16)
                add_ring_torus_approx(bms["lamp"], (sx, cy, 3.12), 0.72, 0.04, segs=16)
                for r_i in range(4):
                    ra = math.radians(r_i * 90.0 + 45.0)
                    add_rot_box(bms["gunmetal"], (sx + 1.24 * math.cos(ra), cy + 1.24 * math.sin(ra), 2.38), (0.20, 0.20, 3.20), (0, 0, r_i * 90.0 + 45.0), 0.02)
                add_rot_cyl(bms["brass"], (sx, cy, 4.02), 1.36, 1.18, 0.36, segs=16)
                add_rot_cyl(bms["gunmetal"], (sx, cy, 4.38), 0.96, 0.72, 0.42, segs=16)
                add_rot_cyl(bms["brass"], (sx, cy, 5.15), 0.22, 0.22, 1.35, segs=12)

        # --- HERO 3: North Classified Research Mainframe Console Bank ---
        add_rot_box(bms["gunmetal"], (0.0, +12.85, 0.52), (7.60, 1.50, 1.04), bevel=0.04)
        add_rot_box(bms["brass"], (0.0, +12.85, 1.08), (7.72, 1.58, 0.10), bevel=0.02)
        add_rot_box(bms["gunmetal"], (0.0, +13.55, 2.45), (7.80, 0.52, 2.65), bevel=0.04)
        add_screen_box(bms["holo"], (0.0, +13.24, 2.55), (6.80, 0.08, 1.95))
        add_rot_box(bms["redgold"], (-3.65, +13.22, 2.55), (0.24, 0.16, 2.25), bevel=0.02, uv_scale=0.45)
        add_rot_box(bms["redgold"], (+3.65, +13.22, 2.55), (0.24, 0.16, 2.25), bevel=0.02, uv_scale=0.45)

        objs = []
        for k, bm in bms.items():
            o = make_clean_obj(f"Mod063_{k}", bm, mats[k], smooth=(k in ("stasis",)))
            if o is not None:
                objs.append(o)
        for cname, cbm, cmat in [
            ("Cutaway_Roof", bm_roof, mats["gunmetal"]),
            ("Cutaway_RoofTrim", bm_roof_brs, mats["brass"]),
            ("Cutaway_RoofLamps", bm_roof_lamps, mats["lamp"]),
            ("Cutaway_SouthWall", bm_south, mats["gunmetal"]),
            ("Cutaway_SouthTrim", bm_south_brs, mats["brass"]),
        ]:
            o = make_clean_obj(cname, cbm, cmat)
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    builders = {
        "pr_cit_mod099": build_mod099,
        "pr_cit_mod118": build_mod118,
        "pr_cit_mod132": build_mod132,
        "pr_cit_mod063": build_mod063,
    }
    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pr_cit_offgrid_tex_") as td:
        tmp_root = Path(td)
        for key, fn in builders.items():
            if only is not None and key not in only:
                continue
            sub = tmp_root / key
            sub.mkdir(parents=True, exist_ok=True)
            fn(models_dir / f"{key}.glb", sub)


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(
        description="Build walk-around 3D PBR room GLBs for Citadel Off-Grid Modules 099, 118, 132, 063."
    )
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"), help="Output pack directory (inside worktree)")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Optional env_models.toml fragment output")
    ap.add_argument("--only", type=str, default=None, help="Comma-separated subset of pr_cit_mod{099,118,132,063}")
    ap.add_argument("--check-layout", action="store_true", help="Verify spatial clearances without Blender")
    args = ap.parse_args(argv)

    verify_layout_clearances()
    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml)
    if args.check_layout:
        return

    only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
    _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
