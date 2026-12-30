#!/usr/bin/env python3
"""
Project Redemption — Pack 3: Medical, Living, Cantina & Ancient Sith Tomb Props (`pr_env_*.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room 3951 BBY Star Wars PBR, `extras.odyssey_z_up = true`)

11 High-Impact Props:
 22. pr_env_med_canister.glb   (plc_medcan)                      1.12 x 1.12 x 1.56 m
 23. pr_env_lab_bench.glb      (plc_medbench)                    1.82 x 1.06 x 0.77 m
 24. pr_env_bench.glb          (plc_bench)                       0.50 x 1.38 x 1.00 m, faces -X
 25. pr_env_bed_cot.glb        (plc_bed1)                        2.86 x 1.12 x 0.73 m, head +X
 26. pr_env_gen_table.glb      (plc_gentable)                    3.96 x 1.88 x 0.70 m, flush top
 27. pr_env_sith_monument.glb  (plc_sithmn2, plc_sithmn5)        1.12 x 1.12 x 2.84 m (Malachor V)
 28. pr_env_sith_obelisk.glb   (plc_sithmn)                      1.22 x 1.22 x 5.93 m (Malachor V)
 29. pr_env_tomb_urn.glb       (plc_cjar)                        0.50 x 0.50 x 0.75 m (Korriban / Dxun)
 30. pr_env_sith_casket.glb    (plc_sithcst)                     1.08 x 1.54 x 0.78 m (Dxun Sith Tomb)
 31. pr_env_tomb_amphora.glb   (plc_potwh1)                      0.96 x 0.96 x 1.24 m (Nar / Dxun / Kor)
 32. pr_env_cantina_mug.glb    (plc_beer)                        0.11 x 0.10 x 0.12 m, min_z=-0.05!
"""

from __future__ import annotations

import math
import sys
from pathlib import Path

import bmesh
import bpy

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    StarWarsMaterialCache,
    add_beveled_box,
    add_cushion_box,
    add_cylinder,
    add_hollow_prism,
    add_lathe,
    add_octa_prism,
    add_swept_polyline,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    make_hinged_lid_obj,
    make_mesh_obj,
    rect_pts_2d,
)


# ---------------------------------------------------------------------------
# 22. pr_env_med_canister.glb — Pressurized Medical Kolto / Gas Supply Canister
#     Vanilla plc_medcan: X=[-0.53,0.61], Y=[-0.55,0.59], Z=[0,1.56] (101per, 304nar)
# ---------------------------------------------------------------------------

