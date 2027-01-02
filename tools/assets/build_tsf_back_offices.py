#!/usr/bin/env python3
"""
Project Redemption -- `202tel` (Entertainment Module 081) TSF HQ Back Offices &
Adjoining TSF Patrol Shuttle Hangar Clean-Room 3951 BBY Asset & Layout Builder
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`,
0% inverted UVs, 0 red backfaces, zero retail KOTOR II files modified)

Geometry Contract (aligned 1:1 with `engine/sim/src/telos_tsf_dispatch.rs`):
  1. `pack/models/pr_tsf_wing_glb.glb` (world anchor `[-120.0, 80.0, 12.9400]`):
     - Completely clear of all vanilla `202tel01..13` rooms (`X in [-43.4..126.7]`, `Y in [-70.7..38.3]`).
     - **Zone 1 -- TSF HQ Back Offices (`X in [-9..+9], Y in [-13..+1], H = 4.6 m`):**
       Citadel brushed durasteel deck, slate & burnt-ochre TSF security bulkheads, Officer Mei-Lin Korr's
       curved Dispatch Command Desk, backlit Citadel Station Transit Topology wall schematic
       (`Residential 082 <-> Entertainment 081 [TSF HQ] <-> Docking 126`), analyst stations, and exit arch.
     - **Zone 2 -- Pressurized Hangar Vestibule (`X in [-3..+3], Y in [+1..+5], H = 4.2 m`):**
       Chamfered octagonal Citadel blast archways with hazard chevron striping & Aurebesh `TSF HANGAR` sign.
     - **Zone 3 -- Adjoining TSF Shuttle Hangar (`X in [-13..+13], Y in [+5..+27], H = 9.2 m`):**
       Industrial steel grating floor with 3 painted landing pads, 3 sculpted 3951 BBY TSF patrol craft
       (centerpiece TSF *Aegis-IV* Patrol Cutter + flanking rapid-response shuttles *Citadel-Two* &
       *Citadel-Three*), overhead gantry crane trusses, deck fuel umbilicals, and a glowing cyan
       magnetic orbital containment bay portal overlooking Telos IV space.
  2. `pack/models/pr_tsf_arch_glb.glb` (world anchor `[-36.80, -33.20, 12.9304]`):
     - Compact TSF Security Service Access Bulkhead Archway positioned cleanly at `202tel01`'s far-west
       corridor crates dead-end (verified clear of `WP_guard_12`, `Bench2`, `d_Station`, and Inspector Varek).
  3. `--check-layout`: Runs standalone in plain Python (no Blender required) to mathematically verify
     every collider, doorway, NPC, terminal, and vanilla `202tel` room clearance!
  4. `--emit-toml PATH`: Emits a clean declarative `env_models.toml` manifest snippet.

Usage:
  python tools/assets/build_tsf_back_offices.py --check-layout
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_tsf_back_offices.py -- --pack-dir pack [--only pr_tsf_wing_glb,pr_tsf_arch_glb] [--emit-toml path]
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import numpy as np

# ---------------------------------------------------------------------------
# 1. Verified `202tel` Spatial Ground Truth & Shared Constants
#    (Synced 1:1 with `engine/sim/src/telos_tsf_dispatch.rs`)
# ---------------------------------------------------------------------------

ANCHOR_PORTAL = (-36.80, -33.20, 12.9304)
ANCHOR_WING = (-120.00, 80.00, 12.9400)

# Vanilla `202tel01..13` global bounding envelope (for zero-overlap room separation check)
VANILLA_202TEL_BOUNDS = {
    "x_min": -43.5,
    "x_max": 127.0,
    "y_min": -71.0,
    "y_max": 38.5,
}

# Verified `202tel01` / `202tel08` waypoints, doors & NPCs near the far-west crates dead-end
PROMENADE_CLEARANCE_TARGETS = [
    ("WP_guard_12", -39.44, -33.79, 1.35),
    ("WP_guard_11", -38.94, -39.60, 2.00),
    ("n_tsfgf", -39.31, -33.99, 1.35),
    ("Bench2_east_edge", -40.01, -35.00, 1.80),
    ("d_Station", -30.28, -36.00, 5.00),
    ("TSF_PROMENADE_RETURN", -36.80, -34.40, 0.75),
    ("pr_pir_varek_202tel08", -24.00, -15.00, 15.00),
]

# Interactive positions inside `pr_tsf_wing` (world coords -> relative to ANCHOR_WING)
WING_CLEARANCE_TARGETS = [
    ("TSF_WING_ENTRY_POS", -120.00, 69.20, 1.05),
    ("TSF_WING_EXIT_POS", -120.00, 67.60, 0.55),
    ("TSF_KORR_POS", -116.20, 74.80, 0.85),
    ("TSF_OPSTERM_POS", -120.00, 77.60, 0.65),
    ("Vestibule_Center", -120.00, 83.00, 1.80),
    ("TSF_HANGAR_TERM_POS", -120.00, 88.20, 0.75),
    ("TSF_DECK_OFFICER_POS", -124.40, 87.80, 0.90),
]

# Local OBB colliders `[cx, cy, hx, hy, yaw_deg, z0, z1]` (relative to each asset anchor)
PORTAL_ARCH_COLLIDERS: list[list[float]] = [
    # Left & right arch jambs framing the 1.44 m clear portal opening (clear of n_tsfgf & WP_guard_12!)
    [-0.92, 0.00, 0.20, 0.28, 0.0, 0.0, 2.95],
    [+0.92, 0.00, 0.20, 0.28, 0.0, 0.0, 2.95],
]

WING_INTERIOR_COLLIDERS: list[list[float]] = [
    # Officer Mei-Lin Korr's curved Dispatch Command Desk (east-north of Korr, leaving >= 1.1 m clear!)
    [+5.85, -3.55, 1.45, 0.80, -25.0, 0.0, 1.25],
    # West Back-Office Analyst Desk Banks
    [-6.90, -8.50, 1.35, 0.90, 0.0, 0.0, 1.15],
    [-6.90, -4.50, 1.35, 0.90, 0.0, 0.0, 1.15],
    # East Back-Office Security Filing & Lockers
    [+7.60, -9.50, 0.75, 1.80, 0.0, 0.0, 2.30],
    # Centerpiece TSF Aegis-IV Patrol Cutter parked on Center Hangar Pad (local Y = +18.2)
    [+0.00, +18.20, 3.30, 5.20, 0.0, 0.0, 3.60],
    # West TSF Rapid-Response Shuttle "Citadel-Two" (local [-8.2, +16.8])
    [-8.20, +16.80, 2.60, 4.40, 8.0, 0.0, 3.20],
    # East TSF Rapid-Response Shuttle "Citadel-Three" (local [+8.2, +16.8])
    [+8.20, +16.80, 2.60, 4.40, -8.0, 0.0, 3.20],
]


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


def verify_layout_clearances() -> None:
    """Mathematically verifies zero room collision with vanilla `202tel01..13` and full walkable
    clearances around all NPCs, doors, terminals, waypoints, and parked TSF patrol shuttles."""
    # 1. Verify entire `pr_tsf_wing` envelope clears all vanilla `202tel01..13` rooms by >= 40 m!
    wing_x_min, wing_x_max = ANCHOR_WING[0] - 13.5, ANCHOR_WING[0] + 13.5
    wing_y_min, wing_y_max = ANCHOR_WING[1] - 13.5, ANCHOR_WING[1] + 27.5
    dx_gap = VANILLA_202TEL_BOUNDS["x_min"] - wing_x_max
    dy_gap = wing_y_min - VANILLA_202TEL_BOUNDS["y_max"]
    assert dx_gap > 50.0 and dy_gap > 25.0, (
        f"pr_tsf_wing overlaps vanilla 202tel! dx_gap={dx_gap:.2f}m, dy_gap={dy_gap:.2f}m"
    )

    # 2. Verify portal arch colliders clear all `202tel01` waypoints, doors, benches, and NPCs!
    px0, py0, _ = ANCHOR_PORTAL
    for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(PORTAL_ARCH_COLLIDERS):
        wx, wy = px0 + cx, py0 + cy
        for name, tx, ty, min_r in PROMENADE_CLEARANCE_TARGETS:
            d = _dist_point_to_obb(tx, ty, wx, wy, hx, hy, yaw_deg)
            assert d >= min_r, (
                f"[pr_tsf_arch_glb] Collider #{idx} ({wx:.2f},{wy:.2f}) violates {name} ({tx:.2f},{ty:.2f}): {d:.2f}m < {min_r:.2f}m"
            )

    # 3. Verify interior furniture & 3 parked TSF patrol shuttles clear all NPCs, terminals & walkway!
    wx0, wy0, _ = ANCHOR_WING
    for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(WING_INTERIOR_COLLIDERS):
        wx, wy = wx0 + cx, wy0 + cy
        for name, tx, ty, min_r in WING_CLEARANCE_TARGETS:
            d = _dist_point_to_obb(tx, ty, wx, wy, hx, hy, yaw_deg)
            assert d >= min_r, (
                f"[pr_tsf_wing_glb] Collider #{idx} ({wx:.2f},{wy:.2f}) violates {name} ({tx:.2f},{ty:.2f}): {d:.2f}m < {min_r:.2f}m"
            )

    # 4. Verify unobstructed center aisle along X = ANCHOR_WING[0] from Y = 68.5..91.0 (Exit -> Ops -> Vestibule -> Hangar Apron)
    for y_sample in range(69, 92):
        for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(WING_INTERIOR_COLLIDERS):
            d = _dist_point_to_obb(wx0, float(y_sample), wx0 + cx, wy0 + cy, hx, hy, yaw_deg)
            assert d >= 1.50, (
                f"[pr_tsf_wing_glb] Center aisle blocked at ({wx0:.1f},{y_sample}) by collider #{idx}: {d:.2f}m"
            )

    print(
        f"[LAYOUT PASS] pr_tsf_wing cleared vanilla 202tel by ({dx_gap:.1f}m X, {dy_gap:.1f}m Y); "
        f"{len(PORTAL_ARCH_COLLIDERS)} portal + {len(WING_INTERIOR_COLLIDERS)} wing colliders verified."
    )


def emit_env_models_toml(out_path: Path) -> None:
    """Emits a clean `env_models.toml` manifest snippet matching `build_czerka_office_overhaul.py`."""
    lines = [
        "# Generated by tools/assets/build_tsf_back_offices.py",
        "# Clean-room 3951 BBY `202tel` TSF HQ Back Offices & Patrol Shuttle Hangar (`odyssey_z_up = true`)",
        "",
        "[models]",
        'pr_tsf_wing_glb = "models/pr_tsf_wing_glb.glb"',
        'pr_tsf_arch_glb = "models/pr_tsf_arch_glb.glb"',
        "",
        "# Spatial anchors synced 1:1 with `engine/sim/src/telos_tsf_dispatch.rs`:",
        f"#   TSF_PORTAL_POS  = [{ANCHOR_PORTAL[0]:.2f}, {ANCHOR_PORTAL[1]:.2f}, {ANCHOR_PORTAL[2]:.4f}]  (202tel01 far-west dead-end)",
        f"#   TSF_WING_CENTER = [{ANCHOR_WING[0]:.2f}, {ANCHOR_WING[1]:.2f}, {ANCHOR_WING[2]:.4f}]  (pr_tsf_wing adjoining room)",
        "",
    ]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="utf-8")
    print(f"[EMIT TOML] wrote {out_path}")


# ---------------------------------------------------------------------------
# 2. Clean-Room Blender 4.5 PBR Geometry & Texture Builders
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix

    assets_dir = str(Path(__file__).resolve().parent)
    if assets_dir not in sys.path:
        sys.path.insert(0, assets_dir)

    from build_env_pbr_lib import (
        _draw_seg,
        add_beveled_box,
        add_cylinder,
        auto_box_uv,
        brushed_noise,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_pbr_mat,
        render_aurebesh_text,
    )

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
        uv_scale: float = 0.45,
    ) -> None:
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=bevel,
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
        """Creates a display/sign box with exact [0..1] x [0..1] UVs on every face so Aurebesh graphics align cleanly."""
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
        radius: float,
        depth: float,
        segs: int = 24,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.65,
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=radius,
            r2=radius,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            cyl_uv=False,
            uv_scale=uv_scale,
        )

    def build_tsf_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
        """Builds strictly bloom-safe (<= 0.79 sRGB) 3951 BBY Citadel Station TSF PBR materials."""
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)

        # 1. Brushed Citadel Slate-Steel Bulkhead (`tel_hw` / TSF precinct palette)
        bn = brushed_noise(sz, sz, seed=3951, horiz=True)
        seams = (
            ((np.abs(yy - 0.04) < 0.008) | (np.abs(yy - 0.50) < 0.008) | (np.abs(yy - 0.96) < 0.008))
            | ((np.abs(xx - 0.04) < 0.008) | (np.abs(xx - 0.50) < 0.008))
        ).astype(np.float32)
        h_wall = np.clip(0.55 + 0.14 * bn - 0.35 * seams, 0.0, 1.0)
        alb_wall = np.stack(
            [
                np.clip(0.24 + 0.08 * bn - 0.10 * seams, 0.05, 0.78),
                np.clip(0.29 + 0.09 * bn - 0.10 * seams, 0.05, 0.78),
                np.clip(0.33 + 0.09 * bn - 0.10 * seams, 0.05, 0.78),
            ],
            axis=-1,
        )
        orm_wall = np.stack(
            [
                np.clip(1.0 - 0.28 * seams, 0.65, 1.0),
                np.clip(0.46 + 0.14 * bn + 0.12 * seams, 0.32, 0.80),
                np.full((sz, sz), 0.72, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_bulkhead = make_pbr_mat(
            "TSF_Bulkhead_Slate", tmp_dir, alb_wall, normal=height_to_normal(h_wall, 2.2), orm=orm_wall
        )

        # 2. Citadel Station Burnt-Ochre TSF Architectural Trim (`tel_hw10` accent!)
        bn_o = brushed_noise(sz, sz, seed=4081, horiz=True)
        nf_o = fbm(sz, sz, seed=4089, octaves=5)
        ox = (xx * 2.0) % 1.0
        oy = (yy * 2.0) % 1.0
        o_bev = np.clip(np.minimum(ox, 1.0 - ox) / 0.08, 0.0, 1.0) * np.clip(
            np.minimum(oy, 1.0 - oy) / 0.08, 0.0, 1.0
        )
        o_flute = 0.5 + 0.5 * np.sin(yy * math.tau * 10.0)
        h_ochre = np.clip(0.36 + 0.28 * o_bev + 0.18 * o_flute + 0.12 * bn_o + 0.10 * nf_o, 0.0, 1.0)
        alb_ochre = np.stack(
            [
                np.clip(0.54 + 0.08 * bn_o - 0.07 * (1.0 - o_bev), 0.10, 0.72),
                np.clip(0.35 + 0.06 * bn_o - 0.05 * (1.0 - o_bev), 0.08, 0.66),
                np.clip(0.15 + 0.04 * bn_o - 0.03 * (1.0 - o_bev), 0.05, 0.40),
            ],
            axis=-1,
        )
        orm_ochre = np.stack(
            [
                np.clip(0.78 + 0.20 * o_bev, 0.52, 1.0),
                np.clip(0.40 + 0.16 * bn_o + 0.14 * (1.0 - o_bev), 0.28, 0.78),
                np.clip(0.58 - 0.16 * (1.0 - o_bev) + 0.08 * nf_o, 0.32, 0.78),
            ],
            axis=-1,
        )
        mat_ochre = make_pbr_mat(
            "TSF_Citadel_Ochre", tmp_dir, alb_ochre, normal=height_to_normal(h_ochre, 4.0), orm=orm_ochre
        )

        # 3. Industrial Hangar & Office Deck Grating (dark gunmetal steel with beveled tread grid)
        fn = fbm(sz, sz, seed=2021, octaves=5)
        tx_g = (xx * 8.0) % 1.0
        ty_g = (yy * 8.0) % 1.0
        gx = (tx_g < 0.08) | (ty_g < 0.08)
        g_bev = np.clip(np.minimum(tx_g, 1.0 - tx_g) / 0.14, 0.0, 1.0) * np.clip(
            np.minimum(ty_g, 1.0 - ty_g) / 0.14, 0.0, 1.0
        )
        tread_wave = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 18.0) * np.sin((xx - yy) * math.tau * 18.0)
        tread = (((xx * 32.0) % 1.0 < 0.22) & ((yy * 32.0) % 1.0 < 0.22)).astype(np.float32)
        h_deck = np.clip(0.32 + 0.28 * g_bev + 0.22 * tread_wave + 0.10 * fn - 0.18 * gx.astype(np.float32), 0.0, 1.0)
        alb_deck = np.stack(
            [
                np.clip(0.16 + 0.05 * fn - 0.06 * gx + 0.03 * tread, 0.04, 0.50),
                np.clip(0.18 + 0.05 * fn - 0.06 * gx + 0.03 * tread, 0.04, 0.52),
                np.clip(0.21 + 0.05 * fn - 0.06 * gx + 0.03 * tread, 0.05, 0.56),
            ],
            axis=-1,
        )
        orm_deck = np.stack(
            [
                np.clip(0.74 + 0.24 * g_bev - 0.22 * gx.astype(np.float32), 0.45, 1.0),
                np.clip(0.46 + 0.18 * fn + 0.12 * (1.0 - g_bev), 0.30, 0.84),
                np.clip(0.70 - 0.18 * (1.0 - g_bev) + 0.08 * tread_wave, 0.36, 0.86),
            ],
            axis=-1,
        )
        mat_deck = make_pbr_mat(
            "TSF_Deck_Grate", tmp_dir, alb_deck, normal=height_to_normal(h_deck, 4.2), orm=orm_deck
        )

        # 4. Hangar Hazard Striping (charcoal + warm Republic ochre-yellow treadplate chevrons)
        diag = (((xx + yy) * 6.0) % 1.0 < 0.45).astype(np.float32)
        diag_wave = 0.5 + 0.5 * np.sin((xx + yy) * math.tau * 6.0)
        scuff_h = np.clip((fn - 0.50) * 2.6, 0.0, 1.0)
        alb_haz = np.stack(
            [
                np.clip((0.14 + 0.54 * diag) * (1.0 - 0.28 * scuff_h) + 0.22 * scuff_h, 0.05, 0.70),
                np.clip((0.14 + 0.38 * diag) * (1.0 - 0.28 * scuff_h) + 0.20 * scuff_h, 0.05, 0.56),
                np.clip((0.15 - 0.05 * diag) * (1.0 - 0.20 * scuff_h) + 0.18 * scuff_h, 0.05, 0.30),
            ],
            axis=-1,
        )
        orm_haz = np.stack(
            [
                np.clip(0.86 + 0.14 * tread_wave, 0.65, 1.0),
                np.clip(0.52 + 0.18 * fn - 0.16 * scuff_h, 0.28, 0.82),
                np.clip(0.18 + 0.34 * scuff_h + 0.10 * tread_wave, 0.12, 0.68),
            ],
            axis=-1,
        )
        h_haz = np.clip(0.42 + 0.22 * tread_wave + 0.14 * diag_wave + 0.10 * fn, 0.0, 1.0)
        mat_hazard = make_pbr_mat(
            "TSF_Hazard_Stripe", tmp_dir, alb_haz, normal=height_to_normal(h_haz, 4.0), orm=orm_haz
        )

        # 5. TSF Patrol Shuttle Armored Hull (clean pearl-grey & slate military durasteel)
        bn_s = brushed_noise(sz, sz, seed=4126, horiz=False)
        nf_s = fbm(sz, sz, seed=4133, octaves=5)
        sx_h = (xx * 4.0) % 1.0
        sy_h = (yy * 4.0) % 1.0
        panel_line = ((np.abs(sx_h - 0.5) > 0.48) | (np.abs(sy_h - 0.5) > 0.48)).astype(np.float32)
        hull_bev = np.clip(np.minimum(sx_h, 1.0 - sx_h) / 0.09, 0.0, 1.0) * np.clip(
            np.minimum(sy_h, 1.0 - sy_h) / 0.09, 0.0, 1.0
        )
        hull_rib = 0.5 + 0.5 * np.sin(xx * math.tau * 8.0) * np.sin(yy * math.tau * 8.0)
        h_hull = np.clip(0.36 + 0.28 * hull_bev + 0.14 * hull_rib + 0.12 * bn_s + 0.08 * nf_s - 0.18 * panel_line, 0.0, 1.0)
        alb_hull = np.stack(
            [
                np.clip(0.38 + 0.07 * bn_s - 0.14 * panel_line - 0.04 * (1.0 - hull_bev), 0.08, 0.72),
                np.clip(0.41 + 0.07 * bn_s - 0.14 * panel_line - 0.04 * (1.0 - hull_bev), 0.08, 0.72),
                np.clip(0.44 + 0.07 * bn_s - 0.14 * panel_line - 0.04 * (1.0 - hull_bev), 0.09, 0.72),
            ],
            axis=-1,
        )
        orm_hull = np.stack(
            [
                np.clip(0.76 + 0.22 * hull_bev - 0.20 * panel_line, 0.52, 1.0),
                np.clip(0.32 + 0.16 * (1.0 - bn_s) + 0.14 * (1.0 - hull_bev), 0.22, 0.72),
                np.clip(0.84 - 0.18 * (1.0 - hull_bev) - 0.10 * panel_line, 0.52, 0.92),
            ],
            axis=-1,
        )
        mat_shuttle_hull = make_pbr_mat(
            "TSF_Shuttle_Hull", tmp_dir, alb_hull, normal=height_to_normal(h_hull, 4.0), orm=orm_hull
        )

        # 6. Tinted Armored Cockpit Glazing
        alb_glass = np.full((sz, sz, 3), [0.06, 0.12, 0.18], dtype=np.float32)
        orm_glass = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.full((sz, sz), 0.16, dtype=np.float32),
                np.full((sz, sz), 0.25, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_glass = make_pbr_mat(
            "TSF_Canopy_Glass",
            tmp_dir,
            alb_glass,
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm_glass,
        )

        # 7. Citadel Transit Topology Holo-Schematic (`082 <-> 081 TSF HQ <-> 126` + Aurebesh!)
        canvas = np.full((sz, sz, 3), [0.03, 0.08, 0.14], dtype=np.float32)
        canvas[::4, :, :] *= 1.35
        canvas[:10, :, :] = [0.16, 0.60, 0.72]
        canvas[-10:, :, :] = [0.16, 0.60, 0.72]
        canvas[:, :10, :] = [0.16, 0.60, 0.72]
        canvas[:, -10:, :] = [0.16, 0.60, 0.72]
        # Draw 2 orbital transit spines: Left (082 Residential) <-> Center (081 TSF HQ) <-> Right (126 Docking)
        seg_a = np.zeros((sz, sz), dtype=np.float32)
        _draw_seg(seg_a, xx, yy, (0.20, 0.52), (0.50, 0.52), 0.012)
        canvas[seg_a > 0.4] = [0.20, 0.68, 0.72]
        seg_b = np.zeros((sz, sz), dtype=np.float32)
        _draw_seg(seg_b, xx, yy, (0.50, 0.52), (0.80, 0.52), 0.012)
        canvas[seg_b > 0.4] = [0.72, 0.50, 0.18]
        # Module rings
        for cx_m, cy_m, r_m, col in [
            (0.20, 0.52, 0.09, (0.22, 0.64, 0.72)),  # 082 Residential
            (0.50, 0.52, 0.12, (0.72, 0.48, 0.16)),  # 081 Entertainment + TSF HQ (Central Hub!)
            (0.80, 0.52, 0.09, (0.22, 0.70, 0.60)),  # 126 Docking
        ]:
            dist = np.sqrt((xx - cx_m) ** 2 + (yy - cy_m) ** 2)
            canvas[np.abs(dist - r_m) < 0.012] = col
        # Aurebesh header banner: "TSF OPS"
        mask_txt = render_aurebesh_text(sz, sz, "TSF OPS", 0.14, 0.86, 0.74, 0.90, stroke=0.008)
        canvas[mask_txt > 0.4] = [0.72, 0.54, 0.20]
        scan_h = 0.5 + 0.5 * np.sin(yy * math.tau * 30.0)
        orm_holo = np.stack(
            [
                np.clip(0.88 + 0.12 * scan_h, 0.72, 1.0),
                np.clip(0.22 + 0.16 * fn + 0.08 * scan_h, 0.14, 0.52),
                np.clip(0.06 + 0.14 * (1.0 - scan_h), 0.04, 0.26),
            ],
            axis=-1,
        )
        mat_holo = make_pbr_mat(
            "TSF_Holo_Topology",
            tmp_dir,
            np.clip(canvas, 0.0, 0.72),
            normal=height_to_normal(np.clip(0.5 + 0.14 * scan_h + 0.12 * mask_txt, 0.0, 1.0), 2.8),
            orm=orm_holo,
            emissive=np.clip(canvas * 0.94, 0.0, 0.72),
            emissive_strength=0.68,
        )

        # 8. Glowing Cyan Containment Field / TSF Status Beacon (bloom-safe + wave/grid micro-relief)
        wave = 0.5 + 0.5 * np.sin(yy * math.tau * 10.0)
        wave_x = 0.5 + 0.5 * np.sin(xx * math.tau * 8.0 + np.cos(yy * math.tau * 4.0) * 0.5)
        grid_c = np.clip((np.maximum(np.abs((xx * 8.0) % 1.0 - 0.5), np.abs((yy * 8.0) % 1.0 - 0.5)) - 0.36) / 0.14, 0.0, 1.0)
        alb_cyan = np.stack(
            [
                np.clip(0.12 + 0.06 * grid_c, 0.04, 0.72),
                np.clip(0.54 + 0.14 * wave + 0.06 * grid_c, 0.0, 0.72),
                np.clip(0.62 + 0.10 * wave + 0.06 * grid_c, 0.0, 0.72),
            ],
            axis=-1,
        )
        orm_cyan = np.stack(
            [
                np.clip(0.86 + 0.14 * wave, 0.70, 1.0),
                np.clip(0.16 + 0.20 * (1.0 - wave) + 0.12 * grid_c, 0.12, 0.56),
                np.clip(0.06 + 0.16 * grid_c + 0.06 * wave_x, 0.04, 0.30),
            ],
            axis=-1,
        )
        h_cyan = np.clip(0.46 + 0.24 * wave + 0.16 * wave_x + 0.14 * grid_c, 0.0, 1.0)
        mat_cyan = make_pbr_mat(
            "TSF_Cyan_Field",
            tmp_dir,
            alb_cyan,
            normal=height_to_normal(h_cyan, 3.8),
            orm=orm_cyan,
            emissive=np.clip(alb_cyan * 0.96, 0.0, 0.72),
            emissive_strength=0.70,
        )

        # 9. Aurebesh Sign Header ("TSF HANGAR") with crisp border & scanlines
        sign = np.full((sz, sz, 3), [0.05, 0.09, 0.14], dtype=np.float32)
        sign[::4, :, :] *= 1.25
        sign[:14, :, :] = [0.64, 0.44, 0.16]
        sign[-14:, :, :] = [0.64, 0.44, 0.16]
        sign[:, :14, :] = [0.64, 0.44, 0.16]
        sign[:, -14:, :] = [0.64, 0.44, 0.16]
        sign_mask = render_aurebesh_text(sz, sz, "TSF HANGAR", 0.06, 0.94, 0.24, 0.76, stroke=0.011)
        sign[sign_mask > 0.35] = [0.72, 0.56, 0.20]
        mat_sign = make_pbr_mat(
            "TSF_Aurebesh_Sign",
            tmp_dir,
            sign,
            normal=height_to_normal(np.clip(0.5 + 0.14 * scan_h + 0.14 * sign_mask, 0.0, 1.0), 2.8),
            orm=orm_holo,
            emissive=np.clip(sign * 0.92, 0.0, 0.72),
            emissive_strength=0.68,
        )

        return {
            "bulkhead": mat_bulkhead,
            "ochre": mat_ochre,
            "deck": mat_deck,
            "hazard": mat_hazard,
            "hull": mat_shuttle_hull,
            "glass": mat_glass,
            "holo": mat_holo,
            "cyan": mat_cyan,
            "sign": mat_sign,
        }

    def add_patrol_shuttle(
        bms: dict[str, bmesh.types.BMesh],
        cx: float,
        cy: float,
        yaw_deg: float,
        is_aegis_cutter: bool,
    ) -> None:
        """Sculpts a clean-room 3951 BBY TSF Patrol Craft grounded flush on landing struts at Z=0."""
        rad = math.radians(yaw_deg)
        c_y, s_y = math.cos(rad), math.sin(rad)

        def to_world(lx: float, ly: float, lz: float) -> tuple[float, float, float]:
            return (cx + lx * c_y - ly * s_y, cy + lx * s_y + ly * c_y, lz)

        scale_len = 1.18 if is_aegis_cutter else 0.96
        scale_wid = 1.12 if is_aegis_cutter else 0.94

        # Landing skids & gear struts (flush at Z = 0.0)
        for sx in (-1.35 * scale_wid, 1.35 * scale_wid):
            add_rot_box(bms["bulkhead"], to_world(sx, 0.0, 0.14), (0.32, 4.4 * scale_len, 0.28), (0, 0, yaw_deg), 0.03)
            for sy in (-1.35 * scale_len, 1.35 * scale_len):
                add_rot_box(bms["bulkhead"], to_world(sx * 0.85, sy, 0.66), (0.24, 0.34, 0.90), (0, 0, yaw_deg), 0.02)

        # Primary fuselage spine & swept prow (pointing +Y toward north hangar bay!)
        add_rot_box(
            bms["hull"],
            to_world(0.0, -0.35 * scale_len, 1.68),
            (2.45 * scale_wid, 5.20 * scale_len, 1.48),
            (0, 0, yaw_deg),
            0.09,
        )
        add_rot_box(
            bms["hull"],
            to_world(0.0, 2.75 * scale_len, 1.46),
            (1.72 * scale_wid, 2.25 * scale_len, 0.96),
            (-6.0, 0.0, yaw_deg),
            0.07,
        )
        # Cockpit armored canopy glazing
        add_rot_box(
            bms["glass"],
            to_world(0.0, 2.05 * scale_len, 2.18),
            (1.38 * scale_wid, 1.55 * scale_len, 0.56),
            (-16.0, 0.0, yaw_deg),
            0.04,
        )
        # TSF burnt-ochre livery racing stripes & dorsal stabilizer fin
        add_rot_box(
            bms["ochre"],
            to_world(0.0, -0.40 * scale_len, 2.48),
            (0.92 * scale_wid, 3.80 * scale_len, 0.20),
            (0, 0, yaw_deg),
            0.03,
        )
        if is_aegis_cutter:
            # Sleek dorsal spine fin + ventral twin laser cannon pods for the Aegis-IV Patrol Cutter
            add_rot_box(
                bms["ochre"],
                to_world(0.0, -1.65 * scale_len, 3.05),
                (0.22, 2.60, 1.05),
                (0, 0, yaw_deg),
                0.03,
            )
            for sx in (-1.05, 1.05):
                add_rot_cyl(
                    bms["bulkhead"],
                    to_world(sx, 3.15, 0.92),
                    0.11,
                    1.65,
                    segs=14,
                    rot_deg=(90.0, 0.0, yaw_deg),
                )
        # Twin outboard ion-drive nacelles & glowing cyan thruster rings
        for sx in (-2.05 * scale_wid, 2.05 * scale_wid):
            add_rot_box(
                bms["hull"],
                to_world(sx * 0.72, -0.60 * scale_len, 1.55),
                (1.25 * scale_wid, 1.90 * scale_len, 0.28),
                (0, 0, yaw_deg),
                0.03,
            )
            add_rot_cyl(
                bms["hull"],
                to_world(sx, -1.15 * scale_len, 1.62),
                0.56 * scale_wid,
                3.60 * scale_len,
                segs=20,
                rot_deg=(90.0, 0.0, yaw_deg),
            )
            add_rot_cyl(
                bms["cyan"],
                to_world(sx, -3.02 * scale_len, 1.62),
                0.42 * scale_wid,
                0.24,
                segs=20,
                rot_deg=(90.0, 0.0, yaw_deg),
            )

    def build_tsf_wing_glb(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        mats = build_tsf_materials(tmp_dir)
        bms = {k: bmesh.new() for k in mats}

        # --- ZONE 1: TSF HQ Back Offices (local X in [-9..+9], Y in [-13..+1], H = 4.6 m) ---
        # Floor deck slab flush at Z = 0.000
        add_rot_box(bms["deck"], (0.0, -6.0, -0.10), (18.2, 14.2, 0.20), bevel=0.01)
        # Ceiling deck & structural ribs
        add_rot_box(bms["bulkhead"], (0.0, -6.0, 4.70), (18.4, 14.4, 0.24), bevel=0.02)
        for ry in (-11.0, -7.5, -4.0, -0.5):
            add_rot_box(bms["ochre"], (0.0, ry, 4.46), (17.8, 0.34, 0.24), bevel=0.02)
            add_rot_box(bms["cyan"], (0.0, ry + 1.4, 4.54), (10.5, 0.28, 0.08), bevel=0.01)
        # Perimeter walls (South, West, East, and split North flanking the 6 m vestibule)
        add_rot_box(bms["bulkhead"], (0.0, -13.20, 2.30), (18.4, 0.40, 4.60), bevel=0.02)
        add_rot_box(bms["bulkhead"], (-9.20, -6.00, 2.30), (0.40, 14.4, 4.60), bevel=0.02)
        add_rot_box(bms["bulkhead"], (+9.20, -6.00, 2.30), (0.40, 14.4, 4.60), bevel=0.02)
        add_rot_box(bms["bulkhead"], (-6.10, +1.20, 2.30), (6.20, 0.40, 4.60), bevel=0.02)
        add_rot_box(bms["bulkhead"], (+6.10, +1.20, 2.30), (6.20, 0.40, 4.60), bevel=0.02)
        # Burnt-ochre wainscoting along Back Office perimeter
        add_rot_box(bms["ochre"], (-8.94, -6.00, 0.55), (0.14, 13.8, 1.10), bevel=0.02)
        add_rot_box(bms["ochre"], (+8.94, -6.00, 0.55), (0.14, 13.8, 1.10), bevel=0.02)

        # Officer Mei-Lin Korr's Dispatch Command Desk (`local [+5.85, -3.55]`, clear of TSF_KORR_POS!)
        add_rot_box(bms["bulkhead"], (5.85, -3.55, 0.52), (2.75, 1.30, 1.04), (0, 0, -25.0), 0.04)
        add_rot_box(bms["ochre"], (5.85, -3.55, 1.06), (2.82, 1.36, 0.08), (0, 0, -25.0), 0.02)
        add_screen_box(bms["holo"], (5.92, -3.40, 1.38), (1.80, 0.10, 0.52), (0, 0, -25.0))

        # West Wall Citadel Station Transit Topology Holo-Board (`082 <-> 081 <-> 126`)
        add_rot_box(bms["ochre"], (-8.88, -6.20, 2.35), (0.18, 5.40, 2.55), bevel=0.03)
        add_screen_box(bms["holo"], (-8.76, -6.20, 2.35), (0.08, 5.00, 2.20))

        # Analyst Desk Banks (West) & Duty Lockers (East)
        for dy in (-8.50, -4.50):
            add_rot_box(bms["bulkhead"], (-6.90, dy, 0.45), (2.40, 1.45, 0.90), bevel=0.03)
            add_screen_box(bms["holo"], (-6.90, dy, 1.12), (1.40, 0.16, 0.44))
        add_rot_box(bms["bulkhead"], (7.60, -9.50, 1.15), (1.15, 3.30, 2.30), bevel=0.03)
        add_rot_box(bms["ochre"], (6.98, -9.50, 2.18), (0.12, 3.32, 0.18), bevel=0.02)

        # --- ZONE 2: Pressurized Hangar Access Vestibule (local X in [-3..+3], Y in [+1..+5], H = 4.2 m) ---
        add_rot_box(bms["deck"], (0.0, 3.0, -0.10), (6.4, 4.4, 0.20), bevel=0.01)
        add_rot_box(bms["bulkhead"], (0.0, 3.0, 4.30), (6.4, 4.4, 0.24), bevel=0.02)
        add_rot_box(bms["bulkhead"], (-3.20, 3.0, 2.10), (0.40, 4.4, 4.20), bevel=0.02)
        add_rot_box(bms["bulkhead"], (+3.20, 3.0, 2.10), (0.40, 4.4, 4.20), bevel=0.02)
        # Chamfered Citadel blast portal header + hazard stripe threshold + Aurebesh "TSF HANGAR" sign
        add_rot_box(bms["ochre"], (0.0, 1.15, 3.72), (6.10, 0.50, 0.95), bevel=0.04)
        add_screen_box(bms["sign"], (0.0, 0.88, 3.72), (3.80, 0.08, 0.58))
        add_rot_box(bms["hazard"], (0.0, 4.85, 0.015), (5.80, 0.55, 0.03), bevel=0.005)

        # --- ZONE 3: TSF Patrol Shuttle Hangar Bay (local X in [-13..+13], Y in [+5..+27], H = 9.2 m) ---
        add_rot_box(bms["deck"], (0.0, 16.0, -0.10), (26.4, 22.4, 0.20), bevel=0.01)
        add_rot_box(bms["bulkhead"], (0.0, 16.0, 9.35), (26.8, 22.8, 0.30), bevel=0.02)
        # Hangar Side & South Walls
        add_rot_box(bms["bulkhead"], (-13.25, 16.0, 4.60), (0.50, 22.6, 9.20), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+13.25, 16.0, 4.60), (0.50, 22.6, 9.20), bevel=0.03)
        add_rot_box(bms["bulkhead"], (-8.20, 4.85, 4.60), (10.4, 0.50, 9.20), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+8.20, 4.85, 4.60), (10.4, 0.50, 9.20), bevel=0.03)
        add_rot_box(bms["bulkhead"], (0.0, 4.85, 6.80), (6.40, 0.50, 4.80), bevel=0.03)

        # North Orbital Launch Bay Frame + Glowing Magnetic Containment Energy Field (Y = +27.0)
        add_rot_box(bms["bulkhead"], (-11.6, 27.10, 4.60), (3.40, 0.70, 9.20), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+11.6, 27.10, 4.60), (3.40, 0.70, 9.20), bevel=0.04)
        add_rot_box(bms["bulkhead"], (0.0, 27.10, 8.45), (26.4, 0.70, 1.50), bevel=0.04)
        add_rot_box(bms["ochre"], (0.0, 26.72, 7.72), (20.4, 0.36, 0.36), bevel=0.03)
        add_rot_box(bms["cyan"], (0.0, 27.05, 3.95), (19.8, 0.14, 7.45), bevel=0.01)

        # Structural Hangar Wall Buttresses & Overhead Gantry Crane Trusses
        for gy in (9.0, 15.0, 21.0):
            add_rot_box(bms["ochre"], (-12.75, gy, 4.60), (0.65, 0.85, 9.00), bevel=0.04)
            add_rot_box(bms["ochre"], (+12.75, gy, 4.60), (0.65, 0.85, 9.00), bevel=0.04)
            add_rot_box(bms["bulkhead"], (0.0, gy, 8.45), (25.2, 0.65, 0.75), bevel=0.03)
        # Overhead gantry crane rail beams
        add_rot_box(bms["ochre"], (-6.5, 16.5, 7.90), (0.45, 19.5, 0.45), bevel=0.02)
        add_rot_box(bms["ochre"], (+6.5, 16.5, 7.90), (0.45, 19.5, 0.45), bevel=0.02)

        # Painted Hazard Border Strips Around the 3 Shuttle Landing Pads
        for px, py, pw, pd in [
            (0.0, 18.2, 6.8, 10.6),
            (-8.2, 16.8, 5.4, 9.0),
            (+8.2, 16.8, 5.4, 9.0),
        ]:
            add_rot_box(bms["hazard"], (px, py - pd * 0.5, 0.012), (pw, 0.30, 0.024), bevel=0.005)
            add_rot_box(bms["hazard"], (px, py + pd * 0.5, 0.012), (pw, 0.30, 0.024), bevel=0.005)

        # 3 Sculpted 3951 BBY TSF Patrol Craft on Deck!
        add_patrol_shuttle(bms, 0.0, 18.20, 0.0, is_aegis_cutter=True)
        add_patrol_shuttle(bms, -8.20, 16.80, 8.0, is_aegis_cutter=False)
        add_patrol_shuttle(bms, +8.20, 16.80, -8.0, is_aegis_cutter=False)

        objs = []
        for key, bm in bms.items():
            o = make_clean_obj(f"TSF_Wing_{key}", bm, mats[key], smooth=(key in ("hull", "cyan")))
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    def build_portal_arch_glb(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        mats = build_tsf_materials(tmp_dir)
        bms = {k: bmesh.new() for k in mats}

        # Compact chamfered Citadel TSF Security Access Bulkhead framing the `202tel01` far-west corridor
        add_rot_box(bms["bulkhead"], (-0.92, 0.0, 1.48), (0.40, 0.54, 2.95), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+0.92, 0.0, 1.48), (0.40, 0.54, 2.95), bevel=0.03)
        add_rot_box(bms["ochre"], (0.0, 0.0, 2.74), (2.30, 0.60, 0.46), bevel=0.03)
        add_screen_box(bms["sign"], (0.0, -0.31, 2.74), (1.52, 0.06, 0.30))
        # Cyan clearance indicator strips along left/right jambs
        add_rot_box(bms["cyan"], (-0.72, -0.27, 1.35), (0.06, 0.08, 1.95), bevel=0.01)
        add_rot_box(bms["cyan"], (+0.72, -0.27, 1.35), (0.06, 0.08, 1.95), bevel=0.01)
        # Threshold hazard sill
        add_rot_box(bms["hazard"], (0.0, 0.0, 0.018), (1.46, 0.46, 0.036), bevel=0.006)

        objs = []
        for key, bm in bms.items():
            o = make_clean_obj(f"TSF_Portal_{key}", bm, mats[key], smooth=False)
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=0.0)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    targets = {
        "pr_tsf_wing_glb": build_tsf_wing_glb,
        "pr_tsf_arch_glb": build_portal_arch_glb,
    }
    with tempfile.TemporaryDirectory(prefix="pr_tsf_tex_") as td:
        tmp_dir = Path(td)
        for stem, fn in targets.items():
            if only is not None and stem not in only:
                continue
            fn(models_dir / f"{stem}.glb", tmp_dir)


def main() -> None:
    # Support both plain Python invocation and Blender `--python script.py -- <args>`
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(description="Build 202tel TSF HQ Back Offices & Shuttle Hangar assets.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"), help="Output pack directory")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stems to build")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Optional env_models.toml snippet output")
    ap.add_argument("--check-layout", action="store_true", help="Verify spatial clearances without Blender")
    args = ap.parse_args(argv)

    verify_layout_clearances()
    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml)
    if args.check_layout:
        return

    only = {s.strip() for s in args.only.split(",") if s.strip()} or None
    _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
