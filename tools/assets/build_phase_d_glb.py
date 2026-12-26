#!/usr/bin/env python3
"""
Build Expansion Phase D Tier-3 Cook-Torrance PBR GLB Assets in headless Blender 4.5:
  1. pr_swoop_racer.glb - Custom Grand Prix Swoop Racer Bike on Repulsor Pit Stand (~3.1 m long)
  2. pr_swoop_kiosk.glb - Swoop Speedway Timing & Garage Kiosk with Oval Track Hologram (~2.1 m tall)
  3. pr_flight_deck.glb - Ebon Hawk Starfighter Flight Deck Console with Delta-7 Holo (~1.85 m tall)

All meshes are grounded cleanly at Z = 0.0, use rich procedural Cook-Torrance PBR textures
(BaseColor, Roughness/Metallic, Normal, Emissive), and output 3/4 Cycles studio beauty renders.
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


def build_material(name, base_fn, mr_fn, emit_fn=None, emit_strength=1.0, size=128):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    img_base = make_pbr_image(f"{name}_base", size, base_fn)
    tex_base = nt.nodes.new("ShaderNodeTexImage")
    tex_base.image = img_base
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])

    img_mr = make_pbr_image(f"{name}_mr", size, mr_fn)
    img_mr.colorspace_settings.name = "Non-Color"
    tex_mr = nt.nodes.new("ShaderNodeTexImage")
    tex_mr.image = img_mr
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(tex_mr.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    def norm_fn(u, v):
        eps = 1.0 / size
        h0 = fbm(u, v, 10.0)
        hx = fbm((u + eps) % 1.0, v, 10.0)
        hy = fbm(u, (v + eps) % 1.0, 10.0)
        dx = (h0 - hx) * 1.4
        dy = (h0 - hy) * 1.4
        inv = 1.0 / math.sqrt(dx * dx + dy * dy + 1.0)
        return (dx * inv * 0.5 + 0.5, dy * inv * 0.5 + 0.5, inv * 0.5 + 0.5, 1.0)

    img_n = make_pbr_image(f"{name}_norm", size, norm_fn)
    img_n.colorspace_settings.name = "Non-Color"
    tex_n = nt.nodes.new("ShaderNodeTexImage")
    tex_n.image = img_n
    nmap = nt.nodes.new("ShaderNodeNormalMap")
    nmap.inputs["Strength"].default_value = 0.45
    nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
    nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    if emit_fn is not None:
        img_e = make_pbr_image(f"{name}_emit", size, emit_fn)
        tex_e = nt.nodes.new("ShaderNodeTexImage")
        tex_e.image = img_e
        nt.links.new(tex_e.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = emit_strength

    return mat


def make_materials(prefix):
    # Weathered 3951 BBY post-war industrial KOTOR II palette: battered gunmetal durasteel,
    # oil-scuffed oxidized crimson livery, tarnished bronze, and muted CRT holo displays (AO R=1.0).
    return {
        "hull": build_material(
            f"{prefix}_hull",
            lambda u, v: (0.16 + 0.06 * fbm(u, v, 10.0), 0.18 + 0.06 * fbm(u, v, 10.0), 0.20 + 0.06 * fbm(u, v, 10.0), 1.0),
            lambda u, v: (1.0, 0.48 + 0.16 * fbm(u, v, 10.0), 0.64, 1.0),
        ),
        "chrome": build_material(
            f"{prefix}_chrome",
            lambda u, v: (0.44 + 0.10 * fbm(u, v, 12.0), 0.46 + 0.10 * fbm(u, v, 12.0), 0.49 + 0.09 * fbm(u, v, 12.0), 1.0),
            lambda u, v: (1.0, 0.36 + 0.14 * fbm(u, v, 12.0), 0.80, 1.0),
        ),
        "racing_red": build_material(
            f"{prefix}_racing_red",
            lambda u, v: (0.34 + 0.09 * fbm(u, v, 10.0), 0.13 + 0.05 * fbm(u, v, 10.0), 0.10 + 0.04 * fbm(u, v, 10.0), 1.0),
            lambda u, v: (1.0, 0.52 + 0.16 * fbm(u, v, 10.0), 0.32, 1.0),
        ),
        "gold": build_material(
            f"{prefix}_gold",
            lambda u, v: (0.44 + 0.10 * fbm(u, v, 10.0), 0.33 + 0.08 * fbm(u, v, 10.0), 0.16 + 0.04 * fbm(u, v, 10.0), 1.0),
            lambda u, v: (1.0, 0.46 + 0.14 * fbm(u, v, 10.0), 0.72, 1.0),
        ),
        "leather": build_material(
            f"{prefix}_leather",
            lambda u, v: (0.13 + 0.04 * fbm(u, v, 16.0), 0.09 + 0.03 * fbm(u, v, 16.0), 0.07 + 0.02 * fbm(u, v, 16.0), 1.0),
            lambda u, v: (1.0, 0.72 + 0.14 * fbm(u, v, 16.0), 0.04, 1.0),
        ),
        "cyan": build_material(
            f"{prefix}_cyan",
            lambda u, v: (0.12, 0.48, 0.54, 1.0),
            lambda u, v: (1.0, 0.28, 0.10, 1.0),
            emit_fn=lambda u, v: (0.10, 0.44 + 0.10 * fbm(u, v, 8.0), 0.50, 1.0),
            emit_strength=1.05,
        ),
        "amber": build_material(
            f"{prefix}_amber",
            lambda u, v: (0.68, 0.40, 0.13, 1.0),
            lambda u, v: (1.0, 0.28, 0.10, 1.0),
            emit_fn=lambda u, v: (0.70, 0.38 + 0.12 * fbm(u, v, 8.0), 0.11, 1.0),
            emit_strength=1.30,
        ),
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


def create_part(name, bm, mat):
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


def bm_box(bm, cx, cy, cz, sx, sy, sz, rot=(0.0, 0.0, 0.0)):
    xf = Matrix.Translation((cx, cy, cz)) @ Euler(rot, "XYZ").to_matrix().to_4x4() @ Matrix.Diagonal((sx, sy, sz, 1.0))
    bmesh.ops.create_cube(bm, size=1.0, matrix=xf)


def bm_cyl(bm, cx, cy, cz, r1, r2, h, segs=16, rot=(0.0, 0.0, 0.0)):
    xf = Matrix.Translation((cx, cy, cz)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=segs, radius1=r1, radius2=r2, depth=h, matrix=xf)


def bm_torus(bm, cx, cy, cz, maj_r, min_r, maj_s=32, min_s=10, rot=(0.0, 0.0, 0.0), scale=(1.0, 1.0, 1.0)):
    xf = Matrix.Translation((cx, cy, cz)) @ Euler(rot, "XYZ").to_matrix().to_4x4() @ Matrix.Diagonal((scale[0], scale[1], scale[2], 1.0))
    rings = []
    for i in range(maj_s):
        th = 2.0 * math.pi * i / maj_s
        ct, st = math.cos(th), math.sin(th)
        ring = []
        for j in range(min_s):
            ph = 2.0 * math.pi * j / min_s
            cp, sp = math.cos(ph), math.sin(ph)
            r = maj_r + min_r * cp
            ring.append(bm.verts.new(xf @ Vector((r * ct, r * st, min_r * sp))))
        rings.append(ring)
    for i in range(maj_s):
        ni = (i + 1) % maj_s
        for j in range(min_s):
            nj = (j + 1) % min_s
            bm.faces.new((rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]))


def build_swoop_racer():
    """Custom Grand Prix Swoop Racer Bike hovering over a pit repulsor stand."""
    clear_scene()
    mats = make_materials("swoop")
    parts = []

    # 1. Dark Durasteel Pit Cradle + Main Spine Chassis + Rear Thruster Housings
    bm_hull = bmesh.new()
    # Grounded pit stand pad (Z = 0.0)
    bm_box(bm_hull, 0.0, 0.0, 0.04, 1.25, 2.55, 0.08)
    bm_box(bm_hull, 0.0, -0.35, 0.36, 0.24, 0.30, 0.58)
    bm_box(bm_hull, 0.0, 0.55, 0.34, 0.20, 0.24, 0.54)
    # Main swoop engine frame & twin turbine pods (bike points toward +Y)
    bm_box(bm_hull, 0.0, -0.10, 0.72, 0.44, 1.45, 0.28)
    for sx in (-0.36, 0.36):
        bm_cyl(bm_hull, sx, -0.45, 0.72, 0.16, 0.14, 1.15, segs=16, rot=(math.pi / 2, 0.0, 0.0))
        # Forward twin repulsor booms
        bm_box(bm_hull, sx * 0.75, 0.96, 0.68, 0.10, 1.28, 0.10, rot=(0.0, 0.0, -sx * 0.20))
    # Rear stabilizer fin
    bm_box(bm_hull, 0.0, -0.95, 1.02, 0.07, 0.56, 0.42, rot=(0.24, 0.0, 0.0))
    parts.append(create_part("swoop_hull", bm_hull, mats["hull"]))

    # 2. Sculpted Crimson Racing Cowling & Forward Airfoil Vanes
    bm_red = bmesh.new()
    bm_box(bm_red, 0.0, 0.24, 0.86, 0.52, 0.92, 0.20, rot=(-0.10, 0.0, 0.0))
    bm_box(bm_red, 0.0, 0.74, 0.80, 0.36, 0.52, 0.16, rot=(-0.18, 0.0, 0.0))
    for sx in (-1.0, 1.0):
        # Swept front racing winglets
        bm_box(bm_red, sx * 0.38, 1.38, 0.68, 0.30, 0.42, 0.05, rot=(0.0, sx * 0.22, -sx * 0.28))
        # Side intake fairings
        bm_box(bm_red, sx * 0.38, 0.02, 0.76, 0.16, 0.68, 0.22)
    parts.append(create_part("swoop_cowling", bm_red, mats["racing_red"]))

    # 3. Chrome Exhaust Pipes, Steering Handlebars & Forward Fork Blades
    bm_chr = bmesh.new()
    bm_cyl(bm_chr, 0.0, 0.18, 1.02, 0.04, 0.04, 0.22, segs=12)
    bm_cyl(bm_chr, 0.0, 0.18, 1.12, 0.028, 0.028, 0.72, segs=12, rot=(0.0, math.pi / 2, 0.0))
    for sx in (-0.36, 0.36):
        bm_cyl(bm_chr, sx, -1.04, 0.72, 0.13, 0.15, 0.14, segs=16, rot=(math.pi / 2, 0.0, 0.0))
        bm_cyl(bm_chr, sx, 0.14, 0.72, 0.14, 0.10, 0.16, segs=16, rot=(math.pi / 2, 0.0, 0.0))
    # Forward steering cross-bar
    bm_box(bm_chr, 0.0, 1.48, 0.68, 0.58, 0.08, 0.06)
    parts.append(create_part("swoop_chrome", bm_chr, mats["chrome"]))

    # 4. Racing Leather Saddle & Gold Trim Stripe
    bm_lth = bmesh.new()
    bm_box(bm_lth, 0.0, -0.34, 0.90, 0.32, 0.64, 0.12, rot=(0.08, 0.0, 0.0))
    parts.append(create_part("swoop_seat", bm_lth, mats["leather"]))

    bm_gld = bmesh.new()
    bm_box(bm_gld, 0.0, 0.42, 0.96, 0.12, 1.10, 0.03, rot=(-0.12, 0.0, 0.0))
    bm_box(bm_gld, 0.0, -0.98, 1.24, 0.09, 0.42, 0.05, rot=(0.24, 0.0, 0.0))
    parts.append(create_part("swoop_gold", bm_gld, mats["gold"]))

    # 5. Blazing Amber Afterburner Cores + Cyan Repulsor Pad Ring
    bm_amb = bmesh.new()
    for sx in (-0.36, 0.36):
        bm_cyl(bm_amb, sx, -1.10, 0.72, 0.10, 0.04, 0.14, segs=14, rot=(math.pi / 2, 0.0, 0.0))
    bm_box(bm_amb, 0.0, 0.98, 0.74, 0.24, 0.06, 0.05)
    parts.append(create_part("swoop_thrusters", bm_amb, mats["amber"]))

    bm_cyn = bmesh.new()
    bm_torus(bm_cyn, 0.0, 0.0, 0.09, 0.58, 0.025, maj_s=32, min_s=8, scale=(1.0, 2.0, 1.0))
    bm_box(bm_cyn, 0.0, 0.12, 1.06, 0.22, 0.12, 0.04, rot=(0.45, 0.0, 0.0))
    parts.append(create_part("swoop_holo_ring", bm_cyn, mats["cyan"]))

    export_and_render(parts, "pr_swoop_racer", cam_pos=(2.8, 2.6, 1.75), cam_target=(0.0, 0.15, 0.70))


def build_swoop_kiosk():
    """Swoop Speedway Timing & Garage Kiosk with Hovering Banked NASCAR Oval Hologram."""
    clear_scene()
    mats = make_materials("swpkiosk")
    parts = []

    # 1. Heavy Durasteel Pit Pedestal + Dual Angled Console Wings
    bm_hull = bmesh.new()
    bm_cyl(bm_hull, 0.0, 0.0, 0.08, 0.76, 0.68, 0.16, segs=8)
    bm_box(bm_hull, 0.0, 0.0, 0.64, 0.96, 0.56, 1.02)
    bm_box(bm_hull, 0.0, -0.22, 1.04, 1.18, 0.42, 0.16, rot=(0.35, 0.0, 0.0))
    # Rear leaderboard pylon frame
    bm_box(bm_hull, 0.0, 0.22, 1.48, 1.06, 0.14, 0.88)
    parts.append(create_part("kiosk_hull", bm_hull, mats["hull"]))

    # 2. Gold & Racing Red Pit Trim
    bm_gld = bmesh.new()
    bm_box(bm_gld, -0.56, 0.22, 1.48, 0.08, 0.18, 0.92)
    bm_box(bm_gld, 0.56, 0.22, 1.48, 0.08, 0.18, 0.92)
    bm_box(bm_gld, 0.0, 0.22, 1.94, 1.20, 0.20, 0.08)
    parts.append(create_part("kiosk_gold", bm_gld, mats["gold"]))

    bm_red = bmesh.new()
    bm_box(bm_red, -0.49, 0.0, 0.64, 0.06, 0.58, 0.92)
    bm_box(bm_red, 0.49, 0.0, 0.64, 0.06, 0.58, 0.92)
    parts.append(create_part("kiosk_red", bm_red, mats["racing_red"]))

    # 3. Amber Timing Screen + Cyan Banked NASCAR Oval Hologram Hovering Above!
    bm_amb = bmesh.new()
    bm_box(bm_amb, 0.0, 0.14, 1.50, 0.92, 0.04, 0.62)
    bm_box(bm_amb, 0.0, -0.28, 1.12, 0.96, 0.24, 0.04, rot=(0.35, 0.0, 0.0))
    parts.append(create_part("kiosk_screens", bm_amb, mats["amber"]))

    bm_cyn = bmesh.new()
    # Hovering banked NASCAR oval speedway hologram!
    bm_torus(bm_cyn, 0.0, -0.06, 2.24, 0.34, 0.036, maj_s=32, min_s=8, rot=(0.32, 0.0, 0.0), scale=(1.55, 0.92, 1.0))
    bm_torus(bm_cyn, 0.0, 0.0, 0.16, 0.72, 0.022, maj_s=24, min_s=8)
    parts.append(create_part("kiosk_oval_holo", bm_cyn, mats["cyan"]))

    export_and_render(parts, "pr_swoop_kiosk", cam_pos=(2.3, -2.7, 1.85), cam_target=(0.0, 0.0, 1.15))


def build_flight_deck():
    """Ebon Hawk Tactical Starfighter Flight Deck Console with Hovering Delta-7 Hologram."""
    clear_scene()
    mats = make_materials("fdeck")
    parts = []

    # 1. Republic Naval Console Base + Sloped Flight Stick Deck
    bm_hull = bmesh.new()
    bm_cyl(bm_hull, 0.0, 0.0, 0.07, 0.72, 0.64, 0.14, segs=8)
    bm_cyl(bm_hull, 0.0, 0.0, 0.56, 0.48, 0.58, 0.86, segs=8)
    bm_cyl(bm_hull, 0.0, 0.0, 1.02, 0.66, 0.60, 0.12, segs=8)
    # Twin flight control side pods
    for sx in (-0.54, 0.54):
        bm_box(bm_hull, sx, -0.26, 0.96, 0.22, 0.38, 0.16, rot=(0.25, 0.0, 0.0))
    parts.append(create_part("fdeck_hull", bm_hull, mats["hull"]))

    # 2. Chrome Flight Sticks & Gold Naval Rim
    bm_chr = bmesh.new()
    bm_cyl(bm_chr, 0.54, -0.32, 1.16, 0.028, 0.036, 0.24, segs=10, rot=(0.18, 0.0, 0.0))
    bm_box(bm_chr, -0.54, -0.30, 1.10, 0.14, 0.08, 0.10)
    parts.append(create_part("fdeck_sticks", bm_chr, mats["chrome"]))

    bm_gld = bmesh.new()
    bm_torus(bm_gld, 0.0, 0.0, 1.08, 0.61, 0.028, maj_s=24, min_s=8)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        bm_box(bm_gld, math.cos(ang) * 0.52, math.sin(ang) * 0.52, 0.56, 0.07, 0.09, 0.76, rot=(0.0, 0.0, ang))
    parts.append(create_part("fdeck_gold", bm_gld, mats["gold"]))

    # 3. Hovering Cyan Jedi Delta-7 Wedge Starfighter Hologram + Orbital Targeting Ring!
    bm_cyn = bmesh.new()
    bm_cyl(bm_cyn, 0.0, 0.0, 1.09, 0.52, 0.52, 0.02, segs=24)
    # Sleek Delta-7 triangular wedge starfighter hologram hovering above console
    bm_box(bm_cyn, 0.0, 0.02, 1.56, 0.14, 0.72, 0.06, rot=(-0.20, 0.0, 0.0))
    bm_box(bm_cyn, -0.18, -0.06, 1.54, 0.34, 0.44, 0.035, rot=(-0.20, 0.10, -0.42))
    bm_box(bm_cyn, 0.18, -0.06, 1.54, 0.34, 0.44, 0.035, rot=(-0.20, -0.10, 0.42))
    bm_box(bm_cyn, 0.0, -0.14, 1.61, 0.12, 0.22, 0.09, rot=(-0.20, 0.0, 0.0))
    # Orbital tactical radar rings
    bm_torus(bm_cyn, 0.0, 0.0, 1.54, 0.48, 0.016, maj_s=32, min_s=8, rot=(0.24, -0.16, 0.0))
    bm_torus(bm_cyn, 0.0, 0.0, 0.09, 0.72, 0.022, maj_s=24, min_s=8)
    parts.append(create_part("fdeck_holo", bm_cyn, mats["cyan"]))

    # 4. Amber Target Pip Accents
    bm_amb = bmesh.new()
    bm_torus(bm_amb, 0.0, 0.0, 1.54, 0.36, 0.014, maj_s=24, min_s=8, rot=(-0.40, 0.32, 0.0))
    for sx in (-0.54, 0.54):
        bm_box(bm_amb, sx, -0.20, 1.05, 0.14, 0.06, 0.02)
    parts.append(create_part("fdeck_amber", bm_amb, mats["amber"]))

    export_and_render(parts, "pr_flight_deck", cam_pos=(2.2, -2.5, 1.85), cam_target=(0.0, 0.0, 1.05))


def export_and_render(parts, stem, cam_pos, cam_target):
    min_z = min(min((obj.matrix_world @ v.co).z for v in obj.data.vertices) for obj in parts)
    if abs(min_z) > 1e-4:
        for obj in parts:
            obj.location.z -= min_z
            bpy.context.view_layer.update()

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

    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 32
    scene.render.resolution_x = 960
    scene.render.resolution_y = 720
    scene.view_settings.view_transform = "AgX"

    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = (0.022, 0.028, 0.042, 1.0)
        bg.inputs[1].default_value = 0.75

    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=4.5, depth=0.04, location=(0, 0, -0.02))
    floor = bpy.context.active_object
    fmat = bpy.data.materials.new("StudioFloor")
    fmat.use_nodes = True
    fbsdf = fmat.node_tree.nodes.get("Principled BSDF")
    fbsdf.inputs["Base Color"].default_value = (0.075, 0.08, 0.095, 1.0)
    fbsdf.inputs["Roughness"].default_value = 0.50
    floor.data.materials.append(fmat)

    for lname, lpos, lcol, lenergy, lsize in [
        ("KeyLight", (4.0, -3.5, 4.8), (1.0, 0.92, 0.80), 620.0, 1.8),
        ("RimLight", (-3.8, 3.8, 4.0), (0.35, 0.78, 1.0), 420.0, 1.6),
        ("FillLight", (-2.6, -2.8, 2.0), (1.0, 0.64, 0.32), 200.0, 1.4),
    ]:
        ldata = bpy.data.lights.new(lname, type="AREA")
        ldata.color = lcol
        ldata.energy = lenergy
        ldata.size = lsize
        lobj = bpy.data.objects.new(lname, ldata)
        bpy.context.collection.objects.link(lobj)
        lobj.location = lpos
        lobj.rotation_euler = (Vector(cam_target) - Vector(lpos)).to_track_quat("-Z", "Y").to_euler()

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
    ap = argparse.ArgumentParser(description="Build Phase D PBR GLB assets in headless Blender")
    ap.add_argument("--out-dir", default=str(REPO_ROOT / "pack" / "models"), help="Output directory for .glb files")
    ap.add_argument("--qa-dir", default=None, help="Optional output directory for Cycles studio QA renders")
    args = ap.parse_args(argv)
    OUT_DIR = args.out_dir
    QA_DIR = args.qa_dir
    os.makedirs(OUT_DIR, exist_ok=True)
    if QA_DIR:
        os.makedirs(QA_DIR, exist_ok=True)
    build_swoop_racer()
    build_swoop_kiosk()
    build_flight_deck()


if __name__ == "__main__":
    main()
