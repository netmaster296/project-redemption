#!/usr/bin/env python3
"""
Build Expansion Phase C-2 Tier-3 Cook-Torrance PBR GLB Assets in headless Blender 4.5:
  1. pr_dist_rift.glb  - Force Disturbance Vision Rift & Ancient Sith Waystone Obelisk (~2.65 m tall)
  2. pr_emp_throne.glb - The Nathema Obsidian Void-Throne & Hunger Monolith (~3.95 m tall)

Each asset is grounded strictly at Z = 0.0, uses rich procedural PBR textures baked into
embedded PNGs (BaseColor, Metallic/Roughness, Normal, Emissive), and is rendered in a 3/4
Cycles studio beauty sheet for mandatory visual QA before live engine verification.
"""
import argparse
import math
import os
import sys
from pathlib import Path
import bpy
import bmesh
from mathutils import Matrix, Vector, Euler

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = str(REPO_ROOT / "pack" / "models")
QA_DIR = None


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for img in list(bpy.data.images):
        bpy.data.images.remove(img)
    for mat in list(bpy.data.materials):
        bpy.data.materials.remove(mat)


def make_pbr_image(name, size, fn):
    img = bpy.data.images.new(name, width=size, height=size, alpha=True)
    px = [0.0] * (size * size * 4)
    for y in range(size):
        v = y / float(size)
        for x in range(size):
            u = x / float(size)
            r, g, b, a = fn(u, v)
            idx = (y * size + x) * 4
            px[idx] = max(0.0, min(1.0, r))
            px[idx + 1] = max(0.0, min(1.0, g))
            px[idx + 2] = max(0.0, min(1.0, b))
            px[idx + 3] = max(0.0, min(1.0, a))
    img.pixels.foreach_set(px)
    img.pack()
    return img


def hash2(x, y):
    n = math.sin(x * 127.1 + y * 311.7) * 43758.5453123
    return n - math.floor(n)


def vnoise(u, v, freq=8.0):
    x, y = u * freq, v * freq
    ix, iy = math.floor(x), math.floor(y)
    fx, fy = x - ix, y - iy
    sx = fx * fx * (3.0 - 2.0 * fx)
    sy = fy * fy * (3.0 - 2.0 * fy)
    a = hash2(ix % freq, iy % freq)
    b = hash2((ix + 1) % freq, iy % freq)
    c = hash2(ix % freq, (iy + 1) % freq)
    d = hash2((ix + 1) % freq, (iy + 1) % freq)
    return (a * (1 - sx) + b * sx) * (1 - sy) + (c * (1 - sx) + d * sx) * sy


def fbm(u, v, freq=6.0):
    return 0.55 * vnoise(u, v, freq) + 0.30 * vnoise(u, v, freq * 2.0) + 0.15 * vnoise(u, v, freq * 4.0)


