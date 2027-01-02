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
import struct
import sys
import tempfile
import zlib
from pathlib import Path
import bpy
import bmesh
import numpy as np
from mathutils import Matrix, Vector, Euler

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = str(REPO_ROOT / "pack" / "models")
QA_DIR = None
_TEX_TMP_DIR: Path | None = None


def _save_png(path: Path, arr: np.ndarray) -> None:
    arr_u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.uint8)
    h, w, c = arr_u8.shape
    raw = np.concatenate([np.zeros((h, 1), dtype=np.uint8), arr_u8.reshape(h, w * c)], axis=1).tobytes()
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)
    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6 if c == 4 else 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))


def make_pbr_image_np(name: str, arr: np.ndarray, non_color: bool = False):
    assert _TEX_TMP_DIR is not None
    p = _TEX_TMP_DIR / f"{name}.png"
    _save_png(p, np.clip(arr, 0.0, 1.0))
    img = bpy.data.images.load(str(p), check_existing=False)
    img.name = name
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pack()
    return img


def np_fbm(size: int, freq: int, seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    out = np.zeros((size, size), dtype=np.float32)
    amp, norm = 0.55, 0.0
    for k, mult in enumerate((1, 2, 4)):
        f = max(2, freq * mult)
        grid = rng.random((f, f), dtype=np.float32)
        ys = np.linspace(0.0, f, size, endpoint=False, dtype=np.float32)
        xs = np.linspace(0.0, f, size, endpoint=False, dtype=np.float32)
        y0 = np.floor(ys).astype(np.int32) % f
        x0 = np.floor(xs).astype(np.int32) % f
        y1 = (y0 + 1) % f
        x1 = (x0 + 1) % f
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00, v10 = grid[y0[:, None], x0[None, :]], grid[y0[:, None], x1[None, :]]
        v01, v11 = grid[y1[:, None], x0[None, :]], grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.52
    return out / max(norm, 1e-6)


def height_to_normal_np(height: np.ndarray, strength: float = 2.8) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1), 0.0, 1.0).astype(np.float32)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for img in list(bpy.data.images):
        bpy.data.images.remove(img)
    for mat in list(bpy.data.materials):
        bpy.data.materials.remove(mat)


