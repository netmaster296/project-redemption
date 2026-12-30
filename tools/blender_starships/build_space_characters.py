"""
Project Redemption — Headless Blender 4.5 + MPFB2 (CC0) + AMD RX 7900 XTX HIP GPU Cycles-Baked
3D Character & Alien Sculpting Studio (`build_space_characters.py`)

Clean-room original 3951 BBY Star Wars character & alien 3D GLBs (LEGAL.md / PR-SCL v1.0)
combining CC0 MPFB2 anatomical human bases, rigs, photographic eyes/skins, and tailored garments
with bespoke sculpted Star Wars alien heads, lekku, hammerhead necks, beskar armor, coats,
bandoliers, blasters, lightsabers, and assassin/interrogation droid chassis!

Builds and exports 12 richly sculpted, photoreal, Cycles-baked PBR `.glb` models +
`characters_manifest.json` into `assets/space_characters/`:
  1.  `char_trandoshan_captain.glb`  — Capt. Skarrk Vess / Sssk-Mor (1.98m Trandoshan pirate captain)
  2.  `char_aqualish_pirate.glb`     — Gorrak "Tusk" Bral / Capt. Vorko Drell (1.84m Aqualish enforcer)
  3.  `char_twilek_chemist.glb`      — Vexla Ryn (1.72m Twi'lek syndicate chemist with draped lekku)
  4.  `char_duros_pilot.glb`         — Tarnis Krell (1.82m Duros navigator with luminous crimson eyes)
  5.  `char_ithorian_deckhand.glb`   — Boro-Lin (1.96m Ithorian dockhand with curved hammerhead neck)
  6.  `char_human_crew.glb`          — Jekka Noll (1.75m Republic freighter mechanic with goggles & tool belt)
  7.  `char_exile.glb`               — Jedi Exile (1.78m hooded-down layered Jedi robes + lightsaber hilt)
  8.  `char_hk47.glb`                — HK-47 (1.85m rusted-crimson assassin droid + heavy blaster rifle)
  9.  `char_tsf_officer.glb`         — TSF Inspector Varek (1.80m armored Republic uniform + datapad)
  10. `char_mandalorian.glb`         — Mandalore / Kelborn (1.88m Neo-Crusader beskar armor & T-visor)
  11. `char_goto_droid.glb`          — G0-T0 (1.45m hovering obsidian/chrome interrogation sphere)
  12. `char_companion_scoundrel.glb` — Atton Rand (1.80m ribbed mustard-tan/oxblood spacer flight jacket)

Coordinate Convention (100% right-handed Y-up glTF matching `space_boarding.rs` via `export_yup=True`):
  Engine +X = Character Left (Viewer Right when facing camera)  -> Blender +X -> glTF +X
  Engine -X = Character Right (Primary weapon hand)             -> Blender -X -> glTF -X
  Engine +Y = Up (Boot soles grounded cleanly at Y = 0.000)     -> Blender +Z -> glTF +Y
  Engine +Z = Forward (Face, eyes, chest, toes, weapons!)       -> Blender -Y -> glTF +Z
  (Exact native alignment with MPFB2 `-Y` forward, `+Z` up!)

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/blender_starships/build_space_characters.py -- --out assets/space_characters --res 1024
"""

import argparse
import json
import math
import os
import sys
import time

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import bmesh
import bpy
from mathutils import Euler, Matrix, Quaternion, Vector

from build_hero_ships import (
    apply_all_modifiers,
    bm_cylinder_between,
    bm_loft_rings,
    make_emissive_material as _raw_make_emissive_material,
    make_obj,
    reset_scene,
    set_sharp_auto_smooth,
    srgb_to_lin,
)


def make_emissive_material(name, rgb, strength=2.5):
    m = _raw_make_emissive_material(name, rgb, strength)
    m.use_fake_user = True
    return m

# CC0 MakeHuman Plugin For Blender 2 (MPFB2) bundled inside Blender 4.5
from bl_ext.blender_org.mpfb.services.assetservice import AssetService
from bl_ext.blender_org.mpfb.services.humanservice import HumanService
from bl_ext.blender_org.mpfb.services.targetservice import TargetService


# ================================================================================================
# 1. COORDINATE SYSTEM & SOLID GEOMETRY / ORGANIC SCULPTING ENGINE (ENGINE Y-UP, +Z FORWARD)
# ================================================================================================

def e2b(x, y, z):
    """Proper right-handed rotation: Engine Y-up `(ex, ey, ez)` -> Blender Z-up `(ex, -ez, ey)`."""
    return Vector((float(x), -float(z), float(y)))


def b2e(v):
    """Inverse: Blender Z-up `(bx, by, bz)` -> Engine Y-up `(bx, bz, -by)`."""
    return Vector((v.x, v.z, -v.y))


def v_e2b(v):
    return Vector((v.x, -v.z, v.y))


def rot_e_mat3(rot_e):
    pitch, yaw, roll = rot_e
    return (
        Matrix.Rotation(yaw, 3, "Y")
        @ Matrix.Rotation(pitch, 3, "X")
        @ Matrix.Rotation(roll, 3, "Z")
    )


def rot_e_to_blender_mat4(rot_e):
    ex_m = rot_e_mat3(rot_e)
    bx = v_e2b(ex_m @ Vector((1.0, 0.0, 0.0)))
    by = v_e2b(ex_m @ Vector((0.0, 0.0, -1.0)))
    bz = v_e2b(ex_m @ Vector((0.0, 1.0, 0.0)))
    return Matrix((
        (bx.x, by.x, bz.x, 0.0),
        (bx.y, by.y, bz.y, 0.0),
        (bx.z, by.z, bz.z, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ))


def gauss(x, x0, s):
    d = (x - x0) / s
    return math.exp(-0.5 * d * d)


def gauss3(x, y, z, x0, y0, z0, sx, sy, sz):
    return gauss(x, x0, sx) * gauss(y, y0, sy) * gauss(z, z0, sz)


def add_box_e(objs, name, center_e, half_size_e, rot_e=(0.0, 0.0, 0.0), mat=None, bevel_w=0.004, bevel_seg=2):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    rot_b = rot_e_to_blender_mat4(rot_e)
    scale_m = Matrix.Diagonal((half_size_e[0], half_size_e[2], half_size_e[1], 1.0))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=bevel_seg)
    objs.append(obj)
    return obj


def add_cyl_e(objs, name, p0_e, p1_e, r0, r1=None, segs=16, mat=None, bevel_w=0.0, smooth=True):
    if r1 is None:
        r1 = r0
    bm = bm_cylinder_between(e2b(*p0_e), e2b(*p1_e), r0, r1, segs=segs, cap=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=smooth, bevel_w=bevel_w, bevel_seg=1)
    objs.append(obj)
    return obj


def add_ellipsoid_e(objs, name, center_e, radii_e, rot_e=(0.0, 0.0, 0.0), mat=None, u_segs=20, v_segs=14):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=1.0)
    rot_b = rot_e_to_blender_mat4(rot_e)
    scale_m = Matrix.Diagonal((radii_e[0], radii_e[2], radii_e[1], 1.0))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def add_sculpt_loft_y(objs, name, stations, segs=24, mat=None, subsurf=0, harmonics=None, cap_start=True, cap_end=True):
    rings = []
    for idx, st in enumerate(stations):
        if len(st) == 5:
            cx, y, cz, rx, rz = st
            rz_f, rz_b = rz, rz
        else:
            cx, y, cz, rx, rz_f, rz_b = st
        ring = []
        for k in range(segs):
            a = 2.0 * math.pi * k / float(segs)
            ca, sa = math.cos(a), math.sin(a)
            rz_loc = rz_f if sa >= 0.0 else rz_b
            mul, dx_o, dz_o = (1.0, 0.0, 0.0)
            if harmonics is not None:
                mul, dx_o, dz_o = harmonics(idx, y, a)
            ex = cx + ca * rx * mul + dx_o
            ez = cz + sa * rz_loc * mul + dz_o
            ring.append(e2b(ex, y, ez))
        rings.append(ring)
    bm = bm_loft_rings(rings, cap_start=cap_start, cap_end=cap_end)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, subsurf=subsurf)
    objs.append(obj)
    return obj


def add_tube_path_e(objs, name, pts_e, radii, segs=16, mat=None, subsurf=0, cap_start=True, cap_end=True):
    pts = [e2b(*p) for p in pts_e]
    n_pts = len(pts)
    if n_pts < 2:
        return None
    if isinstance(radii, (int, float)):
        r_list = [(float(radii), float(radii))] * n_pts
    elif isinstance(radii, tuple) and len(radii) == 2 and isinstance(radii[0], (int, float)):
        r_list = [(float(radii[0]), float(radii[1]))] * n_pts
    else:
        r_list = [r if isinstance(r, tuple) else (float(r), float(r)) for r in radii]

    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((0.0, 1.0, 0.0)) if abs(t0.y) < 0.85 else Vector((1.0, 0.0, 0.0))
    u = t0.cross(ref).normalized()
    v = t0.cross(u).normalized()

    rings = []
    for i, p in enumerate(pts):
        if i == 0:
            t = t0
        elif i == n_pts - 1:
            t = (p - pts[-2]).normalized()
        else:
            t = (pts[i + 1] - pts[i - 1]).normalized()
        u = u - t * u.dot(t)
        if u.length_squared < 1e-6:
            ref2 = Vector((0.0, 1.0, 0.0)) if abs(t.y) < 0.85 else Vector((1.0, 0.0, 0.0))
            u = t.cross(ref2).normalized()
        else:
            u.normalize()
        v = t.cross(u).normalized()
        ru, rv = r_list[i]
        ring = []
        for k in range(segs):
            a = 2.0 * math.pi * k / float(segs)
            ring.append(p + u * (math.cos(a) * ru) + v * (math.sin(a) * rv))
        rings.append(ring)

    bm = bm_loft_rings(rings, cap_start=cap_start, cap_end=cap_end)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, subsurf=subsurf)
    objs.append(obj)
    return obj


def add_thick_draped_shell_e(objs, name, stations, a_start, a_end, segs_u, thickness, mat, fold_fn=None, subsurf=0):
    """Closed watertight curved 3D shell (capes, collars, armor bands) with ZERO single-sided backfaces."""
    bm = bmesh.new()
    n_s = len(stations)
    out_grid, in_grid = [], []
    for si, (cx, y, cz, rx, rz) in enumerate(stations):
        o_row, i_row = [], []
        for ui in range(segs_u + 1):
            frac = ui / float(segs_u)
            a = a_start + (a_end - a_start) * frac
            ca, sa = math.cos(a), math.sin(a)
            fold = fold_fn(si, frac, a) if fold_fn is not None else 0.0
            ro_x, ro_z = rx + fold + thickness * 0.5, rz + fold + thickness * 0.5
            ri_x, ri_z = max(0.012, rx + fold - thickness * 0.5), max(0.012, rz + fold - thickness * 0.5)
            o_row.append(bm.verts.new(e2b(cx + ca * ro_x, y, cz + sa * ro_z)))
            i_row.append(bm.verts.new(e2b(cx + ca * ri_x, y, cz + sa * ri_z)))
        out_grid.append(o_row)
        in_grid.append(i_row)

    for s in range(n_s - 1):
        for u in range(segs_u):
            bm.faces.new((out_grid[s][u], out_grid[s][u + 1], out_grid[s + 1][u + 1], out_grid[s + 1][u]))
            bm.faces.new((in_grid[s][u], in_grid[s + 1][u], in_grid[s + 1][u + 1], in_grid[s][u + 1]))
    for u in range(segs_u):
        bm.faces.new((out_grid[0][u], in_grid[0][u], in_grid[0][u + 1], out_grid[0][u + 1]))
        bm.faces.new((out_grid[-1][u], out_grid[-1][u + 1], in_grid[-1][u + 1], in_grid[-1][u]))
    if abs((a_end - a_start) - 2.0 * math.pi) > 1e-3:
        for s in range(n_s - 1):
            bm.faces.new((out_grid[s][0], out_grid[s + 1][0], in_grid[s + 1][0], in_grid[s][0]))
            bm.faces.new((out_grid[s][-1], in_grid[s][-1], in_grid[s + 1][-1], out_grid[s + 1][-1]))
    else:
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0004)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, subsurf=subsurf)
    objs.append(obj)
    return obj


def add_curved_plate_e(objs, name, center_e, rx, ry, rz, a_span, y_span, thickness, rot_e=(0, 0, 0), mat=None, segs_u=12, segs_v=8):
    bm = bmesh.new()
    out_g, in_g = [], []
    for vi in range(segs_v + 1):
        vf = vi / float(segs_v)
        phi = -y_span * 0.5 + y_span * vf
        cp, sp = math.cos(phi), math.sin(phi)
        o_r, i_r = [], []
        for ui in range(segs_u + 1):
            uf = ui / float(segs_u)
            th = math.pi * 0.5 - a_span * 0.5 + a_span * uf
            ct, st = math.cos(th), math.sin(th)
            nx, ny, nz = ct * cp, sp, st * cp
            px, py, pz = rx * nx, ry * ny, rz * nz
            o_r.append(bm.verts.new(e2b(px + nx * thickness * 0.5, py + ny * thickness * 0.5, pz + nz * thickness * 0.5)))
            i_r.append(bm.verts.new(e2b(px - nx * thickness * 0.5, py - ny * thickness * 0.5, pz - nz * thickness * 0.5)))
        out_g.append(o_r)
        in_g.append(i_r)
    for v in range(segs_v):
        for u in range(segs_u):
            bm.faces.new((out_g[v][u], out_g[v][u + 1], out_g[v + 1][u + 1], out_g[v + 1][u]))
            bm.faces.new((in_g[v][u], in_g[v + 1][u], in_g[v + 1][u + 1], in_g[v][u + 1]))
    for u in range(segs_u):
        bm.faces.new((out_g[0][u], in_g[0][u], in_g[0][u + 1], out_g[0][u + 1]))
        bm.faces.new((out_g[-1][u], out_g[-1][u + 1], in_g[-1][u + 1], in_g[-1][u]))
    for v in range(segs_v):
        bm.faces.new((out_g[v][0], out_g[v + 1][0], in_g[v + 1][0], in_g[v][0]))
        bm.faces.new((out_g[v][-1], in_g[v][-1], in_g[v + 1][-1], out_g[v + 1][-1]))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_e_to_blender_mat4(rot_e)
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def sculpt_head_mesh(name, center_e, rx, ry, rz, deform_fn, mat, u_segs=42, v_segs=30):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=1.0)
    cx, cy, cz = center_e
    for v in bm.verts:
        nx, ny, nz = v.co.x, v.co.z, -v.co.y
        px, py, pz = nx * rx, ny * ry, nz * rz
        dx, dy, dz = deform_fn(nx, ny, nz, px, py, pz)
        v.co = e2b(cx + px + dx, cy + py + dy, cz + pz + dz)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return make_obj(name, bm, mat, smooth=True)


# ================================================================================================
# 2. PHOTOREAL CYCLES PBR CHARACTER MATERIAL LIBRARY (ENHANCED WITH MPFB TEXTURE SUPPORT!)
# ================================================================================================

