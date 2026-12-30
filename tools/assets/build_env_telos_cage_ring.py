#!/usr/bin/env python3
"""
Project Redemption — Telos Citadel Station (`207tel`) Octagonal Cage Match Arena
Clean-room Blender 4.5 + NumPy generator for `pack/models/pr_tel_ring_room.glb`.

Exact Geometry Contract (`#407`, aligned 1:1 with `engine/sim/src/phase_a.rs`):
  - Local origin `(0, 0, 0)` maps to `TEL_RING_CENTER = [28.5, -2.5, 10.20]`.
  - Flat-sided regular Octagon (vertices at `22.5 deg + k * 45 deg`, flat N/S/E/W + 45 deg walls):
    - Inner cage fence apothem: `8.00 m` (vertex radius `8.659 m`, `16.0 m` flat-to-flat).
    - Walkmesh apothem (`phase_a.rs`): `7.65 m` (`0.35 m` clean collision margin inside cage walls).
    - South wall (`-Y`, `Y = -8.00 m`) features a `3.80 m` wide x `3.15 m` tall open fighter gate
      (`X in [-1.90, +1.90]`) framing `TEL_RING_EXIT_DOOR` (`pr_ring_door.glb`, local `[0, -7.30, 0]`).
  - ZERO z-fighting floor:
    - Single continuous flat octagonal shock-canvas fight floor at EXACT `Z = 0.000 m` (`a <= 8.05 m`),
      with ALL boundary stripes, central Citadel Shock-Boxing crest, fighter marks, and scuffs
      baked into a crisp `1024x1024` PBR albedo/normal/ORM map (ZERO coplanar decals!).
    - Outer spectator deck stepped cleanly down to `Z = -0.16 m` (`a = 8.05..11.55 m`) with non-overlapping
      South gate entry walkway flush at `Z = 0.000 m` (`Y = -8.05..-11.55 m`).
  - Badass 3951 BBY Steel Cage + 100% Enclosed Citadel Arena Chamber (`a = 11.50 m`, `H = 6.00 m`):
    - 8 chamfered gunmetal/copper corner steel posts (`R = 8.66 m`, `Z = -0.16..3.65 m`) + dark padded bolsters.
    - 7 full 3D industrial steel cage walls + 2 South gate wings (solid lower skirt + 14 vertical bars +
      3-bay X-bracing + 4 horizontal tension rails per wall — crisp 3D geometry, zero alpha mush!).
    - Enclosed weathered teal-slate Citadel outer bulkheads, elevated spectator balcony + guardrail,
      4 tilted overhead Patron Holo-Viewscreens, suspended octagonal steel light truss, and solid ceiling.
  - Lean budget (`<= 12,000 tris`), `0.0%` inverted UVs, `0` degenerate tris, `0` red backfaces,
    strictly bloom-safe (`<= 0.79` sRGB), `odyssey_z_up = true`, `target_min_z = None`.

Usage:
  blender -b -t 4 --python tools/assets/build_env_telos_cage_ring.py -- --pack-dir pack
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    _draw_seg,
    add_beveled_box,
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

# ---------------------------------------------------------------------------
# Octagon Constants (`#407`)
# ---------------------------------------------------------------------------
COS_225 = math.cos(math.radians(22.5))
TAN_225 = math.tan(math.radians(22.5))

A_CAGE = 8.00               # Inner cage fence apothem (16.0 m flat-to-flat)
A_MAT = 8.05                # Fight canvas octagon edge (just beneath cage skirt, zero overlap!)
A_CHAMBER = 11.50           # Outer enclosed Citadel chamber bulkhead apothem
Z_DECK_OUT = -0.16          # Stepped-down outer spectator floor Z (non-coplanar with Z=0.000!)
Z_CEIL = 6.00               # Solid enclosed ceiling Z
GATE_HALF_W = 1.90          # 3.80 m wide open South fighter gate (frames 2.66 m pr_ring_door!)
GATE_TOP_Z = 3.15           # Clear height above 2.91 m pr_ring_door


def oct_verts(apothem: float) -> list[tuple[float, float]]:
    """Returns 8 CCW octagon vertices at `22.5 deg + k*45 deg` (flat N/S/E/W + 45 deg sides)."""
    r = apothem / COS_225
    pts = []
    for k in range(8):
        ang = math.radians(22.5 + k * 45.0)
        pts.append((r * math.cos(ang), r * math.sin(ang)))
    return pts


def _make_clean_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc_normals: bool = False,
) -> bpy.types.Object:
    if recalc_normals and len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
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


def _add_oriented_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    yaw: float = 0.0,
    pitch: float = 0.0,
    roll: float = 0.0,
    uv_scale: float = 0.55,
    omit_caps: bool = False,
) -> None:
    """Adds a crisp lean box (12 tris closed, or 8 tris with top/bottom caps omitted for embedded bars)
    with strictly outward normals and positive UVs."""
    hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
    rot = Euler((pitch, roll, yaw), "XYZ").to_matrix()
    ctr = Vector(center)
    uv_layer = bm.loops.layers.uv.verify()

    local_corners = [
        Vector((-hx, -hy, -hz)),  # 0
        Vector((+hx, -hy, -hz)),  # 1
        Vector((+hx, +hy, -hz)),  # 2
        Vector((-hx, +hy, -hz)),  # 3
        Vector((-hx, -hy, +hz)),  # 4
        Vector((+hx, -hy, +hz)),  # 5
        Vector((+hx, +hy, +hz)),  # 6
        Vector((-hx, +hy, +hz)),  # 7
    ]
    verts = [bm.verts.new(ctr + rot @ p) for p in local_corners]

    # Outward CCW faces with exact metric (u_len, v_len) dimensions
    face_specs = [
        ((0, 1, 5, 4), size[0], size[2]),  # -Y
        ((1, 2, 6, 5), size[1], size[2]),  # +X
        ((2, 3, 7, 6), size[0], size[2]),  # +Y
        ((3, 0, 4, 7), size[1], size[2]),  # -X
    ]
    if not omit_caps:
        face_specs.append(((4, 5, 6, 7), size[0], size[1]))  # +Z
        face_specs.append(((3, 2, 1, 0), size[0], size[1]))  # -Z

    for (i0, i1, i2, i3), fu, fv in face_specs:
        u1 = max(0.08, fu * uv_scale)
        v1 = max(0.08, fv * uv_scale)
        f = bm.faces.new((verts[i0], verts[i1], verts[i2], verts[i3]))
        for lp, uv in zip(f.loops, ((0.0, 0.0), (u1, 0.0), (u1, v1), (0.0, v1))):
            lp[uv_layer].uv = uv


def _add_bar_between(
    bm: bmesh.types.BMesh,
    p0: tuple[float, float, float],
    p1: tuple[float, float, float],
    width: float,
    depth: float,
    wall_normal: tuple[float, float, float],
    uv_scale: float = 0.7,
) -> None:
    """Adds a lean 4-sided (8-tri) rectangular steel bar/brace between `p0` and `p1` aligned to `wall_normal`."""
    a = Vector(p0)
    b = Vector(p1)
    d = b - a
    length = d.length
    if length < 1e-4:
        return
    z_axis = d / length
    y_axis = Vector(wall_normal).normalized()
    x_axis = y_axis.cross(z_axis)
    if x_axis.length < 1e-5:
        x_axis = Vector((1.0, 0.0, 0.0))
    else:
        x_axis.normalize()
    y_axis = z_axis.cross(x_axis).normalized()

    hw = width * 0.5
    hd = depth * 0.5
    uv_layer = bm.loops.layers.uv.verify()

    # Cross-section CCW around +z_axis: (x, y) = (-hw,-hd), (+hw,-hd), (+hw,+hd), (-hw,+hd)
    ring_a = [
        bm.verts.new(a - x_axis * hw - y_axis * hd),
        bm.verts.new(a + x_axis * hw - y_axis * hd),
        bm.verts.new(a + x_axis * hw + y_axis * hd),
        bm.verts.new(a - x_axis * hw + y_axis * hd),
    ]
    ring_b = [
        bm.verts.new(b - x_axis * hw - y_axis * hd),
        bm.verts.new(b + x_axis * hw - y_axis * hd),
        bm.verts.new(b + x_axis * hw + y_axis * hd),
        bm.verts.new(b - x_axis * hw + y_axis * hd),
    ]
    u_lens = (width, depth, width, depth)
    v1 = max(0.1, length * uv_scale)
    for k in range(4):
        kn = (k + 1) % 4
        u1 = max(0.05, u_lens[k] * uv_scale)
        f = bm.faces.new((ring_a[k], ring_a[kn], ring_b[kn], ring_b[k]))
        for lp, uv in zip(f.loops, ((0.0, 0.0), (u1, 0.0), (u1, v1), (0.0, v1))):
            lp[uv_layer].uv = uv


def _add_quad(
    bm: bmesh.types.BMesh,
    p0: tuple[float, float, float],
    p1: tuple[float, float, float],
    p2: tuple[float, float, float],
    p3: tuple[float, float, float],
    u_max: float = 1.0,
    v_max: float = 1.0,
) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    f = bm.faces.new((bm.verts.new(p0), bm.verts.new(p1), bm.verts.new(p2), bm.verts.new(p3)))
    for lp, uv in zip(f.loops, ((0.0, 0.0), (u_max, 0.0), (u_max, v_max), (0.0, v_max))):
        lp[uv_layer].uv = uv


# ---------------------------------------------------------------------------
# Procedural Clean-Room 3951 BBY PBR Materials
# ---------------------------------------------------------------------------

def _oct_sdf(x: np.ndarray, y: np.ndarray, apothem: float) -> np.ndarray:
    """Signed distance to a regular flat-sided octagon of given apothem (`<= 0` inside)."""
    ax = np.abs(x)
    ay = np.abs(y)
    diag = (ax + ay) * 0.70710678
    return np.maximum(np.maximum(ax, ay), diag) - apothem


def _build_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}

    # 1. `1024x1024` Single-Surface Gritty Dark Underground Cage-Pit Mat (ZERO coplanar decals!)
    #    World span mapped to UV [0, 1] is [-8.75, +8.75] m (so A_MAT=8.05 fits cleanly inside!)
    h = w = 1024
    span = 17.50
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    # Match Blender UV V=0 bottom (-Y), V=1 top (+Y) -> image row 0 is V=1 (+Y)
    wx = (xx / w - 0.5) * span
    wy = (0.5 - yy / h) * span
    r_dist = np.hypot(wx, wy)

    # Coarse raw battle-worn canvas/concrete grain + heavy boot scuffs + oil/rust pit stains
    weave = (
        0.5
        + 0.25 * np.sin((wx * 34.0) * math.tau) * np.sin((wy * 34.0) * math.tau)
        + 0.25 * np.cos((wx * 17.0 + wy * 17.0) * math.tau)
    )
    grime = fbm(h, w, 20701, octaves=4)
    grit = fbm(h, w, 20709, octaves=4)
    scuffs = fbm(h, w, 20702, octaves=4)
    stains = fbm(h, w, 20705, octaves=3)
    scuff_mask = np.clip((scuffs - 0.48) / 0.24, 0.0, 1.0) * np.clip(1.0 - r_dist / 8.2, 0.25, 1.0)
    oil_stain = np.clip((stains - 0.58) / 0.26, 0.0, 1.0) * 0.48
    # Heavy gritty chalk/concrete dust in the center brawl zone + deep dark perimeter grime near cage
    center_dust = np.exp(-((r_dist / 3.8) ** 2)) * (0.35 + 0.65 * grit)
    edge_ao = np.clip(1.0 - np.clip((r_dist - 6.2) / 2.2, 0.0, 1.0) * 0.46, 0.54, 1.0)

    # Rough taped/welded floor slab seams (every 2.5 m) + micro crack noise
    seam_x = np.exp(-((np.abs((wx + 1.25) % 2.5 - 1.25) / 0.022) ** 2))
    seam_y = np.exp(-((np.abs((wy + 1.25) % 2.5 - 1.25) / 0.022) ** 2))
    seams = np.maximum(seam_x, seam_y) * 0.62

    # Dark gritty raw charcoal-concrete / scuffed canvas floor (`sRGB ~0.09..0.15`, zero clean sheen!)
    base_r = (0.105 + 0.026 * grime + 0.016 * grit + 0.020 * center_dust + 0.008 * weave - 0.032 * seams - 0.030 * oil_stain) * edge_ao
    base_g = (0.108 + 0.024 * grime + 0.015 * grit + 0.019 * center_dust + 0.008 * weave - 0.033 * seams - 0.034 * oil_stain) * edge_ao
    base_b = (0.110 + 0.022 * grime + 0.015 * grit + 0.016 * center_dust + 0.008 * weave - 0.034 * seams - 0.036 * oil_stain) * edge_ao

    # Heavily chipped, scuffed, faded underground stencil paint markings (45%-70% worn down!)
    chip_noise = fbm(h, w, 20713, octaves=4)
    wear = np.clip((1.0 - 0.58 * scuff_mask) * (0.45 + 0.72 * chip_noise), 0.14, 0.88)

    # Outer faded rust-ochre cage-warning octagon at apothem 7.42 m
    d_out = np.abs(_oct_sdf(wx, wy, 7.42))
    m_out_rust = np.clip(1.0 - np.clip((d_out - 0.085) / 0.032, 0.0, 1.0), 0.0, 1.0) * wear
    d_out_dark = np.abs(_oct_sdf(wx, wy, 7.64))
    m_out_dark = np.clip(1.0 - np.clip((d_out_dark - 0.06) / 0.028, 0.0, 1.0), 0.0, 1.0)

    # Faded dirty chalk-white inner octagon line at apothem 4.65 m
    d_mid = np.abs(_oct_sdf(wx, wy, 4.65))
    m_mid_chalk = np.clip(1.0 - np.clip((d_mid - 0.048) / 0.028, 0.0, 1.0), 0.0, 1.0) * wear * 0.72

    # Battered stencil center pit crest (`apothem = 1.95 m` & `1.52 m` + raw crossed stripes)
    d_c1 = np.abs(_oct_sdf(wx, wy, 1.95))
    d_c2 = np.abs(_oct_sdf(wx, wy, 1.52))
    m_crest_rust = np.clip(1.0 - np.clip((d_c1 - 0.06) / 0.028, 0.0, 1.0), 0.0, 1.0) * wear * 0.88
    m_crest_chalk = np.clip(1.0 - np.clip((d_c2 - 0.035) / 0.025, 0.0, 1.0), 0.0, 1.0) * wear * 0.68
    m_medallion = np.clip(1.0 - np.clip((_oct_sdf(wx, wy, 1.48)) / 0.04, 0.0, 1.0), 0.0, 1.0)
    d_diag1 = np.abs(wx - wy) * 0.7071
    d_diag2 = np.abs(wx + wy) * 0.7071
    m_cross = (
        np.maximum(
            np.clip(1.0 - np.clip((d_diag1 - 0.062) / 0.024, 0.0, 1.0), 0.0, 1.0),
            np.clip(1.0 - np.clip((d_diag2 - 0.062) / 0.024, 0.0, 1.0), 0.0, 1.0),
        )
        * m_medallion
        * np.clip((r_dist - 0.42) / 0.05, 0.0, 1.0)
        * np.clip((1.30 - r_dist) / 0.05, 0.0, 1.0)
        * wear * 0.78
    )
    d_hub = np.abs(r_dist - 0.42)
    m_hub = np.clip(1.0 - np.clip((d_hub - 0.042) / 0.022, 0.0, 1.0), 0.0, 1.0) * wear * 0.82

    # Scratched chalk/rust starting circles at (-3.30, 0) & (+3.30, 0)
    m_pc_mark = np.clip(1.0 - np.clip((np.hypot(wx + 3.30, wy) - 0.50) / 0.032, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx + 3.30, wy) - 0.40) / 0.032, 0.0, 1.0) * wear * 0.75
    m_opp_mark = np.clip(1.0 - np.clip((np.hypot(wx - 3.30, wy) - 0.50) / 0.032, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx - 3.30, wy) - 0.40) / 0.032, 0.0, 1.0) * wear * 0.82
    # Faded South entry lane hash lines
    m_south_lane = (
        np.clip(1.0 - np.clip((np.abs(np.abs(wx) - 1.55) - 0.042) / 0.024, 0.0, 1.0), 0.0, 1.0)
        * np.clip((wy + 8.05) / 0.10, 0.0, 1.0)
        * np.clip((-5.60 - wy) / 0.10, 0.0, 1.0)
        * wear * 0.65
    )

    # Composite gritty faded markings cleanly into dark charcoal pit floor
    r = np.clip(base_r * (1.0 - 0.24 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)
    g = np.clip(base_g * (1.0 - 0.24 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)
    b = np.clip(base_b * (1.0 - 0.22 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)

    rust_mask = np.clip(m_out_rust + m_crest_rust + m_hub + m_opp_mark + m_cross, 0.0, 1.0)
    chalk_mask = np.clip(m_mid_chalk + m_crest_chalk + m_pc_mark + m_south_lane, 0.0, 1.0)

    # Muted weathered industrial rust-amber stencil paint (never bright clean yellow!)
    r = r * (1.0 - rust_mask) + 0.36 * rust_mask
    g = g * (1.0 - rust_mask) + 0.21 * rust_mask
    b = b * (1.0 - rust_mask) + 0.08 * rust_mask

    # Dirty scuffed off-white / faded slate-chalk stencil paint (zero neon cyan!)
    r = r * (1.0 - chalk_mask) + 0.27 * chalk_mask
    g = g * (1.0 - chalk_mask) + 0.28 * chalk_mask
    b = b * (1.0 - chalk_mask) + 0.27 * chalk_mask

    # Gritty dusty boot scuffs + subtle dried dark scuff patches in the brawl center
    r = np.clip(r + scuff_mask * 0.034, 0.03, 0.56)
    g = np.clip(g + scuff_mask * 0.032, 0.03, 0.56)
    b = np.clip(b + scuff_mask * 0.030, 0.03, 0.56)
    floor_albedo = np.stack([r, g, b, np.ones((h, w), dtype=np.float32)], axis=-1).astype(np.float32)

    floor_h = np.clip(0.50 + 0.22 * weave + 0.18 * grit + 0.10 * grime - 0.36 * seams - 0.10 * scuff_mask, 0.0, 1.0)
    floor_nrm = height_to_normal(floor_h, strength=2.25)
    floor_ao = np.clip(edge_ao - 0.18 * seams - 0.10 * oil_stain, 0.45, 1.0).astype(np.float32)
    # Strictly matte rough concrete/canvas (`0.78..0.94`, zero plastic sheen!)
    floor_rough = np.clip(0.87 - 0.04 * rust_mask - 0.04 * oil_stain + 0.06 * scuff_mask + 0.05 * grit, 0.78, 0.94).astype(np.float32)
    floor_orm = np.stack([floor_ao, floor_rough, np.zeros((h, w), dtype=np.float32)], axis=-1)

    mats["canvas"] = make_pbr_mat(
        "pr_ring_oct_canvas",
        tmp_dir,
        floor_albedo,
        normal=floor_nrm,
        orm=floor_orm,
        alpha_mode="OPAQUE",
        double_sided=False,
    )

    # Helper for battered, scratched, oil-stained underground industrial metals (`512x512`)
    def make_metal(
        name: str, rgb: tuple[float, float, float], seed: int, metallic: float, rough: float,
        seams_n: int = 4, grime_amt: float = 0.26, rust_amt: float = 0.08,
    ) -> bpy.types.Material:
        mh = mw = 512
        bn = brushed_noise(mh, mw, seed, horiz=True)
        gr = fbm(mh, mw, seed + 11, octaves=4)
        streaks = brushed_noise(mh, mw, seed + 29, horiz=False)  # vertical oil/water grime drips!
        yy_m, xx_m = np.mgrid[0:mh, 0:mw].astype(np.float32)
        u_m, v_m = xx_m / mw, yy_m / mh
        seam = np.zeros((mh, mw), dtype=np.float32)
        if seams_n > 0:
            gx = (np.abs(((u_m * seams_n) + 0.01) % 1.0 - 0.01) < 0.014).astype(np.float32)
            gy = (np.abs(((v_m * seams_n) + 0.01) % 1.0 - 0.01) < 0.014).astype(np.float32)
            seam = np.maximum(gx, gy)
        # Edge scratches + weld grime + subtle rust oxidation patches
        rust_m = np.clip((gr - 0.56) / 0.28, 0.0, 1.0) * rust_amt
        drip_dark = np.clip((0.55 - streaks) * 1.4, 0.0, 1.0) * grime_amt
        wear_m = np.clip(0.82 + 0.24 * bn + 0.18 * (gr - 0.5) - drip_dark - 0.34 * seam, 0.32, 1.12)
        alb = np.stack([
            np.clip(rgb[0] * wear_m + rust_m * 0.26, 0.02, 0.68),
            np.clip(rgb[1] * wear_m + rust_m * 0.12, 0.02, 0.68),
            np.clip(rgb[2] * wear_m + rust_m * 0.04, 0.02, 0.68),
            np.ones((mh, mw), dtype=np.float32),
        ], axis=-1).astype(np.float32)
        ht = np.clip(0.55 + 0.24 * bn + 0.16 * gr - 0.42 * seam - 0.12 * drip_dark, 0.0, 1.0)
        nrm = height_to_normal(ht, strength=2.35)
        ao_m = np.clip(0.90 - 0.28 * seam - 0.16 * drip_dark - 0.10 * (1.0 - gr), 0.42, 1.0).astype(np.float32)
        rgh = np.clip(rough + 0.16 * (0.5 - bn) + 0.12 * drip_dark + 0.14 * rust_m + 0.10 * seam, 0.36, 0.94).astype(np.float32)
        met = np.clip(metallic * (1.0 - 0.65 * rust_m - 0.35 * drip_dark), 0.0, 0.92).astype(np.float32)
        return make_pbr_mat(
            name,
            tmp_dir,
            alb,
            normal=nrm,
            orm=np.stack([ao_m, rgh, met], axis=-1),
            alpha_mode="OPAQUE",
            double_sided=False,
        )

    # 2. Scratched/Welded Dark Industrial Raw Iron Cage Bars & Truss (rough dark iron contrasting against shadowy bunker walls!)
    mats["cage_steel"] = make_metal("pr_ring_cage_steel", (0.23, 0.24, 0.25), 20710, metallic=0.76, rough=0.46, seams_n=2, grime_amt=0.28, rust_amt=0.14)
    # 3. Corroded Oxidized Industrial Rust-Bronze Trim (battered collars, brackets, gate trim)
    mats["copper"] = make_metal("pr_ring_copper_trim", (0.30, 0.21, 0.12), 20720, metallic=0.64, rough=0.56, seams_n=2, grime_amt=0.30, rust_amt=0.22)
    # 4. Moody Dark Grime-Streaked Underground Bunker Bulkheads (charcoal iron/concrete pit walls!)
    mats["bulkhead"] = make_metal("pr_ring_bulkhead", (0.105, 0.118, 0.125), 20730, metallic=0.24, rough=0.78, seams_n=4, grime_amt=0.36, rust_amt=0.12)
    # 5. Deep Oil-Stained Industrial Outer Deck, Skirt & Shadowy Ceiling Steel
    mats["dark_deck"] = make_metal("pr_ring_dark_deck", (0.075, 0.080, 0.085), 20740, metallic=0.34, rough=0.74, seams_n=6, grime_amt=0.34, rust_amt=0.10)
    # 6. Battered Scuffed Matte Charcoal-Brown Padded Corner Bolsters (taped leather, zero gloss!)
    mats["pad_bolster"] = make_metal("pr_ring_pad_bolster", (0.095, 0.090, 0.088), 20750, metallic=0.0, rough=0.88, seams_n=0, grime_amt=0.22, rust_amt=0.04)

    # 7. Low-Slung Gritty Warm-Sodium / Dirty Tungsten Caged Overhead Work Lights (bloom-safe!)
    lh = lw = 128
    ly, lx = np.mgrid[0:lh, 0:lw].astype(np.float32)
    lu, lv = lx / lw, ly / lh
    # Industrial protective wire-cage shadow louver bars across the work-lamp lens!
    cage_bar = np.where((((lu * 10.0) % 1.0) < 0.14) | (((lv * 3.0) % 1.0) < 0.12), 0.22, 1.0).astype(np.float32)
    l_r = np.clip(0.74 * cage_bar, 0.0, 0.76)
    l_g = np.clip(0.56 * cage_bar, 0.0, 0.62)
    l_b = np.clip(0.30 * cage_bar, 0.0, 0.36)
    mats["arena_light"] = make_pbr_mat(
        "pr_ring_arena_light",
        tmp_dir,
        np.stack([l_r, l_g, l_b, np.ones((lh, lw), dtype=np.float32)], axis=-1).astype(np.float32),
        emissive=np.stack([l_r, l_g, l_b], axis=-1).astype(np.float32),
        emissive_strength=0.64,
        roughness=0.32,
        metallic=0.0,
        alpha_mode="OPAQUE",
        double_sided=False,
    )

    # 8. Dim Smoldering Sodium-Amber Warning/Gate Indicator (restrained underground pit glow!)
    a_r = np.full((64, 64), 0.66, dtype=np.float32)
    a_g = np.full((64, 64), 0.34, dtype=np.float32)
    a_b = np.full((64, 64), 0.08, dtype=np.float32)
    mats["amber_glow"] = make_pbr_mat(
        "pr_ring_amber_glow",
        tmp_dir,
        np.stack([a_r, a_g, a_b, np.ones((64, 64), dtype=np.float32)], axis=-1).astype(np.float32),
        emissive=np.stack([a_r, a_g, a_b], axis=-1).astype(np.float32),
        emissive_strength=0.52,
        roughness=0.34,
        metallic=0.0,
        alpha_mode="OPAQUE",
        double_sided=False,
    )

    # 9. Gritty Back-Room Amber-Phosphor CRT Betting/Odds Monitor (`512x512`, dim, scratched, zero bright cyan!)
    sh = sw = 512
    sy, sx = np.mgrid[0:sh, 0:sw].astype(np.float32)
    su = sx / sw
    sv = 1.0 - (sy / sh)  # upright v=1 top, v=0 bottom
    scan = 0.80 + 0.20 * np.sin(sv * 110.0 * math.tau)
    vig = np.clip(1.0 - 0.55 * (((su - 0.5) * 1.6) ** 2 + ((sv - 0.5) * 1.6) ** 2), 0.32, 1.0)
    crt_grime = 0.82 + 0.18 * fbm(sh, sw, 20799, octaves=3)
    sr = np.full((sh, sw), 0.045, dtype=np.float32)
    sg = np.full((sh, sw), 0.032, dtype=np.float32)
    sb = np.full((sh, sw), 0.018, dtype=np.float32)

    border = (
        ((np.abs(su - 0.035) < 0.008) | (np.abs(su - 0.965) < 0.008)) & (sv > 0.04) & (sv < 0.96)
    ) | (
        ((np.abs(sv - 0.04) < 0.008) | (np.abs(sv - 0.96) < 0.008)) & (su > 0.035) & (su < 0.965)
    )
    hdr_bar = (su > 0.055) & (su < 0.945) & (sv > 0.81) & (sv < 0.93)
    aureb = render_aurebesh_text(sh, sw, "TELOS CAGE", 0.10, 0.90, 0.83, 0.91, stroke=0.007)

    # Dim Amber-Phosphor Octagon Pit Radar Schematic
    rx = (su - 0.50) * 2.0
    ry = (sv - 0.44) * 2.0
    oct_r1 = np.abs(_oct_sdf(rx, ry, 0.44)) < 0.015
    oct_r2 = np.abs(_oct_sdf(rx, ry, 0.28)) < 0.011
    blip_pc = np.hypot(rx + 0.18, ry) < 0.048
    blip_op = np.hypot(rx - 0.18, ry) < 0.048
    bars_l = (su > 0.07) & (su < 0.20) & (sv > 0.18) & (sv < 0.72) & (((sv * 22.0) % 1.0) < 0.48)
    bars_r = (su > 0.80) & (su < 0.93) & (sv > 0.18) & (sv < 0.72) & (((sv * 22.0) % 1.0) < 0.48)

    dim_amber = border | oct_r2 | bars_l | bars_r
    hot_amber = oct_r1 | blip_op
    pale_blip = blip_pc
    sr = np.where(hdr_bar, 0.12, sr)
    sg = np.where(hdr_bar, 0.07, sg)
    sb = np.where(hdr_bar, 0.025, sb)
    sr = np.where(dim_amber, 0.48, sr)
    sg = np.where(dim_amber, 0.28, sg)
    sb = np.where(dim_amber, 0.08, sb)
    sr = np.where(hot_amber, 0.68, sr)
    sg = np.where(hot_amber, 0.36, sg)
    sb = np.where(hot_amber, 0.09, sb)
    sr = np.where(pale_blip, 0.56, sr)
    sg = np.where(pale_blip, 0.52, sg)
    sb = np.where(pale_blip, 0.38, sb)
    sr = np.clip(sr + aureb * 0.58, 0.0, 0.68) * scan * vig * crt_grime
    sg = np.clip(sg + aureb * 0.34, 0.0, 0.54) * scan * vig * crt_grime
    sb = np.clip(sb + aureb * 0.08, 0.0, 0.34) * scan * vig * crt_grime

    scr_alb = np.stack([sr, sg, sb, np.ones((sh, sw), dtype=np.float32)], axis=-1).astype(np.float32)
    scr_em = np.stack([sr * 0.85, sg * 0.85, sb * 0.85], axis=-1).astype(np.float32)
    mats["viewscreen"] = make_pbr_mat(
        "pr_ring_viewscreen",
        tmp_dir,
        scr_alb,
        emissive=scr_em,
        emissive_strength=0.48,
        roughness=0.28,
        metallic=0.0,
        alpha_mode="OPAQUE",
        double_sided=False,
    )

    return mats


# ---------------------------------------------------------------------------
# Geometry Builders
# ---------------------------------------------------------------------------

def build_telos_cage_arena(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_canvas = bmesh.new()
    bm_steel = bmesh.new()
    bm_copper = bmesh.new()
    bm_bulk = bmesh.new()
    bm_deck = bmesh.new()
    bm_pad = bmesh.new()
    bm_light = bmesh.new()
    bm_amber = bmesh.new()
    bm_screen = bmesh.new()

    v_cage = oct_verts(A_CAGE)        # R = 8.659 m (inner cage line)
    v_mat = oct_verts(A_MAT)          # R = 8.713 m (canvas floor outer boundary)
    v_ch = oct_verts(A_CHAMBER)       # R = 12.448 m (outer chamber bulkhead)

    # =========================================================================
    # 1. SINGLE-SURFACE ZERO-Z-FIGHTING OCTAGONAL FIGHT CANVAS (`Z = 0.000 m`)
    # =========================================================================
    uv_c = bm_canvas.loops.layers.uv.verify()
    span = 17.50
    c_vert = bm_canvas.verts.new((0.0, 0.0, 0.0))
    mat_ring = [bm_canvas.verts.new((x, y, 0.0)) for x, y in v_mat]
    for k in range(8):
        kn = (k + 1) % 8
        f = bm_canvas.faces.new((c_vert, mat_ring[k], mat_ring[kn]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_c].uv = (0.5 + co.x / span, 0.5 + co.y / span)

    # =========================================================================
    # 2. STEPPED-DOWN OUTER SPECTATOR DECK (`Z = -0.16 m`, ZERO OVERLAP!)
    #    + Flush South Fighter Entry Walkway (`X in [-2.05, +2.05], Y in [-11.50, -8.05]`)
    # =========================================================================
    for k in range(8):
        kn = (k + 1) % 8
        mx0, my0 = v_mat[k]
        mx1, my1 = v_mat[kn]
        cx0, cy0 = v_ch[k]
        cx1, cy1 = v_ch[kn]
        edge_len = math.hypot(mx1 - mx0, my1 - my0)
        # Vertical step-down fascia skirt under canvas rim (facing outward)
        _add_quad(
            bm_deck,
            (mx0, my0, Z_DECK_OUT), (mx1, my1, Z_DECK_OUT),
            (mx1, my1, 0.0), (mx0, my0, 0.0),
            u_max=edge_len * 0.5, v_max=0.25,
        )
        # Outer flat spectator deck trapezoid at Z = -0.16 m (strictly outside a = 8.05 m!)
        _add_quad(
            bm_deck,
            (mx0, my0, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT),
            (cx1, cy1, Z_DECK_OUT), (mx1, my1, Z_DECK_OUT),
            u_max=2.5, v_max=edge_len * 0.45,
        )

    # Flush raised South Entry Threshold Walkway (`Y = -11.50..-8.05`, `Z = 0.000 m`, non-overlapping!)
    _add_quad(
        bm_deck,
        (-2.05, -11.50, 0.0), (+2.05, -11.50, 0.0),
        (+2.05, -A_MAT, 0.0), (-2.05, -A_MAT, 0.0),
        u_max=2.0, v_max=1.8,
    )
    # Side step-risers of South Entry Walkway down to Z_DECK_OUT
    _add_quad(bm_deck, (-2.05, -11.50, Z_DECK_OUT), (-2.05, -A_MAT, Z_DECK_OUT), (-2.05, -A_MAT, 0.0), (-2.05, -11.50, 0.0), 1.8, 0.2)
    _add_quad(bm_deck, (+2.05, -A_MAT, Z_DECK_OUT), (+2.05, -11.50, Z_DECK_OUT), (+2.05, -11.50, 0.0), (+2.05, -A_MAT, 0.0), 1.8, 0.2)

    # =========================================================================
    # 3. 8 HEAVY OCTAGONAL STEEL CORNER POSTS + PADDED BOLSTERS (`R = 8.66 m`)
    # =========================================================================
    for k in range(8):
        px, py = v_cage[k]
        ang = math.radians(22.5 + k * 45.0)
        ca, sa = math.cos(ang), math.sin(ang)
        # Main heavy chamfered steel corner column (`Z = -0.16..3.62 m`)
        _add_oriented_box(bm_steel, (px + ca * 0.08, py + sa * 0.08, 1.73), (0.28, 0.28, 3.78), yaw=ang, uv_scale=0.55)
        # Bolted copper-bronze base collar & upper capital flange
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 0.14), (0.38, 0.38, 0.34), yaw=ang, uv_scale=0.7)
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 3.54), (0.36, 0.36, 0.18), yaw=ang, uv_scale=0.7)
        # Glowing amber corner post indicator pip facing inward toward arena center
        _add_oriented_box(bm_amber, (px - ca * 0.04, py - sa * 0.04, 3.54), (0.06, 0.20, 0.10), yaw=ang, uv_scale=1.0)
        # Dark matte padded shock-boxing impact bolster on the inner face of every corner post!
        _add_oriented_box(bm_pad, (px - ca * 0.08, py - sa * 0.08, 1.82), (0.14, 0.26, 2.74), yaw=ang, uv_scale=0.6)

    # =========================================================================
    # 4. 7 FULL 3D STEEL CAGE MATCH FENCE WALLS + SOUTH FIGHTER GATE (`k = 5`)
    # =========================================================================
    def build_cage_span(
        ax: float, ay: float, bx: float, by: float,
        out_nx: float, out_ny: float,
        n_vbars: int, n_xbays: int,
    ) -> None:
        dx, dy = bx - ax, by - ay
        span_len = math.hypot(dx, dy)
        if span_len < 0.2:
            return
        tx, ty = dx / span_len, dy / span_len
        mx, my = 0.5 * (ax + bx), 0.5 * (ay + by)
        yaw = math.atan2(ty, tx)
        wn = (out_nx, out_ny, 0.0)

        # Solid armored lower ring skirt (`Z = -0.16..0.44 m`) + weathered copper bumper rail (`Z = 0.44..0.50 m`)
        _add_oriented_box(bm_deck, (mx + out_nx * 0.05, my + out_ny * 0.05, 0.14), (span_len, 0.16, 0.60), yaw=yaw, uv_scale=0.5)
        _add_oriented_box(bm_copper, (mx + out_nx * 0.04, my + out_ny * 0.04, 0.47), (span_len, 0.14, 0.075), yaw=yaw, uv_scale=0.6)

        # 4 heavy industrial horizontal steel tension rails (`Z = 1.22, 1.96, 2.70, 3.42 m`)
        for rz, rh in ((1.22, 0.065), (1.96, 0.075), (2.70, 0.065), (3.42, 0.12)):
            _add_oriented_box(bm_steel, (mx + out_nx * 0.04, my + out_ny * 0.04, rz), (span_len, 0.09, rh), yaw=yaw, uv_scale=0.6)

        # Chunky welded industrial iron vertical cage bars (`6.0 x 5.6 cm`, zero sub-pixel shimmer at 720p/1080p!)
        for vi in range(1, n_vbars + 1):
            t = vi / (n_vbars + 1)
            vx = ax + dx * t + out_nx * 0.04
            vy = ay + dy * t + out_ny * 0.04
            _add_oriented_box(bm_steel, (vx, vy, 1.94), (0.060, 0.056, 2.88), yaw=yaw, uv_scale=0.7, omit_caps=True)

        # Heavy welded industrial iron X-bracing straps (`6.4 x 4.8 cm`, thick rough silhouette, zero aliasing!)
        for bi in range(n_xbays):
            t0 = bi / n_xbays
            t1 = (bi + 1) / n_xbays
            p00 = (ax + dx * t0 + out_nx * 0.04, ay + dy * t0 + out_ny * 0.04, 0.52)
            p10 = (ax + dx * t1 + out_nx * 0.04, ay + dy * t1 + out_ny * 0.04, 0.52)
            p01 = (ax + dx * t0 + out_nx * 0.04, ay + dy * t0 + out_ny * 0.04, 3.36)
            p11 = (ax + dx * t1 + out_nx * 0.04, ay + dy * t1 + out_ny * 0.04, 3.36)
            _add_bar_between(bm_steel, p00, p11, 0.064, 0.048, wn)
            _add_bar_between(bm_steel, p10, p01, 0.064, 0.048, wn)

    for k in range(8):
        kn = (k + 1) % 8
        x0, y0 = v_cage[k]
        x1, y1 = v_cage[kn]
        # Mid-angle outward normal of wall k (`45 deg + k*45 deg`)
        wall_ang = math.radians(45.0 + k * 45.0)
        wnx, wny = math.cos(wall_ang), math.sin(wall_ang)

        if k == 5:
            # SOUTH WALL (`Y = -8.00 m`, `x0 = -3.314` -> `x1 = +3.314`):
            # Clean 3.60 m clear fighter gate (`|X| < 1.80`, framing `pr_ring_door.glb` at local Y=-7.85
            # `X in [-1.33, +1.33], Z in [0, 2.91]` AND walkable alcove `X in [-1.60, +1.60]` cleanly!)
            build_cage_span(x0 + 0.14, y0, -GATE_HALF_W - 0.06, y0, wnx, wny, n_vbars=2, n_xbays=1)
            build_cage_span(+GATE_HALF_W + 0.06, y1, x1 - 0.14, y1, wnx, wny, n_vbars=2, n_xbays=1)
            # Heavy steel + corroded-bronze Fighter Gate Stanchions (`inner face |X|=1.80, Y=-8.04`)
            for sx in (-1.0, 1.0):
                gx = sx * (GATE_HALF_W + 0.02)
                _add_oriented_box(bm_steel, (gx, -A_CAGE - 0.04, 1.76), (0.24, 0.30, 3.60), uv_scale=0.6)
                _add_oriented_box(bm_copper, (gx, -A_CAGE - 0.04, 0.18), (0.30, 0.36, 0.36), uv_scale=0.7)
                _add_oriented_box(bm_copper, (gx, -A_CAGE - 0.04, GATE_TOP_Z + 0.02), (0.30, 0.36, 0.14), uv_scale=0.7)
                # Recessed warm-amber vertical exit jamb indicator strip facing inward into pit!
                _add_oriented_box(bm_amber, (gx - sx * 0.11, -A_CAGE + 0.115, 1.65), (0.055, 0.035, 2.15), uv_scale=1.0)
            # Heavy armored overhead gate header lintel (`Z_bot = 3.06 > 2.91 door height -> zero clip!`)
            _add_oriented_box(bm_steel, (0.0, -A_CAGE - 0.04, GATE_TOP_Z + 0.16), (GATE_HALF_W * 2.0 + 0.36, 0.32, 0.42), uv_scale=0.55)
            # Low-slung battered caged warm-amber industrial EXIT bulkhead light right on the South gate lintel!
            _add_oriented_box(bm_steel, (0.0, -A_CAGE + 0.16, GATE_TOP_Z + 0.14), (2.40, 0.14, 0.24), uv_scale=0.6)
            _add_oriented_box(bm_copper, (0.0, -A_CAGE + 0.19, GATE_TOP_Z + 0.24), (2.46, 0.18, 0.05), uv_scale=0.7)
            _add_oriented_box(bm_light, (0.0, -A_CAGE + 0.225, GATE_TOP_Z + 0.13), (2.16, 0.04, 0.14), uv_scale=1.0)
            # Flanking dim sodium exit beacon pips on gate header corners
            for sx in (-1.38, 1.38):
                _add_oriented_box(bm_amber, (sx, -A_CAGE + 0.14, GATE_TOP_Z + 0.14), (0.24, 0.045, 0.12), uv_scale=1.0)
        else:
            # Trim 0.14 m inside each corner post so rails terminate cleanly into the columns
            dx, dy = x1 - x0, y1 - y0
            L = math.hypot(dx, dy)
            ux, uy = dx / L, dy / L
            build_cage_span(x0 + ux * 0.14, y0 + uy * 0.14, x1 - ux * 0.14, y1 - uy * 0.14, wnx, wny, n_vbars=11, n_xbays=3)

    # =========================================================================
    # 5. 100% ENCLOSED CITADEL ARENA CHAMBER (`a = 11.50 m`, `Z = -0.16..6.00 m`)
    #    Bulkhead walls + 8 Structural Buttress Ribs + Spectator Balcony + 4 Holo-Screens
    # =========================================================================
    v_balc = oct_verts(9.72)  # Inner edge of elevated spectator balcony deck (`Z = 2.68 m`)
    for k in range(8):
        kn = (k + 1) % 8
        cx0, cy0 = v_ch[k]
        cx1, cy1 = v_ch[kn]
        wall_len = math.hypot(cx1 - cx0, cy1 - cy0)
        wall_ang = math.radians(45.0 + k * 45.0)
        in_nx, in_ny = -math.cos(wall_ang), -math.sin(wall_ang)
        yaw = math.atan2(cy1 - cy0, cx1 - cx0)
        mx, my = 0.5 * (cx0 + cx1), 0.5 * (cy0 + cy1)

        # Inward-facing Citadel Station bulkhead panel wall (`p0 -> p1` is CW from inside: `(cx1,cy1) -> (cx0,cy0)`!)
        _add_quad(
            bm_bulk,
            (cx1, cy1, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT),
            (cx0, cy0, Z_CEIL), (cx1, cy1, Z_CEIL),
            u_max=wall_len * 0.34, v_max=(Z_CEIL - Z_DECK_OUT) * 0.34,
        )
        # Heavy rusted steel horizontal bumper rail (`Z = 0.92 m`, no bright nightclub floor neon!)
        _add_oriented_box(bm_copper, (mx + in_nx * 0.08, my + in_ny * 0.08, 0.92), (wall_len - 0.5, 0.16, 0.18), yaw=yaw, uv_scale=0.5)
        _add_oriented_box(bm_steel, (mx + in_nx * 0.08, my + in_ny * 0.08, 0.14), (wall_len - 0.6, 0.14, 0.28), yaw=yaw, uv_scale=0.5)

        # Heavy corner structural rib buttress pilaster at vertex `k` (supporting roof truss!)
        ang_k = math.radians(22.5 + k * 45.0)
        ca, sa = math.cos(ang_k), math.sin(ang_k)
        _add_oriented_box(bm_steel, (cx0 - ca * 0.24, cy0 - sa * 0.24, 2.92), (0.52, 0.52, 6.16), yaw=ang_k, uv_scale=0.45)
        _add_oriented_box(bm_copper, (cx0 - ca * 0.28, cy0 - sa * 0.28, 2.68), (0.60, 0.60, 0.28), yaw=ang_k, uv_scale=0.6)

        # Elevated Spectator Balcony Deck + Steel Fascia + Guardrail on all 7 non-South walls!
        if k != 5:
            bx0, by0 = v_balc[k]
            bx1, by1 = v_balc[kn]
            b_len = math.hypot(bx1 - bx0, by1 - by0)
            bmx, bmy = 0.5 * (bx0 + bx1), 0.5 * (by0 + by1)
            # Balcony soffit underside (`-Z`) & top deck (`+Z`) + inner fascia skirt (`Z = 2.42..2.72`)
            _add_quad(bm_deck, (bx0, by0, 2.42), (bx1, by1, 2.42), (cx1, cy1, 2.42), (cx0, cy0, 2.42), 2.5, 1.0)
            _add_quad(bm_deck, (bx0, by0, 2.70), (cx0, cy0, 2.70), (cx1, cy1, 2.70), (bx1, by1, 2.70), 2.5, 1.0)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.08, bmy - in_ny * 0.08, 2.56), (b_len, 0.18, 0.30), yaw=yaw, uv_scale=0.5)
            _add_oriented_box(bm_copper, (bmx + in_nx * 0.02, bmy + in_ny * 0.02, 2.62), (b_len - 0.2, 0.05, 0.09), yaw=yaw, uv_scale=0.6)
            # Spectator guardrail top/mid rails & 5 stanchions (`Z = 2.70..3.68 m`)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.04, bmy - in_ny * 0.04, 3.64), (b_len - 0.1, 0.07, 0.07), yaw=yaw, uv_scale=0.6)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.04, bmy - in_ny * 0.04, 3.18), (b_len - 0.1, 0.05, 0.05), yaw=yaw, uv_scale=0.6)
            for si in range(5):
                st = (si + 0.5) / 5.0
                sx_p = bx0 + (bx1 - bx0) * st - in_nx * 0.04
                sy_p = by0 + (by1 - by0) * st - in_ny * 0.04
                _add_oriented_box(bm_steel, (sx_p, sy_p, 3.17), (0.06, 0.06, 0.94), yaw=yaw, uv_scale=0.7, omit_caps=True)

        # 4 Tilted Overhead Patron Holo-Viewscreens on diagonal walls (NE=0, NW=2, SW=4, SE=6)!
        if k in (0, 2, 4, 6):
            bx0, by0 = v_balc[k]
            bx1, by1 = v_balc[kn]
            bmx, bmy = 0.5 * (bx0 + bx1), 0.5 * (by0 + by1)
            sx_c = bmx + in_nx * 0.18
            sy_c = bmy + in_ny * 0.18
            sz_c = 4.42
            # Screen bezel housing tilted slightly downward (`-0.24 rad`) toward center of cage
            # Wall tangent goes `bx0 -> bx1` (CCW); face inward normal is `in_n`!
            # Exact right-handed basis facing inward: (r_vec = RIGHT, up_vec = UP, fwd_vec = OUTWARD toward arena!)
            # r_vec x up_vec = +fwd_vec  <==>  up_vec = fwd_vec x r_vec! (ZERO red backfaces & upright Aurebesh!)
            s_len = math.hypot(bx1 - bx0, by1 - by0)
            r_vec = Vector((-(bx1 - bx0) / s_len, -(by1 - by0) / s_len, 0.0))
            in_vec = Vector((in_nx, in_ny, 0.0))
            tilt = 0.24
            fwd_vec = (in_vec * math.cos(tilt) + Vector((0.0, 0.0, -math.sin(tilt)))).normalized()
            up_vec = fwd_vec.cross(r_vec).normalized()

            hw_s, hh_s = 1.65, 0.88
            ctr_s = Vector((sx_c, sy_c, sz_c))
            # Rugged battered monitor chassis behind the screen quad (built in exact screen basis -> 100% flush!)
            back_c = ctr_s - fwd_vec * 0.10
            _add_oriented_box(bm_steel, (back_c.x, back_c.y, back_c.z), (hw_s * 2.0 + 0.22, 0.16, hh_s * 2.0 + 0.22), yaw=yaw, pitch=-tilt, uv_scale=0.6)
            # Crisp upright inward-facing CRT display quad (p0->p1 = +r_vec, p0->p3 = +up_vec -> normal = +fwd_vec!)
            p0 = ctr_s - r_vec * hw_s - up_vec * hh_s
            p1 = ctr_s + r_vec * hw_s - up_vec * hh_s
            p2 = ctr_s + r_vec * hw_s + up_vec * hh_s
            p3 = ctr_s - r_vec * hw_s + up_vec * hh_s
            _add_quad(bm_screen, tuple(p0), tuple(p1), tuple(p2), tuple(p3), u_max=1.0, v_max=1.0)

    # =========================================================================
    # 6. LOW-SLUNG CAGED SODIUM OVERHEAD LIGHT TRUSS (`Z = 4.70..4.95 m`) + SOLID DARK CEILING (`Z = 6.00 m`)
    # =========================================================================
    v_truss = oct_verts(7.20)
    for k in range(8):
        kn = (k + 1) % 8
        tx0, ty0 = v_truss[k]
        tx1, ty1 = v_truss[kn]
        t_len = math.hypot(tx1 - tx0, ty1 - ty0)
        tmx, tmy = 0.5 * (tx0 + tx1), 0.5 * (ty0 + ty1)
        tyaw = math.atan2(ty1 - ty0, tx1 - tx0)
        # Heavy battered low-slung steel box-truss beam (`Z = 4.92 m`)
        _add_oriented_box(bm_steel, (tmx, tmy, 4.92), (t_len + 0.18, 0.34, 0.28), yaw=tyaw, uv_scale=0.55)
        # Caged sodium/amber overhead work-light box suspended beneath truss (k=0,2,4,6 + k=5 South Exit!)
        if k in (0, 2, 4, 5, 6):
            _add_oriented_box(bm_steel, (tmx, tmy, 4.72), (t_len * 0.56, 0.28, 0.12), yaw=tyaw, uv_scale=0.6)
            _add_oriented_box(bm_light, (tmx, tmy, 4.66), (t_len * 0.48, 0.18, 0.04), yaw=tyaw, uv_scale=1.0)
        # Diagonal steel suspension struts anchoring truss corner to ceiling & outer bulkhead rib
        cx0, cy0 = v_ch[k]
        _add_bar_between(bm_steel, (tx0, ty0, 5.04), (tx0 * 1.05, ty0 * 1.05, Z_CEIL), 0.10, 0.10, (0.0, 0.0, 1.0))
        _add_bar_between(bm_steel, (tx0, ty0, 4.96), (cx0 * 0.96, cy0 * 0.96, 5.48), 0.11, 0.11, (0.0, 0.0, 1.0))

    # Central low-slung caged work-lamp hub rig (`a = 2.60 m`, `Z = 4.68 m`) focused right onto the pit brawl!
    v_hub = oct_verts(2.60)
    for k in range(8):
        kn = (k + 1) % 8
        hx0, hy0 = v_hub[k]
        hx1, hy1 = v_hub[kn]
        h_len = math.hypot(hx1 - hx0, hy1 - hy0)
        hyaw = math.atan2(hy1 - hy0, hx1 - hx0)
        _add_oriented_box(bm_steel, (0.5 * (hx0 + hx1), 0.5 * (hy0 + hy1), 4.74), (h_len + 0.14, 0.26, 0.22), yaw=hyaw, uv_scale=0.6)
        _add_oriented_box(bm_light, (0.5 * (hx0 + hx1), 0.5 * (hy0 + hy1), 4.61), (h_len * 0.68, 0.15, 0.04), yaw=hyaw, uv_scale=1.0)
        if k % 2 == 0:
            tx0, ty0 = v_truss[k]
            _add_bar_between(bm_steel, (hx0, hy0, 4.76), (tx0, ty0, 4.96), 0.12, 0.12, (0.0, 0.0, 1.0))

    # Solid enclosed downward-facing (`-Z`) octagonal ceiling cap (`a = 11.65 m`, ZERO void visible!)
    v_ceil = oct_verts(A_CHAMBER + 0.15)
    uv_dk = bm_deck.loops.layers.uv.verify()
    ceil_ctr = bm_deck.verts.new((0.0, 0.0, Z_CEIL))
    ceil_ring = [bm_deck.verts.new((x, y, Z_CEIL)) for x, y in v_ceil]
    for k in range(8):
        kn = (k + 1) % 8
        # CW from above -> normal strictly `-Z` (facing downward into arena!)
        f = bm_deck.faces.new((ceil_ctr, ceil_ring[kn], ceil_ring[k]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_dk].uv = (-co.x * 0.22, co.y * 0.22)

    return [
        _make_clean_obj("ring_oct_canvas", bm_canvas, mats["canvas"], smooth=False),
        _make_clean_obj("ring_cage_steel", bm_steel, mats["cage_steel"], smooth=False),
        _make_clean_obj("ring_copper_trim", bm_copper, mats["copper"], smooth=False),
        _make_clean_obj("ring_bulkheads", bm_bulk, mats["bulkhead"], smooth=False),
        _make_clean_obj("ring_outer_deck", bm_deck, mats["dark_deck"], smooth=False),
        _make_clean_obj("ring_pad_bolsters", bm_pad, mats["pad_bolster"], smooth=False),
        _make_clean_obj("ring_arena_lights", bm_light, mats["arena_light"], smooth=False),
        _make_clean_obj("ring_amber_accents", bm_amber, mats["amber_glow"], smooth=False),
        _make_clean_obj("ring_viewscreens", bm_screen, mats["viewscreen"], smooth=False),
    ]


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Project Redemption 207tel Octagonal Cage Match Arena GLB.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"))
    args = ap.parse_args(argv)

    out_glb = args.pack_dir / "models" / "pr_tel_ring_room.glb"
    clear_scene()
    with tempfile.TemporaryDirectory(prefix="pr_tel_cage_") as td:
        mats = _build_materials(Path(td))
        objs = build_telos_cage_arena(mats)
        # CRITICAL: target_min_z=None keeps the octagonal fight canvas locked at EXACT Z=0.000 m!
        bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=None)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        kb = out_glb.stat().st_size / 1024.0
        print(
            f"[build_env_telos_cage_ring] wrote {out_glb.name} ({kb:.1f} KB) | "
            f"size=({sx:.2f}, {sy:.2f}, {sz:.2f}) | "
            f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
            f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
        )


if __name__ == "__main__":
    main()
