#!/usr/bin/env python3
"""
Project Redemption — Loving 3951 BBY Telos Hero Props & True Circular Force Cages (`pr_tel_*.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`, 0 inverted UVs, 0 red backfaces)

Strictly owns ONLY `tools/assets/build_telos_props.py` and `pack/models/pr_tel_*.glb`.
Strictly skips R4-excluded `211tel`.

16 High-Craft Lore-Accurate 3951 BBY Telos Props:
  1. pr_tel_force_cage.glb         (plc_fccage2)   2.86 x 2.39 x 2.99 m — TRUE 64-seg circular Force Cage + retractable `pr_lid` plasma cylinder
  2. pr_tel_force_cage_bare.glb    (plc_fccage)    1.46 x 1.46 x 2.25 m — TRUE 64-seg circular bare Force Cage energy cylinder
  3. pr_tel_comm_console.glb       (plc_commpanel) 1.64 x 0.75 x 1.80 m — Faithful upscaled Telos Communications Console (exact vanilla steel-gray + ice-blue!)
  4. pr_tel_reception_desk.glb     (plc_desk2)     3.32 x 2.50 x 1.24 m — 48-seg smooth curved Citadel/Ithorian Reception Desk (full Greeter bay clearance!)
  5. pr_tel_fountain.glb           (plc_fntnmetl)  1.90 x 1.90 x 0.59 m — 64-seg Ithorian Hydrological Mineral Fountain w/ water curtains, river pebbles & reeds
  6. pr_tel_marble_fountain.glb    (plc_fntnmrbl)  3.96 x 2.70 x 1.32 m — Grand Ithorian Compound Honed-Marble Wall-Spout Fountain w/ cascading sheet
  7. pr_tel_planter_large.glb      (plc_planter2)  3.44 x 2.00 x 3.30 m — Sacred Ithorian Bafforr Saplings & Hydroponic Restoration Bed w/ mist ring & basalt stones
  8. pr_tel_bachaani.glb           (plant_tel002)  3.44 x 2.00 x 3.32 m — UNIQUE Sidequest Bachaani Medicinal Specimen in bronze-titanium climate-cradle
  9. pr_tel_potted_plant.glb       (plc_pplant01)  1.20 x 1.22 x 1.12 m — Dantooine Blba & Meadow Fern Transplant in fluted ceramic-alloy hydroponic bowl
 10. pr_tel_potted_urn.glb         (plc_pplant02)  1.16 x 1.16 x 1.32 m — Onderon/Dxun Jungle Orchid-Frond Specimen Urn w/ coiled vines & orchid bracts
 11. pr_tel_alien_planter_low.glb  (plc_plant1)    1.62 x 1.48 x 1.35 m — Manaan/Kashyyyk Cupped-Lotus Hydroponic Stone Basin
 12. pr_tel_alien_planter_tall.glb (plc_plant2)    1.26 x 1.18 x 1.88 m — Ithorian Sculpted Pedestal Canopy-Fern Transplant
 13. pr_tel_ith_vivarium_flora.glb (plc_ithplant1) 2.15 x 2.15 x 1.85 m — Ithorian Vivarium Mother-Jungle Canopy Ferns & Broadleaf Restoration Clump
 14. pr_tel_ith_bookcase.glb       (plc_armoire)   2.50 x 1.08 x 2.91 m — Carved Dark-Stone & Bronze Ithorian Botanical Archive Bookcase w/ datapads & seed jars
 15. pr_tel_czerka_sign.glb        (plc_czsign)    0.50 x 2.90 x 2.31 m — Elevated Czerka Corporation lightbox emblem (preserves vanilla Z=3.61..5.90 m!)
 16. pr_tel_double_bed.glb         (plc_bed2)      2.48 x 2.95 x 0.60 m — Iconic cantilevered T-shaped Telos Residential Suite Luxury Double Bed

Usage:
  blender -b -t 4 --python tools/assets/build_telos_props.py -- --pack-dir pack [--only stem1,stem2]
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
from pathlib import Path
from typing import Callable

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
    add_curved_shell_arc,
    add_cushion_box,
    add_cylinder,
    add_lathe,
    add_louver_vent,
    add_quad_panel,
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


# ---------------------------------------------------------------------------
# Clean-Room UV-Verified Mesh Helpers (Guaranteed 0 Red Backfaces, 0 Inverted UVs)
# ---------------------------------------------------------------------------

def make_clean_mesh_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc_normals: bool = True,
    fix_uvs: bool = True,
) -> bpy.types.Object:
    """Converts a BMesh into a clean triangulated Blender object with verified outward normals
    and strictly positive UV winding (`meshscope --uv-check` -> 0 inverted triangles)."""
    if recalc_normals and len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    if fix_uvs:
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


def make_retractable_lid_obj(
    name: str,
    parts: list[tuple[bmesh.types.BMesh, bpy.types.Material, bool, bool]],
    pivot: tuple[float, float, float],
    open_scale: tuple[float, float, float] = (1.0, 1.0, 0.0),
    open_offset: tuple[float, float, float] = (0.0, 0.0, 0.0),
    open_deg: float = 0.0,
    hinge_axis: tuple[float, float, float] = (0.0, 0.0, 1.0),
) -> bpy.types.Object:
    """Combines multi-material parts into a `pr_lid` glTF node with deterministic `open_scale` /
    `open_offset` / `open_deg` extras so active Force Cages retract smoothly on `close2open`/`open`."""
    combined = bmesh.new()
    mats: list[bpy.types.Material] = []
    piv = Vector(pivot)

    for sub, mat, smooth, do_recalc in parts:
        if len(sub.verts) == 0 or len(sub.faces) == 0:
            sub.free()
            continue
        if do_recalc and len(sub.faces) > 2:
            bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        bmesh.ops.triangulate(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        mat_idx = len(mats)
        mats.append(mat)
        for v in sub.verts:
            v.co -= piv
        tmp = bpy.data.meshes.new("_tmp_tel_lid")
        sub.to_mesh(tmp)
        sub.free()
        prev_n = len(combined.faces)
        combined.from_mesh(tmp)
        bpy.data.meshes.remove(tmp)
        combined.faces.ensure_lookup_table()
        for fi in range(prev_n, len(combined.faces)):
            f = combined.faces[fi]
            f.smooth = smooth
            f.material_index = mat_idx

    mesh = bpy.data.meshes.new(name)
    combined.to_mesh(mesh)
    combined.free()
    for mat in mats:
        mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.location = piv
    obj.rotation_euler = (0.0, 0.0, 0.0)
    obj.scale = (1.0, 1.0, 1.0)
    obj["pr_lid"] = True
    obj["hinge_axis"] = list(hinge_axis)
    obj["open_deg"] = float(open_deg)
    obj["open_offset"] = list(open_offset)
    obj["open_scale"] = list(open_scale)
    return obj


def _patch_open_scale_extras(glb_path: Path, objs: list[bpy.types.Object]) -> None:
    """Propagates `open_scale` node extra cleanly into the exported GLB JSON chunk."""
    scale_map: dict[str, list[float]] = {}
    for obj in objs:
        if "open_scale" in obj:
            val = obj["open_scale"]
            scale_map[obj.name] = [float(x) for x in (val.to_list() if hasattr(val, "to_list") else val)]
    if not scale_map:
        return
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]
    for nd in g.get("nodes", []):
        nm = nd.get("name", "")
        if nm in scale_map:
            nd.setdefault("extras", {})["open_scale"] = scale_map[nm]
    json_bytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4 != 0:
        json_bytes += b" "
    total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_buf)
    with glb_path.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
        f.write(json_bytes)
        f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
        f.write(bin_buf)


def add_smooth_open_cylinder(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    z0: float,
    z1: float,
    r_bot: float,
    r_top: float,
    segs: int = 64,
    v_rings: int = 8,
    u_tiles: float = 3.0,
    v_tiles: float = 1.0,
) -> None:
    """Adds a silky-smooth open circular cylinder (`segs=64`) with outward CCW winding
    and strictly positive upright UVs (zero seam distortion, zero inverted UV triangles)."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy = center_xy
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z0 + (z1 - z0) * tv
        r = r_bot + (r_top - r_bot) * tv
        ring = []
        for si in range(segs + 1):
            ang = (si / segs) * math.tau
            ring.append(bm.verts.new((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z)))
        grid.append(ring)
    for ri in range(v_rings):
        v0 = (ri / v_rings) * v_tiles
        v1 = ((ri + 1) / v_rings) * v_tiles
        for si in range(segs):
            u0 = (si / segs) * u_tiles
            u1 = ((si + 1) / segs) * u_tiles
            va = grid[ri][si]
            vb = grid[ri][si + 1]
            vc = grid[ri + 1][si + 1]
            vd = grid[ri + 1][si]
            face = bm.faces.new((va, vb, vc, vd))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def add_annulus_ring(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    r_in: float,
    r_out: float,
    z_bot: float,
    z_top: float,
    segs: int = 64,
    bevel: float = 0.012,
    uv_scale: float = 0.65,
) -> None:
    """Adds a closed, beveled circular ring (`segs=64`) via clean lathe profile (zero octagonal facets!)."""
    b = min(bevel, (r_out - r_in) * 0.25, (z_top - z_bot) * 0.25)
    profile = [
        (r_in, z_bot),
        (r_out - b, z_bot),
        (r_out, z_bot + b),
        (r_out, z_top - b),
        (r_out - b, z_top),
        (r_in + b, z_top),
        (r_in, z_top - b),
        (r_in, z_bot + b),
        (r_in, z_bot),
    ]
    sub = bmesh.new()
    cx, cy = center_xy
    rings: list[list[bmesh.types.BMVert]] = []
    for r, z in profile[:-1]:
        ring = []
        for si in range(segs):
            ang = (si / segs) * math.tau
            ring.append(sub.verts.new((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z)))
        rings.append(ring)
    n_p = len(rings)
    for pi in range(n_p):
        r0 = rings[pi]
        r1 = rings[(pi + 1) % n_p]
        for si in range(segs):
            sn = (si + 1) % segs
            try:
                sub.faces.new((r0[si], r0[sn], r1[sn], r1[si]))
            except ValueError:
                pass
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def add_disc_cap(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    radius: float,
    segs: int = 48,
    uv_scale: float = 1.0,
    facing_up: bool = True,
) -> None:
    """Adds a flat circular disc (e.g. water surface or glowing transceiver lens) with upright radial UVs."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy, cz = center
    c_vert = bm.verts.new((cx, cy, cz))
    rim = []
    for si in range(segs):
        ang = (si / segs) * math.tau
        rim.append(bm.verts.new((cx + math.cos(ang) * radius, cy + math.sin(ang) * radius, cz)))
    for si in range(segs):
        sn = (si + 1) % segs
        a0 = (si / segs) * math.tau
        a1 = (sn / segs) * math.tau
        u0, v0 = 0.5 + 0.5 * math.cos(a0) * uv_scale, 0.5 + 0.5 * math.sin(a0) * uv_scale
        u1, v1 = 0.5 + 0.5 * math.cos(a1) * uv_scale, 0.5 + 0.5 * math.sin(a1) * uv_scale
        if facing_up:
            face = bm.faces.new((c_vert, rim[si], rim[sn]))
            uvs = ((0.5, 0.5), (u0, v0), (u1, v1))
        else:
            face = bm.faces.new((c_vert, rim[sn], rim[si]))
            uvs = ((0.5, 0.5), (u1, v1), (u0, v0))
        for lp, uv in zip(face.loops, uvs):
            lp[uv_layer].uv = uv


def add_stadium_wall(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    r_out: float,
    r_in: float,
    z_bot: float,
    z_top: float,
    arc_segs: int = 24,
    bevel: float = 0.016,
    uv_scale: float = 0.55,
) -> None:
    """Adds a smooth stadium/pill-shaped architectural basin wall (exact `plc_planter2` silhouette!)."""
    pts_2d: list[tuple[float, float]] = []
    # Right semicircle (+X)
    for i in range(arc_segs + 1):
        ang = -math.pi * 0.5 + (i / arc_segs) * math.pi
        pts_2d.append((half_straight_x + math.cos(ang), math.sin(ang)))
    # Left semicircle (-X)
    for i in range(arc_segs + 1):
        ang = math.pi * 0.5 + (i / arc_segs) * math.pi
        pts_2d.append((-half_straight_x + math.cos(ang), math.sin(ang)))

    def offset_pt(p: tuple[float, float], r: float) -> tuple[float, float]:
        if p[0] >= half_straight_x:
            return (half_straight_x + (p[0] - half_straight_x) * r, p[1] * r)
        if p[0] <= -half_straight_x:
            return (-half_straight_x + (p[0] + half_straight_x) * r, p[1] * r)
        return (p[0], p[1] * r)

    b = min(bevel, (r_out - r_in) * 0.25, (z_top - z_bot) * 0.25)
    profile = [
        (r_in, z_bot),
        (r_out - b, z_bot),
        (r_out, z_bot + b),
        (r_out, z_top - b),
        (r_out - b, z_top),
        (r_in + b, z_top),
        (r_in, z_top - b),
        (r_in, z_bot + b),
    ]
    sub = bmesh.new()
    n_loop = len(pts_2d)
    rings: list[list[bmesh.types.BMVert]] = []
    for r, z in profile:
        ring = []
        for p in pts_2d:
            ox, oy = offset_pt(p, r)
            ring.append(sub.verts.new((ox, oy, z)))
        rings.append(ring)
    n_p = len(rings)
    for pi in range(n_p):
        r0 = rings[pi]
        r1 = rings[(pi + 1) % n_p]
        for si in range(n_loop):
            sn = (si + 1) % n_loop
            try:
                sub.faces.new((r0[si], r0[sn], r1[sn], r1[si]))
            except ValueError:
                pass
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def _sample_stadium_perimeter(
    half_straight_x: float,
    radius: float,
    n_segs: int,
) -> list[tuple[float, float, float, float, float, float]]:
    """Returns `n_segs + 1` equal-arc-length samples CCW around a stadium starting at `(0, -radius)`:
    each tuple is `(x, y, nx, ny, tx, ty)` with outward normal `(nx, ny)` and CCW tangent `(tx, ty)`."""
    hsx = half_straight_x
    r = radius
    s1 = hsx
    s2 = s1 + math.pi * r
    s3 = s2 + 2.0 * hsx
    s4 = s3 + math.pi * r
    total_len = s4 + hsx
    out: list[tuple[float, float, float, float, float, float]] = []
    for i in range(n_segs + 1):
        s = (i / n_segs) * total_len if i < n_segs else 0.0
        if s < s1:
            px, py, nx, ny = s, -r, 0.0, -1.0
        elif s < s2:
            ang = -math.pi * 0.5 + (s - s1) / r
            ca, sa = math.cos(ang), math.sin(ang)
            px, py, nx, ny = hsx + r * ca, r * sa, ca, sa
        elif s < s3:
            d = s - s2
            px, py, nx, ny = hsx - d, r, 0.0, 1.0
        elif s < s4:
            ang = math.pi * 0.5 + (s - s3) / r
            ca, sa = math.cos(ang), math.sin(ang)
            px, py, nx, ny = -hsx + r * ca, r * sa, ca, sa
        else:
            d = s - s4
            px, py, nx, ny = -hsx + d, -r, 0.0, -1.0
        out.append((px, py, nx, ny, -ny, nx))
    return out


def add_stadium_emitter_track(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    r_mid: float,
    z_bot: float,
    z_top: float,
    half_w_bot: float = 0.042,
    half_w_top: float = 0.026,
    n_segs: int = 28,
) -> None:
    """Adds a lean, chamfered 3-strip stadium emitter rail flush on a planter rim (`n_segs * 6` tris,
    strictly outward normals, 0 inverted UVs, 0 degenerate tris)."""
    uv_layer = bm.loops.layers.uv.verify()
    samples = _sample_stadium_perimeter(half_straight_x, r_mid, n_segs)
    profile = [
        (+half_w_bot, z_bot),
        (+half_w_top, z_top),
        (-half_w_top, z_top),
        (-half_w_bot, z_bot),
    ]
    # Cumulative profile arc-length for uniform positive V mapping
    v_coords = [0.0]
    for k in range(len(profile) - 1):
        dr = profile[k + 1][0] - profile[k][0]
        dz = profile[k + 1][1] - profile[k][1]
        v_coords.append(v_coords[-1] + math.hypot(dr, dz))
    v_tot = max(v_coords[-1], 1e-6)
    v_coords = [vc / v_tot for vc in v_coords]

    rings: list[list[bmesh.types.BMVert]] = []
    for dr, z in profile:
        ring = []
        for si in range(n_segs + 1):
            px, py, nx, ny, _, _ = samples[si]
            ring.append(bm.verts.new((px + nx * dr, py + ny * dr, z)))
        rings.append(ring)

    u_tiles = 6.0
    for pi in range(len(profile) - 1):
        v0, v1 = v_coords[pi], v_coords[pi + 1]
        r0, r1 = rings[pi], rings[pi + 1]
        for si in range(n_segs):
            u0 = (si / n_segs) * u_tiles
            u1 = ((si + 1) / n_segs) * u_tiles
            face = bm.faces.new((r0[si], r0[si + 1], r1[si + 1], r1[si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def add_emitter_nodule(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    normal_xy: tuple[float, float],
    z_bot: float,
    z_top: float,
    half_n_bot: float,
    half_t_bot: float,
    half_n_top: float,
    half_t_top: float,
) -> None:
    """Adds a lean 5-face (10-tri) tapered emitter housing or lens aligned to stadium normal/tangent
    with strictly outward normals and positive UVs."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy = center_xy
    nx, ny = normal_xy
    tx, ty = -ny, nx  # (N, T, +Z) is right-handed: N x T = +Z

    def pt(dn: float, dt: float, z: float) -> bmesh.types.BMVert:
        return bm.verts.new((cx + nx * dn + tx * dt, cy + ny * dn + ty * dt, z))

    b0 = pt(-half_n_bot, -half_t_bot, z_bot)
    b1 = pt(+half_n_bot, -half_t_bot, z_bot)
    b2 = pt(+half_n_bot, +half_t_bot, z_bot)
    b3 = pt(-half_n_bot, +half_t_bot, z_bot)
    t0 = pt(-half_n_top, -half_t_top, z_top)
    t1 = pt(+half_n_top, -half_t_top, z_top)
    t2 = pt(+half_n_top, +half_t_top, z_top)
    t3 = pt(-half_n_top, +half_t_top, z_top)

    quads = [
        (b0, b1, t1, t0),
        (b1, b2, t2, t1),
        (b2, b3, t3, t2),
        (b3, b0, t0, t3),
        (t0, t1, t2, t3),
    ]
    uvs = ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))
    for q in quads:
        face = bm.faces.new(q)
        for lp, uv in zip(face.loops, uvs):
            lp[uv_layer].uv = uv


def add_stadium_shield_dome(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    r_base: float,
    z_base: float,
    height: float,
    n_segs: int = 28,
    super_p: float = 3.6,
    u_tiles: float = 4.0,
) -> None:
    """Adds a sleek, single-sided superelliptic stadium energy containment dome (`n_segs * 15` tris)
    with outward CCW normals, smooth apex crown cap, 0 inverted UVs, and 0 degenerate tris."""
    uv_layer = bm.loops.layers.uv.verify()
    h_vals = (0.00, 0.12, 0.32, 0.56, 0.76, 0.89, 0.965, 0.994)
    stations: list[tuple[float, float]] = []
    for h in h_vals:
        w = max(0.0, 1.0 - (h ** super_p)) ** (1.0 / super_p)
        stations.append((w, z_base + height * h))

    # Cumulative 2D meridian arc length (using Y semi-axis `r_base`) up to apex for undistorted V
    v_coords = [0.0]
    for i in range(len(stations) - 1):
        dr = (stations[i + 1][0] - stations[i][0]) * r_base
        dz = stations[i + 1][1] - stations[i][1]
        v_coords.append(v_coords[-1] + math.hypot(dr, dz))
    dr_ap = -stations[-1][0] * r_base
    dz_ap = (z_base + height) - stations[-1][1]
    v_total = max(v_coords[-1] + math.hypot(dr_ap, dz_ap), 1e-6)
    v_coords = [vc / v_total for vc in v_coords]

    # Sample unit-radius stadium rings scaled smoothly by `w`
    grid: list[list[bmesh.types.BMVert]] = []
    for w, z in stations:
        samples = _sample_stadium_perimeter(half_straight_x * w, r_base * w, n_segs)
        ring = [bm.verts.new((px, py, z)) for px, py, _, _, _, _ in samples]
        grid.append(ring)

    for ri in range(len(stations) - 1):
        v0, v1 = v_coords[ri], v_coords[ri + 1]
        for si in range(n_segs):
            u0 = (si / n_segs) * u_tiles
            u1 = ((si + 1) / n_segs) * u_tiles
            face = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    # Clean non-degenerate apex crown cap (every triangle has strictly positive area & +Z normal!)
    apex = bm.verts.new((0.0, 0.0, z_base + height))
    v_top = v_coords[-1]
    top_ring = grid[-1]
    for si in range(n_segs):
        u0 = (si / n_segs) * u_tiles
        u1 = ((si + 1) / n_segs) * u_tiles
        face = bm.faces.new((top_ring[si], top_ring[si + 1], apex))
        for lp, uv in zip(face.loops, ((u0, v_top), (u1, v_top), (0.5 * (u0 + u1), 1.0))):
            lp[uv_layer].uv = uv


def add_sculpted_leaf_blade(
    bm: bmesh.types.BMesh,
    base_pos: tuple[float, float, float],
    yaw_rad: float,
    pitch_rad: float,
    length: float,
    max_width: float,
    droop: float = 0.28,
    cup_depth: float = 0.025,
    segs: int = 7,
) -> None:
    """Adds a genuine 3D curved, cupped botanical leaf frond (2-column midrib ridge + smooth tip taper)
    with strictly positive upright UVs (ZERO jagged flat triangles!)."""
    uv_layer = bm.loops.layers.uv.verify()
    rot_z = Matrix.Rotation(yaw_rad, 3, "Z")
    bx, by, bz = base_pos
    rows: list[tuple[bmesh.types.BMVert, bmesh.types.BMVert, bmesh.types.BMVert]] = []

    for i in range(segs + 1):
        t = i / segs
        # Arch upward at base then droop gracefully toward tip
        fwd = length * t * math.cos(pitch_rad)
        up = length * (math.sin(pitch_rad) * t - droop * t * t * 1.45)
        # Organic lanceolate leaf width curve
        w = max_width * math.sin(max(0.04, t) ** 0.72 * math.pi) * (1.0 - 0.12 * t)
        w = max(w, 0.004)
        cup = cup_depth * math.sin(t * math.pi)

        p_l = rot_z @ Vector((-w * 0.5, fwd, up + cup))
        p_m = rot_z @ Vector((0.0, fwd, up))
        p_r = rot_z @ Vector((w * 0.5, fwd, up + cup))
        rows.append((
            bm.verts.new((bx + p_l.x, by + p_l.y, bz + p_l.z)),
            bm.verts.new((bx + p_m.x, by + p_m.y, bz + p_m.z)),
            bm.verts.new((bx + p_r.x, by + p_r.y, bz + p_r.z)),
        ))

    for i in range(segs):
        v0 = i / segs
        v1 = (i + 1) / segs
        l0, m0, r0 = rows[i]
        l1, m1, r1 = rows[i + 1]
        # Left half (positive upright UV: u 0.0->0.5, v v0->v1)
        f_l = bm.faces.new((l0, m0, m1, l1))
        for lp, uv in zip(f_l.loops, ((0.0, v0), (0.5, v0), (0.5, v1), (0.0, v1))):
            lp[uv_layer].uv = uv
        # Right half (positive upright UV: u 0.5->1.0, v v0->v1)
        f_r = bm.faces.new((m0, r0, r1, m1))
        for lp, uv in zip(f_r.loops, ((0.5, v0), (1.0, v0), (1.0, v1), (0.5, v1))):
            lp[uv_layer].uv = uv