def make_char_pbr_mat(
    name,
    base_rgb,
    alt_rgb,
    rough=0.52,
    metal=0.05,
    bevel_rad=0.004,
    ao_dist=0.18,
    grain_scale=32.0,
    bump_str=0.16,
    wear_amt=0.12,
    crevice_dark=0.52,
    crev_rgb=(0.06, 0.05, 0.045),
    wear_rgb=(0.74, 0.76, 0.80),
    pattern="noise",
    aniso=(1.0, 1.0, 1.0),
):
    mat = bpy.data.materials.new(name)
    mat.use_fake_user = True
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tc = nt.nodes.new("ShaderNodeTexCoord")
    geom = nt.nodes.new("ShaderNodeNewGeometry")

    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    map_g = nt.nodes.new("ShaderNodeMapping")
    map_g.inputs["Scale"].default_value = aniso
    nt.links.new(tc.outputs["Object"], map_g.inputs["Vector"])

    n1 = nt.nodes.new("ShaderNodeTexNoise")
    n1.inputs["Scale"].default_value = grain_scale * 0.45
    n1.inputs["Detail"].default_value = 9.0
    n1.inputs["Roughness"].default_value = 0.62
    nt.links.new(map_g.outputs["Vector"], n1.inputs["Vector"])

    n2 = nt.nodes.new("ShaderNodeTexNoise")
    n2.inputs["Scale"].default_value = grain_scale * 2.4
    n2.inputs["Detail"].default_value = 7.0
    n2.inputs["Roughness"].default_value = 0.56
    nt.links.new(map_g.outputs["Vector"], n2.inputs["Vector"])

    height_sock = n2.outputs["Fac"]
    pat_tint_sock = n1.outputs["Fac"]

    if pattern == "scales":
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.feature = "DISTANCE_TO_EDGE"
        vor.inputs["Scale"].default_value = grain_scale * 2.4
        nt.links.new(map_g.outputs["Vector"], vor.inputs["Vector"])
        ramp = nt.nodes.new("ShaderNodeValToRGB")
        ramp.color_ramp.elements[0].position = 0.0
        ramp.color_ramp.elements[0].color = (0.04, 0.04, 0.04, 1.0)
        ramp.color_ramp.elements[1].position = 0.20
        ramp.color_ramp.elements[1].color = (1.0, 1.0, 1.0, 1.0)
        nt.links.new(vor.outputs["Distance"], ramp.inputs["Fac"])
        mix_sc = nt.nodes.new("ShaderNodeMix")
        mix_sc.data_type = "FLOAT"
        mix_sc.inputs["Factor"].default_value = 0.72
        nt.links.new(n1.outputs["Fac"], mix_sc.inputs["A"])
        nt.links.new(ramp.outputs["Color"], mix_sc.inputs["B"])
        height_sock = ramp.outputs["Color"]
        pat_tint_sock = mix_sc.outputs["Result"]
    elif pattern == "leather":
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.feature = "F1"
        vor.inputs["Scale"].default_value = grain_scale * 3.8
        nt.links.new(map_g.outputs["Vector"], vor.inputs["Vector"])
        mix_l = nt.nodes.new("ShaderNodeMix")
        mix_l.data_type = "FLOAT"
        mix_l.inputs["Factor"].default_value = 0.52
        nt.links.new(n2.outputs["Fac"], mix_l.inputs["A"])
        nt.links.new(vor.outputs["Distance"], mix_l.inputs["B"])
        height_sock = mix_l.outputs["Result"]
    elif pattern == "cloth":
        w1 = nt.nodes.new("ShaderNodeTexWave")
        w1.wave_type = "BANDS"
        w1.bands_direction = "X"
        w1.inputs["Scale"].default_value = grain_scale * 2.8
        w1.inputs["Distortion"].default_value = 1.4
        nt.links.new(map_g.outputs["Vector"], w1.inputs["Vector"])
        w2 = nt.nodes.new("ShaderNodeTexWave")
        w2.wave_type = "BANDS"
        w2.bands_direction = "Z"
        w2.inputs["Scale"].default_value = grain_scale * 2.8
        w2.inputs["Distortion"].default_value = 1.4
        nt.links.new(map_g.outputs["Vector"], w2.inputs["Vector"])
        wv = nt.nodes.new("ShaderNodeMath")
        wv.operation = "MULTIPLY"
        nt.links.new(w1.outputs["Fac"], wv.inputs[0])
        nt.links.new(w2.outputs["Fac"], wv.inputs[1])
        mix_c = nt.nodes.new("ShaderNodeMix")
        mix_c.data_type = "FLOAT"
        mix_c.inputs["Factor"].default_value = 0.62
        nt.links.new(n2.outputs["Fac"], mix_c.inputs["A"])
        nt.links.new(wv.outputs[0], mix_c.inputs["B"])
        height_sock = mix_c.outputs["Result"]
    elif pattern == "wrinkles":
        w1 = nt.nodes.new("ShaderNodeTexWave")
        w1.wave_type = "BANDS"
        w1.bands_direction = "Z"
        w1.inputs["Scale"].default_value = grain_scale * 0.9
        w1.inputs["Distortion"].default_value = 6.5
        nt.links.new(map_g.outputs["Vector"], w1.inputs["Vector"])
        mix_w = nt.nodes.new("ShaderNodeMix")
        mix_w.data_type = "FLOAT"
        mix_w.inputs["Factor"].default_value = 0.58
        nt.links.new(n2.outputs["Fac"], mix_w.inputs["A"])
        nt.links.new(w1.outputs["Fac"], mix_w.inputs["B"])
        height_sock = mix_w.outputs["Result"]
    elif pattern == "brushed":
        map_g.inputs["Scale"].default_value = (aniso[0] * 1.0, aniso[1] * 6.5, aniso[2] * 1.0)

    col_mix = nt.nodes.new("ShaderNodeMix")
    col_mix.data_type = "RGBA"
    col_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
    col_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
    nt.links.new(pat_tint_sock, col_mix.inputs["Factor"])

    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    crev_pow = nt.nodes.new("ShaderNodeMath")
    crev_pow.operation = "MULTIPLY"
    crev_pow.use_clamp = True
    crev_pow.inputs[1].default_value = crevice_dark
    nt.links.new(inv_ao.outputs[0], crev_pow.inputs[0])

    crev_mix = nt.nodes.new("ShaderNodeMix")
    crev_mix.data_type = "RGBA"
    crev_mix.inputs["B"].default_value = (*srgb_to_lin(crev_rgb), 1.0)
    nt.links.new(crev_pow.outputs[0], crev_mix.inputs["Factor"])
    nt.links.new(col_mix.outputs["Result"], crev_mix.inputs["A"])

    pt_rng = nt.nodes.new("ShaderNodeMapRange")
    pt_rng.clamp = True
    pt_rng.inputs["From Min"].default_value = 0.514
    pt_rng.inputs["From Max"].default_value = 0.578
    pt_rng.inputs["To Min"].default_value = 0.0
    pt_rng.inputs["To Max"].default_value = wear_amt
    nt.links.new(geom.outputs["Pointiness"], pt_rng.inputs["Value"])

    wear_fac = nt.nodes.new("ShaderNodeMath")
    wear_fac.operation = "MULTIPLY"
    wear_fac.use_clamp = True
    nt.links.new(pt_rng.outputs["Result"], wear_fac.inputs[0])
    nt.links.new(n2.outputs["Fac"], wear_fac.inputs[1])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin(wear_rgb), 1.0)
    nt.links.new(wear_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(crev_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    r_rng = nt.nodes.new("ShaderNodeMapRange")
    r_rng.clamp = True
    r_rng.inputs["From Min"].default_value = 0.25
    r_rng.inputs["From Max"].default_value = 0.78
    r_rng.inputs["To Min"].default_value = max(0.08, rough - 0.10)
    r_rng.inputs["To Max"].default_value = min(0.94, rough + 0.10)
    nt.links.new(n1.outputs["Fac"], r_rng.inputs["Value"])

    r_crev = nt.nodes.new("ShaderNodeMix")
    r_crev.data_type = "FLOAT"
    r_crev.inputs["B"].default_value = min(0.94, rough + 0.22)
    nt.links.new(crev_pow.outputs[0], r_crev.inputs["Factor"])
    nt.links.new(r_rng.outputs["Result"], r_crev.inputs["A"])

    r_out = nt.nodes.new("ShaderNodeMix")
    r_out.name = "ILM_ROUGH"
    r_out.data_type = "FLOAT"
    r_out.inputs["B"].default_value = max(0.16, rough * 0.45)
    nt.links.new(wear_fac.outputs[0], r_out.inputs["Factor"])
    nt.links.new(r_crev.outputs["Result"], r_out.inputs["A"])
    nt.links.new(r_out.outputs["Result"], bsdf.inputs["Roughness"])

    m_base = nt.nodes.new("ShaderNodeMix")
    m_base.data_type = "FLOAT"
    m_base.inputs["A"].default_value = metal
    m_base.inputs["B"].default_value = max(0.0, metal * 0.25)
    nt.links.new(crev_pow.outputs[0], m_base.inputs["Factor"])

    m_out = nt.nodes.new("ShaderNodeMix")
    m_out.name = "ILM_METAL"
    m_out.data_type = "FLOAT"
    m_out.inputs["B"].default_value = 0.88 if metal > 0.25 else metal
    nt.links.new(wear_fac.outputs[0], m_out.inputs["Factor"])
    nt.links.new(m_base.outputs["Result"], m_out.inputs["A"])
    nt.links.new(m_out.outputs["Result"], bsdf.inputs["Metallic"])

    bev = nt.nodes.new("ShaderNodeBevel")
    bev.samples = 4
    bev.inputs["Radius"].default_value = bevel_rad

    bmp = nt.nodes.new("ShaderNodeBump")
    bmp.inputs["Strength"].default_value = bump_str
    bmp.inputs["Distance"].default_value = 0.0032
    nt.links.new(height_sock, bmp.inputs["Height"])
    nt.links.new(bev.outputs["Normal"], bmp.inputs["Normal"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def upgrade_mpfb_textured_mat(mat, rough=0.48, metal=0.0, tint_rgb=None, tint_fac=0.0, hue_shift=0.5, sat_mul=1.0, val_mul=1.0, ao_dist=0.14, bump_str=0.08, src_uv="UVMap"):
    """
    Upgrades an existing MPFB2 photographic texture material (skin, high-poly eyes, clothes) so:
      1. Its original image texture ALWAYS reads from `src_uv` (never overwritten by `BAKE_UV`!)
      2. It supports optional clean tinting/hue-shift (e.g., violet-blue Twi'lek skin retaining full
         photographic pores/eyebrows/lips, or blue/hazel eyes!)
      3. It exposes `ILM_ALBEDO`, `ILM_AO`, `ILM_ROUGH`, `ILM_METAL` for our exact 2-zone GPU baker!
    """
    if mat is None or not mat.use_nodes:
        return
    nt = mat.node_tree
    bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
    out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
    if bsdf is None or out is None:
        return

    # Find original diffuse texture image node (if any) and lock it to `src_uv`
    tex_node = next((n for n in nt.nodes if n.type == "TEX_IMAGE" and n.image is not None), None)
    if tex_node is None:
        return

    uv_n = nt.nodes.new("ShaderNodeUVMap")
    uv_n.uv_map = src_uv
    nt.links.new(uv_n.outputs["UV"], tex_node.inputs["Vector"])

    # Hue/Sat/Value adjustment
    hsv = nt.nodes.new("ShaderNodeHueSaturation")
    hsv.inputs["Hue"].default_value = hue_shift
    hsv.inputs["Saturation"].default_value = sat_mul
    hsv.inputs["Value"].default_value = val_mul
    nt.links.new(tex_node.outputs["Color"], hsv.inputs["Color"])

    color_sock = hsv.outputs["Color"]

    # Optional artistic Star Wars color tint (e.g., violet-blue Twi'lek or cobalt TSF uniform)
    if tint_rgb is not None and tint_fac > 0.001:
        t_mix = nt.nodes.new("ShaderNodeMix")
        t_mix.data_type = "RGBA"
        t_mix.blend_type = "COLOR" if tint_fac < 0.99 else "MIX"
        t_mix.inputs["Factor"].default_value = tint_fac
        t_mix.inputs["B"].default_value = (*srgb_to_lin(tint_rgb), 1.0)
        nt.links.new(color_sock, t_mix.inputs["A"])
        color_sock = t_mix.outputs["Result"]

    # Ray-traced close-range AO
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    ao_mix = nt.nodes.new("ShaderNodeMix")
    ao_mix.name = "ILM_ALBEDO"
    ao_mix.data_type = "RGBA"
    ao_mix.blend_type = "MULTIPLY"
    ao_mix.inputs["Factor"].default_value = 0.28
    nt.links.new(color_sock, ao_mix.inputs["A"])
    nt.links.new(ao.outputs["AO"], ao_mix.inputs["B"])
    nt.links.new(ao_mix.outputs["Result"], bsdf.inputs["Base Color"])

    # Roughness & Metallic outputs for ORM bake
    r_n = nt.nodes.new("ShaderNodeMix")
    r_n.name = "ILM_ROUGH"
    r_n.data_type = "FLOAT"
    r_n.inputs["Factor"].default_value = 0.0
    r_n.inputs["A"].default_value = rough
    nt.links.new(r_n.outputs["Result"], bsdf.inputs["Roughness"])

    m_n = nt.nodes.new("ShaderNodeMix")
    m_n.name = "ILM_METAL"
    m_n.data_type = "FLOAT"
    m_n.inputs["Factor"].default_value = 0.0
    m_n.inputs["A"].default_value = metal
    nt.links.new(m_n.outputs["Result"], bsdf.inputs["Metallic"])

    if bump_str > 0.005:
        tc = nt.nodes.new("ShaderNodeTexCoord")
        ns = nt.nodes.new("ShaderNodeTexNoise")
        ns.inputs["Scale"].default_value = 85.0
        ns.inputs["Detail"].default_value = 6.0
        nt.links.new(tc.outputs["Object"], ns.inputs["Vector"])
        bmp = nt.nodes.new("ShaderNodeBump")
        bmp.inputs["Strength"].default_value = bump_str
        bmp.inputs["Distance"].default_value = 0.0022
        nt.links.new(ns.outputs["Fac"], bmp.inputs["Height"])
        nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])


def make_common_mats():
    return {
        "gunmetal": make_char_pbr_mat(
            "Char_Gunmetal", (0.28, 0.30, 0.34), (0.17, 0.19, 0.22),
            rough=0.34, metal=0.82, bevel_rad=0.004, grain_scale=28.0, bump_str=0.14, wear_amt=0.40, pattern="brushed",
        ),
        "chrome": make_char_pbr_mat(
            "Char_BrushedChrome", (0.80, 0.82, 0.86), (0.64, 0.68, 0.74),
            rough=0.22, metal=0.92, bevel_rad=0.003, grain_scale=36.0, bump_str=0.08, wear_amt=0.18, pattern="brushed",
        ),
        "brass": make_char_pbr_mat(
            "Char_WeatheredBrass", (0.72, 0.54, 0.26), (0.50, 0.36, 0.16),
            rough=0.30, metal=0.84, bevel_rad=0.003, grain_scale=30.0, bump_str=0.10, wear_amt=0.28, pattern="brushed",
        ),
        "leather_dark": make_char_pbr_mat(
            "Char_LeatherDark", (0.24, 0.16, 0.12), (0.16, 0.10, 0.075),
            rough=0.48, metal=0.04, bevel_rad=0.005, grain_scale=26.0, bump_str=0.18, wear_amt=0.26,
            wear_rgb=(0.44, 0.32, 0.24), pattern="leather",
        ),
        "leather_brown": make_char_pbr_mat(
            "Char_LeatherBrown", (0.44, 0.27, 0.16), (0.30, 0.18, 0.10),
            rough=0.50, metal=0.04, bevel_rad=0.005, grain_scale=24.0, bump_str=0.20, wear_amt=0.28,
            wear_rgb=(0.64, 0.44, 0.28), pattern="leather",
        ),
        "boot_black": make_char_pbr_mat(
            "Char_BootBlack", (0.18, 0.17, 0.165), (0.12, 0.115, 0.11),
            rough=0.42, metal=0.08, bevel_rad=0.005, grain_scale=28.0, bump_str=0.16, wear_amt=0.24,
            wear_rgb=(0.36, 0.33, 0.30), pattern="leather",
        ),
        "cloth_dark": make_char_pbr_mat(
            "Char_ClothDark", (0.22, 0.24, 0.27), (0.15, 0.16, 0.19),
            rough=0.80, metal=0.02, bevel_rad=0.005, grain_scale=22.0, bump_str=0.20, wear_amt=0.08,
            wear_rgb=(0.34, 0.36, 0.39), pattern="cloth",
        ),
        "ivory": make_char_pbr_mat(
            "Char_IvoryBone", (0.88, 0.82, 0.68), (0.70, 0.62, 0.48),
            rough=0.34, metal=0.02, bevel_rad=0.003, grain_scale=26.0, bump_str=0.12, wear_amt=0.08,
            crev_rgb=(0.28, 0.22, 0.14), pattern="wrinkles",
        ),
        "eye_black": make_char_pbr_mat(
            "Char_EyeGlossBlack", (0.03, 0.034, 0.045), (0.015, 0.018, 0.025),
            rough=0.06, metal=0.15, bevel_rad=0.001, grain_scale=40.0, bump_str=0.02, wear_amt=0.0,
        ),
        "visor_obsidian": make_char_pbr_mat(
            "Char_VisorObsidian", (0.035, 0.040, 0.052), (0.020, 0.024, 0.034),
            rough=0.06, metal=0.52, bevel_rad=0.002, grain_scale=30.0, bump_str=0.02, wear_amt=0.04,
        ),
    }


# ================================================================================================
# 3. CC0 MPFB2 ANATOMICAL HUMAN FACTORY, EXACT WORLD-SPACE RIG POSER & GARMENT FINALIZER
# ================================================================================================

def find_mpfb_asset(category, stem):
    if category == "skins":
        items = AssetService.list_mhmat_assets("skins")
    else:
        items = AssetService.list_mhclo_assets(category)
    for p in items:
        if p.stem == stem:
            return str(p)
    raise ValueError(f"MPFB2 asset `{category}/{stem}` not found!")


def create_mpfb_actor(gender=0.5, age=0.45, muscle=0.55, weight=0.48, height=0.55, skin_stem="young_caucasian_male2", skin_tint=None, skin_tint_fac=0.0, skin_val=1.0, add_eyes=True, eye_hue=0.5, eye_sat=1.0, eye_val=1.0):
    """Creates a genuine CC0 anatomical MPFB2 human with `game_engine` rig, photographic skin & high-poly eyes."""
    md = TargetService.get_default_macro_info_dict()
    md["gender"] = float(gender)
    md["age"] = float(age)
    md["muscle"] = float(muscle)
    md["weight"] = float(weight)
    md["height"] = float(height)
    md["race"] = {"caucasian": 0.65, "asian": 0.25, "african": 0.10}

    human = HumanService.create_human(macro_detail_dict=md, mask_helpers=True, feet_on_ground=True)
    rig = HumanService.add_builtin_rig(human, "game_engine", import_weights=True)

    if skin_stem:
        HumanService.set_character_skin(find_mpfb_asset("skins", skin_stem), human, bodyproxy=None, skin_type="MAKESKIN", material_instances=False)
        if human.data.materials:
            upgrade_mpfb_textured_mat(
                human.data.materials[0], rough=0.48, metal=0.0,
                tint_rgb=skin_tint, tint_fac=skin_tint_fac, val_mul=skin_val, ao_dist=0.12, bump_str=0.06,
            )

    eyes_obj = None
    if add_eyes:
        eyes_obj = HumanService.add_mhclo_asset(
            find_mpfb_asset("eyes", "high-poly"), human,
            asset_type="Eyes", subdiv_levels=0, material_type="MAKESKIN",
            set_up_rigging=True, interpolate_weights=True,
        )
        if eyes_obj.data.materials:
            upgrade_mpfb_textured_mat(
                eyes_obj.data.materials[0], rough=0.08, metal=0.04,
                hue_shift=eye_hue, sat_mul=eye_sat, val_mul=eye_val, ao_dist=0.06, bump_str=0.0,
            )

    return human, rig, eyes_obj


def equip_mpfb_garment(human, category, stem, override_mat=None, tint_rgb=None, tint_fac=0.0, rough=0.72, metal=0.05, solidify_t=0.0045):
    """Equips an MPFB2 garment/hair onto the rigged human and tags solidify thickness for 0-backface export."""
    asset_type_map = {"clothes": "Clothes", "hair": "Hair", "eyes": "Eyes"}
    obj = HumanService.add_mhclo_asset(
        find_mpfb_asset(category, stem), human,
        asset_type=asset_type_map.get(category, "Clothes"),
        subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    if override_mat is not None:
        obj.data.materials.clear()
        obj.data.materials.append(override_mat)
    else:
        for m in obj.data.materials:
            upgrade_mpfb_textured_mat(m, rough=rough, metal=metal, tint_rgb=tint_rgb, tint_fac=tint_fac, ao_dist=0.16, bump_str=0.10)
    obj["pr_solidify"] = float(solidify_t)
    return obj


def aim_bone_e(rig, bone_name, target_dir_e, roll_deg=0.0):
    """Points a `game_engine` pose bone's length axis (+Y bone) exactly along `target_dir_e` (Engine Y-up!)."""
    pb = rig.pose.bones.get(bone_name)
    if pb is None:
        return
    bpy.context.view_layer.update()
    target_b = v_e2b(Vector(target_dir_e)).normalized()
    m_world = rig.matrix_world @ pb.matrix
    cur_b = (m_world.to_3x3() @ Vector((0.0, 1.0, 0.0))).normalized()
    dq = cur_b.rotation_difference(target_b)
    if abs(roll_deg) > 1e-3:
        dq = Quaternion(target_b, math.radians(roll_deg)) @ dq
    new_rot = dq.to_matrix().to_4x4() @ m_world.to_3x3().to_4x4()
    new_world = Matrix.Translation(m_world.translation) @ new_rot
    pb.matrix = rig.matrix_world.inverted() @ new_world
    bpy.context.view_layer.update()


def curl_fingers(rig, side="r", amount_deg=44.0):
    """Naturally curls all 4 fingers & thumb on left (`l`) or right (`r`) hand to grip a weapon/prop."""
    for fname in ("index", "middle", "ring", "pinky"):
        for seg, mul in (("01", 0.78), ("02", 1.15), ("03", 0.90)):
            pb = rig.pose.bones.get(f"{fname}_{seg}_{side}")
            if pb:
                pb.rotation_mode = "XYZ"
                pb.rotation_euler.z += math.radians(amount_deg * mul * (1.0 if side == "l" else -1.0))
                pb.rotation_euler.x += math.radians(amount_deg * 0.45 * mul)
    for seg, mul in (("01", 0.35), ("02", 0.55), ("03", 0.45)):
        pb = rig.pose.bones.get(f"thumb_{seg}_{side}")
        if pb:
            pb.rotation_mode = "XYZ"
            pb.rotation_euler.z += math.radians(amount_deg * mul * (-0.7 if side == "l" else 0.7))
    bpy.context.view_layer.update()


def pose_mpfb_stance(rig, stance="hero_relaxed"):
    """
    Poses the MPFB2 `game_engine` rig out of A-pose into natural heroic Star Wars stances!
    All directions expressed cleanly in Engine Y-up (`+X` left, `-X` right, `+Y` up, `+Z` forward).
    """
    # Subtle grounded heroic leg stance (slight left-foot forward contrapposto)
    aim_bone_e(rig, "thigh_l", (0.08, -0.99,  0.10))
    aim_bone_e(rig, "calf_l",  (0.03, -0.99, -0.04))
    aim_bone_e(rig, "thigh_r", (-0.09, -0.99, -0.07))
    aim_bone_e(rig, "calf_r",  (-0.04, -0.99, -0.05))
    aim_bone_e(rig, "spine_02", (0.0, 0.99, 0.04))

    if stance == "rifle_ready":
        # Two-handed tactical Star Wars blaster carbine held cleanly across torso!
        aim_bone_e(rig, "upperarm_r", (-0.24, -0.92,  0.28))
        aim_bone_e(rig, "lowerarm_r", ( 0.46,  0.14,  0.88))
        aim_bone_e(rig, "hand_r",     ( 0.42,  0.10,  0.90))
        aim_bone_e(rig, "upperarm_l", ( 0.14, -0.84,  0.52))
        aim_bone_e(rig, "lowerarm_l", (-0.42,  0.22,  0.88))
        aim_bone_e(rig, "hand_l",     (-0.32,  0.16,  0.93))
        curl_fingers(rig, "r", 42.0)
        curl_fingers(rig, "l", 38.0)
    elif stance == "saber_ready":
        # Jedi Exile poised right-hand low-ready lightsaber grip + open balanced left hand
        aim_bone_e(rig, "upperarm_r", (-0.28, -0.93,  0.22))
        aim_bone_e(rig, "lowerarm_r", ( 0.12, -0.26,  0.96))
        aim_bone_e(rig, "hand_r",     ( 0.10, -0.15,  0.98))
        aim_bone_e(rig, "upperarm_l", ( 0.24, -0.96,  0.08))
        aim_bone_e(rig, "lowerarm_l", (-0.08, -0.88,  0.46))
        curl_fingers(rig, "r", 48.0)
        curl_fingers(rig, "l", 14.0)
    elif stance == "datapad_left":
        # Officer holding glowing tactical datapad/chem-vial in left hand, right hand poised near holster
        aim_bone_e(rig, "upperarm_r", (-0.22, -0.96,  0.08))
        aim_bone_e(rig, "lowerarm_r", ( 0.14, -0.92,  0.36))
        aim_bone_e(rig, "upperarm_l", ( 0.20, -0.93,  0.28))
        aim_bone_e(rig, "lowerarm_l", (-0.28,  0.24,  0.93))
        aim_bone_e(rig, "hand_l",     (-0.22,  0.28,  0.93))
        curl_fingers(rig, "l", 40.0)
        curl_fingers(rig, "r", 16.0)
    elif stance == "scoundrel":
        # Atton Rand casual Corellian scoundrel poise: right hand hovering near thigh holster!
        aim_bone_e(rig, "upperarm_r", (-0.26, -0.95,  0.06))
        aim_bone_e(rig, "lowerarm_r", ( 0.10, -0.88,  0.46))
        aim_bone_e(rig, "upperarm_l", ( 0.22, -0.96,  0.12))
        aim_bone_e(rig, "lowerarm_l", (-0.12, -0.86,  0.49))
        curl_fingers(rig, "r", 22.0)
        curl_fingers(rig, "l", 18.0)
    else:
        # Relaxed natural standing posture (arms down comfortably at sides, slight elbow bend)
        aim_bone_e(rig, "upperarm_r", (-0.22, -0.97,  0.08))
        aim_bone_e(rig, "lowerarm_r", ( 0.12, -0.92,  0.36))
        aim_bone_e(rig, "upperarm_l", ( 0.22, -0.97,  0.08))
        aim_bone_e(rig, "lowerarm_l", (-0.12, -0.92,  0.36))
        curl_fingers(rig, "r", 16.0)
        curl_fingers(rig, "l", 16.0)

    bpy.context.view_layer.update()


def bone_pos_e(rig, bone_name, tail=False):
    pb = rig.pose.bones[bone_name]
    pt_b = rig.matrix_world @ (pb.tail if tail else pb.head)
    return b2e(pt_b)


def flatten_evaluated_mesh(obj, depsgraph):
    """Atomically bakes ALL shape keys, Armature poses, and Hide-helpers MASK modifiers into clean geometry."""
    eval_obj = obj.evaluated_get(depsgraph)
    new_mesh = bpy.data.meshes.new_from_object(eval_obj, preserve_all_data_layers=True, depsgraph=depsgraph)
    new_mesh.transform(obj.matrix_world)
    old_mesh = obj.data
    obj.modifiers.clear()
    obj.parent = None
    obj.matrix_world = Matrix.Identity(4)
    obj.data = new_mesh
    if old_mesh.users == 0:
        bpy.data.meshes.remove(old_mesh)
    return obj


def bake_rig_and_cleanup_mpfb(human, rig, mpfb_objs, keep_head=True, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=None):
    """
    Atomically evaluates ALL shape keys, posed Armature deformation, and `Hide helpers` MASK
    via depsgraph onto `human` and all `mpfb_objs`, optionally trims human head/body vertices,
    applies clean `SOLIDIFY` to single-sided clothes so ZERO backfaces exist, and deletes the rig!
    """
    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()

    # 1. Flatten all MPFB garments/eyes/hair (shape keys + Armature pose baked cleanly!)
    processed_extra = []
    for obj in mpfb_objs:
        if obj is None:
            continue
        flatten_evaluated_mesh(obj, depsgraph)
        sol_t = float(obj.get("pr_solidify", 0.0))
        if sol_t > 0.0002:
            bm = bmesh.new()
            bm.from_mesh(obj.data)
            has_boundary = any(e.is_boundary for e in bm.edges)
            bm.free()
            if has_boundary:
                bpy.ops.object.select_all(action="DESELECT")
                obj.select_set(True)
                bpy.context.view_layer.objects.active = obj
                sm = obj.modifiers.new("SolidCloth", "SOLIDIFY")
                sm.thickness = sol_t
                sm.offset = 1.0
                sm.use_even_offset = False
                sm.thickness_clamp = 0.01
                try:
                    bpy.ops.object.modifier_apply(modifier=sm.name)
                except Exception:
                    pass
        bm = bmesh.new()
        bm.from_mesh(obj.data)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(obj.data)
        bm.free()
        obj.data.update()
        processed_extra.append(obj)

    # 2. Flatten `human` (shape keys + Armature pose + Hide helpers MASK baked cleanly!)
    flatten_evaluated_mesh(human, depsgraph)

    # Delete rig now that all poses are baked cleanly into vertices
    if rig is not None:
        bpy.data.objects.remove(rig, do_unlink=True)

    # 3. Cleanly split or trim `human`:
    #    - If `alien_head_cut_y` is set (Trandoshan, Aqualish, Duros, Ithorian, Mandalorian),
    #      remove human head/neck verts above `alien_head_cut_y` so ZERO human skull pokes through!
    #    - Split `human` into visible head+hands vs body so HeadAndHands gets dedicated 1024px UV space!
    bm = bmesh.new()
    bm.from_mesh(human.data)
    if alien_head_cut_y is not None:
        del_v = [v for v in bm.verts if b2e(v.co).y > alien_head_cut_y]
        if del_v:
            bmesh.ops.delete(bm, geom=del_v, context="VERTS")
    if not keep_body_below_neck:
        # Keep ONLY head + hands (used when body is 100% enclosed in full suit/robe/armor, saving 15k tris!)
        del_v = []
        for v in bm.verts:
            pe = b2e(v.co)
            is_head = keep_head and (pe.y > 1.38)
            is_hand = keep_hands and (abs(pe.x) > 0.16 and 0.65 < pe.y < 1.35 and pe.z > 0.02)
            if not (is_head or is_hand):
                del_v.append(v)
        if del_v:
            bmesh.ops.delete(bm, geom=del_v, context="VERTS")
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(human.data)
    bm.free()
    human.data.update()

    # Keep human in head_objs when head is shown (high facial texel density!), else body_objs
    if len(human.data.polygons) == 0:
        bpy.data.objects.remove(human, do_unlink=True)
        return [], processed_extra
    return [human], processed_extra


# ================================================================================================
# 4. REUSABLE STAR WARS GEAR, WEAPONS & SOLID SCULPTED HAIR HELPERS
# ================================================================================================

def add_belt_and_pouches(body_objs, y_belt, rx, rz, belt_mat, buckle_mat, pouch_mat, holster_side=-1.0, z_center=0.0):
    add_sculpt_loft_y(body_objs, "UtilityBelt", [
        (0.0, y_belt - 0.032, z_center, rx + 0.010, rz + 0.012, rz + 0.012),
        (0.0, y_belt,         z_center, rx + 0.014, rz + 0.016, rz + 0.016),
        (0.0, y_belt + 0.032, z_center, rx + 0.010, rz + 0.012, rz + 0.012),
    ], segs=24, mat=belt_mat)
    add_box_e(body_objs, "BeltBuckle", (0.0, y_belt, z_center + rz + 0.018), (0.034, 0.030, 0.010), mat=buckle_mat, bevel_w=0.003)
    for idx, deg in enumerate((-135, -80, 62, 118, 165)):
        a = math.radians(deg)
        px = math.cos(a) * (rx + 0.022)
        pz = z_center + math.sin(a) * (rz + 0.022)
        add_box_e(body_objs, f"BeltPouch_{idx}", (px, y_belt - 0.004, pz), (0.024, 0.036, 0.018), (0.0, -a + math.pi * 0.5, 0.0), pouch_mat, bevel_w=0.004)
    if holster_side != 0.0:
        hx = holster_side * (rx + 0.026)
        add_box_e(body_objs, "ThighHolster", (hx, y_belt - 0.145, z_center + 0.025), (0.024, 0.098, 0.042), (0.12, 0.0, holster_side * 0.10), belt_mat, bevel_w=0.005)
        add_box_e(body_objs, "HolsterPistolGrip", (hx, y_belt - 0.042, z_center + 0.048), (0.015, 0.042, 0.020), (-0.42, 0.0, 0.0), buckle_mat, bevel_w=0.003)


def add_blaster_carbine(body_objs, extra_objs, grip_e, fore_e, gun_mat, metal_mat, accent_mat, em_mat=None, heavy=False, long_barrel=False):
    """Detailed sculpted 3951 BBY blaster carbine aligned cleanly between right hand (`grip_e`) & left hand (`fore_e`)."""
    g = Vector(grip_e)
    f = Vector(fore_e)
    d = f - g
    if d.length < 0.08:
        d = Vector((0.35, 0.05, 0.25))
    fwd = d.normalized()
    up = Vector((0.0, 1.0, 0.0))
    right = fwd.cross(up)
    if right.length_squared < 1e-4:
        right = Vector((1.0, 0.0, 0.0))
    right.normalize()
    up = right.cross(fwd).normalized()

    s = 1.18 if heavy else 1.0
    L = (0.86 if long_barrel else 0.72) * s
    m = g + fwd * L

    add_cyl_e(body_objs, "BlasterStock", tuple(g - fwd * (0.20 * s) - up * 0.014), tuple(g + fwd * 0.02), 0.026 * s, 0.020 * s, segs=12, mat=accent_mat)
    add_cyl_e(body_objs, "BlasterGrip", tuple(g - up * 0.078 - fwd * 0.018), tuple(g + up * 0.016), 0.015 * s, 0.017 * s, segs=10, mat=accent_mat)
    add_cyl_e(body_objs, "BlasterReceiver", tuple(g - fwd * 0.03 + up * 0.026), tuple(g + fwd * (L * 0.54) + up * 0.026), 0.030 * s, 0.026 * s, segs=10, mat=gun_mat)
    add_cyl_e(body_objs, "BlasterMag", tuple(g + fwd * (L * 0.22) - up * 0.042), tuple(g + fwd * (L * 0.26) + up * 0.014), 0.016 * s, 0.018 * s, segs=10, mat=metal_mat)
    add_cyl_e(body_objs, "BlasterBarrel", tuple(g + fwd * (L * 0.48) + up * 0.028), tuple(m + up * 0.028), 0.016 * s, 0.013 * s, segs=14, mat=metal_mat)
    for fi in range(5):
        t = 0.54 + fi * 0.07
        add_cyl_e(body_objs, f"BlasterCoolFin_{fi}", tuple(g + fwd * (L * t) + up * 0.028), tuple(g + fwd * (L * (t + 0.028)) + up * 0.028), 0.023 * s, 0.023 * s, segs=12, mat=gun_mat)
    add_cyl_e(body_objs, "BlasterMuzzle", tuple(m - fwd * 0.045 + up * 0.028), tuple(m + fwd * 0.016 + up * 0.028), 0.017 * s, 0.024 * s, segs=14, mat=gun_mat)
    add_cyl_e(body_objs, "BlasterScope", tuple(g + fwd * (L * 0.06) + up * (0.066 * s)), tuple(g + fwd * (L * 0.40) + up * (0.066 * s)), 0.015 * s, 0.018 * s, segs=12, mat=metal_mat)
    add_cyl_e(body_objs, "BlasterScopeMount", tuple(g + fwd * (L * 0.22) + up * (0.032 * s)), tuple(g + fwd * (L * 0.22) + up * (0.064 * s)), 0.010 * s, 0.010 * s, segs=8, mat=gun_mat)
    if em_mat is not None:
        add_ellipsoid_e(extra_objs, "BlasterSightGlow", tuple(g + fwd * (L * 0.41) + up * (0.066 * s)), (0.010 * s, 0.010 * s, 0.010 * s), mat=em_mat, u_segs=10, v_segs=8)


def add_lightsaber_hilt(body_objs, extra_objs, base_e, tip_e, chrome_mat, dark_mat, brass_mat, em_mat):
    b, t = Vector(base_e), Vector(tip_e)
    d = t - b
    L = max(d.length, 0.05)
    fwd = d / L
    add_cyl_e(body_objs, "SaberPommel", tuple(b), tuple(b + fwd * (L * 0.14)), 0.019, 0.017, segs=14, mat=chrome_mat)
    add_cyl_e(body_objs, "SaberGrip", tuple(b + fwd * (L * 0.14)), tuple(b + fwd * (L * 0.64)), 0.016, 0.016, segs=14, mat=dark_mat)
    for ri in range(5):
        f0 = 0.20 + ri * 0.085
        add_cyl_e(body_objs, f"SaberGripRib_{ri}", tuple(b + fwd * (L * f0)), tuple(b + fwd * (L * (f0 + 0.032))), 0.0185, 0.0185, segs=14, mat=chrome_mat)
    add_cyl_e(body_objs, "SaberSwitch", tuple(b + fwd * (L * 0.64)), tuple(b + fwd * (L * 0.80)), 0.018, 0.019, segs=14, mat=brass_mat)
    add_cyl_e(body_objs, "SaberEmitter", tuple(b + fwd * (L * 0.80)), tuple(t), 0.017, 0.023, segs=16, mat=chrome_mat)
    add_ellipsoid_e(extra_objs, "SaberSwitchLed", tuple(b + fwd * (L * 0.72) + Vector((0.0, 0.016, 0.012))), (0.005, 0.005, 0.005), mat=em_mat, u_segs=8, v_segs=6)


def add_sculpted_short_male_hair(head_objs, head_c, hair_mat, style="scoundrel"):
    """
    Solid sculpted layered male hair locks tailored snugly around an MPFB2 male skull (ZERO alpha-card artifacts!).
    `head_c`: Engine Y-up head center near MPFB2 `head` bone mid-point.
    """
    cx, cy, cz = head_c
    rx, ry, rz = 0.084, 0.108, 0.104

    # Thickened solid base hair cap hugging scalp/back cleanly above forehead & ears
    bm_cap = bmesh.new()
    bmesh.ops.create_uvsphere(bm_cap, u_segments=28, v_segments=20, radius=1.0)
    del_vs = [v for v in bm_cap.verts if (v.co.z < -0.32) or (v.co.z < 0.30 and -v.co.y > 0.24)]
    bmesh.ops.delete(bm_cap, geom=del_vs, context="VERTS")
    for v in bm_cap.verts:
        nx, ny, nz = v.co.x, v.co.z, -v.co.y
        v.co = e2b(cx + nx * rx * 1.08, cy + ny * ry * 1.07 + 0.018, cz + nz * rz * 1.06 - 0.008)
    bmesh.ops.recalc_face_normals(bm_cap, faces=bm_cap.faces)
    cap_obj = make_obj(f"MaleHairCap_{style}", bm_cap, hair_mat, smooth=True)
    sol = cap_obj.modifiers.new("Solid", "SOLIDIFY")
    sol.thickness = 0.011
    sol.offset = 1.0
    head_objs.append(cap_obj)

    strands = []
    if style == "scoundrel":
        # Atton Rand roguish swept-forward layered fringe + shaggy nape locks
        for i in range(13):
            f = (i / 12.0) * 2.0 - 1.0
            sx = f * rx * 0.96
            strands.append([
                (cx + sx * 0.55, cy + ry * 1.18, cz - rz * 0.22),
                (cx + sx * 1.00, cy + ry * 1.04, cz + rz * 0.44 - abs(f) * 0.028),
                (cx + sx * 1.06 + 0.016, cy + ry * 0.62 - abs(f) * 0.020, cz + rz * 0.72 - abs(f) * 0.036),
            ])
        for i in range(14):
            a = math.pi * 0.72 + (i / 13.0) * math.pi * 1.56
            ca, sa = math.cos(a), math.sin(a)
            strands.append([
                (cx + ca * rx * 0.88, cy + ry * 0.88, cz + sa * rz * 0.86 - 0.008),
                (cx + ca * rx * 1.16, cy + ry * 0.20, cz + sa * rz * 1.16 - 0.008),
                (cx + ca * rx * 1.04, cy - ry * 0.46, cz + sa * rz * 1.08 - 0.010),
            ])
    else:
        # TSF Officer neat brushed-back executive side-part cut
        for i in range(13):
            f = (i / 12.0) * 2.0 - 1.0
            sx = f * rx * 0.92
            strands.append([
                (cx + sx * 0.88, cy + ry * 0.72, cz + rz * 0.76 - abs(f) * 0.030),
                (cx + sx * 0.98, cy + ry * 1.14, cz + rz * 0.08),
                (cx + sx * 0.92, cy + ry * 0.68, cz - rz * 0.92),
            ])
        for sgn in (-1.0, 1.0):
            for j in range(4):
                strands.append([
                    (cx + sgn * rx * 1.04, cy + (0.055 - j * 0.020), cz + (0.015 - j * 0.018)),
                    (cx + sgn * rx * 1.05, cy + (0.035 - j * 0.020), cz - (0.055 + j * 0.014)),
                ])

    for si, spts in enumerate(strands):
        rads = [(0.015 * (1.0 - 0.28 * (k / max(1, len(spts) - 1))), 0.0085) for k in range(len(spts))]
        add_tube_path_e(head_objs, f"MaleHairLock_{style}_{si}", spts, rads, segs=8, mat=hair_mat)


# ================================================================================================
# 5. ALL 12 BESPOKE STAR WARS 3951 BBY CHARACTER SCULPTS (MPFB2 + ALIEN/DROID MASTERY)
# ================================================================================================

def build_char_trandoshan_captain(common):
    """1. Capt. Skarrk Vess / Sssk-Mor (~1.98m muscular Trandoshan pirate captain)."""
    head_objs, body_objs, extra_objs = [], [], []

    scale_skin = make_char_pbr_mat(
        "Trandoshan_Scales", (0.42, 0.54, 0.24), (0.58, 0.50, 0.22),
        rough=0.40, metal=0.04, grain_scale=30.0, bump_str=0.38, wear_amt=0.14,
        crev_rgb=(0.10, 0.14, 0.05), wear_rgb=(0.74, 0.72, 0.42), pattern="scales",
    )
    belly_skin = make_char_pbr_mat(
        "Trandoshan_Belly", (0.64, 0.58, 0.32), (0.48, 0.44, 0.22),
        rough=0.44, metal=0.03, grain_scale=26.0, bump_str=0.28, pattern="scales",
    )
    pirate_coat = make_char_pbr_mat(
        "Trandoshan_PirateCoat", (0.38, 0.22, 0.14), (0.24, 0.14, 0.09),
        rough=0.50, metal=0.05, grain_scale=22.0, bump_str=0.24, wear_amt=0.36,
        wear_rgb=(0.64, 0.46, 0.30), pattern="leather",
    )
    armor_plate = make_char_pbr_mat(
        "Trandoshan_PlateRust", (0.38, 0.31, 0.26), (0.24, 0.20, 0.17),
        rough=0.34, metal=0.78, grain_scale=26.0, bump_str=0.20, wear_amt=0.48, pattern="brushed",
    )
    pants_mat = make_char_pbr_mat(
        "Trandoshan_Fatigues", (0.24, 0.26, 0.20), (0.16, 0.18, 0.14),
        rough=0.80, metal=0.02, grain_scale=22.0, bump_str=0.22, pattern="cloth",
    )
    em_amber = make_emissive_material("Emissive_TrandoshanEyeAmber", (1.0, 0.68, 0.08), 3.2)
    em_scope = make_emissive_material("Emissive_PirateOpticRed", (1.0, 0.18, 0.12), 2.4)

    # Towering muscular MPFB2 body with reptilian scale skin on bare clawed hands + real sculpted pirate layers!
    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.55, muscle=1.0, weight=0.68, height=1.0, skin_stem=None, add_eyes=False)
    human.data.materials.clear()
    human.data.materials.append(scale_skin)

    tunic = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_tunic", override_mat=pirate_coat, solidify_t=0.005)
    coat  = equip_mpfb_garment(human, "clothes", "mindfront_cardigan_long_open_front", override_mat=pirate_coat, solidify_t=0.006)
    pants = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_pants", override_mat=pants_mat, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_boots", override_mat=common["boot_black"], solidify_t=0.005)

    pose_mpfb_stance(rig, "rifle_ready")
    neck_p = bone_pos_e(rig, "neck_01")
    head_p = bone_pos_e(rig, "head")
    hand_r = bone_pos_e(rig, "hand_r")
    hand_l = bone_pos_e(rig, "hand_l")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    sh_r   = bone_pos_e(rig, "upperarm_r")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [tunic, coat, pants, boots], keep_head=False, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=neck_p.y + 0.02)
    head_objs.extend(h_list)
    body_objs.extend(g_list)

    # Scarred chest armor plate + asymmetric pirate pauldron + snug ammo bandolier + belt!
    add_curved_plate_e(body_objs, "TrandChestArmor", (0.0, sh_l.y - 0.14, 0.022), 0.22, 0.17, 0.155, 1.75, 1.05, 0.024, mat=armor_plate)
    add_curved_plate_e(body_objs, "TrandPauldronL", (sh_l.x + 0.020, sh_l.y + 0.008, sh_l.z), 0.112, 0.102, 0.112, 2.0, 1.35, 0.022, rot_e=(0, 0.18, -0.55), mat=armor_plate)
    add_curved_plate_e(body_objs, "TrandPauldronR", (sh_r.x - 0.018, sh_r.y + 0.008, sh_r.z), 0.098, 0.090, 0.100, 1.8, 1.25, 0.018, rot_e=(0, -0.18, 0.50), mat=pirate_coat)

    # Snug diagonal brass ammo bandolier across front chest (no rear float!)
    band_pts = [
        (sh_l.x - 0.04, sh_l.y + 0.05,  0.04),
        (0.05,          sh_l.y - 0.10,  0.172),
        (-0.08,         sh_l.y - 0.25,  0.168),
        (-0.18,         pelv_p.y + 0.06, 0.09),
        (-0.17,         pelv_p.y + 0.06, -0.10),
        (0.00,          sh_l.y - 0.16, -0.145),
        (sh_l.x - 0.04, sh_l.y + 0.05, -0.05),
    ]
    add_tube_path_e(body_objs, "AmmoBandolier", band_pts, (0.026, 0.011), segs=10, mat=common["leather_dark"])
    for bi in range(6):
        t = 0.14 + bi * 0.13
        bx = (sh_l.x - 0.04) * (1.0 - t) - 0.16 * t
        by = (sh_l.y + 0.02) * (1.0 - t) + (pelv_p.y + 0.09) * t
        bz = 0.176 + 0.010 * math.sin(t * math.pi)
        add_cyl_e(body_objs, f"BandCell_{bi}", (bx - 0.011, by - 0.016, bz), (bx + 0.011, by + 0.016, bz + 0.006), 0.011, 0.011, segs=10, mat=common["brass"])

    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.195, 0.142, common["leather_dark"], common["brass"], common["leather_brown"], holster_side=1.0)
    # Heavy repeating blaster carbine positioned directly inside the posed MPFB2 hands!
    add_blaster_carbine(body_objs, extra_objs, tuple(hand_r + Vector((0.02, 0.01, 0.03))), tuple(hand_l + Vector((0.04, 0.02, 0.06))), common["gunmetal"], common["chrome"], common["leather_brown"], em_mat=em_scope, heavy=True)

    # THICK MUSCULAR HUNCHED REPTILIAN NECK + FIERCE SCULPTED TRANDOSHAN HEAD WITH VISIBLE GLOWING AMBER SLIT EYES!
    add_sculpt_loft_y(head_objs, "TrandMuscularNeck", [
        (0.0, neck_p.y - 0.06, neck_p.z - 0.01, 0.145, 0.115, 0.125),
        (0.0, neck_p.y + 0.01, neck_p.z + 0.01, 0.110, 0.096, 0.102),
        (0.0, head_p.y + 0.02, head_p.z + 0.02, 0.092, 0.088, 0.090),
    ], segs=22, mat=scale_skin)

    hc = (0.0, head_p.y + 0.095, head_p.z + 0.040)

    def trandoshan_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        # Broad reptilian crocodilian snout projecting forward along +Z
        if nz > 0.12 and ny < 0.28:
            st = max(0.0, nz - 0.12) / 0.88
            sy = gauss(ny, -0.18, 0.44)
            dz += 0.105 * (st ** 1.10) * sy
            dx -= px * 0.22 * (st ** 1.05)
            dy -= 0.010 * st * sy
        # Prominent jagged overhanging reptilian brow ridges (`ny ~ 0.30`)
        brow_l = gauss3(nx, ny, nz,  0.46, 0.30, 0.56, 0.24, 0.14, 0.32)
        brow_r = gauss3(nx, ny, nz, -0.46, 0.30, 0.56, 0.24, 0.14, 0.32)
        dz += 0.026 * (brow_l + brow_r)
        dy += 0.022 * (brow_l + brow_r)
        # Deeply recessed orbital sockets beneath brow ridges so amber eyes gleam clearly!
        orb_l = gauss3(nx, ny, nz,  0.50, 0.08, 0.58, 0.24, 0.16, 0.28)
        orb_r = gauss3(nx, ny, nz, -0.50, 0.08, 0.58, 0.24, 0.16, 0.28)
        dz -= 0.022 * (orb_l + orb_r)
        dx -= math.copysign(0.012 * (orb_l + orb_r), nx)
        # Strong wide reptilian lower jaw & muscular cheek jowls
        jowl = gauss(ny, -0.44, 0.26) * gauss(abs(nx), 0.72, 0.32)
        dx += math.copysign(0.024 * jowl, nx)
        # Mouth crease + nostril flares at snout tip
        mouth = gauss(ny, -0.34, 0.048) * max(0.0, nz - 0.15)
        dz -= 0.015 * mouth
        nost_l = gauss3(nx, ny, nz,  0.22, -0.04, 0.94, 0.13, 0.11, 0.16)
        nost_r = gauss3(nx, ny, nz, -0.22, -0.04, 0.94, 0.13, 0.11, 0.16)
        dy += 0.012 * (nost_l + nost_r)
        # Swept occipital bony crest
        crest = gauss(nx, 0.0, 0.22) * gauss(ny, 0.70, 0.30) * gauss(nz, -0.35, 0.52)
        dy += 0.024 * crest
        dz -= 0.016 * crest
        return (dx, dy, dz)

    head_objs.append(sculpt_head_mesh("TrandoshanHead", hc, 0.104, 0.116, 0.118, trandoshan_deform, scale_skin, u_segs=42, v_segs=30))
    add_ellipsoid_e(head_objs, "TrandJawPouch", (0.0, hc[1] - 0.095, hc[2] + 0.048), (0.072, 0.046, 0.094), mat=belly_skin, u_segs=16, v_segs=10)

    # Dorsal cranial horn-scales sweeping back along skull
    for si, (ox, oz, oy, r) in enumerate([
        (0.0, 0.00, 0.118, 0.018), (0.0, -0.045, 0.110, 0.016), (0.0, -0.088, 0.088, 0.014),
        (0.062, 0.015, 0.090, 0.016), (-0.062, 0.015, 0.090, 0.016),
        (0.072, -0.035, 0.072, 0.014), (-0.072, -0.035, 0.072, 0.014),
    ]):
        add_ellipsoid_e(head_objs, f"TrandCrest_{si}", (ox, hc[1] + oy, hc[2] + oz), (r, r * 0.9, r * 1.6), rot_e=(-0.4, 0, 0), mat=scale_skin, u_segs=10, v_segs=8)

    # CLEARLY VISIBLE PROTRUDING GLOWING AMBER EYES + VERTICAL BLACK SLIT PUPILS + LOWER FANGS!
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        # Seated prominently outside the sculpted orbital recess under the overhanging brow!
        ex, ey, ez = sgn * 0.064, hc[1] + 0.010, hc[2] + 0.082
        add_ellipsoid_e(extra_objs, f"TrandEyeGlow_{tag}", (ex, ey, ez), (0.020, 0.017, 0.020), mat=em_amber, u_segs=14, v_segs=10)
        add_ellipsoid_e(head_objs, f"TrandSlit_{tag}", (ex + sgn * 0.008, ey, ez + 0.018), (0.0045, 0.016, 0.006), rot_e=(0, sgn * 0.38, 0), mat=common["eye_black"], u_segs=8, v_segs=8)
        # Subtle reptilian ivory fang tips peeking at snout corners
        add_cyl_e(head_objs, f"TrandFang_{tag}", (sgn * 0.032, hc[1] - 0.038, hc[2] + 0.168), (sgn * 0.030, hc[1] - 0.056, hc[2] + 0.174), 0.006, 0.0015, segs=8, mat=common["ivory"])

    return head_objs, body_objs, extra_objs, {
        "display_name": "Capt. Skarrk Vess / Sssk-Mor",
        "species": "Trandoshan",
        "target_height": 1.98,
        "eye_height_ratio": 0.905,
    }