def build_material_np(name: str, base_rgb: np.ndarray, mr_rgb: np.ndarray, height: np.ndarray, emit_rgb: np.ndarray | None = None, emit_strength: float = 0.72, norm_strength: float = 2.8):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_base = nt.nodes.new("ShaderNodeTexImage")
    tex_base.image = make_pbr_image_np(f"{name}_base", base_rgb, non_color=False)
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])

    tex_mr = nt.nodes.new("ShaderNodeTexImage")
    tex_mr.image = make_pbr_image_np(f"{name}_mr", mr_rgb, non_color=True)
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(tex_mr.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    tex_n = nt.nodes.new("ShaderNodeTexImage")
    tex_n.image = make_pbr_image_np(f"{name}_norm", height_to_normal_np(height, norm_strength), non_color=True)
    nmap = nt.nodes.new("ShaderNodeNormalMap")
    nmap.inputs["Strength"].default_value = 1.0
    nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
    nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    if emit_rgb is not None:
        tex_e = nt.nodes.new("ShaderNodeTexImage")
        tex_e.image = make_pbr_image_np(f"{name}_emit", emit_rgb, non_color=False)
        nt.links.new(tex_e.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = min(float(emit_strength), 0.72)

    return mat


def make_shared_materials(prefix):
    # Weathered 512x512 ancient Sith Nathema/Korriban stone, tarnished bronze, and bloom-safe ritual glow.
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / float(S)
    n8 = np_fbm(S, 8, 701)
    n10 = np_fbm(S, 10, 709)
    n12 = np_fbm(S, 12, 719)
    n14 = np_fbm(S, 14, 727)
    n6 = np_fbm(S, 6, 733)

    flute = (np.abs((xx * 8.0) % 1.0 - 0.5) < 0.04).astype(np.float32)
    obs_base = np.stack([0.075 + 0.055 * n8 + 0.025 * flute, 0.072 + 0.048 * n8, 0.092 + 0.060 * n8], axis=-1)
    obs_mr = np.stack([np.clip(0.84 + 0.16 * n10, 0.50, 1.0), np.clip(0.46 + 0.22 * n10, 0.26, 0.84), np.clip(0.12 + 0.10 * flute, 0.06, 0.30)], axis=-1)
    mat_obsidian = build_material_np(f"{prefix}_obsidian", obs_base, obs_mr, np.clip(0.42 + 0.36 * n10 + 0.22 * flute, 0.0, 1.0), norm_strength=3.0)

    gold_base = np.stack([0.46 + 0.14 * n12, 0.34 + 0.10 * n12, 0.14 + 0.05 * n12], axis=-1)
    gold_mr = np.stack([np.clip(0.86 + 0.14 * n12, 0.55, 1.0), np.clip(0.32 + 0.22 * n12, 0.18, 0.68), np.clip(0.76 + 0.14 * (1.0 - n12), 0.55, 0.94)], axis=-1)
    mat_gold = build_material_np(f"{prefix}_sith_gold", gold_base, gold_mr, np.clip(0.40 + 0.40 * n12 + 0.18 * flute, 0.0, 1.0), norm_strength=2.8)

    steel_base = np.stack([0.16 + 0.07 * n10, 0.15 + 0.07 * n10, 0.18 + 0.08 * n10], axis=-1)
    steel_mr = np.stack([np.clip(0.85 + 0.15 * n10, 0.50, 1.0), np.clip(0.38 + 0.20 * n10, 0.20, 0.72), np.clip(0.70 + 0.16 * (1.0 - n10), 0.48, 0.92)], axis=-1)
    mat_steel = build_material_np(f"{prefix}_dark_steel", steel_base, steel_mr, np.clip(0.45 + 0.40 * n10, 0.0, 1.0), norm_strength=2.8)

    vio_base = np.stack([0.42 + 0.18 * n6, 0.14 + 0.12 * n8, 0.66 + 0.18 * n6], axis=-1)
    vio_mr = np.stack([np.clip(0.86 + 0.14 * n8, 0.60, 1.0), np.clip(0.16 + 0.26 * (1.0 - n6), 0.10, 0.56), np.clip(0.08 + 0.16 * n8, 0.04, 0.30)], axis=-1)
    vio_em = np.stack([0.52 + 0.28 * n6, 0.14 + 0.18 * n8, 0.78 + 0.14 * n6], axis=-1)
    mat_rift_violet = build_material_np(f"{prefix}_rift_violet", vio_base, vio_mr, np.clip(0.35 + 0.45 * n6 + 0.20 * n8, 0.0, 1.0), emit_rgb=vio_em, emit_strength=0.72, norm_strength=2.8)

    crim_base = np.stack([0.66 + 0.18 * n8, 0.12 + 0.10 * n8, 0.16 + 0.10 * n8], axis=-1)
    crim_mr = np.stack([np.clip(0.84 + 0.16 * n8, 0.58, 1.0), np.clip(0.16 + 0.26 * (1.0 - n8), 0.10, 0.54), np.clip(0.08 + 0.18 * n8, 0.04, 0.32)], axis=-1)
    crim_em = np.stack([0.84 + 0.12 * n8, 0.14 + 0.16 * n8, 0.18 + 0.14 * n8], axis=-1)
    mat_crimson = build_material_np(f"{prefix}_crimson_glow", crim_base, crim_mr, np.clip(0.35 + 0.45 * n8 + 0.20 * n12, 0.0, 1.0), emit_rgb=crim_em, emit_strength=0.72, norm_strength=2.8)

    void_base = np.stack([0.020 + 0.025 * n12, 0.014 + 0.018 * n12, 0.036 + 0.040 * n12], axis=-1)
    void_mr = np.stack([np.clip(0.82 + 0.18 * n12, 0.55, 1.0), np.clip(0.12 + 0.24 * n12, 0.08, 0.48), np.clip(0.16 + 0.22 * (1.0 - n12), 0.08, 0.46)], axis=-1)
    void_em = np.stack([0.14 * n12, 0.03 * n12, 0.30 * n12], axis=-1)
    mat_void = build_material_np(f"{prefix}_void_core", void_base, void_mr, np.clip(0.40 + 0.45 * n12, 0.0, 1.0), emit_rgb=void_em, emit_strength=0.68, norm_strength=2.6)

    weave = (np.sin(xx * math.tau * 48.0) * np.sin(yy * math.tau * 48.0)) * 0.5 + 0.5
    vel_base = np.stack([0.26 + 0.07 * n14, 0.045 + 0.022 * n14, 0.065 + 0.028 * n14], axis=-1)
    vel_mr = np.stack([np.clip(0.82 + 0.18 * n14, 0.52, 1.0), np.clip(0.76 + 0.18 * (1.0 - weave * 0.4) * n14, 0.66, 0.96), np.full((S, S), 0.04, dtype=np.float32)], axis=-1)
    mat_velvet = build_material_np(f"{prefix}_imp_velvet", vel_base, vel_mr, np.clip(0.40 + 0.32 * weave + 0.24 * n14, 0.0, 1.0), norm_strength=3.0)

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
        loops = list(face.loops)
        if len(loops) >= 3:
            area2 = 0.0
            for i in range(len(loops)):
                u0, v0 = loops[i][uv_layer].uv
                u1, v1 = loops[(i + 1) % len(loops)][uv_layer].uv
                area2 += u0 * v1 - u1 * v0
            if area2 < -1e-9:
                for loop in loops:
                    u, v = loop[uv_layer].uv
                    loop[uv_layer].uv = (-u, v)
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
    global OUT_DIR, QA_DIR, _TEX_TMP_DIR
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Phase C-2 PBR GLB assets in headless Blender")
    ap.add_argument("--out-dir", default=str(REPO_ROOT / "pack" / "models"), help="Output directory for .glb files")
    ap.add_argument("--qa-dir", default=None, help="Optional output directory for Cycles studio QA renders")
    ap.add_argument("--only", default="", help="Optional comma-separated stems to build (e.g. pr_emp_throne)")
    args = ap.parse_args(argv)
    OUT_DIR = args.out_dir
    QA_DIR = args.qa_dir
    only_set = {s.strip() for s in args.only.split(",") if s.strip()}
    os.makedirs(OUT_DIR, exist_ok=True)
    if QA_DIR:
        os.makedirs(QA_DIR, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pr_phase_c_tex_") as td:
        _TEX_TMP_DIR = Path(td)
        if not only_set or "pr_dist_rift" in only_set:
            build_disturbance_rift()
        if not only_set or "pr_emp_throne" in only_set:
            build_emperor_throne()


if __name__ == "__main__":
    main()