def build_env_med_canister(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_sb, bm_ds, bm_dk, bm_br, bm_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy 4-legged containment frame & protective roll-cage matching vanilla Sheet 2 row 8
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_dk, (ca * 0.50, sa * 0.50, 0.76), (0.085, 0.085, 1.50), bevel=0.012, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_ds, (ca * 0.50, sa * 0.50, 0.035), (0.14, 0.14, 0.07), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
    # Horizontal tubular guard rings connecting the 4 stanchions
    for rz in (0.18, 0.78, 1.38):
        add_torus_ring(bm_dk, (0.0, 0.0, rz), 0.495, 0.024, major_segs=28, minor_segs=8)

    # 32-segment lathe-turned domed medical pressure cylinder inside cage (Z=0.14..1.52)
    tank_prof = [
        (0.16, 0.14), (0.32, 0.18), (0.41, 0.27), (0.43, 0.36),
        (0.43, 1.18), (0.41, 1.29), (0.33, 1.39), (0.20, 1.46), (0.14, 1.50),
    ]
    add_lathe(bm_sb, tank_prof, segs=32)
    for rz in (0.44, 1.12):
        add_torus_ring(bm_ds, (0.0, 0.0, rz), 0.436, 0.016, major_segs=32, minor_segs=8)

    # Top brass pressure valve assembly & vertical clinical sight-glass level strip
    add_cylinder(bm_br, (0.0, 0.0, 1.51), 0.11, 0.09, 0.09, segs=18)
    add_torus_ring(bm_br, (0.0, 0.0, 1.545), 0.14, 0.014, major_segs=18, minor_segs=6)
    add_beveled_box(bm_dk, (0.0, -0.44, 0.78), (0.14, 0.04, 0.52), bevel=0.008)
    add_beveled_box(bm_cy, (0.0, -0.456, 0.78), (0.055, 0.016, 0.42), bevel=0.003, segs=1)
    # Lateral regulator manifold & gauge
    add_cylinder(bm_br, (0.44, 0.0, 0.96), 0.055, 0.055, 0.08, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    return [
        make_mesh_obj("mcan_sb", bm_sb, c.get("republic_slate"), smooth=True),
        make_mesh_obj("mcan_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("mcan_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("mcan_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("mcan_cy", bm_cy, c.get("led_cyan")),
    ]


# ---------------------------------------------------------------------------
# 23. pr_env_lab_bench.glb — Old Republic Medical / Lab Examination Table
#     Vanilla plc_medbench: X=[-0.92,0.92], Y=[-0.55,0.54], Z=[0,0.77]
# ---------------------------------------------------------------------------

def build_env_lab_bench(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_lth, bm_br, bm_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Twin angled A-frame durasteel end pedestals (matching exact vanilla Sheet 2 row 10!)
    for sx in (-0.76, 0.76):
        add_tapered_box(bm_dk, (sx, 0.0, 0.34), (0.16, 0.96), (0.16, 0.56), 0.66, bevel=0.016)
        add_beveled_box(bm_ds, (sx, 0.0, 0.04), (0.22, 1.02, 0.08), bevel=0.010)
    # Central horizontal spine & lower clinical tray
    add_beveled_box(bm_dk, (0.0, 0.0, 0.24), (1.42, 0.34, 0.08), bevel=0.010)
    add_cylinder(bm_br, (0.0, 0.0, 0.48), 0.032, 0.032, 1.44, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # Heavy beveled medical table surface (Z=0.66..0.77) + flat holding-edge padded tray + side rails
    add_beveled_box(bm_ds, (0.0, 0.0, 0.705), (1.82, 0.98, 0.085), bevel=0.016)
    add_cushion_box(bm_lth, (0.0, 0.0, 0.752), (1.64, 0.80, 0.036), bevel=0.010, segs=3)
    for sy in (-0.52, 0.52):
        add_cylinder(bm_ds, (0.0, sy, 0.71), 0.014, 0.014, 1.66, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        for bx in (-0.68, 0.0, 0.68):
            add_beveled_box(bm_dk, (bx, sy * 0.94, 0.71), (0.035, 0.06, 0.035), bevel=0.004)
    add_beveled_box(bm_cy, (0.0, -0.494, 0.705), (0.36, 0.010, 0.016), bevel=0.002, segs=1)

    return [
        make_mesh_obj("lben_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("lben_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("lben_lth", bm_lth, c.get("dark_leather"), smooth=True),
        make_mesh_obj("lben_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("lben_cy", bm_cy, c.get("led_cyan")),
    ]


# ---------------------------------------------------------------------------
# 24. pr_env_bench.glb — Old Republic Station & Enclave Seating Bench
#     Vanilla plc_bench: X=[-0.24,0.27], Y=[-0.69,0.69], Z=[0,1.00], faces -X (backrest at +X)
# ---------------------------------------------------------------------------

def build_env_bench(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_lth, bm_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy architectural end armrest piers at Y=-0.63 and Y=+0.63 (exact vanilla Sheet 2 row 11!)
    for sy in (-0.63, 0.63):
        add_beveled_box(bm_dk, (0.01, sy, 0.28), (0.48, 0.11, 0.56), bevel=0.014)
        add_beveled_box(bm_ds, (0.01, sy, 0.565), (0.50, 0.125, 0.045), bevel=0.010)
        add_beveled_box(bm_br, (0.01, sy + (0.058 if sy > 0 else -0.058), 0.34), (0.34, 0.016, 0.035), bevel=0.003)

    # Under-seat steel beam & dark synth-leather ribbed bench seat (Z=0.40..0.48, zero ballooning!)
    add_beveled_box(bm_dk, (0.01, 0.0, 0.39), (0.44, 1.18, 0.06), bevel=0.010)
    add_cushion_box(bm_lth, (-0.01, 0.0, 0.455), (0.44, 1.16, 0.075), bevel=0.018, segs=3)

    # Tall contoured brushed-steel & leather backrest along +X (X=+0.21, Z=0.52..1.00)
    for sy in (-0.42, 0.0, 0.42):
        add_beveled_box(bm_ds, (0.235, sy, 0.72), (0.042, 0.065, 0.52), bevel=0.008)
    add_beveled_box(bm_ds, (0.235, 0.0, 0.76), (0.045, 1.24, 0.46), bevel=0.012)
    add_cushion_box(bm_lth, (0.195, 0.0, 0.76), (0.065, 1.16, 0.40), bevel=0.016, segs=3)

    return [
        make_mesh_obj("bnch_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("bnch_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("bnch_lth", bm_lth, c.get("dark_leather"), smooth=True),
        make_mesh_obj("bnch_br", bm_br, c.get("aged_brass")),
    ]


# ---------------------------------------------------------------------------
# 25. pr_env_bed_cot.glb — Republic / Mandalorian Armored Field Bunk Cot
#     Vanilla plc_bed1: X=[-1.45,1.45], Y=[-0.57,0.57], Z=[0,0.73], headboard at +X
# ---------------------------------------------------------------------------

def build_env_bed_cot(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_lth, bm_ol, bm_br, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Armored floor-mounted durasteel bed chassis with under-bunk stowage bays (Z=0.0..0.38)
    add_tapered_box(bm_dk, (0.0, 0.0, 0.18), (2.76, 1.00), (2.84, 1.10), 0.36, bevel=0.018)
    # Side stowage drawer fronts along -Y and +Y
    for sy_s in (-1.0, 1.0):
        for dx in (-0.72, 0.0, 0.72):
            add_beveled_box(bm_ds, (dx, sy_s * 0.52, 0.18), (0.62, 0.03, 0.22), bevel=0.008)
            add_beveled_box(bm_br, (dx, sy_s * 0.538, 0.22), (0.16, 0.014, 0.022), bevel=0.003)
    # Protective beveled side rim rails
    add_beveled_box(bm_ds, (0.0, 0.0, 0.38), (2.86, 1.12, 0.06), bevel=0.012)

    # Quilted dark synth-leather mattress (Z=0.40..0.52, coplanar holding loops -> zero ballooning!)
    add_cushion_box(bm_lth, (-0.06, 0.0, 0.46), (2.60, 0.98, 0.12), bevel=0.024, segs=3)
    # Folded Republic olive-drab military field blanket across foot end (-X)
    add_beveled_box(bm_ol, (-0.82, 0.0, 0.515), (1.02, 1.02, 0.075), bevel=0.022, segs=3)
    # Sculpted contoured headrest pillow & angled headboard console at +X (exact vanilla Mesh10!)
    add_cushion_box(bm_lth, (0.98, 0.0, 0.545), (0.36, 0.78, 0.11), bevel=0.028, segs=3, rot_xyz=(0.0, -0.18, 0.0))
    add_tapered_box(bm_ds, (1.32, 0.0, 0.54), (0.24, 1.12), (0.16, 1.04), 0.38, bevel=0.016)
    add_beveled_box(bm_dk, (1.22, 0.0, 0.64), (0.04, 0.76, 0.09), bevel=0.008)
    # Subtle warm amber reading strip inset into headboard
    add_beveled_box(bm_am, (1.20, 0.0, 0.65), (0.014, 0.42, 0.022), bevel=0.003, segs=1)

    return [
        make_mesh_obj("bed1_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("bed1_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("bed1_lth", bm_lth, c.get("dark_leather"), smooth=True),
        make_mesh_obj("bed1_ol", bm_ol, c.get("republic_olive"), smooth=False),
        make_mesh_obj("bed1_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("bed1_am", bm_am, c.get("led_amber")),
    ]


# ---------------------------------------------------------------------------
# 26. pr_env_gen_table.glb — Grand Old Republic Stadium Conference / Mess Table
#     Vanilla plc_gentable: X=[-1.99,2.01], Y=[-0.95,0.95], Z=[0,0.70], flush top
# ---------------------------------------------------------------------------

def build_env_gen_table(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Twin sculpted chamfered floor pedestals (X=-1.04 and X=+1.04) linked by recessed central girder
    for sx in (-1.04, 1.04):
        add_octa_prism(bm_dk, (sx, 0.0, 0.045), (0.64, 0.96), 0.09, chamfer=0.40, bevel=0.012)
        add_tapered_box(bm_ds, (sx, 0.0, 0.34), (0.42, 0.68), (0.52, 0.80), 0.54, bevel=0.018)
        add_beveled_box(bm_br, (sx, 0.0, 0.32), (0.46, 0.72, 0.036), bevel=0.006)
    add_beveled_box(bm_dk, (0.0, 0.0, 0.36), (1.84, 0.24, 0.14), bevel=0.012)

    # Single unified manifold stadium tabletop (ZERO overlapping coplanar caps!)
    from mathutils import Vector
    sub = bmesh.new()
    n_arc = 16
    half_len = 1.04
    rad = 0.94
    ring_2d = []
    # Right semicircle (+X, angles -pi/2 .. +pi/2)
    for i in range(n_arc + 1):
        a = -math.pi * 0.5 + (i / n_arc) * math.pi
        ring_2d.append((half_len + rad * math.cos(a), rad * math.sin(a)))
    # Left semicircle (-X, angles +pi/2 .. 3*pi/2)
    for i in range(n_arc + 1):
        a = math.pi * 0.5 + (i / n_arc) * math.pi
        ring_2d.append((-half_len + rad * math.cos(a), rad * math.sin(a)))

    # 3 vertical rings for sleek chamfered under-lip & flat tabletop (Z=0.615..0.696)
    tiers = [(0.91, 0.615), (1.00, 0.642), (1.00, 0.684), (0.985, 0.696)]
    v_rings = []
    for sc, zt in tiers:
        v_rings.append([sub.verts.new(Vector((px * sc, py * sc, zt))) for px, py in ring_2d])
    n_pts = len(ring_2d)
    for k in range(len(v_rings) - 1):
        for i in range(n_pts):
            ni = (i + 1) % n_pts
            sub.faces.new([v_rings[k][i], v_rings[k][ni], v_rings[k + 1][ni], v_rings[k + 1][i]])
    sub.faces.new(list(reversed(v_rings[0])))
    sub.faces.new(v_rings[-1])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    from build_env_pbr_lib import auto_box_uv, _merge_sub
    auto_box_uv(sub, scale=0.45)
    _merge_sub(bm_ds, sub)

    # Proud (+3mm) dark slate & tarnished-brass center briefing inlay strip (ZERO Z-fighting!)
    add_beveled_box(bm_br, (0.0, 0.0, 0.6975), (2.28, 0.42, 0.005), bevel=0.001, segs=1)
    add_beveled_box(bm_dk, (0.0, 0.0, 0.6995), (2.20, 0.35, 0.004), bevel=0.001, segs=1)

    return [
        make_mesh_obj("gtbl_ds", bm_ds, c.get("durasteel"), smooth=False),
        make_mesh_obj("gtbl_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("gtbl_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("gtbl_rb", bm_rb, c.get("rubber_trim")),
    ]


# ---------------------------------------------------------------------------
# 27. pr_env_sith_monument.glb — Malachor V Trayus Stepped Obsidian Sith Pylon
#     Vanilla plc_sithmn2 / plc_sithmn5: X=[-0.56,0.56], Y=[-0.58,0.57], Z=[0,2.84]
# ---------------------------------------------------------------------------

def build_env_sith_monument(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ob, bm_br, bm_gl = bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy tiered Sith ziggurat stone plinth (Z=0.0..0.44)
    add_tapered_box(bm_ob, (0.0, 0.0, 0.11), (1.12, 1.12), (1.04, 1.04), 0.22, bevel=0.016, uv_scale=0.55)
    add_tapered_box(bm_ob, (0.0, 0.0, 0.31), (0.98, 0.98), (0.86, 0.86), 0.18, bevel=0.014, uv_scale=0.55)
    add_beveled_box(bm_br, (0.0, 0.0, 0.225), (1.05, 1.05, 0.032), bevel=0.006)

    # Steeply tapered monolithic dark basalt shaft (Z=0.40..2.26)
    add_tapered_box(bm_ob, (0.0, 0.0, 1.33), (0.80, 0.80), (0.50, 0.50), 1.86, bevel=0.016, uv_scale=0.48)
    # 4 angular sculpted corner blade-buttresses framing the monolith
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_tapered_box(
            bm_ob, (ca * 0.44, sa * 0.44, 1.16),
            (0.18, 0.20), (0.09, 0.11), 1.66,
            bevel=0.010, rot_xyz=(0.0, 0.0, ang),
        )
    # Recessed bronze Sith geometric frieze collars + faint glowing inscription fissures on all 4 faces
    for cz, cw in [(0.82, 0.74), (1.68, 0.60), (2.22, 0.52)]:
        add_beveled_box(bm_br, (0.0, 0.0, cz), (cw, cw, 0.042), bevel=0.006)
    for k in range(4):
        ang = k * math.pi * 0.5
        ca, sa = math.cos(ang), math.sin(ang)
        # Slanted vertical ember glyph channel hugging the tapered face
        add_beveled_box(bm_gl, (ca * 0.34, sa * 0.34, 1.24), (0.018, 0.048, 0.76), bevel=0.003, segs=1, rot_xyz=(0.0, 0.0, ang))

    # Layered terraced ceremonial Sith crown fin-plates (matching exact vanilla Sheet 3 row 2, Z=2.26..2.84!)
    for idx, (cz, w_xy) in enumerate([(2.34, 0.56), (2.49, 0.50), (2.64, 0.42), (2.77, 0.30)]):
        add_tapered_box(bm_ob, (0.0, 0.0, cz), (w_xy, w_xy), (w_xy * 0.88, w_xy * 0.88), 0.11, bevel=0.010)
        if idx < 3:
            add_beveled_box(bm_br, (0.0, 0.0, cz + 0.068), (w_xy * 0.76, w_xy * 0.76, 0.022), bevel=0.004)

    return [
        make_mesh_obj("smon_ob", bm_ob, c.get("sith_obsidian")),
        make_mesh_obj("smon_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("smon_gl", bm_gl, c.get("sith_rune_glow")),
    ]


# ---------------------------------------------------------------------------
# 28. pr_env_sith_obelisk.glb — Towering 6m Ancient Malachor V Sith Obelisk
#     Vanilla plc_sithmn: X=[-0.61,0.61], Y=[-0.62,0.60], Z=[0,5.93] (18 instances!)
# ---------------------------------------------------------------------------

def build_env_sith_obelisk(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ob, bm_br, bm_gl = bmesh.new(), bmesh.new(), bmesh.new()

    # Monumental stepped dark-basalt pedestal base (Z=0.0..0.78)
    add_tapered_box(bm_ob, (0.0, 0.0, 0.18), (1.22, 1.22), (1.12, 1.12), 0.36, bevel=0.020, uv_scale=0.45)
    add_tapered_box(bm_ob, (0.0, 0.0, 0.54), (1.04, 1.04), (0.86, 0.86), 0.38, bevel=0.018, uv_scale=0.45)
    add_beveled_box(bm_br, (0.0, 0.0, 0.37), (1.10, 1.10, 0.045), bevel=0.008)

    # Soaring tapered monolithic Sith obsidian spire shaft (Z=0.72..4.95)
    add_tapered_box(bm_ob, (0.0, 0.0, 2.84), (0.82, 0.82), (0.48, 0.48), 4.24, bevel=0.020, uv_scale=0.36)
    # 4 corner sentinel buttress ribs + tarnished bronze geometric ring collars
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_tapered_box(
            bm_ob, (ca * 0.44, sa * 0.44, 2.15),
            (0.20, 0.22), (0.08, 0.10), 2.95,
            bevel=0.012, rot_xyz=(0.0, 0.0, ang),
        )
    for cz, cw in [(1.55, 0.78), (2.75, 0.68), (3.95, 0.58), (4.88, 0.52)]:
        add_beveled_box(bm_br, (0.0, 0.0, cz), (cw, cw, 0.055), bevel=0.008)

    # Restrained ancient glowing Sith inscription fissures vertically along all 4 faces
    for k in range(4):
        ang = k * math.pi * 0.5
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_gl, (ca * 0.33, sa * 0.33, 2.75), (0.018, 0.052, 2.15), bevel=0.003, segs=1, rot_xyz=(0.0, 0.0, ang))

    # Stepped collar + sharp monolithic pyramidal capstone (Z=4.95..5.93)
    add_tapered_box(bm_ob, (0.0, 0.0, 5.04), (0.56, 0.56), (0.48, 0.48), 0.18, bevel=0.012)
    add_tapered_box(bm_ob, (0.0, 0.0, 5.52), (0.48, 0.48), (0.04, 0.04), 0.80, bevel=0.006)
    add_tapered_box(bm_br, (0.0, 0.0, 5.14), (0.52, 0.52), (0.46, 0.46), 0.05, bevel=0.006)

    return [
        make_mesh_obj("sobl_ob", bm_ob, c.get("sith_obsidian")),
        make_mesh_obj("sobl_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("sobl_gl", bm_gl, c.get("sith_rune_glow")),
    ]


# ---------------------------------------------------------------------------
# 29. pr_env_tomb_urn.glb — Ancient Korriban / Dxun Ceremonial Funerary Urn
#     Vanilla plc_cjar: X=[-0.24,0.25], Y=[-0.25,0.24], Z=[0,0.75] (Korriban / Dxun)
# ---------------------------------------------------------------------------

def build_env_tomb_urn(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_st, bm_br, bm_ob = bmesh.new(), bmesh.new(), bmesh.new()

    # Smooth 32-segment lathe-turned graceful ovoid funerary stoneware urn (Z=0.0..0.75)
    urn_prof = [
        (0.145, 0.00), (0.160, 0.03), (0.145, 0.06), (0.195, 0.16),
        (0.240, 0.30), (0.248, 0.42), (0.228, 0.54), (0.178, 0.63),
        (0.132, 0.68), (0.152, 0.72), (0.145, 0.75), (0.105, 0.75), (0.100, 0.69),
    ]
    add_lathe(bm_st, urn_prof, segs=32, cap_top=True)
    # Ancient weathered bronze ceremonial banding collars & twin shoulder lug bosses
    add_torus_ring(bm_br, (0.0, 0.0, 0.53), 0.232, 0.012, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.24), 0.226, 0.010, major_segs=32, minor_segs=8)
    add_torus_ring(bm_ob, (0.0, 0.0, 0.045), 0.156, 0.012, major_segs=28, minor_segs=6)
    for sign in (-1.0, 1.0):
        add_beveled_box(bm_br, (sign * 0.228, 0.0, 0.54), (0.042, 0.068, 0.088), bevel=0.010)

    return [
        make_mesh_obj("urn_st", bm_st, c.get("tomb_stoneware"), smooth=True),
        make_mesh_obj("urn_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("urn_ob", bm_ob, c.get("sith_obsidian"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 30. pr_env_sith_casket.glb — Ancient Carved Basalt Sith Sarcophagus (Hinged pr_lid!)
#     Vanilla plc_sithcst: X=[-0.54,0.54], Y=[-0.81,0.75], Z=[0,0.78], taller head at +Y
# ---------------------------------------------------------------------------

def build_env_sith_casket(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ob, bm_br, bm_gl = bmesh.new(), bmesh.new(), bmesh.new()
    lid_ob, lid_br = bmesh.new(), bmesh.new()

    # === BODY (Hollow Carved Basalt Sarcophagus Reliquary Chamber) ===
    add_tapered_box(bm_ob, (0.0, -0.02, 0.07), (1.08, 1.54), (1.02, 1.48), 0.14, bevel=0.016, uv_scale=0.6)
    # Hollow tapered dark-basalt sarcophagus basin (Z=0.14..0.535) with recessed stone chamber!
    add_hollow_prism(
        bm_ob, None, (0.0, -0.02, 0.3375),
        rect_pts_2d(0.98, 1.44), rect_pts_2d(0.92, 1.38), rect_pts_2d(0.72, 1.18),
        height=0.395, floor_thick=0.085, bevel=0.014, uv_scale=0.6,
    )
    # 4 corner angular stone pilasters & recessed bronze funerary rim inlay
    for sx in (-0.46, 0.46):
        for sy in (-0.68, 0.64):
            add_beveled_box(bm_ob, (sx, sy, 0.335), (0.12, 0.12, 0.40), bevel=0.012)
    # Faint restrained molten-amber ember glow ring proud (+3mm) on stone lip (zero coplanar Z-fighting!)
    add_hollow_prism(
        bm_gl, None, (0.0, -0.02, 0.539),
        rect_pts_2d(0.89, 1.35), rect_pts_2d(0.89, 1.35), rect_pts_2d(0.77, 1.23),
        height=0.007, bevel=0.001, open_bottom=True,
    )
    add_beveled_box(bm_br, (0.0, -0.02, 0.232), (0.56, 0.96, 0.016), bevel=0.004)

    # === ANIMATED LID (`pr_lid`, hinged at heavy +X stone edge X=+0.47, Z=0.538, swings +82 deg around +Y) ===
    add_tapered_box(
        lid_ob, (0.0, -0.02, 0.625),
        (0.98, 1.44), (0.76, 1.24), 0.21,
        bevel=0.018, rot_xyz=(0.075, 0.0, 0.0), uv_scale=0.6,
    )
    for sy in (-0.42, 0.0, 0.38):
        z_str = 0.635 + sy * 0.075
        add_beveled_box(lid_br, (0.0, sy, z_str), (0.96, 0.085, 0.195), bevel=0.010, rot_xyz=(0.075, 0.0, 0.0))
    add_octa_prism(lid_br, (0.0, 0.04, 0.745), (0.36, 0.44), 0.045, chamfer=0.42, bevel=0.008, rot_xyz=(0.075, 0.0, 0.0))

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ob, c.get("sith_obsidian"), False),
            (lid_br, c.get("aged_brass"), False),
        ],
        pivot=(0.47, -0.02, 0.538),
        hinge_axis=(0.0, 1.0, 0.0),
        open_deg=82.0,
    )

    return [
        make_mesh_obj("scst_ob", bm_ob, c.get("sith_obsidian")),
        make_mesh_obj("scst_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("scst_gl", bm_gl, c.get("sith_rune_glow")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 31. pr_env_tomb_amphora.glb — Monumental Ceremonial Stoneware Amphora
#     Vanilla plc_potwh1: X=[-0.48,0.48], Y=[-0.48,0.48], Z=[0,1.24] (Nar / Dxun / Korriban)
# ---------------------------------------------------------------------------

def build_env_tomb_amphora(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_st, bm_br, bm_ob = bmesh.new(), bmesh.new(), bmesh.new()

    # Smooth 32-segment lathe-turned broad-shouldered ceremonial amphora (exact Sheet 3 row 7!)
    amp_prof = [
        (0.28, 0.00), (0.32, 0.05), (0.29, 0.11), (0.41, 0.28),
        (0.47, 0.48), (0.46, 0.68), (0.40, 0.86), (0.34, 0.98),
        (0.36, 1.08), (0.44, 1.18), (0.43, 1.24), (0.35, 1.24), (0.31, 1.10),
    ]
    add_lathe(bm_st, amp_prof, segs=32, cap_top=True)
    # Sculpted bronze ceremonial bands & stone foot collar
    add_torus_ring(bm_ob, (0.0, 0.0, 0.08), 0.308, 0.022, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.72), 0.452, 0.018, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 1.00), 0.354, 0.016, major_segs=32, minor_segs=8)
    # Twin arched ceramic-and-bronze shoulder handles
    for sign in (-1.0, 1.0):
        h_pts = [
            (sign * 0.43, 0.0, 0.66),
            (sign * 0.48, 0.0, 0.82),
            (sign * 0.44, 0.0, 0.98),
            (sign * 0.35, 0.0, 1.02),
        ]
        add_swept_polyline(bm_br, h_pts, 0.048, 0.068, up_hint=(0.0, 1.0, 0.0))

    return [
        make_mesh_obj("amp_st", bm_st, c.get("tomb_stoneware"), smooth=True),
        make_mesh_obj("amp_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("amp_ob", bm_ob, c.get("sith_obsidian"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 32. pr_env_cantina_mug.glb — Corellian / Hutt-Space Cantina Tankard
#     Vanilla plc_beer: X=[-0.02,0.09], Y=[-0.05,0.05], Z=[-0.05,+0.07] (CRITICAL min_z=-0.05!)
# ---------------------------------------------------------------------------

def build_env_cantina_mug(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_br, bm_ale = bmesh.new(), bmesh.new(), bmesh.new()

    # Center cup around X=+0.02, Y=0.0, Z=[-0.050..+0.070] matching exact vanilla origin!
    cx = 0.020
    mug_prof = [
        (0.040, -0.050), (0.043, -0.040), (0.041, -0.010),
        (0.039, 0.035), (0.037, 0.065), (0.039, 0.070),
        (0.033, 0.070), (0.032, 0.052),
    ]
    add_lathe(bm_ds, mug_prof, segs=24, center=(cx, 0.0, 0.0), cap_top=True)
    # Tarnished brass base & upper rim bands
    add_torus_ring(bm_br, (cx, 0.0, -0.042), 0.043, 0.004, major_segs=24, minor_segs=6)
    add_torus_ring(bm_br, (cx, 0.0, 0.056), 0.0385, 0.0035, major_segs=24, minor_segs=6)
    # Angular Star Wars tankard handle protruding toward +X (to X=+0.088)
    handle_pts = [
        (cx + 0.036, 0.0, 0.048),
        (cx + 0.064, 0.0, 0.046),
        (cx + 0.067, 0.0, 0.006),
        (cx + 0.062, 0.0, -0.030),
        (cx + 0.038, 0.0, -0.034),
    ]
    add_swept_polyline(bm_br, handle_pts, 0.012, 0.014, up_hint=(0.0, 1.0, 0.0))
    # Glossy amber Corellian ale surface inside mug
    add_cylinder(bm_ale, (cx, 0.0, 0.052), 0.0325, 0.0325, 0.006, segs=20)

    return [
        make_mesh_obj("mug_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("mug_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("mug_ale", bm_ale, c.get("cantina_ale"), smooth=True),
    ]


PACK_3_BUILDERS = [
    ("pr_env_med_canister", build_env_med_canister, 0.0),
    ("pr_env_lab_bench", build_env_lab_bench, 0.0),
    ("pr_env_bench", build_env_bench, 0.0),
    ("pr_env_bed_cot", build_env_bed_cot, 0.0),
    ("pr_env_gen_table", build_env_gen_table, 0.0),
    ("pr_env_sith_monument", build_env_sith_monument, 0.0),
    ("pr_env_sith_obelisk", build_env_sith_obelisk, 0.0),
    ("pr_env_tomb_urn", build_env_tomb_urn, 0.0),
    ("pr_env_sith_casket", build_env_sith_casket, 0.0),
    ("pr_env_tomb_amphora", build_env_tomb_amphora, 0.0),
    ("pr_env_cantina_mug", build_env_cantina_mug, -0.05),
]