def build_char_aqualish_pirate(common):
    """2. Gorrak 'Tusk' Bral / Capt. Vorko Drell (~1.84m Aqualish enforcer: 4 glossy black eyes, curved cheek tusks, Exchange blast vest, blaster rifle)."""
    head_objs, body_objs, extra_objs = [], [], []

    hide = make_char_pbr_mat(
        "Aqualish_TealHide", (0.26, 0.38, 0.34), (0.36, 0.30, 0.22),
        rough=0.44, metal=0.03, grain_scale=24.0, bump_str=0.28, wear_amt=0.10,
        crev_rgb=(0.08, 0.11, 0.09), pattern="wrinkles",
    )
    vest = make_char_pbr_mat(
        "Aqualish_ExchangeVest", (0.58, 0.19, 0.15), (0.36, 0.12, 0.10),
        rough=0.36, metal=0.52, grain_scale=26.0, bump_str=0.22, wear_amt=0.46, pattern="brushed",
    )
    fatigues = make_char_pbr_mat(
        "Aqualish_Fatigues", (0.22, 0.24, 0.28), (0.15, 0.16, 0.19),
        rough=0.78, metal=0.02, grain_scale=24.0, bump_str=0.20, pattern="cloth",
    )
    em_scope = make_emissive_material("Emissive_AqualishScopeAmber", (1.0, 0.56, 0.12), 2.4)

    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.55, muscle=0.88, weight=0.64, height=0.82, skin_stem=None, add_eyes=False)
    human.data.materials.clear()
    human.data.materials.append(hide)

    suit  = equip_mpfb_garment(human, "clothes", "male_worksuit01", override_mat=fatigues, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_4", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "rifle_ready")
    neck_p = bone_pos_e(rig, "neck_01")
    head_p = bone_pos_e(rig, "head")
    hand_r = bone_pos_e(rig, "hand_r")
    hand_l = bone_pos_e(rig, "hand_l")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    sh_r   = bone_pos_e(rig, "upperarm_r")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [suit, boots], keep_head=False, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=neck_p.y + 0.02)
    head_objs.extend(h_list)
    body_objs.extend(g_list)

    # Scuffed crimson Exchange blast vest (snug front & back cuirass) + armored pauldrons + belt + blaster rifle
    add_curved_plate_e(body_objs, "ExchVestFront", (0.0, sh_l.y - 0.14, 0.014), 0.215, 0.190, 0.148, 2.10, 1.24, 0.024, mat=vest)
    add_curved_plate_e(body_objs, "ExchVestBack", (0.0, sh_l.y - 0.14,  0.014), 0.210, 0.190, 0.140, 2.00, 1.20, 0.022, rot_e=(0, math.pi, 0), mat=vest)
    for sgn, sh in ((1.0, sh_l), (-1.0, sh_r)):
        add_box_e(body_objs, f"VestStrap_{int(sgn)}", (sgn * 0.120, sh.y + 0.032, 0.0), (0.032, 0.020, 0.100), mat=common["leather_dark"], bevel_w=0.004)
        add_curved_plate_e(body_objs, f"VestPauldron_{int(sgn)}", (sh.x + sgn * 0.015, sh.y + 0.010, sh.z), 0.098, 0.090, 0.100, 1.85, 1.25, 0.018, rot_e=(0, sgn * 0.15, -sgn * 0.48), mat=common["gunmetal"])
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.188, 0.138, common["leather_dark"], common["gunmetal"], common["leather_brown"], holster_side=-1.0)
    add_blaster_carbine(body_objs, extra_objs, tuple(hand_r + Vector((0.02, 0.01, 0.03))), tuple(hand_l + Vector((0.04, 0.02, 0.05))), common["gunmetal"], common["chrome"], common["leather_dark"], em_mat=em_scope, heavy=False)

    # Thick Aqualish neck + unmistakable 4-eyed curved-tusk head!
    add_sculpt_loft_y(head_objs, "AquaNeck", [
        (0.0, neck_p.y - 0.05, neck_p.z, 0.125, 0.105, 0.110),
        (0.0, head_p.y + 0.02, head_p.z + 0.01, 0.094, 0.088, 0.092),
    ], segs=20, mat=hide)
    hc = (0.0, head_p.y + 0.090, head_p.z + 0.020)

    def aqualish_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        dy += 0.015 * gauss(ny, 0.65, 0.35)
        dz += 0.020 * gauss(ny, 0.28, 0.15) * max(0.0, nz)
        lobe_l = gauss3(nx, ny, nz,  0.42, -0.34, 0.78, 0.26, 0.24, 0.32)
        lobe_r = gauss3(nx, ny, nz, -0.42, -0.34, 0.78, 0.26, 0.24, 0.32)
        cleft  = gauss3(nx, ny, nz,  0.0,  -0.36, 0.88, 0.14, 0.28, 0.24)
        dz += 0.028 * (lobe_l + lobe_r) - 0.026 * cleft
        dx += 0.020 * (lobe_l - lobe_r)
        jowl = gauss(ny, -0.52, 0.28) * gauss(abs(nx), 0.72, 0.32)
        dx += math.copysign(0.022 * jowl, nx)
        return (dx, dy, dz)

    head_objs.append(sculpt_head_mesh("AqualishHead", hc, 0.108, 0.120, 0.110, aqualish_deform, hide, u_segs=40, v_segs=28))
    # FOUR prominent glossy obsidian-black bulbous eyes + TWIN LARGE CURVED IVORY TUSKS!
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_ellipsoid_e(head_objs, f"AquaEyeMain_{tag}", (sgn * 0.048, hc[1] + 0.020, hc[2] + 0.102), (0.026, 0.028, 0.026), mat=common["eye_black"], u_segs=16, v_segs=12)
        add_ellipsoid_e(head_objs, f"AquaEyeSub_{tag}",  (sgn * 0.080, hc[1] - 0.014, hc[2] + 0.082), (0.017, 0.017, 0.017), mat=common["eye_black"], u_segs=14, v_segs=10)
        tusk_pts = [
            (sgn * 0.048, hc[1] - 0.028, hc[2] + 0.100),
            (sgn * 0.068, hc[1] - 0.064, hc[2] + 0.138),
            (sgn * 0.058, hc[1] - 0.110, hc[2] + 0.148),
            (sgn * 0.032, hc[1] - 0.150, hc[2] + 0.130),
        ]
        add_tube_path_e(head_objs, f"AquaTusk_{tag}", tusk_pts, [0.021, 0.017, 0.012, 0.003], segs=12, mat=common["ivory"])
        add_ellipsoid_e(head_objs, f"AquaTuskSocket_{tag}", (sgn * 0.046, hc[1] - 0.030, hc[2] + 0.100), (0.029, 0.029, 0.022), mat=hide, u_segs=12, v_segs=8)

    return head_objs, body_objs, extra_objs, {
        "display_name": 'Gorrak "Tusk" Bral / Capt. Vorko Drell',
        "species": "Aqualish",
        "target_height": 1.84,
        "eye_height_ratio": 0.905,
    }


