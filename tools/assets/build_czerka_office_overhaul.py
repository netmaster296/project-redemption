#!/usr/bin/env python3
"""
Project Redemption — `209tel` (Czerka Offices on Citadel Station, Telos IV) Complete Environmental Overhaul
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`, 0% inverted UVs, 0 red backfaces)

Art Direction (3951 BBY Brand-New Post-War Citadel Station Reconstruction):
  - Citadel Station is BRAND NEW! Zero derelict rust/decay (save heavy wear for Peragus).
  - Main Czerka Office Wing (`209teld`): Sterile, freshly built, soul-crushing corporate-hell cubicle farm
    wrapping all 24 existing workstations with crisp acoustic fabric dividers, brushed aluminum rails,
    frosted glass transoms, harsh cool-white fluorescent task & overhead lighting, bureaucracy clutter,
    NE filing/copy/caf station, and bleak Czerka quota plaques!
  - Jana Lorso's Executive Office (`209telv` west) + Tuned Bowing Statues (`plc_statue1`):
    MAGNIFICENT gleaming brand-new corporate oligarch excess! Rich polished walnut/ebony paneling,
    Nero Marquina dark marble, 6 incredibly ornate carved 24k gold framed Star Wars oil paintings
    with museum picture lights, backlit trophy credenza loaded with Brushed Gold & Mirror Platinum
    Czerka performance awards, 3 crystal glass museum vitrines (gilded Mandalorian war-mask, Rakatan
    obsidian hyper-prism, Corellian holo-crystal cluster), 2 exotic foreign sculptures (carved Imperial
    Jade bust & Lapis/gold Naboo amphora), plush dark-crimson/gold carpet runner, and museum-grade
    patinated dark-bronze & gold-leaf sculpted bowing tribute statues!
  - Czerka Mainframe Room (`209telw`): Brand-new 3951 BBY high-end Star Wars Data Center — keeping
    ALL existing ceiling-mounted cables (`mFrame89`, `mFrame21`, `mFrame98`, `mFrame12`) intact while
    adding obsidian/durasteel blade server monolith racks, glowing cryo-cooling columns, heavy braided
    overhead cable bundles & ladder trays tying into the existing ceiling cables, walkable floor cable
    raceways, and 3D recessed multi-screen Star Wars telemetry arrays replacing all 37 blurry flat quads!

Outputs:
  1. pack/models/pr_cz_bowing_statue.glb          (`[models] plc_statue1`)
  2. pack/models/pr_cz_cubicle_farm.glb           (`[[room_replacements]]` in `209teld`)
  3. pack/models/pr_cz_lorso_office.glb           (`[[room_replacements]]` in `209telv`)
  4. pack/models/pr_cz_mainframe_datacenter.glb   (`[[room_replacements]]` in `209telw`)
  5. Optional TOML snippet (`--emit-toml PATH`) with verified GLB-local `colliders`!

Usage:
  blender -b -t 4 --python tools/assets/build_czerka_office_overhaul.py -- --pack-dir pack [--only stem1,stem2] [--emit-toml path]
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
    add_cushion_box,
    add_cylinder,
    add_lathe,
    add_louver_vent,
    add_octa_prism,
    add_swept_polyline,
    add_tapered_box,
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

# ==============================================================================
# 1. VERIFIED `209tel` SPATIAL GROUND TRUTH (Extracted from 209tel.lyt / .git / .mdl)
# ==============================================================================

LYT_ROOMS = {
    "209teld": (7.13991, -80.6540, 0.0),
    "209telv": (-19.9891, -22.7752, 0.0),
    "209telw": (-20.2203, -49.3863, 0.0),
}

ANCHOR_CUBICLE = (7.50, -45.50, 0.0)       # Inside 209teld
ANCHOR_LORSO = (-12.00, -28.75, 0.0)       # Inside 209telv west (Jana Lorso's Office)
ANCHOR_MAINFRAME = (-10.10, -46.20, 0.0)   # Inside 209telw (Czerka Mainframe)

# All doors & archway hooks in 209tel (name, x, y)
DOORS_209TEL = [
    ("Door_19", 17.507, -20.143),
    ("Door_23", -10.349, -37.585),
    ("Door_20", 6.499, -28.894),
    ("Door_22", 6.511, -37.632),
    ("Door_21", 16.704, -37.626),
]

# All NPCs + coordinator-reserved quest placeables (name, x, y, min_clear_radius)
NPCS_AND_RESERVED_209TEL = [
    ("203_b4d4", 17.449, -26.056, 1.2),
    ("203_Lorso", -14.396, -28.638, 1.2),
    ("203_t1n1", -11.026, -51.196, 1.1),
    ("czerka_employee_s", 7.113, -52.792, 1.1),
    ("203_merc1", 19.774, -48.501, 1.0),
    ("203_merc2", 19.087, -41.371, 1.0),
    ("203_merc3", 13.099, -40.415, 0.50),  # Stands right in front of vanilla Row E0 desks!
    ("czerka_employee_n", 7.782, -39.818, 0.85),
    ("dead_duck_1", -7.677, -35.638, 1.1),
    ("dead_duck_2", -13.329, -35.651, 1.1),
    ("DrdAstro", 23.064, -43.200, 1.2),
    ("pr_ond_relay_reserved", 5.80, -21.55, 1.5),
    ("203_mainframe_interact", -10.209, -52.101, 0.70),
    ("Lorso_Desk", -13.819, -28.747, 1.2),
    ("Lorso_Statue_S", -16.194, -30.139, 0.90),
    ("Lorso_Statue_N", -16.194, -27.422, 0.90),
    ("Lorso_Falt_PH", -13.892, -26.301, 0.80),
]

WAYPOINTS_209TEL = [
    ("FROM_201TEL_CZEM1", -10.939, -27.835),
    ("WP_DRDCZE1", -11.744, -31.422),
    ("wp_czerkamainframe", -10.083, -52.479),
    ("wp_chanozerka", -12.747, -31.967),
    ("wp_rodkill_sp", -11.816, -27.711),
    ("wp_devkill_sp", -11.931, -30.026),
    ("wp_merclead_sp", -11.154, -27.297),
    ("wp_mercbg1_sp", -10.655, -29.377),
    ("wp_mercbg2_sp", -14.917, -32.194),
    ("WP_czerka_employee_03", 2.365, -53.153),
    ("WP_czerka_employee_04", 11.907, -53.048),
    ("WP_czerka_employee_02", 6.680, -40.593),
    ("WP_czerka_employee_06", 16.643, -39.857),
    ("WP_czerka_employee_05", 17.802, -48.871),
    ("WP_tiny_attack_1", -10.563, -36.159),
    ("WP_player1", -8.304, -51.323),
    ("WP_player2", -6.794, -49.850),
    ("WP_player3", -6.873, -52.858),
    ("mn_mainframe", -10.070, -46.296),
]

# Exact 24 existing PLC_exDesk positions in 209teld (all bearing = 180 deg, open knee bay -Y, privacy front +Y)
EXDESK_ROWS_WEST = [
    [(-0.179, -41.674), (2.468, -41.699), (5.263, -41.684)],
    [(-0.197, -44.181), (2.451, -44.206), (5.245, -44.190)],
    [(-0.254, -46.764), (2.393, -46.790), (5.188, -46.774)],
    [(-0.173, -49.620), (2.474, -49.646), (5.269, -49.630)],
]
EXDESK_ROWS_EAST = [
    [(9.253, -41.737), (11.900, -41.762), (14.695, -41.746)],
    [(9.192, -44.160), (11.840, -44.185), (14.634, -44.170)],
    [(9.182, -46.824), (11.829, -46.849), (14.624, -46.834)],
    [(9.285, -49.680), (11.932, -49.705), (14.727, -49.690)],
]

# ONLY the 37 flat blurry monitor quads in 209telw (`TEL_Mon1` + `TEL_Mon2`).
# ALL ceiling cables & server monolith structures (`mFrame89`, `mFrame21`, `mFrame98`, `mFrame12`, etc.) STAY 100% INTACT!
MAINFRAME_HIDE_NODES = [
    "mFrame13", "mFrame28", "mFrame52", "mFrame67",
    "mFrame123", "mFrame134", "mFrame138", "mFrame149",
    "mFrame09", "mFrame10", "mFrame11", "mFrame05", "mFrame06", "mFrame07",
    "mFrame41", "mFrame42", "mFrame44", "mFrame45", "mFrame47", "mFrame48",
    "mFrame94", "mFrame104", "mFrame84", "mFrame82",
    "mFrame116", "mFrame118", "mFrame119", "mFrame127", "mFrame129", "mFrame130",
    "mFrame139", "mFrame140", "mFrame142", "mFrame150", "mFrame151", "mFrame153",
    "Object16",
]


def _dist_point_to_obb(px: float, py: float, cx: float, cy: float, hx: float, hy: float, yaw_deg: float) -> float:
    ang = math.radians(-yaw_deg)
    dx, dy = px - cx, py - cy
    lx = dx * math.cos(ang) - dy * math.sin(ang)
    ly = dx * math.sin(ang) + dy * math.cos(ang)
    qx = max(abs(lx) - hx, 0.0)
    qy = max(abs(ly) - hy, 0.0)
    return math.hypot(qx, qy)


def assert_colliders_clear(
    label: str,
    world_anchor: tuple[float, float, float],
    colliders: list[list[float]],
    min_door_dist: float = 2.2,
    min_wp_dist: float = 0.55,
) -> None:
    """Mathematically verifies EVERY collider OBB clears all doors, NPCs, waypoints & reserved zones."""
    ax, ay, _ = world_anchor
    for idx, (cx, cy, hx, hy, yaw_deg, z0, z1) in enumerate(colliders):
        wx, wy = ax + cx, ay + cy
        for dname, dx, dy in DOORS_209TEL:
            d = _dist_point_to_obb(dx, dy, wx, wy, hx, hy, yaw_deg)
            assert d >= min_door_dist, (
                f"[{label}] Collider #{idx} at world ({wx:.2f},{wy:.2f}) too close to {dname} ({dx:.2f},{dy:.2f}): {d:.2f}m < {min_door_dist:.2f}m"
            )
        for nname, nx, ny, min_r in NPCS_AND_RESERVED_209TEL:
            d = _dist_point_to_obb(nx, ny, wx, wy, hx, hy, yaw_deg)
            assert d >= min_r, (
                f"[{label}] Collider #{idx} at world ({wx:.2f},{wy:.2f}) overlaps {nname} ({nx:.2f},{ny:.2f}): {d:.2f}m < {min_r:.2f}m"
            )
        for wname, wpx, wpy in WAYPOINTS_209TEL:
            d = _dist_point_to_obb(wpx, wpy, wx, wy, hx, hy, yaw_deg)
            assert d >= min_wp_dist, (
                f"[{label}] Collider #{idx} at world ({wx:.2f},{wy:.2f}) blocks waypoint {wname} ({wpx:.2f},{wpy:.2f}): {d:.2f}m < {min_wp_dist:.2f}m"
            )
    print(f"  [CLEARANCE PASS] {label}: {len(colliders)} colliders verified clear of all doors (>= {min_door_dist}m), NPCs, waypoints & reserved zones.")


# ==============================================================================
# 2. UV-VERIFIED GEOMETRY HELPERS (0% Inverted UVs, 0 Red Backfaces!)
# ==============================================================================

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
    # Remove any zero-area sliver/degenerate triangles from tight lathe/cone tips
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


def add_carpet_rug(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width_x: float,
    depth_y: float,
    thick_z: float = 0.014,
) -> None:
    """Adds a low-profile woven palace carpet rug with exact 1:1 [0..1] planar top UVs so the
    antique-gold Aurebesh perimeter border frames the ENTIRE rug cleanly (zero checkerboard tiling!)."""
    cx, cy, cz = center
    hx, hy, hz = width_x * 0.5, depth_y * 0.5, thick_z * 0.5
    uv_layer = bm.loops.layers.uv.verify()
    b0 = bm.verts.new((cx - hx, cy - hy, cz - hz))
    b1 = bm.verts.new((cx + hx, cy - hy, cz - hz))
    b2 = bm.verts.new((cx + hx, cy + hy, cz - hz))
    b3 = bm.verts.new((cx - hx, cy + hy, cz - hz))
    t0 = bm.verts.new((cx - hx, cy - hy, cz + hz))
    t1 = bm.verts.new((cx + hx, cy - hy, cz + hz))
    t2 = bm.verts.new((cx + hx, cy + hy, cz + hz))
    t3 = bm.verts.new((cx - hx, cy + hy, cz + hz))
    # Top face (+Z) with exact [0..1] UVs (positive area!)
    ft = bm.faces.new((t0, t1, t2, t3))
    for lp, uv in zip(ft.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
        lp[uv_layer].uv = uv
    # Side hem bevel faces mapped to deep crimson edge band
    for quad in ((b0, b1, t1, t0), (b1, b2, t2, t1), (b2, b3, t3, t2), (b3, b0, t0, t3)):
        f = bm.faces.new(quad)
        for lp, uv in zip(f.loops, ((0.0, 0.0), (0.03, 0.0), (0.03, 0.03), (0.0, 0.03))):
            lp[uv_layer].uv = uv


def _merge_bm(parent: bmesh.types.BMesh, sub: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_cz_merge")
    sub.to_mesh(tmp)
    sub.free()
    parent.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_uv_quad(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width: float,
    height: float,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_rect: tuple[float, float, float, float] = (0.0, 0.0, 1.0, 1.0),
) -> None:
    """Single quad facing -Y at rot_xyz=(0,0,0), strictly positive UV area in `uv_rect=(u0,v0,u1,v1)`."""
    uv_layer = bm.loops.layers.uv.verify()
    hw, hh = width * 0.5, height * 0.5
    u0, v0, u1, v1 = uv_rect
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    pts = [Vector((-hw, 0.0, -hh)), Vector((hw, 0.0, -hh)), Vector((hw, 0.0, hh)), Vector((-hw, 0.0, hh))]
    verts = [bm.verts.new(m @ p) for p in pts]
    face = bm.faces.new(verts)
    for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
        lp[uv_layer].uv = uv


def add_lofted_tube_profile(
    bm: bmesh.types.BMesh,
    rings: list[tuple[Vector, float, float, Vector, Vector]],
    segs: int = 16,
    cap_start: bool = True,
    cap_end: bool = True,
    uv_scale: float = 1.2,
) -> None:
    """Lofts a smooth elliptical cross-section along anatomical/sculptural centerline stations:
    each station is `(center_vec, rx, ry, right_vec, fwd_vec)`. Outward normals + clean UVs guaranteed."""
    sub = bmesh.new()
    v_rings: list[list[bmesh.types.BMVert]] = []
    for ctr, rx, ry, r_vec, f_vec in rings:
        ring = []
        for s in range(segs):
            ang = (s / segs) * math.tau
            p = ctr + r_vec * (math.cos(ang) * rx) + f_vec * (math.sin(ang) * ry)
            ring.append(sub.verts.new(p))
        v_rings.append(ring)
    for k in range(len(v_rings) - 1):
        r0, r1 = v_rings[k], v_rings[k + 1]
        for s in range(segs):
            sn = (s + 1) % segs
            sub.faces.new((r0[s], r0[sn], r1[sn], r1[s]))
    if cap_start:
        c0 = sub.verts.new(rings[0][0])
        for s in range(segs):
            sn = (s + 1) % segs
            sub.faces.new((c0, v_rings[0][sn], v_rings[0][s]))
    if cap_end:
        c1 = sub.verts.new(rings[-1][0])
        for s in range(segs):
            sn = (s + 1) % segs
            sub.faces.new((c1, v_rings[-1][s], v_rings[-1][sn]))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def add_curved_cable(
    bm: bmesh.types.BMesh,
    pts: list[tuple[float, float, float]],
    radius: float,
    segs: int = 10,
    uv_scale: float = 2.0,
) -> None:
    """Sweeps a smooth cylindrical braided power/data cable along a 3D polyline with mitered rings."""
    if len(pts) < 2:
        return
    vecs = [Vector(p) for p in pts]
    rings = []
    for i, p in enumerate(vecs):
        if i == 0:
            tan = (vecs[1] - vecs[0]).normalized()
        elif i == len(vecs) - 1:
            tan = (vecs[-1] - vecs[-2]).normalized()
        else:
            t0 = (vecs[i] - vecs[i - 1]).normalized()
            t1 = (vecs[i + 1] - vecs[i]).normalized()
            tan = (t0 + t1)
            tan = tan.normalized() if tan.length > 1e-4 else t1
        up = Vector((0.0, 0.0, 1.0)) if abs(tan.z) < 0.92 else Vector((1.0, 0.0, 0.0))
        r_vec = tan.cross(up).normalized()
        f_vec = r_vec.cross(tan).normalized()
        rings.append((p, radius, radius, r_vec, f_vec))
    add_lofted_tube_profile(bm, rings, segs=segs, cap_start=True, cap_end=True, uv_scale=uv_scale)


def add_icosphere(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    scale_xyz: tuple[float, float, float],
    subdiv: int = 2,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 1.5,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_icosphere(sub, subdivisions=subdiv, radius=1.0)
    m = (
        Matrix.Translation(Vector(center))
        @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
        @ Matrix.Diagonal((scale_xyz[0], scale_xyz[1], scale_xyz[2], 1.0))
    )
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


# ==============================================================================
# 3. PROCEDURAL PBR MATERIAL LIBRARY FOR `209tel` (Brand-New Citadel + Luxury Excess)
# ==============================================================================

class CzerkaMaterialCache:
    """Lazy procedural PBR material cache strictly tailored to brand-new Citadel Station:
    - Sterile crisp corporate-hell cube farm fabrics, aluminum, laminates & bureaucracy plaques
    - Gleaming oligarch luxury walnut/ebony, Nero Marquina marble, 24k gold, mirror platinum, fine art
    - High-end Star Wars Data Center obsidian servers, cryo-coolant, braided cables & 8 distinct UI screens
    """

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._mats: dict[str, bpy.types.Material] = {}

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = self._build(key)
        return self._mats[key]

    def _metal(
        self, name: str, rgb: tuple[float, float, float], seed: int,
        metallic: float = 0.85, rough: float = 0.25, seams: bool = True, horiz: bool = True, size: int = 512,
    ) -> bpy.types.Material:
        br = brushed_noise(size, size, seed, horiz=horiz)
        n = fbm(size, size, seed + 19, 4)
        yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
        sm = np.zeros((size, size), dtype=np.float32)
        if seams:
            sx = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.482)).astype(np.float32)
            sy = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.482)).astype(np.float32)
            sm = np.maximum(sx, sy)
        rib_wave = 0.5 + 0.5 * np.sin((yy if horiz else xx) * math.tau * 6.0)
        h = np.clip(0.55 + 0.12 * (rib_wave - 0.5) + 0.10 * br + 0.08 * n - 0.36 * sm, 0.0, 1.0)
        mod = 0.90 + 0.14 * br + 0.04 * n - 0.22 * sm
        alb = np.clip(np.stack([rgb[0] * mod, rgb[1] * mod, rgb[2] * mod], axis=-1), 0.01, 0.92).astype(np.float32)
        orm = np.stack([
            np.clip(0.98 - 0.38 * sm, 0.45, 1.0),
            np.clip(rough + 0.10 * (1.0 - br) + 0.04 * (1.0 - rib_wave) + 0.16 * sm, 0.08, 0.82),
            np.clip(metallic - 0.18 * sm, 0.15, 0.99),
        ], axis=-1).astype(np.float32)
        return make_pbr_mat(name, self.tmp_dir, alb, normal=height_to_normal(h, 2.8), orm=orm)

    def _build(self, key: str) -> bpy.types.Material:
        # ---------- A. STERILE BRAND-NEW CORPORATE CUBE FARM MATERIALS ----------
        if key == "cz_acoustic_fabric":
            # Crisp woven corporate heather-gray / cool-taupe cubicle partition textile (brand new, subtle AO!)
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
            u, v = xx / S, yy / S
            # Fine 2x2 basketweave thread texture
            wx = np.sin(xx * 0.95)
            wy = np.sin(yy * 0.95)
            checker = ((xx.astype(np.int32) // 4 + yy.astype(np.int32) // 4) & 1).astype(np.float32)
            weave = 0.5 + 0.25 * (wx * checker + wy * (1.0 - checker))
            heather = fbm(S, S, 7001, 5)
            seam = (np.abs((u * 2.0) % 1.0 - 0.5) > 0.493).astype(np.float32)
            h = np.clip(0.50 + 0.22 * (weave - 0.5) + 0.08 * (heather - 0.5) - 0.32 * seam, 0.0, 1.0)
            # Soul-crushing sterile corporate gray-beige
            mod = 0.88 + 0.10 * weave + 0.08 * heather - 0.18 * seam
            alb = np.clip(np.stack([0.48 * mod, 0.49 * mod, 0.47 * mod], axis=-1), 0.10, 0.78).astype(np.float32)
            orm = np.stack([
                np.clip(0.95 - 0.32 * seam - 0.08 * (1.0 - weave), 0.45, 1.0),
                np.clip(0.84 + 0.10 * (1.0 - weave), 0.70, 0.96),
                np.zeros((S, S), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_acoustic_fabric", self.tmp_dir, alb, normal=height_to_normal(h, 2.8), orm=orm)

        if key == "cz_alum_rail":
            return self._metal("cz_alum_rail", (0.72, 0.75, 0.78), 7002, metallic=0.84, rough=0.26, seams=False)

        if key == "cz_baseboard":
            return self._metal("cz_baseboard", (0.18, 0.20, 0.23), 7003, metallic=0.25, rough=0.46, seams=True)

        if key == "cz_laminate":
            # Clean newly-installed corporate matte pale cool-gray/putty laminate (desks, hutches, cabinets)
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n1 = fbm(S, S, 7004, 5)
            br = brushed_noise(S, S, 7005, horiz=True)
            grain_l = 0.5 + 0.5 * np.sin((xx * 6.0 + n1 * 1.6) * math.tau)
            edge_l = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.484) | (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.484)).astype(np.float32)
            h = np.clip(0.52 + 0.14 * (grain_l - 0.5) + 0.10 * n1 + 0.06 * br - 0.22 * edge_l, 0.0, 1.0)
            mod = 0.92 + 0.06 * n1 + 0.05 * br - 0.08 * edge_l
            alb = np.clip(np.stack([0.62 * mod, 0.64 * mod, 0.63 * mod], axis=-1), 0.2, 0.82).astype(np.float32)
            orm = np.stack([
                np.clip(0.96 - 0.18 * edge_l, 0.72, 1.0),
                np.clip(0.46 + 0.12 * (1.0 - n1) + 0.06 * edge_l, 0.34, 0.68),
                np.clip(0.05 + 0.03 * grain_l, 0.02, 0.12),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_laminate", self.tmp_dir, alb, normal=height_to_normal(h, 2.4), orm=orm)

        if key == "cz_cabinet_steel":
            return self._metal("cz_cabinet_steel", (0.46, 0.50, 0.53), 7006, metallic=0.68, rough=0.34, seams=True)

        if key == "cz_frosted_glass":
            S = 128
            n = fbm(S, S, 7007, 3)
            alb = np.stack([
                0.70 + 0.06 * n, 0.78 + 0.06 * n, 0.82 + 0.06 * n, np.full((S, S), 0.34, dtype=np.float32)
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_frosted_glass", self.tmp_dir, alb, metallic=0.05, roughness=0.28, alpha_mode="BLEND", double_sided=True)

        if key == "cz_fluor_strip":
            # Harsh sterile cool-white fluorescent strip (bloom-safe <= 0.70, louvered diffuser PBR!)
            S = 64
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            louver = 0.5 + 0.5 * np.sin(xx * math.tau * 8.0)
            rim = ((yy < 0.10) | (yy > 0.90)).astype(np.float32)
            h = np.clip(0.42 + 0.16 * louver * (1.0 - rim) + 0.34 * rim, 0.0, 1.0)
            mod = (0.86 + 0.14 * louver) * (1.0 - 0.55 * rim)
            alb = np.clip(np.stack([0.74 * mod + 0.18 * rim, 0.78 * mod + 0.20 * rim, 0.80 * mod + 0.22 * rim], axis=-1), 0.05, 0.80).astype(np.float32)
            em = np.clip(np.stack([0.56 * mod, 0.62 * mod, 0.66 * mod], axis=-1), 0.0, 0.68).astype(np.float32)
            orm = np.stack([
                np.clip(0.95 - 0.18 * rim, 0.68, 1.0),
                np.clip(0.18 + 0.34 * rim + 0.08 * (1.0 - louver), 0.14, 0.62),
                np.clip(0.05 + 0.62 * rim, 0.04, 0.74),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_fluor_strip", self.tmp_dir, alb, normal=height_to_normal(h, 2.2), orm=orm, emissive=em, emissive_strength=0.70)

        if key == "cz_flimsi_paper":
            # Crisp corporate flimsiplast memos/dossiers with printed Aurebesh text lines & paper fiber PBR
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n = fbm(S, S, 7008, 4)
            lines = ((np.sin(yy * 70.0) > 0.45) & (xx > 0.12) & (xx < 0.86) & (yy > 0.10) & (yy < 0.88)).astype(np.float32) * 0.22
            alb = np.clip(np.stack([0.78 - lines + 0.04 * n, 0.77 - lines + 0.04 * n, 0.72 - lines + 0.04 * n], axis=-1), 0.2, 0.82).astype(np.float32)
            h = np.clip(0.50 + 0.14 * (n - 0.5) - 0.12 * lines, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.96 - 0.08 * (1.0 - n), 0.80, 1.0),
                np.clip(0.74 + 0.14 * (1.0 - n) - 0.12 * lines, 0.54, 0.92),
                np.clip(0.02 + 0.04 * lines, 0.0, 0.10),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_flimsi_paper", self.tmp_dir, alb, normal=height_to_normal(h, 1.8), orm=orm)

        if key == "cz_folder_blue":
            S = 128
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n = fbm(S, S, 7009, 4)
            crease = np.exp(-((xx - 0.50) / 0.025) ** 2)
            alb = np.clip(np.stack([0.26 + 0.05 * n - 0.04 * crease, 0.36 + 0.05 * n - 0.04 * crease, 0.46 + 0.05 * n - 0.04 * crease], axis=-1), 0.05, 0.78).astype(np.float32)
            h = np.clip(0.52 + 0.16 * (n - 0.5) - 0.18 * crease, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.95 - 0.18 * crease, 0.70, 1.0),
                np.clip(0.62 + 0.16 * (1.0 - n) + 0.10 * crease, 0.48, 0.88),
                np.clip(0.02 + 0.04 * n, 0.0, 0.10),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_folder_blue", self.tmp_dir, alb, normal=height_to_normal(h, 2.0), orm=orm)

        if key == "cz_folder_manila":
            S = 128
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n = fbm(S, S, 7010, 4)
            crease = np.exp(-((xx - 0.50) / 0.025) ** 2)
            alb = np.clip(np.stack([0.74 + 0.06 * n - 0.05 * crease, 0.66 + 0.05 * n - 0.04 * crease, 0.48 + 0.05 * n - 0.03 * crease], axis=-1), 0.08, 0.82).astype(np.float32)
            h = np.clip(0.52 + 0.16 * (n - 0.5) - 0.18 * crease, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.95 - 0.18 * crease, 0.70, 1.0),
                np.clip(0.66 + 0.16 * (1.0 - n) + 0.10 * crease, 0.50, 0.90),
                np.clip(0.02 + 0.04 * n, 0.0, 0.10),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_folder_manila", self.tmp_dir, alb, normal=height_to_normal(h, 2.0), orm=orm)

        if key == "cz_mug_ceramic":
            S = 128
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n = fbm(S, S, 7011, 4)
            ring = 0.5 + 0.5 * np.sin(yy * math.tau * 10.0)
            alb = np.clip(np.stack([0.76 + 0.04 * n, 0.77 + 0.04 * n, 0.78 + 0.04 * n], axis=-1), 0.10, 0.82).astype(np.float32)
            h = np.clip(0.50 + 0.10 * (n - 0.5) + 0.06 * (ring - 0.5), 0.0, 1.0)
            orm = np.stack([
                np.clip(0.96 - 0.06 * (1.0 - n), 0.82, 1.0),
                np.clip(0.16 + 0.12 * (1.0 - n) + 0.04 * ring, 0.10, 0.36),
                np.clip(0.04 + 0.04 * n, 0.02, 0.12),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_mug_ceramic", self.tmp_dir, alb, normal=height_to_normal(h, 1.6), orm=orm)

        if key == "cz_caf_dark":
            S = 64
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            r_c = np.hypot(xx - 0.5, yy - 0.5)
            ripple = 0.5 + 0.5 * np.sin(r_c * math.tau * 6.0)
            crema = np.clip((r_c - 0.32) * 4.5, 0.0, 1.0)
            alb = np.clip(np.stack([
                0.10 + 0.14 * crema + 0.02 * ripple,
                0.055 + 0.09 * crema + 0.01 * ripple,
                0.028 + 0.04 * crema,
            ], axis=-1), 0.02, 0.42).astype(np.float32)
            h = np.clip(0.50 + 0.10 * ripple + 0.08 * crema, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.95 - 0.08 * crema, 0.80, 1.0),
                np.clip(0.09 + 0.24 * crema + 0.04 * (1.0 - ripple), 0.07, 0.42),
                np.clip(0.02 + 0.03 * ripple, 0.0, 0.08),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_caf_dark", self.tmp_dir, alb, normal=height_to_normal(h, 1.4), orm=orm)

        if key == "cz_poster_atlas":
            # 1024x512 (2x2 = 4 distinct corporate-hell Czerka productivity plaques & pinned memo boards!)
            H, W = 512, 1024
            tw, th = 512, 256
            atlas = np.zeros((H, W, 3), dtype=np.float32)
            em = np.zeros((H, W, 3), dtype=np.float32)
            yy, xx = np.mgrid[0:th, 0:tw].astype(np.float32)
            u, v = xx / tw, 1.0 - (yy / th)

            # Tile (0,0): CZERKA QUOTA COMPLIANCE (sterile corporate slate + red/amber bar chart)
            t0 = np.broadcast_to(np.array([0.16, 0.19, 0.22], dtype=np.float32), (th, tw, 3)).copy()
            hdr = ((v > 0.74) & (v < 0.94) & (u > 0.04) & (u < 0.96)).astype(np.float32)
            txt_h = render_aurebesh_text(th, tw, "CZERKA QUOTA", 0.08, 0.92, 0.77, 0.91, stroke=0.008)
            txt_s = render_aurebesh_text(th, tw, "OUTPUT TARGET", 0.08, 0.74, 0.56, 0.68, stroke=0.0065)
            bars = np.zeros((th, tw), dtype=np.float32)
            for bi, bh in enumerate([0.35, 0.48, 0.62, 0.75, 0.88, 0.96]):
                bx0 = 0.08 + bi * 0.14
                m = (u > bx0) & (u < bx0 + 0.09) & (v > 0.10) & (v < 0.10 + bh * 0.38)
                bars = np.maximum(bars, m.astype(np.float32))
            t0[:, :, 0] += hdr * 0.56 * (1.0 - 0.85 * txt_h) + txt_s * 0.65 + bars * 0.62
            t0[:, :, 1] += hdr * 0.20 * (1.0 - 0.85 * txt_h) + txt_s * 0.66 + bars * 0.44
            t0[:, :, 2] += hdr * 0.12 * (1.0 - 0.85 * txt_h) + txt_s * 0.64 + bars * 0.14
            atlas[0:th, 0:tw] = np.clip(t0, 0, 0.88)

            # Tile (1,0): PINNED FLIMSIPLAST MEMO & STICKY-NOTE CORK/FELT BOARD!
            n_felt = fbm(th, tw, 7020, 4)
            t1 = np.stack([0.34 + 0.08 * n_felt, 0.36 + 0.08 * n_felt, 0.38 + 0.08 * n_felt], axis=-1)
            notes = [
                (0.08, 0.34, 0.48, 0.86, (0.86, 0.84, 0.74)),
                (0.38, 0.64, 0.52, 0.88, (0.84, 0.78, 0.44)),
                (0.68, 0.92, 0.46, 0.86, (0.64, 0.78, 0.86)),
                (0.12, 0.42, 0.10, 0.42, (0.85, 0.85, 0.82)),
                (0.48, 0.88, 0.12, 0.40, (0.86, 0.74, 0.62)),
            ]
            for x0, x1, y0, y1, col in notes:
                m = (u > x0) & (u < x1) & (v > y0) & (v < y1)
                lines = m & (np.sin(v * 80.0) > 0.55) & (u > x0 + 0.03) & (u < x1 - 0.03)
                for ci in range(3):
                    t1[:, :, ci] = np.where(m, col[ci] - 0.18 * lines, t1[:, :, ci])
            atlas[0:th, tw:W] = np.clip(t1, 0, 0.90)

            # Tile (0,1): RESTORATION EFFICIENCY PROPAGANDA PLAQUE (cool corporate cyan + Czerka crescent!)
            t2 = np.broadcast_to(np.array([0.10, 0.16, 0.22], dtype=np.float32), (th, tw, 3)).copy()
            cx, cy = 0.24, 0.50
            r_c = np.hypot((u - cx) * 2.0, v - cy)
            ring = ((r_c > 0.18) & (r_c < 0.28) & (u < 0.31)).astype(np.float32)
            txt2a = render_aurebesh_text(th, tw, "EFFICIENCY", 0.38, 0.94, 0.56, 0.80, stroke=0.008)
            txt2b = render_aurebesh_text(th, tw, "RESTORE TELOS", 0.38, 0.94, 0.24, 0.44, stroke=0.007)
            t2[:, :, 0] += ring * 0.74 + txt2a * 0.72 + txt2b * 0.24
            t2[:, :, 1] += ring * 0.54 + txt2a * 0.74 + txt2b * 0.64
            t2[:, :, 2] += ring * 0.16 + txt2a * 0.76 + txt2b * 0.76
            atlas[th:H, 0:tw] = np.clip(t2, 0, 0.88)

            # Tile (1,1): LIVE BACKLIT KPI TELEMETRY BOARD (for main wall!)
            t3 = np.broadcast_to(np.array([0.04, 0.08, 0.13], dtype=np.float32), (th, tw, 3)).copy()
            bdr = ((np.abs(u - 0.03) < 0.01) | (np.abs(u - 0.97) < 0.01) | (np.abs(v - 0.06) < 0.015) | (np.abs(v - 0.94) < 0.015)).astype(np.float32)
            txt3a = render_aurebesh_text(th, tw, "CITADEL KPI", 0.08, 0.88, 0.74, 0.90, stroke=0.0075)
            txt3b = render_aurebesh_text(th, tw, "SHIFT 04 LIVE", 0.08, 0.62, 0.52, 0.66, stroke=0.006)
            wv = np.exp(-((v - (0.28 + 0.10 * np.sin(u * 20.0) + 0.04 * np.cos(u * 44.0))) / 0.015) ** 2) * ((u > 0.06) & (u < 0.94))
            t3[:, :, 0] += bdr * 0.18 + txt3a * 0.76 + txt3b * 0.22 + wv * 0.18
            t3[:, :, 1] += bdr * 0.62 + txt3a * 0.52 + txt3b * 0.70 + wv * 0.72
            t3[:, :, 2] += bdr * 0.76 + txt3a * 0.14 + txt3b * 0.78 + wv * 0.80
            atlas[th:H, tw:W] = np.clip(t3, 0, 0.80)
            em[th:H, tw:W] = np.clip(t3 * 0.58, 0, 0.56)
            luma_p = np.mean(atlas, axis=-1)
            gy_p, gx_p = np.mgrid[0:H, 0:W].astype(np.float32)
            p_h = np.clip(0.48 + 0.16 * luma_p + 0.06 * np.sin(gx_p * 0.4) * np.sin(gy_p * 0.4), 0.0, 1.0)
            is_kpi = ((gy_p >= th) & (gx_p >= tw)).astype(np.float32)
            p_orm = np.stack([
                np.clip(0.95 - 0.10 * (1.0 - luma_p), 0.76, 1.0),
                np.clip(0.62 - 0.44 * is_kpi + 0.14 * (1.0 - luma_p), 0.14, 0.86),
                np.clip(0.04 + 0.10 * is_kpi, 0.02, 0.20),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("cz_poster_atlas", self.tmp_dir, np.clip(atlas, 0.0, 0.80), normal=height_to_normal(p_h, 2.0), orm=p_orm, emissive=em, emissive_strength=0.70)

        # ---------- B. JANA LORSO'S MAGNIFICENT OLIGARCH LUXURY MATERIALS ----------
        if key == "lx_walnut_ebony":
            # Rich satin-polished dark walnut & ebony architectural paneling (brand new!)
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n1 = fbm(S, S, 7101, 5)
            grain = 0.5 + 0.5 * np.sin((xx * 18.0 + n1 * 4.2) * math.tau)
            flute = 0.5 + 0.5 * np.sin(xx * 24.0 * math.tau)
            h = np.clip(0.5 + 0.14 * grain + 0.08 * flute, 0.0, 1.0)
            mod = 0.78 + 0.26 * grain + 0.06 * n1
            alb = np.clip(np.stack([0.16 * mod, 0.085 * mod, 0.048 * mod], axis=-1), 0.02, 0.34).astype(np.float32)
            orm = np.stack([
                np.clip(0.95 - 0.14 * (1.0 - flute), 0.65, 1.0),
                np.clip(0.24 + 0.10 * (1.0 - grain), 0.14, 0.42),
                np.full((S, S), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_walnut_ebony", self.tmp_dir, alb, normal=height_to_normal(h, 2.2), orm=orm)

        if key == "lx_nero_marble":
            # Polished Nero Marquina obsidian-black marble with fine warm-gold & alabaster calcite veins!
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            w1 = fbm(S, S, 7102, 5)
            w2 = fbm(S, S, 7103, 5)
            vein_a = np.exp(-((np.sin((xx * 2.5 + yy * 1.8 + w1 * 2.6) * math.pi)) ** 2) / 0.004)
            vein_b = np.exp(-((np.sin((xx * 4.0 - yy * 3.0 + w2 * 3.2) * math.pi)) ** 2) / 0.0025) * 0.65
            gold_v = vein_a * (w2 > 0.52)
            white_v = vein_b
            alb = np.clip(np.stack([
                0.045 + 0.03 * w1 + 0.56 * gold_v + 0.48 * white_v,
                0.046 + 0.03 * w1 + 0.44 * gold_v + 0.47 * white_v,
                0.052 + 0.03 * w1 + 0.18 * gold_v + 0.45 * white_v,
            ], axis=-1), 0.02, 0.85).astype(np.float32)
            h = np.clip(0.55 - 0.06 * vein_a - 0.04 * vein_b + 0.04 * w1, 0.0, 1.0)
            orm = np.stack([
                np.full((S, S), 0.98, dtype=np.float32),
                np.clip(0.13 + 0.08 * vein_a + 0.06 * w1, 0.08, 0.30),
                np.clip(0.06 + 0.55 * gold_v, 0.04, 0.72),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_nero_marble", self.tmp_dir, alb, normal=height_to_normal(h, 1.4), orm=orm)

        if key == "lx_gold_24k":
            return self._metal("lx_gold_24k", (0.90, 0.71, 0.28), 7104, metallic=0.96, rough=0.18, seams=False)

        if key == "lx_platinum_mirror":
            return self._metal("lx_platinum_mirror", (0.86, 0.88, 0.91), 7105, metallic=0.98, rough=0.10, seams=False)

        if key == "lx_patina_bronze":
            # Museum-grade sculpted dark Corinthian bronze w/ subtle warm specular highlights on raised curves!
            S = 512
            n1 = fbm(S, S, 7106, 5)
            n2 = fbm(S, S, 7107, 4)
            verdigris = np.clip((n2 - 0.64) * 3.0, 0.0, 1.0) * 0.35
            alb = np.clip(np.stack([
                0.24 + 0.14 * n1 - 0.06 * verdigris,
                0.18 + 0.11 * n1 + 0.12 * verdigris,
                0.11 + 0.06 * n1 + 0.08 * verdigris,
            ], axis=-1), 0.04, 0.60).astype(np.float32)
            h = np.clip(0.5 + 0.12 * n1 + 0.08 * n2, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.92 - 0.18 * (1.0 - n1), 0.55, 1.0),
                np.clip(0.24 + 0.24 * (1.0 - n1) + 0.25 * verdigris, 0.14, 0.72),
                np.clip(0.88 - 0.45 * verdigris, 0.25, 0.95),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_patina_bronze", self.tmp_dir, alb, normal=height_to_normal(h, 2.2), orm=orm)

        if key == "lx_crimson_carpet":
            # Plush Imperial-Crimson woven executive wool carpet w/ antique-gold Aurebesh geometric border!
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
            u, v = xx / S, yy / S
            nap = fbm(S, S, 7108, 5)
            tuft = 0.5 + 0.5 * np.sin(xx * 1.4) * np.sin(yy * 1.4)
            # Double antique-gold border frame around carpet perimeter
            dist_edge = np.minimum(np.minimum(u, 1.0 - u), np.minimum(v, 1.0 - v))
            b1 = ((dist_edge > 0.045) & (dist_edge < 0.075)).astype(np.float32)
            b2 = ((dist_edge > 0.095) & (dist_edge < 0.112)).astype(np.float32)
            fret = (((np.abs((u * 24.0) % 1.0 - 0.5) < 0.24) ^ (np.abs((v * 24.0) % 1.0 - 0.5) < 0.24)) & (dist_edge > 0.075) & (dist_edge < 0.095)).astype(np.float32) * 0.85
            # Subtle diamond damask motif in center field
            damask = ((np.abs(((u + v) * 8.0) % 1.0 - 0.5) < 0.06) | (np.abs(((u - v) * 8.0) % 1.0 - 0.5) < 0.06)).astype(np.float32) * (dist_edge > 0.13) * 0.18
            gold = np.clip(b1 + b2 + fret, 0.0, 1.0)
            mod = 0.86 + 0.14 * nap + 0.08 * tuft
            r = (0.34 * mod + 0.08 * damask) * (1.0 - gold) + 0.78 * gold * (0.88 + 0.12 * tuft)
            g = (0.045 * mod + 0.02 * damask) * (1.0 - gold) + 0.60 * gold * (0.88 + 0.12 * tuft)
            b = (0.055 * mod + 0.02 * damask) * (1.0 - gold) + 0.22 * gold * (0.88 + 0.12 * tuft)
            alb = np.clip(np.stack([r, g, b], axis=-1), 0.02, 0.90).astype(np.float32)
            h = np.clip(0.5 + 0.16 * (tuft - 0.5) + 0.10 * (nap - 0.5) + 0.08 * gold, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.92 - 0.12 * (1.0 - tuft), 0.65, 1.0),
                np.clip(0.88 - 0.22 * gold, 0.52, 0.96),
                np.clip(0.32 * gold, 0.0, 0.45),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_crimson_carpet", self.tmp_dir, alb, normal=height_to_normal(h, 3.0), orm=orm)

        if key == "lx_vitrine_glass":
            S = 64
            alb = np.broadcast_to(np.array([0.82, 0.92, 0.95, 0.16], dtype=np.float32), (S, S, 4)).copy()
            return make_pbr_mat("lx_vitrine_glass", self.tmp_dir, alb, metallic=0.05, roughness=0.05, alpha_mode="BLEND", double_sided=True)

        if key == "lx_imperial_jade":
            S = 256
            n1 = fbm(S, S, 7110, 5)
            n2 = fbm(S, S, 7111, 4)
            alb = np.clip(np.stack([
                0.08 + 0.16 * n1 + 0.08 * n2,
                0.38 + 0.26 * n1 + 0.10 * n2,
                0.24 + 0.18 * n1 + 0.08 * n2,
            ], axis=-1), 0.04, 0.80).astype(np.float32)
            orm = np.stack([np.full((S, S), 0.96, dtype=np.float32), np.clip(0.14 + 0.08 * n2, 0.10, 0.28), np.full((S, S), 0.04, dtype=np.float32)], axis=-1)
            return make_pbr_mat("lx_imperial_jade", self.tmp_dir, alb, normal=height_to_normal(n1, 1.4), orm=orm)

        if key == "lx_lapis_gold":
            S = 256
            n1 = fbm(S, S, 7112, 4)
            fleck = (fbm(S, S, 7113, 5) > 0.72).astype(np.float32)
            alb = np.clip(np.stack([
                0.05 + 0.06 * n1 + 0.72 * fleck,
                0.12 + 0.10 * n1 + 0.56 * fleck,
                0.38 + 0.20 * n1 - 0.14 * fleck,
            ], axis=-1), 0.02, 0.88).astype(np.float32)
            orm = np.stack([np.full((S, S), 0.96, dtype=np.float32), np.full((S, S), 0.16, dtype=np.float32), np.clip(0.08 + 0.78 * fleck, 0.05, 0.90)], axis=-1)
            return make_pbr_mat("lx_lapis_gold", self.tmp_dir, alb, normal=height_to_normal(n1, 1.2), orm=orm)

        if key == "lx_velvet_crimson":
            S = 128
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n = fbm(S, S, 7114, 5)
            nap = 0.5 + 0.5 * np.sin(xx * math.tau * 20.0 + n * 4.0)
            alb = np.clip(np.stack([0.28 + 0.08 * n + 0.03 * nap, 0.03 + 0.02 * n, 0.04 + 0.02 * n], axis=-1), 0.02, 0.55).astype(np.float32)
            h = np.clip(0.50 + 0.16 * (n - 0.5) + 0.12 * (nap - 0.5), 0.0, 1.0)
            orm = np.stack([
                np.clip(0.92 - 0.16 * (1.0 - n), 0.68, 1.0),
                np.clip(0.80 + 0.14 * (1.0 - nap), 0.66, 0.96),
                np.clip(0.02 + 0.04 * nap, 0.0, 0.08),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_velvet_crimson", self.tmp_dir, alb, normal=height_to_normal(h, 2.4), orm=orm)

        if key == "lx_warm_alabaster":
            # Soft warm-gold museum picture light & corner torchiere shade (bloom-safe <= 0.70, veined stone PBR!)
            S = 64
            n = fbm(S, S, 7115, 4)
            vein = np.exp(-((n - 0.52) / 0.09) ** 2)
            alb = np.clip(np.stack([0.78 - 0.10 * vein, 0.70 - 0.10 * vein, 0.52 - 0.08 * vein], axis=-1), 0.15, 0.80).astype(np.float32)
            em = np.clip(np.stack([0.64 - 0.10 * vein, 0.52 - 0.08 * vein, 0.32 - 0.06 * vein], axis=-1), 0.05, 0.68).astype(np.float32)
            h = np.clip(0.50 + 0.16 * (n - 0.5) - 0.12 * vein, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.96 - 0.12 * vein, 0.76, 1.0),
                np.clip(0.24 + 0.18 * vein + 0.08 * (1.0 - n), 0.16, 0.52),
                np.clip(0.03 + 0.06 * (1.0 - vein), 0.02, 0.12),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_warm_alabaster", self.tmp_dir, alb, normal=height_to_normal(h, 1.8), orm=orm, emissive=em, emissive_strength=0.70)

        if key == "lx_holo_crystal":
            S = 64
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            facet = 0.5 + 0.5 * np.sin((xx * 6.0 + yy * 4.0) * math.tau) * np.cos((xx * 4.0 - yy * 6.0) * math.tau)
            alb = np.clip(np.stack([0.40 + 0.12 * facet, 0.72 + 0.08 * facet, 0.78 + 0.02 * facet], axis=-1), 0.10, 0.80).astype(np.float32)
            em = np.clip(np.stack([0.26 + 0.08 * facet, 0.54 + 0.08 * facet, 0.62 + 0.06 * facet], axis=-1), 0.05, 0.68).astype(np.float32)
            orm = np.stack([
                np.clip(0.94 - 0.10 * (1.0 - facet), 0.76, 1.0),
                np.clip(0.10 + 0.14 * (1.0 - facet), 0.08, 0.30),
                np.clip(0.10 + 0.16 * facet, 0.06, 0.32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_holo_crystal", self.tmp_dir, alb, normal=height_to_normal(facet, 2.2), orm=orm, emissive=em, emissive_strength=0.70)

        if key == "lx_rakatan_glow":
            S = 64
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            glyph = 0.5 + 0.5 * np.sin(xx * math.tau * 6.0) * np.sin(yy * math.tau * 6.0)
            alb = np.clip(np.stack([0.76 + 0.04 * glyph, 0.38 + 0.08 * glyph, 0.12 + 0.04 * glyph], axis=-1), 0.06, 0.80).astype(np.float32)
            em = np.clip(np.stack([0.62 + 0.06 * glyph, 0.28 + 0.06 * glyph, 0.08 + 0.02 * glyph], axis=-1), 0.04, 0.68).astype(np.float32)
            orm = np.stack([
                np.clip(0.94 - 0.14 * (1.0 - glyph), 0.72, 1.0),
                np.clip(0.14 + 0.22 * (1.0 - glyph), 0.10, 0.42),
                np.clip(0.08 + 0.18 * glyph, 0.04, 0.32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("lx_rakatan_glow", self.tmp_dir, alb, normal=height_to_normal(glyph, 2.2), orm=orm, emissive=em, emissive_strength=0.70)

        if key == "lx_art_atlas":
            return self._build_fine_art_atlas()

        # ---------- C. HIGH-END 3951 BBY DATA CENTER MATERIALS (`209telw`) ----------
        if key == "dc_obsidian_rack":
            return self._metal("dc_obsidian_rack", (0.11, 0.13, 0.16), 7201, metallic=0.82, rough=0.26, seams=True)

        if key == "dc_steel_trim":
            return self._metal("dc_steel_trim", (0.56, 0.60, 0.65), 7202, metallic=0.86, rough=0.24, seams=False)

        if key == "dc_cable_braid":
            # Heavy braided dark-charcoal/copper-flecked power & data conduit cable!
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
            d1 = np.sin((xx + yy) * 0.55)
            d2 = np.sin((xx - yy) * 0.55)
            braid = 0.5 + 0.25 * (d1 + d2)
            alb = np.clip(np.stack([0.13 + 0.08 * braid, 0.14 + 0.07 * braid, 0.16 + 0.07 * braid], axis=-1), 0.04, 0.35).astype(np.float32)
            orm = np.stack([np.clip(0.85 + 0.15 * braid, 0.5, 1.0), np.clip(0.46 - 0.12 * braid, 0.26, 0.64), np.full((S, S), 0.30, dtype=np.float32)], axis=-1)
            return make_pbr_mat("dc_cable_braid", self.tmp_dir, alb, normal=height_to_normal(braid, 3.2), orm=orm)

        if key == "dc_cable_amber":
            # High-voltage armored amber/copper power trunk cable
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
            rib = 0.5 + 0.5 * np.sin(yy * 0.85)
            alb = np.stack([0.52 + 0.16 * rib, 0.32 + 0.10 * rib, 0.10 + 0.04 * rib], axis=-1).astype(np.float32)
            orm = np.stack([np.clip(0.84 + 0.16 * rib, 0.5, 1.0), np.clip(0.36 - 0.10 * rib, 0.20, 0.55), np.full((S, S), 0.62, dtype=np.float32)], axis=-1)
            return make_pbr_mat("dc_cable_amber", self.tmp_dir, alb, normal=height_to_normal(rib, 2.8), orm=orm)

        if key == "dc_cryo_glow":
            # Translucent glowing ice-cyan cryo-coolant sight glass tube (bloom-safe <= 0.70, bubble glass PBR!)
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            bub = np.clip((fbm(S, S, 7205, 4) - 0.56) * 4.5, 0.0, 1.0)
            r = 0.08 + 0.30 * bub
            g = 0.52 + 0.24 * bub
            b = 0.66 + 0.14 * bub
            alb = np.clip(np.stack([r, g, b], axis=-1), 0.0, 0.80).astype(np.float32)
            em = np.clip(alb * 0.70, 0.0, 0.62).astype(np.float32)
            h_cryo = np.clip(0.45 + 0.30 * bub + 0.06 * np.sin(yy * math.tau * 12.0), 0.0, 1.0)
            orm_cryo = np.stack([
                np.clip(0.95 - 0.10 * bub, 0.78, 1.0),
                np.clip(0.10 + 0.22 * bub, 0.08, 0.38),
                np.clip(0.05 + 0.12 * bub, 0.03, 0.22),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("dc_cryo_glow", self.tmp_dir, alb, normal=height_to_normal(h_cryo, 2.0), orm=orm_cryo, emissive=em, emissive_strength=0.70, extras={"uv_scroll": [0.0, 0.08], "pulse_hz": 0.45})

        if key in ("dc_led_cyan", "dc_led_amber", "dc_led_emerald"):
            S = 64
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            bezel = ((xx < 0.10) | (xx > 0.90) | (yy < 0.10) | (yy > 0.90)).astype(np.float32)
            flute = 0.5 + 0.5 * np.sin(xx * math.tau * 6.0)
            h_led = np.clip(0.44 + 0.14 * flute * (1.0 - bezel) + 0.34 * bezel, 0.0, 1.0)
            orm_led = np.stack([
                np.clip(0.95 - 0.18 * bezel, 0.70, 1.0),
                np.clip(0.16 + 0.34 * bezel + 0.08 * (1.0 - flute), 0.12, 0.60),
                np.clip(0.05 + 0.64 * bezel, 0.04, 0.76),
            ], axis=-1).astype(np.float32)
            pal = {
                "dc_led_cyan":    ((0.18, 0.70, 0.78), (0.14, 0.56, 0.64)),
                "dc_led_amber":   ((0.78, 0.54, 0.14), (0.64, 0.42, 0.10)),
                "dc_led_emerald": ((0.16, 0.72, 0.40), (0.12, 0.56, 0.28)),
            }[key]
            mod = (0.86 + 0.14 * flute) * (1.0 - 0.60 * bezel)
            alb = np.clip(np.stack([pal[0][0] * mod + 0.14 * bezel, pal[0][1] * mod + 0.15 * bezel, pal[0][2] * mod + 0.17 * bezel], axis=-1), 0.04, 0.80).astype(np.float32)
            em = np.clip(np.stack([pal[1][0] * mod, pal[1][1] * mod, pal[1][2] * mod], axis=-1), 0.0, 0.68).astype(np.float32)
            return make_pbr_mat(key, self.tmp_dir, alb, normal=height_to_normal(h_led, 2.2), orm=orm_led, emissive=em, emissive_strength=0.70)

        if key == "dc_screen_atlas":
            return self._build_datacenter_8screen_atlas()

        raise KeyError(f"Unknown material key: {key}")

    def _build_fine_art_atlas(self) -> bpy.types.Material:
        """1536x1024 (3x2 = 6 Museum-Grade Procedural Oil-on-Canvas Star Wars Paintings!)
        Includes fine woven linen canvas normal map & gentle brush impasto relief."""
        TW, TH = 512, 512
        W, H = TW * 3, TH * 2
        atlas = np.zeros((H, W, 3), dtype=np.float32)
        yy, xx = np.mgrid[0:TH, 0:TW].astype(np.float32)
        u = xx / TW
        v = 1.0 - (yy / TH)  # v=0 bottom, v=1 top

        # Subtle painterly brush texture overlay
        brush = fbm(TH, TW, 7300, 5)
        impasto = 0.94 + 0.12 * brush

        # --- PAINTING 0 (row 0, col 0): CORUSCANT GOLDEN-HOUR SPIRE PANORAMA ---
        sky_t = np.clip(v, 0.0, 1.0)
        clouds = fbm(TH, TW, 7301, 5)
        p0_r = 0.18 + 0.72 * np.exp(-((sky_t - 0.34) / 0.32) ** 2) + 0.16 * clouds * (1.0 - sky_t * 0.5)
        p0_g = 0.12 + 0.44 * np.exp(-((sky_t - 0.28) / 0.24) ** 2) + 0.10 * clouds
        p0_b = 0.26 + 0.28 * sky_t + 0.12 * np.exp(-((sky_t - 0.55) / 0.35) ** 2)
        # Golden setting sun disc behind grand Jedi/Senate spire horizon
        sun = np.exp(-((u - 0.52) ** 2 + (v - 0.42) ** 2) / (0.14 ** 2))
        p0_r += 0.42 * sun; p0_g += 0.34 * sun; p0_b += 0.14 * sun
        # 3 atmospheric depth layers of towering Coruscant skyscrapers + spires!
        rng = np.random.default_rng(7302)
        for layer, (col_rgb, h_max, n_bldg) in enumerate([
            ((0.36, 0.22, 0.24), 0.56, 22),
            ((0.20, 0.13, 0.18), 0.48, 18),
            ((0.08, 0.06, 0.10), 0.38, 14),
        ]):
            mask = np.zeros((TH, TW), dtype=bool)
            for _ in range(n_bldg):
                bx = rng.uniform(0.0, 0.96)
                bw = rng.uniform(0.03, 0.085)
                bh = rng.uniform(0.14, h_max)
                m = (u >= bx) & (u <= bx + bw) & (v <= bh)
                # Tapered spire crown on tall towers
                if bh > 0.34:
                    spire = (np.abs(u - (bx + bw * 0.5)) < bw * 0.14 * np.clip(1.0 - (v - bh) / 0.18, 0.0, 1.0)) & (v > bh) & (v < bh + 0.16)
                    m = m | spire
                mask |= m
            # Warm sunlit skyscraper window lights
            win = mask & (v > 0.05) & ((np.sin(u * 380.0) > 0.72) & (np.sin(v * 260.0) > 0.62)) & (clouds > 0.42)
            p0_r = np.where(mask, col_rgb[0] + 0.62 * win, p0_r)
            p0_g = np.where(mask, col_rgb[1] + 0.48 * win, p0_g)
            p0_b = np.where(mask, col_rgb[2] + 0.18 * win, p0_b)
        # Sweeping golden sky-lane traffic ribbons across mid-sky
        for lane_y, amp, col in [(0.26, 0.035, (0.95, 0.76, 0.32)), (0.20, -0.03, (0.85, 0.32, 0.20))]:
            ly = lane_y + amp * np.sin(u * math.pi * 1.4)
            ribbon = np.exp(-((v - ly) / 0.006) ** 2) * (0.4 + 0.6 * np.sin(u * 45.0) ** 2)
            p0_r += ribbon * col[0] * 0.6; p0_g += ribbon * col[1] * 0.6; p0_b += ribbon * col[2] * 0.6
        atlas[0:TH, 0:TW] = np.clip(np.stack([p0_r, p0_g, p0_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # --- PAINTING 1 (row 0, col 1): RINGED GAS GIANT & OUTER RIM ASTRAL NEBULA ---
        neb1 = fbm(TH, TW, 7305, 5)
        neb2 = fbm(TH, TW, 7306, 5)
        band = np.exp(-(((v - 0.50 + 0.18 * np.sin(u * 3.8 + neb1 * 1.5)) / 0.24) ** 2))
        p1_r = 0.04 + 0.48 * band * neb2 + 0.22 * (neb1 ** 2)
        p1_g = 0.05 + 0.24 * band * neb1 + 0.14 * (neb2 ** 2)
        p1_b = 0.14 + 0.42 * band + 0.24 * neb1
        # Starfield
        stars = (fbm(TH, TW, 7307, 5) > 0.79).astype(np.float32) * 0.85
        p1_r += stars; p1_g += stars * 0.95; p1_b += stars * 0.88
        # Luminous amber-ivory gas giant centered at (0.54, 0.52), R=0.22
        cx, cy, R = 0.54, 0.52, 0.21
        du, dv = u - cx, v - cy
        d = np.hypot(du, dv)
        in_p = d <= R
        # Atmospheric cloud bands & crisp crescent terminator lighting from top-left
        ang_p = math.radians(-20.0)
        pu = du * math.cos(ang_p) + dv * math.sin(ang_p)
        pv = -du * math.sin(ang_p) + dv * math.cos(ang_p)
        lit = np.clip(0.55 - pu / R * 0.85 + pv / R * 0.35, 0.06, 1.0)
        stripe = 0.5 + 0.5 * np.sin(pv * 42.0 + neb1 * 3.0)
        pr = (0.78 + 0.16 * stripe) * lit
        pg = (0.56 + 0.18 * stripe) * lit
        pb = (0.34 + 0.12 * stripe) * lit
        # Back & front planetary rings!
        ru = du * math.cos(ang_p) + dv * math.sin(ang_p)
        rv = -du * math.sin(ang_p) + dv * math.cos(ang_p)
        er = np.hypot(ru / 0.43, rv / 0.12)
        ring_m = (er > 0.58) & (er < 1.02) & (np.abs(er - 0.82) > 0.03)
        ring_tex = 0.62 + 0.38 * np.sin(er * 70.0)
        back_ring = ring_m & (~in_p)
        front_ring = ring_m & (rv < 0.0)
        p1_r = np.where(back_ring, 0.78 * ring_tex, p1_r)
        p1_g = np.where(back_ring, 0.64 * ring_tex, p1_g)
        p1_b = np.where(back_ring, 0.42 * ring_tex, p1_b)
        p1_r = np.where(in_p, pr, p1_r); p1_g = np.where(in_p, pg, p1_g); p1_b = np.where(in_p, pb, p1_b)
        p1_r = np.where(front_ring, 0.82 * ring_tex, p1_r)
        p1_g = np.where(front_ring, 0.68 * ring_tex, p1_g)
        p1_b = np.where(front_ring, 0.46 * ring_tex, p1_b)
        atlas[0:TH, TW : 2 * TW] = np.clip(np.stack([p1_r, p1_g, p1_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # --- PAINTING 2 (row 0, col 2): ONDERON ROYAL IZIZ CITADEL AT TWILIGHT ---
        cl2 = fbm(TH, TW, 7310, 5)
        p2_r = 0.24 + 0.58 * np.exp(-((v - 0.42) / 0.28) ** 2) + 0.14 * cl2
        p2_g = 0.16 + 0.30 * np.exp(-((v - 0.36) / 0.22) ** 2) + 0.08 * cl2
        p2_b = 0.34 + 0.26 * v + 0.10 * cl2
        # Mist-veiled Dxun/Onderon mountain silhouettes
        mtn1 = 0.26 + 0.14 * np.sin(u * 6.5) + 0.08 * np.cos(u * 13.0) + 0.05 * cl2
        mtn2 = 0.16 + 0.09 * np.cos(u * 9.0 + 1.2) + 0.04 * cl2
        in_m1 = v < mtn1
        in_m2 = v < mtn2
        p2_r = np.where(in_m1, 0.18 + 0.06 * cl2, p2_r); p2_g = np.where(in_m1, 0.16 + 0.08 * cl2, p2_g); p2_b = np.where(in_m1, 0.26, p2_b)
        # Golden stepped Onderon Royal Palace dome & twin ceremonial spires on central mesa!
        pal_base = (u > 0.24) & (u < 0.76) & (v > 0.18) & (v < 0.36)
        pal_mid = (u > 0.34) & (u < 0.66) & (v > 0.36) & (v < 0.50)
        pal_dome = (np.hypot((u - 0.50) * 1.1, (v - 0.50) * 1.4) < 0.13) & (v >= 0.48)
        spire_l = (np.abs(u - 0.31) < 0.022 * np.clip(1.0 - (v - 0.36) / 0.36, 0.15, 1.0)) & (v > 0.34) & (v < 0.72)
        spire_r = (np.abs(u - 0.69) < 0.022 * np.clip(1.0 - (v - 0.36) / 0.36, 0.15, 1.0)) & (v > 0.34) & (v < 0.72)
        pal = pal_base | pal_mid | pal_dome | spire_l | spire_r
        pal_lit = 0.68 + 0.32 * np.clip((0.55 - u) * 2.0 + 0.5, 0.0, 1.0)
        pal_arch = pal & (v > 0.22) & (v < 0.32) & (np.sin(u * 64.0) > 0.55)
        p2_r = np.where(pal, 0.76 * pal_lit + 0.18 * pal_arch, p2_r)
        p2_g = np.where(pal, 0.58 * pal_lit + 0.16 * pal_arch, p2_g)
        p2_b = np.where(pal, 0.30 * pal_lit, p2_b)
        p2_r = np.where(in_m2, 0.07 + 0.04 * cl2, p2_r); p2_g = np.where(in_m2, 0.14 + 0.06 * cl2, p2_g); p2_b = np.where(in_m2, 0.10, p2_b)
        atlas[0:TH, 2 * TW : 3 * TW] = np.clip(np.stack([p2_r, p2_g, p2_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # --- PAINTING 3 (row 1, col 0): ALDERAANIAN ALPINE PALACE & GOLDEN-HOUR LAKE ---
        cl3 = fbm(TH, TW, 7315, 5)
        cl3b = fbm(TH, TW, 7316, 5)
        # Luminous painterly golden-amber & cobalt alpine twilight sky
        p3_r = 0.16 + 0.56 * np.exp(-((v - 0.44) / 0.28) ** 2) + 0.18 * cl3 * (1.0 - v * 0.4)
        p3_g = 0.22 + 0.42 * np.exp(-((v - 0.42) / 0.30) ** 2) + 0.12 * cl3
        p3_b = 0.42 + 0.34 * v + 0.10 * cl3b
        # Distant snow-dusted jagged alpine massif (atmospheric lavender-slate + warm sunlit ridge faces!)
        pk_far = 0.46 + 0.24 * np.abs(np.sin(u * 4.8 + 0.4)) + 0.12 * np.sin(u * 13.0) + 0.05 * cl3
        pk_mid = 0.34 + 0.16 * np.abs(np.cos(u * 5.6 - 0.6)) + 0.07 * np.sin(u * 17.0) + 0.04 * cl3b
        in_far = (v < pk_far) & (v > 0.30)
        in_mid = (v < pk_mid) & (v > 0.30)
        snow_far = in_far & (v > pk_far - 0.13 + 0.05 * cl3)
        sun_ridge = (np.cos(u * 13.0) > 0.0)
        p3_r = np.where(in_far, np.where(snow_far, np.where(sun_ridge, 0.94, 0.66), 0.24 + 0.08 * cl3), p3_r)
        p3_g = np.where(in_far, np.where(snow_far, np.where(sun_ridge, 0.86, 0.70), 0.28 + 0.08 * cl3), p3_g)
        p3_b = np.where(in_far, np.where(snow_far, np.where(sun_ridge, 0.78, 0.82), 0.46 + 0.08 * cl3), p3_b)
        p3_r = np.where(in_mid, 0.13 + 0.06 * cl3b, p3_r)
        p3_g = np.where(in_mid, 0.20 + 0.07 * cl3b, p3_g)
        p3_b = np.where(in_mid, 0.30 + 0.08 * cl3b, p3_b)
        # Graceful ivory-and-gold Alderaanian Organa Spire Palace rising from central-right peninsula!
        pal_terrace = (u > 0.48) & (u < 0.80) & (v > 0.30) & (v < 0.40)
        pal_dome = (np.hypot((u - 0.64) * 1.15, (v - 0.40) * 1.35) < 0.11) & (v >= 0.39)
        sp_c = (np.abs(u - 0.64) < 0.022 * np.clip(1.0 - (v - 0.48) / 0.32, 0.12, 1.0)) & (v >= 0.46) & (v < 0.78)
        sp_l = (np.abs(u - 0.54) < 0.014 * np.clip(1.0 - (v - 0.38) / 0.24, 0.15, 1.0)) & (v >= 0.38) & (v < 0.62)
        sp_r = (np.abs(u - 0.74) < 0.014 * np.clip(1.0 - (v - 0.38) / 0.24, 0.15, 1.0)) & (v >= 0.38) & (v < 0.62)
        al_p = pal_terrace | pal_dome | sp_c | sp_l | sp_r
        pal_sh = 0.74 + 0.26 * np.clip((0.70 - u) * 3.0 + 0.5, 0.0, 1.0)
        pal_win = al_p & (v > 0.32) & (v < 0.44) & (np.sin(u * 140.0) > 0.65)
        p3_r = np.where(al_p, 0.88 * pal_sh + 0.10 * pal_win, p3_r)
        p3_g = np.where(al_p, 0.82 * pal_sh + 0.08 * pal_win, p3_g)
        p3_b = np.where(al_p, 0.72 * pal_sh, p3_b)
        # Deep mirror-like twilight alpine lake (v <= 0.30) with shimmering golden palace reflection!
        in_lk = v <= 0.30
        shimmer = 0.5 + 0.5 * np.sin(v * 210.0 + cl3 * 12.0)
        refl_gold = np.exp(-((u - 0.64) / 0.12) ** 2) * np.clip(1.0 - (0.30 - v) / 0.28, 0.0, 1.0) * (0.45 + 0.55 * shimmer)
        sky_refl = np.clip(1.0 - (0.30 - v) / 0.30, 0.15, 1.0)
        p3_r = np.where(in_lk, 0.08 + 0.26 * sky_refl * (0.7 + 0.3 * shimmer) + 0.48 * refl_gold, p3_r)
        p3_g = np.where(in_lk, 0.16 + 0.28 * sky_refl * (0.7 + 0.3 * shimmer) + 0.36 * refl_gold, p3_g)
        p3_b = np.where(in_lk, 0.30 + 0.30 * sky_refl * (0.7 + 0.3 * shimmer) + 0.12 * refl_gold, p3_b)
        atlas[TH:H, 0:TW] = np.clip(np.stack([p3_r, p3_g, p3_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # --- PAINTING 4 (row 1, col 1): NAR SHADDAA / CORE-WORLD CRIMSON-GOLD DUSK TOWERS ---
        cl4 = fbm(TH, TW, 7320, 5)
        p4_r = 0.28 + 0.54 * np.exp(-((v - 0.35) / 0.34) ** 2) + 0.12 * cl4
        p4_g = 0.08 + 0.24 * np.exp(-((v - 0.30) / 0.22) ** 2) + 0.06 * cl4
        p4_b = 0.16 + 0.22 * v + 0.08 * cl4
        rng4 = np.random.default_rng(7321)
        for col_rgb, h_max, n_b in [((0.22, 0.09, 0.14), 0.72, 16), ((0.08, 0.05, 0.09), 0.54, 12)]:
            m = np.zeros((TH, TW), dtype=bool)
            for _ in range(n_b):
                bx = rng4.uniform(0.0, 0.94); bw = rng4.uniform(0.04, 0.11); bh = rng4.uniform(0.22, h_max)
                m |= (u >= bx) & (u <= bx + bw) & (v <= bh)
            neon_g = m & (np.abs((v * 14.0) % 1.0 - 0.5) < 0.07) & (cl4 > 0.45)
            neon_c = m & (np.abs((u * 22.0) % 1.0 - 0.5) < 0.05) & (v < 0.40) & (cl4 > 0.52)
            p4_r = np.where(m, col_rgb[0] + 0.78 * neon_g + 0.14 * neon_c, p4_r)
            p4_g = np.where(m, col_rgb[1] + 0.54 * neon_g + 0.68 * neon_c, p4_g)
            p4_b = np.where(m, col_rgb[2] + 0.12 * neon_g + 0.78 * neon_c, p4_b)
        atlas[TH:H, TW : 2 * TW] = np.clip(np.stack([p4_r, p4_g, p4_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # --- PAINTING 5 (row 1, col 2): GILDED AUREBESH CZERKA IMPERIAL CHARTER TAPESTRY ---
        cl5 = fbm(TH, TW, 7325, 4)
        p5_r = np.full((TH, TW), 0.30, dtype=np.float32) + 0.06 * cl5
        p5_g = np.full((TH, TW), 0.045, dtype=np.float32) + 0.02 * cl5
        p5_b = np.full((TH, TW), 0.055, dtype=np.float32) + 0.02 * cl5
        # Ornate double gilded tapestry frame border
        de = np.minimum(np.minimum(u, 1.0 - u), np.minimum(v, 1.0 - v))
        g_bdr = (((de > 0.04) & (de < 0.065)) | ((de > 0.085) & (de < 0.098))).astype(np.float32)
        # Iconic Czerka golden gear-crescent oligarch emblem centered at (0.50, 0.56)
        rc = np.hypot(u - 0.50, v - 0.56)
        ang_c = np.arctan2(v - 0.56, u - 0.50)
        crescent = ((rc > 0.15) & (rc < 0.24) & (np.abs(ang_c) > 0.45)).astype(np.float32)
        gear = ((rc > 0.24) & (rc < 0.285) & (np.cos(ang_c * 12.0) > 0.25)).astype(np.float32)
        star_core = (rc < 0.085).astype(np.float32)
        rays = ((rc > 0.095) & (rc < 0.145) & (np.cos(ang_c * 8.0) > 0.65)).astype(np.float32)
        txt_top = render_aurebesh_text(TH, TW, "CZERKA CORP", 0.16, 0.84, 0.82, 0.90, stroke=0.0075)
        txt_bot = render_aurebesh_text(TH, TW, "DIRECTORATE", 0.18, 0.82, 0.12, 0.22, stroke=0.0072)
        gold_all = np.clip(g_bdr + crescent + gear + star_core + rays + txt_top + txt_bot, 0.0, 1.0)
        p5_r = p5_r * (1.0 - gold_all) + 0.88 * gold_all
        p5_g = p5_g * (1.0 - gold_all) + 0.68 * gold_all
        p5_b = p5_b * (1.0 - gold_all) + 0.24 * gold_all
        atlas[TH:H, 2 * TW : 3 * TW] = np.clip(np.stack([p5_r, p5_g, p5_b], axis=-1) * impasto[:, :, None], 0.02, 0.94)

        # Exact 3:2 box resample 1536x1024 -> 1024x1024 POT (preserves 3x2 UV tiles cleanly!)
        atlas_pot = np.empty((H, 1024, 3), dtype=np.float32)
        atlas_pot[:, 0::2, :] = (2.0 / 3.0) * atlas[:, 0::3, :] + (1.0 / 3.0) * atlas[:, 1::3, :]
        atlas_pot[:, 1::2, :] = (1.0 / 3.0) * atlas[:, 1::3, :] + (2.0 / 3.0) * atlas[:, 2::3, :]
        atlas_pot = np.clip(atlas_pot, 0.0, 0.88)

        # Fine woven linen canvas normal + non-flat satin varnish & impasto ORM (1024x1024 POT)
        gy, gx = np.mgrid[0:H, 0:1024].astype(np.float32)
        weave = 0.5 + 0.5 * np.sin(gx * 1.6) * np.sin(gy * 1.6)
        luma_a = np.mean(atlas_pot, axis=-1)
        canvas_h = np.clip(0.45 + 0.14 * weave + 0.16 * luma_a, 0.0, 1.0)
        orm = np.stack([
            np.clip(0.92 + 0.08 * weave - 0.06 * (1.0 - luma_a), 0.78, 1.0),
            np.clip(0.32 + 0.18 * (1.0 - luma_a) + 0.08 * (1.0 - weave), 0.22, 0.62),
            np.clip(0.04 + 0.14 * np.clip((atlas_pot[:, :, 0] - atlas_pot[:, :, 2]) * 1.2, 0.0, 1.0), 0.02, 0.24),
        ], axis=-1).astype(np.float32)
        return make_pbr_mat("lx_art_atlas", self.tmp_dir, atlas_pot, normal=height_to_normal(canvas_h, 1.8), orm=orm)

    def _build_datacenter_8screen_atlas(self) -> bpy.types.Material:
        """2048x1024 (4x2 = 8 COMPLETELY DISTINCT 3951 BBY Star Wars Data Center UI Screens!)
        Bloom-safe emissive; used across both Czerka Mainframe Room (`209telw`) AND cubicle slates."""
        TW, TH = 512, 512
        W, H = TW * 4, TH * 2
        atlas = np.zeros((H, W, 3), dtype=np.float32)
        yy, xx = np.mgrid[0:TH, 0:TW].astype(np.float32)
        u = xx / TW
        v = 1.0 - (yy / TH)
        scan = 0.90 + 0.10 * np.sin(v * 105.0 * math.tau)
        vig = np.clip(1.0 - 0.40 * ((u - 0.5) ** 2 + (v - 0.5) ** 2), 0.65, 1.0)
        bdr = (
            (((np.abs(u - 0.03) < 0.008) | (np.abs(u - 0.97) < 0.008)) & (v > 0.035) & (v < 0.965))
            | (((np.abs(v - 0.035) < 0.009) | (np.abs(v - 0.965) < 0.009)) & (u > 0.03) & (u < 0.97))
        ).astype(np.float32)
        hdr = ((v > 0.83) & (v < 0.94) & (u > 0.05) & (u < 0.95)).astype(np.float32)

        def put(col_i: int, row_i: int, rgb: np.ndarray) -> None:
            r0 = row_i * TH
            c0 = col_i * TW
            atlas[r0 : r0 + TH, c0 : c0 + TW] = np.clip(rgb * (scan * vig)[:, :, None], 0.0, 0.84)

        # (0,0) TELOS ORBITAL WIREFRAME & RESTORATION SECTOR GRID (Ice Cyan + Amber nodes)
        du, dv = u - 0.50, v - 0.46
        dist = np.hypot(du, dv)
        in_s = dist <= 0.24
        wire = np.exp(-((dist - 0.24) / 0.006) ** 2)
        for lf in (-0.65, -0.32, 0.0, 0.32, 0.65):
            wire = np.maximum(wire, np.exp(-((dv - lf * 0.24) / 0.0045) ** 2) * in_s)
        rs = np.sqrt(np.maximum(0.24 ** 2 - dv ** 2, 1e-6))
        for ld in (-60, -25, 10, 45):
            wire = np.maximum(wire, np.exp(-((du - rs * math.sin(math.radians(ld))) / 0.0045) ** 2) * in_s)
        ring = np.exp(-((np.hypot(du / 0.38, dv / 0.13) - 1.0) / 0.025) ** 2)
        t0 = render_aurebesh_text(TH, TW, "TELOS ORBITAL", 0.10, 0.90, 0.845, 0.925, stroke=0.007)
        put(0, 0, np.stack([
            0.02 + 0.16 * bdr + 0.14 * hdr * (1 - 0.8 * t0) + 0.18 * wire + 0.72 * ring,
            0.07 + 0.68 * bdr + 0.62 * hdr * (1 - 0.8 * t0) + 0.76 * wire + 0.56 * ring,
            0.14 + 0.80 * bdr + 0.76 * hdr * (1 - 0.8 * t0) + 0.84 * wire + 0.20 * ring,
        ], axis=-1))

        # (1,0) CZERKA DATA VAULT LEDGER & EXTRACTION QUOTAS (Warm Amber + Cyan Pills)
        t1 = render_aurebesh_text(TH, TW, "CZERKA VAULT", 0.08, 0.88, 0.845, 0.925, stroke=0.007)
        rows = np.zeros((TH, TW), dtype=np.float32); pills = np.zeros((TH, TW), dtype=np.float32); bars = np.zeros((TH, TW), dtype=np.float32)
        for ri, (lbl, fw) in enumerate([("CORE A01", 0.82), ("MINING", 0.65), ("CITADEL", 0.94), ("DROID OS", 0.58), ("PAYROLL", 0.76)]):
            ry = 0.69 - ri * 0.13
            rows = np.maximum(rows, render_aurebesh_text(TH, TW, lbl, 0.16, 0.58, ry, ry + 0.075, stroke=0.006))
            pills = np.maximum(pills, ((u > 0.07) & (u < 0.13) & (v > ry + 0.01) & (v < ry + 0.065)).astype(np.float32))
            bars = np.maximum(bars, ((u > 0.62) & (u < 0.62 + fw * 0.30) & (v > ry + 0.015) & (v < ry + 0.055) & (((u * 40.0) % 1.0) < 0.72)).astype(np.float32))
        put(1, 0, np.stack([
            0.05 + 0.68 * bdr + 0.76 * hdr * (1 - 0.8 * t1) + 0.74 * rows + 0.18 * pills + 0.76 * bars,
            0.04 + 0.46 * bdr + 0.50 * hdr * (1 - 0.8 * t1) + 0.56 * rows + 0.72 * pills + 0.50 * bars,
            0.02 + 0.12 * bdr + 0.12 * hdr * (1 - 0.8 * t1) + 0.18 * rows + 0.78 * pills + 0.14 * bars,
        ], axis=-1))

        # (2,0) SUBSPACE SPECTRUM & POWER CONDUIT BUS (Emerald + Amber)
        t2 = render_aurebesh_text(TH, TW, "SUBSPACE BUS", 0.08, 0.90, 0.845, 0.925, stroke=0.007)
        wy1 = 0.66 + 0.08 * np.sin(u * 24.0) * np.exp(-((u - 0.5) * 2.0) ** 2) + 0.025 * np.sin(u * 60.0)
        wy2 = 0.66 + 0.05 * np.cos(u * 38.0) * np.exp(-((u - 0.5) * 1.8) ** 2)
        wcy = np.exp(-((v - wy1) / 0.009) ** 2) * ((u > 0.06) & (u < 0.94))
        wam = np.exp(-((v - wy2) / 0.007) ** 2) * ((u > 0.06) & (u < 0.94))
        bus = np.zeros((TH, TW), dtype=np.float32)
        for p0, p1 in [((0.08, 0.44), (0.42, 0.44)), ((0.42, 0.44), (0.54, 0.36)), ((0.54, 0.36), (0.92, 0.36)), ((0.08, 0.24), (0.68, 0.24)), ((0.68, 0.24), (0.78, 0.36)), ((0.30, 0.44), (0.30, 0.24))]:
            _draw_seg(bus, u, v, p0, p1, 0.007)
        put(2, 0, np.stack([
            0.02 + 0.14 * bdr + 0.12 * hdr * (1 - 0.8 * t2) + 0.16 * wcy + 0.80 * wam + 0.24 * bus,
            0.07 + 0.66 * bdr + 0.68 * hdr * (1 - 0.8 * t2) + 0.78 * wcy + 0.52 * wam + 0.74 * bus,
            0.08 + 0.52 * bdr + 0.54 * hdr * (1 - 0.8 * t2) + 0.72 * wcy + 0.12 * wam + 0.48 * bus,
        ], axis=-1))

        # (3,0) CRYO-COOLANT THERMAL TELEMETRY & BLADE RACK MATRIX (Cobalt + Ice + Crimson alert)
        t3 = render_aurebesh_text(TH, TW, "CRYO THERMAL", 0.08, 0.90, 0.845, 0.925, stroke=0.007)
        cells_ok = np.zeros((TH, TW), dtype=np.float32); cells_hot = np.zeros((TH, TW), dtype=np.float32)
        for r_i in range(5):
            for c_i in range(6):
                x0, y0 = 0.08 + c_i * 0.14, 0.12 + r_i * 0.135
                m = ((u > x0) & (u < x0 + 0.105) & (v > y0) & (v < y0 + 0.095)).astype(np.float32)
                if (r_i * 7 + c_i * 3) % 9 == 0:
                    cells_hot = np.maximum(cells_hot, m)
                else:
                    cells_ok = np.maximum(cells_ok, m)
        put(3, 0, np.stack([
            0.02 + 0.18 * bdr + 0.14 * hdr * (1 - 0.8 * t3) + 0.14 * cells_ok + 0.82 * cells_hot,
            0.06 + 0.56 * bdr + 0.58 * hdr * (1 - 0.8 * t3) + 0.68 * cells_ok + 0.24 * cells_hot,
            0.13 + 0.78 * bdr + 0.78 * hdr * (1 - 0.8 * t3) + 0.78 * cells_ok + 0.16 * cells_hot,
        ], axis=-1))

        # (0,1) ENCRYPTION CIPHER & SECURITY SECTOR BAR EQUALIZER (Cyan + Gold Peaks)
        t4 = render_aurebesh_text(TH, TW, "SEC ENCRYPT", 0.08, 0.88, 0.845, 0.925, stroke=0.007)
        eq_lo = np.zeros((TH, TW), dtype=np.float32); eq_hi = np.zeros((TH, TW), dtype=np.float32)
        for bi, bh in enumerate([0.64, 0.86, 0.48, 0.94, 0.72, 0.56, 0.90, 0.66, 0.82, 0.44, 0.76, 0.58]):
            bx0 = 0.07 + bi * 0.072
            tv = 0.10 + bh * 0.64
            seg = (((v * 44.0) % 1.0) < 0.70).astype(np.float32)
            eq_lo = np.maximum(eq_lo, ((u > bx0) & (u < bx0 + 0.05) & (v > 0.10) & (v < tv - 0.05)).astype(np.float32) * seg)
            eq_hi = np.maximum(eq_hi, ((u > bx0) & (u < bx0 + 0.05) & (v >= tv - 0.05) & (v < tv)).astype(np.float32))
        put(0, 1, np.stack([
            0.02 + 0.16 * bdr + 0.16 * hdr * (1 - 0.8 * t4) + 0.16 * eq_lo + 0.84 * eq_hi,
            0.07 + 0.64 * bdr + 0.66 * hdr * (1 - 0.8 * t4) + 0.72 * eq_lo + 0.58 * eq_hi,
            0.12 + 0.78 * bdr + 0.74 * hdr * (1 - 0.8 * t4) + 0.80 * eq_lo + 0.14 * eq_hi,
        ], axis=-1))

        # (1,1) HOLONET DOCKING & CITADEL RING TOPOLOGY (Radial Hex Radar)
        t5 = render_aurebesh_text(TH, TW, "HOLONET LINK", 0.08, 0.90, 0.845, 0.925, stroke=0.007)
        rad = np.hypot(u - 0.50, v - 0.44)
        ang = np.arctan2(v - 0.44, u - 0.50)
        rings = np.exp(-((rad - 0.30) / 0.006) ** 2) + np.exp(-((rad - 0.20) / 0.005) ** 2) * 0.8 + np.exp(-((rad - 0.10) / 0.005) ** 2) * 0.7
        spokes = (np.abs(np.sin(ang * 4.0)) < 0.03) & (rad < 0.31)
        blips = np.zeros((TH, TW), dtype=np.float32)
        for bx, by in [(0.34, 0.56), (0.66, 0.52), (0.58, 0.28), (0.38, 0.30), (0.50, 0.68)]:
            blips = np.maximum(blips, np.exp(-((u - bx) ** 2 + (v - by) ** 2) / (0.018 ** 2)))
        put(1, 1, np.stack([
            0.02 + 0.18 * bdr + 0.14 * hdr * (1 - 0.8 * t5) + 0.20 * rings + 0.12 * spokes + 0.84 * blips,
            0.08 + 0.66 * bdr + 0.64 * hdr * (1 - 0.8 * t5) + 0.76 * rings + 0.48 * spokes + 0.62 * blips,
            0.12 + 0.74 * bdr + 0.78 * hdr * (1 - 0.8 * t5) + 0.74 * rings + 0.56 * spokes + 0.16 * blips,
        ], axis=-1))

        # (2,1) MAINFRAME CORE MEMORY ALLOCATION & AUREBESH STREAM (Emerald Matrix)
        t6 = render_aurebesh_text(TH, TW, "MAINFRAME OS", 0.08, 0.90, 0.845, 0.925, stroke=0.007)
        stream = np.zeros((TH, TW), dtype=np.float32)
        for ri, s in enumerate(["NODE 01 SYNC", "DB HASH 3951", "B4D4 ACCESS", "T1N1 DAEMON", "AUTH KEY OK", "IO STREAM 99"]):
            ry = 0.70 - ri * 0.105
            stream = np.maximum(stream, render_aurebesh_text(TH, TW, s, 0.08, 0.90, ry, ry + 0.068, stroke=0.0055))
        put(2, 1, np.stack([
            0.02 + 0.12 * bdr + 0.12 * hdr * (1 - 0.8 * t6) + 0.22 * stream,
            0.08 + 0.68 * bdr + 0.72 * hdr * (1 - 0.8 * t6) + 0.78 * stream,
            0.06 + 0.42 * bdr + 0.46 * hdr * (1 - 0.8 * t6) + 0.44 * stream,
        ], axis=-1))

        # (3,1) CORPORATE ACCOUNTING SPREADSHEET (For Cubicle Desks & Mainframe Audit!)
        t7 = render_aurebesh_text(TH, TW, "AUDIT SHEET", 0.08, 0.88, 0.845, 0.925, stroke=0.007)
        grid = (
            ((np.abs((u * 5.0) % 1.0 - 0.5) > 0.475) | (np.abs((v * 8.0) % 1.0 - 0.5) > 0.47))
            & (u > 0.06) & (u < 0.94) & (v > 0.08) & (v < 0.80)
        ).astype(np.float32)
        # Filled spreadsheet bar glyphs inside cells
        cell_bars = (
            (u > 0.08) & (u < 0.92) & (v > 0.10) & (v < 0.78)
            & (np.abs((v * 8.0) % 1.0 - 0.5) < 0.16)
            & (((u * 5.0) % 1.0) > 0.12) & (((u * 5.0) % 1.0) < 0.76)
        ).astype(np.float32)
        hi_col = (u > 0.74) & (u < 0.92)
        put(3, 1, np.stack([
            0.04 + 0.45 * bdr + 0.68 * hdr * (1 - 0.8 * t7) + 0.22 * grid + np.where(hi_col, 0.78, 0.22) * cell_bars,
            0.06 + 0.56 * bdr + 0.58 * hdr * (1 - 0.8 * t7) + 0.40 * grid + np.where(hi_col, 0.52, 0.66) * cell_bars,
            0.09 + 0.66 * bdr + 0.22 * hdr * (1 - 0.8 * t7) + 0.48 * grid + np.where(hi_col, 0.14, 0.74) * cell_bars,
        ], axis=-1))

        # 2x2 box downsample 2048x1024 -> 1024x512 POT (crisp 2x MSAA, <= 1024px budget, full PBR!)
        atlas_ds = np.clip(
            0.25 * (atlas[0::2, 0::2, :] + atlas[0::2, 1::2, :] + atlas[1::2, 0::2, :] + atlas[1::2, 1::2, :]),
            0.0,
            0.80,
        ).astype(np.float32)
        em = np.clip(atlas_ds * 0.70, 0.0, 0.62).astype(np.float32)
        dh, dw = atlas_ds.shape[0], atlas_ds.shape[1]
        dy_s, dx_s = np.mgrid[0:dh, 0:dw].astype(np.float32)
        u_tile = (dx_s % 256.0) / 256.0
        v_tile = (dy_s % 256.0) / 256.0
        bezel_s = ((u_tile < 0.03) | (u_tile > 0.97) | (v_tile < 0.03) | (v_tile > 0.97)).astype(np.float32)
        h_scr = np.clip(0.46 + 0.34 * bezel_s + 0.04 * np.sin(dy_s * math.pi) * (1.0 - bezel_s), 0.0, 1.0)
        orm_scr = np.stack([
            np.clip(0.96 - 0.16 * bezel_s, 0.72, 1.0),
            np.clip(0.14 + 0.34 * bezel_s + 0.04 * np.abs(np.sin(dy_s * 0.5)), 0.10, 0.58),
            np.clip(0.06 + 0.56 * bezel_s, 0.04, 0.70),
        ], axis=-1).astype(np.float32)
        return make_pbr_mat(
            "dc_screen_atlas", self.tmp_dir, atlas_ds, normal=height_to_normal(h_scr, 2.2), orm=orm_scr,
            emissive=em, emissive_strength=0.70,
            double_sided=False,
            extras={"pulse_hz": 0.30, "emissive_boost": 1.0},
        )


def _dc_tile_uv(col_i: int, row_i: int) -> tuple[float, float, float, float]:
    """Returns safe UV rect `(u0, v0, u1, v1)` for tile `(col_i in 0..3, row_i in 0..1)` in `dc_screen_atlas`.
    NOTE: Image row 0 is top -> V in [0.5, 1.0]; row 1 is bottom -> V in [0.0, 0.5]!"""
    u0 = col_i * 0.25 + 0.004
    u1 = (col_i + 1) * 0.25 - 0.004
    if row_i == 0:
        v0, v1 = 0.504, 0.996
    else:
        v0, v1 = 0.004, 0.496
    return (u0, v0, u1, v1)


def _art_tile_uv(col_i: int, row_i: int) -> tuple[float, float, float, float]:
    """UV rect for 3x2 fine-art atlas (`col_i in 0..2`, `row_i in 0..1`)."""
    u0 = col_i / 3.0 + 0.004
    u1 = (col_i + 1) / 3.0 - 0.004
    v0, v1 = (0.504, 0.996) if row_i == 0 else (0.004, 0.496)
    return (u0, v0, u1, v1)


def _poster_tile_uv(col_i: int, row_i: int) -> tuple[float, float, float, float]:
    u0 = col_i * 0.5 + 0.006
    u1 = (col_i + 1) * 0.5 - 0.006
    v0, v1 = (0.506, 0.994) if row_i == 0 else (0.006, 0.494)
    return (u0, v0, u1, v1)


# ==============================================================================
# 4. BUILDER 1: `pr_cz_bowing_statue.glb` (`[models] plc_statue1`)
#    Iconic Kneeling Prostrate Tribute Statue — Museum-Grade Sculpted Corinthian Bronze
#    & 24k Gold-Leaf Inlay on Stepped Nero Marquina Dark-Marble Plinth!
#    Matches exact vanilla footprint X=[-0.62,0.54], Y=[-0.86,0.76], Z=[0.0,1.71], facing +Y!
# ==============================================================================

def build_cz_bowing_statue(c: CzerkaMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()   # Nero Marquina stepped dark-veined marble plinth
    bm_bz = bmesh.new()   # Smooth sculpted patinated Corinthian dark bronze figure
    bm_gd = bmesh.new()   # Gleaming 24k gold-leaf inlays, diadem, torc, sash & plinth trim

    # === 1. STEPPED MUSEUM NERO MARQUINA MARBLE & 24K GOLD PLINTH (Z = 0.00 .. 0.46 m) ===
    # Base tier + fluted bronze corner feet + stepped marble moldings
    add_beveled_box(bm_mb, (-0.04, -0.05, 0.055), (1.18, 1.62, 0.11), bevel=0.018)
    add_beveled_box(bm_gd, (-0.04, -0.05, 0.120), (1.12, 1.56, 0.028), bevel=0.006)
    add_beveled_box(bm_mb, (-0.04, -0.05, 0.265), (1.04, 1.48, 0.27), bevel=0.016)
    # Recessed gilded brass frieze panels around plinth sides + engraved Aurebesh front plaque (+Y)!
    for sy_s in (-1.0, 1.0):
        add_beveled_box(bm_gd, (-0.04, -0.05 + sy_s * 0.742, 0.265), (0.68, 0.018, 0.15), bevel=0.005)
    for sx_s in (-1.0, 1.0):
        add_beveled_box(bm_gd, (-0.04 + sx_s * 0.522, -0.05, 0.265), (0.018, 1.06, 0.15), bevel=0.005)
    # Upper overhanging altar cap slab (Z = 0.40 .. 0.46 m)
    add_beveled_box(bm_gd, (-0.04, -0.05, 0.408), (1.10, 1.54, 0.024), bevel=0.006)
    add_beveled_box(bm_mb, (-0.04, -0.05, 0.438), (1.12, 1.56, 0.044), bevel=0.010)

    # === 2. SCULPTED KNEELING BOWING TRIBUTE FIGURE (Z = 0.45 .. 1.68 m, facing +Y!) ===
    # Honors exact vanilla PLC_Statue1 prostrate kneeling silhouette:
    # knees tucked back at Y=-0.56..0.02, draped torso sweeping forward/up to arched upper back Z=1.60,
    # head bowed deeply downward toward +Y, arms reaching down with palms resting flat on the marble at Y=+0.52!
    cx = -0.04

    # Sculpted kneeling legs (continuous Frenet-frame centerline loft -> ZERO twisted rings, ZERO red backfaces!)
    for side in (-1.0, 1.0):
        # Shin resting back on marble plinth (-Y -> knee at Y=-0.04)
        shin_pts = [
            Vector((cx + side * 0.19, -0.64, 0.52)),
            Vector((cx + side * 0.20, -0.44, 0.54)),
            Vector((cx + side * 0.21, -0.22, 0.56)),
            Vector((cx + side * 0.21, -0.05, 0.60)),
        ]
        shin_r = [(0.072, 0.062), (0.095, 0.082), (0.112, 0.096), (0.118, 0.106)]
        s_rings = []
        for i, (sp, (rx, ry)) in enumerate(zip(shin_pts, shin_r)):
            tan = (shin_pts[min(i + 1, 3)] - shin_pts[max(i - 1, 0)]).normalized()
            f_v = Vector((1.0, 0.0, 0.0)).cross(tan).normalized()
            s_rings.append((sp, rx, ry, Vector((1.0, 0.0, 0.0)), f_v))
        add_lofted_tube_profile(bm_bz, s_rings, segs=18, uv_scale=1.6)
        # Sculpted rounded knee cap bridging shin seamlessly into rising thigh
        add_icosphere(bm_bz, (cx + side * 0.21, -0.04, 0.63), (0.120, 0.125, 0.115), subdiv=2)
        # Rising sculpted thigh sweeping smoothly up-back from knee (-0.06, Z=0.64) to hip (-0.34, Z=1.00)
        thigh_pts = [
            Vector((cx + side * 0.21, -0.06, 0.64)),
            Vector((cx + side * 0.20, -0.16, 0.77)),
            Vector((cx + side * 0.18, -0.26, 0.90)),
            Vector((cx + side * 0.15, -0.34, 1.01)),
        ]
        thigh_r = [(0.118, 0.112), (0.130, 0.122), (0.138, 0.130), (0.142, 0.135)]
        th_rings = []
        for i, (tp, (rx, ry)) in enumerate(zip(thigh_pts, thigh_r)):
            tan = (thigh_pts[min(i + 1, 3)] - thigh_pts[max(i - 1, 0)]).normalized()
            f_v = Vector((1.0, 0.0, 0.0)).cross(tan).normalized()
            th_rings.append((tp, rx, ry, Vector((1.0, 0.0, 0.0)), f_v))
        add_lofted_tube_profile(bm_bz, th_rings, segs=18, uv_scale=1.6)
        # Sculpted bronze sandal foot tucked behind
        add_icosphere(bm_bz, (cx + side * 0.18, -0.68, 0.52), (0.065, 0.11, 0.055), subdiv=2)
        # Gold-leaf ankle greave band
        add_torus_ring(bm_gd, (cx + side * 0.19, -0.57, 0.52), 0.082, 0.014, major_segs=18, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Sweeping arched ceremonial torso & draped mantle rising seamlessly from hips (-0.36, Z=0.96) up & forward to broad shoulders (+0.18, Z=1.52)!
    torso_pts = [
        Vector((cx, -0.40, 0.90)),
        Vector((cx, -0.32, 1.05)),
        Vector((cx, -0.18, 1.24)),
        Vector((cx, -0.02, 1.40)),
        Vector((cx, +0.16, 1.50)),
        Vector((cx, +0.30, 1.48)),
    ]
    torso_r = [(0.28, 0.20), (0.25, 0.18), (0.26, 0.18), (0.29, 0.19), (0.31, 0.18), (0.21, 0.14)]
    t_rings = []
    for i, (tp, (rx, ry)) in enumerate(zip(torso_pts, torso_r)):
        tan = (torso_pts[min(i + 1, 5)] - torso_pts[max(i - 1, 0)]).normalized()
        f_v = Vector((1.0, 0.0, 0.0)).cross(tan).normalized()
        t_rings.append((tp, rx, ry, Vector((1.0, 0.0, 0.0)), f_v))
    add_lofted_tube_profile(bm_bz, t_rings, segs=24, uv_scale=1.5)

    # Flowing sculpted ceremonial robe drapery curtain bridging hips seamlessly down to marble plinth!
    drape_rings = [
        (Vector((cx, -0.45, 0.47)), 0.35, 0.27, Vector((1, 0, 0)), Vector((0, 1, 0))),
        (Vector((cx, -0.43, 0.70)), 0.31, 0.23, Vector((1, 0, 0)), Vector((0, 1, 0))),
        (Vector((cx, -0.38, 0.94)), 0.28, 0.20, Vector((1, 0, 0)), Vector((0, 1, 0))),
    ]
    add_lofted_tube_profile(bm_bz, drape_rings, segs=24, uv_scale=1.5)

    # Gold-leaf waist sash, spine ceremonial braid & broad hammered-gold ceremonial collar torc!
    add_torus_ring(bm_gd, (cx, -0.26, 1.12), 0.22, 0.024, major_segs=24, minor_segs=10, rot_xyz=(-0.68, 0.0, 0.0))
    add_curved_cable(
        bm_gd,
        [(cx, -0.36, 1.10), (cx, -0.18, 1.38), (cx, +0.02, 1.59), (cx, +0.20, 1.66), (cx, +0.34, 1.57)],
        radius=0.024, segs=10,
    )
    add_torus_ring(bm_gd, (cx, +0.31, 1.46), 0.175, 0.028, major_segs=24, minor_segs=10, rot_xyz=(1.42, 0.0, 0.0))

    # Bowed ceremonial head & neck angled reverently down toward the marble altar (+Y / -Z)!
    neck_rings = [
        (Vector((cx, +0.27, 1.47)), 0.095, 0.095, Vector((1, 0, 0)), Vector((0, 0.3, -0.95)).normalized()),
        (Vector((cx, +0.38, 1.41)), 0.088, 0.088, Vector((1, 0, 0)), Vector((0, 0.4, -0.91)).normalized()),
    ]
    add_lofted_tube_profile(bm_bz, neck_rings, segs=16, uv_scale=2.0)
    # Sculpted classical head + brow crest + gilded ceremonial headdress/diadem!
    add_icosphere(bm_bz, (cx, +0.45, 1.34), (0.115, 0.145, 0.125), subdiv=3, rot_xyz=(0.65, 0.0, 0.0))
    # Sculpted serene jaw/chin & brow ridge
    add_icosphere(bm_bz, (cx, +0.49, 1.24), (0.072, 0.075, 0.072), subdiv=2)
    # Gleaming 24k gold ceremonial crown/diadem halo framing the bowed head!
    add_torus_ring(bm_gd, (cx, +0.44, 1.37), 0.122, 0.018, major_segs=24, minor_segs=8, rot_xyz=(0.65, 0.0, 0.0))
    add_beveled_box(bm_gd, (cx, +0.52, 1.42), (0.036, 0.040, 0.085), bevel=0.008, rot_xyz=(0.75, 0.0, 0.0))

    # Twin sculpted outstretched arms reaching down from shoulders onto the marble altar plinth (hands at Y=+0.52, Z=0.49)!
    for side in (-1.0, 1.0):
        # Sculpted shoulder deltoid cap
        add_icosphere(bm_bz, (cx + side * 0.30, +0.18, 1.48), (0.11, 0.11, 0.10), subdiv=2)
        # Gold-leaf shoulder pauldron trim ring
        add_torus_ring(bm_gd, (cx + side * 0.32, +0.20, 1.44), 0.095, 0.015, major_segs=18, minor_segs=8, rot_xyz=(0.4, side * 0.7, 0.0))
        # Smooth anatomical upper arm -> elbow -> forearm -> wrist
        arm_pts = [
            Vector((cx + side * 0.31, +0.20, 1.45)),
            Vector((cx + side * 0.38, +0.34, 1.18)),
            Vector((cx + side * 0.40, +0.42, 0.92)),
            Vector((cx + side * 0.37, +0.48, 0.68)),
            Vector((cx + side * 0.34, +0.52, 0.51)),
        ]
        arm_rads = [0.082, 0.072, 0.064, 0.056, 0.044]
        a_rings = []
        for i, (ap, ar) in enumerate(zip(arm_pts, arm_rads)):
            tan = (arm_pts[min(i + 1, 4)] - arm_pts[max(i - 1, 0)]).normalized()
            r_v = tan.cross(Vector((0, 1, 0)))
            r_v = r_v.normalized() if r_v.length > 1e-4 else Vector((1, 0, 0))
            f_v = r_v.cross(tan).normalized()
            a_rings.append((ap, ar, ar * 0.92, r_v, f_v))
        add_lofted_tube_profile(bm_bz, a_rings, segs=16, uv_scale=2.0)
        # Gold-leaf ceremonial bicep armlet & wrist cuff!
        add_torus_ring(bm_gd, tuple(arm_pts[1]), 0.076, 0.014, major_segs=18, minor_segs=8, rot_xyz=(0.45, 0.0, 0.0))
        add_torus_ring(bm_gd, tuple(arm_pts[3]), 0.060, 0.014, major_segs=18, minor_segs=8, rot_xyz=(0.25, 0.0, 0.0))
        # Sculpted palm & fingers pressed flat on the marble plinth in ritual obeisance
        add_beveled_box(bm_bz, (cx + side * 0.34, +0.58, 0.485), (0.105, 0.16, 0.044), bevel=0.012)
        for fi in range(-2, 3):
            add_beveled_box(bm_bz, (cx + side * 0.34 + fi * 0.020, +0.67, 0.478), (0.016, 0.075, 0.026), bevel=0.006, segs=1)

    objs = [
        make_clean_obj("statue_marble_plinth", bm_mb, c.get("lx_nero_marble"), smooth=False),
        make_clean_obj("statue_bronze_figure", bm_bz, c.get("lx_patina_bronze"), smooth=True),
        make_clean_obj("statue_gold_inlay", bm_gd, c.get("lx_gold_24k"), smooth=True),
    ]
    return [o for o in objs if o is not None]


# ==============================================================================
# 5. BUILDER 2: `pr_cz_cubicle_farm.glb` (`209teld` Brand-New Sterile Corporate Hell!)
# ==============================================================================

def build_cz_cubicle_farm(c: CzerkaMaterialCache) -> tuple[list[bpy.types.Object], list[list[float]]]:
    ax, ay, az = ANCHOR_CUBICLE

    def to_loc(wx: float, wy: float, wz: float = 0.0) -> tuple[float, float, float]:
        return (wx - ax, wy - ay, wz - az)

    bm_fab = bmesh.new()    # Woven sterile corporate acoustic partition fabric
    bm_alu = bmesh.new()    # Brushed anodized aluminum trim rails, H-posts, poles & cable trays
    bm_bas = bmesh.new()    # Dark-slate power/data kickboard baseboards & waste bins
    bm_gls = bmesh.new()    # Frosted translucent glass upper partition transoms
    bm_lam = bmesh.new()    # Clean matte corporate laminate hutches & counters
    bm_cab = bmesh.new()    # Sleek filing cabinet steel & copier/printer chassis
    bm_flr = bmesh.new()    # Cool-white fluorescent task & ceiling troffer light strips
    bm_pap = bmesh.new()    # Crisp flimsiplast memo stacks & crumpled bin balls
    bm_fbl = bmesh.new()    # Blue corporate dossier folders
    bm_fma = bmesh.new()    # Manila dossier folders
    bm_mug = bmesh.new()    # Glossy clean corporate caf mugs
    bm_caf = bmesh.new()    # Dark caf inside mugs
    bm_pst = bmesh.new()    # Bleak Czerka productivity plaques & pinned memo boards (recalc=False!)
    bm_scr = bmesh.new()    # Distinct desktop secondary slates & NE status console screens (recalc=False!)

    colliders: list[list[float]] = []

    def add_partition_wall(
        wx0: float, wy0: float, wx1: float, wy1: float,
        h_total: float = 1.48, thick: float = 0.072, frosted_top: bool = True,
    ) -> None:
        """Compound multi-part cubicle wall: dark power baseboard + woven acoustic panel +
        frosted glass transom + brushed aluminum top cap rail & end H-posts!"""
        dx, dy = wx1 - wx0, wy1 - wy0
        length = math.hypot(dx, dy)
        if length < 0.05:
            return
        yaw = math.atan2(dy, dx)
        mx, my = (wx0 + wx1) * 0.5, (wy0 + wy1) * 0.5
        # Power raceway baseboard (Z = 0.00..0.14)
        add_beveled_box(bm_bas, to_loc(mx, my, 0.07), (length, thick + 0.012, 0.14), bevel=0.006, segs=1, rot_xyz=(0, 0, yaw))
        # Main woven acoustic fabric body (Z = 0.14..1.20 if frosted else h_total-0.05)
        h_fab_top = 1.20 if frosted_top else (h_total - 0.045)
        add_beveled_box(bm_fab, to_loc(mx, my, (0.14 + h_fab_top) * 0.5), (length - 0.03, thick, h_fab_top - 0.14), bevel=0.006, segs=1, rot_xyz=(0, 0, yaw))
        # Mid aluminum horizontal belt rail
        add_beveled_box(bm_alu, to_loc(mx, my, h_fab_top + 0.014), (length, thick + 0.014, 0.028), bevel=0.004, segs=1, rot_xyz=(0, 0, yaw))
        if frosted_top:
            # Frosted privacy glass transom (Z = 1.23..1.44)
            add_beveled_box(bm_gls, to_loc(mx, my, 1.335), (length - 0.06, 0.016, 0.21), bevel=0.002, segs=1, rot_xyz=(0, 0, yaw))
        # Top anodized aluminum cap rail
        add_beveled_box(bm_alu, to_loc(mx, my, h_total - 0.020), (length + 0.02, thick + 0.016, 0.040), bevel=0.006, segs=1, rot_xyz=(0, 0, yaw))
        # Vertical aluminum corner H-posts at both ends
        for ex, ey in ((wx0, wy0), (wx1, wy1)):
            add_beveled_box(bm_alu, to_loc(ex, ey, h_total * 0.5), (thick + 0.016, thick + 0.016, h_total), bevel=0.006, segs=1)

    def add_cubicle_clutter(desk_x: float, desk_y: float, seed: int) -> None:
        """Populates one cubicle workstation with brand-new sterile corporate bureaucracy clutter:
        hutch shelf + fluorescent task bar, secondary angled Aurebesh data-slate, stacked datapads,
        flimsiplast dossiers, caf mug, overflowing waste bin, and pinned corporate quota plaque!
        Remember: PLC_exDesk is rotated 180 deg -> desktop top Z=0.828, built-in monitor at (X-0.68, Y+0.32, Z<=1.205)."""
        rng = np.random.default_rng(seed)
        spine_y = desk_y + 0.68

        # 1. Overhead cantilevered cubicle hutch shelf (Z = 1.24..1.28, clears corner monitor 1.205m!) + under-shelf cool-white fluorescent task light!
        add_beveled_box(bm_lam, to_loc(desk_x, spine_y - 0.17, 1.258), (2.10, 0.28, 0.032), bevel=0.005, segs=1)
        for bx in (-0.98, 0.98):
            add_beveled_box(bm_alu, to_loc(desk_x + bx, spine_y - 0.14, 1.18), (0.025, 0.24, 0.14), bevel=0.003, segs=1)
        # Under-shelf fluorescent task-light bar
        add_beveled_box(bm_alu, to_loc(desk_x + 0.08, spine_y - 0.10, 1.228), (1.42, 0.065, 0.026), bevel=0.003, segs=1)
        add_beveled_box(bm_flr, to_loc(desk_x + 0.08, spine_y - 0.10, 1.213), (1.36, 0.042, 0.012), bevel=0.002, segs=1)

        # Row of crisp standing corporate binders & flimsiplast folders neatly packed on top of hutch shelf (Z = 1.274..1.52)
        n_binders = int(rng.integers(5, 9))
        bx_cur = desk_x - 0.88
        for bi in range(n_binders):
            bw = float(rng.uniform(0.035, 0.055))
            bh = float(rng.uniform(0.22, 0.27))
            tgt = bm_fbl if (bi + seed) % 3 == 0 else (bm_fma if (bi + seed) % 3 == 1 else bm_cab)
            add_beveled_box(tgt, to_loc(bx_cur + bw * 0.5, spine_y - 0.16, 1.274 + bh * 0.5), (bw, 0.21, bh), bevel=0.003, segs=1)
            bx_cur += bw + 0.008
        # Horizontal archive box on right half of hutch shelf
        add_beveled_box(bm_cab, to_loc(desk_x + 0.62, spine_y - 0.16, 1.355), (0.44, 0.23, 0.16), bevel=0.006, segs=1)

        # 2. Bleak Czerka productivity plaque OR pinned memo board on inner acoustic wall (facing -Y toward seated worker!)
        pt_col = seed % 2
        pt_row = (seed // 2) % 2
        if pt_col == 1 and pt_row == 1:
            pt_col, pt_row = 0, 1  # Keep KPI live board for big walls; use quota/memos/efficiency in cubes
        add_beveled_box(bm_alu, to_loc(desk_x + 0.26, spine_y - 0.045, 1.04), (0.64, 0.016, 0.30), bevel=0.003, segs=1)
        add_uv_quad(bm_pst, to_loc(desk_x + 0.26, spine_y - 0.055, 1.04), 0.60, 0.26, rot_xyz=(0, 0, 0), uv_rect=_poster_tile_uv(pt_col, pt_row))

        # 3. Desktop Secondary Angled Star Wars Data-Slate Terminal (on open EAST desktop at X+0.46, Y+0.20, Z=0.83..1.07!)
        sl_x = desk_x + float(rng.uniform(0.36, 0.58))
        sl_y = desk_y + float(rng.uniform(0.16, 0.28))
        sl_yaw = float(rng.uniform(-0.26, -0.06))
        add_beveled_box(bm_bas, to_loc(sl_x, sl_y, 0.842), (0.20, 0.16, 0.024), bevel=0.004, segs=1, rot_xyz=(0, 0, sl_yaw))
        add_beveled_box(bm_alu, to_loc(sl_x, sl_y + 0.02, 0.90), (0.055, 0.04, 0.11), bevel=0.004, segs=1, rot_xyz=(0, 0, sl_yaw))
        scr_m = Matrix.Translation(Vector(to_loc(sl_x, sl_y, 1.00))) @ Euler((-0.18, 0.0, sl_yaw), "XYZ").to_matrix().to_4x4()
        add_beveled_box(bm_bas, to_loc(sl_x, sl_y, 1.00), (0.42, 0.032, 0.25), bevel=0.006, segs=1, rot_xyz=(-0.18, 0.0, sl_yaw))
        # Screen quad facing -Y in local slate frame!
        sc_p = scr_m @ Vector((0.0, -0.018, 0.0))
        tile_c, tile_r = [(3, 1), (1, 0), (2, 1), (0, 0)][seed % 4]
        add_uv_quad(bm_scr, (sc_p.x, sc_p.y, sc_p.z), 0.37, 0.20, rot_xyz=(-0.18, 0.0, sl_yaw), uv_rect=_dc_tile_uv(tile_c, tile_r))

        # 4. Crisp Flimsiplast Dossier & Memo Stacks + Datapad Pile on desktop (Z = 0.830 m!)
        n_stacks = int(rng.integers(2, 4))
        for si in range(n_stacks):
            px = desk_x + float(rng.uniform(-0.22, 0.86))
            py = desk_y + float(rng.uniform(-0.24, 0.10))
            if abs(px - sl_x) < 0.24 and abs(py - sl_y) < 0.18:
                px = desk_x - 0.14
            z_cur = 0.830
            for layer in range(int(rng.integers(2, 5))):
                lyaw = float(rng.uniform(-0.22, 0.22))
                tgt = bm_pap if layer % 2 == 0 else (bm_fma if (seed + layer) % 2 == 0 else bm_fbl)
                add_beveled_box(tgt, to_loc(px, py, z_cur + 0.009), (0.24, 0.30, 0.016), bevel=0.002, segs=1, rot_xyz=(0, 0, lyaw))
                z_cur += 0.017
        # Angled handheld datapad resting on blotter center
        dp_x = desk_x + float(rng.uniform(-0.32, 0.08))
        dp_y = desk_y + float(rng.uniform(-0.24, -0.02))
        dp_yaw = float(rng.uniform(-0.45, 0.45))
        add_beveled_box(bm_bas, to_loc(dp_x, dp_y, 0.838), (0.16, 0.22, 0.016), bevel=0.003, segs=1, rot_xyz=(0, 0, dp_yaw))
        add_uv_quad(bm_scr, to_loc(dp_x, dp_y, 0.848), 0.125, 0.17, rot_xyz=(-math.pi * 0.5, 0.0, dp_yaw), uv_rect=_dc_tile_uv(1, 0))

        # 5. Clean Corporate Ceramic Caf Mug (with dark caf inside!)
        mx = desk_x + float(rng.uniform(0.68, 0.92))
        my = desk_y + float(rng.uniform(-0.32, -0.06))
        add_cylinder(bm_mug, to_loc(mx, my, 0.875), 0.042, 0.044, 0.095, segs=14)
        add_cylinder(bm_caf, to_loc(mx, my, 0.916), 0.036, 0.036, 0.014, segs=14)
        add_torus_ring(bm_mug, to_loc(mx + 0.044, my, 0.875), 0.024, 0.007, major_segs=12, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        # 6. Cylindrical Brushed-Metal Waste Bin overflowing with crumpled flimsiplast (tucked in east inner cubicle corner!)
        bx = desk_x + 0.96
        by = desk_y - 0.58
        add_cylinder(bm_bas, to_loc(bx, by, 0.175), 0.12, 0.15, 0.35, segs=14)
        add_torus_ring(bm_alu, to_loc(bx, by, 0.35), 0.15, 0.010, major_segs=14, minor_segs=6)
        for ci in range(4):
            ang = ci * 1.5 + seed
            add_icosphere(bm_pap, to_loc(bx + math.cos(ang) * 0.05, by + math.sin(ang) * 0.05, 0.34 + (ci % 2) * 0.035), (0.048, 0.042, 0.040), subdiv=1, rot_xyz=(ang, ci, 0))

    # === 1. BUILD ALL 8 MODULAR 3-DESK CUBICLE ROW BANKS (24 WORKSTATIONS!) ===
    seed_counter = 100
    for bank_name, rows, x_left, x_right in [
        ("WEST", EXDESK_ROWS_WEST, -1.28, 6.31),
        ("EAST", EXDESK_ROWS_EAST, 8.10, 15.78),
    ]:
        for ri, row in enumerate(rows):
            y_avg = sum(p[1] for p in row) / len(row)
            y_spine = y_avg + 0.66
            y_wing_back = y_avg - 0.58
            # Continuous east-west spine partition wall
            add_partition_wall(x_left, y_spine, x_right, y_spine, h_total=1.48, frosted_top=True)
            # 4 vertical divider wings (outer left, between col 0-1, between col 1-2, outer right)
            x_divs = [
                x_left,
                (row[0][0] + row[1][0]) * 0.5,
                (row[1][0] + row[2][0]) * 0.5,
                x_right,
            ]
            for xd in x_divs:
                add_partition_wall(xd, y_spine, xd, y_wing_back, h_total=1.48, frosted_top=True)
            # Populate all 3 desks in this row!
            for cx, cy in row:
                add_cubicle_clutter(cx, cy, seed_counter)
                seed_counter += 1
            # Emit 1 tight GLB-local collider OBB per 3-desk row bank (protects spine + wing walls + desks!)
            # Stops at y_wing_back (-0.58) so chairs & back aisles stay 100% passable, flush to x_left/x_right!
            bx_c = (x_left + x_right) * 0.5 - ax
            by_c = (y_spine + y_wing_back) * 0.5 - ay
            bhx = (x_right - x_left) * 0.5 + 0.01
            bhy = (y_spine - y_wing_back) * 0.5 + 0.01
            colliders.append([round(bx_c, 3), round(by_c, 3), round(bhx, 3), round(bhy, 3), 0.0, 0.0, 1.55])

        # Vertical anodized aluminum power/data drop-poles rising from mid-bank spine intersections to ceiling trays!
        for pole_x in (x_left + 2.50, x_right - 2.50):
            for ri in (0, 2):
                py_s = rows[ri][1][1] + 0.68
                add_beveled_box(bm_alu, to_loc(pole_x, py_s, 2.68), (0.075, 0.075, 2.46), bevel=0.008, segs=1)

    # === 2. OVERHEAD SUSPENDED FLUORESCENT TROFFER & UTILITY CABLE-TRAY GRID (Z = 3.15 .. 3.95 m) ===
    for bank_x0, bank_x1 in ((-1.10, 6.20), (8.25, 15.65)):
        bx_mid = (bank_x0 + bank_x1) * 0.5
        bw = bank_x1 - bank_x0
        for row_y in (-41.7, -44.2, -46.8, -49.6):
            # Harsh suspended fluorescent light housing & twin cool-white tubes
            add_beveled_box(bm_alu, to_loc(bx_mid, row_y, 3.24), (bw, 0.34, 0.065), bevel=0.008, segs=1)
            for ty in (-0.09, 0.09):
                add_beveled_box(bm_flr, to_loc(bx_mid, row_y + ty, 3.204), (bw - 0.16, 0.06, 0.018), bevel=0.002, segs=1)
            # Ceiling suspension drop rods up to Z=3.95
            for rx in (bank_x0 + 0.6, bx_mid, bank_x1 - 0.6):
                add_cylinder(bm_alu, to_loc(rx, row_y, 3.60), 0.014, 0.014, 0.70, segs=8)
        # Longitudinal overhead utility data-cable ladder tray running north-south down bank center!
        add_beveled_box(bm_bas, to_loc(bx_mid, -45.6, 3.44), (0.42, 9.60, 0.045), bevel=0.005, segs=1)
        for ry in np.linspace(-50.2, -41.0, 14):
            add_beveled_box(bm_alu, to_loc(bx_mid, float(ry), 3.465), (0.40, 0.035, 0.025), bevel=0.003, segs=1)

    # === 3. NE CORPORATE FILING / COPY / CAF BREAK STATION (`X=[24.6, 28.2], Y=[-41.5, -39.0]`) ===
    # Sleek L-shaped counter + copy/holo-printer + caf dispenser + water cooler + 4 tall filing cabinets!
    # Verified >= 2.5m from DrdAstro (23.06,-43.20), >= 7.5m from Door_21 (16.70,-37.63)!
    # North counter bank (`X = 24.7..28.1, Y = -39.28`)
    add_beveled_box(bm_cab, to_loc(26.40, -39.26, 0.45), (3.40, 0.68, 0.90), bevel=0.012)
    add_beveled_box(bm_lam, to_loc(26.40, -39.26, 0.92), (3.46, 0.74, 0.045), bevel=0.008)
    # Corporate flimsiplast holo-copier / printer machine (`X=25.4, Y=-39.26, Z=0.94..1.42`)
    add_beveled_box(bm_cab, to_loc(25.40, -39.26, 1.14), (0.86, 0.56, 0.40), bevel=0.012)
    add_beveled_box(bm_bas, to_loc(25.40, -39.26, 1.36), (0.78, 0.48, 0.055), bevel=0.008)
    add_beveled_box(bm_pap, to_loc(25.92, -39.26, 1.12), (0.24, 0.30, 0.045), bevel=0.003, segs=1)
    # Sterile Corporate Caf-Maker Station + stack of clean mugs (`X=26.95, Y=-39.26`)
    add_beveled_box(bm_bas, to_loc(26.95, -39.22, 1.16), (0.48, 0.38, 0.44), bevel=0.010)
    add_beveled_box(bm_alu, to_loc(26.95, -39.42, 1.24), (0.40, 0.04, 0.24), bevel=0.005)
    add_cylinder(bm_caf, to_loc(26.95, -39.32, 1.04), 0.085, 0.095, 0.16, segs=14)
    for mx_off in (-0.34, -0.22, 0.30, 0.42):
        add_cylinder(bm_mug, to_loc(26.95 + mx_off, -39.38, 0.99), 0.040, 0.042, 0.092, segs=12)
    # Tall chilled water-cooler dispenser (`X=27.85, Y=-39.30, Z=0.0..1.48`)
    add_beveled_box(bm_lam, to_loc(27.85, -39.30, 0.50), (0.42, 0.42, 1.00), bevel=0.010)
    add_cylinder(bm_gls, to_loc(27.85, -39.30, 1.24), 0.16, 0.14, 0.46, segs=18)
    # East wall filing bank (`X=28.08, Y=-40.1..-41.4, Z=0..1.35`)
    for fy in (-40.15, -40.75, -41.35):
        add_beveled_box(bm_cab, to_loc(28.08, fy, 0.68), (0.64, 0.56, 1.36), bevel=0.010)
        for dz in (0.28, 0.68, 1.08):
            add_beveled_box(bm_alu, to_loc(27.74, fy, dz), (0.028, 0.26, 0.028), bevel=0.004, segs=1)
    # NE station colliders
    colliders.append([round(26.40 - ax, 3), round(-39.26 - ay, 3), 1.75, 0.42, 0.0, 0.0, 1.50])
    colliders.append([round(28.08 - ax, 3), round(-40.75 - ay, 3), 0.36, 0.95, 0.0, 0.0, 1.40])

    # === 4. NORTH & WEST WALL CORPORATE KPI TELEMETRY BOARDS + 3-SCREEN STATUS KIOSK ===
    # North wall live KPI board (`X=22.0, Y=-38.92, Z=1.85`, facing -Y) + recessed 3-screen Czerka ops console (`X=22.0, Y=-39.22`)
    add_beveled_box(bm_alu, to_loc(22.0, -38.92, 2.02), (2.56, 0.06, 1.16), bevel=0.010)
    add_uv_quad(bm_pst, to_loc(22.0, -38.96, 2.02), 2.42, 1.02, rot_xyz=(0, 0, 0), uv_rect=_poster_tile_uv(1, 1))
    # West wall corporate quota propaganda plaques (`X=-1.30`, facing +X -> Rz(+pi/2) maps -Y -> +X!)
    for wy, (pc, pr) in ((-41.7, (0, 0)), (-45.5, (0, 1)), (-49.6, (1, 0))):
        add_beveled_box(bm_alu, to_loc(-1.30, wy, 2.15), (0.05, 1.84, 0.94), bevel=0.008)
        add_uv_quad(bm_pst, to_loc(-1.26, wy, 2.15), 1.72, 0.82, rot_xyz=(0, 0, math.pi * 0.5), uv_rect=_poster_tile_uv(pc, pr))

    assert_colliders_clear("pr_cz_cubicle_farm", ANCHOR_CUBICLE, colliders)

    objs = [
        make_clean_obj("cz_cube_fabric", bm_fab, c.get("cz_acoustic_fabric")),
        make_clean_obj("cz_cube_alum", bm_alu, c.get("cz_alum_rail")),
        make_clean_obj("cz_cube_base", bm_bas, c.get("cz_baseboard")),
        make_clean_obj("cz_cube_glass", bm_gls, c.get("cz_frosted_glass")),
        make_clean_obj("cz_cube_laminate", bm_lam, c.get("cz_laminate")),
        make_clean_obj("cz_cube_cabinet", bm_cab, c.get("cz_cabinet_steel")),
        make_clean_obj("cz_cube_fluor", bm_flr, c.get("cz_fluor_strip")),
        make_clean_obj("cz_cube_paper", bm_pap, c.get("cz_flimsi_paper")),
        make_clean_obj("cz_cube_fblue", bm_fbl, c.get("cz_folder_blue")),
        make_clean_obj("cz_cube_fmanila", bm_fma, c.get("cz_folder_manila")),
        make_clean_obj("cz_cube_mug", bm_mug, c.get("cz_mug_ceramic"), smooth=True),
        make_clean_obj("cz_cube_caf", bm_caf, c.get("cz_caf_dark"), smooth=True),
        make_clean_obj("cz_cube_posters", bm_pst, c.get("cz_poster_atlas"), recalc=False),
        make_clean_obj("cz_cube_screens", bm_scr, c.get("dc_screen_atlas"), recalc=False),
    ]
    return [o for o in objs if o is not None], colliders


# ==============================================================================
# 6. BUILDER 3: `pr_cz_lorso_office.glb` (`209telv` — JANA LORSO'S MAGNIFICENT OFFICE!)
# ==============================================================================

def build_cz_lorso_office(c: CzerkaMaterialCache) -> tuple[list[bpy.types.Object], list[list[float]]]:
    ax, ay, az = ANCHOR_LORSO

    def to_loc(wx: float, wy: float, wz: float = 0.0) -> tuple[float, float, float]:
        return (wx - ax, wy - ay, wz - az)

    bm_wal = bmesh.new()   # Polished dark walnut & ebony paneling, credenzas, inner frame filets
    bm_mrb = bmesh.new()   # Glossy Nero Marquina dark marble pedestals & credenza tops
    bm_gld = bmesh.new()   # Gleaming brushed 24k antique gold (frames, trophies, picture lights, moldings!)
    bm_plt = bmesh.new()   # Mirror-polished platinum (Czerka Platinum Awards & crystal mounts!)
    bm_brz = bmesh.new()   # Patinated bronze (torchieres, orrery, Mandalorian mask details!)
    bm_cpt = bmesh.new()   # Plush dark-crimson & gold woven executive carpet runner
    bm_vlv = bmesh.new()   # Deep crimson museum display velvet pads
    bm_gls = bmesh.new()   # Crystal-clear museum vitrine glass (`BLEND`)
    bm_jad = bmesh.new()   # Carved Imperial Jade exotic bust sculpture
    bm_lap = bmesh.new()   # Royal Lapis & gold-flecked Naboo/Alderaanian amphora
    bm_lit = bmesh.new()   # Warm alabaster museum picture-light & torchiere glow
    bm_cry = bmesh.new()   # Luminous Corellian holo-crystal star-cluster sculpture
    bm_rak = bmesh.new()   # Subtle warm amber-crimson Rakatan hyper-prism core glow
    bm_art = bmesh.new()   # 6 High-Res Star Wars Fine-Art Oil Paintings (recalc=False!)

    colliders: list[list[float]] = []

    def add_ornate_painting(
        wx: float, wy: float, wz: float,
        art_w: float, art_h: float, facing_yaw: float,
        art_col: int, art_row: int,
    ) -> None:
        """Builds an INCREDIBLY ORNATE multi-tier carved gilded-bronze & ebony framed Star Wars painting
        with corner acanthus rosettes + cantilevered brass museum picture-light bar!
        `facing_yaw=0` faces `-Y`; `pi/2` faces `+X`; `pi` faces `+Y`."""
        m = Matrix.Translation(Vector(to_loc(wx, wy, wz))) @ Euler((0.0, 0.0, facing_yaw), "XYZ").to_matrix().to_4x4()

        def lp(x: float, y: float, z: float) -> tuple[float, float, float]:
            v = m @ Vector((x, y, z))
            return (v.x, v.y, v.z)

        fw, fh = art_w + 0.24, art_h + 0.24
        # 1. Outer stepped heavy carved 24k gold gallery frame (depth 0.085m)
        for sx in (-1.0, 1.0):
            add_beveled_box(bm_gld, lp(sx * (art_w * 0.5 + 0.075), -0.042, 0.0), (0.11, 0.088, fh), bevel=0.016, rot_xyz=(0, 0, facing_yaw))
            add_beveled_box(bm_gld, lp(sx * (art_w * 0.5 + 0.135), -0.028, 0.0), (0.042, 0.056, fh + 0.06), bevel=0.010, rot_xyz=(0, 0, facing_yaw))
        for sz in (-1.0, 1.0):
            add_beveled_box(bm_gld, lp(0.0, -0.042, sz * (art_h * 0.5 + 0.075)), (fw, 0.088, 0.11), bevel=0.016, rot_xyz=(0, 0, facing_yaw))
            add_beveled_box(bm_gld, lp(0.0, -0.028, sz * (art_h * 0.5 + 0.135)), (fw + 0.06, 0.056, 0.042), bevel=0.010, rot_xyz=(0, 0, facing_yaw))
        # 2. Recessed dark ebony inner gallery filet + inner gold lip
        for sx in (-1.0, 1.0):
            add_beveled_box(bm_wal, lp(sx * (art_w * 0.5 + 0.022), -0.052, 0.0), (0.042, 0.045, art_h + 0.08), bevel=0.006, rot_xyz=(0, 0, facing_yaw))
        for sz in (-1.0, 1.0):
            add_beveled_box(bm_wal, lp(0.0, -0.052, sz * (art_h * 0.5 + 0.022)), (art_w + 0.08, 0.045, 0.042), bevel=0.006, rot_xyz=(0, 0, facing_yaw))
        # 3. Sculpted gilded corner rosettes & top crest medallion!
        for sx in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                add_beveled_box(bm_gld, lp(sx * (art_w * 0.5 + 0.088), -0.088, sz * (art_h * 0.5 + 0.088)), (0.14, 0.042, 0.14), bevel=0.018, rot_xyz=(0, 0, facing_yaw))
                add_icosphere(bm_gld, lp(sx * (art_w * 0.5 + 0.088), -0.106, sz * (art_h * 0.5 + 0.088)), (0.044, 0.024, 0.044), subdiv=2, rot_xyz=(0, 0, facing_yaw))
        # Center gilded top finial plaque
        add_beveled_box(bm_gld, lp(0.0, -0.086, art_h * 0.5 + 0.125), (0.28, 0.044, 0.085), bevel=0.014, rot_xyz=(0, 0, facing_yaw))
        # Solid backing panel behind canvas
        add_beveled_box(bm_wal, lp(0.0, -0.018, 0.0), (art_w + 0.02, 0.028, art_h + 0.02), bevel=0.002, segs=1, rot_xyz=(0, 0, facing_yaw))
        # 4. High-res oil-on-canvas painting quad (`y = -0.036`, proud of backing, recessed inside frame!)
        add_uv_quad(bm_art, lp(0.0, -0.036, 0.0), art_w, art_h, rot_xyz=(0, 0, facing_yaw), uv_rect=_art_tile_uv(art_col, art_row))
        # 5. Cantilevered 24k Gold Museum Picture-Light Bar above frame casting warm museum illumination!
        pl_z = art_h * 0.5 + 0.22
        for bx in (-art_w * 0.22, art_w * 0.22):
            add_tube_between(bm_gld, lp(bx, 0.0, pl_z - 0.04), lp(bx, -0.22, pl_z + 0.02), 0.012, segs=8)
        bar_w = min(art_w * 0.58, 1.05)
        add_cylinder(bm_gld, lp(0.0, -0.23, pl_z + 0.015), 0.026, 0.026, bar_w, segs=14, rot_xyz=(0.0, math.pi * 0.5, facing_yaw))
        add_beveled_box(bm_lit, lp(0.0, -0.225, pl_z - 0.008), (bar_w * 0.90, 0.024, 0.014), bevel=0.002, segs=1, rot_xyz=(0, 0, facing_yaw))

    def add_museum_vitrine(wx: float, wy: float, size_xy: float = 0.84, ped_h: float = 1.02, hood_h: float = 0.94) -> tuple[float, float, float]:
        """Builds a museum Nero Marquina marble + dark walnut + brushed 24k gold pedestal with
        crystal-clear `BLEND` glass display hood and slim brass corner mullions. Returns top-surface center."""
        # Stepped plinth base & marble column
        add_beveled_box(bm_mrb, to_loc(wx, wy, 0.05), (size_xy + 0.06, size_xy + 0.06, 0.10), bevel=0.014)
        add_beveled_box(bm_gld, to_loc(wx, wy, 0.112), (size_xy, size_xy, 0.024), bevel=0.005)
        add_beveled_box(bm_wal, to_loc(wx, wy, 0.54), (size_xy - 0.06, size_xy - 0.06, ped_h - 0.18), bevel=0.014)
        # Fluted gold side corner trim strips on pedestal
        hs = (size_xy - 0.06) * 0.5
        for sx in (-hs, hs):
            for sy in (-hs, hs):
                add_beveled_box(bm_gld, to_loc(wx + sx, wy + sy, 0.54), (0.032, 0.032, ped_h - 0.20), bevel=0.005)
        # Polished marble display deck + crimson velvet specimen pad
        add_beveled_box(bm_mrb, to_loc(wx, wy, ped_h - 0.035), (size_xy + 0.04, size_xy + 0.04, 0.07), bevel=0.012)
        add_beveled_box(bm_vlv, to_loc(wx, wy, ped_h + 0.012), (size_xy - 0.14, size_xy - 0.14, 0.024), bevel=0.006, segs=1)
        # Crystal-clear glass hood (`Z = ped_h .. ped_h + hood_h`) + slim 24k gold frame mullions & top light canopy!
        gh = size_xy - 0.06
        for sx in (-gh * 0.5, gh * 0.5):
            for sy in (-gh * 0.5, gh * 0.5):
                add_beveled_box(bm_gld, to_loc(wx + sx, wy + sy, ped_h + hood_h * 0.5), (0.022, 0.022, hood_h), bevel=0.004, segs=1)
        # 4 thin glass panes + top glass cap
        for sx in (-1.0, 1.0):
            add_beveled_box(bm_gls, to_loc(wx + sx * gh * 0.5, wy, ped_h + hood_h * 0.5), (0.010, gh - 0.02, hood_h - 0.04), bevel=0.001, segs=1)
        for sy in (-1.0, 1.0):
            add_beveled_box(bm_gls, to_loc(wx, wy + sy * gh * 0.5, ped_h + hood_h * 0.5), (gh - 0.02, 0.010, hood_h - 0.04), bevel=0.001, segs=1)
        # Top gilded gallery light hood
        add_beveled_box(bm_gld, to_loc(wx, wy, ped_h + hood_h + 0.022), (size_xy + 0.02, size_xy + 0.02, 0.048), bevel=0.010)
        add_beveled_box(bm_lit, to_loc(wx, wy, ped_h + hood_h - 0.005), (gh - 0.16, gh - 0.16, 0.014), bevel=0.002, segs=1)
        colliders.append([round(wx - ax, 3), round(wy - ay, 3), round(size_xy * 0.5 + 0.04, 3), round(size_xy * 0.5 + 0.04, 3), 0.0, 0.0, round(ped_h + hood_h, 3)])
        return (wx, wy, ped_h + 0.024)

    def add_sculpture_pedestal(wx: float, wy: float, size_xy: float = 0.66, ped_h: float = 1.05) -> tuple[float, float, float]:
        add_beveled_box(bm_mrb, to_loc(wx, wy, 0.055), (size_xy + 0.08, size_xy + 0.08, 0.11), bevel=0.016)
        add_beveled_box(bm_gld, to_loc(wx, wy, 0.122), (size_xy + 0.02, size_xy + 0.02, 0.024), bevel=0.005)
        add_beveled_box(bm_mrb, to_loc(wx, wy, 0.56), (size_xy - 0.08, size_xy - 0.08, ped_h - 0.20), bevel=0.014)
        add_beveled_box(bm_gld, to_loc(wx, wy, ped_h - 0.075), (size_xy + 0.02, size_xy + 0.02, 0.026), bevel=0.005)
        add_beveled_box(bm_mrb, to_loc(wx, wy, ped_h - 0.03), (size_xy + 0.06, size_xy + 0.06, 0.065), bevel=0.012)
        colliders.append([round(wx - ax, 3), round(wy - ay, 3), round(size_xy * 0.5 + 0.05, 3), round(size_xy * 0.5 + 0.05, 3), 0.0, 0.0, 1.85])
        return (wx, wy, ped_h + 0.002)

    # === 1. RICH POLISHED WALNUT & GOLD-MOLDED EXECUTIVE ARCHITECTURAL WALL PANELING ===
    # North Gallery Wall (`Y = -20.84, X = [-16.6, -8.2]`)
    add_beveled_box(bm_wal, to_loc(-12.40, -20.86, 1.72), (8.40, 0.08, 3.44), bevel=0.012)
    add_beveled_box(bm_gld, to_loc(-12.40, -20.91, 0.12), (8.42, 0.04, 0.045), bevel=0.006)
    add_beveled_box(bm_gld, to_loc(-12.40, -20.91, 3.42), (8.42, 0.06, 0.065), bevel=0.008)
    for px in (-16.55, -14.40, -10.40, -8.25):
        add_beveled_box(bm_wal, to_loc(px, -20.93, 1.72), (0.16, 0.12, 3.42), bevel=0.014)
        add_beveled_box(bm_gld, to_loc(px, -20.995, 1.72), (0.045, 0.025, 3.24), bevel=0.005)
    # West Gallery Flank Paneling (NW: Y=[-25.4,-21.7] and SW: Y=[-35.8,-32.0], flanking bowing statues & CzSign!)
    for y_mid, y_len in ((-23.55, 3.70), (-33.90, 3.80)):
        add_beveled_box(bm_wal, to_loc(-16.96, y_mid, 1.72), (0.08, y_len, 3.44), bevel=0.012)
        add_beveled_box(bm_gld, to_loc(-16.91, y_mid, 0.12), (0.04, y_len + 0.02, 0.045), bevel=0.006)
        add_beveled_box(bm_gld, to_loc(-16.91, y_mid, 3.42), (0.06, y_len + 0.02, 0.065), bevel=0.008)

    # === 2. GRAND BACKLIT OBSIDIAN & GOLD CZERKA TROPHY CREDENZA (`X = -12.40, Y = -21.28`) ===
    # Holds 7 Gleaming Brushed-Gold & Mirror-Platinum Czerka Performance Trophies!
    cx_t, cy_t = -12.40, -21.28
    add_beveled_box(bm_mrb, to_loc(cx_t, cy_t, 0.045), (3.58, 0.72, 0.09), bevel=0.014)
    add_beveled_box(bm_wal, to_loc(cx_t, cy_t, 0.48), (3.48, 0.66, 0.80), bevel=0.016)
    # 4 recessed walnut cabinet doors w/ 24k gold vertical pulls & framing trim
    for di in range(4):
        dx = cx_t - 1.26 + di * 0.84
        add_beveled_box(bm_gld, to_loc(dx, cy_t - 0.335, 0.48), (0.72, 0.018, 0.64), bevel=0.005)
        add_beveled_box(bm_wal, to_loc(dx, cy_t - 0.342, 0.48), (0.66, 0.018, 0.58), bevel=0.006)
        add_cylinder(bm_gld, to_loc(dx + 0.24, cy_t - 0.362, 0.48), 0.012, 0.012, 0.24, segs=10)
    # Glossy Nero Marquina marble credenza top (Z = 0.88..0.94) + backlit display riser & overhead museum shelf canopy!
    add_beveled_box(bm_mrb, to_loc(cx_t, cy_t, 0.91), (3.62, 0.76, 0.065), bevel=0.012)
    add_beveled_box(bm_mrb, to_loc(cx_t, cy_t + 0.14, 0.99), (3.34, 0.36, 0.10), bevel=0.010)
    # Backlit warm museum trophy canopy floating at Z=1.68 above the trophies!
    add_beveled_box(bm_wal, to_loc(cx_t, cy_t + 0.10, 1.70), (3.50, 0.48, 0.065), bevel=0.010)
    add_beveled_box(bm_gld, to_loc(cx_t, cy_t - 0.14, 1.70), (3.52, 0.032, 0.072), bevel=0.006)
    add_beveled_box(bm_lit, to_loc(cx_t, cy_t + 0.06, 1.662), (3.24, 0.16, 0.014), bevel=0.002, segs=1)
    colliders.append([round(cx_t - ax, 3), round(cy_t - ay, 3), 1.84, 0.42, 0.0, 0.0, 1.75])

    # --- 7 GLEAMING GOLD & MIRROR PLATINUM CZERKA PERFORMANCE TROPHIES ON CREDENZA (Z = 0.94 .. 1.60) ---
    # Trophy 1 (CENTER HERO, X=-12.40): Tall Faceted Mirror-Platinum "Executive of the Decade" Obelisk!
    tx, ty, tz = -12.40, cy_t + 0.12, 1.04
    add_beveled_box(bm_mrb, to_loc(tx, ty, tz + 0.045), (0.30, 0.26, 0.09), bevel=0.010)
    add_beveled_box(bm_gld, to_loc(tx, ty - 0.132, tz + 0.045), (0.18, 0.012, 0.045), bevel=0.002, segs=1)
    add_octa_prism(bm_plt, to_loc(tx, ty, tz + 0.27), (0.18, 0.18), 0.36, chamfer=0.35, bevel=0.008, top_scale=0.32)
    add_icosphere(bm_gld, to_loc(tx, ty, tz + 0.49), (0.065, 0.065, 0.095), subdiv=1)
    add_torus_ring(bm_gld, to_loc(tx, ty, tz + 0.36), 0.135, 0.014, major_segs=24, minor_segs=8, rot_xyz=(0.45, 0.35, 0.0))

    # Trophies 2 & 3 (FLANKING HEROES, X=-13.05 & -11.75): 24k Brushed-Gold Czerka Gear-Crescent Crest Sculptures!
    for tx, mat_main, mat_acc in ((-13.05, bm_gld, bm_plt), (-11.75, bm_gld, bm_plt)):
        add_beveled_box(bm_mrb, to_loc(tx, ty, tz + 0.04), (0.24, 0.22, 0.08), bevel=0.008)
        add_beveled_box(bm_gld, to_loc(tx, ty - 0.112, tz + 0.04), (0.14, 0.010, 0.036), bevel=0.002, segs=1)
        add_cylinder(mat_acc, to_loc(tx, ty, tz + 0.14), 0.038, 0.028, 0.12, segs=16)
        # Iconic vertical Czerka golden ring-crescent + central platinum star!
        add_torus_ring(mat_main, to_loc(tx, ty, tz + 0.32), 0.125, 0.024, major_segs=24, minor_segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_torus_ring(mat_acc, to_loc(tx, ty, tz + 0.32), 0.075, 0.014, major_segs=20, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_icosphere(mat_main, to_loc(tx, ty, tz + 0.32), (0.042, 0.028, 0.042), subdiv=1)

    # Trophies 4 & 5 (OUTER BACK ROW, X=-13.68 & -11.12): Mirror-Platinum & Gold Imperial Corporate Chalice Cups!
    for tx, cup_bm, trim_bm in ((-13.68, bm_plt, bm_gld), (-11.12, bm_gld, bm_plt)):
        add_beveled_box(bm_mrb, to_loc(tx, ty, tz + 0.035), (0.22, 0.20, 0.07), bevel=0.008)
        cup_prof = [(0.075, 0.0), (0.065, 0.04), (0.026, 0.09), (0.024, 0.17), (0.095, 0.23), (0.115, 0.34), (0.105, 0.39), (0.088, 0.39), (0.075, 0.26)]
        add_lathe(cup_bm, cup_prof, segs=24, center=to_loc(tx, ty, tz + 0.07))
        for side in (-1.0, 1.0):
            add_torus_ring(trim_bm, to_loc(tx + side * 0.11, ty, tz + 0.36), 0.048, 0.010, major_segs=16, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Trophies 6 & 7 (FRONT LOWER TIER, X=-13.42 & -11.38, Y=cy_t-0.16, Z=0.94): Tiered Platinum & Gold Star Plaques!
    for tx, plq_bm in ((-13.42, bm_plt), (-11.38, bm_gld)):
        add_beveled_box(bm_mrb, to_loc(tx, cy_t - 0.15, 0.965), (0.28, 0.14, 0.05), bevel=0.008)
        add_beveled_box(plq_bm, to_loc(tx, cy_t - 0.14, 1.15), (0.22, 0.032, 0.32), bevel=0.008, rot_xyz=(-0.12, 0.0, 0.0))
        add_torus_ring(bm_gld if plq_bm is bm_plt else bm_plt, to_loc(tx, cy_t - 0.16, 1.21), 0.062, 0.012, major_segs=18, minor_segs=6, rot_xyz=(math.pi * 0.5 - 0.12, 0.0, 0.0))

    # === 3. 3 GLASS-HOODED MUSEUM DISPLAY VITRINES WITH RARE GALACTIC COLLECTIBLES! ===
    # Vitrine 1 (NW, X=-15.40, Y=-21.42): ARCHAIC GILDED MANDALORIAN NEO-CRUSADER WAR-MASK!
    vx, vy, vz = add_museum_vitrine(-15.40, -21.42, size_xy=0.84)
    add_cylinder(bm_brz, to_loc(vx, vy, vz + 0.16), 0.09, 0.022, 0.32, segs=16)  # Display armature stand
    # Iconic Neo-Crusader Mandalorian domed war-helm w/ swept golden T-visor faceplate!
    add_icosphere(bm_gld, to_loc(vx, vy, vz + 0.44), (0.145, 0.165, 0.175), subdiv=3)
    add_beveled_box(bm_brz, to_loc(vx, vy - 0.145, vz + 0.43), (0.21, 0.045, 0.045), bevel=0.006, segs=1)  # T-visor horizontal brow
    add_beveled_box(bm_brz, to_loc(vx, vy - 0.150, vz + 0.35), (0.048, 0.045, 0.165), bevel=0.006, segs=1) # T-visor vertical stem
    add_beveled_box(bm_plt, to_loc(vx, vy - 0.04, vz + 0.60), (0.045, 0.24, 0.042), bevel=0.010)           # Platinum crest fin
    add_torus_ring(bm_gld, to_loc(vx, vy, vz + 0.26), 0.15, 0.022, major_segs=20, minor_segs=8)            # Ceremonial gorget collar

    # Vitrine 2 (NE-North, X=-9.40, Y=-21.42): ANCIENT RAKATAN / SITH OBSIDIAN & GOLD HYPER-PRISM ARTIFACT!
    vx, vy, vz = add_museum_vitrine(-9.40, -21.42, size_xy=0.84)
    add_octa_prism(bm_gld, to_loc(vx, vy, vz + 0.06), (0.28, 0.28), 0.12, chamfer=0.35, bevel=0.008)
    # 4 curved golden cradle prongs holding the levitating obsidian-gold pyramid/octahedron artifact!
    for ang_d in (45, 135, 225, 315):
        a = math.radians(ang_d)
        add_curved_cable(bm_gld, [to_loc(vx + math.cos(a) * 0.11, vy + math.sin(a) * 0.11, vz + 0.11), to_loc(vx + math.cos(a) * 0.16, vy + math.sin(a) * 0.16, vz + 0.28), to_loc(vx + math.cos(a) * 0.12, vy + math.sin(a) * 0.12, vz + 0.42)], 0.012, segs=8)
    # Double-pyramid obsidian-gold holocron prism w/ warm inner amber glow core!
    add_octa_prism(bm_mrb, to_loc(vx, vy, vz + 0.48), (0.26, 0.26), 0.24, chamfer=0.05, bevel=0.008, top_scale=0.05)
    add_octa_prism(bm_mrb, to_loc(vx, vy, vz + 0.24), (0.26, 0.26), 0.24, chamfer=0.05, bevel=0.008, top_scale=0.05, rot_xyz=(math.pi, 0.0, 0.0))
    add_torus_ring(bm_gld, to_loc(vx, vy, vz + 0.36), 0.185, 0.016, major_segs=16, minor_segs=8)
    add_icosphere(bm_rak, to_loc(vx, vy, vz + 0.36), (0.11, 0.11, 0.14), subdiv=1)

    # Vitrine 3 (SW Corner, X=-16.10, Y=-35.85): LUMINOUS CORELLIAN HOLO-CRYSTAL STAR-CLUSTER SCULPTURE!
    vx, vy, vz = add_museum_vitrine(-16.10, -35.85, size_xy=0.84)
    add_lathe(bm_plt, [(0.16, 0.0), (0.13, 0.06), (0.06, 0.12), (0.11, 0.17)], segs=24, center=to_loc(vx, vy, vz))
    # 7 radiating faceted luminous crystal spires emerging from platinum calyx!
    for ci, (rx_a, ry_a, h_c, r_c) in enumerate([
        (0.0, 0.0, 0.44, 0.055),
        (0.35, 0.15, 0.34, 0.042), (-0.32, 0.25, 0.36, 0.044),
        (0.22, -0.38, 0.30, 0.038), (-0.28, -0.26, 0.32, 0.040),
        (0.48, -0.10, 0.24, 0.032), (-0.12, 0.46, 0.26, 0.034),
    ]):
        add_octa_prism(bm_cry, to_loc(vx + math.sin(ry_a) * 0.08, vy - math.sin(rx_a) * 0.08, vz + 0.15 + h_c * 0.45), (r_c * 2.0, r_c * 2.0), h_c, chamfer=0.32, bevel=0.004, top_scale=0.12, rot_xyz=(rx_a, ry_a, ci * 0.6))
    add_torus_ring(bm_gld, to_loc(vx, vy, vz + 0.34), 0.21, 0.010, major_segs=24, minor_segs=6, rot_xyz=(0.55, 0.42, 0.0))

    # === 4. 2 EXOTIC FOREIGN SCULPTURES ON MUSEUM NERO MARQUINA PEDESTALS (West Gallery!) ===
    # Sculpture 1 (NW Gallery, X=-16.30, Y=-23.65, facing +X): CARVED IMPERIAL JADE & GOLD-FILIGREE CEREMONIAL BUST!
    px, py, pz = add_sculpture_pedestal(-16.30, -23.65, size_xy=0.66, ped_h=1.04)
    add_lathe(bm_gld, [(0.15, 0.0), (0.12, 0.05), (0.06, 0.11), (0.08, 0.15)], segs=20, center=to_loc(px, py, pz))
    # Draped emerald-jade classical shoulders, elongated regal neck & serene head + twin flowing ceremonial lekku/head-tresses!
    add_icosphere(bm_jad, to_loc(px, py, pz + 0.26), (0.16, 0.24, 0.14), subdiv=3)
    add_cylinder(bm_jad, to_loc(px, py, pz + 0.42), 0.068, 0.058, 0.16, segs=18)
    add_icosphere(bm_jad, to_loc(px + 0.02, py, pz + 0.57), (0.115, 0.105, 0.138), subdiv=3)
    # Regal sweeping ceremonial head-tails / crown crest arching gracefully back (-X) & down!
    for sy in (-1.0, 1.0):
        add_curved_cable(bm_jad, [to_loc(px - 0.02, py + sy * 0.06, pz + 0.64), to_loc(px - 0.14, py + sy * 0.11, pz + 0.54), to_loc(px - 0.16, py + sy * 0.14, pz + 0.34), to_loc(px - 0.08, py + sy * 0.16, pz + 0.18)], 0.034, segs=12)
        add_torus_ring(bm_gld, to_loc(px - 0.12, py + sy * 0.10, pz + 0.55), 0.040, 0.010, major_segs=14, minor_segs=6, rot_xyz=(0.5, 0.8, 0.0))
    # Gold-filigree royal headdress crown & collar torc!
    add_torus_ring(bm_gld, to_loc(px + 0.01, py, pz + 0.64), 0.110, 0.016, major_segs=22, minor_segs=8, rot_xyz=(0.0, -0.25, 0.0))
    add_torus_ring(bm_gld, to_loc(px, py, pz + 0.36), 0.105, 0.018, major_segs=22, minor_segs=8)

    # Sculpture 2 (SW Gallery, X=-16.30, Y=-33.85): TALL FLUTED LAPIS & 24K GOLD NABOO/ALDERAANIAN CEREMONIAL AMPHORA!
    px, py, pz = add_sculpture_pedestal(-16.30, -33.85, size_xy=0.66, ped_h=1.02)
    amph_prof = [
        (0.13, 0.00), (0.14, 0.04), (0.07, 0.09), (0.08, 0.16),
        (0.19, 0.32), (0.22, 0.48), (0.18, 0.62), (0.085, 0.72),
        (0.078, 0.82), (0.135, 0.90), (0.125, 0.93), (0.085, 0.92),
    ]
    add_lathe(bm_lap, amph_prof, segs=28, center=to_loc(px, py, pz))
    # 24k gold-filigree belly bands, foot collar & sweeping twin serpent handles!
    for gz, gr in ((0.05, 0.142), (0.48, 0.224), (0.64, 0.174), (0.91, 0.138)):
        add_torus_ring(bm_gld, to_loc(px, py, pz + gz), gr, 0.014, major_segs=28, minor_segs=8)
    for sy in (-1.0, 1.0):
        add_curved_cable(bm_gld, [to_loc(px, py + sy * 0.21, pz + 0.48), to_loc(px, py + sy * 0.28, pz + 0.66), to_loc(px, py + sy * 0.22, pz + 0.84), to_loc(px, py + sy * 0.10, pz + 0.86)], 0.018, segs=10)

    # === 5. 6 INCREDIBLY ORNATE GILDED FRAMED STAR WARS PAINTINGS ON ALL WALLS! ===
    # North Gallery Wall (facing -Y -> facing_yaw = 0.0!)
    add_ornate_painting(-12.40, -20.90, 2.52, 2.40, 1.28, 0.0, 0, 0)  # Center Hero: Coruscant Golden-Hour Spires
    add_ornate_painting(-15.40, -20.90, 2.66, 1.40, 1.04, 0.0, 1, 0)  # NW: Ringed Gas Giant & Nebula
    add_ornate_painting(-9.40,  -20.90, 2.66, 1.40, 1.04, 0.0, 2, 0)  # NE: Onderon Royal Iziz Citadel Twilight
    # West Gallery Flanks (facing +X -> facing_yaw = +pi/2!)
    add_ornate_painting(-16.92, -23.65, 2.46, 2.04, 1.20, math.pi * 0.5, 0, 1)  # NW: Alderaanian Alpine Palace
    add_ornate_painting(-16.92, -33.85, 2.46, 2.04, 1.20, math.pi * 0.5, 1, 1)  # SW: Nar Shaddaa / Core Dusk Towers
    # South-East Lounge Wall (facing +Y -> facing_yaw = pi!)
    add_ornate_painting(-5.40, -36.82, 2.28, 1.68, 1.12, math.pi, 2, 1)         # SE: Gilded Aurebesh Czerka Charter Tapestry

    # === 6. SOUTH-EAST EXECUTIVE SIDEBOARD CREDENZA + BRONZE STAR-CHART ORRERY & DECANTER (`X=-5.40, Y=-36.36`) ===
    sx_c, sy_c = -5.40, -36.36
    add_beveled_box(bm_mrb, to_loc(sx_c, sy_c, 0.045), (1.76, 0.62, 0.09), bevel=0.012)
    add_beveled_box(bm_wal, to_loc(sx_c, sy_c, 0.45), (1.68, 0.56, 0.74), bevel=0.014)
    add_beveled_box(bm_mrb, to_loc(sx_c, sy_c, 0.85), (1.80, 0.66, 0.065), bevel=0.012)
    for ox in (-0.42, 0.42):
        add_beveled_box(bm_gld, to_loc(sx_c + ox, sy_c + 0.285, 0.45), (0.68, 0.016, 0.56), bevel=0.005)
    # Bronze & 24k Gold Celestial Armillary Star-Chart Orrery (Z=0.88..1.48)
    ox, oy, oz = sx_c - 0.36, sy_c, 0.882
    add_lathe(bm_brz, [(0.14, 0.0), (0.11, 0.05), (0.045, 0.14), (0.055, 0.18)], segs=20, center=to_loc(ox, oy, oz))
    for rx_r, ry_r, rz_r, rad_r in [(0.3, 0.0, 0.0, 0.20), (0.85, 0.55, 0.2, 0.17), (1.35, -0.45, 0.7, 0.14)]:
        add_torus_ring(bm_gld, to_loc(ox, oy, oz + 0.36), rad_r, 0.011, major_segs=24, minor_segs=6, rot_xyz=(rx_r, ry_r, rz_r))
    add_icosphere(bm_plt, to_loc(ox, oy, oz + 0.36), (0.052, 0.052, 0.052), subdiv=2)
    # Crystal spirit decanter & twin 24k gold executive goblets on right half!
    dx_d = sx_c + 0.42
    add_beveled_box(bm_gld, to_loc(dx_d, sy_c, 0.892), (0.48, 0.34, 0.018), bevel=0.004)
    add_lathe(bm_gls, [(0.08, 0.0), (0.095, 0.10), (0.045, 0.18), (0.032, 0.25), (0.046, 0.28)], segs=18, center=to_loc(dx_d, sy_c + 0.04, 0.90))
    for gx in (-0.14, 0.14):
        add_lathe(bm_gld, [(0.038, 0.0), (0.012, 0.06), (0.045, 0.13), (0.042, 0.17)], segs=16, center=to_loc(dx_d + gx, sy_c - 0.06, 0.90))
    colliders.append([round(sx_c - ax, 3), round(sy_c - ay, 3), 0.94, 0.36, 0.0, 0.0, 1.48])

    # === 7. PLUSH DARK-CRIMSON & ANTIQUE-GOLD EXECUTIVE CARPET RUNNER + THRONE RUG (Z = 0.008 m, ZERO COLLIDER!) ===
    # Exact 1:1 [0..1] planar UVs so the antique-gold Aurebesh border frames each rug cleanly without tiling!
    add_carpet_rug(bm_cpt, to_loc(-9.40, -28.70, 0.008), 6.20, 3.40, thick_z=0.014)
    add_carpet_rug(bm_cpt, to_loc(-14.65, -28.70, 0.008), 4.00, 5.00, thick_z=0.014)

    # === 8. 4 ART-DECO BRONZE & WARM-ALABASTER EXECUTIVE CORNER UPLIGHT TORCHIERES ===
    for tx, ty in ((-16.48, -21.35), (-8.38, -21.35), (-16.52, -36.48), (-4.28, -36.48)):
        add_lathe(bm_brz, [(0.19, 0.0), (0.16, 0.06), (0.06, 0.14), (0.042, 1.88), (0.08, 1.96)], segs=18, center=to_loc(tx, ty, 0.0))
        add_torus_ring(bm_gld, to_loc(tx, ty, 0.95), 0.056, 0.012, major_segs=18, minor_segs=6)
        add_torus_ring(bm_gld, to_loc(tx, ty, 1.94), 0.088, 0.014, major_segs=18, minor_segs=6)
        # Fluted glowing alabaster uplight chalice shade (`Z = 1.96..2.28`)
        add_cylinder(bm_lit, to_loc(tx, ty, 2.12), 0.082, 0.21, 0.30, segs=20)
        add_torus_ring(bm_gld, to_loc(tx, ty, 2.27), 0.212, 0.012, major_segs=20, minor_segs=6)

    assert_colliders_clear("pr_cz_lorso_office", ANCHOR_LORSO, colliders)

    objs = [
        make_clean_obj("lorso_walnut", bm_wal, c.get("lx_walnut_ebony")),
        make_clean_obj("lorso_marble", bm_mrb, c.get("lx_nero_marble")),
        make_clean_obj("lorso_gold", bm_gld, c.get("lx_gold_24k"), smooth=True),
        make_clean_obj("lorso_platinum", bm_plt, c.get("lx_platinum_mirror"), smooth=True),
        make_clean_obj("lorso_bronze", bm_brz, c.get("lx_patina_bronze"), smooth=True),
        make_clean_obj("lorso_carpet", bm_cpt, c.get("lx_crimson_carpet")),
        make_clean_obj("lorso_velvet", bm_vlv, c.get("lx_velvet_crimson")),
        make_clean_obj("lorso_glass", bm_gls, c.get("lx_vitrine_glass")),
        make_clean_obj("lorso_jade", bm_jad, c.get("lx_imperial_jade"), smooth=True),
        make_clean_obj("lorso_lapis", bm_lap, c.get("lx_lapis_gold"), smooth=True),
        make_clean_obj("lorso_lights", bm_lit, c.get("lx_warm_alabaster"), smooth=True),
        make_clean_obj("lorso_crystal", bm_cry, c.get("lx_holo_crystal")),
        make_clean_obj("lorso_rakatan", bm_rak, c.get("lx_rakatan_glow"), smooth=True),
        make_clean_obj("lorso_paintings", bm_art, c.get("lx_art_atlas"), recalc=False),
    ]
    return [o for o in objs if o is not None], colliders


# ==============================================================================
# 7. BUILDER 4: `pr_cz_mainframe_datacenter.glb` (`209telw` — HIGH-END DATA CENTER!)
#    Keeps ALL existing ceiling-mounted cables (`mFrame89`, `mFrame21`, `mFrame98`, `mFrame12`)
#    100% intact and ties new server monoliths, cryo columns, overhead cable bundles, floor
#    raceways & 3D multi-screen telemetry walls seamlessly into that existing motif!
# ==============================================================================

def build_cz_mainframe_datacenter(c: CzerkaMaterialCache) -> tuple[list[bpy.types.Object], list[list[float]]]:
    ax, ay, az = ANCHOR_MAINFRAME

    def to_loc(wx: float, wy: float, wz: float = 0.0) -> tuple[float, float, float]:
        return (wx - ax, wy - ay, wz - az)

    bm_obs = bmesh.new()   # Obsidian/gunmetal blade server monolith chassis & bezels
    bm_stl = bmesh.new()   # Brushed durasteel rack rails, overhead ladder trays & floor ramps
    bm_cbk = bmesh.new()   # Heavy dark braided fiber/data cable bundles
    bm_cam = bmesh.new()   # High-voltage armored copper/amber power trunk cables
    bm_cry = bmesh.new()   # Glowing ice-cyan cryo-coolant sight glass columns
    bm_lcy = bmesh.new()   # Cyan server activity & fiber-optic LEDs
    bm_lam = bmesh.new()   # Amber server activity & warning LEDs
    bm_lem = bmesh.new()   # Emerald healthy-node server LEDs
    bm_scr = bmesh.new()   # Crisp 8-screen Star Wars Data Center telemetry wall panels (recalc=False!)

    colliders: list[list[float]] = []

    def add_blade_server_rack(wx: float, wy: float, facing_yaw: float, seed: int) -> None:
        """Compound multi-part 3951 BBY High-End Blade Server Monolith Rack (0.84w x 0.62d x 2.74h m).
        `facing_yaw=0` faces `-Y`; `+pi/2` faces `+X`; `-pi/2` faces `-X`."""
        m = Matrix.Translation(Vector(to_loc(wx, wy, 0.0))) @ Euler((0.0, 0.0, facing_yaw), "XYZ").to_matrix().to_4x4()

        def lp(x: float, y: float, z: float) -> tuple[float, float, float]:
            v = m @ Vector((x, y, z))
            return (v.x, v.y, v.z)

        # Heavy vibration-damped floor plinth & tall beveled obsidian cabinet
        add_beveled_box(bm_stl, lp(0.0, 0.0, 0.06), (0.84, 0.62, 0.12), bevel=0.010, rot_xyz=(0, 0, facing_yaw))
        add_beveled_box(bm_obs, lp(0.0, 0.02, 1.40), (0.80, 0.56, 2.58), bevel=0.016, rot_xyz=(0, 0, facing_yaw))
        # Twin brushed-durasteel vertical rack face-rails framing recessed server blades
        for sx in (-0.375, 0.375):
            add_beveled_box(bm_stl, lp(sx, -0.27, 1.40), (0.065, 0.06, 2.54), bevel=0.008, rot_xyz=(0, 0, facing_yaw))
        # 6 modular hot-swap blade server chassis drawers w/ cooling louvers & activity LED banks!
        for bi in range(6):
            bz = 0.36 + bi * 0.38
            add_beveled_box(bm_obs, lp(0.0, -0.265, bz), (0.66, 0.055, 0.32), bevel=0.006, rot_xyz=(0, 0, facing_yaw))
            add_louver_vent(bm_obs, bm_stl, lp(-0.08, -0.292, bz), 0.42, 0.18, depth=0.018, n_slats=4, rot_xyz=(0, 0, facing_yaw))
            # Brushed quick-pull blade handle on left
            add_beveled_box(bm_stl, lp(-0.315, -0.302, bz), (0.020, 0.024, 0.22), bevel=0.003, segs=1, rot_xyz=(0, 0, facing_yaw))
            # 3 Crisp multi-color status LEDs on right of each blade!
            for li, lbm in enumerate((bm_lcy, bm_lem if (bi + seed) % 3 != 0 else bm_lam, bm_lcy if (bi + seed) % 2 == 0 else bm_lem)):
                add_beveled_box(lbm, lp(0.20 + li * 0.042, -0.296, bz + 0.05), (0.024, 0.010, 0.016), bevel=0.002, segs=1, rot_xyz=(0, 0, facing_yaw))
            add_beveled_box(bm_lcy if bi % 2 == 0 else bm_lam, lp(0.24, -0.296, bz - 0.04), (0.10, 0.010, 0.014), bevel=0.002, segs=1, rot_xyz=(0, 0, facing_yaw))
        # Top armored cable-gland manifold collar (Z = 2.68..2.80) where heavy cables exit upward!
        add_beveled_box(bm_stl, lp(0.0, 0.02, 2.72), (0.76, 0.52, 0.08), bevel=0.010, rot_xyz=(0, 0, facing_yaw))
        for cx_g in (-0.22, 0.0, 0.22):
            add_cylinder(bm_obs, lp(cx_g, 0.02, 2.78), 0.068, 0.058, 0.10, segs=12)

    def add_cryo_column(wx: float, wy: float) -> None:
        """Tall high-end Star Wars Cryo-Coolant Mainframe Column (Z = 0..2.82 m) with glowing ice-cyan core."""
        add_octa_prism(bm_obs, to_loc(wx, wy, 0.18), (0.64, 0.64), 0.36, chamfer=0.35, bevel=0.012)
        add_cylinder(bm_cry, to_loc(wx, wy, 1.44), 0.21, 0.21, 2.16, segs=24)
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_beveled_box(bm_stl, to_loc(wx + math.cos(a) * 0.245, wy + math.sin(a) * 0.245, 1.44), (0.045, 0.055, 2.22), bevel=0.006, rot_xyz=(0, 0, a))
        for rz in (0.72, 1.44, 2.16):
            add_torus_ring(bm_obs, to_loc(wx, wy, rz), 0.245, 0.018, major_segs=24, minor_segs=8)
        add_octa_prism(bm_stl, to_loc(wx, wy, 2.66), (0.62, 0.62), 0.28, chamfer=0.35, bevel=0.012)

    def add_telemetry_tri_bank(
        wx: float, wy: float, z_ctr: float, facing_yaw: float,
        tiles: tuple[tuple[int, int], tuple[int, int], tuple[int, int]],
        width: float = 1.38, height: float = 0.94,
    ) -> None:
        """Upgraded 3D recessed multi-screen Star Wars telemetry display bezel replacing old blurry quads!
        3 distinct screens arranged in an asymmetrical Star Wars data-center mosaic (1 tall left + 2 stacked right)."""
        m = Matrix.Translation(Vector(to_loc(wx, wy, z_ctr))) @ Euler((0.0, 0.0, facing_yaw), "XYZ").to_matrix().to_4x4()

        def lp(x: float, y: float, z: float) -> tuple[float, float, float]:
            v = m @ Vector((x, y, z))
            return (v.x, v.y, v.z)

        # Sleek gunmetal armored bezel frame + brushed durasteel brow visor
        add_beveled_box(bm_obs, lp(0.0, 0.028, 0.0), (width, 0.075, height), bevel=0.012, rot_xyz=(0, 0, facing_yaw))
        add_beveled_box(bm_stl, lp(0.0, -0.020, height * 0.5 + 0.018), (width + 0.04, 0.14, 0.036), bevel=0.006, rot_xyz=(0, 0, facing_yaw))
        # Subtle status LED pips along brow
        for li, (lx, lbm) in enumerate(((-0.42, bm_lcy), (-0.34, bm_lem), (0.34, bm_lam), (0.42, bm_lcy))):
            add_beveled_box(lbm, lp(lx, -0.088, height * 0.5 + 0.018), (0.045, 0.012, 0.014), bevel=0.002, segs=1, rot_xyz=(0, 0, facing_yaw))
        # 3 Distinct Screen Quads cleanly proud of bezel front (`y = -0.013` in local space!)
        # Screen A (Left large): 54% width, 84% height
        sw_l = width * 0.50
        sh_l = height * 0.82
        add_uv_quad(bm_scr, lp(-width * 0.21, -0.014, 0.0), sw_l, sh_l, rot_xyz=(0, 0, facing_yaw), uv_rect=_dc_tile_uv(*tiles[0]))
        # Screen B (Right upper): 38% width, 39% height
        sw_r = width * 0.36
        sh_r = height * 0.38
        add_uv_quad(bm_scr, lp(+width * 0.27, -0.014, +height * 0.22), sw_r, sh_r, rot_xyz=(0, 0, facing_yaw), uv_rect=_dc_tile_uv(*tiles[1]))
        # Screen C (Right lower): 38% width, 39% height
        add_uv_quad(bm_scr, lp(+width * 0.27, -0.014, -height * 0.22), sw_r, sh_r, rot_xyz=(0, 0, facing_yaw), uv_rect=_dc_tile_uv(*tiles[2]))

    # === 1. 6 PERIMETER BLADE-SERVER MONOLITH & CRYO-COOLING BANKS (Strictly inside open wall pockets!) ===
    # NW Bank (facing +X -> yaw = +pi/2)
    add_blade_server_rack(-16.82, -39.85, math.pi * 0.5, 1)
    add_blade_server_rack(-16.82, -40.75, math.pi * 0.5, 2)
    colliders.append([round(-16.82 - ax, 3), round(-40.30 - ay, 3), 0.38, 0.92, 0.0, 0.0, 2.85])
    # West Mid-Alcove Cryo-Server Cluster (facing +X)
    add_blade_server_rack(-16.90, -45.48, math.pi * 0.5, 3)
    add_cryo_column(-16.90, -46.30)
    add_blade_server_rack(-16.90, -47.12, math.pi * 0.5, 4)
    colliders.append([round(-16.90 - ax, 3), round(-46.30 - ay, 3), 0.40, 1.28, 0.0, 0.0, 2.85])
    # SW Bank (facing +X)
    add_blade_server_rack(-16.82, -52.25, math.pi * 0.5, 5)
    add_blade_server_rack(-16.82, -53.15, math.pi * 0.5, 6)
    colliders.append([round(-16.82 - ax, 3), round(-52.70 - ay, 3), 0.38, 0.92, 0.0, 0.0, 2.85])

    # NE Bank (facing -X -> yaw = -pi/2)
    add_blade_server_rack(-3.18, -39.85, -math.pi * 0.5, 7)
    add_blade_server_rack(-3.18, -40.75, -math.pi * 0.5, 8)
    colliders.append([round(-3.18 - ax, 3), round(-40.30 - ay, 3), 0.38, 0.92, 0.0, 0.0, 2.85])
    # East Mid-Alcove Cryo-Server Cluster (facing -X)
    add_blade_server_rack(-3.10, -45.48, -math.pi * 0.5, 9)
    add_cryo_column(-3.10, -46.30)
    add_blade_server_rack(-3.10, -47.12, -math.pi * 0.5, 10)
    colliders.append([round(-3.10 - ax, 3), round(-46.30 - ay, 3), 0.40, 1.28, 0.0, 0.0, 2.85])
    # SE Bank (facing -X)
    add_blade_server_rack(-3.18, -52.25, -math.pi * 0.5, 11)
    add_blade_server_rack(-3.18, -53.15, -math.pi * 0.5, 12)
    colliders.append([round(-3.18 - ax, 3), round(-52.70 - ay, 3), 0.38, 0.92, 0.0, 0.0, 2.85])

    # === 2. OVERHEAD SUSPENDED OPEN-RUNG CABLE LADDER TRAYS & HEAVY BRAIDED CABLE BUNDLES ===
    # Cross-room open-rung overhead steel cable ladder trays at Z = 2.94m connecting W & E racks to central server islands!
    for ty in (-40.30, -46.30, -52.70):
        for rail_y in (-0.20, +0.20):
            add_beveled_box(bm_stl, to_loc(-10.00, ty + rail_y, 2.94), (13.40, 0.048, 0.065), bevel=0.006, segs=1)
        for rx in np.linspace(-16.4, -3.6, 22):
            add_beveled_box(bm_obs, to_loc(float(rx), ty, 2.93), (0.04, 0.40, 0.024), bevel=0.002, segs=1)
        for rx in (-15.0, -10.1, -5.2):
            add_cylinder(bm_stl, to_loc(rx, ty, 3.45), 0.016, 0.016, 1.00, segs=8)
    # Longitudinal open-rung overhead trays running N-S over the two central islands (`X=-12.48` & `X=-7.58`) tying right into mFrame89!
    for tx in (-12.48, -7.58):
        for rail_x in (-0.21, +0.21):
            add_beveled_box(bm_stl, to_loc(tx + rail_x, -46.30, 3.04), (0.048, 13.0, 0.065), bevel=0.006, segs=1)
        for ry in np.linspace(-52.4, -40.2, 20):
            add_beveled_box(bm_obs, to_loc(tx, float(ry), 3.03), (0.42, 0.04, 0.024), bevel=0.002, segs=1)

    # Heavy swept braided power (amber/copper) & fiber-data (obsidian braid) cable bundles arching from EVERY rack bank into overhead trays & down into central islands!
    cable_runs = [
        # West racks -> West central island overhead manifold
        ([(-16.82, -39.85, 2.78), (-16.65, -39.95, 3.02), (-14.80, -40.25, 3.00), (-12.60, -40.30, 3.12), (-12.50, -42.30, 3.08), (-12.50, -42.60, 2.42)], 0.042, bm_cbk),
        ([(-16.82, -40.75, 2.78), (-16.50, -40.55, 3.06), (-14.60, -40.35, 3.04), (-12.35, -40.40, 3.14), (-12.35, -42.40, 3.10), (-12.35, -42.75, 2.42)], 0.036, bm_cam),
        # West mid-alcove cryo-racks -> West central island core
        ([(-16.90, -45.48, 2.78), (-16.40, -45.90, 3.04), (-14.40, -46.22, 3.02), (-12.55, -46.25, 3.10), (-12.55, -46.25, 2.42)], 0.046, bm_cbk),
        ([(-16.90, -46.30, 2.78), (-16.30, -46.30, 3.12), (-14.40, -46.30, 3.08), (-12.40, -46.30, 3.16), (-10.10, -46.30, 3.24), (-7.65, -46.30, 3.16), (-7.65, -46.30, 2.42)], 0.044, bm_cam),
        ([(-16.90, -47.12, 2.78), (-16.40, -46.70, 3.04), (-14.40, -46.42, 3.02), (-12.48, -46.45, 3.10), (-12.48, -46.45, 2.42)], 0.038, bm_cbk),
        # SW racks -> Mainframe Core ceiling drop!
        ([(-16.82, -52.25, 2.78), (-16.40, -52.50, 3.04), (-13.60, -52.68, 3.02), (-10.35, -52.68, 3.12), (-10.35, -52.35, 2.60), (-10.35, -52.35, 1.65)], 0.044, bm_cbk),
        ([(-16.82, -53.15, 2.78), (-16.40, -52.85, 3.08), (-13.60, -52.80, 3.06), (-10.22, -52.78, 3.15), (-10.22, -52.42, 2.62), (-10.22, -52.42, 1.65)], 0.036, bm_cam),
        # East racks -> East central island overhead manifold
        ([(-3.18, -39.85, 2.78), (-3.45, -40.05, 3.02), (-5.40, -40.25, 3.00), (-7.50, -40.30, 3.12), (-7.50, -42.30, 3.08), (-7.50, -42.60, 2.42)], 0.042, bm_cbk),
        ([(-3.18, -40.75, 2.78), (-3.50, -40.55, 3.06), (-5.60, -40.35, 3.04), (-7.65, -40.40, 3.14), (-7.65, -42.40, 3.10), (-7.65, -42.75, 2.42)], 0.036, bm_cam),
        # East mid-alcove cryo-racks -> East central island core
        ([(-3.10, -45.48, 2.78), (-3.60, -45.90, 3.04), (-5.60, -46.22, 3.02), (-7.48, -46.25, 3.10), (-7.48, -46.25, 2.42)], 0.046, bm_cbk),
        ([(-3.10, -47.12, 2.78), (-3.60, -46.70, 3.04), (-5.60, -46.42, 3.02), (-7.58, -46.45, 3.10), (-7.58, -46.45, 2.42)], 0.038, bm_cbk),
        # SE racks -> Mainframe Core ceiling drop!
        ([(-3.18, -52.25, 2.78), (-3.60, -52.50, 3.04), (-6.60, -52.68, 3.02), (-9.85, -52.68, 3.12), (-9.85, -52.35, 2.60), (-9.85, -52.35, 1.65)], 0.044, bm_cbk),
        ([(-3.18, -53.15, 2.78), (-3.60, -52.85, 3.08), (-6.60, -52.80, 3.06), (-9.98, -52.78, 3.15), (-9.98, -52.42, 2.62), (-9.98, -52.42, 1.65)], 0.036, bm_cam),
        # Sweeping high overhead catenary data-trunk festoons linking the two central islands cleanly into the Mainframe Core ceiling!
        ([(-12.48, -48.60, 2.44), (-12.48, -49.20, 3.12), (-11.60, -50.80, 3.18), (-10.45, -52.25, 3.30), (-10.45, -52.25, 3.88)], 0.044, bm_cbk),
        ([(-7.58, -48.60, 2.44), (-7.58, -49.20, 3.12), (-8.50, -50.80, 3.18), (-9.75, -52.25, 3.30), (-9.75, -52.25, 3.88)], 0.044, bm_cbk),
    ]
    for pts, rad, target_bm in cable_runs:
        add_curved_cable(target_bm, [to_loc(*p) for p in pts], radius=rad, segs=10)

    # === 3. WALKABLE LOW-PROFILE FLOOR CABLE-MANAGEMENT RACEWAYS (Z = 0.0..0.020 m, ZERO COLLIDER!) ===
    def add_floor_raceway(x0: float, y0: float, x1: float, y1: float, w: float = 0.36) -> None:
        dx, dy = x1 - x0, y1 - y0
        length = math.hypot(dx, dy)
        yaw = math.atan2(dy, dx)
        mx, my = (x0 + x1) * 0.5, (y0 + y1) * 0.5
        add_beveled_box(bm_obs, to_loc(mx, my, 0.008), (length, w, 0.016), bevel=0.004, segs=1, rot_xyz=(0, 0, yaw))
        # Twin glowing cyan fiber-optic conduit channels embedded flush inside floor raceway!
        nx, ny = -dy / length, dx / length
        for off in (-w * 0.22, w * 0.22):
            add_beveled_box(bm_lcy, to_loc(mx + nx * off, my + ny * off, 0.017), (length - 0.08, 0.026, 0.004), bevel=0.001, segs=1, rot_xyz=(0, 0, yaw))

    add_floor_raceway(-16.50, -46.30, -13.10, -46.30, w=0.42)  # W Cryo -> W Island
    add_floor_raceway(-7.00, -46.30, -3.50, -46.30, w=0.42)    # E Island -> E Cryo
    add_floor_raceway(-11.00, -42.20, -11.00, -51.60, w=0.34)  # Center-W trunk -> Mainframe
    add_floor_raceway(-9.15, -42.20, -9.15, -51.60, w=0.34)    # Center-E trunk -> Mainframe
    add_floor_raceway(-16.40, -52.70, -11.10, -52.70, w=0.34)  # SW racks -> Mainframe
    add_floor_raceway(-9.05, -52.70, -3.60, -52.70, w=0.34)    # SE racks -> Mainframe

    # === 4. UPGRADED 3D RECESSED MULTI-SCREEN STAR WARS TELEMETRY DISPLAY BANKS ===
    # Replacing ALL 37 hidden blurry vanilla `TEL_Mon1`/`TEL_Mon2` quads w/ ZERO repeated adjacent screens!
    # 4A. Central Server Island North & South End-Caps (West & East Islands!)
    add_telemetry_tri_bank(-12.48, -42.10, 1.08, math.pi, ((0, 0), (1, 0), (2, 0)))   # W-Island North (faces +Y toward Door_23!)
    add_telemetry_tri_bank(-12.48, -48.96, 1.08, 0.0,     ((3, 0), (0, 1), (1, 1)))   # W-Island South (faces -Y toward Mainframe!)
    add_telemetry_tri_bank(-7.58,  -42.10, 1.08, math.pi, ((2, 1), (3, 1), (0, 0)))   # E-Island North (faces +Y toward Door_23!)
    add_telemetry_tri_bank(-7.58,  -48.96, 1.08, 0.0,     ((1, 0), (2, 0), (3, 0)))   # E-Island South (faces -Y toward Mainframe!)

    # 4B. 4 North & South Perimeter Wall Telemetry Bays
    add_telemetry_tri_bank(-14.32, -38.82, 1.08, 0.0,     ((0, 1), (2, 1), (1, 0)))   # NW Wall bay (faces -Y)
    add_telemetry_tri_bank(-6.42,  -38.82, 1.08, 0.0,     ((1, 1), (3, 0), (3, 1)))   # NE Wall bay (faces -Y)
    add_telemetry_tri_bank(-13.56, -53.90, 1.08, math.pi, ((2, 0), (0, 0), (0, 1)))   # SW Wall bay (faces +Y)
    add_telemetry_tri_bank(-5.96,  -53.90, 1.08, math.pi, ((3, 1), (1, 1), (2, 1)))   # SE Wall bay (faces +Y)

    # 4C. 4 West & East Wall Side Diagnostic Monitors
    for wx, wy, fyaw, tc, tr in [
        (-15.94, -49.55, math.pi * 0.5, 3, 0),
        (-15.94, -42.89, math.pi * 0.5, 2, 0),
        (-4.14,  -49.70, -math.pi * 0.5, 0, 1),
        (-4.14,  -42.97, -math.pi * 0.5, 1, 1),
    ]:
        m = Matrix.Translation(Vector(to_loc(wx, wy, 1.02))) @ Euler((0, 0, fyaw), "XYZ").to_matrix().to_4x4()
        def _lp(x, y, z):
            v = m @ Vector((x, y, z))
            return (v.x, v.y, v.z)
        add_beveled_box(bm_obs, _lp(0.0, 0.02, 0.0), (0.62, 0.06, 0.56), bevel=0.010, rot_xyz=(0, 0, fyaw))
        add_uv_quad(bm_scr, _lp(0.0, -0.014, 0.0), 0.52, 0.44, rot_xyz=(0, 0, fyaw), uv_rect=_dc_tile_uv(tc, tr))

    # 4D. HERO MAINFRAME CORE COMMAND CONSOLE HOOD at `(-10.12, -52.08)` (facing +Y toward T1-N1 & room!)
    # Sits cleanly at Z = 1.18..1.66 framing `Object16`/`Object13` while leaving `203_mainframe` 100% clickable!
    mx_c, my_c = -10.12, -52.08
    add_beveled_box(bm_obs, to_loc(mx_c, my_c - 0.04, 1.44), (1.36, 0.14, 0.52), bevel=0.016)
    add_beveled_box(bm_stl, to_loc(mx_c, my_c + 0.02, 1.71), (1.42, 0.24, 0.045), bevel=0.008)
    # 3 Distinct Hero Mainframe Core Screens (Left=Ledger, Center=Telos Orbital, Right=Mainframe OS!)
    add_uv_quad(bm_scr, to_loc(mx_c - 0.43, my_c + 0.036, 1.44), 0.36, 0.38, rot_xyz=(0, 0, math.pi), uv_rect=_dc_tile_uv(1, 0))
    add_uv_quad(bm_scr, to_loc(mx_c,        my_c + 0.036, 1.44), 0.44, 0.40, rot_xyz=(0, 0, math.pi), uv_rect=_dc_tile_uv(0, 0))
    add_uv_quad(bm_scr, to_loc(mx_c + 0.43, my_c + 0.036, 1.44), 0.36, 0.38, rot_xyz=(0, 0, math.pi), uv_rect=_dc_tile_uv(2, 1))
    # Glowing vertical cryo-fiber data pipes rising right behind Mainframe Core up to ceiling cables!
    for gx in (-10.62, -9.62):
        add_cylinder(bm_cry, to_loc(gx, -52.38, 1.95), 0.055, 0.055, 3.85, segs=16)
        for rz in (0.6, 1.4, 2.2, 3.0):
            add_torus_ring(bm_stl, to_loc(gx, -52.38, rz), 0.068, 0.012, major_segs=16, minor_segs=6)

    assert_colliders_clear("pr_cz_mainframe_datacenter", ANCHOR_MAINFRAME, colliders)

    objs = [
        make_clean_obj("dc_obsidian", bm_obs, c.get("dc_obsidian_rack")),
        make_clean_obj("dc_steel", bm_stl, c.get("dc_steel_trim")),
        make_clean_obj("dc_cables_dark", bm_cbk, c.get("dc_cable_braid"), smooth=True),
        make_clean_obj("dc_cables_amber", bm_cam, c.get("dc_cable_amber"), smooth=True),
        make_clean_obj("dc_cryo_tubes", bm_cry, c.get("dc_cryo_glow"), smooth=True),
        make_clean_obj("dc_led_cyan", bm_lcy, c.get("dc_led_cyan")),
        make_clean_obj("dc_led_amber", bm_lam, c.get("dc_led_amber")),
        make_clean_obj("dc_led_emerald", bm_lem, c.get("dc_led_emerald")),
        make_clean_obj("dc_screens", bm_scr, c.get("dc_screen_atlas"), recalc=False),
    ]
    return [o for o in objs if o is not None], colliders


# ==============================================================================
# 8. EXPORT DRIVER & TOML SNIPPET GENERATOR
# ==============================================================================

def _format_toml_snippet(
    cubicle_colliders: list[list[float]],
    lorso_colliders: list[list[float]],
    mainframe_colliders: list[list[float]],
) -> str:
    def fmt_vec(v: tuple[float, float, float]) -> str:
        return f"[{v[0]:.5f}, {v[1]:.5f}, {v[2]:.5f}]"

    def fmt_cols(cols: list[list[float]]) -> str:
        lines = ["colliders = ["]
        for row in cols:
            lines.append("    [" + ", ".join(f"{x:.3f}" for x in row) + "],")
        lines.append("]")
        return "\n".join(lines)

    off_cube = tuple(ANCHOR_CUBICLE[i] - LYT_ROOMS["209teld"][i] for i in range(3))
    off_lorso = tuple(ANCHOR_LORSO[i] - LYT_ROOMS["209telv"][i] for i in range(3))
    off_mf = tuple(ANCHOR_MAINFRAME[i] - LYT_ROOMS["209telw"][i] for i in range(3))
    hide_mf = ", ".join(f'"{n}"' for n in MAINFRAME_HIDE_NODES)

    return f"""# ==============================================================================