def add_curved_branch(
    bm: bmesh.types.BMesh,
    pts: list[tuple[float, float, float]],
    radii: list[float],
    segs: int = 12,
    uv_scale: float = 0.9,
) -> None:
    """Adds a smooth multi-segment tapered organic tree trunk/vine stem."""
    sub = bmesh.new()
    rings: list[list[bmesh.types.BMVert]] = []
    for idx, (pt, rad) in enumerate(zip(pts, radii)):
        v_cur = Vector(pt)
        if idx == 0:
            tang = (Vector(pts[1]) - v_cur).normalized()
        elif idx == len(pts) - 1:
            tang = (v_cur - Vector(pts[-2])).normalized()
        else:
            tang = (Vector(pts[idx + 1]) - Vector(pts[idx - 1])).normalized()
        ref = Vector((1.0, 0.0, 0.0)) if abs(tang.x) < 0.85 else Vector((0.0, 1.0, 0.0))
        u_ax = tang.cross(ref).normalized()
        v_ax = tang.cross(u_ax).normalized()
        ring = []
        for si in range(segs):
            ang = (si / segs) * math.tau
            off = (u_ax * math.cos(ang) + v_ax * math.sin(ang)) * rad
            ring.append(sub.verts.new(v_cur + off))
        rings.append(ring)
    for ri in range(len(rings) - 1):
        for si in range(segs):
            sn = (si + 1) % segs
            sub.faces.new((rings[ri][si], rings[ri][sn], rings[ri + 1][sn], rings[ri + 1][si]))
    # Cap top & bottom
    sub.faces.new(list(reversed(rings[0])))
    sub.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def _merge_bm(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_tel_merge")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_sculpted_blossom(
    bm_petals: bmesh.types.BMesh,
    bm_core: bmesh.types.BMesh | None,
    center: tuple[float, float, float],
    n_petals: int = 6,
    radius: float = 0.085,
    pitch: float = 0.48,
    yaw_off: float = 0.0,
    cup: float = 0.018,
    droop: float = 0.14,
) -> None:
    """Adds a genuine 3D multi-petal organic blossom/bract cluster with positive UVs."""
    for pi in range(n_petals):
        ang = yaw_off + (pi / n_petals) * math.tau
        add_sculpted_leaf_blade(
            bm_petals, center, ang, pitch, radius, radius * 0.58, droop=droop, cup_depth=cup, segs=4
        )
    if bm_core is not None:
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=10, v_segments=6, radius=radius * 0.24)
        bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(center) + Vector((0.0, 0.0, radius * 0.12))), verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=2.0)
        _merge_bm(bm_core, sub)