def build_char_twilek_chemist(common):
    """3. Vexla Ryn (~1.72m Twi'lek syndicate chemist: real MPFB2 feminine anatomy in violet-blue skin, twin draped lekku, synth-jacket & glowing vial belt)."""
    head_objs, body_objs, extra_objs = [], [], []

    lekku_skin = make_char_pbr_mat(
        "Twilek_LekkuVioletBlue", (0.42, 0.48, 0.84), (0.30, 0.34, 0.70),
        rough=0.44, metal=0.02, grain_scale=30.0, bump_str=0.08, wear_amt=0.02,
        crev_rgb=(0.14, 0.15, 0.36), pattern="noise",
    )
    jacket = make_char_pbr_mat(
        "Twilek_SynthJacket", (0.28, 0.22, 0.36), (0.18, 0.14, 0.25),
        rough=0.38, metal=0.18, grain_scale=26.0, bump_str=0.16, wear_amt=0.26,
        wear_rgb=(0.54, 0.44, 0.66), pattern="leather",
    )
    trim = make_char_pbr_mat(
        "Twilek_PlumTrim", (0.58, 0.24, 0.48), (0.38, 0.15, 0.31),
        rough=0.44, metal=0.22, grain_scale=26.0, bump_str=0.14, wear_amt=0.20, pattern="leather",
    )
    em_vial_cyan = make_emissive_material("Emissive_ChemVialCyan", (0.16, 0.98, 0.90), 2.8)
    em_vial_lime = make_emissive_material("Emissive_ChemVialLime", (0.44, 1.00, 0.24), 2.6)
    em_vial_mag  = make_emissive_material("Emissive_ChemVialMag",  (0.98, 0.26, 0.80), 2.6)

    # Genuine CC0 MPFB2 slender feminine human base with violet-blue tinted photographic skin & glossy eyes!
    human, rig, eyes = create_mpfb_actor(
        gender=0.0, age=0.32, muscle=0.42, weight=0.42, height=0.48,
        skin_stem="toigo_light_skin_with_natural_makeup",
        skin_tint=(0.40, 0.46, 0.86), skin_tint_fac=0.88, skin_val=1.08,
        add_eyes=True, eye_hue=0.62, eye_sat=1.25, eye_val=1.1,
    )
    suit  = equip_mpfb_garment(human, "clothes", "toigo_female_suit_2", override_mat=jacket, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_heroine_boots_1", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "datapad_left")
    head_p = bone_pos_e(rig, "head")
    hand_l = bone_pos_e(rig, "hand_l")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [eyes, suit, boots], keep_head=True, keep_hands=True, keep_body_below_neck=True)
    head_objs.extend(h_list)
    head_objs.append(g_list[0])  # High-poly eyes stay in high-res HeadAndHands zone!
    body_objs.extend(g_list[1:])

    # Twi'lek sculpted ear-cones + plum-leather & brushed-chrome brow headband + TWIN SMOOTHLY DRAPED LEKKU!
    hc = (0.0, head_p.y + 0.058, head_p.z + 0.012)
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_cyl_e(head_objs, f"TwilekEarCone_{tag}", (sgn * 0.068, hc[1] - 0.014, hc[2] - 0.012), (sgn * 0.106, hc[1] - 0.012, hc[2] - 0.016), 0.023, 0.011, segs=14, mat=lekku_skin)
    band_st = [
        (0.0, hc[1] + 0.032, hc[2] - 0.006, 0.088, 0.108),
        (0.0, hc[1] + 0.066, hc[2] - 0.008, 0.086, 0.104),
    ]
    add_thick_draped_shell_e(head_objs, "TwilekHeadBand", band_st, 0.0, 2.0 * math.pi, 26, 0.010, trim)
    add_ellipsoid_e(head_objs, "TwilekBrowClasp", (0.0, hc[1] + 0.050, hc[2] + 0.102), (0.018, 0.014, 0.009), mat=common["chrome"], u_segs=10, v_segs=8)

    # Seamless occipital lekku roots draping organically: Right lekku over shoulder onto collarbone, Left down back!
    lekku_r = [
        (-0.042, hc[1] + 0.058, hc[2] - 0.045),
        (-0.076, hc[1] + 0.020, hc[2] - 0.112),
        (-0.114, hc[1] - 0.075, hc[2] - 0.130),
        (-0.136, hc[1] - 0.175, hc[2] - 0.082),
        (-0.122, hc[1] - 0.252, hc[2] + 0.042),
        (-0.092, hc[1] - 0.338, hc[2] + 0.134),
        (-0.068, hc[1] - 0.438, hc[2] + 0.158),
        (-0.056, hc[1] - 0.520, hc[2] + 0.148),
    ]
    lekku_l = [
        (0.042, hc[1] + 0.058, hc[2] - 0.045),
        (0.072, hc[1] + 0.016, hc[2] - 0.120),
        (0.094, hc[1] - 0.088, hc[2] - 0.158),
        (0.098, hc[1] - 0.220, hc[2] - 0.168),
        (0.086, hc[1] - 0.360, hc[2] - 0.160),
        (0.072, hc[1] - 0.490, hc[2] - 0.148),
        (0.062, hc[1] - 0.600, hc[2] - 0.135),
    ]
    add_tube_path_e(head_objs, "TwilekLekku_R", lekku_r, [0.060, 0.054, 0.047, 0.041, 0.035, 0.028, 0.020, 0.010], segs=20, mat=lekku_skin)
    add_tube_path_e(head_objs, "TwilekLekku_L", lekku_l, [0.060, 0.054, 0.047, 0.040, 0.032, 0.022, 0.010], segs=20, mat=lekku_skin)

    # Glowing syndicate chemist vial belt (snug around fitted waist!) + held glowing chemical analyzer flask!
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.148, 0.114, common["leather_dark"], common["chrome"], trim, holster_side=-1.0)
    vial_ems = [em_vial_cyan, em_vial_lime, em_vial_mag, em_vial_cyan, em_vial_lime, em_vial_mag]
    for vi, deg in enumerate((38, 56, 74, 106, 124, 142)):
        a = math.radians(deg)
        vx = math.cos(a) * 0.168
        vz = math.sin(a) * 0.132
        add_cyl_e(extra_objs, f"ChemVialGlow_{vi}", (vx, pelv_p.y + 0.01, vz), (vx, pelv_p.y + 0.100, vz), 0.012, 0.012, segs=10, mat=vial_ems[vi])
        add_cyl_e(body_objs, f"ChemVialCapT_{vi}", (vx, pelv_p.y + 0.096, vz), (vx, pelv_p.y + 0.114, vz), 0.014, 0.014, segs=10, mat=common["chrome"])
        add_cyl_e(body_objs, f"ChemVialCapB_{vi}", (vx, pelv_p.y - 0.004, vz), (vx, pelv_p.y + 0.014, vz), 0.014, 0.014, segs=10, mat=common["chrome"])
    # Glowing chemical flask seated inside her posed left hand!
    fl = hand_l + Vector((-0.01, 0.02, 0.04))
    add_cyl_e(extra_objs, "HeldChemTube", (fl.x, fl.y - 0.04, fl.z), (fl.x, fl.y + 0.10, fl.z), 0.018, 0.018, segs=12, mat=em_vial_cyan)
    add_cyl_e(body_objs, "HeldChemCapT", (fl.x, fl.y + 0.095, fl.z), (fl.x, fl.y + 0.125, fl.z), 0.022, 0.015, segs=12, mat=common["chrome"])
    add_cyl_e(body_objs, "HeldChemCapB", (fl.x, fl.y - 0.065, fl.z), (fl.x, fl.y - 0.035, fl.z), 0.022, 0.022, segs=12, mat=common["chrome"])

    return head_objs, body_objs, extra_objs, {
        "display_name": "Vexla Ryn",
        "species": "Twi'lek",
        "target_height": 1.72,
        "eye_height_ratio": 0.905,
    }


