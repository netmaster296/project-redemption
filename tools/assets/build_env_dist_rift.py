#!/usr/bin/env python3
"""
Project Redemption — High-Craft Dxun Sith Tomb Dark-Side Force Rift (`pack/models/pr_dist_rift.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural PBR, `extras.odyssey_z_up = true`)

Replaces the earlier boxy Y-up prototype with an unmistakable 3951 BBY Sith Tomb Force Rift:
  - Tiered carved ancient basalt octagonal altar dais with bronze runic ring & dark-energy crucible well
  - 5 asymmetric canted, fractured Sith obsidian monolith shards & telekinetically suspended stone cap-fragments
  - Pulsing vertical crimson-violet spatial energy fissure core (`uv_scroll` + `pulse_hz` + `emissive_boost`)
  - Translucent swirling dark-side Force veil (`BLEND` double-sided feathered vortex ribbons)
  - Counter-tilted tarnished-bronze Sith ritual containment arcs & orbiting fractured shards
  - ZERO computer/console silhouette, grounded at Z=0.0, 0 red backfaces in `meshscope`.

Usage:
  blender -b --python tools/assets/build_env_dist_rift.py -- --pack-dir pack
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
    StarWarsMaterialCache,
    _merge_sub,
    add_beveled_box,
    add_hollow_octa,
    add_octa_prism,
    add_tapered_box,
    add_torus_ring,
    auto_box_uv,
    clear_scene,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_mesh_obj,
    make_pbr_mat,
)


# ---------------------------------------------------------------------------
# Bespoke 512px Procedural Dark-Side Force Rift PBR Materials
# ---------------------------------------------------------------------------

def make_rift_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    n1 = fbm(S, S, 307, 5)
    n2 = fbm(S, S, 419, 4)
    n3 = fbm(S, S, 521, 5)

    # 1. Volatile Crimson-Violet Spatial Tear Core (intense jagged dark-side lightning veins)
    # Center vertical spine along u=0.5 (or wrapped smoothly via sin for seamless cylindrical mapping)
    v_fade = np.sin(np.clip(yy, 0.0, 1.0) * math.pi) ** 0.55
    warp = (n1 - 0.5) * 0.24 + (n2 - 0.5) * 0.14
    bolt_a = np.exp(-np.abs(np.sin((xx * 2.0 + warp) * math.pi)) * 12.0)
    bolt_b = np.exp(-np.abs(np.sin((xx * 3.0 - warp * 1.4 + yy * 0.5) * math.pi)) * 16.0)
    veins = np.clip(bolt_a * 0.85 + bolt_b * 0.65, 0.0, 1.0) * v_fade
    swirl = np.clip(n3 * 0.65 + n2 * 0.35, 0.0, 1.0) * v_fade
    hot = np.clip((veins - 0.55) * 2.8, 0.0, 1.0)

    core_r = np.clip(0.16 + 0.72 * swirl + 0.85 * veins + 0.45 * hot, 0.0, 1.0)
    core_g = np.clip(0.02 + 0.07 * swirl + 0.14 * veins + 0.62 * hot, 0.0, 1.0)
    core_b = np.clip(0.24 + 0.66 * swirl + 0.52 * veins + 0.58 * hot, 0.0, 1.0)
    core_rgb = np.stack([core_r, core_g, core_b], axis=-1)
    core_nrm = height_to_normal(np.clip(0.35 + 0.45 * veins + 0.20 * swirl, 0.0, 1.0), 2.8)
    core_orm = np.stack([
        np.clip(0.84 + 0.16 * veins, 0.55, 1.0),
        np.clip(0.12 + 0.24 * (1.0 - veins) + 0.08 * n2, 0.08, 0.48),
        np.clip(0.04 + 0.14 * veins, 0.02, 0.22),
    ], axis=-1)

    mat_core = make_pbr_mat(
        "pr_rift_core",
        tmp_dir,
        albedo=core_rgb,
        normal=core_nrm,
        orm=core_orm,
        emissive_same_as_albedo=True,
        emissive_strength=0.72,
        extras={"uv_scroll": [0.0, 0.24], "pulse_hz": 0.90, "emissive_boost": 1.40},
    )

    # 2. Translucent Swirling Crimson-Violet Force Aura Veil (`BLEND`, smooth feathered edges)
    S2 = 256
    y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
    vn1 = fbm(S2, S2, 613, 5)
    vn2 = fbm(S2, S2, 709, 4)
    # Feather smoothly to 0.0 alpha at top/bottom tips so NO polygon edges ever show!
    tip_fade = np.sin(np.clip(y2, 0.0, 1.0) * math.pi) ** 1.35
    wisps = np.clip(np.sin((x2 * 4.0 + y2 * 2.0 + vn1 * 1.6) * math.tau) * 0.5 + 0.5, 0.0, 1.0)
    wisps = (wisps ** 1.4) * (0.45 + 0.55 * vn2)
    alpha = np.clip(tip_fade * (0.14 + 0.52 * wisps), 0.0, 0.68)
    veil_rgb = np.stack([
        np.clip(0.68 * wisps + 0.26 * vn2, 0.0, 1.0),
        np.clip(0.06 * wisps + 0.03 * vn1, 0.0, 1.0),
        np.clip(0.76 * (1.0 - 0.35 * wisps) + 0.24 * vn1, 0.0, 1.0),
    ], axis=-1)
    veil_rgba = np.concatenate([veil_rgb, alpha[:, :, None]], axis=-1)

    mat_veil = make_pbr_mat(
        "pr_rift_veil",
        tmp_dir,
        albedo=veil_rgba,
        emissive_same_as_albedo=True,
        emissive_strength=0.70,
        metallic=0.0,
        roughness=0.10,
        alpha_mode="BLEND",
        double_sided=True,
        extras={"uv_scroll": [0.14, 0.30], "pulse_hz": 0.65, "emissive_boost": 1.25},
    )

    # 3. Carved Blood-Crimson / Deep-Violet Sith Conduit Rune Glow (genuine etched rune relief + ORM)
    Sr = 256
    yr, xr = np.mgrid[0:Sr, 0:Sr].astype(np.float32) / float(Sr)
    rn = fbm(Sr, Sr, 823, 4)
    groove = 0.5 + 0.5 * np.sin((xr * 8.0 + rn * 1.4) * math.tau)
    h_rune = np.clip(0.32 + 0.38 * rn + 0.30 * groove, 0.0, 1.0)
    rune_rgb = np.stack([
        np.clip(0.84 + 0.14 * rn, 0.0, 1.0),
        np.clip(0.11 + 0.06 * rn, 0.0, 1.0),
        np.clip(0.24 + 0.14 * (1.0 - rn), 0.0, 1.0),
    ], axis=-1)
    rune_orm = np.stack([
        np.clip(0.74 + 0.26 * h_rune, 0.45, 1.0),
        np.clip(0.18 + 0.28 * (1.0 - h_rune) + 0.10 * (1.0 - rn), 0.12, 0.62),
        np.clip(0.10 + 0.26 * (1.0 - groove), 0.06, 0.42),
    ], axis=-1)
    mat_rune = make_pbr_mat(
        "pr_rift_rune_crimson",
        tmp_dir,
        albedo=rune_rgb,
        normal=height_to_normal(h_rune, 3.0),
        orm=rune_orm,
        emissive_same_as_albedo=True,
        emissive_strength=0.72,
        extras={"pulse_hz": 0.55, "emissive_boost": 1.30},
    )

    return {"core": mat_core, "veil": mat_veil, "rune": mat_rune}


# ---------------------------------------------------------------------------
# Sculptural Sith Monolith & Spatial Fissure BMesh Primitives
# ---------------------------------------------------------------------------

def add_jagged_monolith(
    bm: bmesh.types.BMesh,
    base_center: tuple[float, float, float],
    width_x: float,
    width_y: float,
    height: float,
    slant_top_dz: float,
    lean_rad: float,
    yaw_rad: float,
    taper: float = 0.56,
    bevel: float = 0.014,
) -> None:
    """Sculpted beveled 6-sided angular Sith obsidian monolith shard with jagged sheared top."""
    sub = bmesh.new()
    hx, hy = width_x * 0.5, width_y * 0.5
    # Hexagonal coffin-shard footprint (authentic KOTOR II Sith angular geometry!)
    pts = [
        (-hx, -hy * 0.58),
        (0.0, -hy),
        (+hx, -hy * 0.58),
        (+hx, +hy * 0.58),
        (0.0, +hy),
        (-hx, +hy * 0.58),
    ]
    bot = [sub.verts.new(Vector((x, y, 0.0))) for x, y in pts]
    mid = [sub.verts.new(Vector((x * (0.5 + 0.5 * taper), y * (0.5 + 0.5 * taper), height * 0.55))) for x, y in pts]
    top = [
        sub.verts.new(Vector((x * taper, y * taper, height + (y / max(hy, 1e-4)) * slant_top_dz)))
        for x, y in pts
    ]
    # Sharp fractured apex crest
    apex = sub.verts.new(Vector((0.0, hy * taper * 0.35, height + abs(slant_top_dz) * 1.45 + 0.14)))

    n = len(pts)
    sub.faces.new(list(reversed(bot)))
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new([bot[i], bot[ni], mid[ni], mid[i]])
        sub.faces.new([mid[i], mid[ni], top[ni], top[i]])
        sub.faces.new([top[i], top[ni], apex])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.001:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bevel, min(hx, hy) * 0.22), segments=2, affect="EDGES")

    m = (
        Matrix.Translation(Vector(base_center))
        @ Euler((0.0, 0.0, yaw_rad), "XYZ").to_matrix().to_4x4()
        @ Euler((lean_rad, 0.0, 0.0), "XYZ").to_matrix().to_4x4()
    )
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=0.55)
    _merge_sub(bm, sub)


def add_floating_shard(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    rx: float,
    ry: float,
    rz: float,
    rot_xyz: tuple[float, float, float],
) -> None:
    """Manifold jagged crystalline basalt/kyber shard suspended in the Force updraft."""
    sub = bmesh.new()
    v_top = sub.verts.new(Vector((0.0, 0.0, +rz)))
    v_bot = sub.verts.new(Vector((0.0, 0.0, -rz * 0.82)))
    ring = []
    for i in range(5):
        a = (i / 5.0) * math.tau + 0.25
        jitter = 0.82 + 0.32 * ((i * 37) % 5) / 4.0
        z_off = (0.14 if i % 2 == 0 else -0.10) * rz
        ring.append(sub.verts.new(Vector((math.cos(a) * rx * jitter, math.sin(a) * ry * jitter, z_off))))
    for i in range(5):
        ni = (i + 1) % 5
        sub.faces.new([ring[i], ring[ni], v_top])
        sub.faces.new([ring[ni], ring[i], v_bot])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(rx, ry) * 0.14, segments=1, affect="EDGES")
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=1.4)
    _merge_sub(bm, sub)


def add_fissure_tear(
    bm: bmesh.types.BMesh,
    z_bot: float,
    z_top: float,
    rx_max: float,
    ry_max: float,
    twist_rad: float = 0.85,
    n_z: int = 18,
    n_seg: int = 16,
    jagged: float = 0.16,
) -> None:
    """Sculpted vertical twisting spatial Force fissure spindle (tapering to sharp dimensional tips)."""
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings: list[list[bmesh.types.BMVert]] = []

    for iz in range(1, n_z):
        t = iz / n_z
        z = z_bot + t * (z_top - z_bot)
        # Asymmetric teardrop-fissure vertical envelope (fullest at t=0.48, razor-sharp top & bottom!)
        env = (math.sin(t * math.pi) ** 0.78) * (0.90 + 0.18 * math.sin(t * math.tau * 1.5))
        tw = (t - 0.5) * twist_rad
        # Slight sinuous S-bend along the tear so it reads as an organic unstable Force fracture!
        ox = 0.045 * math.sin(t * math.tau)
        oy = 0.032 * math.cos(t * math.tau * 0.8)
        ring = []
        for i in range(n_seg):
            a = (i / n_seg) * math.tau
            # Star-like serrated fissure ribs around circumference
            serr = 1.0 + jagged * math.cos(a * 4.0 + t * 5.0)
            lx = math.cos(a) * rx_max * env * serr
            ly = math.sin(a) * ry_max * env * serr
            wx = ox + lx * math.cos(tw) - ly * math.sin(tw)
            wy = oy + lx * math.sin(tw) + ly * math.cos(tw)
            ring.append(sub.verts.new(Vector((wx, wy, z))))
        rings.append(ring)

    v_bot = sub.verts.new(Vector((0.0, 0.0, z_bot)))
    v_top = sub.verts.new(Vector((0.0, 0.0, z_top)))

    for k in range(len(rings) - 1):
        v0 = (k + 1) / n_z
        v1 = (k + 2) / n_z
        for i in range(n_seg):
            ni = (i + 1) % n_seg
            f = sub.faces.new([rings[k][i], rings[k][ni], rings[k + 1][ni], rings[k + 1][i]])
            u0, u1 = i / n_seg, (i + 1) / n_seg
            for loop, uv in zip(f.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                loop[uv_layer].uv = uv

    for i in range(n_seg):
        ni = (i + 1) % n_seg
        u0, u1 = i / n_seg, (i + 1) / n_seg
        fb = sub.faces.new([rings[0][ni], rings[0][i], v_bot])
        for loop, uv in zip(fb.loops, [(u1, 1.0 / n_z), (u0, 1.0 / n_z), ((u0 + u1) * 0.5, 0.0)]):
            loop[uv_layer].uv = uv
        ft = sub.faces.new([rings[-1][i], rings[-1][ni], v_top])
        for loop, uv in zip(ft.loops, [(u0, (n_z - 1) / n_z), (u1, (n_z - 1) / n_z), ((u0 + u1) * 0.5, 1.0)]):
            loop[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    _merge_sub(bm, sub)


def add_broken_ritual_arc(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    radius: float,
    thick_r: float,
    thick_z: float,
    ang_start: float,
    ang_end: float,
    segs: int,
    rot_xyz: tuple[float, float, float],
) -> None:
    """Manifold beveled fractured Sith ritual ring segment (chamfered octagonal cross-section)."""
    sub = bmesh.new()
    hr, hz = thick_r * 0.5, thick_z * 0.5
    c = min(hr, hz) * 0.35
    prof = [
        (-hr + c, -hz), (hr - c, -hz), (hr, -hz + c), (hr, hz - c),
        (hr - c, hz), (-hr + c, hz), (-hr, hz - c), (-hr, -hz + c),
    ]
    rings = []
    for k in range(segs + 1):
        t = k / segs
        a = ang_start + t * (ang_end - ang_start)
        # Taper slightly at fractured ends
        end_taper = 0.72 + 0.28 * math.sin(t * math.pi) ** 0.35
        ca, sa = math.cos(a), math.sin(a)
        ring = []
        for pr, pz in prof:
            rr = radius + pr * end_taper
            ring.append(sub.verts.new(Vector((rr * ca, rr * sa, pz * end_taper))))
        rings.append(ring)

    n = len(prof)
    sub.faces.new(list(reversed(rings[0])))
    sub.faces.new(rings[-1])
    for k in range(segs):
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([rings[k][i], rings[k][ni], rings[k + 1][ni], rings[k + 1][i]])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=0.9)
    _merge_sub(bm, sub)


# ---------------------------------------------------------------------------
# Build Complete pr_dist_rift.glb
# ---------------------------------------------------------------------------

def build_dist_rift(c: StarWarsMaterialCache, tmp_dir: Path) -> list[bpy.types.Object]:
    rift_mats = make_rift_materials(tmp_dir)
    bm_ob, bm_br, bm_rune, bm_core, bm_veil = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # 1. Stepped Ancient Dxun Sith Tomb Octagonal Basalt Dais (Z=0.0..0.44)
    add_octa_prism(bm_ob, (0.0, 0.0, 0.08), (1.88, 1.88), 0.16, chamfer=0.58, bevel=0.018, top_scale=0.95, uv_scale=0.45)
    add_octa_prism(bm_ob, (0.0, 0.0, 0.22), (1.56, 1.56), 0.14, chamfer=0.58, bevel=0.016, top_scale=0.93, uv_scale=0.48)
    # Hollow recessed central dark-energy crucible altar well (Z=0.28..0.43)
    add_hollow_octa(
        bm_ob, None, (0.0, 0.0, 0.355), (1.16, 1.16), 0.15,
        chamfer=0.58, wall=0.16, floor_thick=0.05, bevel=0.014, uv_scale=0.55,
    )
    # Tarnished Sith bronze geometric altar rings & glowing radial dark-side fissure channels
    add_torus_ring(bm_br, (0.0, 0.0, 0.165), 0.84, 0.020, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.425), 0.50, 0.022, major_segs=32, minor_segs=8)
    add_torus_ring(bm_rune, (0.0, 0.0, 0.355), 0.38, 0.016, major_segs=28, minor_segs=8)
    for k in range(8):
        ang = k * math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(
            bm_rune, (ca * 0.67, sa * 0.67, 0.292), (0.34, 0.024, 0.016),
            bevel=0.003, segs=1, rot_xyz=(0.0, 0.0, ang),
        )
        # Carved basalt wedge steps framing the outer plinth
        add_tapered_box(
            bm_ob, (ca * 0.86, sa * 0.86, 0.14), (0.24, 0.18), (0.16, 0.12), 0.22,
            bevel=0.010, rot_xyz=(0.0, 0.0, ang),
        )

    # 2. Five Asymmetric Jagged Canted Sith Monolith Shards Ringing the Rift (Z=0.20..2.62, ceiling-safe!)
    #    Zero boxy symmetry — reads as an ancient Sith waystone shattered by dark-side energy!
    monolith_specs = [
        # (angle_deg, radius, wx, wy, height, slant_dz, lean_in_rad, hover_cap_h)
        (18.0,  0.72, 0.26, 0.30, 1.78,  0.12,  0.14, 0.30),
        (92.0,  0.74, 0.28, 0.32, 1.98, -0.14,  0.11, 0.26),
        (162.0, 0.70, 0.24, 0.28, 1.56,  0.11,  0.16, 0.34),
        (234.0, 0.74, 0.28, 0.34, 1.88, -0.12,  0.12, 0.28),
        (306.0, 0.71, 0.25, 0.29, 1.66,  0.13,  0.15, 0.32),
    ]
    for idx, (ang_d, rad, wx, wy, h_m, slant, lean, cap_h) in enumerate(monolith_specs):
        ang = math.radians(ang_d)
        ca, sa = math.cos(ang), math.sin(ang)
        bx, by = ca * rad, sa * rad
        # Yaw aligns local +Y radially outward; positive Rx lean tilts local +Z inward toward -Y (center)!
        yaw = ang - math.pi * 0.5
        add_jagged_monolith(
            bm_ob, (bx, by, 0.20), wx, wy, h_m, slant_top_dz=slant,
            lean_rad=lean, yaw_rad=yaw, taper=0.52, bevel=0.014,
        )
        # Tarnished Sith bronze binding collars around lower & mid monolith shaft
        for frac, scale in [(0.26, 0.88), (0.62, 0.70)]:
            cz = 0.20 + h_m * frac
            inward = math.sin(lean) * h_m * frac
            cx, cy = ca * (rad - inward), sa * (rad - inward)
            add_beveled_box(
                bm_br, (cx, cy, cz), (wx * scale * 1.08, wy * scale * 1.06, 0.055),
                bevel=0.006, rot_xyz=(lean, 0.0, yaw),
            )
        # Inward-facing glowing crimson Sith fissure rune slit etched into the monolith face
        rz_mid = 0.20 + h_m * 0.46
        r_in = rad - math.sin(lean) * (h_m * 0.46) - wy * 0.34
        add_beveled_box(
            bm_rune, (ca * r_in, sa * r_in, rz_mid), (0.036, 0.024, h_m * 0.54),
            bevel=0.003, segs=1, rot_xyz=(lean, 0.0, yaw),
        )
        # Telekinetically hovering fractured monolith cap-shard floating cleanly above the broken spire!
        top_r = rad - math.sin(lean) * (h_m + 0.22)
        top_z = 0.20 + h_m + 0.26 + (idx % 2) * 0.08
        add_floating_shard(
            bm_ob, (ca * top_r, sa * top_r, top_z),
            rx=wx * 0.34, ry=wy * 0.34, rz=cap_h * 0.55,
            rot_xyz=(lean * 1.3 + 0.15, (idx - 2) * 0.14, yaw),
        )

    # 3. Pulsing Vertical Crimson-Violet Force Energy Fissure Core & Swirling Veil (`Z=0.40..2.28`)
    #    Sharp twisted dimensional tear — ZERO solid crystal octahedron silhouette!
    add_fissure_tear(
        bm_core, z_bot=0.48, z_top=2.14,
        rx_max=0.22, ry_max=0.11, twist_rad=1.05, n_z=20, n_seg=16, jagged=0.22,
    )
    # Crossed secondary energy tear blade at 78 deg so fissure reads powerfully from EVERY 360-deg camera angle!
    add_fissure_tear(
        bm_core, z_bot=0.60, z_top=2.04,
        rx_max=0.10, ry_max=0.20, twist_rad=-0.95, n_z=16, n_seg=14, jagged=0.20,
    )
    # Translucent outer dark-side energy veil sheathing the tear (`BLEND`, smoothly feathered alpha!)
    add_fissure_tear(
        bm_veil, z_bot=0.38, z_top=2.28,
        rx_max=0.40, ry_max=0.32, twist_rad=1.55, n_z=20, n_seg=20, jagged=0.14,
    )
    # Lower glowing energy crucible pool inside the hollow basalt well
    add_octa_prism(bm_core, (0.0, 0.0, 0.355), (0.64, 0.64), 0.032, chamfer=0.58, bevel=0.004)

    # 4. Counter-Tilted Shattered Sith Bronze Ritual Containment Arcs & Orbiting Splinters
    add_broken_ritual_arc(
        bm_br, (0.0, 0.0, 1.38), radius=0.52, thick_r=0.044, thick_z=0.056,
        ang_start=0.25, ang_end=2.55, segs=18, rot_xyz=(0.46, -0.22, 0.35),
    )
    add_broken_ritual_arc(
        bm_br, (0.0, 0.0, 1.38), radius=0.52, thick_r=0.044, thick_z=0.056,
        ang_start=3.35, ang_end=5.70, segs=18, rot_xyz=(0.46, -0.22, 0.35),
    )
    add_broken_ritual_arc(
        bm_ob, (0.0, 0.0, 1.44), radius=0.60, thick_r=0.055, thick_z=0.072,
        ang_start=0.90, ang_end=3.40, segs=18, rot_xyz=(-0.42, 0.30, -0.50),
    )
    add_broken_ritual_arc(
        bm_ob, (0.0, 0.0, 1.44), radius=0.60, thick_r=0.055, thick_z=0.072,
        ang_start=4.05, ang_end=6.05, segs=16, rot_xyz=(-0.42, 0.30, -0.50),
    )
    # 8 small orbiting jagged dark-stone & glowing crimson splinters suspended around the rift
    for i in range(8):
        a = i * (math.tau / 8.0) + 0.35
        r_orb = 0.44 + (i % 3) * 0.085
        z_orb = 0.78 + (i * 0.21) % 1.38
        target = bm_rune if (i % 3 == 0) else bm_ob
        add_floating_shard(
            target, (math.cos(a) * r_orb, math.sin(a) * r_orb, z_orb),
            rx=0.042 + (i % 2) * 0.018,
            ry=0.036 + (i % 3) * 0.010,
            rz=0.11 + (i % 3) * 0.035,
            rot_xyz=(0.35 * math.sin(a), 0.35 * math.cos(a), a),
        )

    return [
        make_mesh_obj("rift_basalt", bm_ob, c.get("sith_obsidian"), smooth=False),
        make_mesh_obj("rift_bronze", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("rift_runes", bm_rune, rift_mats["rune"], smooth=False),
        make_mesh_obj("rift_core", bm_core, rift_mats["core"], smooth=True),
        make_mesh_obj("rift_veil", bm_veil, rift_mats["veil"], smooth=True),
    ]


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build High-Craft Dxun Sith Tomb Force Rift (pr_dist_rift.glb)")
    ap.add_argument("--pack-dir", type=Path, default=Path(__file__).resolve().parents[2] / "pack")
    args = ap.parse_args(argv)

    out_glb = args.pack_dir.resolve() / "models" / "pr_dist_rift.glb"
    with tempfile.TemporaryDirectory(prefix="pr_dist_rift_") as td:
        tmp_dir = Path(td)
        clear_scene()
        cache = StarWarsMaterialCache(tmp_dir)
        cache.reset_for_scene()
        objs = [o for o in build_dist_rift(cache, tmp_dir) if o is not None]
        bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=0.0)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        kb = out_glb.stat().st_size / 1024.0
        print(
            f"  wrote {out_glb.name:28s} ({kb:6.1f} KB) | "
            f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
            f"min=({bmin[0]:+6.2f},{bmin[1]:+6.2f},{bmin[2]:+6.2f}) "
            f"max=({bmax[0]:+6.2f},{bmax[1]:+6.2f},{bmax[2]:+6.2f})"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
