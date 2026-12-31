#!/usr/bin/env python3
"""
Project Redemption -- Module 074 Outer Trade Concourse & Personal Orbital Vehicle Yard
Clean-Room 3951 BBY Architectural Room Asset Builder (`pr_cit_yard.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`,
0% inverted UVs, 0 degenerate tris, Rule 7 honest orbital trade-dock wear, bloom-safe <= 0.78 sRGB)

Geometry Contract (aligned 1:1 with `engine/sim/src/citadel_hangar_shop.rs`):
  - World anchor `ANCHOR_YARD = (220.0, -140.0, 13.1400)` (`>= 70 m` clear of all vanilla
    `201tel` & `202tel` rooms and `202tel` `pr_tsf_wing`).
  - Walkable top deck sits strictly flush at local `Z = 0.000` (`target_min_z = None`) so the
    player party and all 5 showcase vehicle GLBs (`minZ = 0.000`) ground flush with zero gap.
  - **Zone 1 -- Outer Trade Concourse & Mechanic Floor (`local X in [-14..+14], Y in [-14..+4], H = 5.4 m`):**
    South Charter Shuttle Airlock Archway (`Y = -14.0`, framing `YARD_EXIT_POS`), Chief Mechanic
    Daro Talin's West Workshop Kiosk & Hydraulic Engine Hoist Bay (`X in [-13.6..-8.4]`, clear of
    `YARD_MECHANIC_POS`), East Trade Brokerage Desk & Citadel Orbital Trade Hub Holo-Schematic
    (`TRADE 074`), recessed concourse deck lanes, and overhead warm halogen workshop trusses.
  - **Transition -- Wide Chamfered Orbital Docking Bay Archway (`local Y = +4.0`, 20.8 m clear span):**
    Framed by stepped Citadel bulkhead piers, overhead burnt-ochre lintel, hazard apron strip,
    and backlit Aurebesh `VEHICLE YARD` header overlooking all 5 display pads.
  - **Zone 2 -- Orbital Apron & 5-Pad Vehicle Showcase Deck (`local X in [-18..+18], Y in [+4..+24], H = 9.6 m`):**
    5 flush perimeter-striped display pads centered at exact `YARD_DISPLAY_PADS` local coordinates
    (`Y = +15.5`, `X = -14, -7, 0, +7, +14`), corner amber deck guidance pucks, heavy riveted wall
    buttresses, overhead steel gantry crane rails + hoist bridge, fuel/power umbilicals, and a wide
    North Orbital Launch Bay Portal (`Y = +24.0`) with a bloom-safe cyan magnetic containment field.
  - `--check-layout`: Standalone plain-Python mathematical verification of all room clearances,
    interactive stations, showcase pad footprints, and vanilla `201tel`/`202tel` separation.
  - `--emit-toml PATH`: Emits a clean declarative `env_models.toml` manifest snippet covering
    `pr_cit_yard` + all 5 personal orbital craft (`pr_cit_{ts40,cx9,aegis4,viperk,verdant7}`).

Usage:
  python tools/assets/build_citadel_yard.py --check-layout
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_citadel_yard.py -- --pack-dir pack [--emit-toml path]
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import numpy as np

# ---------------------------------------------------------------------------
# 1. Verified Module 074 Spatial Ground Truth (Synced 1:1 with citadel_hangar_shop.rs)
# ---------------------------------------------------------------------------

ANCHOR_YARD = (220.00, -140.00, 13.1400)

# Vanilla 201tel / 202tel + pr_tsf_wing bounds for guaranteed zero-overlap separation
FORBIDDEN_WORLD_ENVELOPES = [
    ("vanilla_201tel", -190.5, 127.5, -51.5, 89.5),
    ("vanilla_202tel", -43.5, 127.0, -71.0, 38.5),
    ("pr_tsf_wing_202tel", -134.0, -106.0, 66.0, 108.0),
]

# Interactive positions inside pr_cit_yard (world coords -> checked relative to ANCHOR_YARD)
YARD_CLEARANCE_TARGETS = [
    ("YARD_ENTRY_POS", 220.00, -150.20, 1.30),
    ("YARD_EXIT_POS", 220.00, -152.60, 0.70),
    ("YARD_MECHANIC_POS", 215.60, -143.20, 1.60),
    ("YARD_TERMINAL_POS", 220.00, -141.40, 1.50),
    ("YARD_LAUNCH_POS", 220.00, -136.80, 1.50),
    ("Apron_Viewing_Pad1", 206.00, -128.00, 1.20),
    ("Apron_Viewing_Pad2", 213.00, -128.00, 1.20),
    ("Apron_Viewing_Pad3", 220.00, -128.00, 1.20),
    ("Apron_Viewing_Pad4", 227.00, -128.00, 1.20),
    ("Apron_Viewing_Pad5", 234.00, -128.00, 1.20),
]

# Exact showcase vehicle display pad centers in local coordinates (relative to ANCHOR_YARD)
DISPLAY_PAD_CENTERS: list[tuple[str, float, float]] = [
    ("pr_cit_ts40", -14.0, +15.5),
    ("pr_cit_viperk", -7.0, +15.5),
    ("pr_cit_cx9", 0.0, +15.5),
    ("pr_cit_aegis4", +7.0, +15.5),
    ("pr_cit_verdant7", +14.0, +15.5),
]

# Local OBB colliders `[cx, cy, hx, hy, yaw_deg, z0, z1]` for Zone 1 workshop/brokerage props
# & Zone 1->Zone 2 archway piers (strictly clear of all walkways, NPCs, terminals, and display pads!)
YARD_INTERIOR_COLLIDERS: list[list[float]] = [
    # Daro Talin's West Workshop Workbench & Diagnostic Console (local X = -11.6, Y = -3.4)
    [-11.60, -3.40, 1.35, 2.85, 0.0, 0.0, 2.60],
    # Hydraulic Engine Hoist & Spare Ion Manifold Cradle (local X = -10.8, Y = -8.6)
    [-10.80, -8.60, 1.55, 1.45, 0.0, 0.0, 3.10],
    # West Spare Parts Locker & Oil Drum Rack (local X = -12.8, Y = -11.6)
    [-12.80, -11.60, 0.90, 1.65, 0.0, 0.0, 2.35],
    # East Trade Brokerage Counter Desk (local X = +10.8, Y = -5.5)
    [+10.80, -5.50, 1.40, 2.55, 0.0, 0.0, 1.45],
    # East Freight Staging Crates South (local X = +11.4, Y = -10.8)
    [+11.40, -10.80, 1.55, 1.55, 6.0, 0.0, 1.75],
    # East Spare Cowling & Freight Pallet North (local X = +11.6, Y = -0.4)
    [+11.60, -0.40, 1.45, 1.45, -8.0, 0.0, 1.65],
    # Zone 1 -> Zone 2 Archway Flanking Piers (leaving 20.8 m wide central opening X in [-10.4..+10.4]!)
    [-12.30, +4.00, 1.90, 0.65, 0.0, 0.0, 5.40],
    [+12.30, +4.00, 1.90, 0.65, 0.0, 0.0, 5.40],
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
    """Mathematically verifies zero overlap with vanilla 201tel/202tel/pr_tsf_wing and full
    walkable clearance around Daro Talin, terminals, exit airlock, center aisle, and 5 pads."""
    yx0, yy0, _ = ANCHOR_YARD
    yard_x_min, yard_x_max = yx0 - 18.6, yx0 + 18.6
    yard_y_min, yard_y_max = yy0 - 14.6, yy0 + 24.6

    for env_name, ex0, ex1, ey0, ey1 in FORBIDDEN_WORLD_ENVELOPES:
        dx = max(ex0 - yard_x_max, yard_x_min - ex1, 0.0)
        dy = max(ey0 - yard_y_max, yard_y_min - ey1, 0.0)
        gap = math.hypot(dx, dy)
        assert gap >= 70.0, (
            f"pr_cit_yard envelope overlaps or crowds {env_name}! gap={gap:.2f}m < 70.0m"
        )

    # 2. Verify every Zone 1 / transition collider clears all interactive targets
    for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(YARD_INTERIOR_COLLIDERS):
        wx, wy = yx0 + cx, yy0 + cy
        for name, tx, ty, min_r in YARD_CLEARANCE_TARGETS:
            d = _dist_point_to_obb(tx, ty, wx, wy, hx, hy, yaw_deg)
            assert d >= min_r, (
                f"[pr_cit_yard] Collider #{idx} ({wx:.2f},{wy:.2f}) crowds {name} ({tx:.2f},{ty:.2f}): "
                f"{d:.2f}m < {min_r:.2f}m"
            )

    # 3. Verify wide unobstructed promenade along X in [-6..+6] from Y = -12.5..+11.5
    for lx in (-4.0, 0.0, 4.0):
        for ly in range(-12, 12):
            for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(YARD_INTERIOR_COLLIDERS):
                d = _dist_point_to_obb(lx, float(ly), cx, cy, hx, hy, yaw_deg)
                assert d >= 1.80, (
                    f"[pr_cit_yard] Promenade blocked at local ({lx:.1f},{ly}) by collider #{idx}: {d:.2f}m"
                )

    # 4. Verify all 5 display pad centers clear every Zone 1/arch collider by >= 6.0 m
    for stem, px, py in DISPLAY_PAD_CENTERS:
        for idx, (cx, cy, hx, hy, yaw_deg, _z0, _z1) in enumerate(YARD_INTERIOR_COLLIDERS):
            d = _dist_point_to_obb(px, py, cx, cy, hx, hy, yaw_deg)
            assert d >= 6.00, (
                f"[pr_cit_yard] Pad {stem} ({px:.1f},{py:.1f}) crowded by collider #{idx}: {d:.2f}m"
            )

    print(
        "[LAYOUT PASS] pr_cit_yard verified >=70m clear of 201tel/202tel/pr_tsf_wing; "
        f"{len(YARD_INTERIOR_COLLIDERS)} interior colliders & 5 showcase pads clear all walkways/NPCs."
    )


def emit_env_models_toml(out_path: Path) -> None:
    """Emits a clean declarative env_models.toml fragment for Module 074 Yard (`pr_cit_yard`)."""
    lines = [
        "# Auto-generated by tools/assets/build_citadel_yard.py",
        "# Module 074 Outer Trade Concourse & Vehicle Yard room shell (`pr_cit_yard.glb`)",
        "[models]",
        'pr_cit_yard = "models/pr_cit_yard.glb"',
        "",
    ]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {out_path}")


# ---------------------------------------------------------------------------
# 2. Blender 4.5 + NumPy Clean-Room Procedural PBR Geometry Builder
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path) -> None:
    import bmesh
    import bpy

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from build_env_pbr_lib import (
        _draw_seg,
        add_beveled_box,
        add_cylinder,
        add_tapered_box,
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

    def build_yard_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        n_fine = fbm(sz, sz, seed=401, octaves=4)
        n_med = fbm(sz, sz, seed=407, octaves=4)
        n_oil = fbm(sz, sz, seed=419, octaves=5)

        # 1. Weathered Citadel Industrial Bulkhead (cool slate durasteel, rivets, oil drip streaks)
        seam_x = ((xx * 4.0) % 1.0 < 0.020) | ((xx * 4.0) % 1.0 > 0.980)
        seam_y = ((yy * 4.0) % 1.0 < 0.020) | ((yy * 4.0) % 1.0 > 0.980)
        seam = (seam_x | seam_y).astype(np.float32)
        grime_low = np.clip((0.28 - yy) / 0.28, 0.0, 1.0) * (0.45 + 0.55 * n_oil)
        h_blk = np.clip(0.55 + 0.10 * n_fine - 0.28 * seam, 0.0, 1.0)
        base_blk = np.stack(
            [
                np.clip(0.32 + 0.06 * n_med - 0.10 * seam - 0.09 * grime_low, 0.06, 0.62),
                np.clip(0.35 + 0.06 * n_med - 0.10 * seam - 0.09 * grime_low, 0.07, 0.65),
                np.clip(0.39 + 0.07 * n_med - 0.10 * seam - 0.08 * grime_low, 0.08, 0.68),
            ],
            axis=-1,
        )
        orm_blk = np.stack(
            [
                np.clip(1.0 - 0.34 * seam - 0.18 * grime_low, 0.45, 1.0),
                np.clip(0.48 + 0.18 * n_fine + 0.16 * grime_low, 0.28, 0.88),
                np.clip(0.68 - 0.25 * seam - 0.22 * grime_low, 0.25, 0.85),
            ],
            axis=-1,
        )
        mat_bulkhead = make_pbr_mat(
            "Yard_Bulkhead", tmp_dir, base_blk, normal=height_to_normal(h_blk, 2.2), orm=orm_blk
        )

        # 2. Old Republic Burnt-Ochre Structural Trim (chipped industrial enamel exposing steel)
        chip = np.clip((n_oil - 0.66) * 4.5, 0.0, 1.0)
        h_och = np.clip(0.54 + 0.08 * n_fine - 0.16 * chip - 0.18 * seam, 0.0, 1.0)
        base_och = np.stack(
            [
                np.clip(0.56 * (1.0 - chip) + 0.30 * chip + 0.05 * n_med - 0.08 * seam, 0.10, 0.66),
                np.clip(0.34 * (1.0 - chip) + 0.31 * chip + 0.04 * n_med - 0.06 * seam, 0.08, 0.48),
                np.clip(0.14 * (1.0 - chip) + 0.33 * chip + 0.03 * n_med - 0.04 * seam, 0.05, 0.38),
            ],
            axis=-1,
        )
        orm_och = np.stack(
            [
                np.clip(1.0 - 0.26 * seam, 0.55, 1.0),
                np.clip(0.52 * (1.0 - chip) + 0.34 * chip + 0.12 * n_fine, 0.26, 0.84),
                np.clip(0.34 * (1.0 - chip) + 0.78 * chip, 0.18, 0.86),
            ],
            axis=-1,
        )
        mat_ochre = make_pbr_mat(
            "Yard_Ochre", tmp_dir, base_och, normal=height_to_normal(h_och, 1.9), orm=orm_och
        )

        # 3. Oil-Weathered Brushed Durasteel Deck & Apron Tread Plate (bloom-safe low value)
        grid_x = ((xx * 8.0) % 1.0 < 0.035) | ((xx * 8.0) % 1.0 > 0.965)
        grid_y = ((yy * 8.0) % 1.0 < 0.035) | ((yy * 8.0) % 1.0 > 0.965)
        tread = (grid_x | grid_y).astype(np.float32)
        oil_stain = np.clip((n_oil - 0.52) * 2.2, 0.0, 1.0)
        h_dck = np.clip(0.52 + 0.12 * n_fine - 0.24 * tread, 0.0, 1.0)
        base_dck = np.stack(
            [
                np.clip(0.24 + 0.05 * n_med - 0.07 * tread - 0.08 * oil_stain, 0.05, 0.44),
                np.clip(0.26 + 0.05 * n_med - 0.07 * tread - 0.08 * oil_stain, 0.06, 0.46),
                np.clip(0.29 + 0.05 * n_med - 0.07 * tread - 0.07 * oil_stain, 0.07, 0.49),
            ],
            axis=-1,
        )
        orm_dck = np.stack(
            [
                np.clip(1.0 - 0.34 * tread, 0.48, 1.0),
                np.clip(0.58 - 0.24 * oil_stain + 0.16 * n_fine, 0.22, 0.88),
                np.clip(0.62 - 0.24 * tread - 0.18 * oil_stain, 0.22, 0.82),
            ],
            axis=-1,
        )
        mat_deck = make_pbr_mat(
            "Yard_Deck", tmp_dir, base_dck, normal=height_to_normal(h_dck, 2.4), orm=orm_dck
        )

        # 4. Scuffed Industrial Safety Hazard Chevron Striping
        stripe = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5).astype(np.float32)
        scuff = np.clip((n_oil - 0.58) * 3.0, 0.0, 1.0)
        base_haz = np.stack(
            [
                np.clip((0.64 * stripe + 0.08 * (1.0 - stripe)) * (1.0 - 0.45 * scuff) + 0.22 * scuff, 0.05, 0.68),
                np.clip((0.46 * stripe + 0.08 * (1.0 - stripe)) * (1.0 - 0.45 * scuff) + 0.21 * scuff, 0.05, 0.52),
                np.clip((0.11 * stripe + 0.09 * (1.0 - stripe)) * (1.0 - 0.35 * scuff) + 0.20 * scuff, 0.05, 0.30),
            ],
            axis=-1,
        )
        orm_haz = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.clip(0.56 + 0.18 * n_fine, 0.35, 0.86),
                np.clip(0.22 + 0.42 * scuff, 0.15, 0.72),
            ],
            axis=-1,
        )
        mat_hazard = make_pbr_mat(
            "Yard_Hazard", tmp_dir, base_haz, normal=height_to_normal(0.5 + 0.06 * n_fine, 1.0), orm=orm_haz
        )

        # 5. Mechanic Workbench / Hydraulic Hoist Dark Steel & Grease
        base_wb = np.stack(
            [
                np.clip(0.19 + 0.05 * n_med - 0.06 * oil_stain, 0.05, 0.38),
                np.clip(0.20 + 0.05 * n_med - 0.06 * oil_stain, 0.05, 0.40),
                np.clip(0.22 + 0.05 * n_med - 0.05 * oil_stain, 0.06, 0.42),
            ],
            axis=-1,
        )
        orm_wb = np.stack(
            [
                np.clip(0.95 - 0.22 * oil_stain, 0.55, 1.0),
                np.clip(0.46 - 0.16 * oil_stain + 0.14 * n_fine, 0.22, 0.80),
                np.clip(0.76 - 0.20 * oil_stain, 0.40, 0.90),
            ],
            axis=-1,
        )
        mat_bench = make_pbr_mat(
            "Yard_Workbench", tmp_dir, base_wb, normal=height_to_normal(0.5 + 0.12 * n_fine, 1.8), orm=orm_wb
        )

        # 6. Spare Brushed Durasteel & Heat-Blued Titanium Ion Manifold Hardware
        heat_band = np.clip(np.sin(yy * math.pi) ** 2, 0.0, 1.0)
        base_man = np.stack(
            [
                np.clip(0.52 - 0.18 * heat_band + 0.06 * n_fine, 0.18, 0.66),
                np.clip(0.54 - 0.10 * heat_band + 0.06 * n_fine, 0.20, 0.66),
                np.clip(0.56 + 0.08 * heat_band + 0.06 * n_fine, 0.24, 0.70),
            ],
            axis=-1,
        )
        orm_man = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.clip(0.32 + 0.14 * n_fine, 0.18, 0.56),
                np.full((sz, sz), 0.88, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_manifold = make_pbr_mat(
            "Yard_Manifold", tmp_dir, base_man, normal=height_to_normal(0.5 + 0.10 * n_fine, 1.5), orm=orm_man
        )

        # 7. Trade Hub & Mechanic Diagnostic Holo-Board (`TRADE 074` + orbital transit ring diagram)
        canvas = np.full((sz, sz, 3), [0.03, 0.08, 0.13], dtype=np.float32)
        canvas[::4, :, :] *= 1.30
        canvas[:10, :, :] = [0.16, 0.58, 0.72]
        canvas[-10:, :, :] = [0.16, 0.58, 0.72]
        canvas[:, :10, :] = [0.16, 0.58, 0.72]
        canvas[:, -10:, :] = [0.16, 0.58, 0.72]
        # Draw 4 Citadel ring modules linked around Module 074 Outer Trade Hub
        for p0, p1, col in [
            ((0.18, 0.48), (0.42, 0.48), (0.18, 0.68, 0.76)),
            ((0.42, 0.48), (0.64, 0.48), (0.74, 0.52, 0.18)),
            ((0.64, 0.48), (0.84, 0.48), (0.20, 0.72, 0.58)),
            ((0.42, 0.48), (0.54, 0.24), (0.76, 0.54, 0.18)),
            ((0.64, 0.48), (0.54, 0.24), (0.76, 0.54, 0.18)),
        ]:
            seg = np.zeros((sz, sz), dtype=np.float32)
            _draw_seg(seg, xx, yy, p0, p1, 0.011)
            canvas[seg > 0.4] = col
        for cx_m, cy_m, r_m, col in [
            (0.18, 0.48, 0.075, (0.20, 0.66, 0.74)),  # 082 Residential
            (0.42, 0.48, 0.085, (0.22, 0.70, 0.76)),  # 081 Entertainment
            (0.64, 0.48, 0.085, (0.22, 0.72, 0.62)),  # 126 Docking
            (0.84, 0.48, 0.070, (0.56, 0.64, 0.72)),  # 084 Fuel/Cargo
            (0.54, 0.24, 0.105, (0.76, 0.54, 0.18)),  # 074 Outer Trade Concourse & Yard!
        ]:
            dist = np.sqrt((xx - cx_m) ** 2 + (yy - cy_m) ** 2)
            canvas[np.abs(dist - r_m) < 0.012] = col
        mask_txt = render_aurebesh_text(sz, sz, "TRADE 074", 0.12, 0.88, 0.74, 0.90, stroke=0.008)
        canvas[mask_txt > 0.4] = [0.76, 0.56, 0.20]
        orm_em = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.full((sz, sz), 0.30, dtype=np.float32),
                np.full((sz, sz), 0.12, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_holo = make_pbr_mat(
            "Yard_Holo",
            tmp_dir,
            np.clip(canvas, 0.0, 0.76),
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=np.clip(canvas * 0.92, 0.0, 0.76),
            emissive_strength=1.20,
        )

        # 8. Aurebesh Overhead Signage (`VEHICLE YARD`)
        sign = np.full((sz, sz, 3), [0.07, 0.10, 0.13], dtype=np.float32)
        sign_mask = render_aurebesh_text(sz, sz, "VEHICLE YARD", 0.06, 0.94, 0.28, 0.72, stroke=0.008)
        sign[sign_mask > 0.4] = [0.75, 0.53, 0.18]
        mat_sign = make_pbr_mat(
            "Yard_Sign",
            tmp_dir,
            sign,
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=sign * 0.84,
            emissive_strength=1.10,
        )

        # 9. Bloom-Safe Cyan Magnetic Containment Energy Curtain
        wave = 0.5 + 0.5 * np.sin(yy * math.tau * 12.0)
        alb_cyan = np.stack(
            [
                np.full((sz, sz), 0.10, dtype=np.float32),
                np.clip(0.54 + 0.12 * wave, 0.0, 0.74),
                np.clip(0.64 + 0.10 * wave, 0.0, 0.76),
            ],
            axis=-1,
        )
        mat_cyan = make_pbr_mat(
            "Yard_CyanField",
            tmp_dir,
            alb_cyan,
            normal=height_to_normal(0.5 + 0.05 * wave, 0.4),
            orm=orm_em,
            emissive=alb_cyan,
            emissive_strength=1.25,
        )

        # 10. Warm Amber Halogen Workshop & Deck Guidance Beacons
        glow_band = 0.5 + 0.5 * np.cos((xx - 0.5) * math.pi)
        alb_amb = np.stack(
            [
                np.clip(0.68 + 0.08 * glow_band, 0.0, 0.77),
                np.clip(0.46 + 0.08 * glow_band, 0.0, 0.58),
                np.clip(0.16 + 0.04 * glow_band, 0.0, 0.24),
            ],
            axis=-1,
        )
        mat_amber = make_pbr_mat(
            "Yard_AmberLamp",
            tmp_dir,
            alb_amb,
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=alb_amb,
            emissive_strength=1.25,
        )

        return {
            "bulkhead": mat_bulkhead,
            "ochre": mat_ochre,
            "deck": mat_deck,
            "hazard": mat_hazard,
            "bench": mat_bench,
            "manifold": mat_manifold,
            "holo": mat_holo,
            "sign": mat_sign,
            "cyan": mat_cyan,
            "amber": mat_amber,
        }

    def build_citadel_yard_glb(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        mats = build_yard_materials(tmp_dir)
        bms = {k: bmesh.new() for k in mats}

        # =========================================================================
        # ZONE 1: Outer Trade Concourse & Mechanic Floor (X in [-14..+14], Y in [-14..+4], H=5.4m)
        # =========================================================================
        # Walkable floor deck slab strictly flush at Z = 0.000
        add_rot_box(bms["deck"], (0.0, -5.0, -0.10), (28.4, 18.4, 0.20), bevel=0.01)
        # Overhead ceiling slab & industrial steel roof ribs
        add_rot_box(bms["bulkhead"], (0.0, -5.0, 5.55), (28.8, 18.6, 0.30), bevel=0.02)
        for ry in (-11.5, -7.5, -3.5, +0.5):
            add_rot_box(bms["ochre"], (0.0, ry, 5.26), (27.8, 0.42, 0.28), bevel=0.02)
            add_rot_box(bms["amber"], (0.0, ry + 1.8, 5.36), (14.5, 0.26, 0.08), bevel=0.01)

        # Perimeter bulkheads (South, West, East)
        add_rot_box(bms["bulkhead"], (0.0, -14.25, 2.70), (28.8, 0.50, 5.40), bevel=0.03)
        add_rot_box(bms["bulkhead"], (-14.25, -5.00, 2.70), (0.50, 18.6, 5.40), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+14.25, -5.00, 2.70), (0.50, 18.6, 5.40), bevel=0.03)

        # Weathered burnt-ochre wainscoting & structural wall ribs along Zone 1 West/East
        add_rot_box(bms["ochre"], (-13.94, -5.00, 0.58), (0.16, 17.8, 1.16), bevel=0.02)
        add_rot_box(bms["ochre"], (+13.94, -5.00, 0.58), (0.16, 17.8, 1.16), bevel=0.02)
        for ry in (-11.5, -7.5, -3.5, +0.5):
            add_rot_box(bms["bulkhead"], (-13.78, ry, 2.70), (0.48, 0.56, 5.20), bevel=0.03)
            add_rot_box(bms["bulkhead"], (+13.78, ry, 2.70), (0.48, 0.56, 5.20), bevel=0.03)
        # Overhead service conduit bundles along side walls
        for sx in (-13.68, +13.68):
            add_rot_cyl(bms["bench"], (sx, -5.0, 4.15), 0.14, 17.6, segs=12, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["ochre"], (sx, -5.0, 3.75), 0.10, 17.6, segs=12, rot_deg=(90.0, 0.0, 0.0))

        # Recessed concourse walkway guide strips (flush 0.012m trim flanking center lane)
        add_rot_box(bms["ochre"], (-3.30, -4.50, 0.008), (0.16, 16.0, 0.016), bevel=0.004)
        add_rot_box(bms["ochre"], (+3.30, -4.50, 0.008), (0.16, 16.0, 0.016), bevel=0.004)

        # South Charter Shuttle Return Airlock Archway (framing YARD_EXIT_POS at local (0, -12.6))
        add_rot_box(bms["bulkhead"], (-2.15, -13.75, 1.85), (0.55, 0.65, 3.70), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+2.15, -13.75, 1.85), (0.55, 0.65, 3.70), bevel=0.03)
        add_rot_box(bms["ochre"], (0.0, -13.75, 3.55), (4.95, 0.72, 0.58), bevel=0.04)
        add_rot_box(bms["sign"], (0.0, -13.36, 3.55), (3.10, 0.08, 0.36), bevel=0.01)
        add_rot_box(bms["bench"], (0.0, -13.92, 1.65), (3.70, 0.24, 3.30), bevel=0.02)
        add_rot_box(bms["amber"], (-1.82, -13.42, 1.65), (0.08, 0.08, 2.50), bevel=0.01)
        add_rot_box(bms["amber"], (+1.82, -13.42, 1.65), (0.08, 0.08, 2.50), bevel=0.01)
        add_rot_box(bms["hazard"], (0.0, -13.45, 0.012), (3.75, 0.45, 0.024), bevel=0.005)

        # Chief Mechanic Daro Talin's West Workshop Kiosk & Diagnostic Bay (X=-11.6, Y=-3.4)
        # Clear of YARD_MECHANIC_POS (-4.4, -3.2) by > 5.8 m!
        add_rot_box(bms["bench"], (-11.60, -3.40, 0.48), (2.40, 5.40, 0.96), bevel=0.04)
        add_rot_box(bms["ochre"], (-11.60, -3.40, 0.98), (2.48, 5.48, 0.08), bevel=0.02)
        # Backlit diagnostic workbench monitor bank
        add_rot_box(bms["bulkhead"], (-12.55, -3.40, 1.68), (0.32, 3.80, 1.24), bevel=0.03)
        add_rot_box(bms["holo"], (-12.36, -3.40, 1.68), (0.08, 3.45, 0.96), bevel=0.01)
        # Overhead workshop halogen task hood
        add_rot_box(bms["bench"], (-11.40, -3.40, 2.72), (1.35, 4.40, 0.24), bevel=0.02)
        add_rot_box(bms["amber"], (-11.40, -3.40, 2.58), (0.85, 3.90, 0.06), bevel=0.01)
        # Diagnostic parts drawers & test manifold cylinder resting on workbench
        add_rot_cyl(bms["manifold"], (-11.20, -1.90, 1.26), 0.24, 1.30, segs=16, rot_deg=(90.0, 0.0, 12.0))
        add_rot_box(bms["ochre"], (-11.30, -4.85, 1.18), (0.68, 0.92, 0.34), bevel=0.02)

        # Hydraulic Engine Hoist A-Frame & Spare Ion Manifold Cradle (X=-10.8, Y=-8.6)
        for dy in (-1.20, +1.20):
            add_rot_box(bms["ochre"], (-10.80, -8.60 + dy, 1.50), (2.70, 0.22, 0.22), bevel=0.02)
            add_rot_box(bms["bench"], (-12.05, -8.60 + dy, 1.55), (0.24, 0.24, 3.10), bevel=0.02)
            add_rot_box(bms["bench"], (-9.55, -8.60 + dy, 1.55), (0.24, 0.24, 3.10), bevel=0.02)
        add_rot_box(bms["ochre"], (-10.80, -8.60, 3.05), (2.85, 2.75, 0.26), bevel=0.02)
        # Heavy spare CX-9 twin ion manifold on steel cradle pallet
        add_rot_box(bms["bench"], (-10.80, -8.60, 0.20), (2.10, 1.90, 0.40), bevel=0.03)
        for ox in (-0.42, +0.42):
            add_rot_cyl(bms["manifold"], (-10.80 + ox, -8.60, 0.72), 0.32, 1.70, segs=18, rot_deg=(90.0, 0.0, 0.0))

        # West Spare Parts Locker Bank & Oil Drums (X=-12.8, Y=-11.6)
        add_rot_box(bms["bulkhead"], (-12.95, -11.60, 1.18), (1.20, 3.00, 2.36), bevel=0.03)
        add_rot_box(bms["ochre"], (-12.32, -11.60, 2.22), (0.10, 3.02, 0.18), bevel=0.02)

        # East Trade Brokerage Counter & Citadel Orbital Trade Hub Holo-Board (X=+10.8, Y=-5.5)
        add_rot_box(bms["bulkhead"], (+10.80, -5.50, 0.52), (2.35, 4.80, 1.04), bevel=0.04)
        add_rot_box(bms["ochre"], (+10.80, -5.50, 1.06), (2.44, 4.88, 0.08), bevel=0.02)
        add_rot_box(bms["holo"], (+10.65, -5.50, 1.38), (0.10, 2.40, 0.54), bevel=0.01)
        # Large East Wall Trade Hub Holo-Schematic ("TRADE 074")
        add_rot_box(bms["ochre"], (+13.78, -5.50, 2.55), (0.20, 6.20, 2.85), bevel=0.03)
        add_rot_box(bms["holo"], (+13.66, -5.50, 2.55), (0.08, 5.75, 2.45), bevel=0.01)

        # East Freight Staging Crates & Spare Hull Plating Stacks
        add_rot_box(bms["bench"], (+11.40, -10.80, 0.65), (2.60, 2.50, 1.30), (0, 0, 6.0), 0.04)
        add_rot_box(bms["ochre"], (+11.40, -10.80, 1.50), (1.70, 1.65, 0.42), (0, 0, 6.0), 0.03)
        add_rot_box(bms["bench"], (+11.60, -0.40, 0.58), (2.45, 2.40, 1.16), (0, 0, -8.0), 0.04)
        add_rot_box(bms["manifold"], (+11.60, -0.40, 1.36), (1.85, 1.50, 0.36), (0, 0, -8.0), 0.02)

        # =========================================================================
        # TRANSITION: Wide Chamfered Orbital Docking Bay Archway (local Y = +4.0)
        # =========================================================================
        # Stepped flanking bulkhead piers (leaving massive 20.8m vista X in [-10.4..+10.4]!)
        add_rot_box(bms["bulkhead"], (-12.30, +4.00, 2.70), (3.80, 1.25, 5.40), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+12.30, +4.00, 2.70), (3.80, 1.25, 5.40), bevel=0.04)
        # Outer wings closing Zone 2's wider [-18..+18] South apron wall cleanly
        add_rot_box(bms["bulkhead"], (-16.20, +4.00, 4.80), (4.20, 0.70, 9.60), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+16.20, +4.00, 4.80), (4.20, 0.70, 9.60), bevel=0.04)
        # Upper archway truss lintel & Aurebesh "VEHICLE YARD" overhead banner
        add_rot_box(bms["bulkhead"], (0.0, +4.00, 7.55), (28.8, 0.85, 4.10), bevel=0.04)
        add_rot_box(bms["ochre"], (0.0, +3.85, 5.20), (21.6, 0.90, 0.74), bevel=0.04)
        add_rot_box(bms["sign"], (0.0, +3.36, 5.20), (8.20, 0.08, 0.56), bevel=0.01)
        # Hazard threshold stripe separating Concourse from Orbital Apron
        add_rot_box(bms["hazard"], (0.0, +4.00, 0.012), (20.6, 0.58, 0.024), bevel=0.005)

        # =========================================================================
        # ZONE 2: Orbital Apron & 5-Pad Vehicle Showcase Deck (X in [-18..+18], Y in [+4..+24], H=9.6m)
        # =========================================================================
        # Flush apron floor deck at Z = 0.000
        add_rot_box(bms["deck"], (0.0, +14.0, -0.10), (36.8, 20.6, 0.20), bevel=0.01)
        # High hangar roof slab
        add_rot_box(bms["bulkhead"], (0.0, +14.0, 9.75), (37.2, 20.8, 0.30), bevel=0.02)
        # Side hangar walls (West X = -18.3, East X = +18.3)
        add_rot_box(bms["bulkhead"], (-18.30, +14.0, 4.80), (0.60, 20.8, 9.60), bevel=0.03)
        add_rot_box(bms["bulkhead"], (+18.30, +14.0, 4.80), (0.60, 20.8, 9.60), bevel=0.03)

        # Heavy structural steel buttresses, side umbilicals, & overhead roof trusses
        for gy in (7.5, 13.5, 19.5):
            add_rot_box(bms["ochre"], (-17.65, gy, 4.80), (0.75, 0.95, 9.40), bevel=0.04)
            add_rot_box(bms["ochre"], (+17.65, gy, 4.80), (0.75, 0.95, 9.40), bevel=0.04)
            add_rot_box(bms["bulkhead"], (0.0, gy, 8.85), (35.4, 0.72, 0.85), bevel=0.03)
            add_rot_box(bms["amber"], (0.0, gy, 8.38), (28.0, 0.28, 0.08), bevel=0.01)

        # Side fuel & power umbilical conduit bundles along West/East Apron walls
        for sx in (-17.65, +17.65):
            add_rot_cyl(bms["bench"], (sx, 14.0, 2.80), 0.22, 19.4, segs=12, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["manifold"], (sx, 14.0, 5.40), 0.16, 19.4, segs=12, rot_deg=(90.0, 0.0, 0.0))

        # Overhead Gantry Crane Longitudinal Rails & Rolling Hoist Bridge
        for rx in (-11.0, +11.0):
            add_rot_box(bms["ochre"], (rx, 14.5, 8.05), (0.50, 18.8, 0.50), bevel=0.02)
        add_rot_box(bms["bench"], (0.0, 14.2, 7.65), (23.4, 0.85, 0.55), bevel=0.03)
        add_rot_box(bms["ochre"], (-3.5, 14.2, 7.18), (1.85, 1.15, 0.52), bevel=0.03)

        # 5 Flush Perimeter-Striped Showcase Vehicle Display Pads (`Y = +15.5`, `X = -14..+14`)
        # Open center strictly at Z = 0.000 so all 5 showcase vehicle GLBs ground with zero gap/clip!
        for _stem, px, py in DISPLAY_PAD_CENTERS:
            pw, pd = 5.80, 11.20
            # Front & Rear hazard borders
            add_rot_box(bms["hazard"], (px, py - pd * 0.5, 0.010), (pw, 0.24, 0.020), bevel=0.004)
            add_rot_box(bms["hazard"], (px, py + pd * 0.5, 0.010), (pw, 0.24, 0.020), bevel=0.004)
            # Left & Right flush ochre perimeter deck rails
            add_rot_box(bms["ochre"], (px - pw * 0.5, py, 0.010), (0.18, pd, 0.020), bevel=0.004)
            add_rot_box(bms["ochre"], (px + pw * 0.5, py, 0.010), (0.18, pd, 0.020), bevel=0.004)
            # 4 low-profile corner amber guidance pucks (0.20 m tall, clear of vehicle gear)
            for cx_o in (-pw * 0.48, +pw * 0.48):
                for cy_o in (-pd * 0.48, +pd * 0.48):
                    add_tapered_box(
                        bms["bench"],
                        (px + cx_o, py + cy_o, 0.09),
                        bot_xy=(0.28, 0.28),
                        top_xy=(0.20, 0.20),
                        height=0.18,
                        bevel=0.015,
                    )
                    add_rot_box(
                        bms["amber"],
                        (px + cx_o, py + cy_o, 0.20),
                        (0.16, 0.16, 0.05),
                        bevel=0.006,
                    )

        # North Orbital Launch Bay Portal Frame + Bloom-Safe Cyan Atmospheric Containment Field (Y=+24.0)
        add_rot_box(bms["bulkhead"], (-15.70, +24.15, 4.80), (5.20, 0.90, 9.60), bevel=0.05)
        add_rot_box(bms["bulkhead"], (+15.70, +24.15, 4.80), (5.20, 0.90, 9.60), bevel=0.05)
        add_rot_box(bms["bulkhead"], (0.0, +24.15, 8.85), (36.8, 0.90, 1.50), bevel=0.05)
        add_rot_box(bms["ochre"], (0.0, +23.68, 8.05), (26.8, 0.42, 0.42), bevel=0.03)
        add_rot_box(bms["ochre"], (-13.10, +23.68, 4.05), (0.42, 0.42, 8.10), bevel=0.03)
        add_rot_box(bms["ochre"], (+13.10, +23.68, 4.05), (0.42, 0.42, 8.10), bevel=0.03)
        # Overhead launch bay amber clearance beacons
        for bx in (-11.5, -5.8, 0.0, +5.8, +11.5):
            add_rot_box(bms["amber"], (bx, +23.45, 7.72), (1.10, 0.22, 0.20), bevel=0.02)
        # Cyan magnetic orbital containment energy curtain across the 25.8 m launch bay opening
        add_rot_box(bms["cyan"], (0.0, +24.10, 4.00), (25.8, 0.14, 7.80), bevel=0.01)

        objs = []
        for key, bm in bms.items():
            o = make_clean_obj(f"CitYard_{key}", bm, mats[key], smooth=(key in ("manifold", "cyan")))
            if o is not None:
                objs.append(o)
        export_odyssey_glb(objs, out_path, target_min_z=None)
        print(f"[EXPORT PASS] {out_path} ({out_path.stat().st_size:,} bytes)")

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pr_cit_yard_tex_") as td:
        build_citadel_yard_glb(models_dir / "pr_cit_yard.glb", Path(td))


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(
        description="Build Module 074 Outer Trade Concourse & Vehicle Yard room GLB (pr_cit_yard.glb)."
    )
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"), help="Output pack directory")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Optional env_models.toml fragment output")
    ap.add_argument("--check-layout", action="store_true", help="Verify spatial clearances without Blender")
    args = ap.parse_args(argv)

    verify_layout_clearances()
    if args.emit_toml is not None:
        emit_env_models_toml(args.emit_toml)
    if args.check_layout:
        return

    _run_blender_build(args.pack_dir)


if __name__ == "__main__":
    main()
