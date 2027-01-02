#!/usr/bin/env python3
"""
Project Redemption -- Module 074 Big Orbital Garage & Personal Vehicle Hangar
Clean-Room 3951 BBY Architectural Room Asset Builder (`pr_cit_yard.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`,
0% inverted UVs, 0 degenerate tris, 0 red backfaces, Rule 7 honest orbital garage wear,
bloom-safe <= 0.74 sRGB)

Geometry Contract (aligned 1:1 with `engine/sim/src/citadel_hangar_shop.rs`):
  - World anchor `ANCHOR_YARD = (220.0, -140.0, 13.1400)` (`>= 70 m` clear of all vanilla
    `201tel` & `202tel` rooms and `202tel` `pr_tsf_wing`).
  - Walkable top deck sits strictly flush at local `Z = 0.000` (`target_min_z = None`) so the
    player party and all 5 showcase vehicle GLBs (`minZ = 0.000`) ground flush with zero gap.
  - **Zone 1 -- Outer Trade Concourse & Mechanic Floor (`local X in [-14..+14], Y in [-14..+4], H = 5.6 m`):**
    South Charter Shuttle Airlock Archway (`Y = -14.0`, framing `YARD_EXIT_POS`), Chief Mechanic
    Daro Talin's West Workshop Kiosk, rolling industrial tool chests, hydraulic A-frame engine
    hoist & wheeled spare ion turbine dolly (`X in [-13.6..-8.4]`, clear of `YARD_MECHANIC_POS`),
    East Trade Brokerage Desk & Citadel Orbital Trade Hub Holo-Schematic (`TRADE 074`), recessed
    concourse deck lanes, and caged warm industrial workshop fixtures.
  - **Transition -- Wide Chamfered Orbital Docking Bay Archway (`local Y = +4.0`, 20.8 m clear span):**
    Framed by stepped Citadel bulkhead piers, overhead burnt-ochre lintel, hazard apron strip,
    and backlit Canon Aurebesh `VEHICLE YARD` header overlooking all 5 display pads.
  - **Zone 2 -- Big Orbital Hangar Apron (`local X in [-18..+18], Y in [+4..+24], vaulted H = 9.8..11.0 m`):**
    5 dramatic chamfered ribbed steel hangar vault arches, heavy double-girder traveling overhead
    bridge crane with catwalk, motorized trolley & suspended chain hoist hook, articulated wall-mounted
    fuel/coolant umbilical arms, weathered deck oil stains/skid wear, Canon Aurebesh bay plaques
    (`01`..`05`) flanking the 5 display bays (`Y = +15.5`, `X = -14, -7, 0, +7, +14`), deck
    launch-track guide chevrons, and an OPEN North Launch Bay (`Y = +24.0`, `25.8 m x 7.8 m`)
    framed by massive chamfered blast-gate jambs, perimeter magnetic containment projector coils,
    exterior Citadel landing beacon masts visible beyond the mouth, and a REAL translucent
    (`alphaMode = "BLEND"`) shimmering blue-cyan exterior forcefield shield facing Citadel space!
  - `--check-layout`: Standalone plain-Python mathematical verification of all room clearances,
    interactive stations, showcase pad footprints, and vanilla `201tel`/`202tel` separation.
  - `--emit-toml PATH`: Emits a clean declarative `env_models.toml` manifest snippet covering
    `pr_cit_yard`.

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
    # Hydraulic Engine Hoist & Wheeled Spare Ion Turbine Dolly (local X = -10.8, Y = -8.6)
    [-10.80, -8.60, 1.55, 1.45, 0.0, 0.0, 3.10],
    # West Spare Parts Locker, Tool Chest & Coolant Drum Rack (local X = -12.8, Y = -11.6)
    [-12.80, -11.60, 0.90, 1.65, 0.0, 0.0, 2.35],
    # East Trade Brokerage Counter Desk (local X = +10.8, Y = -5.5)
    [+10.80, -5.50, 1.40, 2.55, 0.0, 0.0, 1.45],
    # East Freight Staging Crates & Tool Chest South (local X = +11.4, Y = -10.8)
    [+11.40, -10.80, 1.55, 1.55, 6.0, 0.0, 1.75],
    # East Spare Cowling & Turbine Dolly North (local X = +11.6, Y = -0.4)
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
    yard_x_min, yard_x_max = yx0 - 18.8, yx0 + 18.8
    yard_y_min, yard_y_max = yy0 - 14.8, yy0 + 29.2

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
# 2. Canon Aurebesh Extended Glyphs (Complete Letters + Star Wars Numerals 0-9)
#    Zero English characters -- authentic 3951 BBY Aurebesh signage & bay tags!
# ---------------------------------------------------------------------------

AUREBESH_EXT: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    "W": [((0.14, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14)), ((0.86, 0.14), (0.14, 0.14)), ((0.14, 0.14), (0.14, 0.86))],
    "Y": [((0.18, 0.86), (0.18, 0.42)), ((0.18, 0.42), (0.50, 0.14)), ((0.50, 0.14), (0.82, 0.42)), ((0.82, 0.42), (0.82, 0.86)), ((0.50, 0.86), (0.50, 0.36))],
    "Z": [((0.18, 0.86), (0.82, 0.86)), ((0.82, 0.86), (0.18, 0.14)), ((0.18, 0.14), (0.82, 0.14)), ((0.18, 0.50), (0.82, 0.50))],
    # Geometric 3951 BBY Star Wars Republic stencil numerals (angled chamfered technical glyphs)
    "0": [((0.22, 0.86), (0.78, 0.86)), ((0.78, 0.86), (0.86, 0.74)), ((0.86, 0.74), (0.86, 0.26)), ((0.86, 0.26), (0.78, 0.14)), ((0.78, 0.14), (0.22, 0.14)), ((0.22, 0.14), (0.14, 0.26)), ((0.14, 0.26), (0.14, 0.74)), ((0.14, 0.74), (0.22, 0.86)), ((0.28, 0.30), (0.72, 0.70))],
    "1": [((0.30, 0.70), (0.54, 0.86)), ((0.54, 0.86), (0.54, 0.14)), ((0.26, 0.14), (0.80, 0.14))],
    "2": [((0.18, 0.76), (0.30, 0.86)), ((0.30, 0.86), (0.76, 0.86)), ((0.76, 0.86), (0.84, 0.72)), ((0.84, 0.72), (0.84, 0.56)), ((0.84, 0.56), (0.18, 0.24)), ((0.18, 0.24), (0.18, 0.14)), ((0.18, 0.14), (0.86, 0.14))],
    "3": [((0.18, 0.86), (0.82, 0.86)), ((0.82, 0.86), (0.54, 0.52)), ((0.54, 0.52), (0.84, 0.42)), ((0.84, 0.42), (0.84, 0.22)), ((0.84, 0.22), (0.72, 0.14)), ((0.72, 0.14), (0.18, 0.14))],
    "4": [((0.68, 0.14), (0.68, 0.86)), ((0.68, 0.86), (0.16, 0.40)), ((0.16, 0.40), (0.86, 0.40))],
    "5": [((0.82, 0.86), (0.20, 0.86)), ((0.20, 0.86), (0.20, 0.52)), ((0.20, 0.52), (0.74, 0.52)), ((0.74, 0.52), (0.84, 0.40)), ((0.84, 0.40), (0.84, 0.24)), ((0.84, 0.24), (0.72, 0.14)), ((0.72, 0.14), (0.18, 0.14))],
    "7": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.40, 0.14)), ((0.40, 0.50), (0.74, 0.50))],
    "-": [((0.24, 0.50), (0.76, 0.50))],
}


def _hex_edge_dist(u: np.ndarray, v: np.ndarray, cols: int, rows: int) -> np.ndarray:
    """Exact seamless periodic regular-hexagon distance-to-border in [0, 1] (0=edge, 1=center)."""
    px = u * float(cols)
    py = v * float(rows) * 1.7320508
    ax = (px % 1.0) - 0.5
    ay = (py % 1.7320508) - 0.8660254
    bx = ((px + 0.5) % 1.0) - 0.5
    by = ((py + 0.8660254) % 1.7320508) - 0.8660254
    use_a = (ax * ax + ay * ay) <= (bx * bx + by * by)
    dx = np.where(use_a, np.abs(ax), np.abs(bx))
    dy = np.where(use_a, np.abs(ay), np.abs(by))
    hex_r = np.maximum(dx, dx * 0.5 + dy * 0.8660254)
    return np.clip((0.5 - hex_r) * 2.0, 0.0, 1.0)


# ---------------------------------------------------------------------------
# 3. Blender 4.5 + NumPy Clean-Room Procedural PBR Geometry Builder
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path) -> None:
    import bmesh
    import bpy
    from mathutils import Vector

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from build_env_pbr_lib import (
        AUREBESH,
        _draw_seg,
        add_beveled_box,
        add_cylinder,
        add_tapered_box,
        add_torus_ring,
        brushed_noise,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_pbr_mat,
    )

    glyph_map = dict(AUREBESH)
    glyph_map.update(AUREBESH_EXT)

    def render_aurebesh_full(
        h: int,
        w: int,
        text: str,
        x0: float,
        x1: float,
        y0: float,
        y1: float,
        stroke: float = 0.008,
    ) -> np.ndarray:
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        yy = 1.0 - (yy / float(h))
        xx /= float(w)
        canvas = np.zeros((h, w), dtype=np.float32)
        chars = [ch.upper() for ch in text]
        n = max(len(chars), 1)
        cw = (x1 - x0) / float(n)
        for i, ch in enumerate(chars):
            if ch == " " or ch not in glyph_map:
                continue
            bx0 = x0 + i * cw + cw * 0.12
            bx1 = x0 + (i + 1) * cw - cw * 0.12
            for (ax, ay), (bx, by) in glyph_map[ch]:
                p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
                p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
                _draw_seg(canvas, xx, yy, p0, p1, stroke)
        return canvas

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
        uv_scale: float = 0.22,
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
        segs: int = 20,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        r2: float | None = None,
        uv_scale: float = 0.40,
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=radius,
            r2=radius if r2 is None else r2,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            cyl_uv=False,
            uv_scale=uv_scale,
        )

    def add_ring(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        major_r: float,
        minor_r: float,
        major_segs: int = 24,
        minor_segs: int = 10,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        add_torus_ring(
            bm,
            center=center,
            major_r=major_r,
            minor_r=minor_r,
            major_segs=major_segs,
            minor_segs=minor_segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
        )

    def add_uv_mapped_quad(
        bm: bmesh.types.BMesh,
        p00: tuple[float, float, float],
        p10: tuple[float, float, float],
        p11: tuple[float, float, float],
        p01: tuple[float, float, float],
        u0: float = 0.0,
        v0: float = 0.0,
        u1: float = 1.0,
        v1: float = 1.0,
        nx_div: int = 1,
        nz_div: int = 1,
    ) -> None:
        """Creates a cleanly UV-mapped subdivided quad (positive UV winding guaranteed)."""
        uv_layer = bm.loops.layers.uv.verify()
        v00, v10, v11, v01 = Vector(p00), Vector(p10), Vector(p11), Vector(p01)
        grid_v = []
        grid_uv = []
        for iz in range(nz_div + 1):
            tv = iz / float(nz_div)
            row_v = []
            row_uv = []
            for ix in range(nx_div + 1):
                tu = ix / float(nx_div)
                p = (
                    v00 * ((1.0 - tu) * (1.0 - tv))
                    + v10 * (tu * (1.0 - tv))
                    + v11 * (tu * tv)
                    + v01 * ((1.0 - tu) * tv)
                )
                row_v.append(bm.verts.new(p))
                row_uv.append((u0 + tu * (u1 - u0), v0 + tv * (v1 - v0)))
            grid_v.append(row_v)
            grid_uv.append(row_uv)
        for iz in range(nz_div):
            for ix in range(nx_div):
                f = bm.faces.new(
                    (
                        grid_v[iz][ix],
                        grid_v[iz][ix + 1],
                        grid_v[iz + 1][ix + 1],
                        grid_v[iz + 1][ix],
                    )
                )
                uvs = (
                    grid_uv[iz][ix],
                    grid_uv[iz][ix + 1],
                    grid_uv[iz + 1][ix + 1],
                    grid_uv[iz + 1][ix],
                )
                for lp, uv in zip(f.loops, uvs):
                    lp[uv_layer].uv = uv

    def build_yard_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
        # -------------------------------------------------------------------
        # 1. Monumental 1024px Weathered Citadel Hangar Bulkhead (Large Staggered
        #    Durasteel Armor Plates, Recessed Inspection Hatches, Rivets & Exhaust Grime --
        #    ZERO brick-grid waffle!)
        # -------------------------------------------------------------------
        S = 1024
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / float(S)
        br_h = brushed_noise(S, S, seed=401, horiz=True)
        br_v = brushed_noise(S, S, seed=403, horiz=False)
        n_fine = fbm(S, S, seed=407, octaves=5)
        n_oil = fbm(S, S, seed=419, octaves=5)

        # Monumental 2x2 asymmetric Star Wars architectural steel plating (NOT small squares!)
        seam_y = np.zeros((S, S), dtype=np.float32)
        for yp in (0.0, 0.38, 0.72):
            dy = np.minimum(np.abs(yy - yp), 1.0 - np.abs(yy - yp)) * S
            seam_y = np.maximum(seam_y, np.exp(-((dy / 3.0) ** 2)))
        seam_x = np.zeros((S, S), dtype=np.float32)
        for xp in (0.0, 0.50):
            dx = np.minimum(np.abs(xx - xp), 1.0 - np.abs(xx - xp)) * S
            seam_x = np.maximum(seam_x, np.exp(-((dx / 3.2) ** 2)))
        seams = np.maximum(seam_y, seam_x)
        bevel_hi = np.clip(
            (np.exp(-(((np.minimum(np.abs(yy - 0.38), 1.0) * S) - 5.5) / 2.2) ** 2)) * (1.0 - seams),
            0.0,
            1.0,
        )
        # Subtle panel alloy variation (non-checkerboard horizontal industrial bands!)
        pid = ((yy > 0.38).astype(np.int32) * 2 + (yy > 0.72).astype(np.int32) + (xx > 0.5).astype(np.int32)) % 3
        ptint = (pid.astype(np.float32) - 1.0) * 0.010

        # Flush perimeter structural rivets
        riv = np.zeros((S, S), dtype=np.float32)
        for ry in (0.025, 0.355, 0.405, 0.695, 0.745, 0.975):
            dy_r = (yy - ry) * S
            if np.min(np.abs(dy_r)) > 14.0:
                continue
            for ri in range(10):
                rx = (ri + 0.5) / 10.0
                dx_r = ((xx - rx + 0.5) % 1.0 - 0.5) * S
                riv = np.maximum(riv, np.exp(-(dx_r * dx_r + dy_r * dy_r) / 7.0))

        grime_low = np.clip((0.30 - yy) / 0.30, 0.0, 1.0) * (0.40 + 0.60 * n_oil)
        drip = np.clip((n_oil - 0.48) * 2.2, 0.0, 1.0) * (0.35 + 0.65 * br_v)
        grain = 0.70 * br_h + 0.30 * br_v
        h_blk = np.clip(0.55 + 0.10 * grain + 0.05 * n_fine - 0.42 * seams + 0.22 * riv, 0.02, 0.98)
        base_blk = np.stack(
            [
                np.clip(0.28 + ptint + 0.08 * grain - 0.12 * seams - 0.08 * grime_low - 0.05 * drip + 0.05 * bevel_hi, 0.05, 0.60),
                np.clip(0.31 + ptint + 0.08 * grain - 0.12 * seams - 0.08 * grime_low - 0.05 * drip + 0.05 * bevel_hi, 0.06, 0.63),
                np.clip(0.35 + ptint + 0.09 * grain - 0.11 * seams - 0.07 * grime_low - 0.04 * drip + 0.06 * bevel_hi, 0.07, 0.67),
            ],
            axis=-1,
        )
        orm_blk = np.stack(
            [
                np.clip(0.96 - 0.44 * seams - 0.20 * grime_low - 0.12 * drip, 0.34, 1.0),
                np.clip(0.42 + 0.18 * (1.0 - grain) + 0.18 * grime_low + 0.14 * drip, 0.22, 0.88),
                np.clip(0.76 - 0.28 * seams - 0.26 * grime_low - 0.16 * drip, 0.22, 0.90),
            ],
            axis=-1,
        )
        mat_bulkhead = make_pbr_mat(
            "Yard_Bulkhead", tmp_dir, base_blk, normal=height_to_normal(h_blk, 4.2), orm=orm_blk
        )

        # 2. Old Republic Burnt-Ochre Structural Gantry / Crane Enamel (chipped edges exposing steel)
        S5 = 512
        y5, x5 = np.mgrid[0:S5, 0:S5].astype(np.float32) / float(S5)
        n5_f = fbm(S5, S5, seed=431, octaves=4)
        n5_o = fbm(S5, S5, seed=433, octaves=5)
        br5 = brushed_noise(S5, S5, seed=439, horiz=True)
        seam5 = (
            (np.abs((x5 * 2.0) % 1.0 - 0.5) > 0.486) | (np.abs((y5 * 2.0) % 1.0 - 0.5) > 0.486)
        ).astype(np.float32)
        chip = np.clip((n5_o - 0.62) * 4.2, 0.0, 1.0)
        h_och = np.clip(0.54 + 0.08 * br5 - 0.18 * chip - 0.28 * seam5, 0.0, 1.0)
        base_och = np.stack(
            [
                np.clip(0.57 * (1.0 - chip) + 0.34 * chip + 0.06 * br5 - 0.10 * seam5, 0.08, 0.68),
                np.clip(0.35 * (1.0 - chip) + 0.35 * chip + 0.05 * br5 - 0.08 * seam5, 0.07, 0.52),
                np.clip(0.13 * (1.0 - chip) + 0.37 * chip + 0.04 * br5 - 0.05 * seam5, 0.05, 0.42),
            ],
            axis=-1,
        )
        orm_och = np.stack(
            [
                np.clip(0.96 - 0.34 * seam5, 0.50, 1.0),
                np.clip(0.48 * (1.0 - chip) + 0.30 * chip + 0.14 * n5_f, 0.24, 0.84),
                np.clip(0.32 * (1.0 - chip) + 0.82 * chip, 0.18, 0.88),
            ],
            axis=-1,
        )
        mat_ochre = make_pbr_mat(
            "Yard_Ochre", tmp_dir, base_och, normal=height_to_normal(h_och, 2.8), orm=orm_och
        )

        # 3. 1024px Oil-Weathered Heavy Hangar Steel Floor Deck (Large Bolted Plates,
        #    Oil Puddles, Tire/Skid Marks, Drainage Slots -- NO Waffle Grid!)
        deck_seam_x = np.zeros((S, S), dtype=np.float32)
        for xp in (0.0, 0.50):
            dx = np.minimum(np.abs(xx - xp), 1.0 - np.abs(xx - xp)) * S
            deck_seam_x = np.maximum(deck_seam_x, np.exp(-((dx / 3.4) ** 2)))
        deck_seam_y = np.zeros((S, S), dtype=np.float32)
        for yp in (0.0, 0.50):
            dy = np.minimum(np.abs(yy - yp), 1.0 - np.abs(yy - yp)) * S
            deck_seam_y = np.maximum(deck_seam_y, np.exp(-((dy / 3.4) ** 2)))
        dseam = np.maximum(deck_seam_x, deck_seam_y)
        # Subtle diamond-tread micro-texture + broad oil puddles + dark skid tracks
        tread_micro = (np.sin((xx + yy) * math.tau * 32.0) * np.sin((xx - yy) * math.tau * 32.0) > 0.45).astype(np.float32) * 0.14
        oil_puddle = np.clip((n_oil - 0.54) * 3.0, 0.0, 1.0)
        skid_streak = np.clip((br_v - 0.56) * 2.8, 0.0, 1.0) * (0.4 + 0.6 * n_fine)
        h_dck = np.clip(0.54 + 0.08 * n_fine + tread_micro - 0.36 * dseam, 0.02, 0.98)
        base_dck = np.stack(
            [
                np.clip(0.22 + 0.05 * br_h - 0.08 * dseam - 0.10 * oil_puddle - 0.06 * skid_streak, 0.04, 0.42),
                np.clip(0.24 + 0.05 * br_h - 0.08 * dseam - 0.10 * oil_puddle - 0.06 * skid_streak, 0.05, 0.44),
                np.clip(0.27 + 0.05 * br_h - 0.07 * dseam - 0.09 * oil_puddle - 0.05 * skid_streak, 0.06, 0.47),
            ],
            axis=-1,
        )
        # Oil puddles have lower roughness (subtle wet lubricant sheen on matte scuffed steel!)
        orm_dck = np.stack(
            [
                np.clip(0.95 - 0.40 * dseam - 0.14 * skid_streak, 0.40, 1.0),
                np.clip(0.62 - 0.34 * oil_puddle + 0.14 * skid_streak + 0.10 * n_fine, 0.18, 0.88),
                np.clip(0.64 - 0.24 * dseam - 0.28 * oil_puddle, 0.18, 0.82),
            ],
            axis=-1,
        )
        mat_deck = make_pbr_mat(
            "Yard_Deck", tmp_dir, base_dck, normal=height_to_normal(h_dck, 3.6), orm=orm_dck
        )

        # 4. Scuffed Industrial Safety Hazard Chevron Striping
        stripe = (((x5 * 8.0 + y5 * 8.0) % 1.0) < 0.5).astype(np.float32)
        scuff = np.clip((n5_o - 0.56) * 3.0, 0.0, 1.0)
        base_haz = np.stack(
            [
                np.clip((0.64 * stripe + 0.07 * (1.0 - stripe)) * (1.0 - 0.42 * scuff) + 0.22 * scuff, 0.05, 0.68),
                np.clip((0.46 * stripe + 0.07 * (1.0 - stripe)) * (1.0 - 0.42 * scuff) + 0.21 * scuff, 0.05, 0.52),
                np.clip((0.10 * stripe + 0.08 * (1.0 - stripe)) * (1.0 - 0.35 * scuff) + 0.20 * scuff, 0.05, 0.30),
            ],
            axis=-1,
        )
        orm_haz = np.stack(
            [
                np.ones((S5, S5), dtype=np.float32),
                np.clip(0.56 + 0.18 * n5_f, 0.34, 0.86),
                np.clip(0.22 + 0.42 * scuff, 0.15, 0.72),
            ],
            axis=-1,
        )
        mat_hazard = make_pbr_mat(
            "Yard_Hazard", tmp_dir, base_haz, normal=height_to_normal(0.5 + 0.06 * n5_f, 1.2), orm=orm_haz
        )

        # 5. Dark Forged Garage Steel / Crane Girders / Umbilical Hoses / Tire Rubber
        base_wb = np.stack(
            [
                np.clip(0.15 + 0.05 * br5 - 0.04 * n5_o, 0.04, 0.32),
                np.clip(0.16 + 0.05 * br5 - 0.04 * n5_o, 0.04, 0.34),
                np.clip(0.18 + 0.05 * br5 - 0.04 * n5_o, 0.05, 0.36),
            ],
            axis=-1,
        )
        orm_wb = np.stack(
            [
                np.clip(0.94 - 0.22 * n5_o, 0.54, 1.0),
                np.clip(0.44 + 0.16 * n5_f, 0.22, 0.78),
                np.clip(0.80 - 0.18 * n5_o, 0.42, 0.92),
            ],
            axis=-1,
        )
        mat_bench = make_pbr_mat(
            "Yard_Workbench", tmp_dir, base_wb, normal=height_to_normal(0.5 + 0.12 * br5, 2.0), orm=orm_wb
        )

        # 6. Industrial Red-Rust Mechanic Tool Chest & Fuel Drum Enamel
        chip_r = np.clip((n5_o - 0.65) * 4.5, 0.0, 1.0)
        base_tc = np.stack(
            [
                np.clip(0.52 * (1.0 - chip_r) + 0.38 * chip_r + 0.04 * br5, 0.12, 0.64),
                np.clip(0.14 * (1.0 - chip_r) + 0.38 * chip_r + 0.03 * br5, 0.06, 0.46),
                np.clip(0.11 * (1.0 - chip_r) + 0.40 * chip_r + 0.03 * br5, 0.05, 0.46),
            ],
            axis=-1,
        )
        orm_tc = np.stack(
            [
                np.full((S5, S5), 0.94, dtype=np.float32),
                np.clip(0.38 * (1.0 - chip_r) + 0.26 * chip_r + 0.12 * n5_f, 0.22, 0.72),
                np.clip(0.42 * (1.0 - chip_r) + 0.85 * chip_r, 0.28, 0.90),
            ],
            axis=-1,
        )
        mat_toolchest = make_pbr_mat(
            "Yard_ToolChest", tmp_dir, base_tc, normal=height_to_normal(0.5 + 0.08 * br5, 1.5), orm=orm_tc
        )

        # 7. Spare Brushed Durasteel & Heat-Blued Titanium Ion Turbine Hardware / Copper Coils
        heat_band = np.clip(np.sin(y5 * math.pi) ** 2, 0.0, 1.0)
        base_man = np.stack(
            [
                np.clip(0.54 - 0.18 * heat_band + 0.06 * br5, 0.18, 0.68),
                np.clip(0.55 - 0.10 * heat_band + 0.06 * br5, 0.20, 0.68),
                np.clip(0.57 + 0.08 * heat_band + 0.06 * br5, 0.24, 0.70),
            ],
            axis=-1,
        )
        orm_man = np.stack(
            [
                np.ones((S5, S5), dtype=np.float32),
                np.clip(0.28 + 0.14 * n5_f, 0.16, 0.54),
                np.full((S5, S5), 0.90, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_manifold = make_pbr_mat(
            "Yard_Manifold", tmp_dir, base_man, normal=height_to_normal(0.5 + 0.10 * br5, 1.8), orm=orm_man
        )

        # 8. Trade Hub & Mechanic Diagnostic Holo-Board (`TRADE 074` in full Canon Aurebesh)
        canvas = np.full((S5, S5, 3), [0.03, 0.08, 0.13], dtype=np.float32)
        canvas[::4, :, :] *= 1.28
        canvas[:10, :, :] = [0.16, 0.54, 0.68]
        canvas[-10:, :, :] = [0.16, 0.54, 0.68]
        canvas[:, :10, :] = [0.16, 0.54, 0.68]
        canvas[:, -10:, :] = [0.16, 0.54, 0.68]
        for p0, p1, col in [
            ((0.18, 0.48), (0.42, 0.48), (0.18, 0.62, 0.72)),
            ((0.42, 0.48), (0.64, 0.48), (0.70, 0.50, 0.18)),
            ((0.64, 0.48), (0.84, 0.48), (0.20, 0.68, 0.56)),
            ((0.42, 0.48), (0.54, 0.24), (0.72, 0.52, 0.18)),
            ((0.64, 0.48), (0.54, 0.24), (0.72, 0.52, 0.18)),
        ]:
            seg = np.zeros((S5, S5), dtype=np.float32)
            _draw_seg(seg, x5, y5, p0, p1, 0.011)
            canvas[seg > 0.4] = col
        for cx_m, cy_m, r_m, col in [
            (0.18, 0.48, 0.075, (0.20, 0.62, 0.70)),
            (0.42, 0.48, 0.085, (0.22, 0.66, 0.72)),
            (0.64, 0.48, 0.085, (0.22, 0.68, 0.58)),
            (0.84, 0.48, 0.070, (0.54, 0.60, 0.68)),
            (0.54, 0.24, 0.105, (0.72, 0.52, 0.18)),
        ]:
            dist = np.sqrt((x5 - cx_m) ** 2 + (y5 - cy_m) ** 2)
            canvas[np.abs(dist - r_m) < 0.012] = col
        mask_txt = render_aurebesh_full(S5, S5, "TRADE 074", 0.10, 0.90, 0.74, 0.90, stroke=0.008)
        canvas[mask_txt > 0.4] = [0.72, 0.52, 0.18]
        orm_em = np.stack(
            [
                np.ones((S5, S5), dtype=np.float32),
                np.full((S5, S5), 0.28, dtype=np.float32),
                np.full((S5, S5), 0.12, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_holo = make_pbr_mat(
            "Yard_Holo",
            tmp_dir,
            np.clip(canvas, 0.0, 0.72),
            normal=height_to_normal(np.full((S5, S5), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=np.clip(canvas * 0.90, 0.0, 0.72),
            emissive_strength=0.72,
        )

        # 9. Aurebesh Overhead Signage (`VEHICLE YARD`) & Bay Plaque Atlas (`01`..`05`)
        #    Top half (v in [0.55..0.95]): "VEHICLE YARD" overhead header
        #    Bottom half (v in [0.05..0.48]): 5 horizontal slots for Canon Aurebesh "01".."05"!
        AS_H, AS_W = 512, 1024
        sign_arr = np.full((AS_H, AS_W, 3), [0.08, 0.10, 0.13], dtype=np.float32)
        sign_em = np.zeros((AS_H, AS_W, 3), dtype=np.float32)
        # Top banner border + "VEHICLE YARD"
        sign_arr[12:22, 16:-16] = [0.52, 0.34, 0.12]
        sign_arr[230:240, 16:-16] = [0.52, 0.34, 0.12]
        m_vy = render_aurebesh_full(AS_H, AS_W, "VEHICLE YARD", 0.05, 0.95, 0.58, 0.90, stroke=0.007)
        sign_arr[m_vy > 0.35] = [0.72, 0.52, 0.18]
        sign_em[m_vy > 0.35] = [0.68, 0.48, 0.16]
        # Bottom row: 5 distinct bay number plaques ("BAY 01" .. "BAY 05" -> clean "01".."05" + "B")
        for bi in range(5):
            u0_b = bi * 0.20 + 0.014
            u1_b = (bi + 1) * 0.20 - 0.014
            px0, px1 = int(u0_b * AS_W), int(u1_b * AS_W)
            # Weathered dark deck plaque backing with burnt-ochre frame
            sign_arr[264:496, px0:px1] = [0.13, 0.15, 0.18]
            sign_arr[264:276, px0:px1] = [0.58, 0.40, 0.14]
            sign_arr[484:496, px0:px1] = [0.58, 0.40, 0.14]
            sign_arr[264:496, px0 : px0 + 10] = [0.58, 0.40, 0.14]
            sign_arr[264:496, px1 - 10 : px1] = [0.58, 0.40, 0.14]
            m_bay = render_aurebesh_full(
                AS_H, AS_W, f"B0{bi + 1}", u0_b + 0.016, u1_b - 0.016, 0.08, 0.42, stroke=0.007
            )
            sign_arr[m_bay > 0.35] = [0.72, 0.54, 0.20]
            sign_em[m_bay > 0.35] = [0.44, 0.32, 0.12]
        orm_sign = np.stack(
            [
                np.ones((AS_H, AS_W), dtype=np.float32),
                np.full((AS_H, AS_W), 0.42, dtype=np.float32),
                np.full((AS_H, AS_W), 0.25, dtype=np.float32),
            ],
            axis=-1,
        )
        mat_sign = make_pbr_mat(
            "Yard_Sign",
            tmp_dir,
            np.clip(sign_arr, 0.0, 0.72),
            normal=height_to_normal(np.full((AS_H, AS_W), 0.5, dtype=np.float32), 0.2),
            orm=orm_sign,
            emissive=np.clip(sign_em, 0.0, 0.72),
            emissive_strength=0.72,
        )

        # 10. REAL Translucent Shimmering Blue-Cyan Exterior Forcefield Shield (`alphaMode="BLEND"`)!
        #     1024x512 plasma-wave + equilateral hex-harmonic interference pattern, alpha ~0.26..0.46,
        #     double-sided, bloom-safe <= 0.72 sRGB, live GPU shimmer via uv_scroll + pulse_hz!
        FH, FW = 512, 1024
        fy, fx = np.mgrid[0:FH, 0:FW].astype(np.float32)
        fu = fx / float(FW)
        fv = 1.0 - (fy / float(FH))
        # Aspect of bay opening is 25.8 m x 7.8 m -> H/W = 0.302 -> rows = round(cols * 0.302 / 1.732)
        hex_d = _hex_edge_dist(fu, fv, cols=34, rows=6)
        hex_line = np.clip(1.0 - hex_d / 0.14, 0.0, 1.0)
        hex_soft = np.clip(1.0 - hex_d / 0.38, 0.0, 1.0) * 0.28
        turb = fbm(FH, FW, seed=7401, octaves=4)
        # Flowing magnetic containment harmonic ripples + vertical projector field lines
        wave_h = (0.5 + 0.5 * np.sin((fv * 10.0 + turb * 0.55 + 0.35 * np.sin(fu * math.tau * 3.0)) * math.tau)) ** 3
        wave_d = (0.5 + 0.5 * np.sin((fu * 6.0 - fv * 4.0 + turb * 0.45) * math.tau)) ** 4
        # Perimeter emitter coil energy boost (stronger bright-blue magnetic anchor right at frame edges!)
        edge_lr = np.exp(-((np.minimum(fu, 1.0 - fu) / 0.065) ** 2))
        edge_tb = np.exp(-((np.minimum(fv, 1.0 - fv) / 0.11) ** 2))
        edge_glow = np.clip(np.maximum(edge_lr, edge_tb), 0.0, 1.0)

        energy = np.clip(hex_line * 0.72 + hex_soft + wave_h * 0.42 + wave_d * 0.26 + edge_glow * 0.65, 0.0, 1.0)
        sh_r = np.clip(0.08 + 0.24 * hex_line + 0.22 * wave_h + 0.24 * edge_glow, 0.04, 0.66)
        sh_g = np.clip(0.40 + 0.24 * energy + 0.08 * hex_line, 0.22, 0.72)
        sh_b = np.clip(0.58 + 0.14 * energy, 0.36, 0.72)
        # Crystal-clear see-through blue-cyan (~0.24 center cells, ~0.38-0.46 shimmer ribs & perimeter)
        sh_a = np.clip(
            0.22 + 0.14 * hex_line + 0.04 * hex_soft + 0.06 * wave_h + 0.04 * wave_d + 0.14 * edge_glow,
            0.20,
            0.46,
        )
        field_rgba = np.stack([sh_r, sh_g, sh_b, sh_a], axis=-1).astype(np.float32)
        mat_cyan_shield = make_pbr_mat(
            "Yard_Forcefield",
            tmp_dir,
            field_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.72,
            roughness=0.14,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.028, 0.0], "pulse_hz": 0.42, "emissive_boost": 0.72},
        )

        # 11. Recessed Magnetic Projector Emitter Core Slits (Opaque Bloom-Safe Cyan <= 0.72)
        alb_emit = np.stack(
            [
                np.full((S5, S5), 0.12, dtype=np.float32),
                np.clip(0.52 + 0.14 * np.sin(y5 * math.tau * 8.0), 0.34, 0.70),
                np.clip(0.62 + 0.10 * np.sin(y5 * math.tau * 8.0), 0.42, 0.72),
            ],
            axis=-1,
        )
        mat_emitter = make_pbr_mat(
            "Yard_CyanEmitter",
            tmp_dir,
            alb_emit,
            normal=height_to_normal(np.full((S5, S5), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=alb_emit,
            emissive_strength=0.74,
            extras={"pulse_hz": 0.55, "emissive_boost": 0.72},
        )

        # 12. Warm Amber Halogen Hangar Floods & Exterior Beacon Strobes (Bloom-Safe <= 0.72)
        glow_band = 0.5 + 0.5 * np.cos((x5 - 0.5) * math.pi)
        alb_amb = np.stack(
            [
                np.clip(0.64 + 0.08 * glow_band, 0.0, 0.72),
                np.clip(0.44 + 0.08 * glow_band, 0.0, 0.56),
                np.clip(0.14 + 0.04 * glow_band, 0.0, 0.22),
            ],
            axis=-1,
        )
        mat_amber = make_pbr_mat(
            "Yard_AmberLamp",
            tmp_dir,
            alb_amb,
            normal=height_to_normal(np.full((S5, S5), 0.5, dtype=np.float32), 0.2),
            orm=orm_em,
            emissive=alb_amb,
            emissive_strength=0.72,
        )

        return {
            "bulkhead": mat_bulkhead,
            "ochre": mat_ochre,
            "deck": mat_deck,
            "hazard": mat_hazard,
            "bench": mat_bench,
            "toolchest": mat_toolchest,
            "manifold": mat_manifold,
            "holo": mat_holo,
            "sign": mat_sign,
            "forcefield": mat_cyan_shield,
            "emitter": mat_emitter,
            "amber": mat_amber,
        }

    def build_citadel_yard_glb(out_path: Path, tmp_dir: Path) -> None:
        clear_scene()
        mats = build_yard_materials(tmp_dir)
        bms = {k: bmesh.new() for k in mats}

        def add_tool_chest(cx: float, cy: float, yaw_deg: float = 0.0) -> None:
            """Rolling red-ochre industrial mechanic tool chest grounded cleanly at Z = 0.000."""
            rad = math.radians(yaw_deg)
            ca, sa = math.cos(rad), math.sin(rad)

            def to_w(lx: float, ly: float, lz: float) -> tuple[float, float, float]:
                return (cx + lx * ca - ly * sa, cy + lx * sa + ly * ca, lz)

            # 4 caster wheels + steel base frame
            for wx in (-0.42, +0.42):
                for wy in (-0.22, +0.22):
                    add_rot_cyl(bms["bench"], to_w(wx, wy, 0.06), 0.06, 0.05, segs=12, rot_deg=(0.0, 90.0, yaw_deg))
            add_rot_box(bms["bench"], to_w(0.0, 0.0, 0.14), (1.06, 0.56, 0.06), (0.0, 0.0, yaw_deg), 0.01)
            # Main cabinet body + top chest
            add_rot_box(bms["toolchest"], to_w(0.0, 0.0, 0.62), (1.02, 0.52, 0.90), (0.0, 0.0, yaw_deg), 0.02)
            # 5 recessed brushed-steel drawer pulls on front (+X local faces inward)
            for dz in (0.28, 0.44, 0.60, 0.76, 0.92):
                add_rot_box(bms["manifold"], to_w(0.0, -0.27, dz), (0.86, 0.04, 0.04), (0.0, 0.0, yaw_deg), 0.005)
            # Side push bar handle + top rubberized work mat & hydrospanner wrench
            add_rot_cyl(bms["manifold"], to_w(+0.56, 0.0, 0.92), 0.02, 0.42, segs=10, rot_deg=(90.0, 0.0, yaw_deg))
            add_rot_box(bms["bench"], to_w(0.0, 0.0, 1.09), (0.98, 0.48, 0.04), (0.0, 0.0, yaw_deg), 0.008)
            add_rot_box(bms["manifold"], to_w(-0.18, 0.04, 1.13), (0.36, 0.06, 0.03), (0.0, 0.0, yaw_deg + 18.0), 0.005)

        def add_spare_turbine_dolly(cx: float, cy: float, yaw_deg: float = 0.0) -> None:
            """Spare orbital ion turbine assembly resting on a wheeled heavy steel dolly (Z = 0.000)."""
            rad = math.radians(yaw_deg)
            ca, sa = math.cos(rad), math.sin(rad)

            def to_w(lx: float, ly: float, lz: float) -> tuple[float, float, float]:
                return (cx + lx * ca - ly * sa, cy + lx * sa + ly * ca, lz)

            # 4 heavy industrial caster wheels touching Z = 0.000
            for wx in (-0.82, +0.82):
                for wy in (-0.72, +0.72):
                    add_rot_cyl(bms["bench"], to_w(wx, wy, 0.09), 0.09, 0.08, segs=14, rot_deg=(0.0, 90.0, yaw_deg))
            # Welded steel dolly bed + curved cradle saddles
            add_rot_box(bms["bench"], to_w(0.0, 0.0, 0.22), (1.92, 1.72, 0.12), (0.0, 0.0, yaw_deg), 0.02)
            for sy in (-0.52, +0.52):
                add_rot_box(bms["ochre"], to_w(0.0, sy, 0.44), (1.36, 0.16, 0.34), (0.0, 0.0, yaw_deg), 0.02)
            # Twin heat-blued spare ion turbine cores with machined cooling fins & central stator cones
            for ox in (-0.42, +0.42):
                add_rot_cyl(bms["manifold"], to_w(ox, 0.0, 0.78), 0.32, 1.66, segs=20, rot_deg=(90.0, 0.0, yaw_deg))
                for ry in (-0.54, -0.18, +0.18, +0.54):
                    add_ring(bms["ochre"], to_w(ox, ry, 0.78), 0.35, 0.036, major_segs=20, minor_segs=8, rot_deg=(90.0, 0.0, yaw_deg))
                # Intake stator nose cone & exhaust collar
                add_rot_cyl(bms["bench"], to_w(ox, +0.88, 0.78), 0.22, 0.18, segs=16, rot_deg=(90.0, 0.0, yaw_deg), r2=0.06)
                add_rot_cyl(bms["bench"], to_w(ox, -0.88, 0.78), 0.28, 0.16, segs=16, rot_deg=(90.0, 0.0, yaw_deg), r2=0.22)

        def add_umbilical_arm(wx: float, wy: float, inward_sign: float) -> None:
            """Wall-mounted articulated fuel/coolant umbilical arm with flex hoses & valve collar."""
            # Wall anchor stanchion plate & pressurized tank drum (tucked flush against wall!)
            add_rot_box(bms["bulkhead"], (wx, wy, 2.60), (0.44, 1.10, 4.40), bevel=0.03)
            add_rot_cyl(bms["ochre"], (wx + inward_sign * 0.32, wy, 1.65), 0.22, 2.10, segs=16)
            add_rot_cyl(bms["manifold"], (wx + inward_sign * 0.32, wy, 2.85), 0.18, 0.24, segs=16)
            # Upper articulated pivot knuckle + angled overhead service boom (high above Z=4.6 m!)
            add_rot_box(bms["ochre"], (wx + inward_sign * 0.45, wy, 4.55), (0.85, 0.46, 0.42), bevel=0.03)
            add_rot_box(
                bms["bench"],
                (wx + inward_sign * 1.45, wy, 5.15),
                (1.75, 0.24, 0.26),
                rot_deg=(0.0, -inward_sign * 22.0, 0.0),
                bevel=0.02,
            )
            add_rot_box(
                bms["ochre"],
                (wx + inward_sign * 2.40, wy, 5.10),
                (0.95, 0.22, 0.22),
                rot_deg=(0.0, inward_sign * 16.0, 0.0),
                bevel=0.02,
            )
            # Hanging fuel nozzle head (safely at Z = 4.35 m -> well clear of players & ships!)
            add_rot_cyl(bms["manifold"], (wx + inward_sign * 2.75, wy, 4.58), 0.12, 0.65, segs=14)
            add_rot_box(bms["amber"], (wx + inward_sign * 2.75, wy, 4.92), (0.18, 0.18, 0.08), bevel=0.01)

        def add_magnetic_projector_coil(
            cx: float, cy: float, cz: float, rot_deg: tuple[float, float, float]
        ) -> None:
            """Recessed magnetic containment field projector ring + emitter slit framing Launch Bay."""
            add_rot_box(bms["bench"], (cx, cy, cz), (0.58, 0.64, 0.96), rot_deg=rot_deg, bevel=0.03)
            add_rot_box(bms["ochre"], (cx, cy, cz), (0.64, 0.48, 0.20), rot_deg=rot_deg, bevel=0.02)
            add_ring(bms["manifold"], (cx, cy, cz), 0.34, 0.065, major_segs=20, minor_segs=8, rot_deg=(rot_deg[0], rot_deg[1] + 90.0, rot_deg[2]))
            add_rot_box(bms["emitter"], (cx, cy, cz), (0.24, 0.28, 0.62), rot_deg=rot_deg, bevel=0.01)

        # =========================================================================
        # ZONE 1: Outer Trade Concourse & Mechanic Floor (X in [-14..+14], Y in [-14..+4], H=5.6m)
        # =========================================================================
        # Walkable floor deck slab strictly flush at Z = 0.000
        add_rot_box(bms["deck"], (0.0, -5.0, -0.10), (28.4, 18.4, 0.20), bevel=0.01, uv_scale=0.14)
        # Overhead ceiling slab & chamfered steel workshop roof ribs
        add_rot_box(bms["bulkhead"], (0.0, -5.0, 5.75), (28.8, 18.6, 0.32), bevel=0.02, uv_scale=0.14)
        for ry in (-11.5, -7.5, -3.5, +0.5):
            add_rot_box(bms["ochre"], (0.0, ry, 5.38), (27.6, 0.46, 0.34), bevel=0.03)
            add_rot_box(bms["bench"], (0.0, ry, 5.14), (27.2, 0.22, 0.16), bevel=0.02)
            # Caged warm industrial workshop light fixtures
            for lx in (-7.2, 0.0, +7.2):
                add_rot_box(bms["bench"], (lx, ry + 1.8, 5.50), (3.40, 0.48, 0.14), bevel=0.02)
                add_rot_box(bms["amber"], (lx, ry + 1.8, 5.42), (3.10, 0.28, 0.06), bevel=0.01)

        # Perimeter bulkheads (South, West, East)
        add_rot_box(bms["bulkhead"], (0.0, -14.25, 2.80), (28.8, 0.50, 5.60), bevel=0.03, uv_scale=0.16)
        add_rot_box(bms["bulkhead"], (-14.25, -5.00, 2.80), (0.50, 18.6, 5.60), bevel=0.03, uv_scale=0.16)
        add_rot_box(bms["bulkhead"], (+14.25, -5.00, 2.80), (0.50, 18.6, 5.60), bevel=0.03, uv_scale=0.16)

        # Burnt-ochre wainscoting, angled knee-braces & heavy wall pilasters along Zone 1 West/East
        add_rot_box(bms["ochre"], (-13.94, -5.00, 0.58), (0.16, 17.8, 1.16), bevel=0.02)
        add_rot_box(bms["ochre"], (+13.94, -5.00, 0.58), (0.16, 17.8, 1.16), bevel=0.02)
        for ry in (-11.5, -7.5, -3.5, +0.5):
            add_rot_box(bms["bulkhead"], (-13.76, ry, 2.80), (0.52, 0.60, 5.40), bevel=0.03)
            add_rot_box(bms["bulkhead"], (+13.76, ry, 2.80), (0.52, 0.60, 5.40), bevel=0.03)
            # Angled knee haunches linking pilasters to ceiling girders
            add_rot_box(bms["bench"], (-13.20, ry, 4.90), (1.10, 0.44, 0.34), (0.0, 38.0, 0.0), 0.02)
            add_rot_box(bms["bench"], (+13.20, ry, 4.90), (1.10, 0.44, 0.34), (0.0, -38.0, 0.0), 0.02)

        # Overhead service conduit bundles along side walls
        for sx in (-13.66, +13.66):
            add_rot_cyl(bms["bench"], (sx, -5.0, 4.15), 0.14, 17.6, segs=14, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["ochre"], (sx, -5.0, 3.75), 0.10, 17.6, segs=14, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["manifold"], (sx, -5.0, 3.45), 0.07, 17.6, segs=12, rot_deg=(90.0, 0.0, 0.0))

        # Recessed concourse walkway guide strips & deck-edge hazard trim flanking center lane
        add_rot_box(bms["ochre"], (-3.30, -4.50, 0.008), (0.16, 16.0, 0.016), bevel=0.004)
        add_rot_box(bms["ochre"], (+3.30, -4.50, 0.008), (0.16, 16.0, 0.016), bevel=0.004)
        add_rot_box(bms["hazard"], (-5.60, -4.50, 0.008), (0.22, 15.2, 0.016), bevel=0.004)
        add_rot_box(bms["hazard"], (+5.60, -4.50, 0.008), (0.22, 15.2, 0.016), bevel=0.004)

        # South Charter Shuttle Return Airlock Archway (framing YARD_EXIT_POS at local (0, -12.6))
        add_rot_box(bms["bulkhead"], (-2.20, -13.75, 1.90), (0.60, 0.70, 3.80), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+2.20, -13.75, 1.90), (0.60, 0.70, 3.80), bevel=0.04)
        add_rot_box(bms["ochre"], (0.0, -13.75, 3.60), (5.05, 0.76, 0.62), bevel=0.04)
        # Clean UV-mapped Aurebesh "VEHICLE YARD" airlock lintel sign (facing +Y into room)
        add_uv_mapped_quad(
            bms["sign"],
            (+1.65, -13.34, 3.40),
            (-1.65, -13.34, 3.40),
            (-1.65, -13.34, 3.80),
            (+1.65, -13.34, 3.80),
            u0=0.02, v0=0.52, u1=0.98, v1=0.98,
        )
        add_rot_box(bms["bench"], (0.0, -13.92, 1.65), (3.70, 0.24, 3.30), bevel=0.02)
        add_rot_box(bms["amber"], (-1.82, -13.40, 1.65), (0.08, 0.08, 2.50), bevel=0.01)
        add_rot_box(bms["amber"], (+1.82, -13.40, 1.65), (0.08, 0.08, 2.50), bevel=0.01)
        add_rot_box(bms["hazard"], (0.0, -13.42, 0.012), (3.80, 0.48, 0.024), bevel=0.005)

        # Chief Mechanic Daro Talin's West Workshop Kiosk, Workbench & Tool Chest (X=-11.6, Y=-3.4)
        add_rot_box(bms["bench"], (-11.60, -3.40, 0.48), (2.40, 5.40, 0.96), bevel=0.04)
        add_rot_box(bms["ochre"], (-11.60, -3.40, 0.98), (2.48, 5.48, 0.08), bevel=0.02)
        add_rot_box(bms["bulkhead"], (-12.55, -3.40, 1.72), (0.34, 3.90, 1.30), bevel=0.03)
        add_uv_mapped_quad(
            bms["holo"],
            (-12.35, -5.12, 1.22),
            (-12.35, -1.68, 1.22),
            (-12.35, -1.68, 2.18),
            (-12.35, -5.12, 2.18),
        )
        add_rot_box(bms["bench"], (-11.40, -3.40, 2.74), (1.35, 4.40, 0.24), bevel=0.02)
        add_rot_box(bms["amber"], (-11.40, -3.40, 2.60), (0.85, 3.90, 0.06), bevel=0.01)
        # Parts bench turbine test housing & vice
        add_rot_cyl(bms["manifold"], (-11.15, -1.85, 1.26), 0.24, 1.32, segs=18, rot_deg=(90.0, 0.0, 12.0))
        add_rot_box(bms["toolchest"], (-11.25, -4.85, 1.24), (0.72, 1.05, 0.44), bevel=0.02)
        # Dedicated rolling mechanic tool chest right beside workbench end (inside [-11.6, -3.4] collider!)
        add_tool_chest(-11.40, -5.75, yaw_deg=-90.0)

        # Hydraulic Engine Hoist A-Frame & Wheeled Spare Ion Turbine Dolly (X=-10.8, Y=-8.6)
        for dy in (-1.22, +1.22):
            add_rot_box(bms["ochre"], (-10.80, -8.60 + dy, 3.00), (2.75, 0.22, 0.26), bevel=0.02)
            add_rot_box(bms["bench"], (-12.05, -8.60 + dy, 1.52), (0.24, 0.24, 3.04), bevel=0.02)
            add_rot_box(bms["bench"], (-9.55, -8.60 + dy, 1.52), (0.24, 0.24, 3.04), bevel=0.02)
            # Foot stabilizer gussets grounded flush at Z = 0.000
            add_rot_box(bms["bench"], (-12.05, -8.60 + dy, 0.08), (0.52, 0.44, 0.16), bevel=0.02)
            add_rot_box(bms["bench"], (-9.55, -8.60 + dy, 0.08), (0.52, 0.44, 0.16), bevel=0.02)
        add_rot_box(bms["ochre"], (-10.80, -8.60, 3.06), (2.86, 2.74, 0.28), bevel=0.02)
        # Hanging chain hoist winch from A-frame beam down to turbine cradle
        add_rot_cyl(bms["bench"], (-10.80, -8.60, 2.76), 0.22, 0.56, segs=14, rot_deg=(0.0, 90.0, 0.0))
        for cx_c in (-11.05, -10.55):
            add_rot_cyl(bms["manifold"], (cx_c, -8.60, 1.92), 0.032, 1.48, segs=10)
        add_spare_turbine_dolly(-10.80, -8.60, yaw_deg=0.0)

        # West Spare Parts Locker Bank, Tool Chest & Pressurized Coolant Drums (X=-12.8, Y=-11.6)
        add_rot_box(bms["bulkhead"], (-13.05, -11.20, 1.18), (1.05, 2.15, 2.36), bevel=0.03)
        add_rot_box(bms["ochre"], (-12.48, -11.20, 2.22), (0.10, 2.18, 0.18), bevel=0.02)
        for dy_d in (-12.68, -12.12):
            add_rot_cyl(bms["toolchest"], (-12.65, dy_d, 0.52), 0.24, 1.04, segs=16)
            add_ring(bms["bench"], (-12.65, dy_d, 0.34), 0.25, 0.025, major_segs=16, minor_segs=6)
            add_ring(bms["bench"], (-12.65, dy_d, 0.72), 0.25, 0.025, major_segs=16, minor_segs=6)

        # East Trade Brokerage Counter & Citadel Orbital Trade Hub Holo-Board (X=+10.8, Y=-5.5)
        add_rot_box(bms["bulkhead"], (+10.80, -5.50, 0.52), (2.35, 4.80, 1.04), bevel=0.04)
        add_rot_box(bms["ochre"], (+10.80, -5.50, 1.06), (2.44, 4.88, 0.08), bevel=0.02)
        add_uv_mapped_quad(
            bms["holo"],
            (+10.60, -4.30, 1.14),
            (+10.60, -6.70, 1.14),
            (+10.60, -6.70, 1.66),
            (+10.60, -4.30, 1.66),
        )
        # Large East Wall Trade Hub Holo-Schematic ("TRADE 074" facing -X into room)
        add_rot_box(bms["ochre"], (+13.78, -5.50, 2.65), (0.20, 6.20, 2.90), bevel=0.03)
        add_uv_mapped_quad(
            bms["holo"],
            (+13.64, -2.62, 1.42),
            (+13.64, -8.38, 1.42),
            (+13.64, -8.38, 3.88),
            (+13.64, -2.62, 3.88),
        )

        # East Freight Staging Crates, Rolling Tool Chest & Second Wheeled Turbine Dolly
        add_rot_box(bms["bench"], (+11.40, -10.80, 0.65), (2.30, 2.10, 1.30), (0, 0, 6.0), 0.04)
        add_rot_box(bms["ochre"], (+11.40, -10.80, 1.50), (1.60, 1.50, 0.42), (0, 0, 6.0), 0.03)
        add_tool_chest(+11.45, -8.70, yaw_deg=90.0)
        add_spare_turbine_dolly(+11.60, -0.40, yaw_deg=-8.0)

        # =========================================================================
        # TRANSITION: Wide Chamfered Orbital Docking Bay Archway (local Y = +4.0)
        # =========================================================================
        # Stepped flanking bulkhead piers (leaving massive 20.8m vista X in [-10.4..+10.4]!)
        add_rot_box(bms["bulkhead"], (-12.30, +4.00, 2.80), (3.80, 1.25, 5.60), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+12.30, +4.00, 2.80), (3.80, 1.25, 5.60), bevel=0.04)
        # Outer wings closing Zone 2's wider [-18..+18] South apron wall cleanly up to vaulted height
        add_rot_box(bms["bulkhead"], (-16.20, +4.00, 5.30), (4.20, 0.72, 10.60), bevel=0.04)
        add_rot_box(bms["bulkhead"], (+16.20, +4.00, 5.30), (4.20, 0.72, 10.60), bevel=0.04)
        # Upper archway truss lintel & backlit Canon Aurebesh "VEHICLE YARD" overhead banner
        add_rot_box(bms["bulkhead"], (0.0, +4.00, 8.15), (28.8, 0.85, 5.10), bevel=0.04)
        add_rot_box(bms["ochre"], (0.0, +3.82, 5.32), (21.6, 0.92, 0.78), bevel=0.04)
        # Crisp UV-mapped "VEHICLE YARD" banner facing -Y toward incoming player!
        add_uv_mapped_quad(
            bms["sign"],
            (-4.20, +3.32, 5.02),
            (+4.20, +3.32, 5.02),
            (+4.20, +3.32, 5.62),
            (-4.20, +3.32, 5.62),
            u0=0.02, v0=0.52, u1=0.98, v1=0.98,
        )
        # Hazard threshold stripe separating Concourse from Orbital Apron
        add_rot_box(bms["hazard"], (0.0, +4.00, 0.012), (20.6, 0.62, 0.024), bevel=0.005)

        # =========================================================================
        # ZONE 2: BIG ORBITAL HANGAR APRON (X in [-18..+18], Y in [+4..+24], Vaulted H = 9.8..11.0m)
        # =========================================================================
        # Flush apron floor deck strictly at Z = 0.000
        add_rot_box(bms["deck"], (0.0, +14.0, -0.10), (36.8, 20.6, 0.20), bevel=0.01, uv_scale=0.14)
        # Stepped vaulted industrial hangar ceiling (flush within X=[-18.4..+18.4], zero corner poke-out!)
        add_rot_box(bms["bulkhead"], (0.0, +14.0, 10.95), (24.4, 20.8, 0.34), bevel=0.02, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (-15.05, +14.0, 10.22), (6.50, 20.6, 0.34), (0.0, -13.0, 0.0), 0.02, uv_scale=0.14)
        add_rot_box(bms["bulkhead"], (+15.05, +14.0, 10.22), (6.50, 20.6, 0.34), (0.0, +13.0, 0.0), 0.02, uv_scale=0.14)
        # Side hangar walls (West X = -18.3, East X = +18.3)
        add_rot_box(bms["bulkhead"], (-18.30, +14.0, 4.90), (0.60, 20.8, 9.80), bevel=0.03, uv_scale=0.15)
        add_rot_box(bms["bulkhead"], (+18.30, +14.0, 4.90), (0.60, 20.8, 9.80), bevel=0.03, uv_scale=0.15)

        # 5 Dramatic Chamfered Ribbed Steel Hangar Vault Arches (H = 9.6..10.8 m!)
        for gy in (5.8, 9.8, 13.8, 17.8, 21.8):
            # Heavy vertical wall piers + angled vaulted haunch ribs + crown girder
            add_rot_box(bms["ochre"], (-17.68, gy, 4.70), (0.72, 0.88, 9.20), bevel=0.04)
            add_rot_box(bms["ochre"], (+17.68, gy, 4.70), (0.72, 0.88, 9.20), bevel=0.04)
            add_rot_box(bms["bench"], (-15.20, gy, 9.40), (5.40, 0.68, 0.72), (0.0, -18.0, 0.0), 0.03)
            add_rot_box(bms["bench"], (+15.20, gy, 9.40), (5.40, 0.68, 0.72), (0.0, +18.0, 0.0), 0.03)
            add_rot_box(bms["bulkhead"], (0.0, gy, 10.30), (25.2, 0.74, 0.86), bevel=0.03)
            # Caged overhead hangar high-bay floodlight banks along vault ribs
            for fx in (-10.5, -3.5, +3.5, +10.5):
                add_rot_box(bms["bench"], (fx, gy, 9.80), (2.40, 0.42, 0.16), bevel=0.02)
                add_rot_box(bms["amber"], (fx, gy, 9.70), (2.10, 0.24, 0.06), bevel=0.01)

        # Longitudinal steel ceiling purlins linking vault arches
        for px_r in (-11.0, 0.0, +11.0):
            add_rot_box(bms["bench"], (px_r, +14.0, 10.56), (0.40, 19.6, 0.36), bevel=0.02)

        # Side fuel & power umbilical conduit bundles + Articulated Fuel/Coolant Umbilical Arms!
        for sx, in_sgn in ((-17.65, +1.0), (+17.65, -1.0)):
            add_rot_cyl(bms["bench"], (sx, 14.0, 2.75), 0.22, 19.2, segs=14, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["manifold"], (sx, 14.0, 5.45), 0.16, 19.2, segs=14, rot_deg=(90.0, 0.0, 0.0))
            add_rot_cyl(bms["ochre"], (sx, 14.0, 3.25), 0.12, 19.2, segs=12, rot_deg=(90.0, 0.0, 0.0))
            # Articulated overhead fuel/coolant umbilical arms at Y = +8.0 and Y = +19.8
            add_umbilical_arm(sx, +8.0, in_sgn)
            add_umbilical_arm(sx, +19.8, in_sgn)

        # =========================================================================
        # HEAVY DOUBLE-GIRDER OVERHEAD TRAVELING BRIDGE CRANE WITH CHAIN HOIST HOOK
        # =========================================================================
        # Longitudinal flanged runway crane rails mounted to wall piers at X = +-16.85, Z = 8.40
        for rx in (-16.85, +16.85):
            add_rot_box(bms["ochre"], (rx, +14.2, 8.40), (0.52, 19.0, 0.56), bevel=0.03)
            add_rot_box(bms["manifold"], (rx, +14.2, 8.70), (0.28, 19.0, 0.12), bevel=0.01)
        # Double-girder crane bridge spanning full width X = -16.8..+16.8 at Y = +12.4
        crane_y = +12.40
        for dy_g in (-0.68, +0.68):
            add_rot_box(bms["ochre"], (0.0, crane_y + dy_g, 8.15), (34.0, 0.38, 0.72), bevel=0.03)
            add_rot_box(bms["hazard"], (0.0, crane_y + dy_g, 7.82), (33.4, 0.42, 0.12), bevel=0.01)
        # End trucks (wheeled bogies riding on runway rails)
        for ex_b in (-16.85, +16.85):
            add_rot_box(bms["bench"], (ex_b, crane_y, 8.20), (0.78, 2.50, 0.66), bevel=0.03)
        # Bridge maintenance catwalk deck + handrail posts along north girder
        add_rot_box(bms["bench"], (0.0, crane_y + 1.15, 8.00), (32.8, 0.62, 0.08), bevel=0.01)
        add_rot_box(bms["ochre"], (0.0, crane_y + 1.44, 8.78), (32.8, 0.06, 0.06), bevel=0.01)
        for px_h in range(-14, 15, 4):
            add_rot_box(bms["bench"], (float(px_h), crane_y + 1.44, 8.40), (0.06, 0.06, 0.78), bevel=0.01)
        # Motorized Hoist Trolley Carriage positioned above Bay 2/3 aisle (X = -3.4)
        tx_c = -3.40
        add_rot_box(bms["bench"], (tx_c, crane_y, 8.32), (2.40, 1.90, 0.56), bevel=0.03)
        add_rot_cyl(bms["manifold"], (tx_c, crane_y, 8.04), 0.34, 1.35, segs=18, rot_deg=(0.0, 90.0, 0.0))
        add_rot_box(bms["ochre"], (tx_c + 0.95, crane_y, 8.45), (0.58, 0.78, 0.52), bevel=0.03)
        # Twin heavy vertical hoist chains descending safely to forged hook block at Z = 5.35 m
        for dx_ch in (-0.28, +0.28):
            add_rot_cyl(bms["manifold"], (tx_c + dx_ch, crane_y, 6.72), 0.036, 2.55, segs=10)
        # Heavy yellow-black hazard pulley sheave block + forged steel crane hook (high & clear!)
        add_rot_box(bms["hazard"], (tx_c, crane_y, 5.42), (0.76, 0.42, 0.48), bevel=0.03)
        add_rot_cyl(bms["bench"], (tx_c, crane_y, 5.10), 0.10, 0.24, segs=14)
        add_ring(bms["manifold"], (tx_c, crane_y, 4.86), 0.20, 0.055, major_segs=18, minor_segs=8, rot_deg=(90.0, 0.0, 0.0))

        # =========================================================================
        # 5 FLUSH SHOWCASE DISPLAY BAYS + CANON AUREBESH BAY NUMBERS (01..05) + LAUNCH CHEVRONS
        # =========================================================================
        for idx_p, (_stem, px, py) in enumerate(DISPLAY_PAD_CENTERS):
            pw, pd = 5.80, 11.20
            # Front & Rear hazard borders (flush at Z = 0.000..0.020)
            add_rot_box(bms["hazard"], (px, py - pd * 0.5, 0.010), (pw, 0.26, 0.020), bevel=0.004)
            add_rot_box(bms["hazard"], (px, py + pd * 0.5, 0.010), (pw, 0.26, 0.020), bevel=0.004)
            # Left & Right flush ochre perimeter deck rails
            add_rot_box(bms["ochre"], (px - pw * 0.5, py, 0.010), (0.18, pd, 0.020), bevel=0.004)
            add_rot_box(bms["ochre"], (px + pw * 0.5, py, 0.010), (0.18, pd, 0.020), bevel=0.004)
            # Flush recessed centerline launch rail running out toward the North Launch Bay
            add_rot_box(bms["bench"], (px, py + pd * 0.5 + 1.35, 0.006), (0.42, 2.50, 0.012), bevel=0.003)
            # Directional forward launch-track guide chevrons (pointing +Y toward forcefield!)
            for cy_ch in (py + pd * 0.5 + 0.85, py + pd * 0.5 + 1.85):
                add_rot_box(bms["ochre"], (px - 0.32, cy_ch, 0.010), (0.76, 0.16, 0.018), (0.0, 0.0, +32.0), 0.003)
                add_rot_box(bms["ochre"], (px + 0.32, cy_ch, 0.010), (0.76, 0.16, 0.018), (0.0, 0.0, -32.0), 0.003)
            # Flush deck-mounted Canon Aurebesh Bay Plaque (`B01`..`B05`) at front viewing edge!
            u0_p = idx_p * 0.20 + 0.012
            u1_p = (idx_p + 1) * 0.20 - 0.012
            add_rot_box(bms["bench"], (px, py - pd * 0.5 - 0.65, 0.006), (1.76, 0.92, 0.012), bevel=0.003)
            add_uv_mapped_quad(
                bms["sign"],
                (px - 0.82, py - pd * 0.5 - 1.06, 0.014),
                (px + 0.82, py - pd * 0.5 - 1.06, 0.014),
                (px + 0.82, py - pd * 0.5 - 0.24, 0.014),
                (px - 0.82, py - pd * 0.5 - 0.24, 0.014),
                u0=u0_p, v0=0.02, u1=u1_p, v1=0.49,
            )
            # 4 low-profile armored corner amber deck guidance pucks (0.20 m tall, clear of gear)
            for cx_o in (-pw * 0.48, +pw * 0.48):
                for cy_o in (-pd * 0.48, +pd * 0.48):
                    add_tapered_box(
                        bms["bench"],
                        (px + cx_o, py + cy_o, 0.09),
                        bot_xy=(0.30, 0.30),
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

        # Recessed Apron side safety hazard edge strips along West/East walls
        add_rot_box(bms["hazard"], (-17.10, +14.0, 0.010), (0.34, 19.2, 0.020), bevel=0.004)
        add_rot_box(bms["hazard"], (+17.10, +14.0, 0.010), (0.34, 19.2, 0.020), bevel=0.004)

        # =========================================================================
        # NORTH LAUNCH BAY (Y = +24.0): MASSIVE CHAMFERED BLAST-GATE JAMBS,
        # MAGNETIC PROJECTOR COILS, EXTERIOR CITADEL MASTS, & REAL TRANSLUCENT
        # SHIMMERING BLUE FORCEFIELD SHIELD FACING CITADEL SPACE!
        # =========================================================================
        # Massive left/right armored blast-gate piers & upper lintel header (OPEN aperture X=[-12.9..+12.9], Z=[0.06..7.94]!)
        add_rot_box(bms["bulkhead"], (-15.70, +24.15, 4.95), (5.30, 1.10, 9.90), bevel=0.06)
        add_rot_box(bms["bulkhead"], (+15.70, +24.15, 4.95), (5.30, 1.10, 9.90), bevel=0.06)
        add_rot_box(bms["bulkhead"], (0.0, +24.15, 9.45), (36.8, 1.10, 3.00), bevel=0.06)
        # Iconic Star Wars 45-deg chamfered upper hangar corner gusset knees
        add_rot_box(bms["bench"], (-12.30, +23.85, 7.35), (2.40, 0.85, 0.90), (0.0, +42.0, 0.0), 0.04)
        add_rot_box(bms["bench"], (+12.30, +23.85, 7.35), (2.40, 0.85, 0.90), (0.0, -42.0, 0.0), 0.04)
        # Burnt-ochre armored blast-door pocket tracks framing the 25.8m x 7.8m mouth
        add_rot_box(bms["ochre"], (0.0, +23.58, 8.10), (26.8, 0.46, 0.48), bevel=0.03)
        add_rot_box(bms["ochre"], (-13.15, +23.58, 4.05), (0.46, 0.46, 8.10), bevel=0.03)
        add_rot_box(bms["ochre"], (+13.15, +23.58, 4.05), (0.46, 0.46, 8.10), bevel=0.03)
        # Floor magnetic emitter trough & threshold hazard apron right along Y = +23.75
        add_rot_box(bms["hazard"], (0.0, +23.45, 0.012), (25.8, 0.65, 0.024), bevel=0.005)
        add_rot_box(bms["bench"], (0.0, +24.08, 0.025), (25.8, 0.36, 0.050), bevel=0.01)
        add_rot_box(bms["emitter"], (0.0, +24.08, 0.056), (25.2, 0.14, 0.024), bevel=0.005)

        # Perimeter Magnetic Field Projector Rings & Emitter Coils (8 side + 7 overhead!)
        for pz in (1.40, 3.20, 5.00, 6.75):
            add_magnetic_projector_coil(-12.92, +23.96, pz, (0.0, 0.0, 0.0))
            add_magnetic_projector_coil(+12.92, +23.96, pz, (0.0, 0.0, 0.0))
        for px_e in (-10.5, -7.0, -3.5, 0.0, +3.5, +7.0, +10.5):
            add_magnetic_projector_coil(px_e, +23.96, 7.92, (0.0, 90.0, 0.0))

        # Overhead launch bay amber clearance beacons
        for bx in (-11.2, -5.6, 0.0, +5.6, +11.2):
            add_rot_box(bms["bench"], (bx, +23.42, 7.72), (1.30, 0.30, 0.28), bevel=0.02)
            add_rot_box(bms["amber"], (bx, +23.30, 7.72), (1.06, 0.14, 0.16), bevel=0.01)

        # EXTERIOR CITADEL STATION LANDING DECK LIP & APPROACH BEACON MASTS BEYOND THE FORCEFIELD!
        # Clearly visible RIGHT THROUGH the shimmering translucent blue containment field!
        # Exterior grated launch sill extending from Y = +24.4..+26.0
        add_rot_box(bms["bench"], (0.0, +25.20, -0.14), (30.8, 1.80, 0.28), bevel=0.03)
        add_rot_box(bms["hazard"], (0.0, +26.02, -0.02), (26.4, 0.22, 0.08), bevel=0.01)
        # Left & Right exterior cantilevered Citadel orbital docking guide booms & vertical beacon masts
        # Placed cleanly inside X = +-11.2 so BOTH exterior masts shine right through the translucent blue shield!
        for sx in (-1.0, +1.0):
            mx_boom = sx * 11.40
            # Horizontal space-side guide boom reaching Y = +28.4
            add_rot_box(bms["bulkhead"], (mx_boom, +26.55, 0.42), (0.78, 4.10, 0.64), bevel=0.04)
            add_rot_box(bms["ochre"], (mx_boom, +26.55, 0.82), (0.56, 3.80, 0.22), bevel=0.02)
            # Tall vertical exterior Citadel approach beacon mast visible through the blue shield!
            add_rot_cyl(bms["manifold"], (mx_boom, +28.35, 3.85), 0.18, 7.40, segs=16, r2=0.10)
            # Horizontal cross-arms + glowing amber approach strobes along the exterior mast
            for mz in (2.20, 4.60, 6.95):
                add_rot_box(bms["bench"], (mx_boom, +28.35, mz), (1.45, 0.20, 0.18), bevel=0.02)
                add_rot_box(bms["amber"], (mx_boom - sx * 0.55, +28.35, mz + 0.16), (0.34, 0.24, 0.22), bevel=0.02)
            # Exterior guide rail strobe pucks along the cantilevered boom
            for my in (+25.4, +26.8, +28.1):
                add_rot_box(bms["amber"], (mx_boom, my, 1.04), (0.28, 0.28, 0.16), bevel=0.01)

        # REAL TRANSLUCENT (`alphaMode="BLEND"`) SHIMMERING BLUE-CYAN EXTERIOR FORCEFIELD SHIELD!
        # Subdivided cleanly across the entire 25.8 m x 7.88 m Launch Bay aperture (ZERO opaque wall!).
        # Oriented facing -Y (inward toward hangar viewer) + `doubleSided=True` so readable from BOTH sides!
        add_uv_mapped_quad(
            bms["forcefield"],
            (-12.90, +24.08, 0.06),
            (+12.90, +24.08, 0.06),
            (+12.90, +24.08, 7.94),
            (-12.90, +24.08, 7.94),
            u0=0.0, v0=0.0, u1=1.0, v1=1.0,
            nx_div=12, nz_div=4,
        )

        objs = []
        for key, bm in bms.items():
            o = make_clean_obj(
                f"CitYard_{key}",
                bm,
                mats[key],
                smooth=(key in ("manifold", "forcefield", "toolchest")),
                recalc=(key not in ("forcefield", "sign", "holo")),
            )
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
        description="Build Module 074 Big Orbital Garage & Vehicle Yard room GLB (pr_cit_yard.glb)."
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