# Czerka Offices (`209tel`) Overhaul — Ready-to-Merge Snippet for `pack/env_models.toml`
# Generated automatically by `tools/assets/build_czerka_office_overhaul.py`
# All colliders mathematically verified clear of doors (>=2.2m), NPCs, waypoints & `[5.80, -21.55]`.
# ==============================================================================

# --- Add under `[models]` ---
plc_statue1 = "models/pr_cz_bowing_statue.glb"

# --- Add under `[[room_replacements]]` ---

# 1. `209teld` — Czerka Main Office Wing: Brand-New Sterile Corporate-Hell Cubicle Farm
[[room_replacements]]
resref = "pr_cz_cubicle_farm"
file = "models/pr_cz_cubicle_farm.glb"
modules = ["209tel"]
room = "209teld"
hide_nodes = []
offset = {fmt_vec(off_cube)}
yaw_deg = 0.0
{fmt_cols(cubicle_colliders)}

# 2. `209telv` — Jana Lorso's Magnificent Art-, Trophy- & Collectible-Filled Executive Office
[[room_replacements]]
resref = "pr_cz_lorso_office"
file = "models/pr_cz_lorso_office.glb"
modules = ["209tel"]
room = "209telv"
hide_nodes = []
offset = {fmt_vec(off_lorso)}
yaw_deg = 0.0
{fmt_cols(lorso_colliders)}

