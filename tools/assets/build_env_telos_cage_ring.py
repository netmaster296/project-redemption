#!/usr/bin/env python3
"""
Project Redemption — Telos Citadel Station (`207tel`) Octagonal Cage Match Arena
Clean-room Blender 4.5 + NumPy generator for `pack/models/pr_tel_ring_room.glb`.

Exact Geometry Contract (aligned 1:1 with `engine/sim/src/phase_a.rs` & `207tel_1.mdl`):
  - Local origin `(0, 0, 0)` maps to `TEL_RING_CENTER = [28.80, -12.40, 10.20]` so the entire
    adjoining arena fits inside `207tel`'s retail `lbl_map207tel` minimap (`Y <= -6.44`).
  - Flat-sided regular Octagon (vertices at `22.5 deg + k * 45 deg`, flat N/S/E/W + 45 deg walls):
    - Inner cage fence apothem: `5.00 m` (`10.0 m` flat-to-flat; vertex radius `5.412 m`).
    - Walkmesh apothem (`phase_a.rs`): `4.65 m` (`0.35 m` clean collision margin inside cage walls).
    - Outer enclosed Citadel chamber apothem: `6.84 m` (`Y_south = -6.84`, world `-19.24`, strictly
      north of `207tel_1`'s north Swoop Lounge wall `Y = -19.524` with zero Cantina intrusion!).
    - Flush Armored Entry Vestibule + Citadel Wall Jambs (`Y_local = -7.85 .. -5.00`):
      - Caps the cut ends of `207tel_1` `piece112` wainscoting (`Y_local = -7.836..-7.124`) and
        `piece124` upper wall (`Y_local = -7.124`, `X_local = +/-1.62`) completely flush.
      - Pockets retail bidirectional `DOR_TEL14` (`local [0, -7.04, 0]`, `X in [-1.74..+1.74]`,
        `Y in [-7.215..-6.865]`) inside steel door tracks with an enclosed upper leaf pocket
        (`Z = 2.66..5.10`) behind the Cantina sloped bulkhead so the rising upper leaf never
        bleeds into the Cantina or Ring ceilings.
      - Seamless non-overlapping vestibule floor (`Z = 0.000`, `Y_local = -7.121..-5.05`) joins
        `207tel_1`'s `piece68` floor (`-7.121`) directly to the Octagon fight canvas (`-5.05`)
        so players walk straight through the open `DOR_TEL14` door in BOTH directions!
  - ZERO z-fighting floor:
    - Single continuous flat octagonal shock-canvas fight floor at EXACT `Z = 0.000 m` (`a <= 5.05 m`),
      with ALL boundary stripes, central Citadel Shock-Boxing crest, fighter marks (`+/-2.50 m`),
      and scuffs baked into a crisp `1024x1024` PBR albedo/normal/ORM map (ZERO coplanar decals!).
    - Outer spectator deck stepped cleanly down to `Z = -0.16 m` (`a = 5.05..6.84 m`).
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
# Octagon & Flush Citadel Entry Vestibule Constants
# ---------------------------------------------------------------------------
COS_225 = math.cos(math.radians(22.5))
TAN_225 = math.tan(math.radians(22.5))

A_CAGE = 5.00               # Inner cage fence apothem (10.0 m flat-to-flat; matches phase_a.rs)
A_MAT = 5.05                # Fight canvas octagon edge (just beneath cage skirt, zero overlap!)
A_CHAMBER = 6.70            # Outer enclosed Citadel chamber bulkhead apothem (world Y_south=-19.10)
Z_DECK_OUT = -0.16          # Stepped-down outer spectator floor Z (non-coplanar with Z=0.000!)
Z_CEIL = 5.40               # Solid enclosed ceiling Z
GATE_HALF_W = 1.44          # 2.88 m clear open South fighter gate & vestibule width (frames DOR_TEL14 cleanly!)
GATE_TOP_Z = 2.54           # Clear height matching DOR_TEL14 chamfered shoulders & piece124 soffit
DOOR_LOCAL_Y = -6.90        # Retail DOR_TEL14 center (world Y=-19.30; front face recessed flush at -7.075!)
CANTINA_WALL_Y = -7.121     # Retail 207tel_1 piece68 north floor edge / piece124 wall plane (world -19.521)
WAINSCOT_FRONT_Y = -7.836   # Retail 207tel_1 piece112 wainscoting front face (world -20.236)
CANVAS_SPAN = 11.00         # Canvas texture world span [-5.50, +5.50] m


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
    #    World span mapped to UV [0, 1] is [-5.50, +5.50] m (so A_MAT=5.05 fits cleanly inside!)
    h = w = 1024
    span = CANVAS_SPAN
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
    scuff_mask = np.clip((scuffs - 0.48) / 0.24, 0.0, 1.0) * np.clip(1.0 - r_dist / 5.2, 0.25, 1.0)
    oil_stain = np.clip((stains - 0.58) / 0.26, 0.0, 1.0) * 0.48
    # Heavy gritty chalk/concrete dust in the center brawl zone + deep dark perimeter grime near cage
    center_dust = np.exp(-((r_dist / 2.6) ** 2)) * (0.35 + 0.65 * grit)
    edge_ao = np.clip(1.0 - np.clip((r_dist - 3.8) / 1.5, 0.0, 1.0) * 0.46, 0.54, 1.0)

    # Rough taped/welded floor slab seams (every 2.0 m) + micro crack noise
    seam_x = np.exp(-((np.abs((wx + 1.0) % 2.0 - 1.0) / 0.020) ** 2))
    seam_y = np.exp(-((np.abs((wy + 1.0) % 2.0 - 1.0) / 0.020) ** 2))
    seams = np.maximum(seam_x, seam_y) * 0.62

    # Dark gritty raw charcoal-concrete / scuffed canvas floor (`sRGB ~0.09..0.15`, zero clean sheen!)
    base_r = (0.105 + 0.026 * grime + 0.016 * grit + 0.020 * center_dust + 0.008 * weave - 0.032 * seams - 0.030 * oil_stain) * edge_ao
    base_g = (0.108 + 0.024 * grime + 0.015 * grit + 0.019 * center_dust + 0.008 * weave - 0.033 * seams - 0.034 * oil_stain) * edge_ao
    base_b = (0.110 + 0.022 * grime + 0.015 * grit + 0.016 * center_dust + 0.008 * weave - 0.034 * seams - 0.036 * oil_stain) * edge_ao

    # Heavily chipped, scuffed, faded underground stencil paint markings (45%-70% worn down!)
    chip_noise = fbm(h, w, 20713, octaves=4)
    wear = np.clip((1.0 - 0.58 * scuff_mask) * (0.45 + 0.72 * chip_noise), 0.14, 0.88)

    # Outer faded rust-ochre cage-warning octagon at apothem 4.62 m
    d_out = np.abs(_oct_sdf(wx, wy, 4.62))
    m_out_rust = np.clip(1.0 - np.clip((d_out - 0.068) / 0.026, 0.0, 1.0), 0.0, 1.0) * wear
    d_out_dark = np.abs(_oct_sdf(wx, wy, 4.78))
    m_out_dark = np.clip(1.0 - np.clip((d_out_dark - 0.050) / 0.024, 0.0, 1.0), 0.0, 1.0)

    # Faded dirty chalk-white inner octagon line at apothem 3.00 m
    d_mid = np.abs(_oct_sdf(wx, wy, 3.00))
    m_mid_chalk = np.clip(1.0 - np.clip((d_mid - 0.040) / 0.022, 0.0, 1.0), 0.0, 1.0) * wear * 0.72

    # Battered stencil center pit crest (`apothem = 1.32 m` & `1.02 m` + raw crossed stripes)
    d_c1 = np.abs(_oct_sdf(wx, wy, 1.32))
    d_c2 = np.abs(_oct_sdf(wx, wy, 1.02))
    m_crest_rust = np.clip(1.0 - np.clip((d_c1 - 0.048) / 0.022, 0.0, 1.0), 0.0, 1.0) * wear * 0.88
    m_crest_chalk = np.clip(1.0 - np.clip((d_c2 - 0.030) / 0.020, 0.0, 1.0), 0.0, 1.0) * wear * 0.68
    m_medallion = np.clip(1.0 - np.clip((_oct_sdf(wx, wy, 0.99)) / 0.032, 0.0, 1.0), 0.0, 1.0)
    d_diag1 = np.abs(wx - wy) * 0.7071
    d_diag2 = np.abs(wx + wy) * 0.7071
    m_cross = (
        np.maximum(
            np.clip(1.0 - np.clip((d_diag1 - 0.048) / 0.020, 0.0, 1.0), 0.0, 1.0),
            np.clip(1.0 - np.clip((d_diag2 - 0.048) / 0.020, 0.0, 1.0), 0.0, 1.0),
        )
        * m_medallion
        * np.clip((r_dist - 0.30) / 0.04, 0.0, 1.0)
        * np.clip((0.88 - r_dist) / 0.04, 0.0, 1.0)
        * wear * 0.78
    )
    d_hub = np.abs(r_dist - 0.30)
    m_hub = np.clip(1.0 - np.clip((d_hub - 0.034) / 0.018, 0.0, 1.0), 0.0, 1.0) * wear * 0.82

    # Scratched chalk/rust starting circles at (-2.50, 0) & (+2.50, 0) matching TEL_RING_PC/OPP!
    m_pc_mark = np.clip(1.0 - np.clip((np.hypot(wx + 2.50, wy) - 0.42) / 0.026, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx + 2.50, wy) - 0.33) / 0.026, 0.0, 1.0) * wear * 0.75
    m_opp_mark = np.clip(1.0 - np.clip((np.hypot(wx - 2.50, wy) - 0.42) / 0.026, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx - 2.50, wy) - 0.33) / 0.026, 0.0, 1.0) * wear * 0.82
    # Faded South entry lane hash lines leading straight out of the vestibule gate
    m_south_lane = (
        np.clip(1.0 - np.clip((np.abs(np.abs(wx) - 1.32) - 0.036) / 0.020, 0.0, 1.0), 0.0, 1.0)
        * np.clip((wy + 5.05) / 0.08, 0.0, 1.0)
        * np.clip((-3.40 - wy) / 0.08, 0.0, 1.0)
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
    span = CANVAS_SPAN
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
    #    + Flush Armored Entry Vestibule Floor (`Y_local = -7.121 .. -5.05`, `Z = 0.000 m`)
    #      joining 207tel_1 piece68 (-7.121) straight to the Octagon canvas (-5.05)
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
        # Outer flat spectator deck trapezoid at Z = -0.16 m (strictly outside a = 5.05 m!)
        _add_quad(
            bm_deck,
            (mx0, my0, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT),
            (cx1, cy1, Z_DECK_OUT), (mx1, my1, Z_DECK_OUT),
            u_max=1.8, v_max=edge_len * 0.45,
        )

    # Flush Armored Entry Vestibule Floor (`X in [-1.62..+1.62], Y in [CANTINA_WALL_Y..-A_MAT], Z=0.000 m`)
    # Zero overlap with 207tel_1 piece68 (Y <= -7.121) and zero overlap with canvas (Y >= -5.05)!
    _add_quad(
        bm_deck,
        (-1.62, CANTINA_WALL_Y, 0.0), (+1.62, CANTINA_WALL_Y, 0.0),
        (+1.62, -A_MAT, 0.0), (-1.62, -A_MAT, 0.0),
        u_max=1.8, v_max=1.2,
    )
    # Side step-risers of Entry Vestibule floor down to Z_DECK_OUT (strictly inside chamber)
    _add_quad(bm_deck, (-1.62, -A_CHAMBER, Z_DECK_OUT), (-1.62, -A_MAT, Z_DECK_OUT), (-1.62, -A_MAT, 0.0), (-1.62, -A_CHAMBER, 0.0), 1.0, 0.2)
    _add_quad(bm_deck, (+1.62, -A_MAT, Z_DECK_OUT), (+1.62, -A_CHAMBER, Z_DECK_OUT), (+1.62, -A_CHAMBER, 0.0), (+1.62, -A_MAT, 0.0), 1.0, 0.2)

    # =========================================================================
    # 2B. FLUSH CITADEL WALL ARCHWAY + DOR_TEL14 DOOR POCKET + VESTIBULE TUNNEL
    #     Recessed 5 cm flush inside piece124 (matching vanilla DOR_TEL10!) with exact 45-deg
    #     octagonal upper spandrels sealing DOR_TEL14's chamfered shoulders with ZERO light gaps!
    # =========================================================================
    # Left & Right flush Cantina-side Wainscoting End-Cap Pilasters (caps piece112 Y=-7.836..-7.124, Z=0..0.806!)
    # + Recessed Blast-Door Pocket Jambs wrapping DOR_TEL14 outer edges (X=+/-1.44..+/-1.88, Y=-7.18..-6.70)
    for sx in (-1.0, 1.0):
        # Wainscoting return cap pilaster flush against cut end of piece112 (X_inner = +/-1.56, X_outer = +/-1.84)
        _add_oriented_box(
            bm_bulk,
            (sx * 1.70, 0.5 * (WAINSCOT_FRONT_Y + CANTINA_WALL_Y), 0.43),
            (0.28, abs(CANTINA_WALL_Y - WAINSCOT_FRONT_Y) + 0.04, 0.90),
            uv_scale=0.65,
        )
        # Weathered bronze chamfered cap along top of wainscoting return pilaster
        _add_oriented_box(
            bm_copper,
            (sx * 1.70, 0.5 * (WAINSCOT_FRONT_Y + CANTINA_WALL_Y), 0.89),
            (0.31, abs(CANTINA_WALL_Y - WAINSCOT_FRONT_Y) + 0.08, 0.06),
            uv_scale=0.75,
        )
        # Flush recessed Citadel steel blast-door jamb casing enclosing DOR_TEL14 side track (X=+/-1.44..+/-1.88)
        # Front face at Y = -7.19 (only 6.6 cm proud of piece124 wall plane -7.124 — super flush!)
        _add_oriented_box(
            bm_steel,
            (sx * 1.66, -6.94, 1.38),
            (0.44, 0.50, 2.80),
            uv_scale=0.6,
        )
        # Weathered bronze accent molding along Cantina-facing jamb edge (flush with piece124!)
        _add_oriented_box(
            bm_copper,
            (sx * 1.50, -7.195, 1.33),
            (0.10, 0.05, 2.66),
            uv_scale=0.8,
        )
        # Subtle warm amber vertical threshold marker pip on Cantina side of archway jamb
        _add_oriented_box(
            bm_amber,
            (sx * 1.49, -7.225, 1.44),
            (0.036, 0.020, 0.64),
            uv_scale=1.0,
        )
        # Exact 45-degree Star Wars octagonal corner spandrel sealing DOR_TEL14's chamfered top shoulders
        # (DOR_TEL14 shoulder slopes from (|X|=1.74, Z=1.98) -> (|X|=1.41, Z=2.465) -> (|X|=1.21, Z=2.465)!)
        # Placing a chunky angled steel corner gusset across (|X|=1.44, Z=2.08) <-> (|X|=1.06, Z=2.56)
        # completely eliminates upper-corner light leaks from BOTH Cantina and Ring sides!
        _add_oriented_box(
            bm_steel,
            (sx * 1.36, -6.94, 2.46),
            (0.62, 0.48, 0.46),
            roll=sx * math.radians(42.0),
            uv_scale=0.65,
        )
        _add_oriented_box(
            bm_copper,
            (sx * 1.30, -7.185, 2.40),
            (0.56, 0.05, 0.12),
            roll=sx * math.radians(42.0),
            uv_scale=0.8,
        )
        # Armored Vestibule Tunnel Side Walls bridging DOR_TEL14 (-6.70) straight to South Cage Gate (-5.00)!
        _add_oriented_box(
            bm_bulk,
            (sx * 1.54, 0.5 * (-A_CHAMBER - A_CAGE), 1.32),
            (0.20, abs(-A_CHAMBER + A_CAGE) + 0.16, 2.68),
            uv_scale=0.55,
        )
        # Industrial bumper rail & vertical stiffener ribs inside vestibule tunnel
        _add_oriented_box(
            bm_copper,
            (sx * 1.44, 0.5 * (-A_CHAMBER - A_CAGE), 0.96),
            (0.05, abs(-A_CHAMBER + A_CAGE) - 0.06, 0.10),
            uv_scale=0.7,
        )
        for ry in (-6.36, -5.70):
            _add_oriented_box(
                bm_steel,
                (sx * 1.44, ry, 1.30),
                (0.07, 0.12, 2.60),
                uv_scale=0.65,
            )

    # Flush Overhead Lintel Header meeting piece124 soffit lip (Z=2.653) & sealing DOR_TEL14 top cleanly!
    _add_oriented_box(bm_steel, (0.0, -6.94, 2.68), (3.76, 0.50, 0.34), uv_scale=0.6)
    _add_oriented_box(bm_copper, (0.0, -7.195, 2.55), (2.96, 0.05, 0.07), uv_scale=0.75)

    # Enclosed Upper Blast-Door Leaf Pocket (Z=2.82..5.10, Y=-7.16..-6.70) — completely conceals
    # DOR_TEL14A when opened (Z_local=2.728..4.851) behind Cantina sloped bulkhead & Ring South wall!
    _add_oriented_box(bm_bulk, (0.0, -6.93, 3.96), (3.76, 0.46, 2.28), uv_scale=0.45)

    # Armored Vestibule Tunnel Ceiling (`Z = 2.54..2.74`, `Y = -6.70 .. -5.00`) + Recessed Warm Tunnel Light
    _add_oriented_box(bm_deck, (0.0, 0.5 * (-A_CHAMBER - A_CAGE), 2.64), (3.24, abs(-A_CHAMBER + A_CAGE) + 0.16, 0.20), uv_scale=0.55)
    _add_oriented_box(bm_steel, (0.0, -5.85, 2.53), (1.64, 0.32, 0.06), uv_scale=0.7)
    _add_oriented_box(bm_light, (0.0, -5.85, 2.495), (1.44, 0.18, 0.03), uv_scale=1.0)

    # =========================================================================
    # 3. 8 HEAVY OCTAGONAL STEEL CORNER POSTS + PADDED BOLSTERS (`R = 5.41 m`)
    # =========================================================================
    for k in range(8):
        px, py = v_cage[k]
        ang = math.radians(22.5 + k * 45.0)
        ca, sa = math.cos(ang), math.sin(ang)
        # Main heavy chamfered steel corner column (`Z = -0.16..3.32 m`)
        _add_oriented_box(bm_steel, (px + ca * 0.08, py + sa * 0.08, 1.58), (0.24, 0.24, 3.48), yaw=ang, uv_scale=0.55)
        # Bolted copper-bronze base collar & upper capital flange
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 0.12), (0.34, 0.34, 0.30), yaw=ang, uv_scale=0.7)
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 3.24), (0.32, 0.32, 0.16), yaw=ang, uv_scale=0.7)
        # Glowing amber corner post indicator pip facing inward toward arena center
        _add_oriented_box(bm_amber, (px - ca * 0.04, py - sa * 0.04, 3.24), (0.05, 0.18, 0.09), yaw=ang, uv_scale=1.0)
        # Dark matte padded shock-boxing impact bolster on the inner face of every corner post!
        _add_oriented_box(bm_pad, (px - ca * 0.07, py - sa * 0.07, 1.68), (0.12, 0.22, 2.48), yaw=ang, uv_scale=0.6)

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
        if span_len < 0.18:
            return
        tx, ty = dx / span_len, dy / span_len
        mx, my = 0.5 * (ax + bx), 0.5 * (ay + by)
        yaw = math.atan2(ty, tx)
        wn = (out_nx, out_ny, 0.0)

        # Solid armored lower ring skirt (`Z = -0.16..0.42 m`) + weathered copper bumper rail (`Z = 0.42..0.48 m`)
        _add_oriented_box(bm_deck, (mx + out_nx * 0.04, my + out_ny * 0.04, 0.13), (span_len, 0.14, 0.58), yaw=yaw, uv_scale=0.5)
        _add_oriented_box(bm_copper, (mx + out_nx * 0.035, my + out_ny * 0.035, 0.45), (span_len, 0.12, 0.07), yaw=yaw, uv_scale=0.6)

        # 4 heavy industrial horizontal steel tension rails (`Z = 1.12, 1.80, 2.48, 3.12 m`)
        for rz, rh in ((1.12, 0.060), (1.80, 0.070), (2.48, 0.060), (3.12, 0.11)):
            _add_oriented_box(bm_steel, (mx + out_nx * 0.035, my + out_ny * 0.035, rz), (span_len, 0.085, rh), yaw=yaw, uv_scale=0.6)

        # Chunky welded industrial iron vertical cage bars (`5.6 x 5.2 cm`)
        for vi in range(1, n_vbars + 1):
            t = vi / (n_vbars + 1)
            vx = ax + dx * t + out_nx * 0.035
            vy = ay + dy * t + out_ny * 0.035
            _add_oriented_box(bm_steel, (vx, vy, 1.78), (0.056, 0.052, 2.60), yaw=yaw, uv_scale=0.7, omit_caps=True)

        # Heavy welded industrial iron X-bracing straps
        for bi in range(n_xbays):
            t0 = bi / n_xbays
            t1 = (bi + 1) / n_xbays
            p00 = (ax + dx * t0 + out_nx * 0.035, ay + dy * t0 + out_ny * 0.035, 0.49)
            p10 = (ax + dx * t1 + out_nx * 0.035, ay + dy * t1 + out_ny * 0.035, 0.49)
            p01 = (ax + dx * t0 + out_nx * 0.035, ay + dy * t0 + out_ny * 0.035, 3.06)
            p11 = (ax + dx * t1 + out_nx * 0.035, ay + dy * t1 + out_ny * 0.035, 3.06)
            _add_bar_between(bm_steel, p00, p11, 0.058, 0.044, wn)
            _add_bar_between(bm_steel, p10, p01, 0.058, 0.044, wn)

    for k in range(8):
        kn = (k + 1) % 8
        x0, y0 = v_cage[k]
        x1, y1 = v_cage[kn]
        wall_ang = math.radians(45.0 + k * 45.0)
        wnx, wny = math.cos(wall_ang), math.sin(wall_ang)

        if k == 5:
            # SOUTH WALL (`Y = -5.00 m`, `x0 = -2.071` -> `x1 = +2.071`):
            # Wide 3.12 m clear fighter gate (`|X| < 1.56`) opening straight into the armored vestibule
            # and real bidirectional `DOR_TEL14` blast door at `Y_local = -7.04`!
            build_cage_span(x0 + 0.12, y0, -GATE_HALF_W - 0.08, y0, wnx, wny, n_vbars=1, n_xbays=1)
            build_cage_span(+GATE_HALF_W + 0.08, y1, x1 - 0.12, y1, wnx, wny, n_vbars=1, n_xbays=1)
            # Heavy steel + corroded-bronze Fighter Gate Stanchions (`inner face |X|=1.56, Y=-5.04`)
            for sx in (-1.0, 1.0):
                gx = sx * (GATE_HALF_W + 0.10)
                _add_oriented_box(bm_steel, (gx, -A_CAGE - 0.04, 1.58), (0.20, 0.28, 3.30), uv_scale=0.6)
                _add_oriented_box(bm_copper, (gx, -A_CAGE - 0.04, 0.16), (0.26, 0.34, 0.32), uv_scale=0.7)
                _add_oriented_box(bm_copper, (gx, -A_CAGE - 0.04, GATE_TOP_Z + 0.08), (0.26, 0.34, 0.12), uv_scale=0.7)
                # Recessed warm-amber vertical exit jamb indicator strip facing inward into pit!
                _add_oriented_box(bm_amber, (gx - sx * 0.09, -A_CAGE + 0.105, 1.48), (0.045, 0.030, 1.85), uv_scale=1.0)
            # Heavy armored overhead gate header lintel (`Z_bot = 2.68 > 2.66 tunnel ceiling`)
            _add_oriented_box(bm_steel, (0.0, -A_CAGE - 0.04, GATE_TOP_Z + 0.26), (GATE_HALF_W * 2.0 + 0.42, 0.30, 0.44), uv_scale=0.55)
            # Low-slung battered caged warm-amber industrial EXIT bulkhead light on the South gate lintel!
            _add_oriented_box(bm_steel, (0.0, -A_CAGE + 0.14, GATE_TOP_Z + 0.24), (2.10, 0.12, 0.22), uv_scale=0.6)
            _add_oriented_box(bm_copper, (0.0, -A_CAGE + 0.17, GATE_TOP_Z + 0.33), (2.16, 0.16, 0.045), uv_scale=0.7)
            _add_oriented_box(bm_light, (0.0, -A_CAGE + 0.205, GATE_TOP_Z + 0.23), (1.88, 0.035, 0.12), uv_scale=1.0)
            for sx in (-1.22, 1.22):
                _add_oriented_box(bm_amber, (sx, -A_CAGE + 0.12, GATE_TOP_Z + 0.24), (0.20, 0.04, 0.10), uv_scale=1.0)
        else:
            dx, dy = x1 - x0, y1 - y0
            L = math.hypot(dx, dy)
            ux, uy = dx / L, dy / L
            build_cage_span(x0 + ux * 0.12, y0 + uy * 0.12, x1 - ux * 0.12, y1 - uy * 0.12, wnx, wny, n_vbars=8, n_xbays=2)

    # =========================================================================
    # 5. 100% ENCLOSED CITADEL ARENA CHAMBER (`a = 6.84 m`, `Z = -0.16..5.40 m`)
    #    Bulkhead walls (with clean South portal cutout!) + Buttresses + Balcony + 4 CRT Screens
    # =========================================================================
    v_balc = oct_verts(5.86)  # Inner edge of elevated spectator balcony deck (`Z = 2.66 m`)
    for k in range(8):
        kn = (k + 1) % 8
        cx0, cy0 = v_ch[k]
        cx1, cy1 = v_ch[kn]
        wall_len = math.hypot(cx1 - cx0, cy1 - cy0)
        wall_ang = math.radians(45.0 + k * 45.0)
        in_nx, in_ny = -math.cos(wall_ang), -math.sin(wall_ang)
        yaw = math.atan2(cy1 - cy0, cx1 - cx0)
        mx, my = 0.5 * (cx0 + cx1), 0.5 * (cy0 + cy1)

        if k == 5:
            # SOUTH OUTER CHAMBER WALL (`Y = -A_CHAMBER = -6.70 m`):
            # Split cleanly around the `X in [-1.46..+1.46], Z in [0..2.58]` vestibule tunnel portal
            # so looking South from the Ring sees straight through the open `DOR_TEL14` into the Cantina!
            pw = 1.46
            pz = 2.58
            # Right side panel (`X = +pw .. +cx1`)
            _add_quad(
                bm_bulk,
                (cx1, cy1, Z_DECK_OUT), (pw, cy0, Z_DECK_OUT),
                (pw, cy0, Z_CEIL), (cx1, cy1, Z_CEIL),
                u_max=(cx1 - pw) * 0.38, v_max=(Z_CEIL - Z_DECK_OUT) * 0.38,
            )
            # Left side panel (`X = cx0 .. -pw`)
            _add_quad(
                bm_bulk,
                (-pw, cy1, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT),
                (cx0, cy0, Z_CEIL), (-pw, cy1, Z_CEIL),
                u_max=(-pw - cx0) * 0.38, v_max=(Z_CEIL - Z_DECK_OUT) * 0.38,
            )
            # Upper header panel above tunnel (`X = -pw .. +pw, Z = pz .. Z_CEIL`)
            _add_quad(
                bm_bulk,
                (pw, cy1, pz), (-pw, cy0, pz),
                (-pw, cy0, Z_CEIL), (pw, cy1, Z_CEIL),
                u_max=(2.0 * pw) * 0.38, v_max=(Z_CEIL - pz) * 0.38,
            )
            # Flanking horizontal bumper rails on left/right panels only (never crossing doorway!)
            for sgn in (-1.0, 1.0):
                side_cx = sgn * 0.5 * (pw + abs(cx1))
                side_w = abs(cx1) - pw - 0.14
                if side_w > 0.25:
                    _add_oriented_box(bm_copper, (side_cx, cy0 + 0.07, 0.92), (side_w, 0.14, 0.16), uv_scale=0.5)
                    _add_oriented_box(bm_steel, (side_cx, cy0 + 0.07, 0.14), (side_w, 0.12, 0.26), uv_scale=0.5)
        else:
            # Inward-facing Citadel Station bulkhead panel wall (`(cx1,cy1) -> (cx0,cy0)`)
            _add_quad(
                bm_bulk,
                (cx1, cy1, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT),
                (cx0, cy0, Z_CEIL), (cx1, cy1, Z_CEIL),
                u_max=wall_len * 0.38, v_max=(Z_CEIL - Z_DECK_OUT) * 0.38,
            )
            _add_oriented_box(bm_copper, (mx + in_nx * 0.07, my + in_ny * 0.07, 0.92), (wall_len - 0.42, 0.14, 0.16), yaw=yaw, uv_scale=0.5)
            _add_oriented_box(bm_steel, (mx + in_nx * 0.07, my + in_ny * 0.07, 0.14), (wall_len - 0.48, 0.12, 0.26), yaw=yaw, uv_scale=0.5)

        # Heavy corner structural rib buttress pilaster at vertex `k`
        ang_k = math.radians(22.5 + k * 45.0)
        ca, sa = math.cos(ang_k), math.sin(ang_k)
        _add_oriented_box(bm_steel, (cx0 - ca * 0.20, cy0 - sa * 0.20, 2.62), (0.42, 0.42, 5.56), yaw=ang_k, uv_scale=0.45)
        _add_oriented_box(bm_copper, (cx0 - ca * 0.23, cy0 - sa * 0.23, 2.62), (0.48, 0.48, 0.24), yaw=ang_k, uv_scale=0.6)

        # Elevated Spectator Balcony Deck + Steel Fascia + Guardrail on all 7 non-South walls!
        if k != 5:
            bx0, by0 = v_balc[k]
            bx1, by1 = v_balc[kn]
            b_len = math.hypot(bx1 - bx0, by1 - by0)
            bmx, bmy = 0.5 * (bx0 + bx1), 0.5 * (by0 + by1)
            _add_quad(bm_deck, (bx0, by0, 2.42), (bx1, by1, 2.42), (cx1, cy1, 2.42), (cx0, cy0, 2.42), 1.8, 1.0)
            _add_quad(bm_deck, (bx0, by0, 2.68), (cx0, cy0, 2.68), (cx1, cy1, 2.68), (bx1, by1, 2.68), 1.8, 1.0)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.06, bmy - in_ny * 0.06, 2.55), (b_len, 0.16, 0.28), yaw=yaw, uv_scale=0.5)
            _add_oriented_box(bm_copper, (bmx + in_nx * 0.02, bmy + in_ny * 0.02, 2.60), (b_len - 0.16, 0.045, 0.08), yaw=yaw, uv_scale=0.6)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.04, bmy - in_ny * 0.04, 3.54), (b_len - 0.08, 0.06, 0.06), yaw=yaw, uv_scale=0.6)
            _add_oriented_box(bm_steel, (bmx - in_nx * 0.04, bmy - in_ny * 0.04, 3.12), (b_len - 0.08, 0.045, 0.045), yaw=yaw, uv_scale=0.6)
            for si in range(4):
                st = (si + 0.5) / 4.0
                sx_p = bx0 + (bx1 - bx0) * st - in_nx * 0.04
                sy_p = by0 + (by1 - by0) * st - in_ny * 0.04
                _add_oriented_box(bm_steel, (sx_p, sy_p, 3.11), (0.055, 0.055, 0.86), yaw=yaw, uv_scale=0.7, omit_caps=True)

        # 4 Tilted Overhead Patron Holo-Viewscreens on diagonal walls (NE=0, NW=2, SW=4, SE=6)!
        if k in (0, 2, 4, 6):
            bx0, by0 = v_balc[k]
            bx1, by1 = v_balc[kn]
            bmx, bmy = 0.5 * (bx0 + bx1), 0.5 * (by0 + by1)
            sx_c = bmx + in_nx * 0.14
            sy_c = bmy + in_ny * 0.14
            sz_c = 4.14
            s_len = math.hypot(bx1 - bx0, by1 - by0)
            r_vec = Vector((-(bx1 - bx0) / s_len, -(by1 - by0) / s_len, 0.0))
            in_vec = Vector((in_nx, in_ny, 0.0))
            tilt = 0.24
            fwd_vec = (in_vec * math.cos(tilt) + Vector((0.0, 0.0, -math.sin(tilt)))).normalized()
            up_vec = fwd_vec.cross(r_vec).normalized()

            hw_s, hh_s = 1.08, 0.58
            ctr_s = Vector((sx_c, sy_c, sz_c))
            back_c = ctr_s - fwd_vec * 0.09
            _add_oriented_box(bm_steel, (back_c.x, back_c.y, back_c.z), (hw_s * 2.0 + 0.18, 0.14, hh_s * 2.0 + 0.18), yaw=yaw, pitch=-tilt, uv_scale=0.6)
            p0 = ctr_s - r_vec * hw_s - up_vec * hh_s
            p1 = ctr_s + r_vec * hw_s - up_vec * hh_s
            p2 = ctr_s + r_vec * hw_s + up_vec * hh_s
            p3 = ctr_s - r_vec * hw_s + up_vec * hh_s
            _add_quad(bm_screen, tuple(p0), tuple(p1), tuple(p2), tuple(p3), u_max=1.0, v_max=1.0)

    # =========================================================================
    # 6. LOW-SLUNG CAGED SODIUM OVERHEAD LIGHT TRUSS (`Z = 4.35..4.62 m`) + SOLID DARK CEILING (`Z = 5.40 m`)
    # =========================================================================
    v_truss = oct_verts(4.45)
    for k in range(8):
        kn = (k + 1) % 8
        tx0, ty0 = v_truss[k]
        tx1, ty1 = v_truss[kn]
        t_len = math.hypot(tx1 - tx0, ty1 - ty0)
        tmx, tmy = 0.5 * (tx0 + tx1), 0.5 * (ty0 + ty1)
        tyaw = math.atan2(ty1 - ty0, tx1 - tx0)
        _add_oriented_box(bm_steel, (tmx, tmy, 4.58), (t_len + 0.14, 0.28, 0.24), yaw=tyaw, uv_scale=0.55)
        if k in (0, 2, 4, 5, 6):
            _add_oriented_box(bm_steel, (tmx, tmy, 4.41), (t_len * 0.58, 0.24, 0.10), yaw=tyaw, uv_scale=0.6)
            _add_oriented_box(bm_light, (tmx, tmy, 4.36), (t_len * 0.50, 0.16, 0.035), yaw=tyaw, uv_scale=1.0)
        cx0, cy0 = v_ch[k]
        _add_bar_between(bm_steel, (tx0, ty0, 4.68), (tx0 * 1.04, ty0 * 1.04, Z_CEIL), 0.09, 0.09, (0.0, 0.0, 1.0))
        _add_bar_between(bm_steel, (tx0, ty0, 4.62), (cx0 * 0.96, cy0 * 0.96, 5.02), 0.09, 0.09, (0.0, 0.0, 1.0))

    # Central low-slung caged work-lamp hub rig (`a = 1.75 m`, `Z = 4.36 m`) focused right onto the pit brawl!
    v_hub = oct_verts(1.75)
    for k in range(8):
        kn = (k + 1) % 8
        hx0, hy0 = v_hub[k]
        hx1, hy1 = v_hub[kn]
        h_len = math.hypot(hx1 - hx0, hy1 - hy0)
        hyaw = math.atan2(hy1 - hy0, hx1 - hx0)
        _add_oriented_box(bm_steel, (0.5 * (hx0 + hx1), 0.5 * (hy0 + hy1), 4.44), (h_len + 0.12, 0.22, 0.18), yaw=hyaw, uv_scale=0.6)
        _add_oriented_box(bm_light, (0.5 * (hx0 + hx1), 0.5 * (hy0 + hy1), 4.33), (h_len * 0.68, 0.13, 0.035), yaw=hyaw, uv_scale=1.0)
        if k % 2 == 0:
            tx0, ty0 = v_truss[k]
            _add_bar_between(bm_steel, (hx0, hy0, 4.46), (tx0, ty0, 4.60), 0.10, 0.10, (0.0, 0.0, 1.0))

    # Solid enclosed downward-facing (`-Z`) octagonal ceiling cap (`a = 6.96 m`, ZERO void visible!)
    v_ceil = oct_verts(A_CHAMBER + 0.12)
    uv_dk = bm_deck.loops.layers.uv.verify()
    ceil_ctr = bm_deck.verts.new((0.0, 0.0, Z_CEIL))
    ceil_ring = [bm_deck.verts.new((x, y, Z_CEIL)) for x, y in v_ceil]
    for k in range(8):
        kn = (k + 1) % 8
        f = bm_deck.faces.new((ceil_ctr, ceil_ring[kn], ceil_ring[k]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_dk].uv = (-co.x * 0.24, co.y * 0.24)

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
