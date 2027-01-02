#!/usr/bin/env python3
"""
Project Redemption -- Wave 7 Track 5: Telos Citadel Station (`207tel`) 2-Chamber Underground
Fight Dojo (Separate Lobby/Workout Gym + Enlarged ~10.0 m UFC-Sized Octagon Arena).
Clean-room Blender 4.5 + NumPy generator for `pack/models/pr_tel_ring_room.glb`.

Locked 1:1 Coordinate Contract (Synced with Track 4 Minimap/Area Map & Lane B phase_a.rs):
  - Room Anchor (UNCHANGED for 100% existing-save compatibility):
      Local (0, 0, 0) = World [28.80, -12.40, 10.20].
  - Secret Bookcase Entry Portal (South):
      Local [0.0, -6.90, 0.0] = World [28.80, -19.30, 10.20], flush inside 207tel_1 north
      Swoop Lounge cutout (`piece124` at Y_local=-7.121, `piece112` wainscoting at -7.836,
      clear doorway X in [-1.44..+1.44], Z in [0.00..2.54], ZERO Cantina bleed!).
  - Chamber 1 -- Separate Underground Lobby / Workout Gym:
      Local X in [-4.80..+4.80], Y in [-6.40..+1.20], Z in [0.00..4.80]
      (= World X in [24.00..33.60], Y in [-18.80..-11.20], Z = 10.20).
      Perimeter packed with heavy hanging punching bags, Echani sparring dummy, Aurebesh
      Fight Night poster & bout board, 3951 BBY grav-weight rack & bench, dumbbell rack,
      fighter equipment lockers, and SE bookmaker CRT odds desk, leaving a wide unobstructed
      central lounge & direct walkway to the East Archway.
  - Wide Armored East Archway (Connecting Lobby/Gym -> Octagon):
      Centered at Local X = +4.80, Y = -1.10 (= World [33.60, -13.50]), clear width 3.20 m
      (Y in [-2.70..+0.50]), height 3.20 m, backlit Canon Aurebesh "PIT ARENA" header sign
      (bloom-safe <= 0.68, zero English text), continuous flush Z = 0.000 bridge floor.
  - Chamber 2 -- Enlarged ~10.0 m UFC-Sized Octagon Arena:
      Centered at Local [+10.40, -1.10, 0.00] (= World [39.20, -13.50, 10.20]).
      Inner cage apothem 5.00 m (10.0 m flat-to-flat), outer clipped-octagon spectator chamber
      apothem 6.50 m (West outer wall seamlessly shared at X = +4.80..+4.96 with ZERO overlap
      into Chamber 1!), stepped spectator deck Z = -0.16 m, elevated balcony, 4 tilted amber
      CRT betting screens, low-slung spotlight truss, West 3.0 m Fighter Gate (X = +5.40,
      Y in [-2.60..+0.40]), single continuous Z = 0.000 1024x1024 PBR fight canvas!
  - Budget <= 24,000 tris, 0.0% inverted UVs, 0 degenerate tris, 0 red backfaces,
    100% AO+Normal+ORM POT textures <= 1024px, bloom-safe <= 0.72, odyssey_z_up = true,
    target_min_z = None (locks walkable deck at exact Z = 0.000 m!).

Usage:
  "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python tools/assets/build_env_telos_cage_ring.py -- --pack-dir pack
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
    add_cylinder,
    add_lathe,
    add_louver_vent,
    add_octa_prism,
    add_torus_ring,
    add_tube_between,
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
# Locked 2-Chamber Coordinate Constants (Local Anchor = World [28.80, -12.40, 10.20])
# ---------------------------------------------------------------------------
COS_225 = math.cos(math.radians(22.5))

# South Bookcase Entry Portal (matching retail 207tel_1 piece124 & piece112)
CANTINA_WALL_Y = -7.121      # Retail 207tel_1 piece68 floor edge / piece124 wall plane (world -19.521)
WAINSCOT_FRONT_Y = -7.836    # Retail 207tel_1 piece112 wainscoting front face (world -20.236)
PORTAL_HALF_W = 1.44         # 2.88 m clear doorway matching 2.86 m pr_tel_dojo_bookcase
PORTAL_TOP_Z = 2.54          # Clear doorway height matching 2.52 m pr_tel_dojo_bookcase

# Chamber 1: Underground Lobby / Workout Gym (9.6 m x 7.6 m x 4.8 m)
GYM_X0 = -4.80               # World X = 24.00
GYM_X1 = +4.80               # World X = 33.60 (shared dividing wall into Chamber 2!)
GYM_Y0 = -6.40               # World Y = -18.80
GYM_Y1 = +1.20               # World Y = -11.20
GYM_CEIL_Z = 4.80

# East Armored Archway connecting Chamber 1 -> Chamber 2
ARCH_X_LOBBY = +4.80         # World X = 33.60 (Chamber 1 inner face)
ARCH_X_ARENA = +4.96         # Chamber 2 inner West partition face (16 cm thick dividing wall!)
ARCH_Y_CTR = -1.10           # World Y = -13.50
ARCH_HALF_W = 1.60           # 3.20 m clear opening (Y in [-2.70..+0.50])
ARCH_Y0 = ARCH_Y_CTR - ARCH_HALF_W   # -2.70
ARCH_Y1 = ARCH_Y_CTR + ARCH_HALF_W   # +0.50
ARCH_TOP_Z = 3.20

# Chamber 2: ~10.0 m UFC-Sized Octagon Arena centered at Local (+10.40, -1.10, 0.00)
OCT_CX = +10.40              # World X = 39.20
OCT_CY = -1.10               # World Y = -13.50
A_CAGE = 5.00                # Inner cage fence apothem (10.0 m flat-to-flat; West cage wall X = +5.40!)
A_MAT = 5.05                 # Fight canvas octagon edge (West edge X = +5.35)
A_CHAMBER = 6.50             # Outer spectator chamber apothem (clipped cleanly at X >= ARCH_X_ARENA!)
Z_DECK_OUT = -0.16           # Stepped-down outer spectator deck Z (non-coplanar with Z = 0.000!)
Z_CEIL = 5.40                # Solid enclosed arena ceiling Z
GATE_HALF_W = 1.50           # 3.00 m open West Fighter Gate (Y in [-2.60..+0.40])
CANVAS_SPAN = 11.00          # Canvas texture span [-5.50..+5.50] around (OCT_CX, OCT_CY)


def oct_verts(apothem: float, cx: float = 0.0, cy: float = 0.0) -> list[tuple[float, float]]:
    """Returns 8 CCW octagon vertices at `22.5 deg + k*45 deg` centered at `(cx, cy)`."""
    r = apothem / COS_225
    pts = []
    for k in range(8):
        ang = math.radians(22.5 + k * 45.0)
        pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    return pts


def clipped_chamber_verts(apothem: float, cx: float, cy: float, min_x: float) -> list[tuple[float, float]]:
    """Returns 8 CCW vertices of the outer spectator octagon clipped strictly at `x >= min_x`,
    preserving exact flat N/S/E/NE/SE walls while flattening the West partition flush at `min_x`."""
    raw = oct_verts(apothem, cx, cy)
    # Vertex k=3 is NW-West, k=4 is SW-West; clip them cleanly along the 45-deg NW & SW wall lines!
    # NW edge goes from raw[2] (N-West) toward raw[3] along (-1, -1)
    # SW edge goes from raw[5] (S-West) toward raw[4] along (-1, +1)
    out = list(raw)
    if raw[3][0] < min_x:
        x2, y2 = raw[2]
        dx = x2 - min_x
        out[3] = (min_x, y2 - dx)
    if raw[4][0] < min_x:
        x5, y5 = raw[5]
        dx = x5 - min_x
        out[4] = (min_x, y5 + dx)
    return out


def _make_clean_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc_normals: bool = False,
) -> bpy.types.Object | None:
    if len(bm.verts) == 0 or len(bm.faces) == 0:
        bm.free()
        return None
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
    """Adds a lean closed box (12 tris, or 8 tris when omit_caps=True) with outward normals & positive UVs."""
    hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
    rot = Euler((pitch, roll, yaw), "XYZ").to_matrix()
    ctr = Vector(center)
    uv_layer = bm.loops.layers.uv.verify()

    local_corners = [
        Vector((-hx, -hy, -hz)), Vector((+hx, -hy, -hz)),
        Vector((+hx, +hy, -hz)), Vector((-hx, +hy, -hz)),
        Vector((-hx, -hy, +hz)), Vector((+hx, -hy, +hz)),
        Vector((+hx, +hy, +hz)), Vector((-hx, +hy, +hz)),
    ]
    verts = [bm.verts.new(ctr + rot @ p) for p in local_corners]

    face_specs = [
        ((0, 1, 5, 4), size[0], size[2]),
        ((1, 2, 6, 5), size[1], size[2]),
        ((2, 3, 7, 6), size[0], size[2]),
        ((3, 0, 4, 7), size[1], size[2]),
    ]
    if not omit_caps:
        face_specs.append(((4, 5, 6, 7), size[0], size[1]))
        face_specs.append(((3, 2, 1, 0), size[0], size[1]))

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

    hw, hd = width * 0.5, depth * 0.5
    uv_layer = bm.loops.layers.uv.verify()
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


def _oct_sdf(x: np.ndarray, y: np.ndarray, apothem: float) -> np.ndarray:
    ax = np.abs(x)
    ay = np.abs(y)
    diag = (ax + ay) * 0.70710678
    return np.maximum(np.maximum(ax, ay), diag) - apothem


# ---------------------------------------------------------------------------
# Procedural Clean-Room 3951 BBY PBR Materials (100% AO+Normal+ORM, Bloom-Safe <= 0.72)
# ---------------------------------------------------------------------------

def _build_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}

    # 1. `1024x1024` Single-Surface Gritty Octagonal Fight Canvas (West Gate Entry Markings!)
    h = w = 1024
    span = CANVAS_SPAN
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    wx = (xx / w - 0.5) * span
    wy = (0.5 - yy / h) * span
    r_dist = np.hypot(wx, wy)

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
    center_dust = np.exp(-((r_dist / 2.6) ** 2)) * (0.35 + 0.65 * grit)
    edge_ao = np.clip(1.0 - np.clip((r_dist - 3.8) / 1.5, 0.0, 1.0) * 0.46, 0.54, 1.0)

    seam_x = np.exp(-((np.abs((wx + 1.0) % 2.0 - 1.0) / 0.020) ** 2))
    seam_y = np.exp(-((np.abs((wy + 1.0) % 2.0 - 1.0) / 0.020) ** 2))
    seams = np.maximum(seam_x, seam_y) * 0.62

    base_r = (0.105 + 0.026 * grime + 0.016 * grit + 0.020 * center_dust + 0.008 * weave - 0.032 * seams - 0.030 * oil_stain) * edge_ao
    base_g = (0.108 + 0.024 * grime + 0.015 * grit + 0.019 * center_dust + 0.008 * weave - 0.033 * seams - 0.034 * oil_stain) * edge_ao
    base_b = (0.110 + 0.022 * grime + 0.015 * grit + 0.016 * center_dust + 0.008 * weave - 0.034 * seams - 0.036 * oil_stain) * edge_ao

    chip_noise = fbm(h, w, 20713, octaves=4)
    wear = np.clip((1.0 - 0.58 * scuff_mask) * (0.45 + 0.72 * chip_noise), 0.14, 0.88)

    d_out = np.abs(_oct_sdf(wx, wy, 4.62))
    m_out_rust = np.clip(1.0 - np.clip((d_out - 0.068) / 0.026, 0.0, 1.0), 0.0, 1.0) * wear
    d_out_dark = np.abs(_oct_sdf(wx, wy, 4.78))
    m_out_dark = np.clip(1.0 - np.clip((d_out_dark - 0.050) / 0.024, 0.0, 1.0), 0.0, 1.0)
    d_mid = np.abs(_oct_sdf(wx, wy, 3.00))
    m_mid_chalk = np.clip(1.0 - np.clip((d_mid - 0.040) / 0.022, 0.0, 1.0), 0.0, 1.0) * wear * 0.72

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
        * m_medallion * np.clip((r_dist - 0.30) / 0.04, 0.0, 1.0) * np.clip((0.88 - r_dist) / 0.04, 0.0, 1.0) * wear * 0.78
    )
    m_hub = np.clip(1.0 - np.clip((np.abs(r_dist - 0.30) - 0.034) / 0.018, 0.0, 1.0), 0.0, 1.0) * wear * 0.82

    # Fighter starting circles at (-2.50, 0) & (+2.50, 0) + West entry lane hash lines leading out of X = -5.05!
    m_pc_mark = np.clip(1.0 - np.clip((np.hypot(wx + 2.50, wy) - 0.42) / 0.026, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx + 2.50, wy) - 0.33) / 0.026, 0.0, 1.0) * wear * 0.75
    m_opp_mark = np.clip(1.0 - np.clip((np.hypot(wx - 2.50, wy) - 0.42) / 0.026, 0.0, 1.0), 0.0, 1.0) * np.clip((np.hypot(wx - 2.50, wy) - 0.33) / 0.026, 0.0, 1.0) * wear * 0.82
    m_west_lane = (
        np.clip(1.0 - np.clip((np.abs(np.abs(wy) - 1.38) - 0.036) / 0.020, 0.0, 1.0), 0.0, 1.0)
        * np.clip((wx + 5.05) / 0.08, 0.0, 1.0)
        * np.clip((-3.40 - wx) / 0.08, 0.0, 1.0)
        * wear * 0.65
    )

    r = np.clip(base_r * (1.0 - 0.24 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)
    g = np.clip(base_g * (1.0 - 0.24 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)
    b = np.clip(base_b * (1.0 - 0.22 * m_medallion) * (1.0 - 0.42 * m_out_dark), 0.03, 0.50)

    rust_mask = np.clip(m_out_rust + m_crest_rust + m_hub + m_opp_mark + m_cross, 0.0, 1.0)
    chalk_mask = np.clip(m_mid_chalk + m_crest_chalk + m_pc_mark + m_west_lane, 0.0, 1.0)

    r = np.clip(r * (1.0 - rust_mask) + 0.36 * rust_mask, 0.0, 1.0)
    g = np.clip(g * (1.0 - rust_mask) + 0.21 * rust_mask, 0.0, 1.0)
    b = np.clip(b * (1.0 - rust_mask) + 0.08 * rust_mask, 0.0, 1.0)
    r = np.clip(r * (1.0 - chalk_mask) + 0.27 * chalk_mask + scuff_mask * 0.034, 0.03, 0.56)
    g = np.clip(g * (1.0 - chalk_mask) + 0.28 * chalk_mask + scuff_mask * 0.032, 0.03, 0.56)
    b = np.clip(b * (1.0 - chalk_mask) + 0.27 * chalk_mask + scuff_mask * 0.030, 0.03, 0.56)

    floor_albedo = np.stack([r, g, b, np.ones((h, w), dtype=np.float32)], axis=-1).astype(np.float32)
    floor_h = np.clip(0.50 + 0.22 * weave + 0.18 * grit + 0.10 * grime - 0.36 * seams - 0.10 * scuff_mask, 0.0, 1.0)
    floor_nrm = height_to_normal(floor_h, strength=2.25)
    floor_ao = np.clip(edge_ao - 0.18 * seams - 0.10 * oil_stain, 0.45, 1.0).astype(np.float32)
    floor_rough = np.clip(0.87 - 0.04 * rust_mask - 0.04 * oil_stain + 0.06 * scuff_mask + 0.05 * grit, 0.78, 0.94).astype(np.float32)
    mats["canvas"] = make_pbr_mat(
        "pr_ring_oct_canvas", tmp_dir, floor_albedo,
        normal=floor_nrm, orm=np.stack([floor_ao, floor_rough, np.zeros((h, w), dtype=np.float32)], axis=-1),
    )

    # 2. `1024x1024` Single-Surface Lobby/Gym Gritty Steel-Grate + Taped Rubber Sparring Floor (ZERO decals!)
    #    UV [0,1] maps Chamber 1 X in [GYM_X0..GYM_X1] (9.6 m), Y in [GYM_Y0..GYM_Y1] (7.6 m)
    gx = GYM_X0 + (xx / w) * (GYM_X1 - GYM_X0)
    gy = GYM_Y0 + (1.0 - yy / h) * (GYM_Y1 - GYM_Y0)
    g_grime = fbm(h, w, 20801, octaves=4)
    g_grit = fbm(h, w, 20807, octaves=4)
    # Industrial steel plate grid (1.2m tiles) + subtle raised diamond-tread micro pattern
    tile_x = np.exp(-((np.abs((gx + 0.6) % 1.2 - 0.6) / 0.016) ** 2))
    tile_y = np.exp(-((np.abs((gy + 0.6) % 1.2 - 0.6) / 0.016) ** 2))
    g_seams = np.maximum(tile_x, tile_y) * 0.55
    tread = (np.sin(gx * math.tau * 14.0) * np.sin(gy * math.tau * 14.0) * 0.5 + 0.5) * 0.14
    # Recessed black-rubber training mat zone along the West/North workout perimeter!
    in_rubber = (
        ((gx > -4.62) & (gx < -3.05) & (gy > -3.60) & (gy < 0.95))
        | ((gx > -3.05) & (gx < 1.35) & (gy > -0.35) & (gy < 0.95))
    ).astype(np.float32)
    # Faded hazard lane stripes guiding straight from South Bookcase Door -> East Archway
    lane_south = ((np.abs(np.abs(gx) - 1.35) < 0.05) & (gy > -6.30) & (gy < -2.60)).astype(np.float32)
    lane_east = ((np.abs(gy - ARCH_Y_CTR) > 1.38) & (np.abs(gy - ARCH_Y_CTR) < 1.48) & (gx > 1.60) & (gx < 4.75)).astype(np.float32)
    lane_mark = np.clip((lane_south + lane_east) * (0.45 + 0.55 * g_grit), 0.0, 0.80)

    gr_r = (0.12 + 0.03 * g_grime + 0.015 * tread - 0.03 * g_seams) * (1.0 - 0.35 * in_rubber) + 0.022 * in_rubber
    gr_g = (0.128 + 0.03 * g_grime + 0.015 * tread - 0.03 * g_seams) * (1.0 - 0.35 * in_rubber) + 0.020 * in_rubber
    gr_b = (0.134 + 0.028 * g_grime + 0.015 * tread - 0.03 * g_seams) * (1.0 - 0.35 * in_rubber) + 0.022 * in_rubber
    gr_r = np.clip(gr_r * (1.0 - lane_mark) + 0.38 * lane_mark, 0.03, 0.58)
    gr_g = np.clip(gr_g * (1.0 - lane_mark) + 0.24 * lane_mark, 0.03, 0.58)
    gr_b = np.clip(gr_b * (1.0 - lane_mark) + 0.09 * lane_mark, 0.03, 0.58)
    g_ht = np.clip(0.50 + tread + 0.14 * g_grit - 0.35 * g_seams + 0.08 * in_rubber, 0.0, 1.0)
    g_ao = np.clip(0.92 - 0.24 * g_seams - 0.12 * (1.0 - g_grime), 0.44, 1.0).astype(np.float32)
    g_rgh = np.clip(0.68 + 0.20 * in_rubber + 0.10 * (1.0 - g_grit), 0.50, 0.94).astype(np.float32)
    g_met = np.clip(0.38 * (1.0 - in_rubber) * (1.0 - lane_mark), 0.02, 0.48).astype(np.float32)
    mats["gym_floor"] = make_pbr_mat(
        "pr_ring_gym_floor", tmp_dir,
        np.stack([gr_r, gr_g, gr_b, np.ones((h, w), dtype=np.float32)], axis=-1).astype(np.float32),
        normal=height_to_normal(g_ht, 2.3), orm=np.stack([g_ao, g_rgh, g_met], axis=-1),
    )

    # Helper for battered industrial metals (`512x512`, 100% AO+Normal+ORM!)
    def make_metal(
        name: str, rgb: tuple[float, float, float], seed: int, metallic: float, rough: float,
        seams_n: int = 4, grime_amt: float = 0.26, rust_amt: float = 0.08,
    ) -> bpy.types.Material:
        mh = mw = 512
        bn = brushed_noise(mh, mw, seed, horiz=True)
        gr = fbm(mh, mw, seed + 11, octaves=4)
        streaks = brushed_noise(mh, mw, seed + 29, horiz=False)
        yy_m, xx_m = np.mgrid[0:mh, 0:mw].astype(np.float32)
        u_m, v_m = xx_m / mw, yy_m / mh
        seam = np.zeros((mh, mw), dtype=np.float32)
        if seams_n > 0:
            gx_s = (np.abs(((u_m * seams_n) + 0.01) % 1.0 - 0.01) < 0.014).astype(np.float32)
            gy_s = (np.abs(((v_m * seams_n) + 0.01) % 1.0 - 0.01) < 0.014).astype(np.float32)
            seam = np.maximum(gx_s, gy_s)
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
        return make_pbr_mat(name, tmp_dir, alb, normal=nrm, orm=np.stack([ao_m, rgh, met], axis=-1))

    mats["cage_steel"] = make_metal("pr_ring_cage_steel", (0.23, 0.24, 0.25), 20710, 0.76, 0.46, 2, 0.28, 0.14)
    mats["copper"] = make_metal("pr_ring_copper_trim", (0.30, 0.21, 0.12), 20720, 0.64, 0.56, 2, 0.30, 0.22)
    mats["bulkhead"] = make_metal("pr_ring_bulkhead", (0.105, 0.118, 0.125), 20730, 0.24, 0.78, 4, 0.36, 0.12)
    mats["dark_deck"] = make_metal("pr_ring_dark_deck", (0.075, 0.080, 0.085), 20740, 0.34, 0.74, 6, 0.34, 0.10)
    mats["pad_bolster"] = make_metal("pr_ring_pad_bolster", (0.095, 0.090, 0.088), 20750, 0.0, 0.88, 0, 0.22, 0.04)
    # Gym-specific weathered crimson-oxblood stitched leather (punching bags & bench pad) + oiled sparring wood
    mats["bag_leather"] = make_metal("pr_ring_bag_leather", (0.28, 0.095, 0.080), 20760, 0.02, 0.76, 0, 0.24, 0.05)
    mats["gym_wood"] = make_metal("pr_ring_gym_wood", (0.34, 0.23, 0.14), 20770, 0.02, 0.74, 0, 0.20, 0.04)

    # Low-slung caged warm sodium work lights (bloom-safe <= 0.68, with AO+Normal!)
    lh = lw = 128
    ly, lx = np.mgrid[0:lh, 0:lw].astype(np.float32)
    lu, lv = lx / lw, ly / lh
    cage_bar = np.where((((lu * 10.0) % 1.0) < 0.14) | (((lv * 3.0) % 1.0) < 0.12), 0.22, 1.0).astype(np.float32)
    l_r = np.clip(0.72 * cage_bar, 0.0, 0.72)
    l_g = np.clip(0.54 * cage_bar, 0.0, 0.60)
    l_b = np.clip(0.28 * cage_bar, 0.0, 0.34)
    l_orm = np.stack([np.full((lh, lw), 0.94, dtype=np.float32), np.full((lh, lw), 0.32, dtype=np.float32), np.zeros((lh, lw), dtype=np.float32)], axis=-1)
    l_nrm = height_to_normal(cage_bar, strength=1.5)
    mats["arena_light"] = make_pbr_mat(
        "pr_ring_arena_light", tmp_dir,
        np.stack([l_r, l_g, l_b, np.ones((lh, lw), dtype=np.float32)], axis=-1).astype(np.float32),
        normal=l_nrm, orm=l_orm,
        emissive=np.stack([l_r, l_g, l_b], axis=-1).astype(np.float32),
        emissive_strength=0.64,
    )

    # Dim amber indicator accents (`<= 0.66`, with AO+Normal!)
    a_s = 64
    a_n = fbm(a_s, a_s, 20780, 3)
    a_rgb = np.stack([np.full((a_s, a_s), 0.66, dtype=np.float32), np.full((a_s, a_s), 0.36, dtype=np.float32), np.full((a_s, a_s), 0.09, dtype=np.float32)], axis=-1)
    a_orm = np.stack([np.full((a_s, a_s), 0.94, dtype=np.float32), np.full((a_s, a_s), 0.34, dtype=np.float32), np.zeros((a_s, a_s), dtype=np.float32)], axis=-1)
    mats["amber_glow"] = make_pbr_mat(
        "pr_ring_amber_glow", tmp_dir,
        np.concatenate([a_rgb, np.ones((a_s, a_s, 1), dtype=np.float32)], axis=-1),
        normal=height_to_normal(np.clip(0.5 + 0.1 * a_n, 0, 1), 1.0), orm=a_orm,
        emissive=a_rgb, emissive_strength=0.58,
    )

    # Gritty Back-Room Amber-Phosphor CRT Betting/Odds Monitor (`512x512`, Canon Aurebesh `TELOS CAGE`)
    sh = sw = 512
    sy, sx = np.mgrid[0:sh, 0:sw].astype(np.float32)
    su, sv = sx / sw, 1.0 - (sy / sh)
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
    rx, ry = (su - 0.50) * 2.0, (sv - 0.44) * 2.0
    oct_r1 = np.abs(_oct_sdf(rx, ry, 0.44)) < 0.015
    oct_r2 = np.abs(_oct_sdf(rx, ry, 0.28)) < 0.011
    blip_pc = np.hypot(rx + 0.18, ry) < 0.048
    blip_op = np.hypot(rx - 0.18, ry) < 0.048
    bars_l = (su > 0.07) & (su < 0.20) & (sv > 0.18) & (sv < 0.72) & (((sv * 22.0) % 1.0) < 0.48)
    bars_r = (su > 0.80) & (su < 0.93) & (sv > 0.18) & (sv < 0.72) & (((sv * 22.0) % 1.0) < 0.48)
    dim_amber = border | oct_r2 | bars_l | bars_r
    hot_amber = oct_r1 | blip_op
    sr = np.where(hdr_bar, 0.12, sr)
    sg = np.where(hdr_bar, 0.07, sg)
    sb = np.where(hdr_bar, 0.025, sb)
    sr = np.where(dim_amber, 0.48, sr)
    sg = np.where(dim_amber, 0.28, sg)
    sb = np.where(dim_amber, 0.08, sb)
    sr = np.where(hot_amber, 0.68, sr)
    sg = np.where(hot_amber, 0.36, sg)
    sb = np.where(hot_amber, 0.09, sb)
    sr = np.where(blip_pc, 0.56, sr)
    sg = np.where(blip_pc, 0.52, sg)
    sb = np.where(blip_pc, 0.38, sb)
    sr = np.clip(sr + aureb * 0.58, 0.0, 0.68) * scan * vig * crt_grime
    sg = np.clip(sg + aureb * 0.34, 0.0, 0.54) * scan * vig * crt_grime
    sb = np.clip(sb + aureb * 0.08, 0.0, 0.34) * scan * vig * crt_grime
    s_orm = np.stack([np.full((sh, sw), 0.92, dtype=np.float32), np.full((sh, sw), 0.28, dtype=np.float32), np.zeros((sh, sw), dtype=np.float32)], axis=-1)
    mats["viewscreen"] = make_pbr_mat(
        "pr_ring_viewscreen", tmp_dir,
        np.stack([sr, sg, sb, np.ones((sh, sw), dtype=np.float32)], axis=-1).astype(np.float32),
        normal=height_to_normal(crt_grime, 1.0), orm=s_orm,
        emissive=np.stack([sr * 0.85, sg * 0.85, sb * 0.85], axis=-1).astype(np.float32),
        emissive_strength=0.52,
    )

    # Backlit Canon Aurebesh East Archway Header Sign ("PIT ARENA", bloom-safe <= 0.66, ZERO English!)
    ah, aw = 256, 512
    ay_g, ax_g = np.mgrid[0:ah, 0:aw].astype(np.float32)
    au, av = ax_g / aw, 1.0 - (ay_g / ah)
    a_gr = fbm(ah, aw, 20887, 4)
    a_bdr = ((au < 0.03) | (au > 0.97) | (av < 0.08) | (av > 0.92)).astype(np.float32)
    a_txt = render_aurebesh_text(ah, aw, "PIT ARENA", 0.08, 0.92, 0.22, 0.78, stroke=0.015)
    # Flanking geometric chevron dashes
    chv = np.zeros((ah, aw), dtype=np.float32)
    _draw_seg(chv, au, av, (0.04, 0.50), (0.07, 0.74), 0.008)
    _draw_seg(chv, au, av, (0.04, 0.50), (0.07, 0.26), 0.008)
    _draw_seg(chv, au, av, (0.96, 0.50), (0.93, 0.74), 0.008)
    _draw_seg(chv, au, av, (0.96, 0.50), (0.93, 0.26), 0.008)
    lit = np.clip(a_txt + chv + a_bdr * 0.45, 0.0, 1.0)
    ar_r = np.clip((0.08 + 0.62 * lit) * (0.88 + 0.12 * a_gr), 0.0, 0.70)
    ar_g = np.clip((0.06 + 0.36 * lit) * (0.88 + 0.12 * a_gr), 0.0, 0.52)
    ar_b = np.clip((0.04 + 0.10 * lit) * (0.88 + 0.12 * a_gr), 0.0, 0.24)
    ar_orm = np.stack([np.full((ah, aw), 0.92, dtype=np.float32), np.full((ah, aw), 0.36, dtype=np.float32), np.full((ah, aw), 0.22, dtype=np.float32)], axis=-1)
    mats["arch_sign"] = make_pbr_mat(
        "pr_ring_arch_sign", tmp_dir,
        np.stack([ar_r, ar_g, ar_b, np.ones((ah, aw), dtype=np.float32)], axis=-1).astype(np.float32),
        normal=height_to_normal(np.clip(0.5 + 0.25 * lit + 0.10 * a_gr, 0, 1), 2.0), orm=ar_orm,
        emissive=np.stack([ar_r * lit, ar_g * lit, ar_b * lit], axis=-1).astype(np.float32),
        emissive_strength=0.64,
    )

    # Weathered Fight Club Chalked Bout Bracket & Aurebesh Fight Night Poster (`512x512`, ZERO English!)
    pn = fbm(sh, sw, 20921, 4)
    # Dark slate chalkboard with chalked tournament bracket lines + weathered crimson/ochre Aurebesh poster block
    p_bdr = ((su < 0.035) | (su > 0.965) | (sv < 0.045) | (sv > 0.955)).astype(np.float32)
    in_poster = ((su > 0.06) & (su < 0.48) & (sv > 0.10) & (sv < 0.90)).astype(np.float32)
    t_fight = render_aurebesh_text(sh, sw, "FIGHT", 0.09, 0.45, 0.68, 0.84, stroke=0.011)
    t_pit = render_aurebesh_text(sh, sw, "PIT", 0.13, 0.41, 0.16, 0.32, stroke=0.011)
    # Stylized geometric octagon + crossed fists/chevrons emblem in poster center
    emb = np.zeros((sh, sw), dtype=np.float32)
    for (p0, p1) in (
        ((0.27, 0.62), (0.37, 0.50)), ((0.37, 0.50), (0.27, 0.38)),
        ((0.27, 0.38), (0.17, 0.50)), ((0.17, 0.50), (0.27, 0.62)),
        ((0.21, 0.50), (0.33, 0.50)), ((0.27, 0.44), (0.27, 0.56)),
    ):
        _draw_seg(emb, su, sv, p0, p1, 0.009)
    # Right half: chalked tournament bracket tree + Aurebesh "BOUT" header
    t_bout = render_aurebesh_text(sh, sw, "BOUT", 0.54, 0.92, 0.78, 0.90, stroke=0.009)
    brk = np.zeros((sh, sw), dtype=np.float32)
    for (p0, p1) in (
        ((0.54, 0.68), (0.68, 0.68)), ((0.54, 0.54), (0.68, 0.54)), ((0.68, 0.54), (0.68, 0.68)),
        ((0.68, 0.61), (0.80, 0.61)),
        ((0.54, 0.36), (0.68, 0.36)), ((0.54, 0.22), (0.68, 0.22)), ((0.68, 0.22), (0.68, 0.36)),
        ((0.68, 0.29), (0.80, 0.29)),
        ((0.80, 0.29), (0.80, 0.61)), ((0.80, 0.45), (0.93, 0.45)),
    ):
        _draw_seg(brk, su, sv, p0, p1, 0.007)
    chalk = np.clip(t_bout + brk, 0.0, 1.0) * (0.65 + 0.35 * pn)
    ink = np.clip(t_fight + t_pit + emb, 0.0, 1.0)
    pr_r = (0.09 + 0.04 * pn) * (1.0 - in_poster) + (0.38 + 0.08 * pn) * in_poster
    pr_g = (0.10 + 0.04 * pn) * (1.0 - in_poster) + (0.14 + 0.04 * pn) * in_poster
    pr_b = (0.105 + 0.04 * pn) * (1.0 - in_poster) + (0.10 + 0.03 * pn) * in_poster
    pr_r = np.clip(pr_r * (1.0 - ink) + 0.72 * ink + 0.48 * chalk + 0.16 * p_bdr, 0.04, 0.76)
    pr_g = np.clip(pr_g * (1.0 - ink) + 0.56 * ink + 0.46 * chalk + 0.12 * p_bdr, 0.04, 0.72)
    pr_b = np.clip(pr_b * (1.0 - ink) + 0.26 * ink + 0.42 * chalk + 0.08 * p_bdr, 0.04, 0.68)
    p_orm = np.stack([
        np.clip(0.90 - 0.18 * p_bdr - 0.10 * (1.0 - pn), 0.44, 1.0),
        np.clip(0.84 - 0.10 * p_bdr, 0.62, 0.94),
        np.full((sh, sw), 0.04, dtype=np.float32),
    ], axis=-1)
    mats["gym_board"] = make_pbr_mat(
        "pr_ring_gym_board", tmp_dir,
        np.stack([pr_r, pr_g, pr_b, np.ones((sh, sw), dtype=np.float32)], axis=-1).astype(np.float32),
        normal=height_to_normal(np.clip(0.5 + 0.12 * pn + 0.16 * p_bdr + 0.06 * in_poster, 0, 1), 1.8),
        orm=p_orm,
    )

    return mats


# ---------------------------------------------------------------------------
# 2-Chamber Underground Fight Dojo Builder (Lobby/Gym + ~10.0 m UFC Octagon)
# ---------------------------------------------------------------------------

def build_telos_cage_arena(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_canvas = bmesh.new()
    bm_gymflr = bmesh.new()
    bm_steel = bmesh.new()
    bm_copper = bmesh.new()
    bm_bulk = bmesh.new()
    bm_deck = bmesh.new()
    bm_ceil = bmesh.new()
    bm_pad = bmesh.new()
    bm_bag = bmesh.new()
    bm_wood = bmesh.new()
    bm_light = bmesh.new()
    bm_amber = bmesh.new()
    bm_screen = bmesh.new()
    bm_archsg = bmesh.new()
    bm_board = bmesh.new()

    # =========================================================================
    # SECTION A: SOUTH SECRET BOOKCASE ENTRY VESTIBULE (`Y = -7.836 .. -6.40`)
    #   Flush inside 207tel_1 Swoop Lounge piece124 (-7.121) & piece112 (-7.836)!
    # =========================================================================
    # Seamless Z = 0.000 vestibule floor joining 207tel_1 piece68 (-7.121) to Lobby (-6.40)
    _add_quad(
        bm_deck,
        (-1.60, CANTINA_WALL_Y, 0.0), (+1.60, CANTINA_WALL_Y, 0.0),
        (+1.60, GYM_Y0, 0.0), (-1.60, GYM_Y0, 0.0),
        u_max=1.6, v_max=0.6,
    )
    # Flush Cantina-side wainscoting return caps & concealed bookcase casing jambs
    for sx in (-1.0, 1.0):
        # Wainscoting return cap pilaster capping piece112 cut ends (`Y = -7.836..-7.121`)
        _add_oriented_box(
            bm_bulk,
            (sx * 1.70, 0.5 * (WAINSCOT_FRONT_Y + CANTINA_WALL_Y), 0.43),
            (0.28, abs(CANTINA_WALL_Y - WAINSCOT_FRONT_Y) + 0.04, 0.90),
            uv_scale=0.65,
        )
        _add_oriented_box(
            bm_copper,
            (sx * 1.70, 0.5 * (WAINSCOT_FRONT_Y + CANTINA_WALL_Y), 0.89),
            (0.31, abs(CANTINA_WALL_Y - WAINSCOT_FRONT_Y) + 0.08, 0.06),
            uv_scale=0.75,
        )
        # Flush bookcase niche casing jambs (`X_inner = +-1.44`, `Y = -7.16..-6.40`, `Z = 0..2.78`)
        _add_oriented_box(bm_steel, (sx * 1.64, -6.78, 1.39), (0.40, 0.78, 2.78), uv_scale=0.60)
        _add_oriented_box(bm_copper, (sx * 1.48, -7.175, 1.31), (0.09, 0.04, 2.62), uv_scale=0.80)
        # Subtle warm amber inside-lobby portal edge trim (only on Lobby side, concealed from Cantina!)
        _add_oriented_box(bm_amber, (sx * 1.47, -6.385, 1.36), (0.036, 0.020, 0.82), uv_scale=1.0)

    # Flush overhead soffit lintel + concealed upper pocket sealing piece124 top (`Z = 2.54..4.80`)
    _add_oriented_box(bm_steel, (0.0, -6.78, 2.69), (3.70, 0.78, 0.30), uv_scale=0.60)
    _add_oriented_box(bm_copper, (0.0, -7.175, 2.555), (2.94, 0.04, 0.06), uv_scale=0.75)
    _add_oriented_box(bm_bulk, (0.0, -6.78, 3.82), (3.70, 0.72, 1.98), uv_scale=0.45)

    # =========================================================================
    # SECTION B: CHAMBER 1 -- SEPARATE UNDERGROUND LOBBY / WORKOUT GYM
    #   Local X in [-4.80..+4.80], Y in [-6.40..+1.20], Z in [0.00..4.80]
    # =========================================================================
    # 1. Single continuous flat Z = 0.000 Lobby/Gym floor (ZERO overlapping slabs!)
    _add_quad(
        bm_gymflr,
        (GYM_X0, GYM_Y0, 0.0), (GYM_X1, GYM_Y0, 0.0),
        (GYM_X1, GYM_Y1, 0.0), (GYM_X0, GYM_Y1, 0.0),
        u_max=1.0, v_max=1.0,
    )
    # Enclosed thick watertight ceiling slab (`Z = 4.80..4.94 m`, separate `ring_ceilings` node for clean cutaway QA!)
    _add_quad(
        bm_ceil,
        (GYM_X0, GYM_Y1, GYM_CEIL_Z), (GYM_X1, GYM_Y1, GYM_CEIL_Z),
        (GYM_X1, GYM_Y0, GYM_CEIL_Z), (GYM_X0, GYM_Y0, GYM_CEIL_Z),
        u_max=3.2, v_max=2.6,
    )
    _add_quad(
        bm_ceil,
        (GYM_X0 - 0.14, GYM_Y0 - 0.14, GYM_CEIL_Z + 0.14), (GYM_X1 + 0.14, GYM_Y0 - 0.14, GYM_CEIL_Z + 0.14),
        (GYM_X1 + 0.14, GYM_Y1 + 0.14, GYM_CEIL_Z + 0.14), (GYM_X0 - 0.14, GYM_Y1 + 0.14, GYM_CEIL_Z + 0.14),
        u_max=3.2, v_max=2.6,
    )

    # 2. Watertight 14 cm Thick Chamber 1 Bulkhead Walls (0 red backfaces inside OR outside!)
    T_WALL = 0.14
    # West Wall (`X = -4.80`, inward normal `+X`, exterior backing at `-4.94` facing `-X`)
    _add_quad(bm_bulk, (GYM_X0, GYM_Y0, 0.0), (GYM_X0, GYM_Y1, 0.0), (GYM_X0, GYM_Y1, GYM_CEIL_Z), (GYM_X0, GYM_Y0, GYM_CEIL_Z), 3.0, 2.0)
    _add_quad(bm_deck, (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, -0.02), (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, -0.02), (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), 3.0, 2.0)
    # North Wall (`Y = +1.20`, inward normal `-Y`, exterior backing at `+1.34` facing `+Y`)
    _add_quad(bm_bulk, (GYM_X0, GYM_Y1, 0.0), (GYM_X1, GYM_Y1, 0.0), (GYM_X1, GYM_Y1, GYM_CEIL_Z), (GYM_X0, GYM_Y1, GYM_CEIL_Z), 3.8, 2.0)
    _add_quad(bm_deck, (GYM_X1 + T_WALL, GYM_Y1 + T_WALL, -0.02), (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, -0.02), (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), 3.8, 2.0)
    # South Wall (`Y = -6.40`, inward normal `+Y`, exterior backing at `-6.54` facing `-Y`, split around Bookcase Portal!)
    _add_quad(bm_bulk, (-PORTAL_HALF_W, GYM_Y0, 0.0), (GYM_X0, GYM_Y0, 0.0), (GYM_X0, GYM_Y0, GYM_CEIL_Z), (-PORTAL_HALF_W, GYM_Y0, GYM_CEIL_Z), 1.4, 2.0)
    _add_quad(bm_bulk, (GYM_X1, GYM_Y0, 0.0), (+PORTAL_HALF_W, GYM_Y0, 0.0), (+PORTAL_HALF_W, GYM_Y0, GYM_CEIL_Z), (GYM_X1, GYM_Y0, GYM_CEIL_Z), 1.4, 2.0)
    _add_quad(bm_bulk, (+PORTAL_HALF_W, GYM_Y0, PORTAL_TOP_Z), (-PORTAL_HALF_W, GYM_Y0, PORTAL_TOP_Z), (-PORTAL_HALF_W, GYM_Y0, GYM_CEIL_Z), (+PORTAL_HALF_W, GYM_Y0, GYM_CEIL_Z), 1.2, 1.0)
    _add_quad(bm_deck, (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, -0.02), (-PORTAL_HALF_W, GYM_Y0 - T_WALL, -0.02), (-PORTAL_HALF_W, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), 1.4, 2.0)
    _add_quad(bm_deck, (+PORTAL_HALF_W, GYM_Y0 - T_WALL, -0.02), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, -0.02), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (+PORTAL_HALF_W, GYM_Y0 - T_WALL, GYM_CEIL_Z), 1.4, 2.0)
    _add_quad(bm_deck, (-PORTAL_HALF_W, GYM_Y0 - T_WALL, PORTAL_TOP_Z), (+PORTAL_HALF_W, GYM_Y0 - T_WALL, PORTAL_TOP_Z), (+PORTAL_HALF_W, GYM_Y0 - T_WALL, GYM_CEIL_Z), (-PORTAL_HALF_W, GYM_Y0 - T_WALL, GYM_CEIL_Z), 1.2, 1.0)
    # East Dividing Wall (`X = +4.80`, inward normal `-X`, split cleanly around East Archway Y in [-2.70..+0.50], Z in [0..3.20]!)
    _add_quad(bm_bulk, (GYM_X1, ARCH_Y0, 0.0), (GYM_X1, GYM_Y0, 0.0), (GYM_X1, GYM_Y0, GYM_CEIL_Z), (GYM_X1, ARCH_Y0, GYM_CEIL_Z), 1.5, 2.0)
    _add_quad(bm_bulk, (GYM_X1, GYM_Y1, 0.0), (GYM_X1, ARCH_Y1, 0.0), (GYM_X1, ARCH_Y1, GYM_CEIL_Z), (GYM_X1, GYM_Y1, GYM_CEIL_Z), 0.4, 2.0)
    _add_quad(bm_bulk, (GYM_X1, ARCH_Y1, ARCH_TOP_Z), (GYM_X1, ARCH_Y0, ARCH_TOP_Z), (GYM_X1, ARCH_Y0, GYM_CEIL_Z), (GYM_X1, ARCH_Y1, GYM_CEIL_Z), 1.4, 0.8)
    # Exterior East backing south of Chamber 2's SW clipped wall (`Y in [-6.54..-4.69]`) so ZERO exterior backfaces!
    _add_quad(bm_deck, (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, -0.02), (GYM_X1 + T_WALL, -4.60, -0.02), (GYM_X1 + T_WALL, -4.60, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), 1.0, 2.0)
    # Solid underside base cap beneath Chamber 1 floor (prevents any bottom-angle backface!)
    _add_quad(bm_deck, (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, -0.02), (GYM_X1 + T_WALL, GYM_Y1 + T_WALL, -0.02), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, -0.02), (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, -0.02), 3.0, 2.5)
    # Top wall-thickness rim caps around Chamber 1 (`Z = GYM_CEIL_Z`, facing +Z so cutaway QA shows 0 red cavity slivers!)
    _add_quad(bm_deck, (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X0, GYM_Y0, GYM_CEIL_Z), (GYM_X0, GYM_Y1, GYM_CEIL_Z), (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), 0.2, 3.0)
    _add_quad(bm_deck, (GYM_X0, GYM_Y1, GYM_CEIL_Z), (GYM_X1, GYM_Y1, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), (GYM_X0 - T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), 3.8, 0.2)
    _add_quad(bm_deck, (GYM_X0 - T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X1, GYM_Y0, GYM_CEIL_Z), (GYM_X0, GYM_Y0, GYM_CEIL_Z), 3.8, 0.2)
    _add_quad(bm_deck, (GYM_X1, GYM_Y0, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y0 - T_WALL, GYM_CEIL_Z), (GYM_X1 + T_WALL, GYM_Y1 + T_WALL, GYM_CEIL_Z), (GYM_X1, GYM_Y1, GYM_CEIL_Z), 0.2, 3.0)

    # Structural steel wall pilasters, lower kickboards, ceiling I-beams & 4 caged warm gym work-lamps!
    for px in (-4.68, -1.65, +1.65, +4.68):
        _add_oriented_box(bm_steel, (px, GYM_Y1 - 0.10, 2.40), (0.24, 0.20, 4.80), uv_scale=0.5)
    for py in (-6.28, -3.55, -0.85, +1.08):
        _add_oriented_box(bm_steel, (GYM_X0 + 0.10, py, 2.40), (0.20, 0.24, 4.80), uv_scale=0.5)
    # Bumper rails along West & North gym walls
    _add_oriented_box(bm_copper, (GYM_X0 + 0.06, -2.60, 0.92), (0.10, 7.40, 0.12), uv_scale=0.55)
    _add_oriented_box(bm_copper, (0.0, GYM_Y1 - 0.06, 0.92), (9.40, 0.10, 0.12), uv_scale=0.55)
    # Exposed ceiling steel I-beams + 4 caged warm underground work-lamps (`Z = 4.38 m`)
    for bx in (-2.80, 0.0, +2.80):
        _add_oriented_box(bm_steel, (bx, -2.60, 4.62), (0.24, 7.52, 0.34), uv_scale=0.5)
    for lx, ly in ((-2.20, -4.10), (+2.20, -4.10), (-2.20, -1.10), (+2.20, -1.10)):
        _add_oriented_box(bm_steel, (lx, ly, 4.46), (1.36, 0.30, 0.12), uv_scale=0.6)
        _add_oriented_box(bm_copper, (lx, ly, 4.52), (1.42, 0.34, 0.04), uv_scale=0.7)
        _add_oriented_box(bm_light, (lx, ly, 4.38), (1.18, 0.18, 0.035), uv_scale=1.0)

    # 3. PERIMETER WORKOUT GYM & FIGHT-CLUB PROPS (100% Clear of Center Lounge & Fighters!)
    # --- North Wall (`Y = +0.58..+1.16`): 2 Hanging Leather Punching Bags ---
    for bag_x in (-2.30, -1.00):
        # Overhead steel beam bracket & segmented iron chain (`Z = 2.12..4.60`)
        _add_oriented_box(bm_steel, (bag_x, 0.58, 4.56), (0.24, 0.24, 0.16), uv_scale=0.6)
        add_cylinder(bm_steel, (bag_x, 0.58, 3.36), 0.022, 0.022, 2.38, segs=8)
        for cz in (2.40, 2.95, 3.55, 4.15):
            add_torus_ring(bm_steel, (bag_x, 0.58, cz), 0.036, 0.012, major_segs=10, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        # Swivel bronze top collar + 4 harness straps down onto heavy bag crown
        add_cylinder(bm_copper, (bag_x, 0.58, 2.22), 0.06, 0.04, 0.10, segs=10)
        for k in range(4):
            ang = k * math.pi * 0.5
            add_tube_between(bm_steel, (bag_x, 0.58, 2.19), (bag_x + 0.17 * math.cos(ang), 0.58 + 0.17 * math.sin(ang), 1.98), 0.014, segs=6)
        # Battered cylindrical stitched oxblood-leather heavy bag (`Z = 0.84..2.00`, r = 0.21 m)
        add_lathe(
            bm_bag,
            [(0.06, 0.84), (0.18, 0.90), (0.215, 1.06), (0.21, 1.84), (0.18, 1.98), (0.06, 2.02)],
            segs=16, center=(bag_x, 0.58, 0.0),
        )
        # Wrapped dark athletic tape reinforcement bands around strike zone
        add_cylinder(bm_pad, (bag_x, 0.58, 1.38), 0.218, 0.218, 0.14, segs=16)
        add_cylinder(bm_pad, (bag_x, 0.58, 1.66), 0.218, 0.218, 0.09, segs=16)

    # --- North Wall (`X = +0.55, Y = +0.64`): Battered Echani / Shock-Boxing Sparring Dummy ---
    dx_d, dy_d = 0.55, 0.64
    add_octa_prism(bm_deck, (dx_d, dy_d, 0.16), (0.68, 0.68), 0.32, chamfer=0.28, top_scale=0.86, bevel=0.016)
    add_cylinder(bm_steel, (dx_d, dy_d, 0.56), 0.07, 0.055, 0.52, segs=12)
    add_torus_ring(bm_copper, (dx_d, dy_d, 0.62), 0.072, 0.016, major_segs=12, minor_segs=6)
    # Sculpted leather-wrapped strike torso + wooden Echani wing-chun deflection arms + head target
    add_lathe(bm_bag, [(0.14, 0.82), (0.19, 0.94), (0.21, 1.34), (0.18, 1.48), (0.09, 1.54)], segs=14, center=(dx_d, dy_d, 0.0))
    add_cylinder(bm_pad, (dx_d, dy_d, 1.18), 0.214, 0.214, 0.24, segs=14)
    add_lathe(bm_bag, [(0.08, 1.56), (0.115, 1.66), (0.11, 1.80), (0.06, 1.88)], segs=12, center=(dx_d, dy_d, 0.0))
    # 3 protruding angled hardwood strike arms facing -Y into the training zone
    add_tube_between(bm_wood, (dx_d - 0.14, dy_d - 0.06, 1.34), (dx_d - 0.26, dy_d - 0.44, 1.24), 0.032, segs=8, r1=0.024)
    add_tube_between(bm_wood, (dx_d + 0.14, dy_d - 0.06, 1.30), (dx_d + 0.24, dy_d - 0.44, 1.20), 0.032, segs=8, r1=0.024)
    add_tube_between(bm_wood, (dx_d, dy_d - 0.10, 1.00), (dx_d, dy_d - 0.42, 0.86), 0.034, segs=8, r1=0.026)

    # --- North Wall (`X = +2.65, Y = +1.13, Z = 1.72`): Aurebesh Fight Night Poster & Chalked Bout Board ---
    _add_oriented_box(bm_steel, (2.65, 1.15, 1.72), (2.28, 0.08, 1.38), uv_scale=0.6)
    _add_oriented_box(bm_copper, (2.65, 1.12, 2.40), (2.34, 0.10, 0.05), uv_scale=0.7)
    _add_oriented_box(bm_copper, (2.65, 1.12, 1.04), (2.34, 0.10, 0.05), uv_scale=0.7)
    # Upright front-facing (-Y) board quad (`u=0..1 left-to-right, v=0..1 bottom-to-top`)
    _add_quad(bm_board, (1.56, 1.105, 1.08), (3.74, 1.105, 1.08), (3.74, 1.105, 2.36), (1.56, 1.105, 2.36), 1.0, 1.0)
    # Low equipment bench tucked beneath bout board (`Y = +0.76`)
    _add_oriented_box(bm_wood, (2.65, 0.78, 0.44), (1.64, 0.44, 0.06), uv_scale=0.6)
    for bx in (1.96, 3.34):
        _add_oriented_box(bm_steel, (bx, 0.78, 0.21), (0.08, 0.38, 0.42), uv_scale=0.7)

    # --- West Wall (`X = -4.76..-3.94`): 3951 BBY Grav-Weight Rack, Barbell Bench, Dumbbell Rack & Lockers ---
    # (a) Grav-Weight Squat/Press Rack & Barbell (`X = -4.38, Y = -0.65`)
    for ry in (-1.30, 0.00):
        _add_oriented_box(bm_steel, (-4.66, ry, 1.12), (0.10, 0.10, 2.24), uv_scale=0.6)
        _add_oriented_box(bm_steel, (-4.06, ry, 1.12), (0.10, 0.10, 2.24), uv_scale=0.6)
        _add_oriented_box(bm_steel, (-4.36, ry, 0.05), (0.72, 0.12, 0.10), uv_scale=0.6)
        _add_oriented_box(bm_steel, (-4.36, ry, 2.20), (0.72, 0.10, 0.10), uv_scale=0.6)
        _add_oriented_box(bm_copper, (-4.06, ry, 1.16), (0.14, 0.12, 0.10), uv_scale=0.7)
    _add_oriented_box(bm_steel, (-4.66, -0.65, 2.20), (0.10, 1.38, 0.10), uv_scale=0.6)
    _add_oriented_box(bm_steel, (-4.06, -0.65, 2.20), (0.10, 1.38, 0.10), uv_scale=0.6)
    # Racked industrial grav-barbell (`Z = 1.24`, loaded with 2 pairs of grav-plates & subtle dim amber power rims!)
    add_cylinder(bm_steel, (-4.14, -0.65, 1.24), 0.022, 0.022, 1.98, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    for py_p in (-1.44, -1.53, +0.14, +0.23):
        add_cylinder(bm_deck, (-4.14, py_p, 1.24), 0.21, 0.21, 0.052, segs=14, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_torus_ring(bm_amber, (-4.14, py_p, 1.24), 0.165, 0.010, major_segs=14, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    # Leather-padded workout bench tucked cleanly inside rack (`X = -4.30, Y = -0.65, Z = 0..0.46`)
    _add_oriented_box(bm_steel, (-4.30, -0.65, 0.20), (0.32, 0.96, 0.08), uv_scale=0.6)
    for by in (-1.04, -0.26):
        _add_oriented_box(bm_steel, (-4.30, by, 0.20), (0.36, 0.07, 0.40), uv_scale=0.6)
    add_beveled_box(bm_bag, (-4.30, -0.65, 0.44), (0.34, 1.16, 0.09), bevel=0.02, segs=1)

    # (b) 2-Tier Dumbbell & Bumper-Plate Rack (`X = -4.48, Y = -2.65`)
    for ry in (-3.35, -1.95):
        _add_oriented_box(bm_steel, (-4.48, ry, 0.44), (0.48, 0.08, 0.88), uv_scale=0.6)
    for rz in (0.40, 0.78):
        _add_oriented_box(bm_steel, (-4.48, -2.65, rz), (0.38, 1.44, 0.06), uv_scale=0.6)
        for di in range(5):
            dy_db = -3.16 + di * 0.255
            r_w = 0.068 + 0.008 * di
            add_cylinder(bm_copper, (-4.48, dy_db, rz + 0.08), 0.018, 0.018, 0.26, segs=8, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            add_octa_prism(bm_deck, (-4.60, dy_db, rz + 0.08), (0.06, r_w * 2.0), r_w * 2.0, chamfer=0.28, bevel=0.006)
            add_octa_prism(bm_deck, (-4.36, dy_db, rz + 0.08), (0.06, r_w * 2.0), r_w * 2.0, chamfer=0.28, bevel=0.006)

    # (c) 3-Bay Dented Fighter Equipment Lockers (`X = -4.48, Y = -4.85`, `Z = 0..2.06`)
    _add_oriented_box(bm_steel, (-4.52, -4.85, 1.03), (0.50, 1.98, 2.06), uv_scale=0.55)
    _add_oriented_box(bm_copper, (-4.52, -4.85, 2.08), (0.54, 2.04, 0.06), uv_scale=0.7)
    for ly_l in (-5.48, -4.85, -4.22):
        _add_oriented_box(bm_bulk, (-4.26, ly_l, 1.04), (0.04, 0.58, 1.88), uv_scale=0.6)
        add_louver_vent(bm_steel, bm_deck, (-4.23, ly_l, 1.72), 0.36, 0.24, depth=0.024, n_slats=4, rot_xyz=(0.0, 0.0, math.pi * 0.5))
        _add_oriented_box(bm_copper, (-4.23, ly_l + 0.20, 1.08), (0.04, 0.05, 0.14), uv_scale=0.8)
    # Compact locker bench + rolled cloth wraps (`X = -4.06`, well west of Torv at `-3.50`!)
    _add_oriented_box(bm_wood, (-4.06, -4.85, 0.42), (0.34, 1.68, 0.06), uv_scale=0.6)
    for ly_b in (-5.50, -4.20):
        _add_oriented_box(bm_steel, (-4.06, ly_b, 0.20), (0.30, 0.08, 0.40), uv_scale=0.6)
    add_cylinder(bm_pad, (-4.06, -4.60, 0.50), 0.055, 0.055, 0.24, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.22))
    add_cylinder(bm_bag, (-4.06, -5.05, 0.50), 0.050, 0.050, 0.22, segs=10, rot_xyz=(math.pi * 0.5, 0.0, -0.18))

    # --- South-East Corner (`X = +3.25, Y = -5.88`): Underground Bookmaker Odds Counter & CRT ---
    _add_oriented_box(bm_bulk, (3.25, -5.94, 0.52), (2.10, 0.72, 1.04), uv_scale=0.55)
    _add_oriented_box(bm_copper, (3.25, -5.92, 1.06), (2.18, 0.80, 0.07), uv_scale=0.65)
    # Tilted CRT odds terminal facing +Y into the Lobby
    _add_oriented_box(bm_steel, (3.25, -5.96, 1.38), (0.86, 0.34, 0.56), pitch=-0.20, uv_scale=0.65)
    _add_quad(bm_screen, (3.62, -5.77, 1.15), (2.88, -5.77, 1.15), (2.88, -5.86, 1.60), (3.62, -5.86, 1.60), 1.0, 1.0)

    # =========================================================================
    # SECTION C: WIDE ARMORED EAST ARCHWAY & CONNECTOR PASSAGE
    #   Local X in [+4.80..+5.35], Y in [-2.70..+0.50], Z in [0.00..3.20]
    # =========================================================================
    # Seamless Z = 0.000 bridge floor stitching Gym East edge (+4.80) straight to Octagon Canvas (+5.35)!
    _add_quad(
        bm_deck,
        (ARCH_X_LOBBY, ARCH_Y0, 0.0), (OCT_CX - A_MAT, ARCH_Y0, 0.0),
        (OCT_CX - A_MAT, ARCH_Y1, 0.0), (ARCH_X_LOBBY, ARCH_Y1, 0.0),
        u_max=0.6, v_max=1.6,
    )
    # Side step-risers down to Chamber 2 outer deck (`Z_DECK_OUT = -0.16`)
    _add_quad(bm_deck, (ARCH_X_ARENA, ARCH_Y0, Z_DECK_OUT), (OCT_CX - A_MAT, ARCH_Y0, Z_DECK_OUT), (OCT_CX - A_MAT, ARCH_Y0, 0.0), (ARCH_X_ARENA, ARCH_Y0, 0.0), 0.5, 0.2)
    _add_quad(bm_deck, (OCT_CX - A_MAT, ARCH_Y1, Z_DECK_OUT), (ARCH_X_ARENA, ARCH_Y1, Z_DECK_OUT), (ARCH_X_ARENA, ARCH_Y1, 0.0), (OCT_CX - A_MAT, ARCH_Y1, 0.0), 0.5, 0.2)

    # Heavy chamfered armored archway jambs flanking Y = -2.70 and Y = +0.50 (spanning X = +4.72..+5.48!)
    for sy in (-1.0, 1.0):
        jy = ARCH_Y_CTR + sy * (ARCH_HALF_W + 0.14)
        _add_oriented_box(bm_steel, (5.10, jy, 1.66), (0.76, 0.28, 3.32), uv_scale=0.55)
        _add_oriented_box(bm_copper, (5.10, jy - sy * 0.13, 0.18), (0.82, 0.06, 0.36), uv_scale=0.7)
        _add_oriented_box(bm_copper, (5.10, jy - sy * 0.13, 3.16), (0.82, 0.06, 0.18), uv_scale=0.7)
        # Subtle warm amber vertical threshold markers on both Lobby (-X) & Arena (+X) jambs
        _add_oriented_box(bm_amber, (4.71, jy - sy * 0.04, 1.64), (0.024, 0.05, 1.72), uv_scale=1.0)
        _add_oriented_box(bm_amber, (5.49, jy - sy * 0.04, 1.64), (0.024, 0.05, 1.72), uv_scale=1.0)

    # Armored overhead archway lintel beam (`Z = 3.20..3.82`, `X = +4.72..+5.48`)
    _add_oriented_box(bm_steel, (5.10, ARCH_Y_CTR, 3.50), (0.78, ARCH_HALF_W * 2.0 + 0.56, 0.60), uv_scale=0.55)
    _add_oriented_box(bm_copper, (5.10, ARCH_Y_CTR, 3.22), (0.82, ARCH_HALF_W * 2.0 + 0.44, 0.06), uv_scale=0.7)
    # Recessed warm threshold strip light under archway soffit
    _add_oriented_box(bm_light, (5.10, ARCH_Y_CTR, 3.185), (0.28, 1.96, 0.03), uv_scale=1.0)

    # Backlit Canon Aurebesh "PIT ARENA" header sign on BOTH Lobby (-X) & Octagon (+X) faces!
    _add_oriented_box(bm_steel, (4.69, ARCH_Y_CTR, 3.52), (0.08, 2.24, 0.50), uv_scale=0.6)
    _add_quad(bm_archsg, (4.645, ARCH_Y_CTR + 1.04, 3.31), (4.645, ARCH_Y_CTR - 1.04, 3.31), (4.645, ARCH_Y_CTR - 1.04, 3.73), (4.645, ARCH_Y_CTR + 1.04, 3.73), 1.0, 1.0)
    _add_oriented_box(bm_steel, (5.51, ARCH_Y_CTR, 3.52), (0.08, 2.24, 0.50), uv_scale=0.6)
    _add_quad(bm_archsg, (5.555, ARCH_Y_CTR - 1.04, 3.31), (5.555, ARCH_Y_CTR + 1.04, 3.31), (5.555, ARCH_Y_CTR + 1.04, 3.73), (5.555, ARCH_Y_CTR - 1.04, 3.73), 1.0, 1.0)

    # =========================================================================
    # SECTION D: CHAMBER 2 -- ENLARGED ~10.0 m UFC-SIZED OCTAGON ARENA
    #   Centered at Local (+10.40, -1.10, 0.00), West Gate at X = +5.40!
    # =========================================================================
    v_cage = oct_verts(A_CAGE, OCT_CX, OCT_CY)
    v_mat = oct_verts(A_MAT, OCT_CX, OCT_CY)
    v_ch = clipped_chamber_verts(A_CHAMBER, OCT_CX, OCT_CY, min_x=ARCH_X_ARENA)
    v_balc = clipped_chamber_verts(5.82, OCT_CX, OCT_CY, min_x=ARCH_X_ARENA + 0.30)

    # 1. Single-Surface Zero-Z-Fighting Octagonal Fight Canvas (`Z = 0.000 m`)
    uv_c = bm_canvas.loops.layers.uv.verify()
    c_vert = bm_canvas.verts.new((OCT_CX, OCT_CY, 0.0))
    mat_ring = [bm_canvas.verts.new((x, y, 0.0)) for x, y in v_mat]
    for k in range(8):
        kn = (k + 1) % 8
        f = bm_canvas.faces.new((c_vert, mat_ring[k], mat_ring[kn]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_c].uv = (0.5 + (co.x - OCT_CX) / CANVAS_SPAN, 0.5 + (co.y - OCT_CY) / CANVAS_SPAN)

    # 2. Stepped-Down Outer Spectator Deck (`Z = -0.16 m`, ZERO overlap with Z=0.000!)
    for k in range(8):
        kn = (k + 1) % 8
        mx0, my0 = v_mat[k]
        mx1, my1 = v_mat[kn]
        cx0, cy0 = v_ch[k]
        cx1, cy1 = v_ch[kn]
        edge_len = math.hypot(mx1 - mx0, my1 - my0)
        _add_quad(bm_deck, (mx0, my0, Z_DECK_OUT), (mx1, my1, Z_DECK_OUT), (mx1, my1, 0.0), (mx0, my0, 0.0), edge_len * 0.5, 0.25)
        _add_quad(bm_deck, (mx0, my0, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT), (cx1, cy1, Z_DECK_OUT), (mx1, my1, Z_DECK_OUT), 1.6, edge_len * 0.45)

    # 3. 8 Heavy Octagonal Steel Corner Posts + Padded Shock-Boxing Bolsters
    for k in range(8):
        px, py = v_cage[k]
        ang = math.radians(22.5 + k * 45.0)
        ca, sa = math.cos(ang), math.sin(ang)
        _add_oriented_box(bm_steel, (px + ca * 0.08, py + sa * 0.08, 1.58), (0.24, 0.24, 3.48), yaw=ang, uv_scale=0.55)
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 0.12), (0.34, 0.34, 0.30), yaw=ang, uv_scale=0.7)
        _add_oriented_box(bm_copper, (px + ca * 0.08, py + sa * 0.08, 3.24), (0.32, 0.32, 0.16), yaw=ang, uv_scale=0.7)
        _add_oriented_box(bm_amber, (px - ca * 0.04, py - sa * 0.04, 3.24), (0.05, 0.18, 0.09), yaw=ang, uv_scale=1.0)
        _add_oriented_box(bm_pad, (px - ca * 0.07, py - sa * 0.07, 1.68), (0.12, 0.22, 2.48), yaw=ang, uv_scale=0.6)

    # 4. 7 Full 3D Welded-Iron Cage Match Fence Walls + Wide Open West Fighter Gate (`k = 3`, X = +5.40!)
    def build_cage_span(
        ax: float, ay: float, bx: float, by: float,
        out_nx: float, out_ny: float, n_vbars: int, n_xbays: int,
    ) -> None:
        dx, dy = bx - ax, by - ay
        span_len = math.hypot(dx, dy)
        if span_len < 0.18:
            return
        mx, my = 0.5 * (ax + bx), 0.5 * (ay + by)
        yaw = math.atan2(dy, dx)
        wn = (out_nx, out_ny, 0.0)
        _add_oriented_box(bm_deck, (mx + out_nx * 0.04, my + out_ny * 0.04, 0.13), (span_len, 0.14, 0.58), yaw=yaw, uv_scale=0.5)
        _add_oriented_box(bm_copper, (mx + out_nx * 0.035, my + out_ny * 0.035, 0.45), (span_len, 0.12, 0.07), yaw=yaw, uv_scale=0.6)
        for rz, rh in ((1.12, 0.060), (1.80, 0.070), (2.48, 0.060), (3.12, 0.11)):
            _add_oriented_box(bm_steel, (mx + out_nx * 0.035, my + out_ny * 0.035, rz), (span_len, 0.085, rh), yaw=yaw, uv_scale=0.6)
        for vi in range(1, n_vbars + 1):
            t = vi / (n_vbars + 1)
            _add_oriented_box(bm_steel, (ax + dx * t + out_nx * 0.035, ay + dy * t + out_ny * 0.035, 1.78), (0.056, 0.052, 2.60), yaw=yaw, uv_scale=0.7, omit_caps=True)
        for bi in range(n_xbays):
            t0, t1 = bi / n_xbays, (bi + 1) / n_xbays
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

        if k == 3:
            # WEST CAGE WALL (`X = +5.40`, `y0 = +0.971 -> y1 = -3.171`):
            # Wide 3.00 m open Fighter Entry Gate (`Y in [-2.60..+0.40]`) framed directly by the East Archway!
            build_cage_span(x0, y0 - 0.12, x0, OCT_CY + GATE_HALF_W + 0.08, wnx, wny, n_vbars=1, n_xbays=1)
            build_cage_span(x1, OCT_CY - GATE_HALF_W - 0.08, x1, y1 + 0.12, wnx, wny, n_vbars=1, n_xbays=1)
        else:
            dx, dy = x1 - x0, y1 - y0
            L = math.hypot(dx, dy)
            ux, uy = dx / L, dy / L
            build_cage_span(x0 + ux * 0.12, y0 + uy * 0.12, x1 - ux * 0.12, y1 - uy * 0.12, wnx, wny, n_vbars=8, n_xbays=2)

    # 5. 100% Enclosed Clipped-Octagonal Chamber Bulkheads + Balcony + 4 Tilted CRT Viewscreens
    for k in range(8):
        kn = (k + 1) % 8
        cx0, cy0 = v_ch[k]
        cx1, cy1 = v_ch[kn]
        wall_len = math.hypot(cx1 - cx0, cy1 - cy0)
        yaw = math.atan2(cy1 - cy0, cx1 - cx0)
        # Inward unit normal of CCW edge `(cx0,cy0) -> (cx1,cy1)` is `(-(cy1-cy0)/L, +(cx1-cx0)/L)`
        in_nx = -(cy1 - cy0) / max(wall_len, 1e-4)
        in_ny = +(cx1 - cx0) / max(wall_len, 1e-4)
        mx, my = 0.5 * (cx0 + cx1), 0.5 * (cy0 + cy1)

        if k == 3:
            # WEST SHARED PARTITION WALL (`X = ARCH_X_ARENA = +4.96`, `cy0 = +2.492 -> cy1 = -4.692`):
            # Split cleanly around East Archway (`Y in [ARCH_Y0..ARCH_Y1] = [-2.70..+0.50], Z in [0..3.20]`)!
            _add_quad(bm_bulk, (ARCH_X_ARENA, cy1, Z_DECK_OUT), (ARCH_X_ARENA, ARCH_Y0, Z_DECK_OUT), (ARCH_X_ARENA, ARCH_Y0, Z_CEIL), (ARCH_X_ARENA, cy1, Z_CEIL), (ARCH_Y0 - cy1) * 0.38, (Z_CEIL - Z_DECK_OUT) * 0.38)
            _add_quad(bm_bulk, (ARCH_X_ARENA, ARCH_Y1, Z_DECK_OUT), (ARCH_X_ARENA, cy0, Z_DECK_OUT), (ARCH_X_ARENA, cy0, Z_CEIL), (ARCH_X_ARENA, ARCH_Y1, Z_CEIL), (cy0 - ARCH_Y1) * 0.38, (Z_CEIL - Z_DECK_OUT) * 0.38)
            _add_quad(bm_bulk, (ARCH_X_ARENA, ARCH_Y0, ARCH_TOP_Z), (ARCH_X_ARENA, ARCH_Y1, ARCH_TOP_Z), (ARCH_X_ARENA, ARCH_Y1, Z_CEIL), (ARCH_X_ARENA, ARCH_Y0, Z_CEIL), (ARCH_Y1 - ARCH_Y0) * 0.38, (Z_CEIL - ARCH_TOP_Z) * 0.38)
            # Exterior West backing where Chamber 2 rises above Chamber 1 (`Z = 4.80..5.40` & `Y = +1.20..+2.64`)
            _add_quad(bm_deck, (ARCH_X_LOBBY, cy0 + 0.14, GYM_CEIL_Z), (ARCH_X_LOBBY, cy1 - 0.14, GYM_CEIL_Z), (ARCH_X_LOBBY, cy1 - 0.14, Z_CEIL), (ARCH_X_LOBBY, cy0 + 0.14, Z_CEIL), 2.8, 0.5)
            _add_quad(bm_deck, (ARCH_X_LOBBY, cy0 + 0.14, Z_DECK_OUT), (ARCH_X_LOBBY, GYM_Y1, Z_DECK_OUT), (ARCH_X_LOBBY, GYM_Y1, GYM_CEIL_Z), (ARCH_X_LOBBY, cy0 + 0.14, GYM_CEIL_Z), 1.0, 2.0)
            # Top wall-thickness rim cap along West partition (`Z = Z_CEIL`, facing +Z)
            _add_quad(bm_deck, (ARCH_X_LOBBY, cy1 - 0.14, Z_CEIL), (ARCH_X_ARENA, cy1, Z_CEIL), (ARCH_X_ARENA, cy0, Z_CEIL), (ARCH_X_LOBBY, cy0 + 0.14, Z_CEIL), 0.2, 2.8)
        else:
            _add_quad(bm_bulk, (cx1, cy1, Z_DECK_OUT), (cx0, cy0, Z_DECK_OUT), (cx0, cy0, Z_CEIL), (cx1, cy1, Z_CEIL), wall_len * 0.38, (Z_CEIL - Z_DECK_OUT) * 0.38)
            # Outward-facing watertight exterior shell wall (14 cm outside inner bulkhead -> 0 exterior red backfaces!)
            ex0, ey0 = cx0 - in_nx * 0.14, cy0 - in_ny * 0.14
            ex1, ey1 = cx1 - in_nx * 0.14, cy1 - in_ny * 0.14
            _add_quad(bm_deck, (ex0, ey0, Z_DECK_OUT - 0.02), (ex1, ey1, Z_DECK_OUT - 0.02), (ex1, ey1, Z_CEIL), (ex0, ey0, Z_CEIL), wall_len * 0.38, (Z_CEIL - Z_DECK_OUT) * 0.38)
            # Top wall-thickness rim cap (`Z = Z_CEIL`, facing +Z so cutaway QA shows 0 red cavity slivers!)
            _add_quad(bm_deck, (cx0, cy0, Z_CEIL), (ex0, ey0, Z_CEIL), (ex1, ey1, Z_CEIL), (cx1, cy1, Z_CEIL), 0.2, wall_len * 0.38)
            _add_oriented_box(bm_copper, (mx + in_nx * 0.07, my + in_ny * 0.07, 0.92), (wall_len - 0.42, 0.14, 0.16), yaw=yaw, uv_scale=0.5)
            _add_oriented_box(bm_steel, (mx + in_nx * 0.07, my + in_ny * 0.07, 0.14), (wall_len - 0.48, 0.12, 0.26), yaw=yaw, uv_scale=0.5)

        # Corner structural rib buttress pilaster at vertex `k`
        ang_k = math.atan2(cy0 - OCT_CY, cx0 - OCT_CX)
        ca, sa = math.cos(ang_k), math.sin(ang_k)
        _add_oriented_box(bm_steel, (cx0 - ca * 0.18, cy0 - sa * 0.18, 2.62), (0.38, 0.38, 5.56), yaw=ang_k, uv_scale=0.45)
        _add_oriented_box(bm_copper, (cx0 - ca * 0.21, cy0 - sa * 0.21, 2.62), (0.44, 0.44, 0.24), yaw=ang_k, uv_scale=0.6)

        # Elevated Spectator Balcony Deck + Guardrail on the 5 Eastern/N/S walls (`k in (0, 1, 5, 6, 7)`)
        if k in (0, 1, 5, 6, 7):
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
                _add_oriented_box(bm_steel, (bx0 + (bx1 - bx0) * st - in_nx * 0.04, by0 + (by1 - by0) * st - in_ny * 0.04, 3.11), (0.055, 0.055, 0.86), yaw=yaw, uv_scale=0.7, omit_caps=True)

        # 4 Tilted Overhead Amber CRT Viewscreens on diagonal walls (NE=0, NW=2, SW=4, SE=6)
        if k in (0, 2, 4, 6):
            bx0, by0 = v_balc[k]
            bx1, by1 = v_balc[kn]
            bmx, bmy = 0.5 * (bx0 + bx1), 0.5 * (by0 + by1)
            sx_c, sy_c, sz_c = bmx + in_nx * 0.14, bmy + in_ny * 0.14, 4.14
            s_len = math.hypot(bx1 - bx0, by1 - by0)
            r_vec = Vector((-(bx1 - bx0) / s_len, -(by1 - by0) / s_len, 0.0))
            in_vec = Vector((in_nx, in_ny, 0.0))
            tilt = 0.24
            fwd_vec = (in_vec * math.cos(tilt) + Vector((0.0, 0.0, -math.sin(tilt)))).normalized()
            up_vec = fwd_vec.cross(r_vec).normalized()
            hw_s, hh_s = 1.04, 0.56
            ctr_s = Vector((sx_c, sy_c, sz_c))
            back_c = ctr_s - fwd_vec * 0.09
            _add_oriented_box(bm_steel, (back_c.x, back_c.y, back_c.z), (hw_s * 2.0 + 0.18, 0.14, hh_s * 2.0 + 0.18), yaw=yaw, pitch=-tilt, uv_scale=0.6)
            _add_quad(
                bm_screen,
                tuple(ctr_s - r_vec * hw_s - up_vec * hh_s),
                tuple(ctr_s + r_vec * hw_s - up_vec * hh_s),
                tuple(ctr_s + r_vec * hw_s + up_vec * hh_s),
                tuple(ctr_s - r_vec * hw_s + up_vec * hh_s),
                1.0, 1.0,
            )

    # 6. Low-Slung Octagonal Overhead Spotlight Truss + Central Work-Lamp Rig + Solid Enclosed Ceiling
    v_truss = oct_verts(4.35, OCT_CX, OCT_CY)
    for k in range(8):
        kn = (k + 1) % 8
        tx0, ty0 = v_truss[k]
        tx1, ty1 = v_truss[kn]
        t_len = math.hypot(tx1 - tx0, ty1 - ty0)
        tmx, tmy = 0.5 * (tx0 + tx1), 0.5 * (ty0 + ty1)
        tyaw = math.atan2(ty1 - ty0, tx1 - tx0)
        _add_oriented_box(bm_steel, (tmx, tmy, 4.58), (t_len + 0.14, 0.28, 0.24), yaw=tyaw, uv_scale=0.55)
        if k in (0, 2, 4, 6, 7):
            _add_oriented_box(bm_steel, (tmx, tmy, 4.41), (t_len * 0.58, 0.24, 0.10), yaw=tyaw, uv_scale=0.6)
            _add_oriented_box(bm_light, (tmx, tmy, 4.36), (t_len * 0.50, 0.16, 0.035), yaw=tyaw, uv_scale=1.0)
        _add_bar_between(bm_steel, (tx0, ty0, 4.68), (tx0, ty0, Z_CEIL), 0.09, 0.09, (0.0, 0.0, 1.0))

    v_hub = oct_verts(1.75, OCT_CX, OCT_CY)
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

    # Solid enclosed watertight clipped-octagonal ceiling slab (`Z = 5.40..5.54 m`, in `ring_ceilings`!)
    v_ceil = clipped_chamber_verts(A_CHAMBER + 0.16, OCT_CX, OCT_CY, min_x=ARCH_X_LOBBY)
    uv_cl = bm_ceil.loops.layers.uv.verify()
    ceil_ctr_bot = bm_ceil.verts.new((OCT_CX, OCT_CY, Z_CEIL))
    ceil_ring_bot = [bm_ceil.verts.new((x, y, Z_CEIL)) for x, y in v_ceil]
    ceil_ctr_top = bm_ceil.verts.new((OCT_CX, OCT_CY, Z_CEIL + 0.14))
    ceil_ring_top = [bm_ceil.verts.new((x, y, Z_CEIL + 0.14)) for x, y in v_ceil]
    for k in range(8):
        kn = (k + 1) % 8
        f_bot = bm_ceil.faces.new((ceil_ctr_bot, ceil_ring_bot[kn], ceil_ring_bot[k]))
        for lp in f_bot.loops:
            co = lp.vert.co
            lp[uv_cl].uv = (-(co.x - OCT_CX) * 0.24, (co.y - OCT_CY) * 0.24)
        f_top = bm_ceil.faces.new((ceil_ctr_top, ceil_ring_top[k], ceil_ring_top[kn]))
        for lp in f_top.loops:
            co = lp.vert.co
            lp[uv_cl].uv = ((co.x - OCT_CX) * 0.24, (co.y - OCT_CY) * 0.24)

    # Solid downward-facing underside floor cap beneath Chamber 2 (`Z = -0.18 m`, 0 bottom backfaces!)
    uv_dk = bm_deck.loops.layers.uv.verify()
    bot_ctr = bm_deck.verts.new((OCT_CX, OCT_CY, Z_DECK_OUT - 0.02))
    bot_ring = [bm_deck.verts.new((x, y, Z_DECK_OUT - 0.02)) for x, y in v_ceil]
    for k in range(8):
        kn = (k + 1) % 8
        fb = bm_deck.faces.new((bot_ctr, bot_ring[kn], bot_ring[k]))
        for lp in fb.loops:
            co = lp.vert.co
            lp[uv_dk].uv = (-(co.x - OCT_CX) * 0.24, (co.y - OCT_CY) * 0.24)

    objs = [
        _make_clean_obj("ring_oct_canvas", bm_canvas, mats["canvas"], smooth=False),
        _make_clean_obj("ring_gym_floor", bm_gymflr, mats["gym_floor"], smooth=False),
        _make_clean_obj("ring_cage_steel", bm_steel, mats["cage_steel"], smooth=False),
        _make_clean_obj("ring_copper_trim", bm_copper, mats["copper"], smooth=False),
        _make_clean_obj("ring_bulkheads", bm_bulk, mats["bulkhead"], smooth=False),
        _make_clean_obj("ring_outer_deck", bm_deck, mats["dark_deck"], smooth=False),
        _make_clean_obj("ring_ceilings", bm_ceil, mats["dark_deck"], smooth=False),
        _make_clean_obj("ring_pad_bolsters", bm_pad, mats["pad_bolster"], smooth=False),
        _make_clean_obj("ring_gym_leather", bm_bag, mats["bag_leather"], smooth=True),
        _make_clean_obj("ring_gym_wood", bm_wood, mats["gym_wood"], smooth=False),
        _make_clean_obj("ring_arena_lights", bm_light, mats["arena_light"], smooth=False),
        _make_clean_obj("ring_amber_accents", bm_amber, mats["amber_glow"], smooth=False),
        _make_clean_obj("ring_viewscreens", bm_screen, mats["viewscreen"], smooth=False),
        _make_clean_obj("ring_arch_sign", bm_archsg, mats["arch_sign"], smooth=False),
        _make_clean_obj("ring_gym_board", bm_board, mats["gym_board"], smooth=False),
    ]
    return [o for o in objs if o is not None]


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build 207tel 2-Chamber Underground Fight Dojo GLB.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"))
    args = ap.parse_args(argv)

    out_glb = args.pack_dir / "models" / "pr_tel_ring_room.glb"
    clear_scene()
    with tempfile.TemporaryDirectory(prefix="pr_tel_dojo_") as td:
        mats = _build_materials(Path(td))
        objs = build_telos_cage_arena(mats)
        # CRITICAL: target_min_z=None keeps BOTH Lobby/Gym & Octagon floors locked at exact Z=0.000 m!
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