def build_char_duros_pilot(common):
    """4. Tarnis Krell (~1.82m Duros navigator: domed blue-green cranium, large luminous crimson eyes, spacer flight suit)."""
    head_objs, body_objs, extra_objs = [], [], []

    skin = make_char_pbr_mat(
        "Duros_BlueGreen", (0.34, 0.56, 0.64), (0.24, 0.42, 0.52),
        rough=0.42, metal=0.02, grain_scale=30.0, bump_str=0.10, wear_amt=0.05,
        crev_rgb=(0.10, 0.20, 0.26), pattern="noise",
    )
    suit_mat = make_char_pbr_mat(
        "Duros_FlightSuit", (0.28, 0.34, 0.42), (0.19, 0.23, 0.30),
        rough=0.68, metal=0.08, grain_scale=24.0, bump_str=0.20, wear_amt=0.18, pattern="cloth",
    )
    rib_mat = make_char_pbr_mat(
        "Duros_SuitTrim", (0.56, 0.36, 0.18), (0.38, 0.24, 0.12),
        rough=0.54, metal=0.08, grain_scale=24.0, bump_str=0.18, pattern="leather",
    )
    em_crimson = make_emissive_material("Emissive_DurosCrimsonEye", (1.0, 0.14, 0.12), 2.8)
    em_chest   = make_emissive_material("Emissive_FlightBoxCyan", (0.22, 0.90, 1.0), 2.4)

    human, rig, _ = create_mpfb_actor(gender=0.9, age=0.45, muscle=0.38, weight=0.36, height=0.72, skin_stem=None, add_eyes=False)
    human.data.materials.clear()
    human.data.materials.append(common["leather_dark"])  # Gloved spacer hands

    suit  = equip_mpfb_garment(human, "clothes", "culturalibre_hero_suit_1", override_mat=suit_mat, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_2", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "hero_relaxed")
    neck_p = bone_pos_e(rig, "neck_01")
    head_p = bone_pos_e(rig, "head")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [suit, boots], keep_head=False, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=neck_p.y + 0.02)
    head_objs.extend(h_list)
    body_objs.extend(g_list)

    # Ribbed spacer flight collar, chest nav-box & corrugated hoses!
    collar_st = [
        (0.0, neck_p.y - 0.05, 0.0, 0.128, 0.118),
        (0.0, neck_p.y + 0.03, 0.0, 0.132, 0.122),
        (0.0, neck_p.y + 0.07, 0.0, 0.112, 0.104),
    ]
    add_thick_draped_shell_e(body_objs, "DurosFlightCollar", collar_st, 0.0, 2.0 * math.pi, 22, 0.022, rib_mat)
    add_box_e(body_objs, "FlightChestBox", (0.0, sh_l.y - 0.14, 0.145), (0.078, 0.068, 0.030), mat=common["gunmetal"], bevel_w=0.006)
    add_box_e(extra_objs, "FlightChestLed", (0.026, sh_l.y - 0.12, 0.176), (0.026, 0.014, 0.005), mat=em_chest, bevel_w=0.0)
    for sgn in (-1.0, 1.0):
        hose_pts = [
            (sgn * 0.052, sh_l.y - 0.09, 0.155),
            (sgn * 0.112, sh_l.y + 0.02, 0.125),
            (sgn * 0.122, sh_l.y + 0.07, 0.020),
            (sgn * 0.088, sh_l.y - 0.02, -0.118),
        ]
        add_tube_path_e(body_objs, f"FlightHose_{int(sgn)}", hose_pts, 0.014, segs=10, mat=common["leather_dark"])
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.168, 0.122, common["leather_dark"], common["chrome"], rib_mat, holster_side=-1.0)

    # Slender Duros neck + smooth tall domed blue-green cranium + LARGE LUMINOUS CRIMSON ALMOND EYES!
    add_sculpt_loft_y(head_objs, "DurosNeck", [
        (0.0, neck_p.y - 0.02, neck_p.z, 0.068, 0.064, 0.068),
        (0.0, head_p.y + 0.02, head_p.z + 0.01, 0.056, 0.054, 0.056),
    ], segs=18, mat=skin)
    hc = (0.0, head_p.y + 0.115, head_p.z + 0.016)

    def duros_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        if ny > 0.04:
            dome = (ny - 0.04) / 0.96
            dy += 0.032 * dome
            dx += px * 0.20 * math.sin(dome * math.pi)
            dz += pz * 0.14 * math.sin(dome * math.pi)
        if ny < 0.0:
            t = min(1.0, -ny / 0.9)
            dx -= px * 0.44 * t
            dz += 0.016 * gauss3(nx, ny, nz, 0.0, -0.82, 0.56, 0.28, 0.20, 0.34)
        hol_l = gauss3(nx, ny, nz,  0.56, -0.34, 0.62, 0.24, 0.22, 0.28)
        hol_r = gauss3(nx, ny, nz, -0.56, -0.34, 0.62, 0.24, 0.22, 0.28)
        dx -= 0.014 * (hol_l - hol_r)
        dz += 0.014 * gauss(ny, 0.16, 0.12) * gauss(abs(nx), 0.38, 0.30) * max(0.0, nz)
        orb_l = gauss3(nx, ny, nz,  0.38, -0.02, 0.84, 0.26, 0.18, 0.28)
        orb_r = gauss3(nx, ny, nz, -0.38, -0.02, 0.84, 0.26, 0.18, 0.28)
        dz -= 0.016 * (orb_l + orb_r)
        dz -= 0.012 * gauss3(nx, ny, nz, 0.0, -0.52, 0.84, 0.24, 0.045, 0.20)
        return (dx, dy, dz)

    head_objs.append(sculpt_head_mesh("DurosHead", hc, 0.092, 0.132, 0.106, duros_deform, skin, u_segs=42, v_segs=30))
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        ex, ey, ez = sgn * 0.040, hc[1] - 0.002, hc[2] + 0.092
        add_ellipsoid_e(extra_objs, f"DurosEyeCrimson_{tag}", (ex, ey, ez), (0.026, 0.020, 0.018), rot_e=(0.0, sgn * 0.24, sgn * 0.14), mat=em_crimson, u_segs=14, v_segs=10)
        lid_pts = [
            (ex - sgn * 0.024, ey + 0.012, ez + 0.006),
            (ex,               ey + 0.021, ez + 0.016),
            (ex + sgn * 0.024, ey + 0.016, ez + 0.002),
        ]
        add_tube_path_e(head_objs, f"DurosLid_{tag}", lid_pts, [0.0045, 0.0055, 0.0045], segs=8, mat=skin)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Tarnis Krell",
        "species": "Duros",
        "target_height": 1.82,
        "eye_height_ratio": 0.900,
    }


def build_char_ithorian_deckhand(common):
    """5. Boro-Lin (~1.96m Ithorian dockhand: curved hammerhead neck & twin stereo mouth gills, cargo harness & translator collar)."""
    head_objs, body_objs, extra_objs = [], [], []

    skin = make_char_pbr_mat(
        "Ithorian_EarthyHide", (0.54, 0.40, 0.28), (0.38, 0.26, 0.17),
        rough=0.52, metal=0.02, grain_scale=20.0, bump_str=0.28, wear_amt=0.06,
        crev_rgb=(0.16, 0.10, 0.06), pattern="wrinkles",
    )
    tunic_mat = make_char_pbr_mat(
        "Ithorian_CargoTunic", (0.36, 0.42, 0.32), (0.24, 0.28, 0.22),
        rough=0.80, metal=0.02, grain_scale=22.0, bump_str=0.22, pattern="cloth",
    )
    harness = make_char_pbr_mat(
        "Ithorian_PaddedHarness", (0.60, 0.42, 0.22), (0.42, 0.28, 0.13),
        rough=0.56, metal=0.06, grain_scale=24.0, bump_str=0.20, wear_amt=0.24, pattern="leather",
    )
    em_trans = make_emissive_material("Emissive_TranslatorGreen", (0.22, 0.98, 0.56), 2.8)

    human, rig, _ = create_mpfb_actor(gender=0.8, age=0.55, muscle=0.68, weight=0.62, height=0.92, skin_stem=None, add_eyes=False)
    human.data.materials.clear()
    human.data.materials.append(skin)

    tunic = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_tunic", override_mat=tunic_mat, solidify_t=0.005)
    pants = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_pants", override_mat=common["cloth_dark"], solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_boots", override_mat=common["boot_black"], solidify_t=0.005)

    pose_mpfb_stance(rig, "hero_relaxed")
    neck_p = bone_pos_e(rig, "neck_01")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [tunic, pants, boots], keep_head=False, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=neck_p.y + 0.01)
    head_objs.extend(h_list)
    body_objs.extend(g_list)

    # Heavy padded cargo harness & glowing vocal translator collar!
    for sgn in (-1.0, 1.0):
        add_box_e(body_objs, f"CargoPad_{int(sgn)}", (sgn * 0.165, sh_l.y + 0.04, 0.01), (0.068, 0.036, 0.125), (0, 0, -sgn * 0.18), harness, bevel_w=0.010)
        add_box_e(body_objs, f"CargoStrapF_{int(sgn)}", (sgn * 0.132, sh_l.y - 0.15, 0.145), (0.028, 0.19, 0.018), mat=common["leather_dark"], bevel_w=0.004)
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.192, 0.142, common["leather_dark"], common["brass"], harness, holster_side=0.0)

    ny = neck_p.y
    add_cyl_e(body_objs, "TranslatorCollar", (0.0, ny - 0.02, 0.03), (0.0, ny + 0.06, 0.07), 0.120, 0.112, segs=20, mat=common["gunmetal"])
    add_box_e(body_objs, "TranslatorSpeaker", (0.0, ny + 0.01, 0.162), (0.052, 0.042, 0.026), mat=common["chrome"], bevel_w=0.005)
    add_box_e(extra_objs, "TranslatorGlow", (0.0, ny + 0.01, 0.188), (0.032, 0.016, 0.006), mat=em_trans, bevel_w=0.0)

    # UNMISTAKABLE S-CURVED ITHORIAN HAMMERHEAD NECK + T-CROWN + STEREO MOUTH GILLS!
    neck_pts = [
        (0.0, ny - 0.06, -0.015),
        (0.0, ny + 0.04,  0.055),
        (0.0, ny + 0.14,  0.140),
        (0.0, ny + 0.25,  0.190),
        (0.0, ny + 0.36,  0.172),
        (0.0, ny + 0.44,  0.108),
    ]
    add_tube_path_e(head_objs, "IthorianCurvedNeck", neck_pts, [
        (0.110, 0.100), (0.092, 0.085), (0.084, 0.078), (0.094, 0.084), (0.110, 0.090), (0.084, 0.070),
    ], segs=24, mat=skin)

    crown_pts = [
        (0.0, ny + 0.26,  0.242),
        (0.0, ny + 0.36,  0.224),
        (0.0, ny + 0.45,  0.150),
        (0.0, ny + 0.47,  0.045),
        (0.0, ny + 0.42, -0.052),
    ]
    add_tube_path_e(head_objs, "IthorianHammerCrown", crown_pts, [
        (0.098, 0.058), (0.130, 0.074), (0.138, 0.076), (0.116, 0.066), (0.078, 0.048),
    ], segs=22, mat=skin)

    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_ellipsoid_e(head_objs, f"IthEyeRidge_{tag}", (sgn * 0.110, ny + 0.36, 0.192), (0.044, 0.034, 0.038), mat=skin, u_segs=14, v_segs=10)
        add_ellipsoid_e(head_objs, f"IthEye_{tag}", (sgn * 0.144, ny + 0.36, 0.214), (0.020, 0.021, 0.020), mat=common["eye_black"], u_segs=14, v_segs=10)
        for gi in range(3):
            gy = ny + 0.15 + gi * 0.036
            gz = 0.152 + gi * 0.016
            add_ellipsoid_e(head_objs, f"IthMouthGillLip_{tag}_{gi}", (sgn * 0.086, gy, gz), (0.018, 0.014, 0.038), rot_e=(0.35, sgn * 0.15, 0.0), mat=skin, u_segs=10, v_segs=8)
            add_ellipsoid_e(head_objs, f"IthMouthGillSlit_{tag}_{gi}", (sgn * 0.097, gy - 0.008, gz), (0.009, 0.006, 0.030), rot_e=(0.35, sgn * 0.15, 0.0), mat=common["leather_dark"], u_segs=8, v_segs=6)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Boro-Lin",
        "species": "Ithorian",
        "target_height": 1.96,
        "eye_height_ratio": 0.915,
    }


def build_char_human_crew(common):
    """6. Jekka Noll (~1.75m coerced human cargo mechanic: real MPFB2 human face/hair, goggles, grease-stained Republic jumpsuit, tool belt)."""
    head_objs, body_objs, extra_objs = [], [], []

    hair_mat = make_char_pbr_mat(
        "HumanCrew_Hair", (0.20, 0.14, 0.10), (0.11, 0.075, 0.055),
        rough=0.60, metal=0.02, grain_scale=44.0, bump_str=0.22, pattern="brushed",
    )
    jumpsuit = make_char_pbr_mat(
        "HumanCrew_Jumpsuit", (0.36, 0.42, 0.46), (0.22, 0.25, 0.26),
        rough=0.76, metal=0.04, grain_scale=22.0, bump_str=0.24, wear_amt=0.16,
        crev_rgb=(0.08, 0.08, 0.075), pattern="cloth",
    )
    patch = make_char_pbr_mat(
        "HumanCrew_OrangeTrim", (0.74, 0.40, 0.16), (0.54, 0.28, 0.10),
        rough=0.66, metal=0.02, grain_scale=24.0, bump_str=0.18, pattern="cloth",
    )
    em_goggle = make_emissive_material("Emissive_WeldLensAmber", (0.96, 0.62, 0.18), 1.6)

    human, rig, eyes = create_mpfb_actor(
        gender=0.12, age=0.36, muscle=0.45, weight=0.46, height=0.50,
        skin_stem="onlytheghosts_young_eurasian_female", skin_val=1.02,
        add_eyes=True, eye_hue=0.48, eye_sat=1.05,
    )
    hair  = equip_mpfb_garment(human, "hair", "rehmanpolanski_hair_bun_brown", override_mat=hair_mat, solidify_t=0.003)
    suit  = equip_mpfb_garment(human, "clothes", "male_worksuit01", override_mat=jumpsuit, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_male_boots", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "hero_relaxed")
    head_p = bone_pos_e(rig, "head")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [eyes, hair, suit, boots], keep_head=True, keep_hands=True, keep_body_below_neck=True)
    head_objs.extend(h_list)
    head_objs.extend(g_list[:2])  # Eyes + sculpted hair bun in HeadAndHands!
    body_objs.extend(g_list[2:])

    # Pushed-up mechanic welding goggles resting cleanly on forehead!
    hc = (0.0, head_p.y + 0.058, head_p.z + 0.010)
    g_strap = [(0.0, hc[1] + 0.054, hc[2] - 0.006, 0.092, 0.110), (0.0, hc[1] + 0.074, hc[2] - 0.006, 0.090, 0.106)]
    add_thick_draped_shell_e(head_objs, "GoggleStrap", g_strap, 0.0, 2.0 * math.pi, 22, 0.008, common["leather_dark"])
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_cyl_e(head_objs, f"GoggleCup_{tag}", (sgn * 0.036, hc[1] + 0.066, hc[2] + 0.088), (sgn * 0.040, hc[1] + 0.074, hc[2] + 0.116), 0.023, 0.021, segs=14, mat=common["brass"])
        add_ellipsoid_e(extra_objs, f"GoggleLens_{tag}", (sgn * 0.040, hc[1] + 0.074, hc[2] + 0.114), (0.017, 0.017, 0.008), mat=em_goggle, u_segs=10, v_segs=8)

    # Mechanic utility tool belt (snug around coveralls waist) + hydrospanner wrench!
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.154, 0.114, common["leather_brown"], common["brass"], patch, holster_side=0.0)
    add_cyl_e(body_objs, "HydrospannerShaft", (-0.175, pelv_p.y + 0.06, 0.04), (-0.205, pelv_p.y - 0.15, 0.06), 0.012, 0.010, segs=10, mat=common["chrome"])
    add_box_e(body_objs, "HydrospannerJaw", (-0.210, pelv_p.y - 0.17, 0.065), (0.022, 0.028, 0.014), mat=common["gunmetal"], bevel_w=0.003)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Jekka Noll",
        "species": "Human",
        "target_height": 1.75,
        "eye_height_ratio": 0.905,
    }


