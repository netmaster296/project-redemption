#!/usr/bin/env python3
"""
Project Redemption — Telos Liquid-Physics Fountains (`pr_tel_marble_fountain.glb` & `pr_tel_fountain.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`, 0 inverted UVs, 0 red backfaces)

Standalone generator dedicated solely to the two Telos fountains (`plc_fntnmrbl` & `plc_fntnmetl`)
wired directly into the live GPU liquid-physics shader paths in `engine/render/src/redeemed_pbr.wgsl`:
  - Mode -1 (`pulse_hz = -1.0`): High-density seamless basin water surface with live 3D vertex
    Gerstner + concentric radial impact ripples, analytic normals, Schlick Fresnel (`F0 = 0.02`),
    Beer-Lambert depth absorption (driven by baked continuous basin depth map in `occlusion.r`),
    surface caustic shimmer, and frothy swirling impact foam rings.
  - Mode -2 (`pulse_hz = -2.0`): Physically-computed parabolic projectile water jets & curved
    spiral cascade sheets (`z(t) = z0 + vz*t - 0.5*g*t^2`) with gravity-accelerated flow streaks,
    normal ripples, aeration gradient, and Fresnel edge sheen.
  - Mode -3 (`pulse_hz = -3.0`): Ballistic splash crowns & rising sparkling water droplets aligned
    millimeter-perfect to every jet impact zone.
  - Mode -4 (`pulse_hz = -4.0`): Opaque submerged wet stone/mosaic basin floors & smooth river
    pebbles receiving live animated chromatic Voronoi underwater caustics + damp waterline darkening.

Vanilla KOTOR II AABB parity:
  - `PLC_FntnMrbl.mdl`: X=[-1.985,+1.985], Y=[-1.000,+1.710], Z=[0.000,1.320] (water Z=0.363)
  - `PLC_FntnMetl.mdl`: X=[-0.931,+0.931], Y=[-0.928,+0.934], Z=[0.000,0.593] (water Z=0.136)

Usage:
  blender -b -t 4 --python tools/assets/build_telos_fountains.py -- --pack-dir pack [--only stem1,stem2]
"""

from __future__ import annotations

import argparse
import math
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
    add_beveled_box,
    add_curved_shell_arc,
    add_cylinder,
    add_tapered_box,
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
)

GRAVITY = 9.81


# ---------------------------------------------------------------------------
# Mesh Helpers (Strict Outward Normals, Zero Inverted UVs, Zero Seams)
# ---------------------------------------------------------------------------

def _merge_bm(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_fntn_merge")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def make_clean_mesh_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = True,
    recalc_normals: bool = True,
    fix_uvs: bool = True,
) -> bpy.types.Object:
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


def add_annulus_ring(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    r_in: float,
    r_out: float,
    z_bot: float,
    z_top: float,
    segs: int = 64,
    bevel: float = 0.014,
    uv_scale: float = 0.65,
) -> None:
    b = min(bevel, (r_out - r_in) * 0.28, (z_top - z_bot) * 0.28)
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
    cx, cy = center_xy
    rings: list[list[bmesh.types.BMVert]] = []
    for r, z in profile:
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


def add_stadium_wall(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    r_out: float,
    r_in: float,
    z_bot: float,
    z_top: float,
    arc_segs: int = 32,
    bevel: float = 0.020,
    uv_scale: float = 0.55,
) -> None:
    """Closed watertight stadium-shaped wall with smooth curved semicircular ends."""
    pts_2d: list[tuple[float, float]] = []
    for i in range(arc_segs + 1):
        ang = -math.pi * 0.5 + (i / arc_segs) * math.pi
        pts_2d.append((half_straight_x + math.cos(ang), math.sin(ang)))
    for i in range(arc_segs + 1):
        ang = math.pi * 0.5 + (i / arc_segs) * math.pi
        pts_2d.append((-half_straight_x + math.cos(ang), math.sin(ang)))

    def offset_pt(p: tuple[float, float], r: float) -> tuple[float, float]:
        if p[0] >= half_straight_x:
            return (half_straight_x + (p[0] - half_straight_x) * r, p[1] * r)
        if p[0] <= -half_straight_x:
            return (-half_straight_x + (p[0] + half_straight_x) * r, p[1] * r)
        return (p[0], p[1] * r)

    b = min(bevel, (r_out - r_in) * 0.28, (z_top - z_bot) * 0.28)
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


def add_stadium_floor_slab(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    radius: float,
    z_bot: float,
    z_top: float,
    arc_segs: int = 32,
) -> None:
    """Closed stadium-shaped submerged floor slab matching the curved basin interior cleanly."""
    sub = bmesh.new()
    pts: list[tuple[float, float]] = []
    for i in range(arc_segs + 1):
        ang = -math.pi * 0.5 + (i / arc_segs) * math.pi
        pts.append((half_straight_x + radius * math.cos(ang), radius * math.sin(ang)))
    for i in range(arc_segs + 1):
        ang = math.pi * 0.5 + (i / arc_segs) * math.pi
        pts.append((-half_straight_x + radius * math.cos(ang), radius * math.sin(ang)))

    bot_v = [sub.verts.new((x, y, z_bot)) for x, y in pts]
    top_v = [sub.verts.new((x, y, z_top)) for x, y in pts]
    n = len(pts)
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new((bot_v[i], bot_v[ni], top_v[ni], top_v[i]))
    # Top & bottom caps
    sub.faces.new(top_v)
    sub.faces.new(list(reversed(bot_v)))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    uv_layer = sub.loops.layers.uv.verify()
    span_x = (half_straight_x + radius) * 2.0
    span_y = radius * 2.0
    for face in sub.faces:
        for lp in face.loops:
            co = lp.vert.co
            lp[uv_layer].uv = ((co.x + span_x * 0.5) / span_x, (co.y + span_y * 0.5) / span_y)
    ensure_positive_uvs(sub)
    _merge_bm(bm, sub)