def build_material(name, base_fn, mr_fn, emit_fn=None, emit_strength=1.0, size=128):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    # Base color
    img_base = make_pbr_image(f"{name}_base", size, base_fn)
    tex_base = nt.nodes.new("ShaderNodeTexImage")
    tex_base.image = img_base
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])

    # Metallic / Roughness packed glTF standard (G=roughness, B=metallic)
    img_mr = make_pbr_image(f"{name}_mr", size, mr_fn)
    img_mr.colorspace_settings.name = "Non-Color"
    tex_mr = nt.nodes.new("ShaderNodeTexImage")
    tex_mr.image = img_mr
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(tex_mr.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    # Subtle height -> tangent normal map
    def norm_fn(u, v):
        eps = 1.0 / size
        h0 = fbm(u, v, 10.0)
        hx = fbm((u + eps) % 1.0, v, 10.0)
        hy = fbm(u, (v + eps) % 1.0, 10.0)
        dx = (h0 - hx) * 1.8
        dy = (h0 - hy) * 1.8
        dz = 1.0
        inv = 1.0 / math.sqrt(dx * dx + dy * dy + dz * dz)
        return (dx * inv * 0.5 + 0.5, dy * inv * 0.5 + 0.5, dz * inv * 0.5 + 0.5, 1.0)

    img_n = make_pbr_image(f"{name}_norm", size, norm_fn)
    img_n.colorspace_settings.name = "Non-Color"
    tex_n = nt.nodes.new("ShaderNodeTexImage")
    tex_n.image = img_n
    nmap = nt.nodes.new("ShaderNodeNormalMap")
    nmap.inputs["Strength"].default_value = 0.55
    nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
    nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    if emit_fn is not None:
        img_e = make_pbr_image(f"{name}_emit", size, emit_fn)
        tex_e = nt.nodes.new("ShaderNodeTexImage")
        tex_e.image = img_e
        nt.links.new(tex_e.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = emit_strength

    return mat


def make_shared_materials(prefix):
    # Weathered ancient Sith Nathema/Korriban stone, tarnished bronze, and restrained ritual glow (AO R=1.0).
    mat_obsidian = build_material(
        f"{prefix}_obsidian",
        lambda u, v: (
            0.075 + 0.055 * fbm(u, v, 8.0) + (0.025 if abs((u * 8) % 1.0 - 0.5) < 0.04 else 0.0),
            0.072 + 0.048 * fbm(u, v, 8.0),
            0.092 + 0.060 * fbm(u, v, 8.0),
            1.0,
        ),
        lambda u, v: (1.0, 0.48 + 0.20 * fbm(u, v, 10.0), 0.14, 1.0),
    )

    mat_gold = build_material(
        f"{prefix}_sith_gold",
        lambda u, v: (
            0.46 + 0.12 * fbm(u, v, 12.0),
            0.34 + 0.09 * fbm(u, v, 12.0),
            0.14 + 0.05 * fbm(u, v, 12.0),
            1.0,
        ),
        lambda u, v: (1.0, 0.38 + 0.16 * fbm(u, v, 12.0), 0.80, 1.0),
    )

    mat_steel = build_material(
        f"{prefix}_dark_steel",
        lambda u, v: (
            0.16 + 0.06 * fbm(u, v, 10.0),
            0.15 + 0.06 * fbm(u, v, 10.0),
            0.18 + 0.07 * fbm(u, v, 10.0),
            1.0,
        ),
        lambda u, v: (1.0, 0.42 + 0.15 * fbm(u, v, 10.0), 0.74, 1.0),
    )

    mat_rift_violet = build_material(
        f"{prefix}_rift_violet",
        lambda u, v: (0.48, 0.18, 0.72, 1.0),
        lambda u, v: (1.0, 0.24, 0.10, 1.0),
        emit_fn=lambda u, v: (
            0.46 + 0.24 * fbm(u, v, 6.0),
            0.12 + 0.16 * fbm(u, v, 8.0),
            0.74,
            1.0,
        ),
        emit_strength=1.85,
    )

    mat_crimson = build_material(
        f"{prefix}_crimson_glow",
        lambda u, v: (0.72, 0.14, 0.18, 1.0),
        lambda u, v: (1.0, 0.24, 0.10, 1.0),
        emit_fn=lambda u, v: (
            0.78,
            0.14 + 0.14 * fbm(u, v, 8.0),
            0.18 + 0.12 * fbm(u, v, 8.0),
            1.0,
        ),
        emit_strength=1.95,
    )

    mat_void = build_material(
        f"{prefix}_void_core",
        lambda u, v: (0.020, 0.014, 0.036, 1.0),
        lambda u, v: (1.0, 0.16, 0.22, 1.0),
        emit_fn=lambda u, v: (
            0.10 * fbm(u, v, 12.0),
            0.02 * fbm(u, v, 12.0),
            0.22 * fbm(u, v, 12.0),
            1.0,
        ),
        emit_strength=1.15,
    )

    mat_velvet = build_material(
        f"{prefix}_imp_velvet",
        lambda u, v: (
            0.26 + 0.06 * fbm(u, v, 14.0),
            0.045 + 0.02 * fbm(u, v, 14.0),
            0.065 + 0.025 * fbm(u, v, 14.0),
            1.0,
        ),
        lambda u, v: (1.0, 0.82 + 0.10 * fbm(u, v, 14.0), 0.04, 1.0),
    )

    return {
        "obsidian": mat_obsidian,
        "gold": mat_gold,
        "steel": mat_steel,
        "violet": mat_rift_violet,
        "crimson": mat_crimson,
        "void": mat_void,
        "velvet": mat_velvet,
    }


def add_uv_box_projection(mesh_obj):
    bm = bmesh.new()
    bm.from_mesh(mesh_obj.data)
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                loop[uv_layer].uv = (co.x * 0.5 + 0.5, co.y * 0.5 + 0.5)
            elif ax >= ay:
                loop[uv_layer].uv = (co.y * 0.5 + 0.5, co.z * 0.5 + 0.5)
            else:
                loop[uv_layer].uv = (co.x * 0.5 + 0.5, co.z * 0.5 + 0.5)
    bm.to_mesh(mesh_obj.data)
    bm.free()


def create_mesh_part(name, bm, mat):
    mesh = bpy.data.meshes.new(name)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.data.materials.append(mat)
    add_uv_box_projection(obj)
    return obj


def bm_cylinder(bm, r_bot, r_top, z0, z1, segs=8, rot_z=0.0):
    verts_b = []
    verts_t = []
    for i in range(segs):
        ang = rot_z + 2.0 * math.pi * i / segs
        ca, sa = math.cos(ang), math.sin(ang)
        verts_b.append(bm.verts.new((r_bot * ca, r_bot * sa, z0)))
        verts_t.append(bm.verts.new((r_top * ca, r_top * sa, z1)))
    for i in range(segs):
        j = (i + 1) % segs
        bm.faces.new((verts_b[i], verts_b[j], verts_t[j], verts_t[i]))
    bm.faces.new(list(reversed(verts_b)))
    bm.faces.new(verts_t)


def bm_box(bm, cx, cy, cz, sx, sy, sz, rot_euler=(0.0, 0.0, 0.0)):
    mat = Matrix.Translation((cx, cy, cz)) @ Euler(rot_euler, "XYZ").to_matrix().to_4x4() @ Matrix.Diagonal((sx, sy, sz, 1.0))
    bmesh.ops.create_cube(bm, size=1.0, matrix=mat)


def bm_torus(bm, cx, cy, cz, major_r, minor_r, maj_segs=28, min_segs=10, rot_euler=(0.0, 0.0, 0.0)):
    rot = Euler(rot_euler, "XYZ").to_matrix().to_4x4()
    trans = Matrix.Translation((cx, cy, cz))
    xf = trans @ rot
    rings = []
    for i in range(maj_segs):
        th = 2.0 * math.pi * i / maj_segs
        ct, st = math.cos(th), math.sin(th)
        ring = []
        for j in range(min_segs):
            ph = 2.0 * math.pi * j / min_segs
            cp, sp = math.cos(ph), math.sin(ph)
            r = major_r + minor_r * cp
            p = xf @ Vector((r * ct, r * st, minor_r * sp))
            ring.append(bm.verts.new(p))
        rings.append(ring)
    for i in range(maj_segs):
        ni = (i + 1) % maj_segs
        for j in range(min_segs):
            nj = (j + 1) % min_segs
            bm.faces.new((rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]))


def bm_crystal(bm, cx, cy, cz, rad, h_up, h_dn, segs=6, rot_euler=(0.0, 0.0, 0.0)):
    xf = Matrix.Translation((cx, cy, cz)) @ Euler(rot_euler, "XYZ").to_matrix().to_4x4()
    top = bm.verts.new(xf @ Vector((0, 0, h_up)))
    bot = bm.verts.new(xf @ Vector((0, 0, -h_dn)))
    mid_u = []
    mid_d = []
    for i in range(segs):
        a = 2.0 * math.pi * i / segs
        ca, sa = math.cos(a), math.sin(a)
        mid_u.append(bm.verts.new(xf @ Vector((rad * ca, rad * sa, h_up * 0.28))))
        mid_d.append(bm.verts.new(xf @ Vector((rad * 0.88 * ca, rad * 0.88 * sa, -h_dn * 0.25))))
    for i in range(segs):
        j = (i + 1) % segs
        bm.faces.new((mid_u[i], mid_u[j], top))
        bm.faces.new((mid_d[i], mid_d[j], mid_u[j], mid_u[i]))
        bm.faces.new((mid_d[j], mid_d[i], bot))


def build_disturbance_rift():
    """Build pr_dist_rift.glb: Ancient Sith Waystone Obelisk & Force Disturbance Vision Rift."""
    clear_scene()
    mats = make_shared_materials("rift")
    parts = []

    # 1. Stepped Octagonal Obsidian Base + 4 Continuous Sweeping Basalt Monolith Spires
    bm_obs = bmesh.new()
    bm_cylinder(bm_obs, 0.98, 0.88, 0.00, 0.14, segs=8, rot_z=math.pi / 8)
    bm_cylinder(bm_obs, 0.78, 0.66, 0.14, 0.30, segs=8, rot_z=math.pi / 8)
    bm_cylinder(bm_obs, 0.46, 0.36, 0.30, 0.56, segs=8, rot_z=math.pi / 8)
    # 4 Continuous Inward-Tapering Monolith Spires (cleanly joined lower -> mid -> upper crown!)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        # Lower sturdy buttress anchored into base steps
        bm_box(bm_obs, ca * 0.62, sa * 0.62, 0.64, 0.24, 0.28, 0.98, rot_euler=(0.0, 0.0, ang))
        # Mid vertical column overlapping lower buttress cleanly
        bm_box(bm_obs, ca * 0.58, sa * 0.58, 1.46, 0.18, 0.23, 0.96, rot_euler=(0.0, 0.0, ang))
        # Upper inward-angled crown spire joined directly into mid column (zero floating gap!)
        bm_box(bm_obs, ca * 0.48, sa * 0.48, 2.08, 0.15, 0.18, 0.58, rot_euler=(0.0, 0.0, ang))
        bm_box(bm_obs, ca * 0.39, sa * 0.39, 2.38, 0.11, 0.13, 0.32, rot_euler=(0.0, 0.0, ang))
    parts.append(create_mesh_part("rift_obsidian", bm_obs, mats["obsidian"]))

    # 2. Imperial Bronze-Gold Trim Bands & Containment Armatures
    bm_gold = bmesh.new()
    bm_torus(bm_gold, 0, 0, 0.15, 0.86, 0.032, maj_segs=24, min_segs=10)
    bm_torus(bm_gold, 0, 0, 0.31, 0.65, 0.028, maj_segs=24, min_segs=10)
    bm_torus(bm_gold, 0, 0, 1.48, 0.56, 0.026, maj_segs=32, min_segs=10, rot_euler=(0.35, 0.22, 0.0))
    bm_torus(bm_gold, 0, 0, 1.48, 0.46, 0.022, maj_segs=32, min_segs=10, rot_euler=(-0.48, 0.55, 0.3))
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        bm_box(bm_gold, ca * 0.68, sa * 0.68, 1.10, 0.07, 0.11, 1.45, rot_euler=(0.0, 0.0, ang))
        bm_box(bm_gold, ca * 0.54, sa * 0.54, 1.92, 0.09, 0.19, 0.08, rot_euler=(0.0, 0.0, ang))
        bm_box(bm_gold, ca * 0.42, sa * 0.42, 2.52, 0.09, 0.12, 0.12, rot_euler=(0.0, 0.0, ang))
    parts.append(create_mesh_part("rift_gold", bm_gold, mats["gold"]))

    # 3. Violet-Crimson Hovering Force Rift Crystal & Orbiting Shards (Emissive)
    bm_vio = bmesh.new()
    bm_crystal(bm_vio, 0.0, 0.0, 1.48, 0.24, 0.56, 0.52, segs=6, rot_euler=(0.08, -0.06, 0.2))
    bm_torus(bm_vio, 0, 0, 1.48, 0.36, 0.020, maj_segs=28, min_segs=8, rot_euler=(0.65, -0.45, 0.0))
    bm_torus(bm_vio, 0, 0, 0.57, 0.38, 0.024, maj_segs=24, min_segs=8)
    for k in range(4):
        ang = k * math.pi * 0.5
        bm_crystal(bm_vio, math.cos(ang) * 0.33, math.sin(ang) * 0.33, 1.48 + (0.14 if k % 2 == 0 else -0.12),
                   0.055, 0.18, 0.15, segs=5, rot_euler=(0.3 * (k - 1), -0.25, ang))
    parts.append(create_mesh_part("rift_violet_core", bm_vio, mats["violet"]))

    # 4. Crimson Conduit Rune Strips & Base Glow Ring
    bm_crim = bmesh.new()
    bm_torus(bm_crim, 0, 0, 0.06, 0.96, 0.024, maj_segs=28, min_segs=8)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        bm_box(bm_crim, ca * 0.51, sa * 0.51, 1.24, 0.04, 0.05, 1.15, rot_euler=(0.0, 0.0, ang))
    parts.append(create_mesh_part("rift_crimson_runes", bm_crim, mats["crimson"]))

    export_and_render(parts, "pr_dist_rift", cam_pos=(3.1, -3.3, 2.05), cam_target=(0.0, 0.0, 1.28))


def build_emperor_throne():
    """Build pr_emp_throne.glb: The Nathema Obsidian Void-Throne & Hunger Monolith."""
    clear_scene()
    mats = make_shared_materials("throne")
    parts = []

    # 1. Monumental Two-Tier Obsidian Dais + Sculpted High-Back Imperial Throne + Flanking Fang Pylons
    bm_obs = bmesh.new()
    # Two-tier stepped obsidian dais (faces -Y toward the Exile!)
    bm_box(bm_obs, 0.0, 0.0, 0.09, 3.30, 2.45, 0.18)
    bm_box(bm_obs, 0.0, 0.18, 0.25, 2.46, 1.82, 0.14)
    # Front approach step
    bm_box(bm_obs, 0.0, -1.10, 0.05, 1.86, 0.48, 0.10)
    # Throne plinth & seat base
    bm_box(bm_obs, 0.0, 0.28, 0.54, 1.26, 0.96, 0.44)
    # Left & right sculpted armrests
    bm_box(bm_obs, -0.58, 0.24, 0.92, 0.22, 0.98, 0.42)
    bm_box(bm_obs, 0.58, 0.24, 0.92, 0.22, 0.98, 0.42)
    # High monolithic throne spire backrest (tiered gothic-Sith silhouette)
    bm_box(bm_obs, 0.0, 0.70, 1.65, 1.18, 0.26, 1.84)
    bm_box(bm_obs, 0.0, 0.74, 2.74, 0.84, 0.24, 0.86)
    bm_box(bm_obs, 0.0, 0.76, 3.24, 0.44, 0.20, 0.44)
    # Side wing monoliths flanking backrest seamlessly
    bm_box(bm_obs, -0.74, 0.64, 1.72, 0.26, 0.32, 2.18, rot_euler=(0.0, 0.09, -0.14))
    bm_box(bm_obs, 0.74, 0.64, 1.72, 0.26, 0.32, 2.18, rot_euler=(0.0, -0.09, 0.14))
    # Twin Nathema Void-Siphon Outer Pylons (solid continuous base -> tapered crown cradle!)
    for sx in (-1.0, 1.0):
        bm_box(bm_obs, sx * 1.38, 0.44, 0.30, 0.46, 0.48, 0.32)
        bm_box(bm_obs, sx * 1.36, 0.46, 1.40, 0.32, 0.36, 2.24)
        # Crown twin cradle prongs seated directly on pylon cap
        bm_box(bm_obs, sx * 1.46, 0.46, 2.74, 0.11, 0.20, 0.62, rot_euler=(0.0, -sx * 0.16, 0.0))
        bm_box(bm_obs, sx * 1.24, 0.46, 2.74, 0.11, 0.20, 0.62, rot_euler=(0.0, sx * 0.16, 0.0))
    parts.append(create_mesh_part("throne_obsidian", bm_obs, mats["obsidian"]))

    # 2. Deep Imperial Crimson Upholstery (Seat + Unbroken Recessed High Back Cushion)
    bm_vel = bmesh.new()
    bm_box(bm_vel, 0.0, 0.24, 0.79, 0.90, 0.76, 0.10)
    bm_box(bm_vel, 0.0, 0.56, 1.56, 0.80, 0.08, 1.44)
    parts.append(create_mesh_part("throne_velvet", bm_vel, mats["velvet"]))

    # 3. Ancient True Sith Gold-Bronze Frame, Armrest Trim & Imperial Crown
    bm_gold = bmesh.new()
    # Dais edge gold rails
    bm_box(bm_gold, 0.0, -1.23, 0.17, 3.34, 0.06, 0.06)
    bm_box(bm_gold, 0.0, -0.73, 0.32, 2.50, 0.05, 0.05)
    # Armrest gold caps
    bm_box(bm_gold, -0.58, 0.20, 1.14, 0.26, 1.02, 0.06)
    bm_box(bm_gold, 0.58, 0.20, 1.14, 0.26, 1.02, 0.06)
    # Regal imperial gold vertical frame rails framing the crimson velvet (NO horizontal cuts!)
    bm_box(bm_gold, -0.44, 0.56, 1.58, 0.07, 0.12, 1.50)
    bm_box(bm_gold, 0.44, 0.56, 1.58, 0.07, 0.12, 1.50)
    bm_box(bm_gold, 0.0, 0.57, 2.34, 0.96, 0.14, 0.09)
    bm_box(bm_gold, 0.0, 0.62, 2.94, 0.72, 0.16, 0.08)
    # Crown crest fins cradling the void sphere
    bm_box(bm_gold, -0.28, 0.68, 3.38, 0.08, 0.22, 0.58, rot_euler=(0.0, 0.18, 0.0))
    bm_box(bm_gold, 0.28, 0.68, 3.38, 0.08, 0.22, 0.58, rot_euler=(0.0, -0.18, 0.0))
    # Outer pylon bronze collar bands
    for sx in (-1.0, 1.0):
        for zb in (0.68, 1.48, 2.42):
            bm_box(bm_gold, sx * 1.36, 0.46, zb, 0.38, 0.42, 0.09)
    parts.append(create_mesh_part("throne_gold", bm_gold, mats["gold"]))

    # 4. Hovering Nathema Abyssal Void Sphere (Dark Core at Crown)
    bm_void = bmesh.new()
    bmesh.ops.create_icosphere(
        bm_void,
        subdivisions=3,
        radius=0.33,
        matrix=Matrix.Translation((0.0, 0.58, 3.44)),
    )
    parts.append(create_mesh_part("throne_void_sphere", bm_void, mats["void"]))

    # 5. Violet Nathema Eclipse Accretion Halos & Ritual Floor Conduits (Emissive)
    bm_vio = bmesh.new()
    bm_torus(bm_vio, 0.0, 0.58, 3.44, 0.54, 0.030, maj_segs=32, min_segs=10, rot_euler=(0.35, 0.18, 0.0))
    bm_torus(bm_vio, 0.0, 0.58, 3.44, 0.68, 0.022, maj_segs=32, min_segs=8, rot_euler=(-0.55, -0.28, 0.4))
    bm_box(bm_vio, -0.96, -0.10, 0.185, 0.06, 1.92, 0.03)
    bm_box(bm_vio, 0.96, -0.10, 0.185, 0.06, 1.92, 0.03)
    parts.append(create_mesh_part("throne_violet_halo", bm_vio, mats["violet"]))

    # 6. Crimson Sith Focusing Crystals Nestled Cleanly Inside Pylon Prongs + Throne Medallion
    bm_crim = bmesh.new()
    for sx in (-1.0, 1.0):
        bm_crystal(bm_crim, sx * 1.35, 0.46, 2.86, 0.11, 0.30, 0.22, segs=6)
        bm_box(bm_crim, sx * 1.24, 0.34, 1.42, 0.045, 0.055, 1.82)
    bm_crystal(bm_crim, 0.0, 0.55, 2.64, 0.11, 0.24, 0.20, segs=6)
    bm_box(bm_crim, 0.0, -0.75, 0.26, 2.24, 0.04, 0.04)
    parts.append(create_mesh_part("throne_crimson_crystals", bm_crim, mats["crimson"]))

    export_and_render(parts, "pr_emp_throne", cam_pos=(4.1, -5.0, 2.75), cam_target=(0.0, 0.35, 1.85))


def export_and_render(parts, stem, cam_pos, cam_target):
    # Ensure everything sits cleanly with min_z == 0.0
    min_z = min(min((obj.matrix_world @ v.co).z for v in obj.data.vertices) for obj in parts)
    if abs(min_z) > 1e-4:
        for obj in parts:
            obj.location.z -= min_z
            bpy.context.view_layer.update()

    # Export clean glTF 2.0 binary (.glb)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in parts:
        obj.select_set(True)
    glb_path = os.path.join(OUT_DIR, f"{stem}.glb")
    bpy.ops.export_scene.gltf(
        filepath=glb_path,
        export_format="GLB",
        use_selection=True,
        export_materials="EXPORT",
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_yup=True,
    )
    print(f"Exported {glb_path} ({os.path.getsize(glb_path) / 1024.0:.1f} KB)")
    if not QA_DIR or os.environ.get("PR_SKIP_STUDIO") == "1":
        return

    # Set up studio beauty render for mandatory visual QA
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 36
    scene.render.resolution_x = 960
    scene.render.resolution_y = 720
    scene.view_settings.view_transform = "AgX"

    # Dark dramatic backdrop + ground disc
    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = (0.025, 0.022, 0.040, 1.0)
        bg.inputs[1].default_value = 0.7

    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=5.0, depth=0.04, location=(0, 0, -0.02))
    floor = bpy.context.active_object
    fmat = bpy.data.materials.new("StudioFloor")
    fmat.use_nodes = True
    fbsdf = fmat.node_tree.nodes.get("Principled BSDF")
    fbsdf.inputs["Base Color"].default_value = (0.07, 0.07, 0.085, 1.0)
    fbsdf.inputs["Roughness"].default_value = 0.55
    floor.data.materials.append(fmat)

    # 3-point studio lighting (warm key + cool rim + violet fill)
    for lname, lpos, lcol, lenergy, lsize in [
        ("KeyLight", (4.5, -4.0, 5.2), (1.0, 0.90, 0.78), 650.0, 1.8),
        ("RimLight", (-4.0, 3.8, 4.4), (0.45, 0.72, 1.0), 420.0, 1.6),
        ("VioletFill", (-3.2, -2.6, 2.2), (0.85, 0.35, 1.0), 220.0, 1.4),
    ]:
        ldata = bpy.data.lights.new(lname, type="AREA")
        ldata.color = lcol
        ldata.energy = lenergy
        ldata.size = lsize
        lobj = bpy.data.objects.new(lname, ldata)
        bpy.context.collection.objects.link(lobj)
        lobj.location = lpos
        direction = Vector(cam_target) - Vector(lpos)
        lobj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()

    cdata = bpy.data.cameras.new("StudioCam")
    cdata.lens = 42.0
    cobj = bpy.data.objects.new("StudioCam", cdata)
    bpy.context.collection.objects.link(cobj)
    cobj.location = cam_pos
    cobj.rotation_euler = (Vector(cam_target) - Vector(cam_pos)).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cobj

    out_png = os.path.join(QA_DIR, f"{stem}_studio.png")
    scene.render.filepath = out_png
    bpy.ops.render.render(write_still=True)
    print(f"Rendered studio QA: {out_png}")


def main():
    global OUT_DIR, QA_DIR
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Phase C-2 PBR GLB assets in headless Blender")
    ap.add_argument("--out-dir", default=str(REPO_ROOT / "pack" / "models"), help="Output directory for .glb files")
    ap.add_argument("--qa-dir", default=None, help="Optional output directory for Cycles studio QA renders")
    args = ap.parse_args(argv)
    OUT_DIR = args.out_dir
    QA_DIR = args.qa_dir
    os.makedirs(OUT_DIR, exist_ok=True)
    if QA_DIR:
        os.makedirs(QA_DIR, exist_ok=True)
    build_disturbance_rift()
    build_emperor_throne()


if __name__ == "__main__":
    main()