def build_char_exile(common):
    """7. Jedi Exile (~1.78m: real MPFB2 sculpted Jedi + hooded-down layered tan/charcoal robes, leather belt, detailed metallic lightsaber hilt)."""
    head_objs, body_objs, extra_objs = [], [], []

    hair_mat = make_char_pbr_mat(
        "Exile_HairBrown", (0.28, 0.20, 0.13), (0.16, 0.11, 0.075),
        rough=0.56, metal=0.02, grain_scale=44.0, bump_str=0.20, pattern="brushed",
    )
    robe_outer = make_char_pbr_mat(
        "Exile_RobeCharcoal", (0.36, 0.34, 0.31), (0.24, 0.23, 0.21),
        rough=0.82, metal=0.02, grain_scale=24.0, bump_str=0.24, wear_amt=0.12,
        wear_rgb=(0.52, 0.48, 0.42), pattern="cloth",
    )
    robe_tan = make_char_pbr_mat(
        "Exile_TunicTan", (0.64, 0.54, 0.40), (0.46, 0.38, 0.28),
        rough=0.80, metal=0.02, grain_scale=26.0, bump_str=0.22, wear_amt=0.10, pattern="cloth",
    )
    em_saber = make_emissive_material("Emissive_SaberCrystalCyan", (0.24, 0.94, 1.0), 3.0)

    # Canonical KOTOR II Jedi Exile (Meetra Surik): real anatomical face, layered hood-down Jedi robe + inner tan tunic/sash!
    human, rig, eyes = create_mpfb_actor(
        gender=0.08, age=0.38, muscle=0.52, weight=0.45, height=0.60,
        skin_stem="toigo_light_skin_with_natural_makeup", skin_val=1.04,
        add_eyes=True, eye_hue=0.58, eye_sat=1.15, eye_val=1.12,
    )
    hair  = equip_mpfb_garment(human, "hair", "toigo_inverted_bob_with_bangs", override_mat=hair_mat, solidify_t=0.003)
    tunic = equip_mpfb_garment(human, "clothes", "drednicolson_asymmetric_tunic_and_sash", override_mat=robe_tan, solidify_t=0.004)
    robe  = equip_mpfb_garment(human, "clothes", "donitz_monk_robe", override_mat=robe_outer, solidify_t=0.005)
    hood  = equip_mpfb_garment(human, "clothes", "donitz_monk_robe_hood_off", override_mat=robe_outer, solidify_t=0.005)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_1", override_mat=common["leather_brown"], solidify_t=0.004)

    pose_mpfb_stance(rig, "saber_ready")
    hand_r = bone_pos_e(rig, "hand_r")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [eyes, hair, tunic, robe, hood, boots], keep_head=True, keep_hands=True, keep_body_below_neck=False)
    head_objs.extend(h_list)
    head_objs.extend(g_list[:2])  # Eyes + solid hair in HeadAndHands!
    body_objs.extend(g_list[2:])

    # Wide Jedi leather belt with brass capsules & ornate chrome clasp!
    add_belt_and_pouches(body_objs, pelv_p.y + 0.08, 0.190, 0.155, common["leather_brown"], common["chrome"], common["leather_dark"], holster_side=0.0)
    for ci in range(4):
        a = math.radians(38 + ci * 12)
        cx_c, cz_c = math.cos(a) * 0.208, math.sin(a) * 0.172
        add_cyl_e(body_objs, f"JediCapsule_{ci}", (cx_c, pelv_p.y + 0.06, cz_c), (cx_c, pelv_p.y + 0.115, cz_c), 0.008, 0.008, segs=8, mat=common["brass"])

    # Detailed machined metallic lightsaber hilt gripped cleanly inside the Exile's posed right hand!
    s_base = hand_r + Vector((-0.02, -0.05, -0.04))
    s_tip  = hand_r + Vector(( 0.04,  0.04,  0.22))
    add_lightsaber_hilt(body_objs, extra_objs, tuple(s_base), tuple(s_tip), common["chrome"], common["gunmetal"], common["brass"], em_saber)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Jedi Exile",
        "species": "Human",
        "target_height": 1.78,
        "eye_height_ratio": 0.905,
    }


def build_char_hk47(common):
    """8. HK-47 (~1.85m: iconic rusted-crimson assassin droid chassis, predatory angular head with glowing amber photoreceptors, curved armored limbs, hydraulic joints, heavy sniper blaster rifle!)."""
    head_objs, body_objs, extra_objs = [], [], []
    s = 1.03

    hk_crimson = make_char_pbr_mat(
        "HK47_RustedCrimson", (0.58, 0.22, 0.12), (0.36, 0.13, 0.075),
        rough=0.32, metal=0.86, bevel_rad=0.004, grain_scale=28.0, bump_str=0.22, wear_amt=0.52,
        crev_rgb=(0.08, 0.04, 0.025), wear_rgb=(0.82, 0.72, 0.62), pattern="brushed",
    )
    hk_copper = make_char_pbr_mat(
        "HK47_OxidizedCopper", (0.68, 0.36, 0.17), (0.44, 0.22, 0.10),
        rough=0.36, metal=0.84, bevel_rad=0.004, grain_scale=26.0, bump_str=0.18, wear_amt=0.42, pattern="brushed",
    )
    hk_servo = make_char_pbr_mat(
        "HK47_ServoDark", (0.18, 0.19, 0.22), (0.11, 0.12, 0.14),
        rough=0.28, metal=0.90, bevel_rad=0.003, grain_scale=34.0, bump_str=0.14, wear_amt=0.34, pattern="brushed",
    )
    em_amber = make_emissive_material("Emissive_HK47EyeAmber", (1.0, 0.68, 0.08), 3.6)
    em_core  = make_emissive_material("Emissive_HK47CoreOrange", (1.0, 0.44, 0.08), 2.5)

    # Athletic sculpted mechanical assassin-droid legs (tapered curved fairings + bent knees + hydraulic pistons — ZERO boxy blocks!)
    for sgn, tag, fz in ((1.0, "L", 0.065 * s), (-1.0, "R", -0.055 * s)):
        hx, fx = sgn * 0.125 * s, sgn * 0.155 * s
        knee_z = fz * 0.6 + 0.045 * s
        add_ellipsoid_e(body_objs, f"HKHipJoint_{tag}", (hx, 0.94 * s, 0.0), (0.054 * s, 0.054 * s, 0.054 * s), mat=hk_servo)
        add_cyl_e(body_objs, f"HKThighCore_{tag}", (hx, 0.92 * s, 0.0), (fx, 0.52 * s, knee_z), 0.044 * s, 0.036 * s, segs=14, mat=hk_servo)
        # Sculpted tapered curved thigh armor fairing
        add_sculpt_loft_y(body_objs, f"HKThighFairing_{tag}", [
            (fx,                  0.55 * s, knee_z + 0.005 * s, 0.050 * s, 0.062 * s, 0.052 * s),
            ((hx + fx) * 0.52,    0.72 * s, knee_z * 0.55 + 0.015 * s, 0.066 * s, 0.076 * s, 0.062 * s),
            (hx * 1.04,           0.88 * s, 0.012 * s,          0.062 * s, 0.070 * s, 0.058 * s),
        ], segs=14, mat=hk_crimson)
        # Knee actuator drum + armored knee cap + rear hydraulic piston
        add_cyl_e(body_objs, f"HKKneeDrum_{tag}", (fx - 0.050 * s, 0.51 * s, knee_z), (fx + 0.050 * s, 0.51 * s, knee_z), 0.042 * s, 0.042 * s, segs=16, mat=common["chrome"])
        add_curved_plate_e(body_objs, f"HKKneeGuard_{tag}", (fx, 0.52 * s, knee_z + 0.024 * s), 0.048 * s, 0.054 * s, 0.040 * s, 1.5, 1.1, 0.014 * s, mat=hk_copper)
        add_cyl_e(body_objs, f"HKShinPiston_{tag}", (fx, 0.50 * s, knee_z - 0.036 * s), (fx, 0.11 * s, fz - 0.040 * s), 0.017 * s, 0.014 * s, segs=10, mat=common["chrome"])
        add_cyl_e(body_objs, f"HKShinCore_{tag}", (fx, 0.49 * s, knee_z), (fx, 0.09 * s, fz - 0.012 * s), 0.036 * s, 0.028 * s, segs=14, mat=hk_servo)
        # Tapered curved shin greave
        add_sculpt_loft_y(body_objs, f"HKShinFairing_{tag}", [
            (fx, 0.14 * s, fz - 0.005 * s, 0.040 * s, 0.048 * s, 0.042 * s),
            (fx, 0.30 * s, (knee_z + fz) * 0.5 + 0.010 * s, 0.054 * s, 0.066 * s, 0.050 * s),
            (fx, 0.45 * s, knee_z + 0.005 * s, 0.050 * s, 0.060 * s, 0.048 * s),
        ], segs=14, mat=hk_crimson)
        # Sculpted splayed droid foot grounded cleanly at Y = 0.0
        add_sculpt_loft_y(body_objs, f"HKFootBase_{tag}", [
            (fx, 0.000, fz + 0.038 * s, 0.060 * s, 0.118 * s, 0.088 * s),
            (fx, 0.048 * s, fz + 0.024 * s, 0.048 * s, 0.092 * s, 0.072 * s),
        ], segs=12, mat=hk_servo)
        add_box_e(body_objs, f"HKFootToeL_{tag}", (fx + 0.032 * s, 0.020 * s, fz + 0.135 * s), (0.021 * s, 0.020 * s, 0.044 * s), mat=hk_crimson, bevel_w=0.005)
        add_box_e(body_objs, f"HKFootToeR_{tag}", (fx - 0.032 * s, 0.020 * s, fz + 0.135 * s), (0.021 * s, 0.020 * s, 0.044 * s), mat=hk_crimson, bevel_w=0.005)

    # Sculpted armored pelvis + iconic slender hydraulic abdomen + V-tapered KOTOR HK-series thoracic chassis!
    add_sculpt_loft_y(body_objs, "HKPelvis", [
        (0.0, 0.86 * s, 0.0, 0.108 * s, 0.095 * s, 0.092 * s),
        (0.0, 0.94 * s, 0.0, 0.162 * s, 0.108 * s, 0.104 * s),
        (0.0, 1.01 * s, 0.0, 0.132 * s, 0.094 * s, 0.092 * s),
    ], segs=14, mat=hk_crimson)
    add_cyl_e(body_objs, "HKSpineCore", (0.0, 0.98 * s, -0.01 * s), (0.0, 1.18 * s, -0.01 * s), 0.062 * s, 0.072 * s, segs=16, mat=hk_servo)
    for sgn in (-1.0, 1.0):
        add_cyl_e(body_objs, f"HKWaistPistonF_{int(sgn)}", (sgn * 0.062 * s, 0.98 * s, 0.056 * s), (sgn * 0.092 * s, 1.18 * s, 0.068 * s), 0.016 * s, 0.014 * s, segs=10, mat=common["chrome"])
        add_cyl_e(body_objs, f"HKWaistPistonB_{int(sgn)}", (sgn * 0.056 * s, 0.98 * s, -0.056 * s), (sgn * 0.078 * s, 1.18 * s, -0.066 * s), 0.015 * s, 0.014 * s, segs=10, mat=hk_copper)

    chest_st = [
        (0.0, 1.13 * s,  0.006 * s, 0.138 * s, 0.115 * s, 0.104 * s),
        (0.0, 1.27 * s,  0.014 * s, 0.222 * s, 0.156 * s, 0.128 * s),
        (0.0, 1.40 * s,  0.006 * s, 0.242 * s, 0.138 * s, 0.124 * s),
        (0.0, 1.47 * s, -0.004 * s, 0.146 * s, 0.096 * s, 0.096 * s),
    ]
    add_sculpt_loft_y(body_objs, "HKChestChassis", chest_st, segs=16, mat=hk_crimson)
    add_curved_plate_e(body_objs, "HKChestPlateUpper", (0.0, 1.32 * s, 0.028 * s), 0.218 * s, 0.118 * s, 0.152 * s, 1.62, 0.96, 0.022 * s, mat=hk_copper)
    add_box_e(body_objs, "HKSternumBezel", (0.0, 1.29 * s, 0.162 * s), (0.054 * s, 0.064 * s, 0.022 * s), mat=hk_servo, bevel_w=0.005)
    add_box_e(extra_objs, "HKCoreSlit", (0.0, 1.29 * s, 0.184 * s), (0.030 * s, 0.011 * s, 0.005 * s), mat=em_core, bevel_w=0.0)
    add_box_e(body_objs, "HKBackPack", (0.0, 1.29 * s, -0.148 * s), (0.128 * s, 0.140 * s, 0.054 * s), mat=hk_servo, bevel_w=0.012)
    for sgn in (-1.0, 1.0):
        add_cyl_e(body_objs, f"HKBackCell_{int(sgn)}", (sgn * 0.072 * s, 1.18 * s, -0.188 * s), (sgn * 0.072 * s, 1.40 * s, -0.188 * s), 0.026 * s, 0.026 * s, segs=12, mat=hk_copper)
        add_ellipsoid_e(body_objs, f"HKShJoint_{int(sgn)}", (sgn * 0.242 * s, 1.37 * s, 0.0), (0.056 * s, 0.056 * s, 0.056 * s), mat=hk_servo)
        add_curved_plate_e(body_objs, f"HKPauldron_{int(sgn)}", (sgn * 0.262 * s, 1.41 * s, 0.0), 0.116 * s, 0.098 * s, 0.116 * s, 1.90, 1.28, 0.022 * s, rot_e=(0, 0, -sgn * 0.55), mat=hk_crimson)

    # Dual-piston neck + wicked predatory HK-47 angular head!
    add_cyl_e(head_objs, "HKNeckSpine", (0.0, 1.44 * s, -0.008 * s), (0.0, 1.59 * s, 0.008 * s), 0.042 * s, 0.036 * s, segs=12, mat=hk_servo)
    for sgn in (-1.0, 1.0):
        add_cyl_e(head_objs, f"HKNeckPiston_{int(sgn)}", (sgn * 0.045 * s, 1.45 * s, 0.035 * s), (sgn * 0.032 * s, 1.58 * s, 0.025 * s), 0.011 * s, 0.010 * s, segs=8, mat=common["chrome"])

    hc = (0.0, 1.665 * s, 0.024 * s)

    def hk_head_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        if nz > 0.1:
            dx -= px * 0.34 * nz
            dz += 0.022 * s * nz * gauss(ny, 0.05, 0.55)
        if ny > 0.15 and nz < 0.2:
            dz -= 0.048 * s * (ny - 0.15) * max(0.0, 0.4 - nz)
            dy += 0.024 * s * (ny - 0.15)
        brow = gauss(ny, 0.24, 0.12) * max(0.0, nz)
        dz += 0.028 * s * brow
        dy -= 0.014 * s * brow * gauss(nx, 0.0, 0.32)
        bay = gauss(ny, 0.04, 0.14) * gauss(abs(nx), 0.42, 0.32) * max(0.0, nz)
        dz -= 0.026 * s * bay
        if ny < -0.15:
            dx -= px * 0.44 * (-ny - 0.15)
        return (dx, dy, dz)

    head_objs.append(sculpt_head_mesh("HK47HeadShell", hc, 0.094 * s, 0.118 * s, 0.118 * s, hk_head_deform, hk_crimson, u_segs=36, v_segs=26))
    add_box_e(head_objs, "HKHeadFin", (0.0, hc[1] + 0.088 * s, hc[2] - 0.028 * s), (0.012 * s, 0.054 * s, 0.116 * s), (-0.28, 0.0, 0.0), hk_copper, bevel_w=0.004)
    add_box_e(head_objs, "HKNasalBridge", (0.0, hc[1] - 0.015 * s, hc[2] + 0.098 * s), (0.014 * s, 0.042 * s, 0.026 * s), (0.22, 0.0, 0.0), hk_copper, bevel_w=0.003)
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_box_e(head_objs, f"HKEyeHousing_{tag}", (sgn * 0.040 * s, hc[1] + 0.008 * s, hc[2] + 0.082 * s), (0.028 * s, 0.018 * s, 0.020 * s), (0.0, sgn * 0.26, -sgn * 0.18), hk_servo, bevel_w=0.003)
        add_ellipsoid_e(extra_objs, f"HKPhotoreceptor_{tag}", (sgn * 0.040 * s, hc[1] + 0.008 * s, hc[2] + 0.098 * s), (0.019 * s, 0.012 * s, 0.012 * s), rot_e=(0.0, sgn * 0.26, -sgn * 0.18), mat=em_amber, u_segs=12, v_segs=10)
        add_cyl_e(head_objs, f"HKEarPod_{tag}", (sgn * 0.075 * s, hc[1] - 0.004 * s, hc[2] - 0.012 * s), (sgn * 0.110 * s, hc[1] - 0.004 * s, hc[2] - 0.012 * s), 0.028 * s, 0.022 * s, segs=14, mat=hk_servo)
        add_cyl_e(head_objs, f"HKEarTrim_{tag}", (sgn * 0.106 * s, hc[1] - 0.004 * s, hc[2] - 0.012 * s), (sgn * 0.116 * s, hc[1] - 0.004 * s, hc[2] - 0.012 * s), 0.018 * s, 0.014 * s, segs=12, mat=common["chrome"])
    add_box_e(head_objs, "HKVocoderBay", (0.0, hc[1] - 0.068 * s, hc[2] + 0.078 * s), (0.034 * s, 0.028 * s, 0.024 * s), (0.18, 0, 0), hk_servo, bevel_w=0.003)
    for vi in range(3):
        add_box_e(head_objs, f"HKVocoderSlit_{vi}", (0.0, hc[1] - (0.056 + vi * 0.012) * s, hc[2] + 0.102 * s), (0.028 * s, 0.0035 * s, 0.006 * s), mat=common["chrome"], bevel_w=0.001)

    # Articulated mechanical arms + segmented droid claws + heavy sniper-length droid blaster rifle!
    sh_r, el_r, wr_r = (-0.260 * s, 1.36 * s, 0.0), (-0.310 * s, 1.09 * s, 0.02 * s), (-0.145 * s, 1.07 * s, 0.26 * s)
    sh_l, el_l, wr_l = ( 0.260 * s, 1.36 * s, 0.0), ( 0.285 * s, 1.09 * s, 0.15 * s), ( 0.095 * s, 1.10 * s, 0.37 * s)
    for tag, sh, el, wr, sgn in (("R", sh_r, el_r, wr_r, -1.0), ("L", sh_l, el_l, wr_l, 1.0)):
        add_cyl_e(body_objs, f"HKUpperArm_{tag}", sh, el, 0.038 * s, 0.032 * s, segs=12, mat=hk_servo)
        add_cyl_e(body_objs, f"HKUpperArmor_{tag}", tuple(Vector(sh).lerp(Vector(el), 0.16)), tuple(Vector(sh).lerp(Vector(el), 0.78)), 0.054 * s, 0.044 * s, segs=12, mat=hk_crimson)
        add_ellipsoid_e(body_objs, f"HKElbow_{tag}", el, (0.040 * s, 0.040 * s, 0.040 * s), mat=common["chrome"], u_segs=12, v_segs=10)
        add_cyl_e(body_objs, f"HKForearm_{tag}", el, wr, 0.034 * s, 0.028 * s, segs=12, mat=hk_servo)
        add_cyl_e(body_objs, f"HKForeArmor_{tag}", tuple(Vector(el).lerp(Vector(wr), 0.15)), tuple(Vector(el).lerp(Vector(wr), 0.85)), 0.048 * s, 0.038 * s, segs=12, mat=hk_crimson)
        # Mechanical 3-claw droid gripper around rifle
        w = Vector(wr)
        add_ellipsoid_e(head_objs, f"HKPalm_{tag}", tuple(w + Vector((0, 0, 0.035 * s))), (0.032 * s, 0.022 * s, 0.040 * s), mat=hk_servo, u_segs=10, v_segs=8)
        for fi in range(3):
            fy = (fi - 1) * 0.022 * s
            add_tube_path_e(head_objs, f"HKClaw_{tag}_{fi}", [
                tuple(w + Vector((0, fy, 0.058 * s))),
                tuple(w + Vector((-sgn * 0.015 * s, fy, 0.095 * s))),
                tuple(w + Vector((-sgn * 0.036 * s, fy, 0.075 * s))),
            ], [0.009 * s, 0.008 * s, 0.005 * s], segs=8, mat=common["chrome"])

    add_blaster_carbine(body_objs, extra_objs, (-0.12 * s, 1.09 * s, 0.26 * s), (0.14 * s, 1.12 * s, 0.42 * s), common["gunmetal"], common["chrome"], hk_copper, em_mat=em_amber, heavy=True, long_barrel=True)

    return head_objs, body_objs, extra_objs, {
        "display_name": "HK-47",
        "species": "Assassin Droid",
        "target_height": 1.85,
        "eye_height_ratio": 0.905,
    }