# 3. `209telw` — Czerka Mainframe Room: Brand-New 3951 BBY High-End Star Wars Data Center
#    (Preserves ALL existing ceiling-mounted cables `mFrame89`/`mFrame21`/`mFrame98`/`mFrame12`;
#     hides ONLY the 37 old flat blurry `TEL_Mon1`/`TEL_Mon2` screen quads!)
[[room_replacements]]
resref = "pr_cz_mainframe_datacenter"
file = "models/pr_cz_mainframe_datacenter.glb"
modules = ["209tel"]
room = "209telw"
hide_nodes = [{hide_mf}]
offset = {fmt_vec(off_mf)}
yaw_deg = 0.0
{fmt_cols(mainframe_colliders)}
"""


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build 209tel Czerka Offices Overhaul GLBs & TOML snippet")
    ap.add_argument("--pack-dir", type=Path, default=Path(__file__).resolve().parents[2] / "pack")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stems to build")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Optional path to write czerka_env_models_snippet.toml")
    args = ap.parse_args(argv)

    models_dir = args.pack_dir.resolve() / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    only_set = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None

    cubicle_cols: list[list[float]] = []
    lorso_cols: list[list[float]] = []
    mainframe_cols: list[list[float]] = []

    with tempfile.TemporaryDirectory(prefix="pr_cz_209tel_") as td:
        cache = CzerkaMaterialCache(Path(td))

        def run_one(stem: str, fn, has_colliders: bool = False):
            if only_set and stem not in only_set:
                return []
            clear_scene()
            cache.reset_for_scene()
            if has_colliders:
                objs, cols = fn(cache)
            else:
                objs, cols = fn(cache), []
            out_glb = models_dir / f"{stem}.glb"
            export_odyssey_glb(objs, out_glb, target_min_z=(None if has_colliders else 0.0))
            tris = sum(len(o.data.polygons) for o in objs if o.type == "MESH" and o.data)
            kb = out_glb.stat().st_size / 1024.0
            print(f"  wrote {out_glb.name:34s} ({kb:7.1f} KB) | {len(objs):2d} meshes | {tris:6d} tris | {len(cols)} colliders")
            return cols

        run_one("pr_cz_bowing_statue", build_cz_bowing_statue, has_colliders=False)
        cubicle_cols = run_one("pr_cz_cubicle_farm", build_cz_cubicle_farm, has_colliders=True)
        lorso_cols = run_one("pr_cz_lorso_office", build_cz_lorso_office, has_colliders=True)
        mainframe_cols = run_one("pr_cz_mainframe_datacenter", build_cz_mainframe_datacenter, has_colliders=True)

    if args.emit_toml is not None and not only_set:
        args.emit_toml.parent.mkdir(parents=True, exist_ok=True)
        args.emit_toml.write_text(_format_toml_snippet(cubicle_cols, lorso_cols, mainframe_cols), encoding="utf-8")
        print(f"  wrote TOML snippet -> {args.emit_toml}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