def add_river_pebbles(
    bm: bmesh.types.BMesh,
    specs: list[tuple[float, float, float, float, float, float, float]],
) -> None:
    """Adds smooth rounded volcanic/river basalt pebbles: (x, y, z, rx, ry, rz, yaw)."""
    for x, y, z, rx, ry, rz, yaw in specs:
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=10, v_segments=6, radius=1.0)
        for v in sub.verts:
            v.co = Vector((v.co.x * rx, v.co.y * ry, v.co.z * rz))
        m = Matrix.Translation((x, y, z)) @ Euler((0.0, 0.0, yaw), "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=1.5)
        _merge_bm(bm, sub)


def add_water_curtain_arc(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    r_top: float,
    r_drop_bow: float,
    z_top: float,
    z_bot: float,
    ang_start: float,
    ang_end: float,
    segs: int = 16,
    v_rings: int = 6,
) -> None:
    """Adds a silky parabolic translucent cascading water sheet falling from z_top to z_bot."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy = center_xy
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        # tv=0 at bottom (pool), tv=1 at top (spill lip)
        tv = ri / v_rings
        fall = 1.0 - tv
        z = z_bot + (z_top - z_bot) * tv
        r = r_top + r_drop_bow * (fall ** 0.72)
        ring = []
        for si in range(segs + 1):
            ang = ang_start + (si / segs) * (ang_end - ang_start)
            ring.append(bm.verts.new((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z)))
        grid.append(ring)
    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        for si in range(segs):
            u0, u1 = si / segs, (si + 1) / segs
            face = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def add_reed_tuft(
    bm: bmesh.types.BMesh,
    base: tuple[float, float, float],
    n_blades: int = 7,
    height: float = 0.28,
    yaw_off: float = 0.0,
) -> None:
    """Adds delicate slender aquatic Ithorian water-moss / reed tufts with upright positive UVs."""
    for i in range(n_blades):
        yaw = yaw_off + (i / n_blades) * math.tau
        pitch = 0.96 + (i % 3) * 0.14
        length = height * (0.78 + 0.16 * (i % 3))
        add_sculpted_leaf_blade(bm, base, yaw, pitch, length, 0.026, droop=0.22, cup_depth=0.005, segs=5)


# ---------------------------------------------------------------------------
# High-Res Clean-Room 3951 BBY Telos PBR Material Cache (512–1024px)
# ---------------------------------------------------------------------------

class TelosMaterialCache:
    """Lazy per-prop high-craft material factory tailored to authentic Telos Citadel Station,
    TSF Holding, Ithorian Vivarium, Czerka Corp, and Polar Academy palettes."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._mats: dict[str, bpy.types.Material] = {}

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = self._build(key)
        return self._mats[key]

    def _brushed_metal_set(
        self,
        name: str,
        base_rgb: tuple[float, float, float],
        seed: int,
        metallic: float = 0.80,
        rough_base: float = 0.34,
        seam_freq: int = 4,
        size: int = 512,
        grime: float = 0.14,
    ) -> bpy.types.Material:
        h = w = size
        grain = brushed_noise(h, w, seed, horiz=True)
        wear = fbm(h, w, seed + 17, octaves=5)
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        u = xx / w
        v = yy / h

        # Recessed panel seams & micro-rivet dimples
        seam = np.zeros((h, w), dtype=np.float32)
        for k in range(1, seam_freq):
            pos = k / seam_freq
            seam = np.maximum(seam, np.exp(-((v - pos) * h / 2.2) ** 2))
            if k % 2 == 1:
                seam = np.maximum(seam, np.exp(-((u - pos) * w / 2.6) ** 2) * 0.75)
        # Subtle micro-rivets along seam margins
        rivets = np.zeros((h, w), dtype=np.float32)
        for k in range(seam_freq):
            ry = (k + 0.045) / seam_freq
            for rx_i in range(8):
                rx = (rx_i + 0.5) / 8.0
                d2 = ((u - rx) * w) ** 2 + ((v - ry) * h) ** 2
                rivets = np.maximum(rivets, np.exp(-d2 / 5.5))

        height = 0.5 + (grain - 0.5) * 0.24 + (wear - 0.5) * 0.12 - seam * 0.38 - rivets * 0.22
        edge_hi = np.clip((seam > 0.15).astype(np.float32) * 0.06, 0.0, 0.08)
        mod = 0.88 + 0.18 * grain - grime * (1.0 - wear) - seam * 0.28 - rivets * 0.14 + edge_hi

        albedo = np.stack(
            [
                np.clip(base_rgb[0] * mod, 0.02, 0.82),
                np.clip(base_rgb[1] * mod, 0.02, 0.82),
                np.clip(base_rgb[2] * mod, 0.02, 0.82),
            ],
            axis=-1,
        ).astype(np.float32)
        normal = height_to_normal(height, strength=2.6)
        ao = np.clip(1.0 - seam * 0.42 - rivets * 0.25 - grime * 0.25 * (1.0 - wear), 0.35, 1.0)
        rough = np.clip(rough_base + (0.5 - grain) * 0.16 + seam * 0.22 + grime * 0.18 * (1.0 - wear), 0.14, 0.82)
        met = np.clip(metallic - seam * 0.25 - grime * 0.15 * (1.0 - wear), 0.05, 0.95)
        orm = np.stack([ao, rough, met], axis=-1).astype(np.float32)
        return make_pbr_mat(name, self.tmp_dir, albedo, normal=normal, orm=orm)

    def _build(self, key: str) -> bpy.types.Material:
        if key == "cage_titanium":
            # Authentic vanilla PLC_Marker1 warm brushed titanium-champagne (avg ~166,160,147 -> linear/sRGB balanced)
            return self._brushed_metal_set(
                "tel_cage_titanium", (0.64, 0.61, 0.55), seed=4101, metallic=0.78, rough_base=0.33, seam_freq=4, size=512
            )
        if key == "cage_gunmetal":
            return self._brushed_metal_set(
                "tel_cage_gunmetal", (0.19, 0.21, 0.24), seed=4102, metallic=0.74, rough_base=0.40, seam_freq=4, size=512
            )
        if key == "cage_bronze":
            return self._brushed_metal_set(
                "tel_cage_bronze", (0.52, 0.43, 0.30), seed=4103, metallic=0.84, rough_base=0.30, seam_freq=2, size=512
            )
        if key == "cage_emitter_glow":
            # Crisp bloom-safe icy white-cyan emitter lens strip matching PLC_Marker1 (zero room glare!)
            h = w = 256
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            v = yy / h
            band = np.exp(-((v - 0.5) * 3.8) ** 2)
            albedo = np.stack(
                [0.34 + 0.28 * band, 0.56 + 0.20 * band, 0.68 + 0.14 * band], axis=-1
            ).astype(np.float32)
            emissive = np.clip(albedo * (0.42 + 0.26 * band[..., None]), 0.0, 0.58).astype(np.float32)
            return make_pbr_mat(
                "tel_cage_emitter_glow",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.68,
                roughness=0.18,
                extras={"pulse_hz": 0.8, "emissive_boost": 1.0},
            )
        if key == "cage_field_outer":
            # Translucent silky shimmering circular Force Cage outer veil (strictly bloom-safe in redemption.exe!)
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = yy / h
            wave1 = 0.5 + 0.5 * np.sin((u * 4.0 + v * 2.0) * math.tau)
            wave2 = 0.5 + 0.5 * np.sin((u * 9.0 - v * 5.0) * math.tau)
            turb = fbm(h, w, 4120, octaves=4)
            scan = 0.5 + 0.5 * np.sin(v * 38.0 * math.tau)
            fine = (scan ** 4) * (0.35 + 0.65 * turb)
            edge_glow = np.exp(-((v) * 6.5) ** 2) + np.exp(-((1.0 - v) * 6.5) ** 2)
            energy = np.clip(0.24 + 0.30 * turb + 0.16 * wave1 * wave2 + 0.32 * fine + 0.36 * edge_glow, 0.0, 1.0)
            r = np.clip(0.16 + 0.24 * fine + 0.16 * edge_glow, 0.0, 0.56)
            g = np.clip(0.44 + 0.20 * energy + 0.10 * edge_glow, 0.0, 0.68)
            b = np.clip(0.58 + 0.16 * energy, 0.0, 0.74)
            alpha = np.clip(0.13 + 0.18 * turb + 0.18 * fine + 0.22 * edge_glow, 0.11, 0.48)
            albedo = np.stack([r, g, b, alpha], axis=-1).astype(np.float32)
            emissive = np.stack([r * 0.46, g * 0.52, b * 0.58], axis=-1).astype(np.float32)
            f_nrm = height_to_normal(np.clip(0.5 + 0.25 * wave1 * wave2 + 0.25 * turb + 0.20 * fine, 0.0, 1.0), strength=2.4)
            f_orm = np.stack([
                np.clip(0.92 + 0.08 * energy, 0.78, 1.0),
                np.clip(0.08 + 0.14 * (1.0 - fine) + 0.06 * turb, 0.06, 0.30),
                np.clip(0.04 + 0.10 * fine, 0.02, 0.18),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_cage_field_outer",
                self.tmp_dir,
                albedo,
                normal=f_nrm,
                orm=f_orm,
                emissive=emissive,
                emissive_strength=0.58,
                roughness=0.12,
                alpha_mode="BLEND",
                double_sided=False,
                extras={"uv_scroll": [0.05, 0.22], "pulse_hz": 1.35, "emissive_boost": 1.0},
            )
        if key == "cage_field_inner":
            # Subtle counter-scrolling pale-champagne / ice-blue inner harmonic veil (bloom-safe!)
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = yy / h
            turb = fbm(h, w, 4129, octaves=4)
            hex_band = 0.5 + 0.5 * np.sin((v * 22.0 + np.sin(u * 6.0 * math.tau) * 0.18) * math.tau)
            filaments = (hex_band ** 5) * (0.4 + 0.6 * turb)
            r = np.clip(0.32 + 0.24 * filaments, 0.0, 0.56)
            g = np.clip(0.50 + 0.16 * filaments, 0.0, 0.64)
            b = np.clip(0.54 + 0.16 * turb, 0.0, 0.68)
            alpha = np.clip(0.06 + 0.10 * turb + 0.15 * filaments, 0.05, 0.26)
            albedo = np.stack([r, g, b, alpha], axis=-1).astype(np.float32)
            emissive = np.stack([r * 0.40, g * 0.45, b * 0.50], axis=-1).astype(np.float32)
            fi_nrm = height_to_normal(np.clip(0.5 + 0.32 * filaments + 0.22 * turb, 0.0, 1.0), strength=2.2)
            fi_orm = np.stack([
                np.clip(0.90 + 0.10 * turb, 0.78, 1.0),
                np.clip(0.10 + 0.14 * (1.0 - filaments) + 0.06 * turb, 0.08, 0.32),
                np.clip(0.04 + 0.08 * filaments, 0.02, 0.16),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_cage_field_inner",
                self.tmp_dir,
                albedo,
                normal=fi_nrm,
                orm=fi_orm,
                emissive=emissive,
                emissive_strength=0.48,
                roughness=0.14,
                alpha_mode="BLEND",
                double_sided=False,
                extras={"uv_scroll": [-0.04, -0.16], "pulse_hz": 2.1, "emissive_boost": 1.0},
            )
        if key == "bachaani_shield":
            # Subtle, jewel-like 3951 BBY Ithorian cyan/seafoam bio-containment force dome:
            # strictly single-sided (double_sided=False, ZERO milky veil!), bloom-safe RGB <= 0.72,
            # crystal-clear center (~0.15-0.20 alpha) with locked emitter-rim seal & upper crown halo.
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)  # v=0.0 at planter emitter rim, v=1.0 at dome zenith crown!
            turb = fbm(h, w, 4193, octaves=3)
            # Fine horizontal containment scanlines + subtle vertical emitter harmonic ribs (2 per tile -> 8 around dome!)
            scan = (0.5 + 0.5 * np.sin(v * 46.0 * math.tau)) ** 5
            ribs = (0.5 + 0.5 * np.cos(u * 2.0 * math.tau)) ** 10
            # Soft diagonal energy shimmer ripples (seamless periodic in U for smooth horizontal uv_scroll!)
            shimmer = (0.5 + 0.5 * np.sin((u * 3.0 + v * 4.0) * math.tau)) * (0.5 + 0.5 * np.sin((u * 5.0 - v * 3.0) * math.tau))
            # Fade U-dependent ribs smoothly out near the zenith crown (v > 0.84) so apex is seamless
            crown_fade = np.clip((0.92 - v) / 0.14, 0.0, 1.0)
            # Crisp emitter-lock seal right above the bronze rim (v=0..0.09) + subtle upper dome shoulder halo (v~0.80)
            base_rim = np.exp(-((v * 15.0) ** 2))
            crown_rim = np.exp(-(((v - 0.80) * 14.0) ** 2))
            apex_mist = np.clip((v - 0.84) / 0.16, 0.0, 1.0) * 0.14

            detail = (0.28 * scan + 0.34 * ribs * crown_fade + 0.22 * shimmer * crown_fade) * (0.45 + 0.55 * turb)
            rim_energy = np.clip(0.88 * base_rim + 0.54 * crown_rim + apex_mist, 0.0, 1.0)

            # Seafoam-cyan Ithorian botanical security tint (strictly bloom-safe in 204tel!)
            r = np.clip(0.10 + 0.16 * detail + 0.22 * rim_energy, 0.0, 0.48)
            g = np.clip(0.46 + 0.14 * detail + 0.18 * rim_energy, 0.0, 0.70)
            b = np.clip(0.52 + 0.12 * detail + 0.16 * rim_energy, 0.0, 0.72)
            alpha = np.clip(0.13 + 0.05 * turb + 0.12 * detail + 0.32 * base_rim + 0.20 * crown_rim + apex_mist * 0.45, 0.13, 0.50)

            albedo = np.stack([r, g, b, alpha], axis=-1).astype(np.float32)
            emissive = np.stack([r * 0.48, g * 0.52, b * 0.54], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_bachaani_shield",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.52,
                roughness=0.12,
                alpha_mode="BLEND",
                double_sided=False,
                extras={"uv_scroll": [0.035, 0.0], "pulse_hz": 0.75, "emissive_boost": 1.0},
            )
        if key == "comm_steel":
            # Authentic vanilla PLC_comPanel weathered steel-gray (lit slate-pewter, never dark charcoal!)
            return self._brushed_metal_set(
                "tel_comm_steel", (0.50, 0.54, 0.57), seed=4201, metallic=0.60, rough_base=0.38, seam_freq=4, size=1024, grime=0.14
            )
        if key == "comm_dark":
            return self._brushed_metal_set(
                "tel_comm_dark", (0.22, 0.25, 0.28), seed=4202, metallic=0.62, rough_base=0.42, seam_freq=4, size=512, grime=0.14
            )
        if key == "comm_screen_1k":
            # 1024x1024 crisp electric ice-blue subspace holographic screen honoring vanilla PLC_comPanel!
            h = w = 1024
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)  # v=0 bottom, v=1 top (upright!)
            # Deep cobalt-navy glass backdrop
            bg_r = np.full((h, w), 0.03, dtype=np.float32)
            bg_g = np.full((h, w), 0.09, dtype=np.float32)
            bg_b = np.full((h, w), 0.20, dtype=np.float32)

            # Fine holographic scanlines + subtle CRT vignette
            scan = 0.86 + 0.14 * np.sin(v * 140.0 * math.tau)
            vig = np.clip(1.0 - 0.35 * ((u - 0.5) ** 2 + (v - 0.5) ** 2), 0.55, 1.0)
            # Outer framed border + corner brackets
            border = (
                ((np.abs(u - 0.04) < 0.005) | (np.abs(u - 0.96) < 0.005)) & (v > 0.05) & (v < 0.95)
            ) | (
                ((np.abs(v - 0.05) < 0.006) | (np.abs(v - 0.95) < 0.006)) & (u > 0.04) & (u < 0.96)
            )
            # Header bar
            hdr = (u > 0.06) & (u < 0.94) & (v > 0.82) & (v < 0.92)
            # Right-side holographic orbital globe/subspace relay reticle (honoring PLC_comPanel!)
            cx, cy = 0.68, 0.48
            r_glob = np.sqrt(((u - cx) * 1.15) ** 2 + (v - cy) ** 2)
            ring1 = np.exp(-((r_glob - 0.24) * 120.0) ** 2)
            ring2 = np.exp(-((r_glob - 0.17) * 140.0) ** 2) * 0.75
            ring3 = np.exp(-((r_glob - 0.09) * 160.0) ** 2) * 0.6
            # Latitude & meridian arcs inside globe
            lat = np.exp(-((np.sin((v - cy) * 28.0)) * 8.0) ** 2) * (r_glob < 0.24) * 0.45
            lon = np.exp(-((np.sin((u - cx) * 34.0)) * 8.0) ** 2) * (r_glob < 0.24) * 0.45
            cross = ((np.abs(u - cx) < 0.003) | (np.abs(v - cy) < 0.003)) & (r_glob < 0.27)
            globe = np.clip(ring1 + ring2 + ring3 + lat + lon + cross.astype(np.float32) * 0.65, 0.0, 1.0)
            globe_fill = np.clip(1.0 - r_glob / 0.25, 0.0, 1.0) * 0.28

            # Left-side subspace carrier waveform & signal spectrum bars
            wave_y = 0.30 + 0.065 * np.sin(u * 26.0) * np.exp(-((u - 0.25) * 4.5) ** 2) + 0.025 * np.sin(u * 68.0)
            wave_mask = np.exp(-((v - wave_y) * 160.0) ** 2) * ((u > 0.07) & (u < 0.44))
            wave_y2 = 0.30 + 0.032 * np.cos(u * 40.0) * np.exp(-((u - 0.25) * 4.0) ** 2)
            wave_mask = np.maximum(wave_mask, np.exp(-((v - wave_y2) * 190.0) ** 2) * ((u > 0.07) & (u < 0.44)) * 0.65)
            # Signal level bars (bottom-left)
            bars = np.zeros((h, w), dtype=np.float32)
            bar_h = [0.65, 0.85, 0.55, 0.92, 0.72, 0.48, 0.88, 0.62, 0.78, 0.42]
            for bi, bh in enumerate(bar_h):
                bx0 = 0.075 + bi * 0.035
                bx1 = bx0 + 0.024
                m = (u > bx0) & (u < bx1) & (v > 0.10) & (v < 0.10 + bh * 0.12)
                bars = np.maximum(bars, m.astype(np.float32))

            # Crisp canon Aurebesh readouts (top header + left telemetry lines)
            txt_hdr = render_aurebesh_text(h, w, "CITADEL COMM RELAY", 0.08, 0.88, 0.835, 0.905, stroke=0.0042)
            txt_l1 = render_aurebesh_text(h, w, "SUBSPACE LINK", 0.075, 0.43, 0.71, 0.77, stroke=0.0036)
            txt_l2 = render_aurebesh_text(h, w, "TSF SECTOR 082", 0.075, 0.43, 0.61, 0.67, stroke=0.0036)
            txt_l3 = render_aurebesh_text(h, w, "SIGNAL LOCK", 0.075, 0.40, 0.49, 0.55, stroke=0.0036)

            # Compose cool electric ice-blue + subtle pale cyan-white highlights (exact vanilla PLC_comPanel color!)
            cyan_hi = np.clip(border.astype(np.float32) * 0.75 + globe + wave_mask + txt_l1 * 0.85 + txt_l2 * 0.80, 0.0, 1.0)
            ice_white = np.clip(txt_hdr + txt_l3 * 0.75 + bars * 0.85, 0.0, 1.0)
            r = (bg_r + hdr * 0.06 + globe_fill * 0.25 + cyan_hi * 0.34 + ice_white * 0.56) * scan * vig
            g = (bg_g + hdr * 0.22 + globe_fill * 0.55 + cyan_hi * 0.66 + ice_white * 0.78) * scan * vig
            b = (bg_b + hdr * 0.36 + globe_fill * 0.85 + cyan_hi * 0.82 + ice_white * 0.86) * scan * vig
            albedo = np.clip(np.stack([r, g, b], axis=-1), 0.0, 0.90).astype(np.float32)
            emissive = np.clip(albedo * 0.72, 0.0, 0.64).astype(np.float32)
            return make_pbr_mat(
                "tel_comm_screen_1k",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.72,
                roughness=0.14,
                metallic=0.08,
                extras={"pulse_hz": 0.45, "emissive_boost": 1.0},
            )
        if key == "comm_dish_glow":
            # Iconic glowing circular cyan subspace transceiver lens from vanilla PLC_comPanel!
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = (xx / w) * 2.0 - 1.0
            v = (yy / h) * 2.0 - 1.0
            r_d = np.sqrt(u * u + v * v)
            ring_outer = np.exp(-((r_d - 0.82) * 18.0) ** 2)
            ring_mid = np.exp(-((r_d - 0.52) * 16.0) ** 2)
            core = np.exp(-(r_d * 2.4) ** 2)
            grid = (np.abs(u) < 0.03) | (np.abs(v) < 0.03)
            glow = np.clip(0.28 + ring_outer * 0.72 + ring_mid * 0.55 + core * 0.85 - grid.astype(np.float32) * 0.12, 0.0, 1.0)
            r = np.clip(0.08 + glow * 0.42, 0.0, 0.76)
            g = np.clip(0.32 + glow * 0.58, 0.0, 0.88)
            b = np.clip(0.52 + glow * 0.42, 0.0, 0.94)
            albedo = np.stack([r, g, b], axis=-1).astype(np.float32)
            emissive = np.clip(albedo * 0.70, 0.0, 0.64).astype(np.float32)
            return make_pbr_mat(
                "tel_comm_dish_glow",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.72,
                roughness=0.12,
                extras={"pulse_hz": 1.1, "emissive_boost": 1.0},
            )
        if key == "comm_switchboard":
            # Crisp 1024x512 backlit tactile switchboard & red/blue status keys matching PLC_comPanel desk!
            h, w = 512, 1024
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            noise = brushed_noise(h, w, 4220, horiz=True)
            base = np.stack(
                [0.14 + 0.05 * noise, 0.16 + 0.05 * noise, 0.19 + 0.05 * noise], axis=-1
            ).astype(np.float32)
            em = np.zeros_like(base)
            # Left bank: 3x4 glowing cyan/ice-blue frequency buttons
            for row in range(3):
                for col in range(4):
                    bx0, bx1 = 0.06 + col * 0.075, 0.115 + col * 0.075
                    by0, by1 = 0.20 + row * 0.22, 0.34 + row * 0.22
                    m = (u > bx0) & (u < bx1) & (v > by0) & (v < by1)
                    col_rgb = (0.14, 0.62, 0.86) if (row + col) % 3 != 0 else (0.35, 0.78, 0.92)
                    for ci in range(3):
                        base[..., ci] = np.where(m, col_rgb[ci], base[..., ci])
                        em[..., ci] = np.where(m, col_rgb[ci] * 0.85, em[..., ci])
            # Center bank: dark recessed speaker grille slats + telemetry strip
            for sl in range(8):
                sy = 0.18 + sl * 0.08
                m = (u > 0.40) & (u < 0.62) & (np.abs(v - sy) < 0.022)
                base[m] = (0.04, 0.05, 0.06)
            # Right bank: warm crimson/amber transmit toggles matching PLC_comPanel lower panel!
            for row in range(3):
                for col in range(3):
                    bx0, bx1 = 0.68 + col * 0.085, 0.745 + col * 0.085
                    by0, by1 = 0.20 + row * 0.22, 0.34 + row * 0.22
                    m = (u > bx0) & (u < bx1) & (v > by0) & (v < by1)
                    col_rgb = (0.76, 0.24, 0.16) if col == 0 else (0.22, 0.56, 0.84)
                    for ci in range(3):
                        base[..., ci] = np.where(m, col_rgb[ci], base[..., ci])
                        em[..., ci] = np.where(m, col_rgb[ci] * 0.80, em[..., ci])
            sw_key_m = (np.max(em, axis=-1) > 0.05).astype(np.float32)
            sw_slat_m = (base[..., 0] < 0.06).astype(np.float32)
            sw_h = np.clip(0.50 + 0.14 * noise + 0.28 * sw_key_m - 0.34 * sw_slat_m, 0.0, 1.0)
            sw_orm = np.stack([
                np.clip(0.92 - 0.40 * sw_slat_m + 0.06 * sw_key_m, 0.40, 1.0),
                np.clip(0.42 + 0.14 * (1.0 - noise) - 0.22 * sw_key_m + 0.20 * sw_slat_m, 0.16, 0.78),
                np.clip(0.52 * (1.0 - sw_key_m) * (1.0 - sw_slat_m) + 0.08 * sw_key_m, 0.04, 0.72),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_comm_switchboard",
                self.tmp_dir,
                base,
                normal=height_to_normal(sw_h, strength=2.6),
                orm=sw_orm,
                emissive=em,
                emissive_strength=0.72,
                roughness=0.35,
                metallic=0.25,
            )
        if key == "desk_slate":
            # Authentic vanilla PLC_Desk1 cool brushed Republic steel-slate (108, 120, 134)
            return self._brushed_metal_set(
                "tel_desk_slate", (0.44, 0.49, 0.55), seed=4301, metallic=0.76, rough_base=0.34, seam_freq=4, size=1024, grime=0.12
            )
        if key == "desk_trim":
            return self._brushed_metal_set(
                "tel_desk_trim", (0.20, 0.23, 0.28), seed=4302, metallic=0.78, rough_base=0.32, seam_freq=4, size=512, grime=0.10
            )
        if key == "desk_screen_1k":
            # 1024x512 crisp Republic schematic console honoring PLC_Desk1's exact cobalt-cyan schematic & keypad!
            h, w = 512, 1024
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            scan = 0.90 + 0.10 * np.sin(v * 90.0 * math.tau)
            r = np.full((h, w), 0.03, dtype=np.float32)
            g = np.full((h, w), 0.09, dtype=np.float32)
            b = np.full((h, w), 0.26, dtype=np.float32)
            # Framed twin Republic schematic sub-windows
            frame = (
                ((np.abs(u - 0.04) < 0.008) | (np.abs(u - 0.96) < 0.008) | (np.abs(u - 0.50) < 0.006))
                & (v > 0.08) & (v < 0.92)
            ) | (
                ((np.abs(v - 0.08) < 0.012) | (np.abs(v - 0.92) < 0.012))
                & (u > 0.04) & (u < 0.96)
            )
            # Iconic double-S Republic conduit emblem (from PLC_Desk1 / PLC_CompPnl2!)
            cx, cy = 0.73, 0.52
            rd = np.sqrt(((u - cx) * 2.0) ** 2 + (v - cy) ** 2)
            arc = np.exp(-((rd - 0.22) * 50.0) ** 2)
            txt = render_aurebesh_text(h, w, "CITADEL TSF OPS", 0.07, 0.47, 0.68, 0.84, stroke=0.0055)
            txt2 = render_aurebesh_text(h, w, "DOCK CONTROL", 0.07, 0.47, 0.44, 0.58, stroke=0.0050)
            hi = np.clip(frame.astype(np.float32) * 0.8 + arc * 0.9 + txt + txt2 * 0.85, 0.0, 1.0)
            # Amber/green micro status dots at bottom
            dots = np.zeros((h, w), dtype=np.float32)
            for i in range(6):
                dx = 0.09 + i * 0.055
                d2 = ((u - dx) * 2.0) ** 2 + (v - 0.22) ** 2
                dots = np.maximum(dots, (d2 < 0.0012).astype(np.float32))
            albedo = np.clip(
                np.stack([
                    (r + hi * 0.16 + dots * 0.82) * scan,
                    (g + hi * 0.68 + dots * 0.64) * scan,
                    (b + hi * 0.84 + dots * 0.12) * scan,
                ], axis=-1),
                0.0, 0.90,
            ).astype(np.float32)
            emissive = np.clip(albedo * 0.70, 0.0, 0.64).astype(np.float32)
            return make_pbr_mat(
                "tel_desk_screen_1k",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.72,
                roughness=0.14,
            )
        if key == "fountain_silver":
            # Authentic vanilla PLC_FntnMtl bright brushed platinum-titanium (188, 185, 180)
            return self._brushed_metal_set(
                "tel_fountain_silver", (0.72, 0.71, 0.69), seed=4401, metallic=0.86, rough_base=0.24, seam_freq=4, size=512, grime=0.08
            )
        if key == "fountain_basin_dark":
            return self._brushed_metal_set(
                "tel_fountain_basin_dark", (0.24, 0.28, 0.33), seed=4402, metallic=0.62, rough_base=0.38, seam_freq=4, size=512, grime=0.14
            )
        if key == "fountain_water":
            # Shimmering animated cool cerulean-slate Telos fountain water (`BLEND`, `uv_scroll`)
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = yy / h
            n1 = fbm(h, w, 4410, octaves=4)
            rip = 0.5 + 0.5 * np.sin((u * 6.0 + n1 * 0.7) * math.tau) * np.cos((v * 6.0 - n1 * 0.6) * math.tau)
            caust = np.clip((rip ** 3) * 0.55 + n1 * 0.35, 0.0, 1.0)
            r = np.clip(0.14 + 0.26 * caust, 0.0, 0.68)
            g = np.clip(0.32 + 0.38 * caust, 0.0, 0.80)
            b = np.clip(0.48 + 0.36 * caust, 0.0, 0.88)
            a = np.clip(0.62 + 0.20 * caust, 0.55, 0.85)
            albedo = np.stack([r, g, b, a], axis=-1).astype(np.float32)
            normal = height_to_normal(n1 * 0.6 + rip * 0.4, strength=2.2)
            emissive = np.stack([r * 0.22, g * 0.34, b * 0.42], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_fountain_water",
                self.tmp_dir,
                albedo,
                normal=normal,
                emissive=emissive,
                emissive_strength=0.6,
                roughness=0.08,
                metallic=0.05,
                alpha_mode="BLEND",
                double_sided=True,
                extras={"uv_scroll": [0.05, 0.07], "pulse_hz": 0.6, "emissive_boost": 1.0},
            )
        if key == "planter_marble":
            # Authentic vanilla PLC_FntnMrbl warm honed cream-travertine marble (154, 142, 130)
            h = w = 512
            n1 = fbm(h, w, 4501, octaves=5)
            n2 = fbm(h, w, 4502, octaves=4)
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            vein = np.abs(np.sin((xx / w * 3.0 + yy / h * 1.6 + n1 * 2.8) * math.pi))
            vein = np.clip(1.0 - vein ** 0.35, 0.0, 1.0)
            albedo = np.stack([
                np.clip(0.64 - 0.14 * vein + 0.06 * (n2 - 0.5), 0.15, 0.80),
                np.clip(0.60 - 0.13 * vein + 0.05 * (n2 - 0.5), 0.15, 0.78),
                np.clip(0.54 - 0.12 * vein + 0.04 * (n2 - 0.5), 0.15, 0.74),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n2 * 0.5 - vein * 0.25, strength=1.4)
            orm = np.stack([
                np.clip(0.95 - vein * 0.12, 0.6, 1.0),
                np.clip(0.32 + 0.14 * n2 + 0.10 * vein, 0.18, 0.62),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_planter_marble", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "urn_ceramic":
            # Warm sculpted architectural taupe-bronze ceramic (PLC_pPlant / PLC_pPlant2 planter urn)
            return self._brushed_metal_set(
                "tel_urn_ceramic", (0.46, 0.41, 0.35), seed=4520, metallic=0.28, rough_base=0.42, seam_freq=2, size=512, grime=0.14
            )
        if key == "soil_loam":
            h = w = 512
            n1 = fbm(h, w, 4530, octaves=5)
            n2 = fbm(h, w, 4531, octaves=4)
            albedo = np.stack([
                np.clip(0.14 + 0.10 * n1, 0.04, 0.30),
                np.clip(0.11 + 0.08 * n1, 0.03, 0.25),
                np.clip(0.08 + 0.05 * n2, 0.02, 0.20),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n1 * 0.65 + n2 * 0.35, strength=3.2)
            orm = np.stack([
                np.clip(0.70 + 0.30 * n1, 0.45, 1.0),
                np.clip(0.82 + 0.14 * n2, 0.72, 0.96),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_soil_loam", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "bark_wood":
            h = w = 512
            g = brushed_noise(h, w, 4540, horiz=False)
            n = fbm(h, w, 4541, octaves=4)
            albedo = np.stack([
                np.clip(0.24 + 0.12 * g - 0.06 * n, 0.08, 0.42),
                np.clip(0.20 + 0.10 * g - 0.04 * n, 0.07, 0.36),
                np.clip(0.14 + 0.06 * g, 0.05, 0.26),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(g * 0.7 + n * 0.3, strength=3.0)
            orm = np.stack([
                np.clip(0.75 + 0.25 * g, 0.5, 1.0),
                np.clip(0.78 + 0.12 * n, 0.6, 0.95),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_bark_wood", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key in ("leaf_emerald", "leaf_olive"):
            # Rich botanical sculpted leaf blade with central midrib & angled lateral chlorophyll veins!
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            n = fbm(h, w, 4550 if key == "leaf_emerald" else 4555, octaves=4)
            midrib = np.exp(-((u - 0.5) * 42.0) ** 2) * (1.0 - 0.35 * v)
            lat_phase = (v * 14.0 - np.abs(u - 0.5) * 10.0) * math.tau
            lat_vein = (np.clip(np.sin(lat_phase), 0.0, 1.0) ** 6) * 0.55
            veins = np.clip(midrib + lat_vein, 0.0, 1.0)
            if key == "leaf_emerald":
                base_r, base_g, base_b = 0.13, 0.34, 0.12
            else:
                base_r, base_g, base_b = 0.22, 0.33, 0.11
            albedo = np.stack([
                np.clip(base_r + 0.10 * veins + 0.05 * (n - 0.5) + 0.04 * v, 0.04, 0.55),
                np.clip(base_g + 0.14 * veins + 0.08 * (n - 0.5) + 0.06 * v, 0.08, 0.62),
                np.clip(base_b + 0.04 * veins + 0.03 * (n - 0.5), 0.03, 0.32),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(0.5 + veins * 0.35 + n * 0.12, strength=2.4)
            orm = np.stack([
                np.clip(0.88 + 0.12 * veins, 0.7, 1.0),
                np.clip(0.42 - 0.10 * veins + 0.12 * n, 0.24, 0.68),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(f"tel_{key}", self.tmp_dir, albedo, normal=normal, orm=orm, double_sided=True)
        if key == "czerka_panel_1k":
            # 1024x1024 vector-crisp Czerka Corporation lightbox emblem faithful 1:1 to vanilla PLC_CzSign!
            h = w = 1024
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)  # upright: v=0 bottom, v=1 top
            # Warm cream-ivory illuminated holo-backdrop with delicate horizontal scanlines
            scan = 0.89 + 0.11 * np.sin(v * 96.0 * math.tau)
            grad = 1.0 - 0.22 * ((u - 0.5) ** 2 + (v - 0.5) ** 2)
            # Dark warm-bronze recessed frame margin
            inner = (u > 0.045) & (u < 0.955) & (v > 0.06) & (v < 0.94)

            # Iconic Czerka Corporation stylized sweeping "C-D" crescent emblem (faithful to PLC_CzSign!)
            # Left circular outer ring centered at (0.37, 0.50), r=0.33
            d_left = np.sqrt(((u - 0.37) / 0.31) ** 2 + ((v - 0.50) / 0.38) ** 2)
            left_ring = (d_left > 0.88) & (d_left < 1.04) & (u < 0.55)
            # Bold sweeping golden outer crescent / arrowhead ("C" wrapping right into pointed oval)
            d_outer = np.sqrt(((u - 0.49) / 0.38) ** 2 + ((v - 0.50) / 0.34) ** 2)
            d_inner = np.sqrt(((u - 0.41) / 0.29) ** 2 + ((v - 0.50) / 0.21) ** 2)
            crescent = (d_outer < 1.0) & (d_inner > 1.0) & (u > 0.22)
            # Inner vertical curved crossbar separating left/right chambers
            d_bar = np.sqrt(((u - 0.43) / 0.22) ** 2 + ((v - 0.50) / 0.35) ** 2)
            crossbar = (d_bar > 0.82) & (d_bar < 1.00) & (u > 0.52) & (d_outer < 0.96)
            # Horizontal tapered spear bar extending rightward from left rim
            spear = (u > 0.08) & (u < 0.69) & (np.abs(v - 0.50) < (0.045 * (1.0 - (u - 0.08) / 0.72)))
            crest = (left_ring | crescent | crossbar | spear) & inner

            # Subtle dark bronze outline around gold crest for crisp contrast
            outline_mask = np.zeros((h, w), dtype=bool)
            for dy, dx in ((-3, 0), (3, 0), (0, -3), (0, 3)):
                outline_mask |= np.roll(np.roll(crest, dy, axis=0), dx, axis=1)
            outline = outline_mask & (~crest) & inner

            # Palette matched to vanilla PLC_CzSign: warm alabaster cream + rich burnished amber-gold + dark bronze border
            r = np.where(inner, 0.76 * grad * scan, 0.26)
            g = np.where(inner, 0.74 * grad * scan, 0.22)
            b = np.where(inner, 0.68 * grad * scan, 0.14)

            r = np.where(outline, 0.34 * scan, r)
            g = np.where(outline, 0.24 * scan, g)
            b = np.where(outline, 0.08 * scan, b)

            # Warm metallic-gold gradient across the Czerka crest
            gold_mod = (0.90 + 0.15 * (1.0 - np.abs(v - 0.52) * 2.0)) * scan
            r = np.where(crest, np.clip(0.78 * gold_mod, 0.0, 0.84), r)
            g = np.where(crest, np.clip(0.52 * gold_mod, 0.0, 0.60), g)
            b = np.where(crest, np.clip(0.08 * gold_mod, 0.0, 0.16), b)

            albedo = np.clip(np.stack([r, g, b], axis=-1), 0.0, 0.84).astype(np.float32)
            emissive = np.where(inner[..., None], albedo * 0.78, albedo * 0.10).astype(np.float32)
            cz_n = fbm(h, w, 4561, octaves=4)
            cz_h = np.clip(
                0.48 + 0.08 * cz_n + 0.28 * crest.astype(np.float32) - 0.16 * outline.astype(np.float32) - 0.24 * (~inner).astype(np.float32),
                0.0, 1.0,
            )
            cz_orm = np.stack([
                np.clip(0.95 - 0.22 * outline.astype(np.float32) - 0.18 * (~inner).astype(np.float32), 0.50, 1.0),
                np.clip(0.20 + 0.10 * cz_n + 0.08 * crest.astype(np.float32) + 0.26 * (~inner).astype(np.float32), 0.14, 0.68),
                np.clip(0.08 + 0.74 * crest.astype(np.float32) + 0.48 * (~inner).astype(np.float32), 0.05, 0.90),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_czerka_panel_1k",
                self.tmp_dir,
                albedo,
                normal=height_to_normal(cz_h, strength=2.6),
                orm=cz_orm,
                emissive=emissive,
                emissive_strength=0.72,
                roughness=0.22,
                metallic=0.12,
                extras={"pulse_hz": 0.35, "emissive_boost": 1.0},
            )
        if key == "bed_mattress_leather":
            # Quilted dark charcoal-slate synth-leather harmonizing with pr_env_bed_cot.glb
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = yy / h
            grain = fbm(h, w, 4601, octaves=5)
            micro = fbm(h, w, 4602, octaves=4)
            # Subtle quilted channels every 64px
            q_u = np.exp(-((np.sin(u * 6.0 * math.pi)) * 12.0) ** 2)
            q_v = np.exp(-((np.sin(v * 6.0 * math.pi)) * 12.0) ** 2)
            quilt = np.maximum(q_u, q_v) * 0.55
            height = 0.55 + (grain - 0.5) * 0.16 + (micro - 0.5) * 0.08 - quilt * 0.35
            mod = 0.88 + 0.16 * grain - 0.24 * quilt
            albedo = np.stack([
                np.clip(0.18 * mod, 0.04, 0.34),
                np.clip(0.19 * mod, 0.04, 0.36),
                np.clip(0.22 * mod, 0.05, 0.40),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(height, strength=2.2)
            orm = np.stack([
                np.clip(1.0 - quilt * 0.35, 0.55, 1.0),
                np.clip(0.56 + 0.14 * quilt + (0.5 - grain) * 0.12, 0.36, 0.85),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_bed_mattress", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "bed_duvet_indigo":
            # Tactile woven Republic slate-indigo Citadel apartment duvet throw
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            weave = 0.5 + 0.25 * np.sin(xx * 0.9) * np.sin(yy * 0.9) + 0.25 * fbm(h, w, 4610, octaves=4)
            fold = fbm(h, w, 4611, octaves=3)
            mod = 0.86 + 0.18 * weave + 0.10 * (fold - 0.5)
            albedo = np.stack([
                np.clip(0.18 * mod, 0.05, 0.36),
                np.clip(0.24 * mod, 0.06, 0.44),
                np.clip(0.32 * mod, 0.08, 0.54),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(weave * 0.65 + fold * 0.35, strength=2.0)
            orm = np.stack([
                np.clip(0.86 + 0.14 * fold, 0.65, 1.0),
                np.clip(0.80 + 0.10 * (1.0 - weave), 0.68, 0.94),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_bed_duvet", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "bed_pillow_slate":
            # Soft woven warm pewter-stone pillow fabric
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            weave = 0.5 + 0.22 * np.sin(xx * 1.1) * np.sin(yy * 1.1) + 0.28 * fbm(h, w, 4620, octaves=4)
            mod = 0.88 + 0.16 * weave
            albedo = np.stack([
                np.clip(0.42 * mod, 0.14, 0.62),
                np.clip(0.43 * mod, 0.14, 0.63),
                np.clip(0.45 * mod, 0.16, 0.66),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(weave, strength=1.5)
            orm = np.stack([
                np.full((h, w), 0.94, dtype=np.float32),
                np.clip(0.82 + 0.08 * (1.0 - weave), 0.70, 0.94),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_bed_pillow", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "bed_amber_glow":
            # Soft bloom-safe warm residential bedside reading cove light
            h = w = 128
            albedo = np.broadcast_to(np.array([0.82, 0.62, 0.30], dtype=np.float32), (h, w, 3)).copy()
            emissive = np.broadcast_to(np.array([0.76, 0.54, 0.22], dtype=np.float32), (h, w, 3)).copy()
            return make_pbr_mat(
                "tel_bed_amber_glow",
                self.tmp_dir,
                albedo,
                emissive=emissive,
                emissive_strength=0.72,
                roughness=0.22,
            )
        if key == "bark_bafforr":
            # Sacred Ithorian Bafforr silvery-brown fluted bark with vertical micro-grooves
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            flute = 0.5 + 0.5 * np.sin((xx / w) * 18.0 * math.tau)
            g = brushed_noise(h, w, 4640, horiz=False)
            n = fbm(h, w, 4641, octaves=4)
            height = 0.5 + (flute - 0.5) * 0.35 + (g - 0.5) * 0.25 + (n - 0.5) * 0.15
            albedo = np.stack([
                np.clip(0.34 + 0.12 * flute + 0.08 * g - 0.06 * n, 0.10, 0.58),
                np.clip(0.32 + 0.11 * flute + 0.07 * g - 0.05 * n, 0.09, 0.55),
                np.clip(0.28 + 0.09 * flute + 0.06 * g - 0.04 * n, 0.08, 0.50),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(height, strength=3.0)
            orm = np.stack([
                np.clip(0.76 + 0.24 * flute, 0.50, 1.0),
                np.clip(0.74 + 0.14 * n, 0.55, 0.94),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_bark_bafforr", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "leaf_bafforr_gold":
            # Ithorian Bafforr jade-emerald frond with delicate pale-gold chlorophyll venation!
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            n = fbm(h, w, 4645, octaves=4)
            midrib = np.exp(-((u - 0.5) * 38.0) ** 2) * (1.0 - 0.25 * v)
            lat_vein = (np.clip(np.sin((v * 16.0 - np.abs(u - 0.5) * 11.0) * math.tau), 0.0, 1.0) ** 5) * 0.65
            veins = np.clip(midrib + lat_vein, 0.0, 1.0)
            albedo = np.stack([
                np.clip(0.11 + 0.44 * veins + 0.04 * (n - 0.5), 0.04, 0.68),
                np.clip(0.36 + 0.34 * veins + 0.07 * (n - 0.5) + 0.05 * v, 0.08, 0.72),
                np.clip(0.19 + 0.12 * veins + 0.03 * (n - 0.5), 0.04, 0.40),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(0.5 + veins * 0.42 + n * 0.10, strength=2.6)
            orm = np.stack([
                np.clip(0.88 + 0.12 * veins, 0.70, 1.0),
                np.clip(0.38 - 0.10 * veins + 0.12 * n, 0.20, 0.64),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_leaf_bafforr_gold", self.tmp_dir, albedo, normal=normal, orm=orm, double_sided=True)
        if key == "leaf_silver_emerald":
            # Silvery-emerald Bachaani specimen frond with fine translucent crystalline veins
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            n = fbm(h, w, 4648, octaves=4)
            midrib = np.exp(-((u - 0.5) * 36.0) ** 2)
            lat = (np.clip(np.sin((v * 14.0 - np.abs(u - 0.5) * 10.0) * math.tau), 0.0, 1.0) ** 5) * 0.55
            vein = np.clip(midrib + lat, 0.0, 1.0)
            albedo = np.stack([
                np.clip(0.16 + 0.34 * vein + 0.05 * v, 0.05, 0.66),
                np.clip(0.42 + 0.28 * vein + 0.06 * n, 0.10, 0.76),
                np.clip(0.34 + 0.32 * vein + 0.05 * v, 0.08, 0.74),
            ], axis=-1).astype(np.float32)
            emissive = np.stack([vein * 0.14, vein * 0.26, vein * 0.28], axis=-1).astype(np.float32)
            normal = height_to_normal(0.5 + vein * 0.38 + n * 0.10, strength=2.4)
            orm = np.stack([
                np.full((h, w), 0.92, dtype=np.float32),
                np.clip(0.34 - 0.10 * vein + 0.10 * n, 0.18, 0.58),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_leaf_silver_emerald", self.tmp_dir, albedo, normal=normal, orm=orm,
                emissive=emissive, emissive_strength=0.65, double_sided=True,
            )
        if key == "blossom_dantooine_gold":
            # Warm Dantooine Blba savanna golden-amber blossom petals
            h = w = 256
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            v = 1.0 - (yy / h)
            u = xx / w
            vein = np.exp(-((u - 0.5) * 18.0) ** 2) * 0.35
            albedo = np.stack([
                np.clip(0.74 + 0.14 * v + 0.06 * vein, 0.30, 0.90),
                np.clip(0.48 + 0.24 * v + 0.08 * vein, 0.18, 0.78),
                np.clip(0.10 + 0.14 * v, 0.04, 0.34),
            ], axis=-1).astype(np.float32)
            emissive = np.clip(albedo * 0.18, 0.0, 0.30).astype(np.float32)
            bn_g = fbm(h, w, 4651, octaves=4)
            bn_nrm = height_to_normal(np.clip(0.5 + 0.34 * vein + 0.16 * bn_g, 0.0, 1.0), strength=2.4)
            bn_orm = np.stack([
                np.clip(0.86 + 0.14 * vein, 0.68, 1.0),
                np.clip(0.36 + 0.18 * (1.0 - vein) + 0.12 * bn_g, 0.24, 0.72),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_blossom_dantooine_gold", self.tmp_dir, albedo, normal=bn_nrm, orm=bn_orm, emissive=emissive,
                emissive_strength=0.55, roughness=0.42, double_sided=True,
            )
        if key == "blossom_dxun_violet":
            # Exotic Onderon/Dxun jungle orchid bracts (muted royal violet -> warm burnt-amber throat)
            h = w = 256
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            v = 1.0 - (yy / h)
            u = xx / w
            rib = 0.5 + 0.5 * np.sin((u - 0.5) * 16.0 * math.pi)
            albedo = np.stack([
                np.clip(0.58 * (1.0 - v) + 0.44 * v + 0.08 * rib, 0.12, 0.78),
                np.clip(0.24 * (1.0 - v) + 0.18 * v + 0.04 * rib, 0.06, 0.42),
                np.clip(0.14 * (1.0 - v) + 0.56 * v + 0.08 * rib, 0.08, 0.72),
            ], axis=-1).astype(np.float32)
            emissive = np.clip(albedo * 0.16, 0.0, 0.28).astype(np.float32)
            bv_g = fbm(h, w, 4653, octaves=4)
            bv_nrm = height_to_normal(np.clip(0.5 + 0.30 * rib + 0.16 * bv_g, 0.0, 1.0), strength=2.4)
            bv_orm = np.stack([
                np.clip(0.84 + 0.16 * rib, 0.66, 1.0),
                np.clip(0.32 + 0.16 * (1.0 - rib) + 0.14 * bv_g, 0.22, 0.68),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_blossom_dxun_violet", self.tmp_dir, albedo, normal=bv_nrm, orm=bv_orm, emissive=emissive,
                emissive_strength=0.50, roughness=0.38, double_sided=True,
            )
        if key == "blossom_bachaani_lume":
            # Rare sidequest Bachaani medicinal blossom: luminous pale-violet & crystalline warm-amber veins!
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            vein = np.exp(-((u - 0.5) * 26.0) ** 2) + (np.clip(np.sin((v * 12.0 - np.abs(u - 0.5) * 9.0) * math.tau), 0.0, 1.0) ** 5) * 0.6
            vein = np.clip(vein, 0.0, 1.0)
            r = np.clip(0.54 + 0.28 * vein + 0.12 * (1.0 - v), 0.20, 0.90)
            g = np.clip(0.38 + 0.34 * vein + 0.14 * (1.0 - v), 0.16, 0.84)
            b = np.clip(0.72 - 0.22 * (1.0 - v) + 0.12 * vein, 0.22, 0.92)
            albedo = np.stack([r, g, b], axis=-1).astype(np.float32)
            emissive = np.stack([
                np.clip(r * (0.45 + 0.45 * vein), 0.0, 0.86),
                np.clip(g * (0.42 + 0.42 * vein), 0.0, 0.80),
                np.clip(b * (0.50 + 0.35 * vein), 0.0, 0.88),
            ], axis=-1).astype(np.float32)
            bl_g = fbm(h, w, 4657, octaves=4)
            bl_nrm = height_to_normal(np.clip(0.45 + 0.40 * vein + 0.14 * bl_g, 0.0, 1.0), strength=2.6)
            bl_orm = np.stack([
                np.clip(0.86 + 0.14 * vein, 0.68, 1.0),
                np.clip(0.22 + 0.18 * (1.0 - vein) + 0.12 * bl_g, 0.16, 0.58),
                np.clip(0.04 + 0.12 * vein, 0.02, 0.20),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_blossom_bachaani_lume", self.tmp_dir, albedo, normal=bl_nrm, orm=bl_orm, emissive=emissive,
                emissive_strength=0.70, roughness=0.26, double_sided=True,
                extras={"pulse_hz": 0.55, "emissive_boost": 1.0},
            )
        if key == "basalt_stone":
            # Smooth dark wet volcanic/river basalt pebbles
            h = w = 256
            n1 = fbm(h, w, 4660, octaves=4)
            n2 = fbm(h, w, 4661, octaves=3)
            albedo = np.stack([
                np.clip(0.14 + 0.10 * n1, 0.05, 0.30),
                np.clip(0.15 + 0.10 * n1, 0.05, 0.31),
                np.clip(0.17 + 0.10 * n2, 0.06, 0.33),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n1 * 0.7 + n2 * 0.3, strength=1.6)
            orm = np.stack([
                np.full((h, w), 0.90, dtype=np.float32),
                np.clip(0.28 + 0.18 * n2, 0.16, 0.52),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_basalt_stone", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "aquatic_moss":
            # Deep wet teal-emerald Ithorian aquatic moss & fountain reeds
            h = w = 256
            n = fbm(h, w, 4665, octaves=4)
            albedo = np.stack([
                np.clip(0.08 + 0.07 * n, 0.03, 0.22),
                np.clip(0.26 + 0.14 * n, 0.10, 0.48),
                np.clip(0.18 + 0.10 * n, 0.07, 0.34),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n, strength=2.2)
            orm = np.stack([
                np.clip(0.82 + 0.18 * n, 0.65, 1.0),
                np.clip(0.32 + 0.18 * n, 0.18, 0.56),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_aquatic_moss", self.tmp_dir, albedo, normal=normal, orm=orm, double_sided=True)
        if key == "fountain_waterfall":
            # Translucent cascading waterfall curtain with foaming vertical streaks (`BLEND`, vertical scroll!)
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = yy / h
            streak = brushed_noise(h, w, 4670, horiz=False)
            n = fbm(h, w, 4671, octaves=4)
            foam = np.clip((streak ** 2) * 0.75 + 0.35 * np.exp(-((1.0 - v) * 5.0) ** 2) + 0.25 * np.exp(-(v * 5.0) ** 2), 0.0, 1.0)
            r = np.clip(0.28 + 0.46 * foam, 0.16, 0.86)
            g = np.clip(0.56 + 0.32 * foam, 0.34, 0.92)
            b = np.clip(0.68 + 0.24 * foam, 0.48, 0.96)
            a = np.clip(0.26 + 0.40 * foam + 0.12 * n, 0.20, 0.76)
            albedo = np.stack([r, g, b, a], axis=-1).astype(np.float32)
            emissive = np.stack([r * 0.28, g * 0.38, b * 0.46], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_fountain_waterfall", self.tmp_dir, albedo, emissive=emissive,
                emissive_strength=0.68, roughness=0.06, alpha_mode="BLEND", double_sided=True,
                extras={"uv_scroll": [0.0, -0.55], "pulse_hz": 0.9, "emissive_boost": 1.0},
            )
        if key == "fountain_marble":
            # Pale honed Republic architectural silver-ivory marble for Ithorian fountains
            h = w = 512
            n1 = fbm(h, w, 4675, octaves=5)
            n2 = fbm(h, w, 4676, octaves=4)
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            vein = np.clip(1.0 - np.abs(np.sin((xx / w * 2.6 + yy / h * 1.4 + n1 * 2.5) * math.pi)) ** 0.38, 0.0, 1.0)
            albedo = np.stack([
                np.clip(0.72 - 0.14 * vein + 0.05 * (n2 - 0.5), 0.24, 0.84),
                np.clip(0.72 - 0.12 * vein + 0.05 * (n2 - 0.5), 0.24, 0.84),
                np.clip(0.70 - 0.10 * vein + 0.04 * (n2 - 0.5), 0.24, 0.84),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n2 * 0.45 - vein * 0.22, strength=1.3)
            orm = np.stack([
                np.clip(0.95 - 0.10 * vein, 0.65, 1.0),
                np.clip(0.26 + 0.14 * n2 + 0.10 * vein, 0.14, 0.54),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_fountain_marble", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "ith_bookcase_stone":
            # Authentic carved dark veined green-slate stone faithful to vanilla PLC_armoire!
            h = w = 1024
            n1 = fbm(h, w, 4680, octaves=5)
            n2 = fbm(h, w, 4681, octaves=4)
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u, v = xx / w, yy / h
            vein = np.clip(1.0 - np.abs(np.sin((u * 4.0 + v * 2.2 + n1 * 3.0) * math.pi)) ** 0.35, 0.0, 1.0)
            seam = np.maximum(
                np.exp(-((np.sin(v * 4.0 * math.pi)) * 32.0) ** 2) * 0.45,
                np.exp(-((np.sin(u * 4.0 * math.pi)) * 36.0) ** 2) * 0.35,
            )
            albedo = np.stack([
                np.clip(0.24 + 0.11 * vein + 0.06 * (n2 - 0.5) - 0.09 * seam, 0.06, 0.48),
                np.clip(0.29 + 0.13 * vein + 0.07 * (n2 - 0.5) - 0.10 * seam, 0.08, 0.54),
                np.clip(0.27 + 0.11 * vein + 0.06 * (n2 - 0.5) - 0.09 * seam, 0.07, 0.50),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n2 * 0.45 + vein * 0.18 - seam * 0.55, strength=2.4)
            orm = np.stack([
                np.clip(0.92 - seam * 0.38, 0.42, 1.0),
                np.clip(0.36 + 0.16 * n2 + 0.20 * seam, 0.20, 0.78),
                np.full((h, w), 0.08, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("tel_ith_bookcase_stone", self.tmp_dir, albedo, normal=normal, orm=orm)
        if key == "archive_vial_amber":
            # Translucent amber botanical seed/pollen specimen jar glass
            h = w = 128
            va_n = fbm(h, w, 4685, octaves=3)
            albedo = np.stack([
                np.clip(0.74 + 0.08 * va_n, 0.4, 0.9),
                np.clip(0.48 + 0.08 * va_n, 0.2, 0.7),
                np.clip(0.14 + 0.04 * va_n, 0.05, 0.3),
                np.full((h, w), 0.80, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            emissive = np.clip(albedo[:, :, :3] * 0.58, 0.0, 0.65).astype(np.float32)
            va_orm = np.stack([
                np.clip(0.88 + 0.12 * va_n, 0.65, 1.0),
                np.clip(0.10 + 0.14 * (1.0 - va_n), 0.06, 0.30),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_archive_vial_amber", self.tmp_dir, albedo, normal=height_to_normal(va_n, strength=1.8),
                orm=va_orm, emissive=emissive, emissive_strength=0.65, alpha_mode="BLEND",
            )
        if key == "archive_vial_jade":
            # Translucent jade botanical spore/culture specimen jar glass
            h = w = 128
            vj_n = fbm(h, w, 4687, octaves=3)
            albedo = np.stack([
                np.clip(0.18 + 0.06 * vj_n, 0.05, 0.36),
                np.clip(0.64 + 0.08 * vj_n, 0.35, 0.82),
                np.clip(0.40 + 0.08 * vj_n, 0.20, 0.60),
                np.full((h, w), 0.78, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            emissive = np.clip(albedo[:, :, :3] * 0.56, 0.0, 0.62).astype(np.float32)
            vj_orm = np.stack([
                np.clip(0.88 + 0.12 * vj_n, 0.65, 1.0),
                np.clip(0.10 + 0.14 * (1.0 - vj_n), 0.06, 0.30),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_archive_vial_jade", self.tmp_dir, albedo, normal=height_to_normal(vj_n, strength=1.8),
                orm=vj_orm, emissive=emissive, emissive_strength=0.68, alpha_mode="BLEND",
            )
        if key == "archive_datapad":
            # Crisp Republic archive datapad slate + glowing cyan index spine
            h = w = 256
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            band = (u > 0.36) & (u < 0.64)
            albedo = np.stack([
                np.where(band, 0.18, 0.22),
                np.where(band, 0.54, 0.26),
                np.where(band, 0.74, 0.32),
            ], axis=-1).astype(np.float32)
            emissive = np.stack([
                np.where(band, 0.12, 0.0),
                np.where(band, 0.46, 0.0),
                np.where(band, 0.66, 0.0),
            ], axis=-1).astype(np.float32)
            dp_n = brushed_noise(h, w, 4691, horiz=True)
            dp_h = np.clip(0.52 + 0.12 * dp_n - 0.24 * band.astype(np.float32), 0.0, 1.0)
            dp_orm = np.stack([
                np.clip(0.92 - 0.16 * band.astype(np.float32), 0.65, 1.0),
                np.clip(0.36 + 0.14 * (1.0 - dp_n) - 0.18 * band.astype(np.float32), 0.14, 0.60),
                np.clip(0.68 * (~band).astype(np.float32) + 0.08 * band.astype(np.float32), 0.05, 0.80),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "tel_archive_datapad", self.tmp_dir, albedo, normal=height_to_normal(dp_h, strength=2.4), orm=dp_orm,
                emissive=emissive, emissive_strength=0.72, roughness=0.28, metallic=0.45,
            )
        raise KeyError(f"Unknown Telos material: {key}")


# ---------------------------------------------------------------------------
# 1. pr_tel_force_cage.glb (plc_fccage2) — TRUE 64-Segment Circular Force Cage!
#    Vanilla plc_fccage2: X=[-1.42,1.42], Y=[-0.93,1.42], Z=[0.0,3.00]
# ---------------------------------------------------------------------------

def build_tel_force_cage(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_ti = bmesh.new()
    bm_dk = bmesh.new()
    bm_br = bmesh.new()
    bm_gl = bmesh.new()

    # === BASE EMITTER RING (64-SEGMENT TRUE CIRCLE, Z = 0.00 .. 0.25 m) ===
    add_annulus_ring(bm_ti, (0.0, 0.0), r_in=0.72, r_out=0.95, z_bot=0.00, z_top=0.24, segs=64, bevel=0.018)
    # Recessed lower gunmetal shadow base ring & machined bronze collar trim
    add_annulus_ring(bm_dk, (0.0, 0.0), r_in=0.74, r_out=0.96, z_bot=0.00, z_top=0.055, segs=64, bevel=0.008)
    add_annulus_ring(bm_br, (0.0, 0.0), r_in=0.77, r_out=0.84, z_bot=0.21, z_top=0.255, segs=64, bevel=0.006)
    # Glowing icy white-cyan circular emitter groove lens (64 segments!)
    add_annulus_ring(bm_gl, (0.0, 0.0), r_in=0.78, r_out=0.82, z_bot=0.225, z_top=0.258, segs=64, bevel=0.003)

    # Flush inner prisoner floor deck pad (64 segments, Z = 0.00 .. 0.11 m, smooth walk-in)
    add_cylinder(bm_dk, (0.0, 0.0, 0.055), 0.75, 0.73, 0.11, segs=64)
    add_cylinder(bm_ti, (0.0, 0.0, 0.095), 0.66, 0.65, 0.032, segs=64)
    add_torus_ring(bm_br, (0.0, 0.0, 0.112), 0.65, 0.014, major_segs=64, minor_segs=10)

    # 3 Radial Stabilizer Floor Buttresses (-X, +X, +Y rear) matching vanilla plc_fccage2 footprint
    # Leaves front -Y walkway 100% open & unobstructed!
    for ang_deg in (0.0, 90.0, 180.0):
        ang = math.radians(ang_deg)
        ca, sa = math.cos(ang), math.sin(ang)
        # Main sloped anchor fin from r=0.86 to r=1.40
        p_mid = (ca * 1.13, sa * 1.13, 0.115)
        add_tapered_box(
            bm_ti, p_mid, (0.56, 0.34), (0.36, 0.24), 0.23,
            bevel=0.016, rot_xyz=(0.0, 0.0, ang),
        )
        # Dark bolted floor anchor toe plate at r=1.36
        p_toe = (ca * 1.34, sa * 1.34, 0.032)
        add_beveled_box(bm_dk, p_toe, (0.18, 0.36, 0.064), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
        # Subtle bronze tie-bolt bar on top of each fin
        p_bar = (ca * 1.10, sa * 1.10, 0.228)
        add_beveled_box(bm_br, p_bar, (0.24, 0.09, 0.024), bevel=0.004, rot_xyz=(0.0, 0.0, ang))

    # 8 radial containment projector housings & micro indicator strips around the circular emitter ring
    for i in range(8):
        ang = (i / 8.0) * math.tau + math.pi / 8.0
        px, py = math.cos(ang) * 0.905, math.sin(ang) * 0.905
        add_beveled_box(bm_dk, (px, py, 0.18), (0.11, 0.12, 0.14), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
        lx, ly = math.cos(ang) * 0.962, math.sin(ang) * 0.962
        add_beveled_box(bm_gl, (lx, ly, 0.18), (0.016, 0.062, 0.026), bevel=0.003, rot_xyz=(0.0, 0.0, ang))

    # === REAR VERTICAL POWER CONDUIT SPINE (+Y back, Z = 0.22 .. 2.54 m, matches vanilla Object136) ===
    add_beveled_box(bm_ti, (0.0, 0.855, 1.38), (0.64, 0.20, 2.30), bevel=0.022)
    add_beveled_box(bm_dk, (0.0, 0.835, 1.38), (0.44, 0.22, 2.18), bevel=0.014)
    # Dual heavy vertical braided power conduits flanking the rear spine
    for sx in (-0.27, 0.27):
        add_cylinder(bm_dk, (sx, 0.925, 1.38), 0.044, 0.044, 2.26, segs=18)
        for cz in (0.58, 1.05, 1.55, 2.02):
            add_torus_ring(bm_br, (sx, 0.925, cz), 0.052, 0.012, major_segs=18, minor_segs=8)
    # Recessed horizontal cooling louvers & vertical telemetry light bar on the inner spine face
    add_louver_vent(bm_dk, bm_ti, (0.0, 0.755, 1.38), 0.34, 0.92, depth=0.028, n_slats=10)
    add_beveled_box(bm_gl, (0.0, 0.742, 2.05), (0.24, 0.016, 0.036), bevel=0.003)

    # === UPPER CONTAINMENT CROWN (64-SEGMENT TRUE CIRCLE, Z = 2.50 .. 3.00 m) ===
    # Multi-step smooth circular lathe dome matching vanilla Object138/139/140 profile!
    crown_profile = [
        (0.68, 2.505),
        (0.75, 2.505),
        (0.77, 2.535),
        (0.90, 2.535),
        (0.935, 2.57),
        (0.935, 2.74),
        (0.90, 2.78),
        (0.74, 2.94),
        (0.68, 2.985),
        (0.02, 2.995),
    ]
    add_lathe(bm_ti, crown_profile, segs=64, center=(0.0, 0.0, 0.0))
    # Dark gunmetal accent band & underside projector shroud ring
    add_annulus_ring(bm_dk, (0.0, 0.0), r_in=0.68, r_out=0.945, z_bot=2.62, z_top=2.69, segs=64, bevel=0.008)
    add_annulus_ring(bm_br, (0.0, 0.0), r_in=0.76, r_out=0.84, z_bot=2.50, z_top=2.545, segs=64, bevel=0.006)
    # Downward-facing glowing icy white-cyan ceiling emitter lens (64 segments!)
    add_annulus_ring(bm_gl, (0.0, 0.0), r_in=0.775, r_out=0.825, z_bot=2.492, z_top=2.525, segs=64, bevel=0.003)

    # === TRUE 64-SEGMENT CIRCULAR SHIMMERING ENERGY FIELD (`pr_lid`, retracts cleanly on `open`!) ===
    bm_field_out = bmesh.new()
    bm_field_in = bmesh.new()
    # Dual concentric silky 64-segment circular plasma curtains from floor emitter Z=0.115 to crown Z=2.515!
    add_smooth_open_cylinder(
        bm_field_out, (0.0, 0.0), z0=0.115, z1=2.515, r_bot=0.805, r_top=0.805, segs=64, v_rings=8, u_tiles=3.0, v_tiles=1.0
    )
    add_smooth_open_cylinder(
        bm_field_in, (0.0, 0.0), z0=0.130, z1=2.500, r_bot=0.772, r_top=0.772, segs=64, v_rings=6, u_tiles=2.0, v_tiles=1.0
    )
    lid_field = make_retractable_lid_obj(
        "pr_lid",
        [
            (bm_field_out, c.get("cage_field_outer"), True, False),
            (bm_field_in, c.get("cage_field_inner"), True, False),
        ],
        pivot=(0.0, 0.0, 0.115),
        open_scale=(1.0, 1.0, 0.0),
    )

    return [
        make_clean_mesh_obj("fcage_titanium", bm_ti, c.get("cage_titanium"), smooth=True),
        make_clean_mesh_obj("fcage_gunmetal", bm_dk, c.get("cage_gunmetal"), smooth=True),
        make_clean_mesh_obj("fcage_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("fcage_emitters", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        lid_field,
    ]


# ---------------------------------------------------------------------------
# 2. pr_tel_force_cage_bare.glb (plc_fccage) — Bare 64-Segment Circular Energy Cylinder
#    Vanilla plc_fccage: R=0.69 m, Z=[0.0, 2.25 m]
# ---------------------------------------------------------------------------

def build_tel_force_cage_bare(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_rim = bmesh.new()
    bm_gl = bmesh.new()
    add_annulus_ring(bm_rim, (0.0, 0.0), r_in=0.63, r_out=0.73, z_bot=0.00, z_top=0.042, segs=64, bevel=0.006)
    add_annulus_ring(bm_gl, (0.0, 0.0), r_in=0.665, r_out=0.705, z_bot=0.032, z_top=0.048, segs=64, bevel=0.003)

    bm_out = bmesh.new()
    bm_in = bmesh.new()
    add_smooth_open_cylinder(bm_out, (0.0, 0.0), z0=0.035, z1=2.25, r_bot=0.695, r_top=0.695, segs=64, v_rings=8, u_tiles=3.0, v_tiles=1.0)
    add_smooth_open_cylinder(bm_in, (0.0, 0.0), z0=0.045, z1=2.24, r_bot=0.665, r_top=0.665, segs=64, v_rings=6, u_tiles=2.0, v_tiles=1.0)
    lid_field = make_retractable_lid_obj(
        "pr_lid",
        [
            (bm_out, c.get("cage_field_outer"), True, False),
            (bm_in, c.get("cage_field_inner"), True, False),
        ],
        pivot=(0.0, 0.0, 0.035),
        open_scale=(1.0, 1.0, 0.0),
    )
    return [
        make_clean_mesh_obj("fcbare_rim", bm_rim, c.get("cage_titanium"), smooth=True),
        make_clean_mesh_obj("fcbare_glow", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        lid_field,
    ]


# ---------------------------------------------------------------------------
# 3. pr_tel_comm_console.glb (plc_commpanel) — Faithful Upscaled Telos Communications Console!
#    Vanilla plc_commpanel: X=[-0.83,0.83], Y=[-0.43,0.36], Z=[0.0,1.80], front -Y
#    Preserves exact vanilla structure, side-arm top-eared display, glowing circular transceiver
#    dish on deck, and weathered steel-gray + electric ice-blue palette!
# ---------------------------------------------------------------------------

def build_tel_comm_console(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_st = bmesh.new()
    bm_dk = bmesh.new()
    bm_scr = bmesh.new()
    bm_dsh = bmesh.new()
    bm_sw = bmesh.new()

    # === 1. STEPPED TRAPEZOIDAL PEDESTAL BASE & SLOPED COLUMN (Z = 0.00 .. 0.82 m) ===
    # Matches vanilla plc_commpanel FRONT / SIDE silhouette 1:1
    add_tapered_box(bm_dk, (0.0, 0.05, 0.04), (1.02, 0.56), (0.96, 0.52), 0.08, bevel=0.010)
    add_tapered_box(bm_st, (0.0, 0.05, 0.19), (0.92, 0.48), (0.72, 0.36), 0.24, bevel=0.016)
    add_tapered_box(bm_st, (0.0, 0.06, 0.52), (0.70, 0.36), (0.58, 0.30), 0.44, bevel=0.016)
    # Recessed lower front cooling intake louvers & rear conduit channel
    add_louver_vent(bm_dk, bm_st, (0.0, -0.105, 0.48), 0.32, 0.24, depth=0.022, n_slats=5)
    add_beveled_box(bm_dk, (0.0, 0.22, 0.46), (0.28, 0.08, 0.58), bevel=0.008)
    # Under-desk angled electronics housing box (vanilla silhouette step at Z = 0.68 .. 0.84 m!)
    add_tapered_box(bm_dk, (0.0, -0.02, 0.76), (0.84, 0.40), (0.96, 0.48), 0.16, bevel=0.014)

    # === 2. WIDE CANTILEVERED ANGLED CONTROL DESK (X=[-0.82,+0.82], Y=[-0.42,+0.24], Z=0.82..1.06 m) ===
    # POSITIVE X rotation tilts desk top (+Z) toward operator at -Y (verified in meshscope!)
    tilt = +0.34
    desk_m = Matrix.Translation(Vector((0.0, -0.09, 0.94))) @ Euler((tilt, 0.0, 0.0), "XYZ").to_matrix().to_4x4()
    add_tapered_box(bm_st, (0.0, -0.08, 0.90), (1.42, 0.50), (1.64, 0.62), 0.14, bevel=0.018, rot_xyz=(tilt, 0.0, 0.0))
    top_p = desk_m @ Vector((0.0, 0.0, 0.044))
    add_beveled_box(bm_dk, (top_p.x, top_p.y, top_p.z), (1.54, 0.52, 0.036), bevel=0.008, rot_xyz=(tilt, 0.0, 0.0))
    # Front wrist-bolster edge guard & side bumper ribs aligned cleanly in desk local plane
    wb_p = desk_m @ Vector((0.0, -0.285, 0.038))
    add_beveled_box(bm_dk, (wb_p.x, wb_p.y, wb_p.z), (1.58, 0.075, 0.045), bevel=0.010, rot_xyz=(tilt, 0.0, 0.0))
    for sx in (-0.79, 0.79):
        sb_p = desk_m @ Vector((sx, 0.0, 0.005))
        add_beveled_box(bm_dk, (sb_p.x, sb_p.y, sb_p.z), (0.055, 0.58, 0.12), bevel=0.010, rot_xyz=(tilt, 0.0, 0.0))

    # Recessed backlit switchboard quad sitting cleanly on the tilted desk surface facing -Y operator!
    surf_m = desk_m @ Matrix.Translation(Vector((0.0, 0.0, 0.064)))
    sw_uv = bm_sw.loops.layers.uv.verify()
    sw_pts = [Vector((-0.24, -0.18, 0.004)), Vector((0.68, -0.18, 0.004)), Vector((0.68, 0.17, 0.004)), Vector((-0.24, 0.17, 0.004))]
    sw_face = bm_sw.faces.new([bm_sw.verts.new(surf_m @ p) for p in sw_pts])
    for lp, uv in zip(sw_face.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
        lp[sw_uv].uv = uv

    # Iconic circular glowing cyan subspace transceiver dish on left desk bay (from vanilla PLC_comPanel!)
    dish_world = surf_m @ Vector((-0.49, -0.01, 0.005))
    # Machined 36-segment beveled circular collar sitting in the tilted desk plane
    sub_col = bmesh.new()
    add_annulus_ring(sub_col, (0.0, 0.0), r_in=0.105, r_out=0.142, z_bot=-0.012, z_top=0.022, segs=36, bevel=0.005)
    bmesh.ops.transform(sub_col, matrix=Matrix.Translation(dish_world) @ Euler((tilt, 0.0, 0.0), "XYZ").to_matrix().to_4x4(), verts=sub_col.verts)
    _merge_bm(bm_st, sub_col)

    sub_dsh = bmesh.new()
    add_disc_cap(sub_dsh, (0.0, 0.0, 0.014), radius=0.112, segs=36, uv_scale=1.0, facing_up=True)
    bmesh.ops.transform(sub_dsh, matrix=Matrix.Translation(dish_world) @ Euler((tilt, 0.0, 0.0), "XYZ").to_matrix().to_4x4(), verts=sub_dsh.verts)
    _merge_bm(bm_dsh, sub_dsh)

    # Tactile raised physical frequency sliders & speaker grille bars on right desk edge
    for kx in (-0.18, -0.10, 0.56, 0.64):
        kp = surf_m @ Vector((kx, 0.21, 0.012))
        add_cylinder(bm_dk, (kp.x, kp.y, kp.z), 0.022, 0.018, 0.026, segs=16, rot_xyz=(tilt, 0.0, 0.0))

    # === 3. TWIN SLEEK ANGLED REAR SCREEN BRACKETS (exact match to vanilla plc_commpanel.png!) ===
    for sx in (-0.43, 0.43):
        add_tube_between(bm_dk, (sx * 1.05, 0.14, 0.99), (sx * 1.12, 0.20, 1.16), radius=0.042, r1=0.036, segs=12)
        add_beveled_box(bm_st, (sx * 1.08, 0.17, 1.07), (0.095, 0.095, 0.14), bevel=0.010)

    # === 4. TALL THIN UPRIGHT DISPLAY HOUSING + NOTCHED TOP-CORNER SENSOR EARS (Z = 1.12 .. 1.80 m) ===
    # Exact vanilla thin-profile upright holoscreen housing (`Y = +0.16..+0.28`, front `-Y`)
    add_beveled_box(bm_st, (0.0, 0.23, 1.44), (1.16, 0.095, 0.60), bevel=0.016)
    # Recessed dark bezel frame surrounding the 1024x1024 electric ice-blue screen
    add_beveled_box(bm_dk, (0.0, 0.195, 1.44), (1.06, 0.055, 0.52), bevel=0.008)
    # Side structural frame rails rising cleanly into vanilla's iconic notched top-corner ears (Z=1.74..1.80!)
    for sx in (-0.565, 0.565):
        add_beveled_box(bm_st, (sx, 0.215, 1.46), (0.068, 0.115, 0.62), bevel=0.010)
        # Signature top-corner antenna/sensor ear brackets (exact match to vanilla FRONT/3/4 views!)
        add_tapered_box(bm_st, (sx * 0.975, 0.215, 1.775), (0.095, 0.115), (0.055, 0.090), 0.058, bevel=0.008)
        add_beveled_box(bm_dk, (sx * 0.92, 0.195, 1.755), (0.045, 0.045, 0.040), bevel=0.004)
    # Thin rear cooling spine & stiffening ribs on back of display (+Y)
    add_beveled_box(bm_dk, (0.0, 0.285, 1.44), (0.76, 0.036, 0.44), bevel=0.008)
    for rx in (-0.28, 0.0, 0.28):
        add_beveled_box(bm_st, (rx, 0.295, 1.44), (0.055, 0.032, 0.40), bevel=0.005)

    # 1024x1024 Upright Electric Ice-Blue Subspace Holographic Display Panel (facing -Y!)
    add_quad_panel(bm_scr, (0.0, 0.165, 1.44), 0.99, 0.47, rot_xyz=(0.0, 0.0, 0.0))

    return [
        make_clean_mesh_obj("tcomm_steel", bm_st, c.get("comm_steel"), smooth=True),
        make_clean_mesh_obj("tcomm_dark", bm_dk, c.get("comm_dark"), smooth=True),
        make_clean_mesh_obj("tcomm_screen", bm_scr, c.get("comm_screen_1k"), recalc_normals=False),
        make_clean_mesh_obj("tcomm_dish", bm_dsh, c.get("comm_dish_glow"), recalc_normals=False),
        make_clean_mesh_obj("tcomm_switchboard", bm_sw, c.get("comm_switchboard"), recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 4. pr_tel_reception_desk.glb (plc_desk2) — 48-Seg Smooth Curved Citadel Reception / TSF Desk
#    Vanilla plc_desk2: X=[-1.65,1.65], Y=[-0.94,1.52], Z=[0.0,1.25], open operator bay -Y
# ---------------------------------------------------------------------------

def build_tel_reception_desk(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_sl = bmesh.new()
    bm_dk = bmesh.new()
    bm_gl = bmesh.new()
    bm_scr = bmesh.new()

    # === 48-SEGMENT SMOOTH SEMICIRCULAR CURVED REPUBLIC COUNTER ARC (curving toward +Y) ===
    # Arc centered at (0, -0.05), R_out=1.64, R_in=1.22, ang 0..pi (+X -> +Y -> -X)
    def add_arc_shifted(bm, r_in, r_out, z0, z1, segs=48):
        sub = bmesh.new()
        add_curved_shell_arc(sub, r_in=r_in, r_out=r_out, z_bot=z0, z_top=z1, ang_start=0.0, ang_end=math.pi, segs=segs, uv_scale=0.55)
        bmesh.ops.transform(sub, matrix=Matrix.Translation((0.0, -0.10, 0.0)), verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.55)
        _merge_bm(bm, sub)

    # Dark recessed floor kick-plate
    add_arc_shifted(bm_dk, 1.24, 1.60, 0.00, 0.11, segs=48)
    # Main sleek curved Republic brushed slate-steel counter wall
    add_arc_shifted(bm_sl, 1.22, 1.64, 0.11, 0.96, segs=48)
    # Subtle recessed backlit icy-blue horizontal architectural light reveal around the curved front!
    add_arc_shifted(bm_gl, 1.635, 1.652, 0.72, 0.76, segs=48)
    # Beveled upper reception counter cap ledge
    add_arc_shifted(bm_dk, 1.20, 1.66, 0.96, 1.03, segs=48)
    add_arc_shifted(bm_sl, 1.25, 1.61, 1.02, 1.06, segs=48)

    # === TWO FORWARD ENTRY FLANK WINGS (extending to Y = -0.92 m, exact vanilla silhouette!) ===
    for sx in (-1.0, 1.0):
        # Wing wall segment from Y=-0.10 to Y=-0.78
        add_beveled_box(bm_dk, (sx * 1.42, -0.44, 0.055), (0.36, 0.70, 0.11), bevel=0.008)
        add_beveled_box(bm_sl, (sx * 1.43, -0.44, 0.535), (0.42, 0.72, 0.85), bevel=0.016)
        add_beveled_box(bm_gl, (sx * 1.645, -0.44, 0.74), (0.018, 0.68, 0.04), bevel=0.003)
        add_beveled_box(bm_dk, (sx * 1.43, -0.44, 0.995), (0.46, 0.74, 0.07), bevel=0.010)
        # Signature sloped floor plinth boot jutting forward on -Y (matches vanilla plc_desk2.png!)
        add_tapered_box(bm_dk, (sx * 1.42, -0.82, 0.18), (0.36, 0.24), (0.32, 0.08), 0.36, bevel=0.012)
        # Signature angled top crest fin on each front corner (Z = 1.04 .. 1.24 m!)
        add_tapered_box(bm_sl, (sx * 1.32, -0.44, 1.135), (0.12, 0.34), (0.06, 0.14), 0.20, bevel=0.010)

    # === RECESSED INNER OPERATOR WORK-DECK & DUAL REPUBLIC CONSOLES ===
    # Leaves Y in [-0.94, +0.62] 100% OPEN standing bay so Ithorian Greeter (204tel local x=+0.036, y=-0.220)
    # has 84 cm of completely unobstructed clearance behind the curved reception counter!
    add_arc_shifted(bm_dk, 0.76, 1.24, 0.72, 0.79, segs=48)
    add_arc_shifted(bm_sl, 0.96, 1.24, 0.00, 0.72, segs=48)
    # Sleek angled dual-monitor housing tucked along the inner curve (Y=+0.86..+1.16) facing operator at -Y!
    mon_tilt = +0.34
    add_beveled_box(bm_dk, (0.0, 0.92, 0.91), (1.36, 0.22, 0.28), bevel=0.014, rot_xyz=(mon_tilt, 0.0, 0.0))
    add_beveled_box(bm_sl, (0.0, 0.98, 1.05), (1.40, 0.16, 0.045), bevel=0.008, rot_xyz=(mon_tilt, 0.0, 0.0))
    # Dual razor-sharp DISTINCT Star Wars 3951 BBY displays tilted UP toward standing operator (-Y):
    # Left screen maps to Left Aurebesh Ops Ledger (U in [0.02, 0.49]); Right maps to Orbital/Conduit Radar (U in [0.51, 0.98])!
    # Place strictly flush on the front (-Y) plane of the tilted monitor housing (depth 0.22 -> local Y = -0.114)!
    uv_scr = bm_scr.loops.layers.uv.verify()
    housing_m = Matrix.Translation(Vector((0.0, 0.92, 0.91))) @ Euler((mon_tilt, 0.0, 0.0), "XYZ").to_matrix().to_4x4()
    for mx, (u0, u1) in ((-0.33, (0.02, 0.49)), (0.33, (0.51, 0.98))):
        q_pts = [
            Vector((mx - 0.30, -0.114, -0.105)),
            Vector((mx + 0.30, -0.114, -0.105)),
            Vector((mx + 0.30, -0.114, +0.105)),
            Vector((mx - 0.30, -0.114, +0.105)),
        ]
        f_q = bm_scr.faces.new([bm_scr.verts.new(housing_m @ p) for p in q_pts])
        for lp, uv in zip(f_q.loops, ((u0, 0.06), (u1, 0.06), (u1, 0.94), (u0, 0.94))):
            lp[uv_scr].uv = uv

    return [
        make_clean_mesh_obj("tdesk_slate", bm_sl, c.get("desk_slate"), smooth=True),
        make_clean_mesh_obj("tdesk_trim", bm_dk, c.get("desk_trim"), smooth=True),
        make_clean_mesh_obj("tdesk_glow", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        make_clean_mesh_obj("tdesk_screens", bm_scr, c.get("desk_screen_1k"), recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 5. pr_tel_fountain.glb (plc_fntnmetl) — 64-Seg Ithorian Hydrological Mineral Fountain
#    Vanilla plc_fntnmetl: X=[-0.93,0.93], Y=[-0.93,0.93], Z=[0.0,0.59]
#    Upgraded per #187: pale Republic marble + brushed titanium, glowing aeration ring,
#    cascading vertical water curtains, submerged river pebbles & aquatic water-moss/reeds!
# ---------------------------------------------------------------------------

def build_tel_fountain(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_sv = bmesh.new()
    bm_mb = bmesh.new()
    bm_dk = bmesh.new()
    bm_gl = bmesh.new()
    bm_wt = bmesh.new()
    bm_wf = bmesh.new()
    bm_st = bmesh.new()
    bm_ms = bmesh.new()

    # 64-segment silky-smooth circular brushed platinum-titanium outer basin + pale Republic marble rim crown!
    add_annulus_ring(bm_sv, (0.0, 0.0), r_in=0.73, r_out=0.925, z_bot=0.00, z_top=0.185, segs=64, bevel=0.016)
    add_annulus_ring(bm_mb, (0.0, 0.0), r_in=0.725, r_out=0.920, z_bot=0.180, z_top=0.240, segs=64, bevel=0.016)
    # Dark mineral basin floor (visible under translucent water)
    add_cylinder(bm_dk, (0.0, 0.0, 0.028), 0.75, 0.75, 0.056, segs=64)
    # Glowing recessed aquamarine aeration ring around inner basin wall
    add_annulus_ring(bm_gl, (0.0, 0.0), r_in=0.718, r_out=0.736, z_bot=0.105, z_top=0.132, segs=64, bevel=0.003)

    # 4 beveled cardinal architectural pier buttresses (±X, ±Y matching vanilla plc_fntnmetl.png!)
    for ang_deg in (0.0, 90.0, 180.0, 270.0):
        ang = math.radians(ang_deg)
        px, py = math.cos(ang) * 0.87, math.sin(ang) * 0.87
        add_tapered_box(bm_sv, (px, py, 0.125), (0.18, 0.44), (0.14, 0.36), 0.25, bevel=0.014, rot_xyz=(0.0, 0.0, ang))
        px2, py2 = math.cos(ang) * 0.92, math.sin(ang) * 0.92
        add_beveled_box(bm_dk, (px2, py2, 0.115), (0.04, 0.26, 0.16), bevel=0.006, rot_xyz=(0.0, 0.0, ang))

    # Submerged smooth basalt river pebbles resting naturally on basin floor beneath the aquamarine water!
    pebbles = []
    for i in range(22):
        ang = i * 2.39996
        rad = 0.24 + (i % 5) * 0.095
        rx = 0.055 + (i % 3) * 0.018
        ry = 0.042 + ((i + 1) % 3) * 0.014
        rz = 0.022 + (i % 2) * 0.010
        pebbles.append((math.cos(ang) * rad, math.sin(ang) * rad, 0.056 + rz * 0.45, rx, ry, rz, ang * 0.7))
    add_river_pebbles(bm_st, pebbles)

    # Delicate aquatic Ithorian water-moss & slender reed tufts tucked cleanly at 4 inner basin rim alcoves
    for idx, ang_deg in enumerate((45.0, 135.0, 225.0, 315.0)):
        ang = math.radians(ang_deg)
        rx, ry = math.cos(ang) * 0.64, math.sin(ang) * 0.64
        add_river_pebbles(bm_ms, [(rx, ry, 0.138, 0.09, 0.075, 0.030, ang)])
        add_reed_tuft(bm_ms, (rx, ry, 0.142), n_blades=6, height=0.22 + (idx % 2) * 0.05, yaw_off=ang)

    # Central sculpted 40-segment platinum-silver spire & 3 helical tiered cascade spill trays!
    add_cylinder(bm_mb, (0.0, 0.0, 0.095), 0.21, 0.14, 0.13, segs=40)
    add_cylinder(bm_sv, (0.0, 0.0, 0.32), 0.068, 0.056, 0.52, segs=40)
    add_cylinder(bm_dk, (0.0, 0.0, 0.58), 0.064, 0.045, 0.025, segs=40)
    # 3 ascending semicircular sculpted metal cascade trays + parabolic translucent falling water curtains!
    for tz, r_tray, ang_start in [(0.32, 0.34, 0.0), (0.43, 0.29, 2.1), (0.53, 0.24, 4.2)]:
        ang_end = ang_start + math.pi * 1.15
        sub = bmesh.new()
        add_curved_shell_arc(
            sub, r_in=0.055, r_out=r_tray, z_bot=tz - 0.018, z_top=tz + 0.018,
            ang_start=ang_start, ang_end=ang_end, segs=32, uv_scale=0.8,
        )
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.8)
        _merge_bm(bm_sv, sub)
        sub_w = bmesh.new()
        add_curved_shell_arc(
            sub_w, r_in=0.060, r_out=r_tray - 0.012, z_bot=tz + 0.014, z_top=tz + 0.022,
            ang_start=ang_start + 0.04, ang_end=ang_end - 0.04, segs=24, uv_scale=1.2,
        )
        bmesh.ops.recalc_face_normals(sub_w, faces=sub_w.faces)
        auto_box_uv(sub_w, scale=1.2)
        _merge_bm(bm_wt, sub_w)
        # Parabolic translucent waterfall curtain spilling cleanly off outer rim into pool!
        add_water_curtain_arc(
            bm_wf, (0.0, 0.0), r_top=r_tray - 0.008, r_drop_bow=0.042,
            z_top=tz + 0.016, z_bot=0.145, ang_start=ang_start + 0.16, ang_end=ang_end - 0.16,
            segs=16, v_rings=6,
        )

    # Shimmering main circular animated water surface disc (Z = 0.145 m, 64 segments)
    add_disc_cap(bm_wt, (0.0, 0.0, 0.145), radius=0.732, segs=64, uv_scale=1.0, facing_up=True)

    return [
        make_clean_mesh_obj("tfntn_silver", bm_sv, c.get("fountain_silver"), smooth=True),
        make_clean_mesh_obj("tfntn_marble", bm_mb, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("tfntn_dark", bm_dk, c.get("fountain_basin_dark"), smooth=True),
        make_clean_mesh_obj("tfntn_glow", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        make_clean_mesh_obj("tfntn_pebbles", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tfntn_moss", bm_ms, c.get("aquatic_moss"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tfntn_water", bm_wt, c.get("fountain_water"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tfntn_curtains", bm_wf, c.get("fountain_waterfall"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 6. pr_tel_planter_large.glb (plc_planter2) — Sacred Ithorian Bafforr Saplings & Hydroponic Bed
#    Vanilla plc_planter2: X=[-1.73,1.68], Y=[-0.99,1.26], Z=[0.0,3.33]
#    Upgraded per #187: branching silvery-brown fluted Bafforr trunks, layered jade/emerald
#    canopy fronds w/ pale-gold venation, basalt stones, mist-emitter rail & telemetry plaque!
# ---------------------------------------------------------------------------

def build_tel_planter_large(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()
    bm_ti = bmesh.new()
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_scr = bmesh.new()
    bm_soil = bmesh.new()
    bm_st = bmesh.new()
    bm_bark = bmesh.new()
    bm_le = bmesh.new()
    bm_lg = bmesh.new()

    # Smooth stadium/pill-shaped honed Republic marble basin (Z = 0.00 .. 0.45 m)
    add_stadium_wall(bm_dk, half_straight_x=0.74, r_out=0.95, r_in=0.76, z_bot=0.00, z_top=0.065, arc_segs=28, bevel=0.008)
    add_stadium_wall(bm_mb, half_straight_x=0.74, r_out=0.98, r_in=0.78, z_bot=0.06, z_top=0.445, arc_segs=28, bevel=0.024)
    # Brushed-titanium & warm bronze Ithorian mist-emitter rail lining the inner marble curb!
    add_stadium_wall(bm_ti, half_straight_x=0.74, r_out=0.805, r_in=0.775, z_bot=0.435, z_top=0.468, arc_segs=28, bevel=0.005)
    for mi in range(12):
        ang = (mi / 12.0) * math.tau
        mx = 0.74 * max(-1.0, min(1.0, math.cos(ang) * 1.6)) + math.cos(ang) * 0.78
        my = math.sin(ang) * 0.78
        add_cylinder(bm_br, (mx, my, 0.478), 0.022, 0.014, 0.036, segs=12)

    # Front & rear bronze diagnostic telemetry console plaques (tiny glowing cyan nutrient readout!)
    for sy_s in (-1.0, 1.0):
        add_beveled_box(bm_br, (0.0, sy_s * 0.985, 0.25), (0.64, 0.030, 0.17), bevel=0.006)
        add_beveled_box(bm_dk, (0.0, sy_s * 0.996, 0.25), (0.56, 0.020, 0.12), bevel=0.004)
    add_quad_panel(bm_scr, (0.0, -1.008, 0.25), 0.50, 0.095, rot_xyz=(0.0, 0.0, 0.0))

    # Rich dark imported volcanic loam mound + smooth river basalt stones
    for sx, rx, ry, rz in [(-0.68, 0.80, 0.78, 0.20), (0.0, 0.92, 0.80, 0.24), (0.68, 0.80, 0.78, 0.20)]:
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=20, v_segments=10, radius=1.0)
        for v in sub.verts:
            v.co = Vector((sx + v.co.x * rx, v.co.y * ry, 0.22 + max(0.0, v.co.z) * rz))
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.8)
        _merge_bm(bm_soil, sub)

    add_river_pebbles(bm_st, [
        (-1.12, -0.25, 0.36, 0.14, 0.11, 0.06, 0.4),
        (-0.88, 0.34, 0.37, 0.12, 0.09, 0.055, 1.2),
        (-0.34, 0.42, 0.39, 0.15, 0.10, 0.065, 2.1),
        (0.46, 0.38, 0.38, 0.13, 0.11, 0.06, 0.8),
        (1.06, -0.18, 0.36, 0.14, 0.10, 0.058, 1.7),
        (0.76, -0.44, 0.37, 0.11, 0.09, 0.05, 2.6),
        (-0.14, -0.46, 0.39, 0.13, 0.09, 0.055, 0.3),
        (1.22, 0.22, 0.35, 0.10, 0.08, 0.048, 1.1),
    ])

    # === SACRED ITHORIAN BAFFORR SAPLINGS (Silvery-Brown Fluted Branching Trunks -> 3.28 m!) ===
    main_pts = [
        (0.14, 0.08, 0.28),
        (0.18, 0.12, 0.85),
        (0.08, 0.16, 1.48),
        (0.16, 0.10, 2.15),
        (0.10, 0.12, 2.75),
        (0.14, 0.08, 3.16),
    ]
    add_curved_branch(bm_bark, main_pts, [0.088, 0.072, 0.058, 0.044, 0.030, 0.016], segs=14)
    # 5 graceful ascending Bafforr canopy boughs fanning out organically from the main trunk!
    boughs = [
        ([(0.12, 0.14, 1.35), (0.46, 0.26, 1.72), (0.76, 0.32, 2.02)], [0.036, 0.024, 0.012]),
        ([(0.10, 0.15, 1.62), (-0.28, -0.12, 1.98), (-0.56, -0.26, 2.26)], [0.034, 0.022, 0.011]),
        ([(0.15, 0.11, 2.05), (0.50, -0.20, 2.42), (0.74, -0.34, 2.66)], [0.032, 0.020, 0.010]),
        ([(0.12, 0.12, 2.48), (-0.24, 0.34, 2.80), (-0.46, 0.44, 3.00)], [0.028, 0.018, 0.009]),
        ([(0.11, 0.11, 2.72), (0.34, 0.18, 3.04), (0.46, 0.20, 3.24)], [0.024, 0.015, 0.008]),
    ]
    for bpts, brads in boughs:
        add_curved_branch(bm_bark, bpts, brads, segs=10)
        # Lush umbrella-canopy Bafforr frond rosette at each bough tip + mid-node!
        for tip_idx, scale_f in ((1, 0.85), (2, 1.0)):
            tp = bpts[tip_idx]
            for li in range(6):
                yaw = tip_idx * 0.9 + (li / 6.0) * math.tau
                pitch = 0.22 + (li % 3) * 0.22
                dst = bm_lg if (tip_idx + li) % 2 == 0 else bm_le
                add_sculpted_leaf_blade(dst, tp, yaw, pitch, 0.46 * scale_f, 0.17 * scale_f, droop=0.30, cup_depth=0.024, segs=6)

    # Crown canopy burst at apex of sacred Bafforr sapling (Z = 3.10 .. 3.30 m)
    for li in range(8):
        yaw = (li / 8.0) * math.tau
        dst = bm_lg if li % 2 == 0 else bm_le
        add_sculpted_leaf_blade(dst, (0.14, 0.08, 3.12), yaw, 0.35 + (li % 2) * 0.25, 0.44, 0.16, droop=0.28, cup_depth=0.022, segs=6)

    # Secondary forked Bafforr sapling on left side of planter bed (Z = 0.28 .. 1.92 m)
    sub_pts = [(-0.62, -0.06, 0.28), (-0.68, -0.02, 0.78), (-0.58, 0.08, 1.28), (-0.64, 0.12, 1.72)]
    add_curved_branch(bm_bark, sub_pts, [0.056, 0.044, 0.032, 0.015], segs=12)
    sub_b = [(-0.62, 0.04, 1.08), (-0.96, 0.20, 1.42), (-1.12, 0.24, 1.62)]
    add_curved_branch(bm_bark, sub_b, [0.026, 0.017, 0.009], segs=8)
    for cp in [(-0.64, 0.12, 1.68), (-1.10, 0.24, 1.60), (-0.58, 0.08, 1.26)]:
        for li in range(6):
            yaw = (li / 6.0) * math.tau + cp[0]
            dst = bm_lg if li % 2 == 0 else bm_le
            add_sculpted_leaf_blade(dst, cp, yaw, 0.32 + (li % 2) * 0.20, 0.44, 0.16, droop=0.30, cup_depth=0.022, segs=6)

    # Lush Ithorian groundcover fern rosettes across soil bed (arching cleanly ABOVE marble rim!)
    for ci, (cx, cy, cz) in enumerate([(-1.04, -0.02, 0.42), (-0.30, -0.34, 0.43), (0.42, -0.30, 0.43), (0.98, 0.06, 0.42), (0.58, 0.34, 0.42)]):
        for li in range(7):
            yaw = ci * 0.7 + (li / 7.0) * math.tau
            pitch = 0.56 + (li % 3) * 0.18
            dst = bm_le if (ci + li) % 2 == 0 else bm_lg
            add_sculpted_leaf_blade(dst, (cx, cy, cz), yaw, pitch, 0.48 + (li % 2) * 0.14, 0.15, droop=0.32, segs=6)

    return [
        make_clean_mesh_obj("tplnt_marble", bm_mb, c.get("planter_marble"), smooth=True),
        make_clean_mesh_obj("tplnt_titanium", bm_ti, c.get("cage_titanium"), smooth=True),
        make_clean_mesh_obj("tplnt_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tplnt_trim", bm_dk, c.get("cage_gunmetal"), smooth=True),
        make_clean_mesh_obj("tplnt_screen", bm_scr, c.get("desk_screen_1k"), recalc_normals=False),
        make_clean_mesh_obj("tplnt_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tplnt_stones", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tplnt_bark", bm_bark, c.get("bark_bafforr"), smooth=True),
        make_clean_mesh_obj("tplnt_leaf_em", bm_le, c.get("leaf_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tplnt_leaf_gold", bm_lg, c.get("leaf_bafforr_gold"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 7. pr_tel_potted_plant.glb (plc_pplant01) — Dantooine Blba & Meadow Fern Transplant!
#    Vanilla plc_pplant01: X=[-0.59,0.63], Y=[-0.60,0.68], Z=[0.0,1.15]
#    Upgraded per #187: fluted ivory-ceramic & brushed-alloy hydroponic pot, ZERO wall-clipping,
#    arching emerald-sage meadow ferns + delicate warm golden-amber Dantooine blossom stalks!
# ---------------------------------------------------------------------------

def build_tel_potted_plant(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_pot = bmesh.new()
    bm_ti = bmesh.new()
    bm_br = bmesh.new()
    bm_soil = bmesh.new()
    bm_st = bmesh.new()
    bm_le = bmesh.new()
    bm_lo = bmesh.new()
    bm_bl = bmesh.new()

    # Sleek 48-seg Republic/Ithorian ivory-ceramic & brushed-alloy hydroponic bowl (Z = 0.0 .. 0.44 m)
    bowl_profile = [
        (0.02, 0.00),
        (0.26, 0.00),
        (0.285, 0.04),
        (0.37, 0.22),
        (0.415, 0.36),
        (0.405, 0.43),
        (0.355, 0.43),
        (0.335, 0.35),
        (0.02, 0.31),
    ]
    add_lathe(bm_pot, bowl_profile, segs=48, center=(0.0, 0.0, 0.0))
    # Brushed-alloy base foot collar & bronze hydroponic mist rim band + 12 subtle exterior vertical flutes!
    add_annulus_ring(bm_ti, (0.0, 0.0), r_in=0.255, r_out=0.292, z_bot=0.00, z_top=0.052, segs=48, bevel=0.006)
    add_torus_ring(bm_br, (0.0, 0.0, 0.405), 0.416, 0.015, major_segs=48, minor_segs=10)
    for fi in range(12):
        ang = (fi / 12.0) * math.tau
        ca, sa = math.cos(ang), math.sin(ang)
        add_curved_branch(
            bm_ti,
            [
                (ca * 0.288, sa * 0.288, 0.045),
                (ca * 0.374, sa * 0.374, 0.220),
                (ca * 0.418, sa * 0.418, 0.360),
                (ca * 0.412, sa * 0.412, 0.398),
            ],
            [0.010, 0.012, 0.011, 0.008],
            segs=6,
        )

    # Dark mossy humus soil mound + smooth river pebbles
    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=20, v_segments=10, radius=1.0)
    for v in sub.verts:
        v.co = Vector((v.co.x * 0.34, v.co.y * 0.34, 0.35 + max(0.0, v.co.z) * 0.09))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=1.0)
    _merge_bm(bm_soil, sub)
    add_river_pebbles(bm_st, [
        (0.18, 0.14, 0.41, 0.055, 0.045, 0.025, 0.3),
        (-0.20, 0.08, 0.41, 0.050, 0.042, 0.024, 1.2),
        (0.04, -0.22, 0.40, 0.058, 0.044, 0.024, 2.4),
        (-0.14, -0.18, 0.41, 0.048, 0.038, 0.022, 0.9),
    ])

    # === ARCHING DANTOOINE MEADOW FERNS (STRICTLY ABOVE RIM — ZERO BOWL WALL CLIPPING!) ===
    tiers = [
        (10, 0.435, 0.72, 0.56, 0.135, 0.24),
        (8,  0.445, 0.96, 0.66, 0.140, 0.22),
        (6,  0.455, 1.18, 0.68, 0.125, 0.18),
    ]
    for ti, (cnt, z0, pitch, length, width, droop) in enumerate(tiers):
        for li in range(cnt):
            yaw = ti * 0.45 + (li / cnt) * math.tau
            ox, oy = math.cos(yaw) * 0.055, math.sin(yaw) * 0.055
            dst = bm_le if (ti + li) % 2 == 0 else bm_lo
            add_sculpted_leaf_blade(dst, (ox, oy, z0), yaw, pitch, length, width, droop=droop, cup_depth=0.022, segs=7)

    # === 7 DELICATE WARM GOLDEN-AMBER DANTOOINE BLBA SAVANNA BLOSSOM STALKS (reaching ~1.13 m!) ===
    for si in range(7):
        ang = si * 0.90 + 0.25
        rad_out = 0.12 + (si % 3) * 0.11
        h_tip = 0.88 + (si % 3) * 0.115
        p0 = (math.cos(ang) * 0.06, math.sin(ang) * 0.06, 0.42)
        p1 = (math.cos(ang) * (rad_out * 0.65), math.sin(ang) * (rad_out * 0.65), (0.42 + h_tip) * 0.54)
        p2 = (math.cos(ang) * rad_out, math.sin(ang) * rad_out, h_tip)
        add_curved_branch(bm_lo, [p0, p1, p2], [0.011, 0.008, 0.006], segs=8)
        add_sculpted_blossom(bm_bl, bm_br, p2, n_petals=5, radius=0.072 + (si % 2) * 0.014, pitch=0.42, yaw_off=ang, cup=0.015)

    return [
        make_clean_mesh_obj("tpot1_bowl", bm_pot, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("tpot1_alloy", bm_ti, c.get("cage_titanium"), smooth=True),
        make_clean_mesh_obj("tpot1_rim", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tpot1_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tpot1_pebbles", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tpot1_leaf_em", bm_le, c.get("leaf_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpot1_leaf_ol", bm_lo, c.get("leaf_olive"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpot1_blossoms", bm_bl, c.get("blossom_dantooine_gold"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 8. pr_tel_potted_urn.glb (plc_pplant02) — Onderon/Dxun Jungle Orchid-Frond Specimen Urn!
#    Vanilla plc_pplant02: X=[-0.55,0.59], Y=[-0.58,0.63], Z=[0.0,1.35]
#    Upgraded per #187: fluted Ithorian ceramic specimen urn, coiled Onderon jungle vines,
#    ribbed deep-green tropical broad-leaves & exotic burnt-amber / muted-violet orchid bracts!
# ---------------------------------------------------------------------------

def build_tel_potted_urn(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_urn = bmesh.new()
    bm_br = bmesh.new()
    bm_soil = bmesh.new()
    bm_vn = bmesh.new()
    bm_le = bmesh.new()
    bm_lg = bmesh.new()
    bm_or = bmesh.new()

    # Fluted Ithorian stone-ceramic specimen urn matching vanilla plc_pplant02 silhouette (Z = 0.0 .. 0.62 m)
    urn_profile = [
        (0.02, 0.00),
        (0.24, 0.00),
        (0.25, 0.035),
        (0.18, 0.095),
        (0.22, 0.16),
        (0.30, 0.28),
        (0.285, 0.42),
        (0.23, 0.54),
        (0.265, 0.585),
        (0.265, 0.62),
        (0.22, 0.62),
        (0.20, 0.54),
        (0.02, 0.50),
    ]
    add_lathe(bm_urn, urn_profile, segs=48, center=(0.0, 0.0, 0.0))
    add_torus_ring(bm_br, (0.0, 0.0, 0.598), 0.268, 0.015, major_segs=48, minor_segs=10)
    add_torus_ring(bm_br, (0.0, 0.0, 0.535), 0.236, 0.010, major_segs=48, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.095), 0.188, 0.012, major_segs=48, minor_segs=10)
    # 12 subtle architectural fluted ribs around the urn belly
    for fi in range(12):
        ang = (fi / 12.0) * math.tau
        pts_rib = [
            (math.cos(ang) * 0.215, math.sin(ang) * 0.215, 0.155),
            (math.cos(ang) * 0.302, math.sin(ang) * 0.302, 0.285),
            (math.cos(ang) * 0.286, math.sin(ang) * 0.286, 0.420),
            (math.cos(ang) * 0.234, math.sin(ang) * 0.234, 0.530),
        ]
        add_curved_branch(bm_br, pts_rib, [0.008, 0.011, 0.010, 0.007], segs=6)

    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=18, v_segments=8, radius=1.0)
    for v in sub.verts:
        v.co = Vector((v.co.x * 0.21, v.co.y * 0.21, 0.54 + max(0.0, v.co.z) * 0.06))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=1.0)
    _merge_bm(bm_soil, sub)

    # === 3 COILED ONDERON/DXUN JUNGLE-VINE STEMS SPIRALING UPWARD (Z = 0.56 .. 1.32 m!) ===
    for vi in range(3):
        a0 = (vi / 3.0) * math.tau
        h_max = 1.16 + vi * 0.075
        v_pts = []
        v_rads = []
        for s in range(7):
            t = s / 6.0
            ang = a0 + t * 2.55
            r_v = 0.07 + 0.10 * math.sin(t * math.pi)
            v_pts.append((math.cos(ang) * r_v, math.sin(ang) * r_v, 0.55 + (h_max - 0.55) * t))
            v_rads.append(0.018 * (1.0 - 0.55 * t))
        add_curved_branch(bm_vn, v_pts, v_rads, segs=8)
        # Exotic sculpted Onderon/Dxun burnt-amber & muted-violet orchid-bract blooms along each coiled vine!
        for bi in (4, 6):
            bp = v_pts[bi]
            add_sculpted_blossom(
                bm_or, bm_br, bp, n_petals=5, radius=0.095 if bi == 6 else 0.078,
                pitch=0.38, yaw_off=a0 + bi, cup=0.022, droop=0.16,
            )

    # Lush arching ribbed deep-green tropical broad-leaves bursting cleanly ABOVE the urn rim!
    tiers = [
        (8, 0.60, 0.66, 0.62, 0.145, 0.30),
        (6, 0.61, 0.94, 0.72, 0.140, 0.24),
        (5, 0.62, 1.18, 0.70, 0.120, 0.18),
    ]
    for ti, (cnt, z0, pitch, length, width, droop) in enumerate(tiers):
        for li in range(cnt):
            yaw = ti * 0.55 + (li / cnt) * math.tau
            ox, oy = math.cos(yaw) * 0.04, math.sin(yaw) * 0.04
            dst = bm_le if (ti + li) % 2 == 0 else bm_lg
            add_sculpted_leaf_blade(dst, (ox, oy, z0), yaw, pitch, length, width, droop=droop, cup_depth=0.024, segs=7)

    return [
        make_clean_mesh_obj("tpot2_urn", bm_urn, c.get("urn_ceramic"), smooth=True),
        make_clean_mesh_obj("tpot2_trim", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tpot2_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tpot2_vines", bm_vn, c.get("bark_wood"), smooth=True),
        make_clean_mesh_obj("tpot2_leaf_em", bm_le, c.get("leaf_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpot2_leaf_gold", bm_lg, c.get("leaf_bafforr_gold"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpot2_orchids", bm_or, c.get("blossom_dxun_violet"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 9. pr_tel_czerka_sign.glb (plc_czsign) — Elevated Czerka Corporation Lightbox Sign
#    Vanilla plc_czsign: X=[-0.06,0.05], Y=[-1.45,1.45], Z=[3.61,5.90], faces -X tilted -10 deg!
#    CRITICAL: target_min_z = None so it preserves exact elevated hanging Z = 3.61..5.90 m!
# ---------------------------------------------------------------------------

def build_tel_czerka_sign(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_pan = bmesh.new()

    center = Vector((0.0, 0.0, 4.755))
    # Rotate around Y by -10 deg so -X face tilts slightly downward toward player: normal (-0.985, 0, -0.174)!
    tilt_y = math.radians(-10.0)
    rot_m = Euler((0.0, tilt_y, 0.0), "XYZ").to_matrix().to_4x4()
    xform = Matrix.Translation(center) @ rot_m

    # Beveled brushed antique-bronze outer lightbox frame (2.90 m wide along Y, 2.24 m tall along Z, 0.10 m thick along X)
    add_beveled_box(bm_dk, (0.015, 0.0, 0.0), (0.085, 2.90, 2.24), bevel=0.014)
    # 4 raised chamfered bronze perimeter frame moldings framing the glowing Czerka emblem
    for sy in (-1.385, 1.385):
        add_beveled_box(bm_br, (-0.018, sy, 0.0), (0.072, 0.13, 2.26), bevel=0.012)
    for sz in (-1.055, 1.055):
        add_beveled_box(bm_br, (-0.018, 0.0, sz), (0.072, 2.90, 0.13), bevel=0.012)
    # Corner bracket reinforcement plates & top suspension anchor lugs
    for sy in (-1.34, 1.34):
        for sz in (-1.01, 1.01):
            add_beveled_box(bm_dk, (-0.032, sy, sz), (0.048, 0.18, 0.18), bevel=0.008)
        add_beveled_box(bm_dk, (0.02, sy * 0.65, 1.15), (0.08, 0.12, 0.10), bevel=0.006)

    bmesh.ops.transform(bm_br, matrix=xform, verts=bm_br.verts)
    bmesh.ops.transform(bm_dk, matrix=xform, verts=bm_dk.verts)

    # 1024x1024 Upright Czerka Corporation Emblem Panel facing -X (normal = (-0.985, 0, -0.174))
    # Looking from -X toward +X: right is -Y, left is +Y, up is +Z!
    # Check CCW normal: (v1-v0) x (v2-v0) = (0, -W, 0) x (0, 0, +H) = (-W*H, 0, 0) -> points -X!
    uv_layer = bm_pan.loops.layers.uv.verify()
    hw, hh = 1.32, 0.99
    pts = [
        Vector((-0.034, hw, -hh)),   # bottom-left (u=0, v=0)
        Vector((-0.034, -hw, -hh)),  # bottom-right (u=1, v=0)
        Vector((-0.034, -hw, hh)),   # top-right (u=1, v=1)
        Vector((-0.034, hw, hh)),    # top-left (u=0, v=1)
    ]
    face = bm_pan.faces.new([bm_pan.verts.new(xform @ p) for p in pts])
    for lp, uv in zip(face.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
        lp[uv_layer].uv = uv

    return [
        make_clean_mesh_obj("tcz_frame", bm_br, c.get("cage_bronze"), smooth=False),
        make_clean_mesh_obj("tcz_housing", bm_dk, c.get("cage_gunmetal"), smooth=False),
        make_clean_mesh_obj("tcz_emblem", bm_pan, c.get("czerka_panel_1k"), recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 10. pr_tel_double_bed.glb (plc_bed2) — Telos Residential Suite Cantilevered Double Bed
#     Vanilla plc_bed2: X=[-1.02,+1.46], Y=[-1.48,+1.49], Z=[0.00,0.58]
#     Exact iconic Star Wars T-shaped cantilevered floating bed + integrated dual nightstands at +X!
# ---------------------------------------------------------------------------

def build_tel_double_bed(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_st = bmesh.new()
    bm_dk = bmesh.new()
    bm_br = bmesh.new()
    bm_mat = bmesh.new()
    bm_duv = bmesh.new()
    bm_pil = bmesh.new()
    bm_gl = bmesh.new()

    # === 1. GROUNDED HEADBOARD CREDENZA & DUAL INTEGRATED NIGHTSTANDS (+X wall, Z=0.00..0.48 m) ===
    # Full-width recessed dark floor plinth & brushed slate-steel credenza body (X=+0.62..+1.45, Y=-1.47..+1.48)
    add_beveled_box(bm_dk, (1.03, 0.005, 0.045), (0.80, 2.91, 0.09), bevel=0.008)
    add_beveled_box(bm_st, (1.04, 0.005, 0.255), (0.82, 2.95, 0.35), bevel=0.016)
    # Recessed dark back bulkhead wall liner along +X (+1.45)
    add_beveled_box(bm_dk, (1.435, 0.005, 0.28), (0.045, 2.90, 0.44), bevel=0.008)

    # Dual integrated bedside nightstands flanking the double mattress (Y = -1.21 and Y = +1.22)
    for sy in (-1.21, 1.22):
        # Flush dark slate bedside tray inlay on top of each nightstand wing
        add_beveled_box(bm_dk, (1.00, sy, 0.438), (0.72, 0.46, 0.022), bevel=0.006)
        add_beveled_box(bm_br, (1.00, sy, 0.448), (0.64, 0.38, 0.008), bevel=0.002)
        # Front-facing bedside stowage drawer & machined bronze handle pull (facing -X)
        add_beveled_box(bm_dk, (0.625, sy, 0.25), (0.032, 0.44, 0.22), bevel=0.006)
        add_beveled_box(bm_br, (0.608, sy, 0.28), (0.016, 0.16, 0.022), bevel=0.003)
        # Subtle warm amber bedside sconce recess strip along the rear edge of each nightstand
        add_beveled_box(bm_gl, (1.35, sy, 0.452), (0.035, 0.30, 0.014), bevel=0.003)

    # === 2. SLEEK CANTILEVERED FLOATING PLATFORM DECK (X=-1.01..+0.94, Y=-0.96..+0.96, Z=0.31..0.44 m) ===
    # Structural recessed under-deck steel cantilever I-beam support frame tapering forward cleanly
    add_tapered_box(bm_dk, (0.06, 0.0, 0.305), (1.36, 1.56), (1.84, 1.84), 0.075, bevel=0.010)
    # Recessed warm indirect floor-wash cove strip under the floating cantilever!
    add_beveled_box(bm_gl, (-0.12, 0.0, 0.270), (1.16, 1.44, 0.010), bevel=0.002)
    # Main chamfered-corner floating durasteel mattress tray matching vanilla plc_bed2's exact 45° foot chamfers!
    sub = bmesh.new()
    # 6-point chamfered rectangle in XY: square rear at X=+0.96, 45° chamfered front corners at X=-1.015
    c_foot = 0.12
    pts2d = [
        (-1.015 + c_foot, -0.965),
        (0.96, -0.965),
        (0.96, 0.965),
        (-1.015 + c_foot, 0.965),
        (-1.015, 0.965 - c_foot),
        (-1.015, -0.965 + c_foot),
    ]
    z_lo, z_hi = 0.335, 0.440
    bot = [sub.verts.new(Vector((x, y, z_lo))) for x, y in pts2d]
    top = [sub.verts.new(Vector((x, y, z_hi))) for x, y in pts2d]
    sub.faces.new(list(reversed(bot)))
    sub.faces.new(top)
    n = len(pts2d)
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new([bot[i], bot[ni], top[ni], top[i]])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    bmesh.ops.bevel(sub, geom=list(sub.edges), offset=0.014, segments=2, affect="EDGES")
    auto_box_uv(sub, scale=0.55)
    _merge_bm(bm_st, sub)

    # Dark anodized perimeter bumper trim strips around floating platform edges
    for sy in (-0.965, 0.965):
        add_beveled_box(bm_dk, (0.02, sy, 0.388), (1.74, 0.024, 0.036), bevel=0.004)
    add_beveled_box(bm_dk, (-1.015, 0.0, 0.388), (0.024, 1.66, 0.036), bevel=0.004)

    # === 3. LOW-PROFILE ARCHITECTURAL HEADBOARD BOLSTER (+X, Z=0.43..0.575 m) ===
    add_tapered_box(bm_st, (1.26, 0.0, 0.502), (0.36, 1.94), (0.28, 1.88), 0.142, bevel=0.016)
    add_beveled_box(bm_dk, (1.10, 0.0, 0.520), (0.055, 1.72, 0.088), bevel=0.008)
    # Recessed warm headboard reading accent bar
    add_beveled_box(bm_gl, (1.072, 0.0, 0.542), (0.014, 1.38, 0.016), bevel=0.003)

    # === 4. PLUSH QUILTED DOUBLE MATTRESS, INDIGO DUVET THROW & TWIN PILLOWS (Z=0.43..0.575 m) ===
    # Main quilted synth-leather double mattress (coplanar holding loops -> zero ballooning!)
    add_cushion_box(bm_mat, (-0.01, 0.0, 0.482), (1.84, 1.74, 0.105), bevel=0.026, segs=3)
    # Draped Republic slate-indigo woven luxury duvet blanket covering lower two-thirds of the mattress
    add_cushion_box(bm_duv, (-0.34, 0.0, 0.502), (1.24, 1.79, 0.092), bevel=0.024, segs=3)
    # Subtle folded turn-down lapel cuff across the top edge of the duvet
    add_cushion_box(bm_duv, (0.24, 0.0, 0.542), (0.18, 1.78, 0.036), bevel=0.012, segs=2)
    # Dual sculpted plush pillows side-by-side leaning gently against the +X headboard bolster
    for py in (-0.43, 0.43):
        add_cushion_box(bm_pil, (0.76, py, 0.542), (0.36, 0.72, 0.082), bevel=0.024, segs=3, rot_xyz=(0.0, -0.14, 0.0))

    return [
        make_clean_mesh_obj("tbed2_steel", bm_st, c.get("desk_slate"), smooth=True),
        make_clean_mesh_obj("tbed2_dark", bm_dk, c.get("comm_dark"), smooth=True),
        make_clean_mesh_obj("tbed2_bronze", bm_br, c.get("cage_bronze"), smooth=False),
        make_clean_mesh_obj("tbed2_mattress", bm_mat, c.get("bed_mattress_leather"), smooth=True),
        make_clean_mesh_obj("tbed2_duvet", bm_duv, c.get("bed_duvet_indigo"), smooth=True),
        make_clean_mesh_obj("tbed2_pillows", bm_pil, c.get("bed_pillow_slate"), smooth=True),
        make_clean_mesh_obj("tbed2_glow", bm_gl, c.get("bed_amber_glow"), smooth=False),
    ]


# ---------------------------------------------------------------------------
# 11. pr_tel_bachaani.glb (TemplateResRef: plant_tel002, tag: smug_plant)
#     UNIQUE Sidequest Bachaani Medicinal Flora Specimen in 204tel Ithorian Vivarium!
#     Matches plc_planter2 stadium footprint (3.44 x 2.00 x 3.32 m) while standing out
#     unmistakably with a bronze-titanium open-arch climate-cradle & luminous blossoms!
# ---------------------------------------------------------------------------

def build_tel_bachaani(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()
    bm_ti = bmesh.new()
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_gl = bmesh.new()
    bm_scr = bmesh.new()
    bm_soil = bmesh.new()
    bm_st = bmesh.new()
    bm_bark = bmesh.new()
    bm_lf = bmesh.new()
    bm_bl = bmesh.new()

    # Honed pale-marble specimen basin ringed with warm bronze & titanium hydroponic collar
    add_stadium_wall(bm_dk, half_straight_x=0.74, r_out=0.95, r_in=0.76, z_bot=0.00, z_top=0.065, arc_segs=28, bevel=0.008)
    add_stadium_wall(bm_mb, half_straight_x=0.74, r_out=0.98, r_in=0.78, z_bot=0.06, z_top=0.445, arc_segs=28, bevel=0.024)
    add_stadium_wall(bm_br, half_straight_x=0.74, r_out=0.82, r_in=0.77, z_bot=0.438, z_top=0.482, arc_segs=28, bevel=0.006)
    # Recessed luminous icy-cyan biometric mist ring around inner rim
    add_stadium_wall(bm_gl, half_straight_x=0.74, r_out=0.785, r_in=0.765, z_bot=0.460, z_top=0.484, arc_segs=28, bevel=0.003)

    # Prominent front & rear specimen diagnostic telemetry plaques
    for sy_s in (-1.0, 1.0):
        add_beveled_box(bm_br, (0.0, sy_s * 0.988, 0.25), (0.82, 0.036, 0.20), bevel=0.007)
        add_beveled_box(bm_dk, (0.0, sy_s * 1.002, 0.25), (0.72, 0.022, 0.14), bevel=0.004)
    add_quad_panel(bm_scr, (0.0, -1.016, 0.25), 0.66, 0.11, rot_xyz=(0.0, 0.0, 0.0))

    # === ITHORIAN SECURITY CONTAINMENT EMITTER RING (Flush on outer marble rim, Z = 0.440..0.520 m) ===
    # Low-profile brushed-gunmetal track + 8 symmetrically spaced bronze projector housings & cyan pips
    z_shield_rim = 0.478
    add_stadium_emitter_track(
        bm_dk, half_straight_x=0.74, r_mid=0.888, z_bot=0.440, z_top=z_shield_rim,
        half_w_bot=0.042, half_w_top=0.026, n_segs=28,
    )
    for ex, ey, enx, eny, _, _ in _sample_stadium_perimeter(0.74, 0.888, 8)[:-1]:
        add_emitter_nodule(
            bm_br, (ex, ey), (enx, eny), z_bot=0.472, z_top=0.506,
            half_n_bot=0.046, half_t_bot=0.072, half_n_top=0.034, half_t_top=0.054,
        )
        add_emitter_nodule(
            bm_gl, (ex, ey), (enx, eny), z_bot=0.504, z_top=0.520,
            half_n_bot=0.018, half_t_bot=0.038, half_n_top=0.012, half_t_top=0.028,
        )

    # === RETRACTABLE SINGLE-SIDED ITHORIAN CONTAINMENT SHIELD DOME (`pr_lid`, retracts to Z=0 on `open`!) ===
    bm_shield = bmesh.new()
    add_stadium_shield_dome(
        bm_shield, half_straight_x=0.74, r_base=0.888, z_base=z_shield_rim, height=2.50,
        n_segs=28, super_p=3.6, u_tiles=4.0,
    )
    lid_shield = make_retractable_lid_obj(
        "pr_lid",
        [(bm_shield, c.get("bachaani_shield"), True, False)],
        pivot=(0.0, 0.0, z_shield_rim),
        open_scale=(1.0, 1.0, 0.0),
    )

    # === BESPOKE ITHORIAN BRONZE-AND-TITANIUM OPEN-ARCH SPECIMEN CLIMATE-CRADLE (Z = 0.45 .. 2.78 m!) ===
    # Two soaring open semicircular containment arches crossing cleanly over the rare specimen
    # (Leaves interaction completely unobstructed while visually screaming "UNIQUE QUEST SPECIMEN"!)
    for arch_ang in (0.0, math.pi * 0.28, -math.pi * 0.28):
        ca, sa = math.cos(arch_ang), math.sin(arch_ang)
        span = 1.38 if arch_ang == 0.0 else 0.94
        apex_z = 2.72 if arch_ang == 0.0 else 2.24
        arch_pts = []
        arch_rads = []
        for si in range(15):
            t = si / 14.0
            a = t * math.pi
            r_x = math.cos(a) * span
            z = 0.45 + math.sin(a) * (apex_z - 0.45)
            arch_pts.append((r_x * ca, r_x * sa, z))
            arch_rads.append(0.032 if arch_ang == 0.0 else 0.022)
        add_curved_branch(bm_ti if arch_ang == 0.0 else bm_br, arch_pts, arch_rads, segs=10)
    # Floating overhead circular mist-emitter halo ring at Z = 2.66 m with glowing micro-mist ring!
    add_torus_ring(bm_br, (0.0, 0.0, 2.66), 0.56, 0.028, major_segs=40, minor_segs=10)
    add_torus_ring(bm_gl, (0.0, 0.0, 2.64), 0.53, 0.012, major_segs=40, minor_segs=8)

    # Dark volcanic soil mound + smooth basalt stones
    for sx, rx, ry, rz in [(-0.68, 0.80, 0.78, 0.20), (0.0, 0.92, 0.80, 0.26), (0.68, 0.80, 0.78, 0.20)]:
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=20, v_segments=10, radius=1.0)
        for v in sub.verts:
            v.co = Vector((sx + v.co.x * rx, v.co.y * ry, 0.22 + max(0.0, v.co.z) * rz))
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.8)
        _merge_bm(bm_soil, sub)
    add_river_pebbles(bm_st, [
        (-0.85, -0.22, 0.38, 0.13, 0.10, 0.06, 0.4),
        (0.88, 0.24, 0.38, 0.13, 0.10, 0.06, 1.3),
        (-0.42, 0.42, 0.40, 0.11, 0.09, 0.055, 2.1),
        (0.44, -0.40, 0.40, 0.12, 0.09, 0.055, 0.9),
    ])

    # === SCULPTURAL RARE BACHAANI MEDICINAL SPECIMEN (Twisting Silvery Stems + Luminous Violet/Amber Blossoms!) ===
    # Twin intertwined helical central stems rising up through the open climate-cradle to Z = 2.35 m
    for si in range(2):
        off_a = si * math.pi
        pts = []
        rads = []
        for k in range(8):
            t = k / 7.0
            ang = off_a + t * 3.1
            rad = 0.14 * math.sin(t * math.pi)
            pts.append((math.cos(ang) * rad, math.sin(ang) * rad, 0.34 + t * 1.92))
            rads.append(0.052 * (1.0 - 0.62 * t))
        add_curved_branch(bm_bark, pts, rads, segs=12)

    # 3 dramatic radiating tiers of silvery-emerald crystalline-veined Bachaani cradle fronds!
    for tier_i, (cnt, z0, pitch, length, width, droop) in enumerate([
        (10, 0.56, 0.65, 0.88, 0.20, 0.28),
        (8,  1.05, 0.52, 0.78, 0.18, 0.26),
        (7,  1.58, 0.44, 0.68, 0.16, 0.24),
        (6,  2.05, 0.58, 0.56, 0.14, 0.18),
    ]):
        for li in range(cnt):
            yaw = tier_i * 0.6 + (li / cnt) * math.tau
            ox, oy = math.cos(yaw) * 0.06, math.sin(yaw) * 0.06
            add_sculpted_leaf_blade(bm_lf, (ox, oy, z0), yaw, pitch, length, width, droop=droop, cup_depth=0.030, segs=7)

    # Grand glowing pale-violet & warm-amber crystalline-veined Bachaani crown lotus centerpiece (Z = 2.24 m)!
    add_sculpted_blossom(bm_bl, bm_gl, (0.0, 0.0, 2.24), n_petals=8, radius=0.34, pitch=0.45, yaw_off=0.0, cup=0.048, droop=0.14)
    add_sculpted_blossom(bm_bl, None, (0.0, 0.0, 2.29), n_petals=6, radius=0.22, pitch=0.82, yaw_off=0.52, cup=0.036, droop=0.08)

    # 6 cascading satellite luminous Bachaani blossom stalks cradling the sides of the specimen!
    for bi in range(6):
        ang = (bi / 6.0) * math.tau + 0.3
        bx, by = math.cos(ang) * 0.64, math.sin(ang) * 0.44
        bz = 1.24 + (bi % 2) * 0.42
        add_curved_branch(bm_bark, [(0.0, 0.0, bz - 0.48), (bx * 0.55, by * 0.55, bz - 0.14), (bx, by, bz)], [0.022, 0.015, 0.010], segs=8)
        add_sculpted_blossom(bm_bl, bm_gl, (bx, by, bz), n_petals=6, radius=0.17, pitch=0.42, yaw_off=ang, cup=0.028, droop=0.14)

    return [
        make_clean_mesh_obj("tbach_marble", bm_mb, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("tbach_titanium", bm_ti, c.get("cage_titanium"), smooth=True),
        make_clean_mesh_obj("tbach_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tbach_dark", bm_dk, c.get("cage_gunmetal"), smooth=True),
        make_clean_mesh_obj("tbach_glow", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        make_clean_mesh_obj("tbach_screen", bm_scr, c.get("desk_screen_1k"), recalc_normals=False),
        make_clean_mesh_obj("tbach_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tbach_stones", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tbach_bark", bm_bark, c.get("bark_bafforr"), smooth=True),
        make_clean_mesh_obj("tbach_leaves", bm_lf, c.get("leaf_silver_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tbach_blossoms", bm_bl, c.get("blossom_bachaani_lume"), smooth=True, recalc_normals=False),
        lid_shield,
    ]


# ---------------------------------------------------------------------------
# 12. pr_tel_marble_fountain.glb (plc_fntnmrbl) — Grand Ithorian Compound Marble Wall-Spout Fountain
#     Vanilla plc_fntnmrbl: X=[-1.98,+1.98], Y=[-1.00,+1.71], Z=[0.0,1.32]
# ---------------------------------------------------------------------------

def build_tel_marble_fountain(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()
    bm_sv = bmesh.new()
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_gl = bmesh.new()
    bm_st = bmesh.new()
    bm_ms = bmesh.new()
    bm_wt = bmesh.new()
    bm_wf = bmesh.new()

    # Grand smooth stadium honed-marble basin (X=[-1.96,+1.96], Y=[-0.98,+0.98], Z=0.0..0.52 m)
    add_stadium_wall(bm_dk, half_straight_x=0.98, r_out=0.96, r_in=0.76, z_bot=0.00, z_top=0.08, arc_segs=32, bevel=0.008)
    add_stadium_wall(bm_mb, half_straight_x=0.98, r_out=0.98, r_in=0.78, z_bot=0.075, z_top=0.50, arc_segs=32, bevel=0.026)
    add_stadium_wall(bm_br, half_straight_x=0.98, r_out=0.83, r_in=0.77, z_bot=0.485, z_top=0.520, arc_segs=32, bevel=0.006)
    # Recessed underwater aquamarine aeration ring inside the stadium basin
    add_stadium_wall(bm_gl, half_straight_x=0.98, r_out=0.782, r_in=0.764, z_bot=0.28, z_top=0.315, arc_segs=32, bevel=0.003)

    # Dark interior floor slab & smooth river basalt pebbles beneath the shimmering pool
    add_beveled_box(bm_dk, (0.0, 0.0, 0.05), (3.44, 1.54, 0.10), bevel=0.010)
    pebbles = []
    for i in range(28):
        px = -1.45 + (i % 7) * 0.48 + ((i // 7) % 2) * 0.16
        py = -0.52 + (i // 7) * 0.34 + ((i % 3) - 1) * 0.08
        pebbles.append((px, py, 0.115, 0.085 + (i % 3) * 0.02, 0.065 + (i % 2) * 0.02, 0.032, i * 0.7))
    add_river_pebbles(bm_st, pebbles)

    # Delicate aquatic Ithorian moss & slender reeds along the two curved stadium corners
    for sx in (-1.52, 1.52):
        for sy in (-0.28, 0.28):
            add_river_pebbles(bm_ms, [(sx, sy, 0.34, 0.12, 0.10, 0.04, sx + sy)])
            add_reed_tuft(bm_ms, (sx, sy, 0.35), n_blades=7, height=0.32, yaw_off=sx)

    # Sculpted rear honed-marble & brushed-platinum laminar spout pillar (+Y = +0.76 .. +1.68, Z = 0 .. 1.32 m!)
    add_tapered_box(bm_mb, (0.0, 1.24, 0.44), (1.34, 0.84), (1.18, 0.72), 0.88, bevel=0.024)
    add_beveled_box(bm_br, (0.0, 0.84, 0.56), (1.10, 0.08, 0.06), bevel=0.008)
    # Upper curved laminar nozzle hood rising to Z = 1.32 m (exact vanilla plc_fntnmrbl silhouette!)
    add_tapered_box(bm_sv, (0.0, 1.18, 1.08), (0.50, 0.66), (0.38, 0.54), 0.46, bevel=0.022)
    add_cylinder(bm_br, (0.0, 0.86, 1.16), 0.12, 0.10, 0.20, segs=28, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_cylinder(bm_gl, (0.0, 0.76, 1.16), 0.085, 0.085, 0.04, segs=28, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Parabolic cascading translucent waterfall curtain arcing gracefully from the upper spout into the pool!
    uv_layer = bm_wf.loops.layers.uv.verify()
    grid_wf = []
    for ri in range(10):
        t = ri / 9.0  # 0 at spout (z=1.15, y=0.76), 1 at pool (z=0.35, y=0.22)
        z = 1.15 - 0.80 * (t ** 1.65)
        y = 0.76 - 0.54 * t
        half_w = 0.075 + 0.14 * t
        ring = []
        for si in range(9):
            u = si / 8.0
            x = (u * 2.0 - 1.0) * half_w
            ring.append(bm_wf.verts.new((x, y, z)))
        grid_wf.append(ring)
    for ri in range(9):
        v0, v1 = 1.0 - (ri + 1) / 9.0, 1.0 - ri / 9.0
        for si in range(8):
            u0, u1 = si / 8.0, (si + 1) / 8.0
            face = bm_wf.faces.new((grid_wf[ri + 1][si], grid_wf[ri + 1][si + 1], grid_wf[ri][si + 1], grid_wf[ri][si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    # Main stadium shimmering animated aquamarine water surface (Z = 0.35 m)
    add_disc_cap(bm_wt, (-0.98, 0.0, 0.35), radius=0.775, segs=32, uv_scale=1.0, facing_up=True)
    add_disc_cap(bm_wt, (0.98, 0.0, 0.35), radius=0.775, segs=32, uv_scale=1.0, facing_up=True)
    w_uv = bm_wt.loops.layers.uv.verify()
    wf = bm_wt.faces.new([
        bm_wt.verts.new((-0.98, -0.775, 0.352)),
        bm_wt.verts.new((0.98, -0.775, 0.352)),
        bm_wt.verts.new((0.98, 0.775, 0.352)),
        bm_wt.verts.new((-0.98, 0.775, 0.352)),
    ])
    for lp, uv in zip(wf.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
        lp[w_uv].uv = uv

    return [
        make_clean_mesh_obj("tmfntn_marble", bm_mb, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("tmfntn_silver", bm_sv, c.get("fountain_silver"), smooth=True),
        make_clean_mesh_obj("tmfntn_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tmfntn_dark", bm_dk, c.get("fountain_basin_dark"), smooth=True),
        make_clean_mesh_obj("tmfntn_glow", bm_gl, c.get("cage_emitter_glow"), smooth=True),
        make_clean_mesh_obj("tmfntn_pebbles", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tmfntn_moss", bm_ms, c.get("aquatic_moss"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tmfntn_water", bm_wt, c.get("fountain_water"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tmfntn_waterfall", bm_wf, c.get("fountain_waterfall"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 13. pr_tel_alien_planter_low.glb (plc_plant1) — Manaan/Kashyyyk Cupped-Lotus Basin
#     Vanilla plc_plant1: X=[-0.81,+0.83], Y=[-0.79,+0.70], Z=[0.0,1.35] (10x in 204tel!)
# ---------------------------------------------------------------------------

def build_tel_alien_planter_low(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()
    bm_br = bmesh.new()
    bm_soil = bmesh.new()
    bm_st = bmesh.new()
    bm_bark = bmesh.new()
    bm_le = bmesh.new()
    bm_bl = bmesh.new()

    # Low sculpted faceted 16-sided honed travertine stone basin (honoring vanilla plc_plant1.png!)
    basin_prof = [
        (0.02, 0.00),
        (0.62, 0.00),
        (0.76, 0.14),
        (0.78, 0.44),
        (0.73, 0.52),
        (0.62, 0.52),
        (0.60, 0.42),
        (0.02, 0.36),
    ]
    add_lathe(bm_mb, basin_prof, segs=16, center=(0.0, 0.0, 0.0))
    add_torus_ring(bm_br, (0.0, 0.0, 0.505), 0.74, 0.020, major_segs=32, minor_segs=10)

    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=20, v_segments=10, radius=1.0)
    for v in sub.verts:
        v.co = Vector((v.co.x * 0.62, v.co.y * 0.62, 0.42 + max(0.0, v.co.z) * 0.12))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=0.8)
    _merge_bm(bm_soil, sub)
    add_river_pebbles(bm_st, [
        (0.36, 0.22, 0.49, 0.10, 0.08, 0.045, 0.5),
        (-0.38, 0.18, 0.49, 0.09, 0.07, 0.04, 1.7),
        (0.08, -0.40, 0.48, 0.11, 0.08, 0.045, 2.5),
        (-0.26, -0.32, 0.49, 0.09, 0.07, 0.04, 0.2),
    ])

    # Graceful central curving Manaan/Kashyyyk cupped-lotus stalk (Z = 0.46 .. 1.18 m)
    add_curved_branch(bm_bark, [(0.0, 0.0, 0.45), (0.04, 0.03, 0.74), (-0.02, 0.05, 1.04), (0.0, 0.02, 1.16)], [0.058, 0.044, 0.034, 0.026], segs=12)
    # Sculpted giant cupped alien lotus crown bloom (honoring vanilla plc_plant1's unmistakable silhouette!)
    add_sculpted_blossom(bm_bl, bm_br, (0.0, 0.02, 1.12), n_petals=7, radius=0.36, pitch=0.58, yaw_off=0.0, cup=0.052, droop=0.12)
    add_sculpted_blossom(bm_bl, None, (0.0, 0.02, 1.16), n_petals=5, radius=0.22, pitch=0.92, yaw_off=0.45, cup=0.038, droop=0.06)
    # Basal lush emerald-gold rosette leaves arching gracefully ABOVE the stone rim
    for li in range(9):
        yaw = (li / 9.0) * math.tau
        add_sculpted_leaf_blade(bm_le, (math.cos(yaw) * 0.08, math.sin(yaw) * 0.08, 0.54), yaw, 0.58 + (li % 2) * 0.22, 0.58, 0.17, droop=0.26, cup_depth=0.026, segs=6)

    return [
        make_clean_mesh_obj("tpl1_basin", bm_mb, c.get("planter_marble"), smooth=False),
        make_clean_mesh_obj("tpl1_rim", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tpl1_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tpl1_pebbles", bm_st, c.get("basalt_stone"), smooth=True),
        make_clean_mesh_obj("tpl1_stalk", bm_bark, c.get("bark_bafforr"), smooth=True),
        make_clean_mesh_obj("tpl1_leaves", bm_le, c.get("leaf_bafforr_gold"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpl1_lotus", bm_bl, c.get("blossom_dantooine_gold"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 14. pr_tel_alien_planter_tall.glb (plc_plant2) — Ithorian Sculpted Pedestal Canopy-Fern
#     Vanilla plc_plant2: X=[-0.61,+0.68], Y=[-0.41,+0.78], Z=[0.0,1.88] (24x across Telos!)
# ---------------------------------------------------------------------------

def build_tel_alien_planter_tall(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_st = bmesh.new()
    bm_br = bmesh.new()
    bm_soil = bmesh.new()
    bm_le = bmesh.new()
    bm_lg = bmesh.new()
    bm_bl = bmesh.new()

    # Tall tapered sculptural brushed-stone & bronze Ithorian botanical pedestal (Z = 0.0 .. 1.24 m!)
    ped_prof = [
        (0.02, 0.00),
        (0.30, 0.00),
        (0.28, 0.08),
        (0.16, 0.26),
        (0.14, 0.88),
        (0.25, 1.06),
        (0.32, 1.20),
        (0.29, 1.25),
        (0.24, 1.25),
        (0.22, 1.14),
        (0.02, 1.08),
    ]
    add_lathe(bm_st, ped_prof, segs=36, center=(0.0, 0.0, 0.0))
    add_torus_ring(bm_br, (0.0, 0.0, 1.22), 0.318, 0.015, major_segs=36, minor_segs=10)
    add_torus_ring(bm_br, (0.0, 0.0, 0.24), 0.172, 0.014, major_segs=36, minor_segs=10)

    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=16, v_segments=8, radius=1.0)
    for v in sub.verts:
        v.co = Vector((v.co.x * 0.23, v.co.y * 0.23, 1.16 + max(0.0, v.co.z) * 0.09))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=1.0)
    _merge_bm(bm_soil, sub)

    # Arching cascade of silvery-emerald canopy fronds & drooping orchid tendrils (Z = 1.20 .. 1.88 m!)
    for ti, (cnt, z0, pitch, length, width, droop) in enumerate([
        (9, 1.24, 0.55, 0.64, 0.145, 0.36),
        (7, 1.26, 0.88, 0.68, 0.135, 0.28),
        (5, 1.28, 1.16, 0.66, 0.120, 0.20),
    ]):
        for li in range(cnt):
            yaw = ti * 0.5 + (li / cnt) * math.tau
            dst = bm_lg if (ti + li) % 2 == 0 else bm_le
            add_sculpted_leaf_blade(dst, (math.cos(yaw) * 0.04, math.sin(yaw) * 0.04, z0), yaw, pitch, length, width, droop=droop, cup_depth=0.022, segs=7)

    # 3 subtle exotic Dxun violet blossoms crowning the pedestal apex
    for bi in range(3):
        ang = (bi / 3.0) * math.tau
        bx, by, bz = math.cos(ang) * 0.14, math.sin(ang) * 0.14, 1.66 + bi * 0.07
        add_curved_branch(bm_br, [(0.0, 0.0, 1.22), (bx * 0.6, by * 0.6, 1.44), (bx, by, bz)], [0.012, 0.009, 0.006], segs=6)
        add_sculpted_blossom(bm_bl, None, (bx, by, bz), n_petals=5, radius=0.085, pitch=0.45, yaw_off=ang, cup=0.018)

    return [
        make_clean_mesh_obj("tpl2_pedestal", bm_st, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("tpl2_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tpl2_soil", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tpl2_leaf_em", bm_le, c.get("leaf_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpl2_leaf_gold", bm_lg, c.get("leaf_bafforr_gold"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tpl2_blossoms", bm_bl, c.get("blossom_dxun_violet"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 15. pr_tel_ith_vivarium_flora.glb (plc_ithplant1) — Ithorian Vivarium Mother-Jungle Flora
#     Vanilla plc_ithplant1: X=[-1.09,+1.08], Y=[-1.08,+1.13], Z=[0.0,1.83] (13x in 204tel!)
# ---------------------------------------------------------------------------

def build_tel_ith_vivarium_flora(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_soil = bmesh.new()
    bm_bark = bmesh.new()
    bm_le = bmesh.new()
    bm_lg = bmesh.new()
    bm_bl = bmesh.new()

    # Low natural mossy root mound grounding the Vivarium plant cleanly at Z=0
    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=16, v_segments=8, radius=1.0)
    for v in sub.verts:
        v.co = Vector((v.co.x * 0.42, v.co.y * 0.42, max(0.0, v.co.z) * 0.14))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=1.0)
    _merge_bm(bm_soil, sub)

    # 3 curving woody Mother-Jungle fern stalks fanning gently outward
    for si in range(3):
        ang = (si / 3.0) * math.tau + 0.3
        add_curved_branch(
            bm_bark,
            [(0.0, 0.0, 0.04), (math.cos(ang) * 0.14, math.sin(ang) * 0.14, 0.45), (math.cos(ang) * 0.24, math.sin(ang) * 0.24, 0.92)],
            [0.036, 0.026, 0.014], segs=8,
        )

    # Lush multi-tiered 3D Mother-Jungle tropical fern fronds (2.10m wide x 1.82m tall!)
    tiers = [
        (10, 0.14, 0.52, 1.05, 0.24, 0.34),
        (9,  0.22, 0.84, 1.18, 0.23, 0.28),
        (7,  0.30, 1.12, 1.24, 0.20, 0.22),
        (5,  0.42, 1.28, 1.38, 0.18, 0.18),
    ]
    for ti, (cnt, z0, pitch, length, width, droop) in enumerate(tiers):
        for li in range(cnt):
            yaw = ti * 0.55 + (li / cnt) * math.tau
            ox, oy = math.cos(yaw) * 0.08, math.sin(yaw) * 0.08
            dst = bm_lg if (ti + li) % 2 == 0 else bm_le
            add_sculpted_leaf_blade(dst, (ox, oy, z0), yaw, pitch, length, width, droop=droop, cup_depth=0.032, segs=7)

    # 4 subtle pale-amber spore blossom tips tucked inside the lush canopy
    for bi in range(4):
        ang = (bi / 4.0) * math.tau + 0.6
        add_sculpted_blossom(bm_bl, None, (math.cos(ang) * 0.32, math.sin(ang) * 0.32, 0.85 + (bi % 2) * 0.28), n_petals=5, radius=0.10, pitch=0.45, yaw_off=ang)

    return [
        make_clean_mesh_obj("tithf_mound", bm_soil, c.get("soil_loam"), smooth=True),
        make_clean_mesh_obj("tithf_stems", bm_bark, c.get("bark_bafforr"), smooth=True),
        make_clean_mesh_obj("tithf_leaf_em", bm_le, c.get("leaf_emerald"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tithf_leaf_gold", bm_lg, c.get("leaf_bafforr_gold"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("tithf_spores", bm_bl, c.get("blossom_dantooine_gold"), smooth=True, recalc_normals=False),
    ]


# ---------------------------------------------------------------------------
# 16. pr_tel_ith_bookcase.glb (plc_armoire) — Carved Dark-Stone & Warm-Bronze Archive Bookcase!
#     Vanilla plc_armoire: X=[-1.25,+1.25], Y=[-0.61,+0.47], Z=[0.0,2.92], front -Y (#191!)
#     Faithful to vanilla's carved veined green-slate stone twin-bay silhouette, stocked with
#     3D holographic datapads, sealed amber & jade botanical seed/pollen vials, and bronze pulls!
# ---------------------------------------------------------------------------

def build_tel_ith_bookcase(c: TelosMaterialCache) -> list[bpy.types.Object]:
    bm_st = bmesh.new()
    bm_dk = bmesh.new()
    bm_br = bmesh.new()
    bm_gl = bmesh.new()
    bm_dp = bmesh.new()
    bm_va = bmesh.new()
    bm_vj = bmesh.new()

    # === 1. CARVED STONE CHAMFERED PLINTH & BEVELED CROWN CORNICE (Z = 0.00..0.34 & 2.62..2.91 m) ===
    add_tapered_box(bm_dk, (0.0, -0.05, 0.06), (2.28, 0.90), (2.36, 0.96), 0.12, bevel=0.012)
    add_tapered_box(bm_st, (0.0, -0.05, 0.23), (2.36, 0.96), (2.46, 1.04), 0.22, bevel=0.018)
    # Dark gunmetal reveal groove separating plinth & main archive cabinet
    add_beveled_box(bm_dk, (0.0, -0.05, 0.365), (2.38, 0.98, 0.055), bevel=0.006)

    # Crown cornice header (Z = 2.62 .. 2.91 m, matching vanilla plc_armoire.png chamfered cap!)
    add_beveled_box(bm_dk, (0.0, -0.05, 2.62), (2.40, 0.98, 0.06), bevel=0.008)
    add_tapered_box(bm_st, (0.0, -0.05, 2.775), (2.50, 1.08), (2.32, 0.96), 0.26, bevel=0.022)
    add_beveled_box(bm_br, (0.0, -0.565, 2.665), (2.26, 0.036, 0.032), bevel=0.004)

    # === 2. MAIN CARVED VEINED-STONE CABINET BODY & TWIN RECESSED ARCHIVE BAYS (Z = 0.39..2.59 m) ===
    # Solid carved stone rear back-panel (+Y = +0.18 .. +0.46)
    add_beveled_box(bm_st, (0.0, 0.31, 1.49), (2.44, 0.30, 2.22), bevel=0.016)
    # Left, center, and right sculpted carved stone pilasters framing the 2 tall recessed bays!
    for px, pw in [(-1.08, 0.30), (0.0, 0.22), (1.08, 0.30)]:
        add_beveled_box(bm_st, (px, -0.06, 1.49), (pw, 0.98, 2.22), bevel=0.018)
        # Subtle inlaid bronze vertical architectural trim strip on front face of each pilaster
        add_beveled_box(bm_br, (px, -0.555, 1.66), (0.036, 0.022, 1.72), bevel=0.003)

    # Lower horizontal drawer console block across Z = 0.39 .. 0.78 m
    add_beveled_box(bm_st, (0.0, -0.08, 0.585), (2.22, 0.92, 0.39), bevel=0.014)
    # Twin carved archive drawers on front (-Y) with machined bronze frame trim & bar pulls
    for bx in (-0.52, 0.52):
        add_beveled_box(bm_dk, (bx, -0.545, 0.585), (0.78, 0.045, 0.26), bevel=0.008)
        add_beveled_box(bm_st, (bx, -0.562, 0.585), (0.70, 0.032, 0.20), bevel=0.006)
        add_beveled_box(bm_br, (bx, -0.585, 0.615), (0.24, 0.024, 0.030), bevel=0.004)

    # === 3. TWIN RECESSED MULTI-SHELF ARCHIVE BAYS (4 Shelves per bay, Z = 0.80 .. 2.58 m!) ===
    shelf_zs = (0.80, 1.24, 1.68, 2.12)
    for bx in (-0.52, 0.52):
        # Warm subtle recessed shelf cove light strip at top of each archive bay (Z = 2.55 m)
        add_beveled_box(bm_gl, (bx, -0.36, 2.555), (0.76, 0.032, 0.016), bevel=0.002)
        for si, sz in enumerate(shelf_zs):
            # Carved stone shelf slab with beveled brushed-bronze front lip
            add_beveled_box(bm_dk, (bx, -0.15, sz), (0.86, 0.64, 0.045), bevel=0.006)
            add_beveled_box(bm_br, (bx, -0.472, sz), (0.84, 0.026, 0.038), bevel=0.004)

            # Populate every shelf with rich 3D Star Wars botanical archive items (datapads + specimen vials!)
            y_row = -0.22
            if (si + (0 if bx < 0 else 1)) % 2 == 0:
                # Standing row of crisp beveled holographic archive datapads + leaning datapad
                for di in range(7):
                    dx = bx - 0.34 + di * 0.072
                    dh = 0.24 + (di % 3) * 0.035
                    add_beveled_box(bm_dp, (dx, y_row, sz + 0.025 + dh * 0.5), (0.042, 0.20, dh), bevel=0.004)
                # Leaning archive tablet
                add_beveled_box(bm_dp, (bx + 0.16, y_row, sz + 0.145), (0.042, 0.20, 0.25), bevel=0.004, rot_xyz=(0.0, 0.26, 0.0))
                # Tall sealed botanical specimen cylinder jar on right side of shelf
                v_bm = bm_va if si % 2 == 0 else bm_vj
                add_cylinder(bm_br, (bx + 0.30, y_row, sz + 0.038), 0.058, 0.058, 0.032, segs=16)
                add_cylinder(v_bm, (bx + 0.30, y_row, sz + 0.165), 0.052, 0.052, 0.22, segs=16)
                add_cylinder(bm_br, (bx + 0.30, y_row, sz + 0.290), 0.058, 0.046, 0.035, segs=16)
            else:
                # Trio of sealed amber & jade botanical seed/pollen specimen jars + horizontal stacked datapads!
                for vi, (vx_off, vh, use_jade) in enumerate([(-0.28, 0.22, False), (-0.12, 0.28, True), (0.04, 0.19, False)]):
                    vx = bx + vx_off
                    v_bm = bm_vj if use_jade else bm_va
                    add_cylinder(bm_br, (vx, y_row, sz + 0.036), 0.054, 0.054, 0.028, segs=16)
                    add_cylinder(v_bm, (vx, y_row, sz + 0.05 + vh * 0.5), 0.048, 0.048, vh, segs=16)
                    add_cylinder(bm_br, (vx, y_row, sz + 0.05 + vh + 0.018), 0.054, 0.044, 0.032, segs=16)
                # Horizontal stack of 3 archive datapads on right side of shelf
                for st_i in range(3):
                    add_beveled_box(
                        bm_dp, (bx + 0.24, y_row, sz + 0.044 + st_i * 0.042), (0.24, 0.19, 0.036),
                        bevel=0.004, rot_xyz=(0.0, 0.0, (st_i - 1) * 0.08),
                    )

    return [
        make_clean_mesh_obj("tbook_stone", bm_st, c.get("ith_bookcase_stone"), smooth=False),
        make_clean_mesh_obj("tbook_dark", bm_dk, c.get("comm_dark"), smooth=False),
        make_clean_mesh_obj("tbook_bronze", bm_br, c.get("cage_bronze"), smooth=True),
        make_clean_mesh_obj("tbook_glow", bm_gl, c.get("bed_amber_glow"), smooth=False),
        make_clean_mesh_obj("tbook_datapads", bm_dp, c.get("archive_datapad"), smooth=False),
        make_clean_mesh_obj("tbook_vials_amber", bm_va, c.get("archive_vial_amber"), smooth=True),
        make_clean_mesh_obj("tbook_vials_jade", bm_vj, c.get("archive_vial_jade"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# Batch Runner
# ---------------------------------------------------------------------------

TELOS_BUILDERS: list[tuple[str, Callable[[TelosMaterialCache], list[bpy.types.Object]], float | None]] = [
    ("pr_tel_force_cage", build_tel_force_cage, 0.0),
    ("pr_tel_force_cage_bare", build_tel_force_cage_bare, 0.0),
    ("pr_tel_comm_console", build_tel_comm_console, 0.0),
    ("pr_tel_reception_desk", build_tel_reception_desk, 0.0),
    ("pr_tel_fountain", build_tel_fountain, 0.0),
    ("pr_tel_marble_fountain", build_tel_marble_fountain, 0.0),
    ("pr_tel_planter_large", build_tel_planter_large, 0.0),
    ("pr_tel_bachaani", build_tel_bachaani, 0.0),
    ("pr_tel_potted_plant", build_tel_potted_plant, 0.0),
    ("pr_tel_potted_urn", build_tel_potted_urn, 0.0),
    ("pr_tel_alien_planter_low", build_tel_alien_planter_low, 0.0),
    ("pr_tel_alien_planter_tall", build_tel_alien_planter_tall, 0.0),
    ("pr_tel_ith_vivarium_flora", build_tel_ith_vivarium_flora, 0.0),
    ("pr_tel_ith_bookcase", build_tel_ith_bookcase, 0.0),
    ("pr_tel_czerka_sign", build_tel_czerka_sign, None),
    ("pr_tel_double_bed", build_tel_double_bed, 0.0),
]


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Project Redemption 3951 BBY Telos Hero Props & True Circular Force Cages.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"))
    ap.add_argument("--only", type=str, default="", help="Optional comma-separated GLB stems to build")
    args = ap.parse_args(argv)

    models_dir = args.pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    filter_stems = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None

    with tempfile.TemporaryDirectory(prefix="pr_telos_pbr_") as td:
        cache = TelosMaterialCache(Path(td))
        print(f"[build_telos_props] Exporting Telos hero GLBs -> {models_dir}")
        for stem, fn, target_min_z in TELOS_BUILDERS:
            if filter_stems and stem not in filter_stems:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = [o for o in fn(cache) if o is not None]
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=target_min_z)
            _patch_open_scale_extras(out_glb, objs)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:28s} ({kb:6.1f} KB) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"min=({bmin[0]:+6.2f},{bmin[1]:+6.2f},{bmin[2]:+6.2f}) "
                f"max=({bmax[0]:+6.2f},{bmax[1]:+6.2f},{bmax[2]:+6.2f})"
            )


if __name__ == "__main__":
    main()