def build_char_tsf_officer(common):
    """9. TSF Inspector Varek / Republic Officer (~1.80m: real MPFB2 officer face, cobalt-grey galactic uniform, brushed-steel pauldron, glowing blue rank plaque, datapad)."""
    head_objs, body_objs, extra_objs = [], [], []

    hair_mat = make_char_pbr_mat(
        "TSF_SilverSlateHair", (0.42, 0.44, 0.48), (0.24, 0.26, 0.30),
        rough=0.52, metal=0.05, grain_scale=44.0, bump_str=0.20, pattern="brushed",
    )
    tunic = make_char_pbr_mat(
        "TSF_CobaltUniform", (0.24, 0.34, 0.46), (0.16, 0.23, 0.33),
        rough=0.64, metal=0.10, grain_scale=26.0, bump_str=0.18, wear_amt=0.12, pattern="cloth",
    )
    armor = make_char_pbr_mat(
        "TSF_BrushedSteel", (0.68, 0.72, 0.78), (0.50, 0.56, 0.64),
        rough=0.24, metal=0.88, bevel_rad=0.004, grain_scale=32.0, bump_str=0.12, wear_amt=0.26, pattern="brushed",
    )
    em_rank = make_emissive_material("Emissive_TSFRankBlue", (0.18, 0.80, 1.0), 3.0)
    em_pad  = make_emissive_material("Emissive_DatapadCyan", (0.24, 0.90, 1.0), 2.6)

    human, rig, eyes = create_mpfb_actor(
        gender=1.0, age=0.62, muscle=0.60, weight=0.52, height=0.66,
        skin_stem="middleage_caucasian_male", skin_val=1.04,
        add_eyes=True, eye_hue=0.58, eye_sat=1.10,
    )
    hair    = equip_mpfb_garment(human, "hair", "culturalibre_hair_05", override_mat=hair_mat, solidify_t=0.002)
    uniform = equip_mpfb_garment(human, "clothes", "thegreatengineer_galactic_warrior_uniform", override_mat=tunic, solidify_t=0.004)
    boots   = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_3", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "datapad_left")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    hand_l = bone_pos_e(rig, "hand_l")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [eyes, hair, uniform, boots], keep_head=True, keep_hands=True, keep_body_below_neck=True)
    head_objs.extend(h_list)
    head_objs.extend(g_list[:2])  # Eyes + sculpted solid officer hair in HeadAndHands!
    body_objs.extend(g_list[2:])

    # Brushed-steel Republic officer gorget & snug asymmetric left shoulder pauldron + clearly visible glowing blue rank plaque!
    add_curved_plate_e(body_objs, "TSFGorgetPlate", (0.0, sh_l.y - 0.02, 0.020), 0.192, 0.100, 0.148, 1.72, 0.86, 0.016, mat=armor)
    add_curved_plate_e(body_objs, "TSFPauldronL", (sh_l.x + 0.012, sh_l.y + 0.006, sh_l.z), 0.106, 0.090, 0.106, 1.92, 1.22, 0.016, rot_e=(0, 0.15, -0.48), mat=armor)
    add_box_e(body_objs, "TSFRankBase", (-0.082, sh_l.y - 0.055, 0.162), (0.044, 0.022, 0.012), (0, -0.22, 0), common["gunmetal"], bevel_w=0.002)
    for ri in range(3):
        add_box_e(extra_objs, f"TSFRankPip_{ri}", (-0.106 + ri * 0.024, sh_l.y - 0.055, 0.175 - ri * 0.004), (0.009, 0.014, 0.006), (0, -0.22, 0), em_rank, bevel_w=0.0)

    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.168, 0.122, common["boot_black"], armor, common["leather_dark"], holster_side=-1.0)

    # Illuminated Republic tactical datapad held cleanly in front of Varek's left fingers (zero screen clipping!)
    dp = hand_l + Vector((-0.02, 0.05, 0.088))
    add_box_e(body_objs, "TSFDatapadBody", (dp.x, dp.y, dp.z), (0.072, 0.096, 0.012), (-0.42, -0.32, 0.08), common["gunmetal"], bevel_w=0.004)
    add_box_e(extra_objs, "TSFDatapadScreen", (dp.x - 0.002, dp.y + 0.004, dp.z + 0.014), (0.058, 0.076, 0.004), (-0.42, -0.32, 0.08), em_pad, bevel_w=0.0)

    return head_objs, body_objs, extra_objs, {
        "display_name": "TSF Inspector Varek / Republic Officer",
        "species": "Human",
        "target_height": 1.80,
        "eye_height_ratio": 0.905,
    }


def build_char_mandalorian(common):
    """10. Mandalore / Kelborn (~1.88m: Neo-Crusader T-visor battle-scarred beskar helmet, heavy layered MPFB2 sci-fi armor + pauldrons, utility cape, carbine)."""
    head_objs, body_objs, extra_objs = [], [], []

    beskar = make_char_pbr_mat(
        "Mando_ScarredBeskar", (0.58, 0.60, 0.56), (0.38, 0.40, 0.37),
        rough=0.25, metal=0.90, bevel_rad=0.005, grain_scale=26.0, bump_str=0.24, wear_amt=0.58,
        wear_rgb=(0.88, 0.90, 0.94), pattern="brushed",
    )
    beskar_gold = make_char_pbr_mat(
        "Mando_GoldTrim", (0.68, 0.48, 0.18), (0.44, 0.30, 0.11),
        rough=0.32, metal=0.84, bevel_rad=0.004, grain_scale=28.0, bump_str=0.18, wear_amt=0.40, pattern="brushed",
    )
    cape_mat = make_char_pbr_mat(
        "Mando_OliveCape", (0.28, 0.30, 0.21), (0.18, 0.20, 0.14),
        rough=0.84, metal=0.02, grain_scale=22.0, bump_str=0.24, pattern="cloth",
    )
    em_hud = make_emissive_material("Emissive_MandoRangeRed", (1.0, 0.20, 0.12), 2.8)

    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.55, muscle=0.92, weight=0.62, height=0.88, skin_stem=None, add_eyes=False)
    human.data.materials.clear()
    human.data.materials.append(common["boot_black"])  # Armored gloves/undersuit

    armor = equip_mpfb_garment(human, "clothes", "matcreator_mc-scifi-armor_guardian", override_mat=beskar, solidify_t=0.004)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_4", override_mat=common["boot_black"], solidify_t=0.004)

    pose_mpfb_stance(rig, "rifle_ready")
    neck_p = bone_pos_e(rig, "neck_01")
    head_p = bone_pos_e(rig, "head")
    hand_r = bone_pos_e(rig, "hand_r")
    hand_l = bone_pos_e(rig, "hand_l")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    sh_r   = bone_pos_e(rig, "upperarm_r")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [armor, boots], keep_head=False, keep_hands=True, keep_body_below_neck=True, alien_head_cut_y=neck_p.y + 0.02)
    head_objs.extend(h_list)
    body_objs.extend(g_list)

    # Heavy Neo-Crusader layered beskar chestplate + ab-plate + diamond core + double-tiered pauldrons + draped utility cape!
    add_curved_plate_e(body_objs, "MandoChestOverlay", (0.0, sh_l.y - 0.08, 0.036), 0.232, 0.128, 0.172, 1.95, 0.96, 0.024, mat=beskar)
    add_curved_plate_e(body_objs, "MandoAbOverlay", (0.0, sh_l.y - 0.24, 0.028), 0.196, 0.105, 0.152, 1.75, 0.88, 0.022, mat=beskar)
    add_box_e(body_objs, "MandoDiamond", (0.0, sh_l.y - 0.07, 0.214), (0.034, 0.046, 0.015), (0, 0, math.pi * 0.25), beskar_gold, bevel_w=0.003)
    for sgn, sh in ((1.0, sh_l), (-1.0, sh_r)):
        add_curved_plate_e(body_objs, f"MandoPauldronTop_{int(sgn)}", (sh.x + sgn * 0.04, sh.y + 0.03, sh.z), 0.125, 0.110, 0.125, 2.05, 1.35, 0.022, rot_e=(0, sgn * 0.12, -sgn * 0.52), mat=beskar)
        add_curved_plate_e(body_objs, f"MandoPauldronTrim_{int(sgn)}", (sh.x + sgn * 0.07, sh.y - 0.05, sh.z), 0.105, 0.075, 0.105, 1.80, 1.05, 0.018, rot_e=(0, sgn * 0.12, -sgn * 0.72), mat=beskar_gold)

    cape_st = [
        (0.03, sh_l.y + 0.03,  0.000, 0.215, 0.145),
        (0.03, sh_l.y - 0.28, -0.045, 0.245, 0.178),
        (0.01, 0.74,          -0.085, 0.282, 0.210),
        (0.00, 0.36,          -0.110, 0.308, 0.232),
    ]
    def cape_fold(si, frac, a):
        return (0.018 * si / 3.0) * math.sin(6.5 * a)
    add_thick_draped_shell_e(body_objs, "MandoUtilityCape", cape_st, math.pi * 1.08, math.pi * 1.90, 20, 0.014, cape_mat, fold_fn=cape_fold)
    add_belt_and_pouches(body_objs, pelv_p.y + 0.06, 0.194, 0.142, common["leather_dark"], beskar_gold, common["leather_brown"], holster_side=1.0)
    add_blaster_carbine(body_objs, extra_objs, tuple(hand_r + Vector((0.02, 0.01, 0.03))), tuple(hand_l + Vector((0.04, 0.02, 0.06))), common["gunmetal"], common["chrome"], beskar_gold, em_mat=em_hud, heavy=True)

    # Armored neck collar + ICONIC NEO-CRUSADER BESKAR T-VISOR HELMET!
    add_sculpt_loft_y(head_objs, "MandoNeckSeal", [
        (0.0, neck_p.y - 0.04, neck_p.z, 0.095, 0.090, 0.094),
        (0.0, head_p.y + 0.01, head_p.z, 0.084, 0.082, 0.084),
    ], segs=20, mat=common["boot_black"])
    hc = (0.0, head_p.y + 0.085, head_p.z + 0.014)

    def mando_helm_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        if ny < 0.05:
            t = min(1.0, (0.05 - ny) / 0.95)
            dx += px * 0.10 * t
            dz += pz * 0.08 * t
        chk_l = gauss3(nx, ny, nz,  0.56, -0.30, 0.72, 0.22, 0.26, 0.26)
        chk_r = gauss3(nx, ny, nz, -0.56, -0.30, 0.72, 0.22, 0.26, 0.26)
        dz -= 0.022 * (chk_l + chk_r)
        dz += 0.018 * gauss(ny, 0.22, 0.09) * max(0.0, nz)
        dy += 0.018 * gauss(nx, 0.0, 0.18) * gauss(ny, 0.72, 0.34)
        return (dx, dy, dz)

    head_objs.append(sculpt_head_mesh("MandoHelmetDome", hc, 0.118, 0.136, 0.130, mando_helm_deform, beskar, u_segs=42, v_segs=30))
    add_curved_plate_e(head_objs, "MandoTVisorTop", (0.0, hc[1] + 0.008, hc[2] + 0.010), 0.118, 0.058, 0.128, 1.68, 0.54, 0.014, mat=common["visor_obsidian"])
    add_box_e(head_objs, "MandoTVisorStem", (0.0, hc[1] - 0.056, hc[2] + 0.128), (0.022, 0.060, 0.014), (0.08, 0, 0), common["visor_obsidian"], bevel_w=0.002)
    add_curved_plate_e(head_objs, "MandoVisorBrowTrim", (0.0, hc[1] + 0.034, hc[2] + 0.012), 0.122, 0.036, 0.132, 1.80, 0.28, 0.015, mat=beskar_gold)
    add_box_e(head_objs, "MandoEarCapR", (-0.122, hc[1] - 0.012, hc[2] - 0.008), (0.020, 0.044, 0.036), mat=beskar_gold, bevel_w=0.004)
    add_box_e(head_objs, "MandoEarCapL", ( 0.122, hc[1] - 0.012, hc[2] - 0.008), (0.018, 0.042, 0.034), mat=beskar_gold, bevel_w=0.004)
    add_cyl_e(head_objs, "MandoRangeStalk", (-0.132, hc[1] + 0.008, hc[2] - 0.008), (-0.136, hc[1] + 0.188, hc[2] + 0.004), 0.008, 0.007, segs=10, mat=common["chrome"])
    add_box_e(head_objs, "MandoRangeHead", (-0.122, hc[1] + 0.190, hc[2] + 0.016), (0.024, 0.015, 0.026), mat=common["gunmetal"], bevel_w=0.003)
    add_box_e(extra_objs, "MandoRangeLed", (-0.122, hc[1] + 0.190, hc[2] + 0.043), (0.014, 0.007, 0.004), mat=em_hud, bevel_w=0.0)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Mandalore / Kelborn",
        "species": "Mandalorian",
        "target_height": 1.88,
        "eye_height_ratio": 0.900,
    }


def build_char_goto_droid(common):
    """11. G0-T0 (~1.45m hovering sphere at Y=1.05..1.75: sleek obsidian & brushed-chrome interrogation sphere with glowing crimson photoreceptor ring & underside repulsor emitters!)."""
    head_objs, body_objs, extra_objs = [], [], []
    cy = 1.40
    R = 0.305

    obsidian = make_char_pbr_mat(
        "GOTO_ObsidianShell", (0.075, 0.082, 0.098), (0.042, 0.048, 0.060),
        rough=0.16, metal=0.72, bevel_rad=0.004, grain_scale=32.0, bump_str=0.08, wear_amt=0.24,
        wear_rgb=(0.56, 0.60, 0.68), pattern="brushed",
    )
    chrome = make_char_pbr_mat(
        "GOTO_BrushedChrome", (0.78, 0.80, 0.86), (0.60, 0.64, 0.70),
        rough=0.18, metal=0.94, bevel_rad=0.003, grain_scale=36.0, bump_str=0.08, wear_amt=0.14, pattern="brushed",
    )
    em_crimson = make_emissive_material("Emissive_GOTOCrimsonRing", (1.0, 0.12, 0.10), 3.6)
    em_repul   = make_emissive_material("Emissive_GOTORepulsorCyan", (0.20, 0.86, 1.0), 3.0)
    em_probe   = make_emissive_material("Emissive_GOTOOpticAmber", (1.0, 0.56, 0.10), 2.4)

    def goto_shell_deform(nx, ny, nz, px, py, pz):
        eq = gauss(ny, 0.0, 0.085)
        seam = gauss(abs(nx), 0.0, 0.035) * (1.0 - eq)
        d = -0.018 * eq - 0.006 * seam
        return (nx * d, ny * d, nz * d)

    head_objs.append(sculpt_head_mesh("GOTOSphereCore", (0.0, cy, 0.0), R, R, R, goto_shell_deform, obsidian, u_segs=44, v_segs=32))
    eq_st = [
        (0.0, cy - 0.036, 0.0, R * 1.03, R * 1.03),
        (0.0, cy,         0.0, R * 1.06, R * 1.06),
        (0.0, cy + 0.036, 0.0, R * 1.03, R * 1.03),
    ]
    add_thick_draped_shell_e(head_objs, "GOTOEquatorialRing", eq_st, 0.0, 2.0 * math.pi, 36, 0.018, chrome)

    for i in range(8):
        a = i * math.pi / 4.0
        add_curved_plate_e(head_objs, f"GOTORib_{i}", (0.0, cy, 0.0), R * 1.03, R * 1.03, R * 1.03, 0.10, 2.15, 0.014, rot_e=(0.0, a, 0.0), mat=chrome, segs_u=4, segs_v=12)

    add_cyl_e(head_objs, "GOTOCrownBase", (0.0, cy + R * 0.90, 0.0), (0.0, cy + R * 1.08, 0.0), 0.115, 0.082, segs=20, mat=chrome)
    add_cyl_e(head_objs, "GOTOCrownCap", (0.0, cy + R * 1.08, 0.0), (0.0, cy + R * 1.14, 0.0), 0.068, 0.044, segs=16, mat=obsidian)

    # Iconic protruding forward compound eye + vivid glowing crimson photoreceptor ring (`+Z`)!
    add_cyl_e(head_objs, "GOTOEyeHousing", (0.0, cy, R * 0.88), (0.0, cy, R * 1.12), 0.118, 0.098, segs=24, mat=chrome)
    add_cyl_e(head_objs, "GOTOEyeBezel", (0.0, cy, R * 1.08), (0.0, cy, R * 1.16), 0.088, 0.076, segs=24, mat=obsidian)
    ring_pts = [(math.cos(2.0 * math.pi * k / 24.0) * 0.064, cy + math.sin(2.0 * math.pi * k / 24.0) * 0.064, R * 1.16) for k in range(25)]
    add_tube_path_e(extra_objs, "GOTOCrimsonRing", ring_pts, 0.012, segs=10, mat=em_crimson, cap_start=False, cap_end=False)
    add_ellipsoid_e(head_objs, "GOTOEyeLens", (0.0, cy, R * 1.145), (0.050, 0.050, 0.022), mat=common["visor_obsidian"], u_segs=18, v_segs=12)
    add_ellipsoid_e(extra_objs, "GOTOEyeCore", (0.0, cy, R * 1.168), (0.016, 0.016, 0.008), mat=em_crimson, u_segs=12, v_segs=8)

    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        add_cyl_e(head_objs, f"GOTOLatPod_{tag}", (sgn * R * 0.88, cy, R * 0.36), (sgn * R * 1.06, cy, R * 0.44), 0.052, 0.038, segs=14, mat=chrome)
        add_ellipsoid_e(extra_objs, f"GOTOLatOptic_{tag}", (sgn * R * 1.07, cy, R * 0.45), (0.020, 0.020, 0.020), mat=em_probe, u_segs=10, v_segs=8)
        add_box_e(head_objs, f"GOTOFin_{tag}", (sgn * R * 1.09, cy, -0.02), (0.048, 0.016, 0.095), (0, -sgn * 0.18, 0), obsidian, bevel_w=0.004)
        add_box_e(extra_objs, f"GOTOLatGlow_{tag}", (sgn * R * 1.08, cy, 0.0), (0.008, 0.012, 0.072), mat=em_crimson, bevel_w=0.0)

    add_cyl_e(head_objs, "GOTORepulBell", (0.0, cy - R * 0.88, 0.0), (0.0, cy - R * 1.14, 0.0), 0.145, 0.096, segs=22, mat=chrome)
    add_cyl_e(head_objs, "GOTORepulRim", (0.0, cy - R * 1.12, 0.0), (0.0, cy - R * 1.16, 0.0), 0.104, 0.088, segs=20, mat=obsidian)
    add_cyl_e(extra_objs, "GOTORepulGlow", (0.0, cy - R * 1.10, 0.0), (0.0, cy - R * 1.155, 0.0), 0.072, 0.056, segs=18, mat=em_repul)
    for ri in range(4):
        a = ri * math.pi * 0.5 + math.pi * 0.25
        px, pz = math.cos(a) * 0.125, math.sin(a) * 0.125
        add_cyl_e(head_objs, f"GOTORepulNoz_{ri}", (px, cy - R * 0.90, pz), (px * 1.12, cy - R * 1.08, pz * 1.12), 0.022, 0.016, segs=10, mat=chrome)
        add_ellipsoid_e(extra_objs, f"GOTORepulDot_{ri}", (px * 1.12, cy - R * 1.09, pz * 1.12), (0.013, 0.010, 0.013), mat=em_crimson, u_segs=8, v_segs=6)

    return head_objs, body_objs, extra_objs, {
        "display_name": "G0-T0",
        "species": "Interrogation Droid",
        "target_height": 1.45,
        "hover_min_y": 1.05,
        "hover_max_y": 1.75,
        "exact_eye_height": 1.40,
        "is_hovering": True,
    }