def add_river_pebbles(
    bm: bmesh.types.BMesh,
    specs: list[tuple[float, float, float, float, float, float, float]],
) -> None:
    """Smooth rounded submerged river basalt & mineral pebbles: (x, y, z, rx, ry, rz, yaw)."""
    for x, y, z, rx, ry, rz, yaw in specs:
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=8, v_segments=5, radius=1.0)
        for v in sub.verts:
            # Slightly flatten underside so pebble sits naturally into the basin bed
            vz = v.co.z * (0.68 if v.co.z < 0.0 else 1.0)
            v.co = Vector((v.co.x * rx, v.co.y * ry, vz * rz))
        m = Matrix.Translation((x, y, z)) @ Euler((0.0, 0.0, yaw), "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=1.8)
        _merge_bm(bm, sub)


def add_sculpted_leaf_blade(
    bm: bmesh.types.BMesh,
    base_pos: tuple[float, float, float],
    yaw_rad: float,
    pitch_rad: float,
    length: float,
    max_width: float,
    droop: float = 0.24,
    cup_depth: float = 0.006,
    segs: int = 5,
) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    rot_z = Matrix.Rotation(yaw_rad, 3, "Z")
    bx, by, bz = base_pos
    rows: list[tuple[bmesh.types.BMVert, bmesh.types.BMVert, bmesh.types.BMVert]] = []
    for i in range(segs + 1):
        t = i / segs
        fwd = length * t * math.cos(pitch_rad)
        up = length * (math.sin(pitch_rad) * t - droop * t * t * 1.45)
        w = max(max_width * math.sin(max(0.04, t) ** 0.72 * math.pi) * (1.0 - 0.12 * t), 0.003)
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
        v0, v1 = i / segs, (i + 1) / segs
        l0, m0, r0 = rows[i]
        l1, m1, r1 = rows[i + 1]
        f_l = bm.faces.new((l0, m0, m1, l1))
        for lp, uv in zip(f_l.loops, ((0.0, v0), (0.5, v0), (0.5, v1), (0.0, v1))):
            lp[uv_layer].uv = uv
        f_r = bm.faces.new((m0, r0, r1, m1))
        for lp, uv in zip(f_r.loops, ((0.5, v0), (1.0, v0), (1.0, v1), (0.5, v1))):
            lp[uv_layer].uv = uv


def add_reed_tuft(
    bm: bmesh.types.BMesh,
    base: tuple[float, float, float],
    n_blades: int = 7,
    height: float = 0.26,
    yaw_off: float = 0.0,
) -> None:
    for i in range(n_blades):
        yaw = yaw_off + (i / n_blades) * math.tau
        pitch = 0.98 + (i % 3) * 0.14
        length = height * (0.76 + 0.16 * (i % 3))
        add_sculpted_leaf_blade(bm, base, yaw, pitch, length, 0.024, droop=0.22, cup_depth=0.005, segs=5)


# ---------------------------------------------------------------------------
# High-Density Seamless Liquid Surface & Parabolic Arc Mesh Builders
# ---------------------------------------------------------------------------

def add_stadium_water_grid(
    bm: bmesh.types.BMesh,
    half_straight_x: float,
    radius: float,
    z_water: float,
    uv_half_x: float,
    uv_half_y: float,
    straight_segs: int = 28,
    arc_segs: int = 20,
    radial_rings: int = 16,
) -> None:
    """Builds ONE unified, seamless, high-density `+Z`-facing stadium water surface
    (zero seam between lobes and center!) with concentric offset rings supporting smooth
    live 3D GPU Gerstner + radial ripple vertex displacement and strictly positive planar UVs."""
    uv_layer = bm.loops.layers.uv.verify()

    # Build CCW loop of unit offset directions & spine anchor X along the stadium perimeter.
    # Start at (-hsx, -1) -> (+hsx, -1) -> right arc -> (+hsx, +1) -> (-hsx, +1) -> left arc
    loop_spec: list[tuple[float, float, float]] = []  # (anchor_x, dir_x, dir_y)
    # Bottom straight edge (-hsx .. +hsx, -1)
    for i in range(straight_segs):
        x = -half_straight_x + (i / straight_segs) * (2.0 * half_straight_x)
        loop_spec.append((x, 0.0, -1.0))
    # Right semicircle (-90 .. +90 deg)
    for i in range(arc_segs):
        ang = -math.pi * 0.5 + (i / arc_segs) * math.pi
        loop_spec.append((half_straight_x, math.cos(ang), math.sin(ang)))
    # Top straight edge (+hsx .. -hsx, +1)
    for i in range(straight_segs):
        x = half_straight_x - (i / straight_segs) * (2.0 * half_straight_x)
        loop_spec.append((x, 0.0, +1.0))
    # Left semicircle (+90 .. +270 deg)
    for i in range(arc_segs):
        ang = math.pi * 0.5 + (i / arc_segs) * math.pi
        loop_spec.append((-half_straight_x, math.cos(ang), math.sin(ang)))

    n_loop = len(loop_spec)
    r_inner = 0.025  # tiny smooth inner core slot along the spine

    def uv_for(x: float, y: float) -> tuple[float, float]:
        return ((x + uv_half_x) / (2.0 * uv_half_x), (y + uv_half_y) / (2.0 * uv_half_y))

    rings: list[list[bmesh.types.BMVert]] = []
    for ri in range(radial_rings + 1):
        # Ease spacing slightly denser near interior wave action & crisp near outer rim
        s = ri / radial_rings
        r = r_inner + (radius - r_inner) * s
        ring = []
        for ax, dx, dy in loop_spec:
            ring.append(bm.verts.new((ax + dx * r, dy * r, z_water)))
        rings.append(ring)

    # Outer concentric quad bands (strictly CCW looking from +Z -> +Z outward normal!)
    for ri in range(radial_rings):
        r0 = rings[ri]
        r1 = rings[ri + 1]
        for si in range(n_loop):
            sn = (si + 1) % n_loop
            face = bm.faces.new((r0[si], r1[si], r1[sn], r0[sn]))
            for lp in face.loops:
                lp[uv_layer].uv = uv_for(lp.vert.co.x, lp.vert.co.y)

    # Seal inner slot cleanly along the center spine X ∈ [-hsx, +hsx], Y = 0
    spine_verts = [
        bm.verts.new((-half_straight_x + (i / straight_segs) * (2.0 * half_straight_x), 0.0, z_water))
        for i in range(straight_segs + 1)
    ]
    r_core = rings[0]
    idx_bot_start = 0
    idx_r_arc = straight_segs
    idx_top_start = straight_segs + arc_segs
    idx_l_arc = 2 * straight_segs + arc_segs

    # Bottom half of spine slot
    for i in range(straight_segs):
        v_s0 = spine_verts[i]
        v_s1 = spine_verts[i + 1]
        v_b0 = r_core[idx_bot_start + i]
        v_b1 = r_core[idx_bot_start + i + 1]
        face = bm.faces.new((v_b0, v_b1, v_s1, v_s0))
        for lp in face.loops:
            lp[uv_layer].uv = uv_for(lp.vert.co.x, lp.vert.co.y)
    # Right inner fan around spine_verts[-1]
    v_rc = spine_verts[-1]
    for i in range(arc_segs):
        va = r_core[idx_r_arc + i]
        vb = r_core[idx_r_arc + i + 1]
        face = bm.faces.new((v_rc, va, vb))
        for lp in face.loops:
            lp[uv_layer].uv = uv_for(lp.vert.co.x, lp.vert.co.y)
    # Top half of spine slot
    for i in range(straight_segs):
        v_s0 = spine_verts[straight_segs - i]
        v_s1 = spine_verts[straight_segs - i - 1]
        v_t0 = r_core[idx_top_start + i]
        v_t1 = r_core[idx_top_start + i + 1]
        face = bm.faces.new((v_t0, v_t1, v_s1, v_s0))
        for lp in face.loops:
            lp[uv_layer].uv = uv_for(lp.vert.co.x, lp.vert.co.y)
    # Left inner fan around spine_verts[0]
    v_lc = spine_verts[0]
    for i in range(arc_segs):
        va = r_core[idx_l_arc + i]
        vb = r_core[(idx_l_arc + i + 1) % n_loop]
        face = bm.faces.new((v_lc, va, vb))
        for lp in face.loops:
            lp[uv_layer].uv = uv_for(lp.vert.co.x, lp.vert.co.y)


def add_annular_water_grid(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    r_in: float,
    r_out: float,
    z_water: float,
    uv_half: float,
    segs: int = 64,
    radial_rings: int = 18,
) -> None:
    """High-density polar water grid from r_in to r_out with +Z normal and planar positive UVs."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy = center_xy
    rings: list[list[bmesh.types.BMVert]] = []
    for ri in range(radial_rings + 1):
        r = r_in + (r_out - r_in) * (ri / radial_rings)
        ring = []
        for si in range(segs):
            ang = (si / segs) * math.tau
            ring.append(bm.verts.new((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z_water)))
        rings.append(ring)
    for ri in range(radial_rings):
        r0 = rings[ri]
        r1 = rings[ri + 1]
        for si in range(segs):
            sn = (si + 1) % segs
            face = bm.faces.new((r0[si], r1[si], r1[sn], r0[sn]))
            for lp in face.loops:
                co = lp.vert.co
                lp[uv_layer].uv = ((co.x - cx + uv_half) / (2.0 * uv_half), (co.y - cy + uv_half) / (2.0 * uv_half))


def add_tray_water_sector(
    bm: bmesh.types.BMesh,
    r_in: float,
    r_out: float,
    z_water: float,
    ang_start: float,
    ang_end: float,
    ang_segs: int = 24,
    rad_segs: int = 5,
) -> None:
    """Smooth curved sector water surface sitting inside an elevated helical cascade bowl."""
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(rad_segs + 1):
        r = r_in + (r_out - r_in) * (ri / rad_segs)
        ring = []
        for si in range(ang_segs + 1):
            ang = ang_start + (si / ang_segs) * (ang_end - ang_start)
            ring.append(bm.verts.new((math.cos(ang) * r, math.sin(ang) * r, z_water)))
        grid.append(ring)
    for ri in range(rad_segs):
        for si in range(ang_segs):
            face = bm.faces.new((grid[ri][si], grid[ri + 1][si], grid[ri + 1][si + 1], grid[ri][si + 1]))
            for lp in face.loops:
                co = lp.vert.co
                lp[uv_layer].uv = ((co.x + r_out) / (2.0 * r_out), (co.y + r_out) / (2.0 * r_out))


def add_parabolic_water_jet(
    bm: bmesh.types.BMesh,
    p_start: tuple[float, float, float],
    p_impact: tuple[float, float, float],
    vz_init: float,
    rx_start: float,
    rz_start: float,
    rx_end: float,
    rz_end: float,
    arc_steps: int = 28,
    rad_segs: int = 20,
    plunge_extra: float = 0.04,
) -> None:
    """Sculpts a smooth 3D volumetric parabolic water jet obeying exact projectile gravity
    `z(t) = z0 + vz*t - 0.5*g*t^2`, UV-mapped with U around circumference [0..1] and
    V along normalized fall progress [0..1] (0 at nozzle -> 1 at basin impact)."""
    uv_layer = bm.loops.layers.uv.verify()
    x0, y0, z0 = p_start
    x1, y1, z1 = p_impact
    dz = max(z0 - z1, 0.05)
    t_hit = (vz_init + math.sqrt(vz_init * vz_init + 2.0 * GRAVITY * dz)) / GRAVITY
    vx = (x1 - x0) / t_hit
    vy = (y1 - y0) / t_hit

    # Consistent horizontal lateral axis perpendicular to jet horizontal direction
    horiz = Vector((vx, vy, 0.0))
    if horiz.length < 1e-6:
        horiz = Vector((0.0, -1.0, 0.0))
    else:
        horiz.normalize()
    right_ax = Vector((-horiz.y, horiz.x, 0.0)).normalized()

    grid: list[list[bmesh.types.BMVert]] = []
    v_vals: list[float] = []
    for ri in range(arc_steps + 1):
        s = (ri / arc_steps) * (1.0 + plunge_extra)
        t = s * t_hit
        center = Vector((x0 + vx * t, y0 + vy * t, z0 + vz_init * t - 0.5 * GRAVITY * t * t))
        tang = Vector((vx, vy, vz_init - GRAVITY * t)).normalized()
        up_ax = right_ax.cross(tang).normalized()

        # Physical stream evolution: slight vena-contracta pinch early, then smooth aerated flare
        sn = min(s, 1.0)
        pinch = 1.0 - 0.14 * math.sin(min(sn * 1.6, 1.0) * math.pi) * (1.0 - sn)
        rx = (rx_start + (rx_end - rx_start) * (sn ** 1.25)) * pinch
        rz = (rz_start + (rz_end - rz_start) * (sn ** 1.15)) * pinch

        ring = []
        for si in range(rad_segs + 1):
            ang = (si / rad_segs) * math.tau
            off = right_ax * (math.cos(ang) * rx) + up_ax * (math.sin(ang) * rz)
            ring.append(bm.verts.new(center + off))
        grid.append(ring)
        v_vals.append(min(s, 1.0))

    # Build outward-normal quads with strictly positive UV winding (U increases CCW, V increases down)
    for ri in range(arc_steps):
        v0, v1 = v_vals[ri], v_vals[ri + 1]
        for si in range(rad_segs):
            u0, u1 = si / rad_segs, (si + 1) / rad_segs
            va = grid[ri][si]
            vb = grid[ri][si + 1]
            vc = grid[ri + 1][si + 1]
            vd = grid[ri + 1][si]
            # Check outward orientation relative to centerline
            face = bm.faces.new((va, vd, vc, vb))
            # Assign positive-area UVs: (u0,v0)->(u0,v1)->(u1,v1)->(u1,v0) has signed area -(du*dv),
            # so use (va, vb, vc, vd) if outward, or orient consistently & keep positive UV winding!
            # Wait: compute face normal against radial vector from ring center!
            c_mid = (va.co + vb.co + vc.co + vd.co) * 0.25
            # Compare against ring axis center
            s_mid = (ri + 0.5) / arc_steps * (1.0 + plunge_extra)
            t_m = s_mid * t_hit
            axis_mid = Vector((x0 + vx * t_m, y0 + vy * t_m, z0 + vz_init * t_m - 0.5 * GRAVITY * t_m * t_m))
            face.normal_update()
            if face.normal.dot(c_mid - axis_mid) < 0.0:
                face.normal_flip()
            # Map U around circumference, V strictly along fall progress in glTF UV space
            # (Blender glTF exporter flips v_gltf = 1.0 - v_blender, so store v_blender = 1.0 - s
            # => v_gltf = 0.0 at nozzle -> 1.0 at basin impact!).
            uv_map = {
                va: (u0, 1.0 - v0),
                vb: (u1, 1.0 - v0),
                vc: (u1, 1.0 - v1),
                vd: (u0, 1.0 - v1),
            }
            loops = list(face.loops)
            uvs = [uv_map[lp.vert] for lp in loops]
            area2 = sum(uvs[k][0] * uvs[(k + 1) % 4][1] - uvs[(k + 1) % 4][0] * uvs[k][1] for k in range(4))
            if area2 < 0.0:
                uvs = [(1.0 - u, v) for u, v in uvs]
            for lp, uv in zip(loops, uvs):
                lp[uv_layer].uv = uv


def add_parabolic_cascade_sheet(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    r_lip: float,
    r_hit: float,
    z_lip: float,
    z_hit: float,
    ang_start: float,
    ang_end: float,
    segs: int = 24,
    v_rings: int = 16,
    lip_rise: float = 0.008,
) -> None:
    """Physically-shaped curved parabolic cascade sheet obeying `z(t) = z_lip + vz*t - 0.5*g*t^2`
    spilling over an arc lip into a circular pool. U=[0..1] across curtain width, V=[0..1] fall progress."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy = center_xy
    vz0 = math.sqrt(2.0 * GRAVITY * max(lip_rise, 0.0)) if lip_rise > 0.0 else 0.0
    dz = max(z_lip - z_hit, 0.04)
    t_hit = (vz0 + math.sqrt(vz0 * vz0 + 2.0 * GRAVITY * dz)) / GRAVITY
    vr = (r_hit - r_lip) / t_hit

    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        s = ri / v_rings
        t = s * t_hit
        r = r_lip + vr * t
        z = z_lip + vz0 * t - 0.5 * GRAVITY * t * t
        ring = []
        for si in range(segs + 1):
            u = si / segs
            ang = ang_start + u * (ang_end - ang_start)
            # Subtle graceful radial bow (water falls slightly fuller in center of spout)
            r_mod = r + 0.012 * math.sin(u * math.pi) * s
            ring.append(bm.verts.new((cx + math.cos(ang) * r_mod, cy + math.sin(ang) * r_mod, z)))
        grid.append(ring)

    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        for si in range(segs):
            u0, u1 = si / segs, (si + 1) / segs
            # Outward radial CCW winding: (bottom_left, bottom_right, top_right, top_left)
            va = grid[ri + 1][si]      # (u0, v1)
            vb = grid[ri + 1][si + 1]  # (u1, v1)
            vc = grid[ri][si + 1]      # (u1, v0)
            vd = grid[ri][si]          # (u0, v0)
            face = bm.faces.new((va, vb, vc, vd))
            # Blender glTF exporter flips v_gltf = 1.0 - v_blender:
            # store v_blender = 1.0 - v_progress so v_gltf = 0.0 at top lip -> 1.0 at bottom impact!
            bv0, bv1 = 1.0 - v0, 1.0 - v1
            uvs = ((u0, bv1), (u1, bv1), (u1, bv0), (u0, bv0))
            area2 = sum(uvs[k][0] * uvs[(k + 1) % 4][1] - uvs[(k + 1) % 4][0] * uvs[k][1] for k in range(4))
            if area2 < 0.0:
                uvs = ((1.0 - u0, bv1), (1.0 - u1, bv1), (1.0 - u1, bv0), (1.0 - u0, bv0))
            for lp, uv in zip(face.loops, uvs):
                lp[uv_layer].uv = uv


def add_splash_crown(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    r_inner: float = 0.05,
    r_outer: float = 0.21,
    height: float = 0.13,
    segs: int = 24,
    v_rings: int = 8,
) -> None:
    """Adds a nested double-shell curved ballistic splash crown at a water impact spot.
    U=[0..1] azimuth, V=[0..1] height (0 at pool surface -> 1 at peak splash arc)."""
    uv_layer = bm.loops.layers.uv.verify()
    cx, cy, cz = center
    shells = [
        (r_inner * 0.85, r_outer * 0.68, height * 1.05, 0.0),
        (r_inner * 1.35, r_outer * 1.05, height * 0.72, 0.37),
    ]
    for r0, r1, h_max, u_shift in shells:
        grid: list[list[bmesh.types.BMVert]] = []
        for ri in range(v_rings + 1):
            tv = ri / v_rings
            # Outward parabolic flare as droplets erupt up and curve outward
            r = r0 + (r1 - r0) * (tv ** 0.78)
            z = cz - 0.008 + h_max * math.sin(tv * math.pi * 0.55)
            ring = []
            for si in range(segs + 1):
                ang = (si / segs) * math.tau
                ring.append(bm.verts.new((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z)))
            grid.append(ring)
        for ri in range(v_rings):
            # Blender glTF exporter flips v_gltf = 1.0 - v_blender:
            # store v_blender = 1.0 - tv so v_gltf = 0.0 at pool surface -> 1.0 at peak splash arc!
            bv0, bv1 = 1.0 - ri / v_rings, 1.0 - (ri + 1) / v_rings
            for si in range(segs):
                u0 = si / segs + u_shift
                u1 = (si + 1) / segs + u_shift
                face = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
                for lp, uv in zip(face.loops, ((1.0 - u0, bv0), (1.0 - u1, bv0), (1.0 - u1, bv1), (1.0 - u0, bv1))):
                    lp[uv_layer].uv = uv


# ---------------------------------------------------------------------------
# High-Craft Fountain PBR & Liquid-Physics Material Factory
# ---------------------------------------------------------------------------

class FountainMaterialCache:
    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._mats: dict[str, bpy.types.Material] = {}

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = self._build(key)
        return self._mats[key]

    def _brushed_metal(
        self,
        name: str,
        base_rgb: tuple[float, float, float],
        seed: int,
        metallic: float = 0.86,
        rough_base: float = 0.24,
        seam_freq: int = 4,
        size: int = 512,
        grime: float = 0.08,
    ) -> bpy.types.Material:
        h = w = size
        grain = brushed_noise(h, w, seed, horiz=True)
        wear = fbm(h, w, seed + 17, octaves=5)
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        u, v = xx / w, yy / h
        seam = np.zeros((h, w), dtype=np.float32)
        for k in range(1, seam_freq):
            pos = k / seam_freq
            seam = np.maximum(seam, np.exp(-((v - pos) * h / 2.2) ** 2))
            if k % 2 == 1:
                seam = np.maximum(seam, np.exp(-((u - pos) * w / 2.6) ** 2) * 0.72)
        height = 0.5 + (grain - 0.5) * 0.22 + (wear - 0.5) * 0.10 - seam * 0.36
        mod = 0.89 + 0.17 * grain - grime * (1.0 - wear) - seam * 0.26
        albedo = np.stack([np.clip(base_rgb[c] * mod, 0.03, 0.84) for c in range(3)], axis=-1).astype(np.float32)
        normal = height_to_normal(height, strength=2.4)
        orm = np.stack([
            np.clip(1.0 - seam * 0.40 - grime * 0.20 * (1.0 - wear), 0.40, 1.0),
            np.clip(rough_base + (0.5 - grain) * 0.14 + seam * 0.22, 0.14, 0.78),
            np.clip(metallic - seam * 0.22, 0.10, 0.95),
        ], axis=-1).astype(np.float32)
        return make_pbr_mat(name, self.tmp_dir, albedo, normal=normal, orm=orm)

    def _build(self, key: str) -> bpy.types.Material:
        if key == "fountain_marble":
            # Honed Republic silver-ivory travertine marble matching vanilla PLC_FntnMrbl
            h = w = 512
            n1 = fbm(h, w, 5101, octaves=5)
            n2 = fbm(h, w, 5102, octaves=4)
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            vein = np.clip(1.0 - np.abs(np.sin((xx / w * 2.5 + yy / h * 1.4 + n1 * 2.6) * math.pi)) ** 0.36, 0.0, 1.0)
            vein2 = np.clip(1.0 - np.abs(np.sin((xx / w * 5.2 - yy / h * 3.1 + n2 * 2.2) * math.pi)) ** 0.28, 0.0, 1.0) * 0.45
            v_tot = np.clip(vein + vein2, 0.0, 1.0)
            albedo = np.stack([
                np.clip(0.73 - 0.15 * v_tot + 0.05 * (n2 - 0.5), 0.22, 0.84),
                np.clip(0.72 - 0.13 * v_tot + 0.05 * (n2 - 0.5), 0.22, 0.84),
                np.clip(0.69 - 0.11 * v_tot + 0.04 * (n2 - 0.5), 0.22, 0.84),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n2 * 0.42 - v_tot * 0.20, strength=1.35)
            orm = np.stack([
                np.clip(0.96 - 0.12 * v_tot, 0.65, 1.0),
                np.clip(0.24 + 0.14 * n2 + 0.10 * v_tot, 0.14, 0.52),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("pr_fntn_marble", self.tmp_dir, albedo, normal=normal, orm=orm)

        if key == "fountain_silver":
            return self._brushed_metal(
                "pr_fntn_silver", (0.72, 0.72, 0.70), seed=5110, metallic=0.86, rough_base=0.22, seam_freq=4, size=512, grime=0.07
            )

        if key == "fountain_bronze":
            return self._brushed_metal(
                "pr_fntn_bronze", (0.56, 0.45, 0.30), seed=5115, metallic=0.86, rough_base=0.27, seam_freq=2, size=512, grime=0.09
            )

        if key == "fountain_dark":
            return self._brushed_metal(
                "pr_fntn_dark", (0.22, 0.26, 0.30), seed=5120, metallic=0.58, rough_base=0.38, seam_freq=4, size=512, grime=0.14
            )

        if key == "fountain_glow":
            h = w = 128
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            v = yy / h
            band = np.exp(-((v - 0.5) * 3.6) ** 2)
            albedo = np.stack([0.22 + 0.24 * band, 0.56 + 0.22 * band, 0.66 + 0.16 * band], axis=-1).astype(np.float32)
            emissive = np.clip(albedo * (0.40 + 0.22 * band[..., None]), 0.0, 0.56).astype(np.float32)
            return make_pbr_mat(
                "pr_fntn_glow", self.tmp_dir, albedo, emissive=emissive,
                emissive_strength=0.65, roughness=0.18,
                extras={"pulse_hz": 0.65, "emissive_boost": 1.0},
            )

        if key in ("submerged_bed_marble", "submerged_bed_metal"):
            # Mode -4: Carved Ithorian stone mosaic basin bed receiving LIVE animated underwater caustics!
            is_marble = key == "submerged_bed_marble"
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u, v = xx / w, 1.0 - (yy / h)
            n1 = fbm(h, w, 5130 if is_marble else 5135, octaves=5)
            n2 = fbm(h, w, 5131 if is_marble else 5136, octaves=4)
            # Crisp concentric stone mosaic paving joints (reads beautifully beneath clear rippling water!)
            if is_marble:
                px = (u * 2.0 - 1.0) * 1.76
                py = (v * 2.0 - 1.0) * 0.78
                sx = np.maximum(np.abs(px) - 0.98, 0.0)
                dist = np.sqrt(sx * sx + py * py)
                ring_joint = np.exp(-((np.sin(dist * 14.0)) * 22.0) ** 2)
                tile_u = np.exp(-((np.sin(px * 10.5)) * 26.0) ** 2)
                tile_v = np.exp(-((np.sin(py * 10.5)) * 26.0) ** 2)
                grout = np.clip(np.maximum(ring_joint * 0.85, np.maximum(tile_u, tile_v) * 0.55), 0.0, 1.0)
                inlay = ((np.abs(dist - 0.42) < 0.055) | (np.abs(dist - 0.66) < 0.035)).astype(np.float32)
                base_r, base_g, base_b = 0.24, 0.30, 0.34
                water_z, c_gain, layout = 0.358, 1.45, 1.0
            else:
                px = (u * 2.0 - 1.0) * 0.74
                py = (v * 2.0 - 1.0) * 0.74
                dist = np.sqrt(px * px + py * py)
                ang = np.arctan2(py, px)
                ring_joint = np.exp(-((np.sin(dist * 18.0)) * 22.0) ** 2)
                rad_joint = np.exp(-((np.sin(ang * 8.0)) * 24.0) ** 2) * (dist > 0.20)
                grout = np.clip(np.maximum(ring_joint * 0.85, rad_joint * 0.65), 0.0, 1.0)
                inlay = ((np.abs(dist - 0.44) < 0.045) | (np.abs(dist - 0.62) < 0.028)).astype(np.float32)
                base_r, base_g, base_b = 0.20, 0.27, 0.32
                water_z, c_gain, layout = 0.142, 1.55, 2.0

            albedo = np.stack([
                np.clip(base_r + 0.14 * inlay + 0.08 * (n1 - 0.5) - 0.12 * grout, 0.05, 0.58),
                np.clip(base_g + 0.16 * inlay + 0.09 * (n1 - 0.5) - 0.13 * grout, 0.06, 0.64),
                np.clip(base_b + 0.15 * inlay + 0.08 * (n2 - 0.5) - 0.13 * grout, 0.07, 0.68),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(0.55 + 0.14 * n1 + 0.08 * inlay - 0.34 * grout, strength=2.4)
            orm = np.stack([
                np.clip(0.95 - 0.40 * grout, 0.45, 1.0),
                np.clip(0.34 + 0.18 * grout + 0.12 * n2, 0.18, 0.72),
                np.full((h, w), 0.06, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                f"pr_fntn_{key}", self.tmp_dir, albedo, normal=normal, orm=orm,
                extras={"uv_scroll": [water_z, c_gain], "pulse_hz": -4.0, "emissive_boost": layout},
            )

        if key in ("pebbles_marble", "pebbles_metal"):
            # Mode -4: Smooth rounded wet volcanic basalt & river-jade pebbles with live caustics!
            is_marble = key == "pebbles_marble"
            h = w = 256
            n1 = fbm(h, w, 5140 if is_marble else 5145, octaves=4)
            n2 = fbm(h, w, 5141 if is_marble else 5146, octaves=3)
            albedo = np.stack([
                np.clip(0.18 + 0.14 * n1, 0.06, 0.40),
                np.clip(0.21 + 0.15 * n1, 0.07, 0.44),
                np.clip(0.24 + 0.14 * n2, 0.08, 0.46),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n1 * 0.65 + n2 * 0.35, strength=1.7)
            orm = np.stack([
                np.full((h, w), 0.92, dtype=np.float32),
                np.clip(0.26 + 0.16 * n2, 0.14, 0.50),
                np.full((h, w), 0.04, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            water_z, c_gain, layout = (0.358, 1.50, 1.0) if is_marble else (0.142, 1.60, 2.0)
            return make_pbr_mat(
                f"pr_fntn_{key}", self.tmp_dir, albedo, normal=normal, orm=orm,
                extras={"uv_scroll": [water_z, c_gain], "pulse_hz": -4.0, "emissive_boost": layout},
            )

        if key == "aquatic_moss":
            h = w = 256
            n = fbm(h, w, 5150, octaves=4)
            albedo = np.stack([
                np.clip(0.08 + 0.07 * n, 0.03, 0.22),
                np.clip(0.28 + 0.14 * n, 0.10, 0.50),
                np.clip(0.19 + 0.10 * n, 0.07, 0.35),
            ], axis=-1).astype(np.float32)
            normal = height_to_normal(n, strength=2.2)
            orm = np.stack([
                np.clip(0.84 + 0.16 * n, 0.65, 1.0),
                np.clip(0.30 + 0.16 * n, 0.16, 0.54),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat("pr_fntn_moss", self.tmp_dir, albedo, normal=normal, orm=orm, double_sided=True)

        if key == "water_basin_marble":
            # Mode -1: Stadium Basin Liquid Surface (layout=1.0, amp=1.0, depth=1.0)
            # Continuous 512x512 depth map baked into ORM Red channel (occlusion) so Beer-Lambert
            # absorption & rim meniscus track exact distance from the curved marble walls!
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)  # glTF image row 0 is v=1.0 in Blender UV convention
            px = (u * 2.0 - 1.0) * 1.76
            py = (v * 2.0 - 1.0) * 0.78
            sx = np.maximum(np.abs(px) - 0.98, 0.0)
            r_edge = np.sqrt(sx * sx + py * py)
            wall_dist = np.clip((0.778 - r_edge) / 0.28, 0.0, 1.0)
            depth01 = np.clip(wall_dist * wall_dist * (3.0 - 2.0 * wall_dist) * 0.96, 0.02, 0.96)
            # Subtle base RGBA (alpha=1.0, shader computes full physical Fresnel + Beer-Lambert + foam alpha)
            albedo = np.stack([
                np.full((h, w), 0.18, dtype=np.float32),
                np.full((h, w), 0.52, dtype=np.float32),
                np.full((h, w), 0.64, dtype=np.float32),
                np.full((h, w), 0.78, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            orm = np.stack([
                depth01,
                np.full((h, w), 0.05, dtype=np.float32),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_basin_marble", self.tmp_dir, albedo, orm=orm,
                alpha_mode="BLEND", double_sided=False,
                extras={"uv_scroll": [1.0, 1.0], "pulse_hz": -1.0, "emissive_boost": 1.0},
            )

        if key == "water_basin_metal":
            # Mode -1: Circular Metal Basin Liquid Surface (layout=2.0, amp=0.95, depth=0.78)
            h = w = 512
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            v = 1.0 - (yy / h)
            px = (u * 2.0 - 1.0) * 0.74
            py = (v * 2.0 - 1.0) * 0.74
            rc = np.sqrt(px * px + py * py)
            outer_d = np.clip((0.730 - rc) / 0.18, 0.0, 1.0)
            inner_d = np.clip((rc - 0.135) / 0.14, 0.0, 1.0)
            d_raw = outer_d * inner_d
            depth01 = np.clip(d_raw * d_raw * (3.0 - 2.0 * d_raw) * 0.94, 0.02, 0.94)
            albedo = np.stack([
                np.full((h, w), 0.18, dtype=np.float32),
                np.full((h, w), 0.54, dtype=np.float32),
                np.full((h, w), 0.66, dtype=np.float32),
                np.full((h, w), 0.78, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            orm = np.stack([
                depth01,
                np.full((h, w), 0.05, dtype=np.float32),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_basin_metal", self.tmp_dir, albedo, orm=orm,
                alpha_mode="BLEND", double_sided=False,
                extras={"uv_scroll": [2.0, 0.95], "pulse_hz": -1.0, "emissive_boost": 0.78},
            )

        if key == "water_tray_metal":
            # Mode -1: Elevated spiral cascade tray pool (layout=0.0, subtle ripples, shallow aquamarine)
            h = w = 128
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            rc = np.sqrt(((xx / w) * 2.0 - 1.0) ** 2 + ((yy / h) * 2.0 - 1.0) ** 2)
            depth01 = np.clip(0.35 + 0.35 * (1.0 - np.clip(rc, 0.0, 1.0)), 0.12, 0.72)
            albedo = np.stack([
                np.full((h, w), 0.22, dtype=np.float32),
                np.full((h, w), 0.58, dtype=np.float32),
                np.full((h, w), 0.70, dtype=np.float32),
                np.full((h, w), 0.72, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            orm = np.stack([
                depth01,
                np.full((h, w), 0.05, dtype=np.float32),
                np.zeros((h, w), dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_tray_metal", self.tmp_dir, albedo, orm=orm,
                alpha_mode="BLEND", double_sided=False,
                extras={"uv_scroll": [0.0, 0.32], "pulse_hz": -1.0, "emissive_boost": 0.38},
            )

        if key == "water_jet_marble":
            # Mode -2: Volumetric Parabolic Laminar Jets (closed cylindrical cross-section, alpha=1.0 across U)
            h = w = 128
            albedo = np.stack([
                np.full((h, w), 0.32, dtype=np.float32),
                np.full((h, w), 0.68, dtype=np.float32),
                np.full((h, w), 0.78, dtype=np.float32),
                np.full((h, w), 0.96, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_jet_marble", self.tmp_dir, albedo,
                roughness=0.06, metallic=0.0, alpha_mode="BLEND", double_sided=True,
                extras={"uv_scroll": [2.35, 0.0065], "pulse_hz": -2.0, "emissive_boost": 1.05},
            )

        if key == "water_cascade_metal":
            # Mode -2: Curved Cascade Sheets with smooth feathered U-edges so curtains look organically liquid!
            h = w = 256
            yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
            u = xx / w
            edge_u = np.clip(np.sin(u * math.pi), 0.0, 1.0) ** 0.42
            albedo = np.stack([
                np.full((h, w), 0.34, dtype=np.float32),
                np.full((h, w), 0.70, dtype=np.float32),
                np.full((h, w), 0.80, dtype=np.float32),
                np.clip(edge_u * 0.96, 0.0, 1.0),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_cascade_metal", self.tmp_dir, albedo,
                roughness=0.06, metallic=0.0, alpha_mode="BLEND", double_sided=True,
                extras={"uv_scroll": [1.85, 0.0045], "pulse_hz": -2.0, "emissive_boost": 1.15},
            )

        if key == "water_splash":
            # Mode -3: Ballistic Splash Crowns & Rising Droplets
            h = w = 64
            albedo = np.stack([
                np.full((h, w), 0.80, dtype=np.float32),
                np.full((h, w), 0.92, dtype=np.float32),
                np.full((h, w), 0.96, dtype=np.float32),
                np.full((h, w), 0.95, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return make_pbr_mat(
                "pr_water_splash", self.tmp_dir, albedo,
                roughness=0.10, metallic=0.0, alpha_mode="BLEND", double_sided=True,
                extras={"uv_scroll": [1.0, 1.0], "pulse_hz": -3.0, "emissive_boost": 1.0},
            )

        raise KeyError(f"Unknown fountain material key: {key}")


# ---------------------------------------------------------------------------
# 1. pr_tel_marble_fountain.glb (plc_fntnmrbl)
#    Vanilla: X=[-1.985,+1.985], Y=[-1.000,+1.710], Z=[0.000,1.320] (water Z=0.363)
# ---------------------------------------------------------------------------

def build_tel_marble_fountain(c: FountainMaterialCache) -> list[bpy.types.Object]:
    bm_mb = bmesh.new()
    bm_sv = bmesh.new()
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_bed = bmesh.new()
    bm_gl = bmesh.new()
    bm_st = bmesh.new()
    bm_ms = bmesh.new()
    bm_wt = bmesh.new()
    bm_jt = bmesh.new()
    bm_sp = bmesh.new()

    # 1. Grand Sculpted Honed-Marble Stadium Basin (X=[-1.97,+1.97], Y=[-0.99,+0.99], Z=0..0.52m)
    add_stadium_wall(bm_dk, half_straight_x=0.98, r_out=0.965, r_in=0.76, z_bot=0.00, z_top=0.085, arc_segs=36, bevel=0.008)
    add_stadium_wall(bm_mb, half_straight_x=0.98, r_out=0.985, r_in=0.775, z_bot=0.080, z_top=0.470, arc_segs=36, bevel=0.022)
    # Sculpted overhanging bullnose marble coping crown catching overhead light cleanly
    add_stadium_wall(bm_mb, half_straight_x=0.98, r_out=0.995, r_in=0.768, z_bot=0.455, z_top=0.505, arc_segs=36, bevel=0.018)
    # Burnished bronze inner lip inlay collar
    add_stadium_wall(bm_br, half_straight_x=0.98, r_out=0.818, r_in=0.764, z_bot=0.490, z_top=0.522, arc_segs=36, bevel=0.006)

    # 2. Submerged Mosaic Stone Bed & Stepped Inner Bench Wall (Mode -4: LIVE UNDERWATER CAUSTICS!)
    add_stadium_floor_slab(bm_bed, half_straight_x=0.98, radius=0.785, z_bot=0.01, z_top=0.105, arc_segs=36)
    add_stadium_wall(bm_bed, half_straight_x=0.98, r_out=0.782, r_in=0.720, z_bot=0.095, z_top=0.220, arc_segs=36, bevel=0.010)
    # Recessed underwater aquamarine aeration cove strip
    add_stadium_wall(bm_gl, half_straight_x=0.98, r_out=0.778, r_in=0.760, z_bot=0.275, z_top=0.308, arc_segs=36, bevel=0.003)

    # 3. 38 Smooth Rounded Wet River Basalt Pebbles on the submerged bed (Mode -4 live caustics!)
    pebbles: list[tuple[float, float, float, float, float, float, float]] = []
    # Ring of stones tucked naturally along inner shelf & clustered lightly near impact zones
    for i in range(38):
        ang = i * 2.39996323
        tier = i % 3
        if tier == 0:
            # Spread across open stadium bed
            px = -1.42 + ((i * 37) % 29) / 28.0 * 2.84
            py = -0.50 + ((i * 19) % 17) / 16.0 * 1.00
        elif tier == 1:
            # Ring around hero central plunge zone (0.0, 0.16)
            rad = 0.24 + (i % 4) * 0.085
            px = math.cos(ang) * rad * 1.25
            py = 0.16 + math.sin(ang) * rad * 0.90
        else:
            # Left/right lobe clusters around (±0.98, 0.10)
            cx = -0.98 if (i % 2 == 0) else 0.98
            rad = 0.20 + (i % 5) * 0.075
            px = cx + math.cos(ang) * rad
            py = 0.06 + math.sin(ang) * rad * 0.85
        # Keep strictly inside curved stadium interior
        sx = max(abs(px) - 0.98, 0.0)
        if math.hypot(sx, py) > 0.67:
            continue
        rx = 0.065 + (i % 4) * 0.018
        ry = 0.050 + ((i + 1) % 3) * 0.016
        rz = 0.026 + (i % 3) * 0.009
        pebbles.append((px, py, 0.105 + rz * 0.52, rx, ry, rz, ang * 0.6))
    add_river_pebbles(bm_st, pebbles)

    # 4. Delicate Ithorian aquatic moss & slender reeds tucked at far stadium wings (clear of ripples!)
    for sx in (-1.56, 1.56):
        for sy in (-0.25, 0.25):
            add_river_pebbles(bm_ms, [(sx, sy, 0.345, 0.11, 0.09, 0.036, sx + sy)])
            add_reed_tuft(bm_ms, (sx, sy, 0.352), n_blades=7, height=0.30, yaw_off=sx)

    # 5. Sculpted Rear Honed-Marble & Brushed-Platinum Spout Monolith (Y=+0.76..+1.69, Z=0..1.32m)
    add_beveled_box(bm_dk, (0.0, 1.24, 0.045), (1.38, 0.88, 0.09), bevel=0.010)
    add_tapered_box(bm_mb, (0.0, 1.24, 0.46), (1.34, 0.84), (1.16, 0.72), 0.84, bevel=0.024)
    # Architectural bronze dado accent & recessed vertical flutes
    add_beveled_box(bm_br, (0.0, 0.85, 0.56), (1.16, 0.09, 0.055), bevel=0.008)
    add_beveled_box(bm_br, (0.0, 1.24, 0.875), (1.20, 0.76, 0.045), bevel=0.008)
    for fx in (-0.42, 0.42):
        add_beveled_box(bm_sv, (fx, 0.86, 0.44), (0.075, 0.06, 0.64), bevel=0.008)

    # Upper curved platinum laminar nozzle hood (exact vanilla Z_max = 1.32m!)
    add_tapered_box(bm_sv, (0.0, 1.18, 1.09), (0.52, 0.66), (0.38, 0.52), 0.46, bevel=0.024)
    # Hero central machined bronze spout collar at (0.0, 0.78, 1.16)
    add_cylinder(bm_br, (0.0, 0.84, 1.16), 0.125, 0.105, 0.22, segs=32, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_cylinder(bm_dk, (0.0, 0.75, 1.16), 0.088, 0.088, 0.05, segs=32, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_cylinder(bm_gl, (0.0, 0.74, 1.16), 0.078, 0.078, 0.025, segs=32, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Twin flanking sculpted bronze low-arc side nozzles seated into flush architectural escutcheon plates!
    for side in (-1.0, 1.0):
        yaw = side * math.radians(-35.0)
        add_beveled_box(bm_sv, (side * 0.44, 0.85, 0.64), (0.14, 0.06, 0.14), bevel=0.012)
        add_cylinder(bm_br, (side * 0.46, 0.83, 0.64), 0.056, 0.044, 0.15, segs=20, rot_xyz=(math.pi * 0.5, 0.0, yaw))
        add_cylinder(bm_gl, (side * 0.50, 0.77, 0.64), 0.034, 0.034, 0.02, segs=16, rot_xyz=(math.pi * 0.5, 0.0, yaw))

    # 6. Seamless Unified High-Density Stadium Basin Water Surface (Z=0.358m, Mode -1, double_sided=False)
    add_stadium_water_grid(
        bm_wt,
        half_straight_x=0.98,
        radius=0.778,
        z_water=0.358,
        uv_half_x=1.76,
        uv_half_y=0.78,
        straight_segs=22,
        arc_segs=16,
        radial_rings=13,
    )

    # 7. Physically-Computed Parabolic Volumetric Water Jets (Mode -2, double_sided=True)
    # Hero central jet: (0.0, 0.75, 1.16) -> lands dead-center on ripple origin (0.0, 0.16, 0.358)!
    add_parabolic_water_jet(
        bm_jt,
        p_start=(0.0, 0.75, 1.16),
        p_impact=(0.0, 0.16, 0.358),
        vz_init=0.18,
        rx_start=0.072,
        rz_start=0.054,
        rx_end=0.125,
        rz_end=0.074,
        arc_steps=24,
        rad_segs=18,
        plunge_extra=0.045,
    )
    # Twin flanking parabolic laminar arcs: (±0.49, 0.78, 0.64) -> land dead-center on (±0.98, 0.10, 0.358)!
    for side in (-1.0, 1.0):
        add_parabolic_water_jet(
            bm_jt,
            p_start=(side * 0.49, 0.78, 0.64),
            p_impact=(side * 0.98, 0.10, 0.358),
            vz_init=0.72,
            rx_start=0.028,
            rz_start=0.024,
            rx_end=0.060,
            rz_end=0.042,
            arc_steps=18,
            rad_segs=14,
            plunge_extra=0.05,
        )

    # 8. Live Ballistic Splash Crowns & Rising Droplets at all 3 impact points (Mode -3, double_sided=True)
    add_splash_crown(bm_sp, (0.0, 0.16, 0.358), r_inner=0.065, r_outer=0.25, height=0.15, segs=22, v_rings=6)
    add_splash_crown(bm_sp, (-0.98, 0.10, 0.358), r_inner=0.045, r_outer=0.18, height=0.11, segs=18, v_rings=6)
    add_splash_crown(bm_sp, (0.98, 0.10, 0.358), r_inner=0.045, r_outer=0.18, height=0.11, segs=18, v_rings=6)

    # Ordered cleanly: 01_ opaque -> 02_ basin water (double_sided=False) -> 03_ jets -> 04_ splash crowns
    return [
        make_clean_mesh_obj("01_tmfntn_marble", bm_mb, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_silver", bm_sv, c.get("fountain_silver"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_bronze", bm_br, c.get("fountain_bronze"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_dark", bm_dk, c.get("fountain_dark"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_bed", bm_bed, c.get("submerged_bed_marble"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_glow", bm_gl, c.get("fountain_glow"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_pebbles", bm_st, c.get("pebbles_marble"), smooth=True),
        make_clean_mesh_obj("01_tmfntn_moss", bm_ms, c.get("aquatic_moss"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("02_tmfntn_water_basin", bm_wt, c.get("water_basin_marble"), smooth=True, recalc_normals=False, fix_uvs=False),
        make_clean_mesh_obj("03_tmfntn_water_jets", bm_jt, c.get("water_jet_marble"), smooth=True, recalc_normals=False, fix_uvs=False),
        make_clean_mesh_obj("04_tmfntn_water_splash", bm_sp, c.get("water_splash"), smooth=True, recalc_normals=False, fix_uvs=False),
    ]


# ---------------------------------------------------------------------------
# 2. pr_tel_fountain.glb (plc_fntnmetl)
#    Vanilla: X=[-0.931,+0.931], Y=[-0.928,+0.934], Z=[0.000,0.593] (water Z=0.136)
#    Exact 4-quadrant descending spiral cascade alignment matching vanilla emitters:
#      Tier 1 (315 deg, Z=0.472) -> (+0.36, -0.39)
#      Tier 2 (225 deg, Z=0.378) -> (-0.38, -0.38)
#      Tier 3 (135 deg, Z=0.326) -> (-0.38, +0.39)
#      Tier 4 ( 45 deg, Z=0.270) -> (+0.38, +0.36)
# ---------------------------------------------------------------------------

def build_tel_fountain(c: FountainMaterialCache) -> list[bpy.types.Object]:
    bm_sv = bmesh.new()
    bm_mb = bmesh.new()
    bm_br = bmesh.new()
    bm_dk = bmesh.new()
    bm_bed = bmesh.new()
    bm_gl = bmesh.new()
    bm_st = bmesh.new()
    bm_ms = bmesh.new()
    bm_wt = bmesh.new()
    bm_tw = bmesh.new()
    bm_wf = bmesh.new()
    bm_sp = bmesh.new()

    # 1. 64-Seg Circular Platinum-Titanium Basin + Honed Marble Rim + Bronze Inlay (Z=0..0.235m)
    add_annulus_ring(bm_sv, (0.0, 0.0), r_in=0.728, r_out=0.925, z_bot=0.00, z_top=0.180, segs=64, bevel=0.016)
    add_annulus_ring(bm_mb, (0.0, 0.0), r_in=0.722, r_out=0.918, z_bot=0.175, z_top=0.234, segs=64, bevel=0.016)
    add_annulus_ring(bm_br, (0.0, 0.0), r_in=0.718, r_out=0.746, z_bot=0.220, z_top=0.238, segs=64, bevel=0.004)

    # 4 cardinal architectural pier buttresses (0, 90, 180, 270 deg matching vanilla plc_fntnmetl!)
    for ang_deg in (0.0, 90.0, 180.0, 270.0):
        ang = math.radians(ang_deg)
        px, py = math.cos(ang) * 0.87, math.sin(ang) * 0.87
        add_tapered_box(bm_sv, (px, py, 0.120), (0.18, 0.42), (0.14, 0.34), 0.24, bevel=0.014, rot_xyz=(0.0, 0.0, ang))
        px2, py2 = math.cos(ang) * 0.915, math.sin(ang) * 0.915
        add_beveled_box(bm_dk, (px2, py2, 0.110), (0.04, 0.24, 0.15), bevel=0.006, rot_xyz=(0.0, 0.0, ang))
        px3, py3 = math.cos(ang) * 0.85, math.sin(ang) * 0.85
        add_beveled_box(bm_br, (px3, py3, 0.232), (0.10, 0.26, 0.016), bevel=0.004, rot_xyz=(0.0, 0.0, ang))

    # 2. Submerged Stone Mosaic Basin Bed & Inner Wet Rim Wall (Mode -4: LIVE UNDERWATER CAUSTICS!)
    add_cylinder(bm_bed, (0.0, 0.0, 0.025), 0.745, 0.745, 0.050, segs=64)
    add_annulus_ring(bm_bed, (0.0, 0.0), r_in=0.690, r_out=0.735, z_bot=0.045, z_top=0.105, segs=64, bevel=0.008)
    # Recessed underwater aquamarine aeration ring around inner basin wall
    add_annulus_ring(bm_gl, (0.0, 0.0), r_in=0.716, r_out=0.734, z_bot=0.102, z_top=0.128, segs=64, bevel=0.003)

    # 3. 28 Smooth Rounded Wet River Pebbles on the basin floor (Mode -4 live caustics!)
    pebbles: list[tuple[float, float, float, float, float, float, float]] = []
    for i in range(28):
        ang = i * 2.39996323
        rad = 0.23 + (i % 5) * 0.095
        rx = 0.052 + (i % 3) * 0.016
        ry = 0.040 + ((i + 1) % 3) * 0.013
        rz = 0.020 + (i % 2) * 0.008
        pebbles.append((math.cos(ang) * rad, math.sin(ang) * rad, 0.050 + rz * 0.48, rx, ry, rz, ang * 0.7))
    add_river_pebbles(bm_st, pebbles)

    # 4. Delicate aquatic moss & slender reeds tucked at the 4 cardinal alcoves (0/90/180/270 deg),
    # keeping all 4 diagonal cascade splash zones completely unobstructed!
    for idx, ang_deg in enumerate((0.0, 90.0, 180.0, 270.0)):
        ang = math.radians(ang_deg)
        rx, ry = math.cos(ang) * 0.64, math.sin(ang) * 0.64
        add_river_pebbles(bm_ms, [(rx, ry, 0.132, 0.085, 0.070, 0.028, ang)])
        add_reed_tuft(bm_ms, (rx, ry, 0.136), n_blades=6, height=0.20 + (idx % 2) * 0.04, yaw_off=ang)

    # 5. Central Sculpted Spire (Z=0.04..0.59m) + 4 Descending Quadrant Spiral Cascade Bowls!
    # Submerged marble pedestal base (Mode -4 wet caustics below waterline!)
    add_cylinder(bm_bed, (0.0, 0.0, 0.092), 0.195, 0.138, 0.115, segs=48)
    add_cylinder(bm_sv, (0.0, 0.0, 0.345), 0.072, 0.056, 0.45, segs=48)
    add_cylinder(bm_br, (0.0, 0.0, 0.562), 0.078, 0.064, 0.032, segs=48)
    add_cylinder(bm_dk, (0.0, 0.0, 0.584), 0.062, 0.042, 0.018, segs=48)
    add_cylinder(bm_gl, (0.0, 0.0, 0.550), 0.064, 0.064, 0.014, segs=36)

    # Subtle top crown water veil flowing smoothly down from top diffuser (Z=0.555 -> 0.472) into Tier 1!
    add_parabolic_cascade_sheet(
        bm_wf, (0.0, 0.0), r_lip=0.066, r_hit=0.145,
        z_lip=0.555, z_hit=0.468,
        ang_start=math.radians(-120.0), ang_end=math.radians(30.0),
        segs=18, v_rings=8, lip_rise=0.004,
    )

    # 4 Descending Quadrant Cascade Bowls aligned to exact vanilla emitter splash points!
    # (center_angle_deg, z_lip, r_tray, impact_xy)
    tiers = [
        (-45.0,  0.472, 0.295, (+0.36, -0.39)),
        (-135.0, 0.378, 0.312, (-0.38, -0.38)),
        (+135.0, 0.326, 0.312, (-0.38, +0.39)),
        (+45.0,  0.270, 0.300, (+0.38, +0.36)),
    ]
    for center_deg, z_lip, r_tray, (imp_x, imp_y) in tiers:
        ang_c = math.radians(center_deg)
        half_span = math.radians(48.0)
        ang_s = ang_c - half_span
        ang_e = ang_c + half_span

        # Sculpted brushed-platinum bowl deck + raised chamfered side rim + bronze underside trim
        sub_tray = bmesh.new()
        add_curved_shell_arc(
            sub_tray, r_in=0.056, r_out=r_tray, z_bot=z_lip - 0.022, z_top=z_lip,
            ang_start=ang_s, ang_end=ang_e, segs=28, uv_scale=0.85,
        )
        bmesh.ops.recalc_face_normals(sub_tray, faces=sub_tray.faces)
        auto_box_uv(sub_tray, scale=0.85)
        _merge_bm(bm_sv, sub_tray)

        sub_br = bmesh.new()
        add_curved_shell_arc(
            sub_br, r_in=r_tray - 0.032, r_out=r_tray + 0.006, z_bot=z_lip - 0.028, z_top=z_lip - 0.016,
            ang_start=ang_s + 0.02, ang_end=ang_e - 0.02, segs=24, uv_scale=1.0,
        )
        bmesh.ops.recalc_face_normals(sub_br, faces=sub_br.faces)
        auto_box_uv(sub_br, scale=1.0)
        _merge_bm(bm_br, sub_br)

        # Animated shimmering pool water sitting on top of the cascade tray (Mode -1, layout=0.0)
        add_tray_water_sector(
            bm_tw, r_in=0.064, r_out=r_tray - 0.006, z_water=z_lip + 0.005,
            ang_start=ang_s + 0.05, ang_end=ang_e - 0.05, ang_segs=20, rad_segs=5,
        )

        # Physically-computed parabolic cascading waterfall sheet spilling off lip right onto (imp_x, imp_y)!
        r_hit = math.hypot(imp_x, imp_y)
        add_parabolic_cascade_sheet(
            bm_wf, (0.0, 0.0), r_lip=r_tray - 0.004, r_hit=r_hit,
            z_lip=z_lip + 0.004, z_hit=0.130,
            ang_start=ang_c - math.radians(32.0), ang_end=ang_c + math.radians(32.0),
            segs=18, v_rings=12, lip_rise=0.006,
        )

        # Ballistic splash crown & sparkling rising droplets at each exact impact spot (Mode -3)
        add_splash_crown(bm_sp, (imp_x, imp_y, 0.142), r_inner=0.042, r_outer=0.165, height=0.105, segs=16, v_rings=5)

    # 6. High-Density Circular Polar Basin Water Surface (Z=0.142m, Mode -1, layout=2.0, double_sided=False)
    add_annular_water_grid(
        bm_wt,
        center_xy=(0.0, 0.0),
        r_in=0.135,
        r_out=0.730,
        z_water=0.142,
        uv_half=0.74,
        segs=52,
        radial_rings=14,
    )

    return [
        make_clean_mesh_obj("01_tfntn_silver", bm_sv, c.get("fountain_silver"), smooth=True),
        make_clean_mesh_obj("01_tfntn_marble", bm_mb, c.get("fountain_marble"), smooth=True),
        make_clean_mesh_obj("01_tfntn_bronze", bm_br, c.get("fountain_bronze"), smooth=True),
        make_clean_mesh_obj("01_tfntn_dark", bm_dk, c.get("fountain_dark"), smooth=True),
        make_clean_mesh_obj("01_tfntn_bed", bm_bed, c.get("submerged_bed_metal"), smooth=True),
        make_clean_mesh_obj("01_tfntn_glow", bm_gl, c.get("fountain_glow"), smooth=True),
        make_clean_mesh_obj("01_tfntn_pebbles", bm_st, c.get("pebbles_metal"), smooth=True),
        make_clean_mesh_obj("01_tfntn_moss", bm_ms, c.get("aquatic_moss"), smooth=True, recalc_normals=False),
        make_clean_mesh_obj("02_tfntn_water_basin", bm_wt, c.get("water_basin_metal"), smooth=True, recalc_normals=False, fix_uvs=False),
        make_clean_mesh_obj("02_tfntn_water_trays", bm_tw, c.get("water_tray_metal"), smooth=True, recalc_normals=False, fix_uvs=False),
        make_clean_mesh_obj("03_tfntn_water_cascades", bm_wf, c.get("water_cascade_metal"), smooth=True, recalc_normals=False, fix_uvs=False),
        make_clean_mesh_obj("04_tfntn_water_splash", bm_sp, c.get("water_splash"), smooth=True, recalc_normals=False, fix_uvs=False),
    ]


FOUNTAIN_BUILDERS: list[tuple[str, Callable[[FountainMaterialCache], list[bpy.types.Object]], float | None]] = [
    ("pr_tel_marble_fountain", build_tel_marble_fountain, 0.0),
    ("pr_tel_fountain", build_tel_fountain, 0.0),
]


def main() -> None:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []

    ap = argparse.ArgumentParser(description="Build Telos liquid-physics fountain GLBs")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"), help="Target pack directory (writes pack/models/*.glb)")
    ap.add_argument("--only", type=str, default="", help="Optional comma-separated GLB stems to build")
    args = ap.parse_args(argv)

    models_dir = args.pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    only = {s.strip() for s in args.only.split(",") if s.strip()} or None

    with tempfile.TemporaryDirectory(prefix="pr_tel_fntn_") as td:
        cache = FountainMaterialCache(Path(td))
        for stem, fn, target_min_z in FOUNTAIN_BUILDERS:
            if only and stem not in only:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = [o for o in fn(cache) if o is not None]
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=target_min_z)
            tris = sum(len(o.data.polygons) for o in objs if o.type == "MESH" and o.data is not None)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:28s} ({kb:6.1f} KB, {tris:5d} tris) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"min=({bmin[0]:+6.3f},{bmin[1]:+6.3f},{bmin[2]:+6.3f}) "
                f"max=({bmax[0]:+6.3f},{bmax[1]:+6.3f},{bmax[2]:+6.3f})"
            )


if __name__ == "__main__":
    try:
        main()
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