def build_char_companion_scoundrel(common):
    """12. Atton Rand / Scoundrel companion (~1.80m: real MPFB2 human face, iconic ribbed mustard-tan/oxblood spacer flight jacket, fingerless suede gauntlets, belt holster)."""
    head_objs, body_objs, extra_objs = [], [], []

    hair_mat = make_char_pbr_mat(
        "Atton_HairBrown", (0.20, 0.13, 0.085), (0.11, 0.07, 0.048),
        rough=0.58, metal=0.02, grain_scale=44.0, bump_str=0.20, pattern="brushed",
    )
    jacket_tan = make_char_pbr_mat(
        "Atton_MustardJacket", (0.68, 0.48, 0.20), (0.50, 0.34, 0.13),
        rough=0.50, metal=0.04, grain_scale=24.0, bump_str=0.22, wear_amt=0.30,
        wear_rgb=(0.82, 0.66, 0.38), pattern="leather",
    )
    oxblood = make_char_pbr_mat(
        "Atton_OxbloodSuede", (0.42, 0.13, 0.12), (0.28, 0.08, 0.075),
        rough=0.50, metal=0.04, grain_scale=26.0, bump_str=0.20, wear_amt=0.28,
        wear_rgb=(0.64, 0.28, 0.24), pattern="leather",
    )
    trousers = make_char_pbr_mat(
        "Atton_CorellianPants", (0.22, 0.24, 0.28), (0.15, 0.16, 0.19),
        rough=0.76, metal=0.02, grain_scale=24.0, bump_str=0.18, pattern="cloth",
    )

    human, rig, eyes = create_mpfb_actor(
        gender=1.0, age=0.34, muscle=0.66, weight=0.50, height=0.66,
        skin_stem="toigo_light_skin_male_bronze", skin_val=1.04,
        add_eyes=True, eye_hue=0.46, eye_sat=1.15,
    )
    hair_g   = equip_mpfb_garment(human, "hair", "culturalibre_hair_06", override_mat=hair_mat, solidify_t=0.002)
    jacket_g = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=jacket_tan, solidify_t=0.004)
    pants_g  = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_pants", override_mat=trousers, solidify_t=0.004)
    boots_g  = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_2", override_mat=common["leather_brown"], solidify_t=0.004)

    pose_mpfb_stance(rig, "scoundrel")
    sh_l   = bone_pos_e(rig, "upperarm_l")
    sh_r   = bone_pos_e(rig, "upperarm_r")
    el_l   = bone_pos_e(rig, "lowerarm_l")
    el_r   = bone_pos_e(rig, "lowerarm_r")
    wr_l   = bone_pos_e(rig, "hand_l")
    wr_r   = bone_pos_e(rig, "hand_r")
    pelv_p = bone_pos_e(rig, "pelvis")

    h_list, g_list = bake_rig_and_cleanup_mpfb(human, rig, [eyes, hair_g, jacket_g, pants_g, boots_g], keep_head=True, keep_hands=True, keep_body_below_neck=True)
    # Trim the lower pants portion off `male_casualsuit01` so ONLY the mustard-tan jacket remains above the dark Corellian trousers!
    bm_j = bmesh.new()
    bm_j.from_mesh(g_list[2].data)
    del_j = [v for v in bm_j.verts if b2e(v.co).y < pelv_p.y - 0.04]
    if del_j:
        bmesh.ops.delete(bm_j, geom=del_j, context="VERTS")
        bmesh.ops.recalc_face_normals(bm_j, faces=bm_j.faces)
    bm_j.to_mesh(g_list[2].data)
    bm_j.free()
    g_list[2].data.update()

    head_objs.extend(h_list)
    head_objs.extend(g_list[:2])  # Eyes + sculpted solid Atton hair in HeadAndHands!
    body_objs.extend(g_list[2:])

    # Iconic ribbed oxblood chest panels + snug shoulder yoke + upturned collar + fingerless suede gauntlets w/ brass buckles!
    for sgn, sh in ((1.0, sh_l), (-1.0, sh_r)):
        for ri in range(4):
            add_box_e(body_objs, f"AttonJacketRib_{int(sgn)}_{ri}", (sgn * 0.102, sh.y - 0.24 + ri * 0.060, 0.142), (0.046, 0.021, 0.014), (0, sgn * 0.22, 0), oxblood, bevel_w=0.005)
        add_curved_plate_e(body_objs, f"AttonShoulderYoke_{int(sgn)}", (sh.x + sgn * 0.008, sh.y + 0.005, sh.z), 0.102, 0.084, 0.104, 1.85, 1.15, 0.015, rot_e=(0, sgn * 0.12, -sgn * 0.48), mat=oxblood)
    collar_st = [(0.0, sh_l.y + 0.02, -0.002, 0.114, 0.104), (0.0, sh_l.y + 0.095, -0.006, 0.122, 0.112)]
    add_thick_draped_shell_e(body_objs, "AttonCollar", collar_st, math.pi * 0.72, math.pi * 2.28, 18, 0.014, oxblood)

    # Oxblood fingerless suede forearm gauntlets + brass wrist buckles showing Atton's bare MPFB2 fingers!
    for tag, el, wr, sgn in (("R", el_r, wr_r, -1.0), ("L", el_l, wr_l, 1.0)):
        p0 = el.lerp(wr, 0.36)
        p1 = wr.lerp(el, 0.04)
        add_cyl_e(body_objs, f"AttonGauntlet_{tag}", tuple(p0), tuple(p1), 0.052, 0.044, segs=16, mat=oxblood)
        pm = p0.lerp(p1, 0.74)
        add_box_e(body_objs, f"AttonBuckle_{tag}", (pm.x + sgn * 0.044, pm.y, pm.z), (0.008, 0.014, 0.016), mat=common["brass"], bevel_w=0.002)

    add_belt_and_pouches(body_objs, pelv_p.y + 0.05, 0.172, 0.126, common["leather_brown"], common["brass"], common["leather_dark"], holster_side=-1.0)

    return head_objs, body_objs, extra_objs, {
        "display_name": "Atton Rand / Scoundrel Companion",
        "species": "Human",
        "target_height": 1.80,
        "eye_height_ratio": 0.905,
    }


CHARACTER_REGISTRY = {
    "char_trandoshan_captain": build_char_trandoshan_captain,
    "char_aqualish_pirate": build_char_aqualish_pirate,
    "char_twilek_chemist": build_char_twilek_chemist,
    "char_duros_pilot": build_char_duros_pilot,
    "char_ithorian_deckhand": build_char_ithorian_deckhand,
    "char_human_crew": build_char_human_crew,
    "char_exile": build_char_exile,
    "char_hk47": build_char_hk47,
    "char_tsf_officer": build_char_tsf_officer,
    "char_mandalorian": build_char_mandalorian,
    "char_goto_droid": build_char_goto_droid,
    "char_companion_scoundrel": build_char_companion_scoundrel,
}


# ================================================================================================
# 6. NORMALIZATION, GROUNDING, UV-PRESERVING CYCLES HIP GPU 2-ZONE PBR BAKER & GLB EXPORTER
# ================================================================================================

def normalize_and_ground_objects(all_objs, meta):
    for o in all_objs:
        apply_all_modifiers(o)

    def measure_bounds_e(objs):
        min_v = Vector((1e9, 1e9, 1e9))
        max_v = Vector((-1e9, -1e9, -1e9))
        for o in objs:
            mw = o.matrix_world
            for vert in o.data.vertices:
                pe = b2e(mw @ vert.co)
                min_v.x = min(min_v.x, pe.x)
                min_v.y = min(min_v.y, pe.y)
                min_v.z = min(min_v.z, pe.z)
                max_v.x = max(max_v.x, pe.x)
                max_v.y = max(max_v.y, pe.y)
                max_v.z = max(max_v.z, pe.z)
        return min_v, max_v

    mn, mx = measure_bounds_e(all_objs)
    if meta.get("is_hovering"):
        cur_h = max(0.05, mx.y - mn.y)
        scale_f = (meta["hover_max_y"] - meta["hover_min_y"]) / cur_h
        tgt_min_y = meta["hover_min_y"]
    else:
        cur_h = max(0.05, mx.y - mn.y)
        scale_f = meta["target_height"] / cur_h
        tgt_min_y = 0.0

    for o in all_objs:
        bm = bmesh.new()
        bm.from_mesh(o.data)
        mw = o.matrix_world
        for v in bm.verts:
            pe = b2e(mw @ v.co)
            pe_new = Vector((
                pe.x * scale_f,
                (pe.y - mn.y) * scale_f + tgt_min_y,
                pe.z * scale_f,
            ))
            v.co = e2b(pe_new.x, pe_new.y, pe_new.z)
        o.matrix_world = Matrix.Identity(4)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(o.data)
        bm.free()
        o.data.update()

    return measure_bounds_e(all_objs)


def group_emissive_objects(extra_objs):
    em_by_mat = {}
    for eo in extra_objs:
        mname = eo.data.materials[0].name if eo.data.materials else "Emissive_Default"
        em_by_mat.setdefault(mname, []).append(eo)
    grouped = []
    for mname, group in em_by_mat.items():
        bpy.ops.object.select_all(action="DESELECT")
        for g in group:
            g.select_set(True)
        head = group[0]
        head.name = mname
        bpy.context.view_layer.objects.active = head
        if len(group) > 1:
            bpy.ops.object.join()
        bm = bmesh.new()
        bm.from_mesh(head.data)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(head.data)
        bm.free()
        head.data.update()
        grouped.append(head)
    return grouped


def bake_character_zone(zone_name, zone_objs, hide_objs, res=1024, max_tris_body=None):
    """
    Joins zone meshes while preserving every object's original `UVMap` (for MPFB2 photographic skin/eyes),
    builds a dedicated second `BAKE_UV` via Smart-UV unwrap, bakes Albedo + ORM + Tangent Normal on RX 7900 XTX,
    and swaps `BAKE_UV` -> `UVMap` cleanly before export!
    """
    if not zone_objs:
        return None
    t0 = time.time()

    # Ensure every mesh has a `UVMap` layer so joining aligns source UVs cleanly!
    for o in zone_objs:
        if not o.data.uv_layers:
            o.data.uv_layers.new(name="UVMap")
        else:
            o.data.uv_layers[0].name = "UVMap"
        if max_tris_body is None:
            # Smooth shading on organic faces/heads/hands (no harsh edge splits across faces!)
            for p in o.data.polygons:
                p.use_smooth = True
        else:
            set_sharp_auto_smooth(o, 48.0)

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    # Optional clean decimation ONLY on dense body garments (NEVER on HeadAndHands facial quads!)
    if max_tris_body is not None:
        hero.data.calc_loop_triangles()
        cur_t = len(hero.data.loop_triangles)
        if cur_t > max_tris_body:
            ratio = max(0.32, float(max_tris_body) / float(cur_t))
            dec = hero.modifiers.new("BodyDecimate", "DECIMATE")
            dec.ratio = ratio
            try:
                bpy.ops.object.modifier_apply(modifier=dec.name)
            except Exception:
                pass

    bm = bmesh.new()
    bm.from_mesh(hero.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0002)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(hero.data)
    bm.free()
    hero.data.update()

    # Create dedicated `BAKE_UV` while keeping original `UVMap` intact for MakeHuman image sampling!
    bake_uv = hero.data.uv_layers.new(name="BAKE_UV")
    hero.data.uv_layers.active = bake_uv
    bake_uv.active_render = True

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66.0), island_margin=0.004, area_weight=0.0)
    bpy.ops.object.mode_set(mode="OBJECT")

    for ho in hide_objs:
        ho.hide_render = True

    def create_img(name, non_color=False):
        im = bpy.data.images.new(name, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        return im

    img_albedo = create_img(f"{zone_name}_albedo", False)
    img_orm = create_img(f"{zone_name}_orm", True)
    img_normal = create_img(f"{zone_name}_normal", True)

    def set_bake_target(img, mode=None):
        for mat in hero.data.materials:
            if mat is None or not mat.use_nodes:
                continue
            nt = mat.node_tree
            out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
            bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
            if out is None or bsdf is None:
                continue
            for old_name in ("BAKE_TARGET", "BAKE_EMIT", "BAKE_ORM_COMB", "BAKE_UV_NODE"):
                old = nt.nodes.get(old_name)
                if old:
                    nt.nodes.remove(old)
            tn = nt.nodes.new("ShaderNodeTexImage")
            tn.name = "BAKE_TARGET"
            tn.image = img
            buv = nt.nodes.new("ShaderNodeUVMap")
            buv.name = "BAKE_UV_NODE"
            buv.uv_map = "BAKE_UV"
            nt.links.new(buv.outputs["UV"], tn.inputs["Vector"])
            nt.nodes.active = tn
            if mode == "ALBEDO":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                al_n = nt.nodes.get("ILM_ALBEDO")
                if al_n:
                    nt.links.new(al_n.outputs["Result"], em_n.inputs["Color"])
                elif bsdf.inputs["Base Color"].is_linked:
                    nt.links.new(bsdf.inputs["Base Color"].links[0].from_socket, em_n.inputs["Color"])
                else:
                    em_n.inputs["Color"].default_value = bsdf.inputs["Base Color"].default_value
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            elif mode == "ORM":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                comb = nt.nodes.new("ShaderNodeCombineColor")
                comb.name = "BAKE_ORM_COMB"
                ao_n, r_n, m_n = nt.nodes.get("ILM_AO"), nt.nodes.get("ILM_ROUGH"), nt.nodes.get("ILM_METAL")
                if ao_n:
                    nt.links.new(ao_n.outputs["AO"], comb.inputs["Red"])
                else:
                    comb.inputs["Red"].default_value = 1.0
                if r_n:
                    nt.links.new(r_n.outputs["Result"], comb.inputs["Green"])
                else:
                    comb.inputs["Green"].default_value = bsdf.inputs["Roughness"].default_value
                if m_n:
                    nt.links.new(m_n.outputs["Result"], comb.inputs["Blue"])
                else:
                    comb.inputs["Blue"].default_value = bsdf.inputs["Metallic"].default_value
                nt.links.new(comb.outputs["Color"], em_n.inputs["Color"])
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            else:
                nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    bpy.ops.object.select_all(action="DESELECT")
    hero.select_set(True)
    bpy.context.view_layer.objects.active = hero

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 16
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 8
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for im in (img_albedo, img_orm, img_normal):
        im.pack()

    # Remove original source `UVMap` and promote `BAKE_UV` -> `UVMap` for clean single-UV glTF export!
    old_uv = hero.data.uv_layers.get("UVMap")
    if old_uv is not None:
        hero.data.uv_layers.remove(old_uv)
    hero.data.uv_layers["BAKE_UV"].name = "UVMap"
    hero.data.uv_layers[0].active = True
    hero.data.uv_layers[0].active_render = True

    bmat = bpy.data.materials.new(f"{zone_name}_BakedPBR")
    bmat.use_nodes = True
    nt = bmat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    n_alb = nt.nodes.new("ShaderNodeTexImage")
    n_alb.image = img_albedo
    n_orm = nt.nodes.new("ShaderNodeTexImage")
    n_orm.image = img_orm
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(n_orm.outputs["Color"], sep.inputs["Color"])

    nt.links.new(n_alb.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    ng_name = "glTF Material Output"
    ng = bpy.data.node_groups.get(ng_name)
    if ng is None:
        ng = bpy.data.node_groups.new(ng_name, "ShaderNodeTree")
        ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_out = nt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = ng
    nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    n_nrm = nt.nodes.new("ShaderNodeTexImage")
    n_nrm.image = img_normal
    nrm_map = nt.nodes.new("ShaderNodeNormalMap")
    nrm_map.inputs["Strength"].default_value = 1.0
    nt.links.new(n_nrm.outputs["Color"], nrm_map.inputs["Color"])
    nt.links.new(nrm_map.outputs["Normal"], bsdf.inputs["Normal"])

    hero.data.materials.clear()
    hero.data.materials.append(bmat)

    for ho in hide_objs:
        ho.hide_render = False

    print(f"    [BAKED] {zone_name}: {len(hero.data.polygons)} polys @ {res}px in {time.time() - t0:.1f}s")
    return hero


def build_and_export_character(char_key, out_dir, res=1024):
    t_start = time.time()
    print(f"[SCULPT] Building `{char_key}` @ {res}px/zone...")
    reset_scene()
    common = make_common_mats()

    builder = CHARACTER_REGISTRY[char_key]
    head_objs, body_objs, extra_objs, meta = builder(common)

    all_objs = head_objs + body_objs + extra_objs
    mn_e, mx_e = normalize_and_ground_objects(all_objs, meta)

    grouped_em = group_emissive_objects(extra_objs)

    export_objs = []
    if head_objs:
        hide_for_head = body_objs + grouped_em
        hero_head = bake_character_zone(f"{char_key}_HeadAndHands", head_objs, hide_for_head, res=res, max_tris_body=None)
        export_objs.append(hero_head)
    if body_objs:
        hide_for_body = ([export_objs[0]] if export_objs else []) + grouped_em
        hero_body = bake_character_zone(f"{char_key}_BodyAndGear", body_objs, hide_for_body, res=res, max_tris_body=16000)
        export_objs.append(hero_body)
    export_objs.extend(grouped_em)

    tri_total, vert_total = 0, 0
    for o in export_objs:
        o.data.calc_loop_triangles()
        vert_total += len(o.data.vertices)
        tri_total += len(o.data.loop_triangles)

    glb_name = f"{char_key}.glb"
    glb_path = os.path.join(out_dir, glb_name)
    os.makedirs(out_dir, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    for o in export_objs:
        o.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=glb_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    glb_kb = os.path.getsize(glb_path) // 1024

    height = round(float(mx_e.y - mn_e.y), 4)
    if meta.get("exact_eye_height") is not None:
        eye_h = round(float(meta["exact_eye_height"]), 4)
    else:
        eye_h = round(float(mn_e.y + height * meta.get("eye_height_ratio", 0.905)), 4)
    radius = round(float(max(abs(mn_e.x), abs(mx_e.x), abs(mn_e.z), abs(mx_e.z))), 4)

    print(
        f"  [EXPORTED] {glb_name}: {tri_total} tris, {vert_total} verts, {glb_kb} KB | "
        f"Y=[{mn_e.y:.3f}..{mx_e.y:.3f}]m eye_y={eye_h:.3f}m r={radius:.3f}m ({time.time() - t_start:.1f}s)"
    )

    return {
        "file": glb_name,
        "display_name": meta["display_name"],
        "species": meta["species"],
        "height": round(float(mx_e.y if not meta.get("is_hovering") else meta["target_height"]), 4),
        "eye_height": eye_h,
        "forward_axis": "+Z",
        "radius": radius,
        "min_y": round(float(mn_e.y), 4),
        "max_y": round(float(mx_e.y), 4),
        "bounds_min": [round(float(mn_e.x), 4), round(float(mn_e.y), 4), round(float(mn_e.z), 4)],
        "bounds_max": [round(float(mx_e.x), 4), round(float(mx_e.y), 4), round(float(mx_e.z), 4)],
        "triangles": tri_total,
        "vertices": vert_total,
        "glb_size_kb": glb_kb,
    }


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & Cycles-bake Project Redemption 3D Space Characters + manifest")
    ap.add_argument("--out", default=os.path.abspath(os.path.join(SCRIPT_DIR, "..", "..", "assets", "space_characters")))
    ap.add_argument("--chars", default="all", help="Comma-separated list of character keys or 'all'")
    ap.add_argument("--res", type=int, default=1024, help="Per-zone Cycles PBR bake resolution (default 1024)")
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    manifest_path = os.path.join(args.out, "characters_manifest.json")

    manifest = {
        "version": 1,
        "coord_system": "right_handed_y_up_gltf",
        "forward_axis": "+Z",
        "up_axis": "+Y",
        "units": "meters",
        "characters": {},
    }
    if os.path.isfile(manifest_path):
        try:
            with open(manifest_path, "r", encoding="utf-8") as f:
                existing = json.load(f)
                if isinstance(existing.get("characters"), dict):
                    manifest["characters"].update(existing["characters"])
        except Exception:
            pass

    if args.chars.strip().lower() == "all":
        keys = list(CHARACTER_REGISTRY.keys())
    else:
        keys = [k.strip() for k in args.chars.split(",") if k.strip()]
        for k in keys:
            if k not in CHARACTER_REGISTRY:
                raise SystemExit(f"Unknown character key `{k}`. Valid: {', '.join(CHARACTER_REGISTRY.keys())}")

    t_all = time.time()
    for key in keys:
        entry = build_and_export_character(key, args.out, res=args.res)
        manifest["characters"][key] = entry

    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"[MANIFEST] Wrote {manifest_path} ({len(manifest['characters'])} characters) in {time.time() - t_all:.1f}s")


if __name__ == "__main__":
    main()
