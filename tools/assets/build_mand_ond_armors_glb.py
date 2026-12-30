#!/usr/bin/env python3
"""
Project Redemption — Round-8 3951 BBY Iconic Martial Armors Rigged GLB Builder (V2 Cinema PBR):
  1. `pack/models/pr_mandalorian_armor.glb` (`n_mandalorian01..03`, `extras.includes_head = true`,
     `H = 1.820 m`, canonical `N_Mandalorian` Odyssey A-pose skeleton):
     Authentic 3951 BBY Neo-Crusader Mandalorian Beskar Battle Armor — sculpted domed T-visor
     Neo-Crusader helmet with dorsal crest keel, recessed smoked obsidian T-visor, flared armored
     neck cowl, articulated bronze rangefinder stalk + optical head & breather hoses; hammered
     weathered blue-steel & tarnished-bronze beskar cuirass with hexagonal sternum diamond,
     sweeping Neo-Crusader layered shoulder pauldrons, saddle-leather ammo bandolier with brass
     power cells, tactical utility belt with pouches & dual thigh holsters, armored Mandalorian
     gauntlet vambraces (wrist micro-missile + twin emitter tubes), thigh cuisses, bronze-trimmed
     knee-pad cops, armored shin greaves, and rugged dual-nozzle Mandalorian thruster jetpack!
  2. `pack/models/pr_onderon_soldier.glb` (`n_ondsoldm1`, `extras.includes_head = false`,
     exact `headhook = (0.000, +0.010, +1.530)` matching vanilla `N_OndSoldM1.mdl` + `N_OndSoldierH`
     & unmasked Iziz heads with ZERO neck gap and ZERO chin clipping):
     Authentic 3951 BBY Onderon Royal Military Armor — sculpted antique bronze-gold & deep
     navy-teal breastplate and backplate bearing an embossed Iziz Beast-Rider winged sun-crest
     filigree emblem, standing bronze-piped royal gorget collar + sealed dark ballistic turtleneck
     plug, dual-lame royal shoulder pauldrons with subtle weathered bone-cream Iziz officer sash,
     matte navy-teal wool military tunic (preserving real CC0 MPFB2 2048px garment normal maps!),
     oxblood-leather cross-strap & royal utility belt with Iziz shield buckle & canvas field pouches,
     armored forearm vambraces over anatomical gloved hands, layered hip/thigh tasset faulds, and
     sculpted bronze-trimmed shin greaves over dark leather military boots!

100% Clean-Room CC0 MPFB2 + AMD RX 7900 XTX HIP GPU Cycles PBR Bake.
Strictly matte woven cloth (`rough = 0.88–0.94`, `metal = 0.0`, ZERO plastic sheen) contrasted
against forged brushed beskar/bronze/steel (`metal = 0.84–0.92`, `rough = 0.30–0.40`).
Native KOTOR II Odyssey coordinate space (`export_yup=False`, `+Y` fwd, `+Z` up, `+X` right),
`extras.odyssey_z_up = true`, `0.0%` inverted UVs, `0` red backfaces, bloom-safe max sRGB <= 0.79.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_mand_ond_armors_glb.py
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import time
from pathlib import Path

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import apply_all_modifiers, make_obj, reset_scene, srgb_to_lin  # noqa: E402
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_curved_plate_e,
    add_cyl_e,
    add_ellipsoid_e,
    add_sculpt_loft_y,
    add_thick_draped_shell_e,
    add_tube_path_e,
    b2e,
    bone_pos_e,
    create_mpfb_actor,
    e2b,
    equip_mpfb_garment,
    sculpt_head_mesh,
)
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
    bake_zone_uv_positive_bloom_safe,
    build_k2_humanoid_armature,
    flatten_mpfb_preserving_weights,
    make_v2_common_mats,
    make_v2_pbr_mat,
    mpfb_asset_dir,
    pose_mpfb_kotor_apose,
    record_mpfb_joints_b,
    remap_vertex_groups_to_k2,
    solidify_and_recalc,
    transform_to_odyssey_k2_and_ground,
)


# ---------------------------------------------------------------------------
# Shared Armor Sculpting, Headhook Alignment & GLB Patch Helpers
# ---------------------------------------------------------------------------

def make_forged_metal_mat(
    name: str,
    base_rgb: tuple[float, float, float],
    alt_rgb: tuple[float, float, float],
    rough: float = 0.34,
    rough_var: float = 0.07,
    metal: float = 0.88,
    grain_scale: float = 34.0,
    bump_str: float = 0.20,
    crevice_dark: float = 0.42,
    crev_rgb: tuple[float, float, float] = (0.06, 0.07, 0.09),
    hammered: bool = False,
) -> bpy.types.Material:
    """Forged 3951 BBY beskar / brushed bronze-steel armor PBR material tuned for
    `redeemed_pbr.wgsl`'s horizon-split metallic IBL (`#301`): crisp metallic glint,
    fine directional brushing, subtle hammered peening, and darkened edge-wear crevices."""
    mat = make_v2_pbr_mat(
        name,
        base_rgb,
        alt_rgb,
        rough=rough,
        rough_var=rough_var,
        metal=metal,
        grain_scale=grain_scale,
        bump_str=bump_str,
        bump_dist=0.0024,
        ao_dist=0.075,
        crevice_dark=crevice_dark,
        crev_rgb=crev_rgb,
        pattern="brushed",
    )
    if hammered:
        nt = mat.node_tree
        bmp = next((n for n in nt.nodes if n.type == "BUMP"), None)
        tc = next((n for n in nt.nodes if n.type == "TEX_COORD"), None)
        if bmp is not None and tc is not None and bmp.inputs["Height"].is_linked:
            orig_h = bmp.inputs["Height"].links[0].from_socket
            vor = nt.nodes.new("ShaderNodeTexVoronoi")
            vor.feature = "SMOOTH_F1"
            vor.inputs["Scale"].default_value = 32.0
            vor.inputs["Smoothness"].default_value = 0.55
            nt.links.new(tc.outputs["Object"], vor.inputs["Vector"])
            mix_h = nt.nodes.new("ShaderNodeMix")
            mix_h.data_type = "FLOAT"
            mix_h.inputs["Factor"].default_value = 0.34
            nt.links.new(orig_h, mix_h.inputs["A"])
            nt.links.new(vor.outputs["Distance"], mix_h.inputs["B"])
            nt.links.new(mix_h.outputs["Result"], bmp.inputs["Height"])
    return mat


def _limb_basis_e(p0: Vector, p1: Vector) -> tuple[Vector, Vector, Vector]:
    """Orthonormal basis `(axis, right_x, fwd_z)` in E-space along limb vector `p0 -> p1`."""
    axis = (p1 - p0).normalized()
    fwd_hint = Vector((0.0, 0.0, 1.0))
    right = axis.cross(fwd_hint)
    if right.length < 1e-4:
        right = axis.cross(Vector((1.0, 0.0, 0.0)))
    right.normalize()
    fwd = right.cross(axis).normalized()
    if fwd.z < 0.0:
        fwd = -fwd
        right = -right
    return axis, right, fwd


def add_limb_armor_shell_e(
    objs: list[bpy.types.Object],
    name: str,
    p0: Vector,
    p1: Vector,
    stations: list[tuple[float, float, float, float]],
    a_start: float,
    a_end: float,
    segs_u: int,
    thickness: float,
    mat: bpy.types.Material,
    subsurf: int = 0,
) -> bpy.types.Object:
    """Closed watertight contoured armor plate wrapped around a posed limb segment `p0 -> p1`
    (for forearm vambraces, thigh cuisses, shin greaves, knee cops).
    Each station is `(t_along, rx, rz, fwd_shift)` where `a = +pi/2` faces `+fwd` (front of limb)
    and `a = 0` faces `+right`."""
    axis, right, fwd = _limb_basis_e(p0, p1)
    bm = bmesh.new()
    out_g, in_g = [], []
    is_closed = abs((a_end - a_start) - math.tau) < 1e-3

    for t, rx, rz, fsh in stations:
        c = p0.lerp(p1, t) + fwd * fsh
        o_r, i_r = [], []
        for ui in range(segs_u + 1):
            a = a_start + (a_end - a_start) * (ui / float(segs_u))
            ca, sa = math.cos(a), math.sin(a)
            po = c + right * (ca * (rx + thickness * 0.5)) + fwd * (sa * (rz + thickness * 0.5))
            pi = c + right * (ca * max(0.010, rx - thickness * 0.5)) + fwd * (sa * max(0.010, rz - thickness * 0.5))
            o_r.append(bm.verts.new(e2b(po.x, po.y, po.z)))
            i_r.append(bm.verts.new(e2b(pi.x, pi.y, pi.z)))
        out_g.append(o_r)
        in_g.append(i_r)

    n_s = len(stations)
    for s in range(n_s - 1):
        for u in range(segs_u):
            bm.faces.new((out_g[s][u], out_g[s][u + 1], out_g[s + 1][u + 1], out_g[s + 1][u]))
            bm.faces.new((in_g[s][u], in_g[s + 1][u], in_g[s + 1][u + 1], in_g[s][u + 1]))
    for u in range(segs_u):
        bm.faces.new((out_g[0][u], in_g[0][u], in_g[0][u + 1], out_g[0][u + 1]))
        bm.faces.new((out_g[-1][u], out_g[-1][u + 1], in_g[-1][u + 1], in_g[-1][u]))
    if not is_closed:
        for s in range(n_s - 1):
            bm.faces.new((out_g[s][0], out_g[s + 1][0], in_g[s + 1][0], in_g[s][0]))
            bm.faces.new((out_g[s][-1], in_g[s][-1], in_g[s + 1][-1], out_g[s + 1][-1]))
    else:
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0004)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, subsurf=subsurf)
    objs.append(obj)
    return obj


def add_flat_strap_path_e(
    objs: list[bpy.types.Object],
    name: str,
    pts_e: list[tuple[float, float, float]],
    width: float,
    thickness: float,
    torso_center_e: tuple[float, float, float],
    mat: bpy.types.Material,
    closed_loop: bool = True,
) -> bpy.types.Object:
    """Builds a closed watertight flat beveled leather/cloth strap ribbon (`width x thickness`)
    following a densely subdivided smooth curve through `pts_e` with its thickness normal
    oriented radially outward from `torso_center_e` (zero polygonal kinks or V-spikes!)."""
    raw_pts = [Vector(p) for p in pts_e]
    if closed_loop and (raw_pts[0] - raw_pts[-1]).length < 1e-4:
        raw_pts = raw_pts[:-1]
    # Catmull-Rom smooth subdivision (4x denser!) so straps hug curved armor organically!
    m = len(raw_pts)
    pts: list[Vector] = []
    sub_steps = 4
    n_segs = m if closed_loop else (m - 1)
    for i in range(n_segs):
        p0 = raw_pts[(i - 1) % m] if closed_loop else raw_pts[max(0, i - 1)]
        p1 = raw_pts[i]
        p2 = raw_pts[(i + 1) % m] if closed_loop else raw_pts[min(m - 1, i + 1)]
        p3 = raw_pts[(i + 2) % m] if closed_loop else raw_pts[min(m - 1, i + 2)]
        for st in range(sub_steps):
            t = st / float(sub_steps)
            t2, t3 = t * t, t * t * t
            q = 0.5 * (
                (2.0 * p1)
                + (-p0 + p2) * t
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
            )
            pts.append(q)
    if not closed_loop:
        pts.append(raw_pts[-1])
    n = len(pts)
    tc = Vector(torso_center_e)
    bm = bmesh.new()
    rings: list[list[bmesh.types.BMVert]] = []
    # 8-point chamfered flat rectangle cross-section in (side_u, outward_n)
    hw, ht = width * 0.5, thickness * 0.5
    cham = min(hw, ht) * 0.35
    prof = [
        (-hw + cham, -ht), (hw - cham, -ht),
        (hw, -ht + cham),  (hw, ht - cham),
        (hw - cham, ht),   (-hw + cham, ht),
        (-hw, ht - cham),  (-hw, -ht + cham),
    ]
    n_p = len(prof)
    for i in range(n):
        p_prev = pts[(i - 1) % n] if closed_loop else pts[max(0, i - 1)]
        p_next = pts[(i + 1) % n] if closed_loop else pts[min(n - 1, i + 1)]
        t_vec = (p_next - p_prev).normalized()
        rad = Vector((pts[i].x - tc.x, (pts[i].y - tc.y) * 0.25, pts[i].z - tc.z))
        if rad.length < 1e-4:
            rad = Vector((0.0, 0.0, 1.0))
        out_n = (rad - t_vec * rad.dot(t_vec))
        if out_n.length < 1e-4:
            out_n = Vector((0.0, 0.0, 1.0))
        out_n.normalize()
        side_u = t_vec.cross(out_n).normalized()
        ring = []
        for su, sn in prof:
            pe = pts[i] + side_u * su + out_n * sn
            ring.append(bm.verts.new(e2b(pe.x, pe.y, pe.z)))
        rings.append(ring)

    segs = n if closed_loop else (n - 1)
    for i in range(segs):
        r0 = rings[i]
        r1 = rings[(i + 1) % n]
        for k in range(n_p):
            nk = (k + 1) % n_p
            bm.faces.new((r0[k], r0[nk], r1[nk], r1[k]))
    if not closed_loop:
        bm.faces.new(tuple(reversed(rings[0])))
        bm.faces.new(tuple(rings[-1]))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def measure_torso_envelope_e(obj: bpy.types.Object, y_center: float, y_band: float = 0.055, x_lim: float = 0.24) -> tuple[float, float, float, float]:
    """Returns `(rx_max, z_front, z_back, z_center)` in E-space for posed torso mesh near `y_center`."""
    vs = [b2e(obj.matrix_world @ v.co) for v in obj.data.vertices]
    sel = [p for p in vs if abs(p.y - y_center) <= y_band and abs(p.x) <= x_lim]
    if not sel:
        return (0.175, 0.130, -0.115, 0.008)
    rx = max(abs(p.x) for p in sel)
    zf = max(p.z for p in sel)
    zb = min(p.z for p in sel)
    return (rx, zf, zb, 0.5 * (zf + zb))


def transform_to_odyssey_k2_by_neck_z(
    objs: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    target_neck_z: float = 1.5297,
) -> dict[str, Vector]:
    """For `includes_head = false` armored bodies (like `N_OndSoldM1`):
    Scales uniformly so boot soles ground flush at `Z = 0.000` AND `neck_01` / `headhook`
    lands at exact vanilla `target_neck_z` so attached vanilla KOTOR II heads seat with ZERO gap!"""
    min_z = 1e9
    for o in objs:
        mw = o.matrix_world
        for v in o.data.vertices:
            min_z = min(min_z, (mw @ v.co).z)
    nk_z = joints_b["neck_01"].z
    scale_f = target_neck_z / max(nk_z - min_z, 0.1)

    def xform_pt(p: Vector) -> Vector:
        return Vector((-p.x * scale_f, -p.y * scale_f, (p.z - min_z) * scale_f))

    for o in objs:
        mw = o.matrix_world
        bm = bmesh.new()
        bm.from_mesh(o.data)
        for v in bm.verts:
            v.co = xform_pt(mw @ v.co)
        bm.to_mesh(o.data)
        bm.free()
        o.matrix_world = Matrix.Identity(4)
        o.data.update()

    return {k: xform_pt(v) for k, v in joints_b.items()}


def add_shoulder_plate_bones(arm_obj: bpy.types.Object, joints_k2: dict[str, Vector]) -> None:
    """Adds optional `LShldrPlate_g` / `RShldrPlate_g` child bones matching `N_Mandalorian.mdl`."""
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm_obj.data.edit_bones
    for side, cap in (("l", "L"), ("r", "R")):
        bname = f"{cap}ShldrPlate_g"
        parent = f"{side}bicep_g"
        if bname not in eb and parent in eb:
            ua = joints_k2[f"upperarm_{side}"]
            b = eb.new(bname)
            b.head = ua + Vector((-0.025 if side == "l" else 0.025, 0.0, 0.045))
            b.tail = b.head + Vector((0.0, 0.0, 0.06))
            b.use_connect = False
            b.parent = eb[parent]
    bpy.ops.object.mode_set(mode="OBJECT")


def align_headhook_exact(arm_obj: bpy.types.Object, target_pos: Vector) -> None:
    """Positions `headhook` bone head at exact vanilla `N_OndSoldM1` `(0.000, +0.010, +1.530)`."""
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm_obj.data.edit_bones
    if "headhook" in eb:
        b = eb["headhook"]
        b.head = target_pos.copy()
        b.tail = target_pos + Vector((0.0, 0.0, 0.04))
    bpy.ops.object.mode_set(mode="OBJECT")


def patch_armor_glb_extras(glb_path: Path, includes_head: bool) -> None:
    """Writes `odyssey_z_up = true` and exact `includes_head` flag onto asset, root, and scene extras."""
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "Not a valid GLB header"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    for holder in (g.setdefault("asset", {}), g):
        ex = holder.setdefault("extras", {})
        ex["odyssey_z_up"] = True
        ex["includes_head"] = bool(includes_head)
    if g.get("scenes"):
        sex = g["scenes"][0].setdefault("extras", {})
        sex["odyssey_z_up"] = True
        sex["includes_head"] = bool(includes_head)

    skins = g.get("skins", [])
    assert skins and len(skins[0].get("joints", [])) >= 20, f"Expected skinned K2 rig, got skins={len(skins)}"

    jbytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
    while len(jbytes) % 4 != 0:
        jbytes += b" "
    total_len = 12 + 8 + len(jbytes) + 8 + len(bin_buf)
    with glb_path.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(jbytes), b"JSON"))
        f.write(jbytes)
        f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
        f.write(bin_buf)


def export_rigged_armor_glb(
    arm_obj: bpy.types.Object,
    export_meshes: list[bpy.types.Object],
    out_glb: Path,
    includes_head: bool,
) -> None:
    out_glb.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    arm_obj.select_set(True)
    for m_obj in export_meshes:
        m_obj.select_set(True)
    bpy.context.view_layer.objects.active = arm_obj

    bpy.ops.export_scene.gltf(
        filepath=str(out_glb),
        export_format="GLB",
        use_selection=True,
        export_yup=False,
        export_apply=False,
        export_skins=True,
        export_all_influences=False,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
        export_extras=True,
    )
    patch_armor_glb_extras(out_glb, includes_head=includes_head)


# ==============================================================================
# 1. MANDALORIAN NEO-CRUSADER BESKAR BATTLE ARMOR (`pr_mandalorian_armor.glb`)
# ==============================================================================

def build_mandalorian_armor(out_glb: Path, res: int = 1024) -> None:
    t_start = time.time()
    print(f"[build_mandalorian_armor] Building 3951 BBY Neo-Crusader Beskar Armor -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # Authentic 3951 BBY Neo-Crusader Mandalorian Palette:
    # Weathered hammered blue-steel beskar + tarnished bronze trim + deep midnight-slate full-sleeved undersuit
    beskar_blue = make_forged_metal_mat(
        "Mand_BeskarBlueSteel",
        (0.24, 0.36, 0.48), (0.38, 0.50, 0.62),
        rough=0.32, rough_var=0.07, metal=0.88, grain_scale=30.0, bump_str=0.22,
        crevice_dark=0.46, crev_rgb=(0.05, 0.07, 0.10), hammered=True,
    )
    beskar_dark = make_forged_metal_mat(
        "Mand_BeskarDarkSlate",
        (0.16, 0.21, 0.27), (0.25, 0.31, 0.38),
        rough=0.38, rough_var=0.06, metal=0.84, grain_scale=34.0, bump_str=0.20,
        crevice_dark=0.44, crev_rgb=(0.04, 0.05, 0.07), hammered=True,
    )
    beskar_bronze = make_forged_metal_mat(
        "Mand_TarnishedBronze",
        (0.58, 0.42, 0.22), (0.40, 0.28, 0.14),
        rough=0.34, rough_var=0.06, metal=0.90, grain_scale=36.0, bump_str=0.16,
        crevice_dark=0.40, crev_rgb=(0.12, 0.08, 0.04), hammered=False,
    )
    visor_obsidian = make_v2_pbr_mat(
        "Mand_TVisorObsidian",
        (0.03, 0.04, 0.06), (0.05, 0.07, 0.10),
        rough=0.12, rough_var=0.02, metal=0.26, grain_scale=24.0, bump_str=0.02,
        crevice_dark=0.20, crev_rgb=(0.01, 0.01, 0.02), pattern="brushed",
    )
    undersuit_slate = make_v2_pbr_mat(
        "Mand_FlightUndersuit",
        (0.12, 0.14, 0.18), (0.09, 0.105, 0.14),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=42.0, bump_str=0.34,
        crev_rgb=(0.03, 0.035, 0.05), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.80,
    )
    glove_leather = make_v2_pbr_mat(
        "Mand_GloveLeather",
        (0.13, 0.12, 0.13), (0.09, 0.08, 0.09),
        rough=0.74, rough_var=0.06, metal=0.02, grain_scale=34.0, bump_str=0.26,
        crev_rgb=(0.03, 0.03, 0.035), pattern="leather",
    )
    bandolier_leather = make_v2_pbr_mat(
        "Mand_SaddleBandolier",
        (0.32, 0.19, 0.11), (0.22, 0.12, 0.07),
        rough=0.82, rough_var=0.06, metal=0.0, grain_scale=30.0, bump_str=0.32,
        crev_rgb=(0.07, 0.04, 0.02), pattern="leather",
    )
    boot_leather = make_v2_pbr_mat(
        "Mand_CombatBoot",
        (0.13, 0.12, 0.12), (0.085, 0.08, 0.08),
        rough=0.72, rough_var=0.06, metal=0.02, grain_scale=32.0, bump_str=0.26,
        crev_rgb=(0.03, 0.03, 0.03), pattern="leather",
    )

    # === 1. CC0 MPFB2 ATHLETIC WARRIOR BASE + FULL-SLEEVED FLIGHT UNDERSUIT + COMBAT BOOTS ===
    human, rig, _ = create_mpfb_actor(
        gender=1.0, age=0.45, muscle=0.68, weight=0.47, height=0.66,
        add_eyes=False,
    )
    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit01",
        override_mat=undersuit_slate, solidify_t=0.0035,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "rehmanpolanski_viking_boots",
        override_mat=boot_leather, solidify_t=0.004,
    )

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    neck_e = bone_pos_e(rig, "neck_01")
    head_e = bone_pos_e(rig, "head")
    pelv_e = bone_pos_e(rig, "pelvis")
    s1_e = bone_pos_e(rig, "spine_01")
    s2_e = bone_pos_e(rig, "spine_02")
    s3_e = bone_pos_e(rig, "spine_03")
    sh_l_e = bone_pos_e(rig, "upperarm_l")
    sh_r_e = bone_pos_e(rig, "upperarm_r")
    el_l_e = bone_pos_e(rig, "lowerarm_l")
    el_r_e = bone_pos_e(rig, "lowerarm_r")
    wr_l_e = bone_pos_e(rig, "hand_l")
    wr_r_e = bone_pos_e(rig, "hand_r")
    th_l_e = bone_pos_e(rig, "thigh_l")
    th_r_e = bone_pos_e(rig, "thigh_r")
    kn_l_e = bone_pos_e(rig, "calf_l")
    kn_r_e = bone_pos_e(rig, "calf_r")
    ft_l_e = bone_pos_e(rig, "foot_l")
    ft_r_e = bone_pos_e(rig, "foot_r")

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for g in (suit, boots):
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # Keep ONLY anatomical 5-fingered gloved hands from `human` (helmet seals head & neck completely!)
    human.data.materials.clear()
    human.data.materials.append(glove_leather)
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_v = [
        v for v in bm_h.verts
        if (b2e(v.co) - wr_l_e).length >= 0.165 and (b2e(v.co) - wr_r_e).length >= 0.165
    ]
    if del_v:
        bmesh.ops.delete(bm_h, geom=del_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()

    # Trim trouser ankles tucked inside boots AND tuck covered upper-torso undersuit cleanly
    # inward (-14% radial) beneath forged armor cuirass & backplate so ZERO shirt cloth pokes through!
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    sh_in_x = min(abs(sh_l_e.x), abs(sh_r_e.x)) - 0.018
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    del_sv = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y - 0.06]
    if del_sv:
        bmesh.ops.delete(bm_s, geom=del_sv, context="VERTS")
    for v in bm_s.verts:
        pe = b2e(v.co)
        if pelv_e.y + 0.05 < pe.y < neck_e.y - 0.015 and abs(pe.x) < sh_in_x:
            # Smooth edge blend near waist, shoulders & neck so sleeves & waist stay seamless!
            wx = max(0.0, min(1.0, (sh_in_x - abs(pe.x)) / 0.045))
            wy = max(0.0, min(1.0, min((pe.y - (pelv_e.y + 0.05)) / 0.05, ((neck_e.y - 0.015) - pe.y) / 0.04)))
            k = 1.0 - 0.14 * wx * wy
            v.co = e2b(pe.x * k, pe.y, pe.z * k)
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    # Measure posed torso envelope across chest, mid-torso, and waist
    # Measure posed torso envelope across waist, lower ribs, TRUE upper pectorals (`y_pec`), & collarbone (`y_clav`)!
    y_pec = s3_e.y * 0.48 + neck_e.y * 0.52
    y_clav = neck_e.y - 0.036
    ws_rx, ws_zf, ws_zb, ws_cz = measure_torso_envelope_e(suit, pelv_e.y + 0.06)
    md_rx, md_zf, md_zb, md_cz = measure_torso_envelope_e(suit, s3_e.y + 0.01)
    pc_rx, pc_zf, pc_zb, pc_cz = measure_torso_envelope_e(suit, y_pec)
    cl_rx, cl_zf, cl_zb, cl_cz = measure_torso_envelope_e(suit, y_clav, y_band=0.04, x_lim=0.18)
    ws_rz = 0.5 * (ws_zf - ws_zb)
    md_rz = 0.5 * (md_zf - md_zb)
    pc_rz = 0.5 * (pc_zf - pc_zb)
    cl_rz = 0.5 * (cl_zf - cl_zb)
    ch_rx, ch_zf, ch_zb, ch_cz, ch_rz = pc_rx, pc_zf, pc_zb, pc_cz, pc_rz

    zone_upper: list[bpy.types.Object] = []
    zone_lower: list[bpy.types.Object] = [suit, boots, human]

    # === 2. ICONIC 3951 BBY NEO-CRUSADER MANDALORIAN BESKAR HELMET & ARMORED NECK COWL ===
    hc = (0.0, head_e.y + 0.088, head_e.z + 0.012)

    def mand_helm_deform(nx: float, ny: float, nz: float, px: float, py: float, pz: float) -> tuple[float, float, float]:
        dx, dy, dz = 0.0, 0.0, 0.0
        # Slight conical/domed Neo-Crusader crown taper + central dorsal crest ridge
        if ny > 0.10:
            taper = max(0.0, (ny - 0.10) / 0.90)
            dx -= px * 0.10 * (taper ** 1.4)
            # Dorsal center crest keel running front-to-back over top of dome
            keel = math.exp(-((nx / 0.13) ** 2)) * max(0.0, ny - 0.18) * 0.015
            dy += keel
            dz += keel * 0.35 * max(0.0, nz)
        # Pronounced armored Neo-Crusader brow overhang ridge above the T-visor!
        if nz > 0.35:
            brow = math.exp(-(((ny - 0.24) / 0.11) ** 2)) * max(0.0, (nz - 0.35) / 0.65)
            dz += 0.016 * brow
            dy += 0.004 * brow
        # Deeply recessed crisp Mandalorian T-visor cavity (horizontal eye bar + vertical nose slot)!
        if nz > 0.45:
            h_bar = math.exp(-(((ny - 0.06) / 0.075) ** 2)) * (1.0 / (1.0 + math.exp((abs(nx) - 0.60) * 18.0)))
            v_bar = math.exp(-((nx / 0.105) ** 2)) * (1.0 / (1.0 + math.exp((ny - 0.10) * 18.0))) * (1.0 / (1.0 + math.exp((-0.66 - ny) * 16.0)))
            t_mask = max(h_bar, v_bar) * max(0.0, (nz - 0.45) / 0.55)
            dz -= 0.019 * t_mask
        # Angular beveled Mandalorian cheek hollows sweeping cleanly toward ear-caps
        if -0.58 < ny < 0.02 and 0.20 < abs(nx) < 0.85 and nz > 0.05:
            chk = math.sin(((ny + 0.58) / 0.60) * math.pi) * math.sin(((abs(nx) - 0.20) / 0.65) * math.pi)
            dx -= math.copysign(0.011 * chk, nx)
            dz += 0.008 * chk * max(0.0, nz)
        # Flared Neo-Crusader armored mandible & rear neck skirt sealing seamlessly into neck cowl
        if ny < -0.45:
            flare = (-0.45 - ny) / 0.55
            dx += px * 0.18 * flare
            dz += pz * 0.12 * flare
            if nz < -0.1:
                dy -= 0.026 * flare
        return (dx, dy, dz)

    o_helm = sculpt_head_mesh(
        "MandHelmShell", hc, rx=0.108, ry=0.138, rz=0.126,
        deform_fn=mand_helm_deform, mat=beskar_blue, u_segs=48, v_segs=36,
    )
    zone_upper.append(o_helm)
    assign_uniform_weights(o_helm, {"head": 1.0})

    # Smoked obsidian recessed T-visor insert nested cleanly inside sculpted T-channel (razor-crisp T!)
    o_vh = add_curved_plate_e(
        zone_upper, "MandVisorHoriz",
        (0.0, hc[1] + 0.008, hc[2] - 0.003),
        rx=0.105, ry=0.046, rz=0.120, a_span=math.radians(102.0), y_span=math.radians(28.0),
        thickness=0.009, mat=visor_obsidian, segs_u=18, segs_v=6,
    )
    o_vv = add_curved_plate_e(
        zone_upper, "MandVisorVert",
        (0.0, hc[1] - 0.028, hc[2] - 0.003),
        rx=0.104, ry=0.072, rz=0.120, a_span=math.radians(20.0), y_span=math.radians(60.0),
        thickness=0.009, mat=visor_obsidian, segs_u=8, segs_v=8,
    )
    # Tarnished bronze dorsal crown crest sweeping cleanly over TOP dome (brow -> apex -> occiput, ZERO visor overlap!)
    crest_pts = [
        (0.0, hc[1] + 0.072, hc[2] + 0.102),
        (0.0, hc[1] + 0.118, hc[2] + 0.064),
        (0.0, hc[1] + 0.144, hc[2] + 0.004),
        (0.0, hc[1] + 0.128, hc[2] - 0.068),
        (0.0, hc[1] + 0.062, hc[2] - 0.112),
    ]
    o_crest = add_tube_path_e(zone_upper, "MandHelmCrest", crest_pts, 0.011, segs=8, mat=beskar_bronze)
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        o_ear = add_box_e(
            zone_upper, f"MandEarCap_{tag}",
            (sgn * 0.108, hc[1] - 0.012, hc[2] - 0.004), (0.014, 0.044, 0.028),
            mat=beskar_bronze, bevel_w=0.004,
        )
        assign_uniform_weights(o_ear, {"head": 1.0})
    # Articulated right-temple rangefinder stalk (-X in E-space -> +X K2 Right!) + optical viewfinder head
    rf_x = -0.122
    o_rfs = add_cyl_e(
        zone_upper, "MandRangefinderStalk",
        (rf_x, hc[1] - 0.006, hc[2] - 0.002), (rf_x - 0.004, hc[1] + 0.172, hc[2] + 0.004),
        0.0055, 0.0045, segs=10, mat=common["chrome"],
    )
    o_rfh = add_box_e(
        zone_upper, "MandRangefinderHead",
        (rf_x + 0.016, hc[1] + 0.176, hc[2] + 0.010), (0.024, 0.013, 0.014),
        mat=beskar_bronze, bevel_w=0.003,
    )
    o_rfl = add_box_e(
        zone_upper, "MandRangefinderLens",
        (rf_x + 0.018, hc[1] + 0.176, hc[2] + 0.024), (0.016, 0.008, 0.004),
        mat=visor_obsidian, bevel_w=0.001,
    )
    # Recessed chin vocoder breather grille + twin braided breather hoses sweeping down into gorget!
    o_voc = add_box_e(
        zone_upper, "MandChinVocoder",
        (0.0, hc[1] - 0.098, hc[2] + 0.095), (0.026, 0.018, 0.014),
        rot_e=(0.25, 0.0, 0.0), mat=beskar_dark, bevel_w=0.003,
    )
    for ob in (o_vh, o_vv, o_crest, o_rfs, o_rfh, o_rfl, o_voc):
        assign_uniform_weights(ob, {"head": 1.0})

    # Integrated Neo-Crusader Armored Neck Cowl (seals helmet smoothly into chestplate — zero neck gap!)
    o_cowl = add_sculpt_loft_y(
        zone_upper, "MandNeckCowl",
        [
            (0.0, neck_e.y - 0.042, neck_e.z - 0.002, 0.132, 0.122, 0.128),
            (0.0, neck_e.y + 0.008, neck_e.z + 0.002, 0.104, 0.098, 0.106),
            (0.0, neck_e.y + 0.068, neck_e.z + 0.008, 0.094, 0.092, 0.098),
            (0.0, hc[1] - 0.068,    hc[2] - 0.002,    0.096, 0.098, 0.102),
        ],
        segs=24, mat=beskar_dark,
    )
    assign_uniform_weights(o_cowl, {"neck_01": 0.52, "head": 0.28, "spine_03": 0.20})

    # Corrugated front breather tube arching from chin vocoder into upper chestplate (classic vanilla detail!)
    o_hose = add_tube_path_e(
        zone_upper, "MandBreatherHose",
        [
            (0.0, hc[1] - 0.098, hc[2] + 0.098),
            (0.0, neck_e.y + 0.014, neck_e.z + 0.106),
            (0.0, neck_e.y - 0.044, ch_zf + 0.030),
        ],
        0.012, segs=12, mat=common["gunmetal"],
    )
    assign_uniform_weights(o_hose, {"neck_01": 0.45, "spine_03": 0.55})

    # === 3. FULL-HEIGHT HAMMERED BESKAR CHEST CUIRASS, COLLAR GORGET, STERNUM DIAMOND & BACKPLATE ===
    # Compact armored collarbone gorget sitting cleanly at base of neck cowl
    o_gorg = add_thick_draped_shell_e(
        zone_upper, "MandCollarGorget",
        [
            (0.0, y_clav - 0.010, cl_cz, min(cl_rx + 0.016, 0.165), cl_rz + 0.028),
            (0.0, neck_e.y - 0.012, neck_e.z, 0.124, 0.114),
        ],
        a_start=math.pi * 0.15, a_end=math.pi * 0.85, segs_u=26, thickness=0.012, mat=beskar_bronze,
    )
    assign_uniform_weights(o_gorg, {"spine_03": 0.86, "neck_01": 0.14})

    # Full-height sculpted hammered blue-steel chest cuirass (waist -> ribs -> pectorals -> collarbone!)
    def mand_chest_fold(si: int, frac: float, a: float) -> float:
        center_k = math.exp(-(((a - math.pi * 0.5) / 0.18) ** 2)) * 0.012
        pec_l = math.exp(-(((a - math.pi * 0.35) / 0.15) ** 2)) * 0.012 * (1.0 if si == 2 else 0.25)
        pec_r = math.exp(-(((a - math.pi * 0.65) / 0.15) ** 2)) * 0.012 * (1.0 if si == 2 else 0.25)
        return center_k + pec_l + pec_r

    o_cuir = add_thick_draped_shell_e(
        zone_upper, "MandBeskarCuirass",
        [
            (0.0, pelv_e.y + 0.095, ws_cz, ws_rx + 0.014, ws_rz + 0.020),
            (0.0, s3_e.y + 0.015,   md_cz, md_rx + 0.020, md_rz + 0.028),
            (0.0, y_pec,            pc_cz, pc_rx + 0.024, pc_rz + 0.032),
            (0.0, y_clav,           cl_cz, min(cl_rx + 0.014, 0.165), cl_rz + 0.026),
        ],
        a_start=math.pi * 0.16, a_end=math.pi * 0.84, segs_u=32, thickness=0.015,
        mat=beskar_blue, fold_fn=mand_chest_fold, subsurf=0,
    )
    assign_uniform_weights(o_cuir, {"spine_03": 0.72, "spine_02": 0.28})

    # Iconic Tarnished-Bronze Mandalorian Hexagonal Sternum Diamond & Raised Pectoral Armor Plates at TRUE chest height!
    st_y = y_pec - 0.004
    st_z = pc_cz + pc_rz + 0.048
    o_diam = add_cyl_e(
        zone_upper, "MandSternumDiamond",
        (0.0, st_y, st_z - 0.006), (0.0, st_y, st_z + 0.011),
        0.028, 0.021, segs=6, mat=beskar_bronze,
    )
    assign_uniform_weights(o_diam, {"spine_03": 1.0})
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        o_pec = add_box_e(
            zone_upper, f"MandPecPlate_{tag}",
            (sgn * 0.076, st_y + 0.014, st_z - 0.010), (0.052, 0.044, 0.010),
            rot_e=(-0.08, sgn * 0.26, sgn * -0.05), mat=beskar_blue, bevel_w=0.004,
        )
        o_pbar = add_box_e(
            zone_upper, f"MandPecTrim_{tag}",
            (sgn * 0.076, st_y + 0.056, st_z - 0.014), (0.046, 0.007, 0.007),
            rot_e=(-0.08, sgn * 0.26, sgn * -0.05), mat=beskar_bronze, bevel_w=0.002,
        )
        assign_uniform_weights(o_pec, {"spine_03": 1.0})
        assign_uniform_weights(o_pbar, {"spine_03": 1.0})

    # Segmented Armored Abdominal Plates (between lower chestplate & utility belt!)
    o_ab = add_thick_draped_shell_e(
        zone_upper, "MandAbPlate",
        [
            (0.0, pelv_e.y + 0.095, ws_cz, ws_rx + 0.016, ws_rz + 0.024),
            (0.0, s3_e.y + 0.015,   md_cz, md_rx + 0.021, md_rz + 0.031),
        ],
        a_start=math.pi * 0.28, a_end=math.pi * 0.72, segs_u=20, thickness=0.012, mat=beskar_dark,
    )
    assign_uniform_weights(o_ab, {"spine_02": 0.60, "spine_01": 0.40})

    o_cod = add_curved_plate_e(
        zone_lower, "MandBeskarCodpiece",
        (0.0, pelv_e.y - 0.024, ws_cz + ws_rz - 0.016),
        rx=0.068, ry=0.090, rz=0.054, a_span=math.radians(88.0), y_span=math.radians(92.0),
        thickness=0.014, mat=beskar_blue, segs_u=12, segs_v=10,
    )
    assign_uniform_weights(o_cod, {"pelvis": 1.0})

    # Full-height Armored Backplate (waist -> shoulder blades -> collarbone!)
    o_back = add_thick_draped_shell_e(
        zone_upper, "MandBackplate",
        [
            (0.0, pelv_e.y + 0.095, ws_cz, ws_rx + 0.014, ws_rz + 0.020),
            (0.0, s3_e.y + 0.015,   md_cz, md_rx + 0.020, md_rz + 0.026),
            (0.0, y_pec,            pc_cz, pc_rx + 0.022, pc_rz + 0.028),
            (0.0, y_clav,           cl_cz, min(cl_rx + 0.014, 0.165), cl_rz + 0.024),
        ],
        a_start=-math.pi * 0.84, a_end=-math.pi * 0.16, segs_u=28, thickness=0.014, mat=beskar_dark,
    )
    assign_uniform_weights(o_back, {"spine_03": 0.72, "spine_02": 0.28})

    # === 4. RUGGED MANDALORIAN DUAL-NOZZLE THRUSTER JETPACK (HIGH ON SHOULDER BLADES, FLUSH!) ===
    jp_z = pc_cz - pc_rz - 0.064
    jp_y = y_pec - 0.025
    o_jpc = add_box_e(zone_upper, "MandJetpackCore", (0.0, jp_y, jp_z), (0.092, 0.148, 0.046), mat=beskar_blue, bevel_w=0.010)
    o_jpt = add_box_e(zone_upper, "MandJetpackTrim", (0.0, jp_y + 0.018, jp_z - 0.040), (0.064, 0.104, 0.014), mat=beskar_bronze, bevel_w=0.005)
    o_jpf = add_cyl_e(zone_upper, "MandJetpackRocket", (0.0, jp_y + 0.128, jp_z - 0.002), (0.0, jp_y + 0.235, jp_z - 0.002), 0.025, 0.010, segs=12, mat=beskar_bronze)
    for ob in (o_jpc, o_jpt, o_jpf):
        assign_uniform_weights(ob, {"spine_03": 0.84, "spine_02": 0.16})
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        tx = sgn * 0.104
        o_tk = add_cyl_e(zone_upper, f"MandJetTank_{tag}", (tx, jp_y - 0.125, jp_z), (tx, jp_y + 0.135, jp_z), 0.039, 0.037, segs=14, mat=beskar_dark)
        o_cap = add_cyl_e(zone_upper, f"MandJetCap_{tag}", (tx, jp_y + 0.132, jp_z), (tx, jp_y + 0.164, jp_z), 0.041, 0.025, segs=14, mat=beskar_bronze)
        o_noz = add_cyl_e(zone_upper, f"MandJetNozzle_{tag}", (tx, jp_y - 0.125, jp_z), (tx + sgn * 0.012, jp_y - 0.198, jp_z - 0.012), 0.022, 0.033, segs=14, mat=common["gunmetal"])
        for ob in (o_tk, o_cap, o_noz):
            assign_uniform_weights(ob, {"spine_03": 0.84, "spine_02": 0.16})

    # === 5. SWEEPING NEO-CRUSADER LAYERED SHOULDER PAULDRONS ===
    for sgn, tag, ua_e, el_e, b_ua, b_cl in (
        (1.0, "L", sh_l_e, el_l_e, "upperarm_l", "clavicle_l"),
        (-1.0, "R", sh_r_e, el_r_e, "upperarm_r", "clavicle_r"),
    ):
        pc = ua_e + Vector((sgn * 0.014, 0.006, 0.004))
        # Main sweeping hammered blue-steel Neo-Crusader pauldron bell cupping TOP & OUTER deltoid!
        o_pl = add_curved_plate_e(
            zone_upper, f"MandPauldronMain_{tag}",
            tuple(pc), rx=0.095, ry=0.115, rz=0.102,
            a_span=math.radians(128.0), y_span=math.radians(92.0),
            thickness=0.015, rot_e=(-math.radians(34.0), sgn * math.radians(88.0), 0.0),
            mat=beskar_blue, segs_u=14, segs_v=10,
        )
        # Tarnished-bronze upper shoulder ridge & Mythosaur crest trim band
        o_pt = add_curved_plate_e(
            zone_upper, f"MandPauldronTrim_{tag}",
            tuple(pc + Vector((0.0, 0.014, 0.0))), rx=0.098, ry=0.048, rz=0.105,
            a_span=math.radians(108.0), y_span=math.radians(36.0),
            thickness=0.012, rot_e=(-math.radians(46.0), sgn * math.radians(88.0), 0.0),
            mat=beskar_bronze, segs_u=12, segs_v=6,
        )
        for ob in (o_pl, o_pt):
            assign_uniform_weights(ob, {b_ua: 0.72, b_cl: 0.28})

    # === 6. SADDLE-LEATHER AMMO BANDOLIER, TACTICAL UTILITY BELT, POUCHES & THIGH HOLSTERS ===
    # Continuous flush diagonal ammo bandolier wrapping smoothly OVER left shoulder crest -> chest -> right hip -> back!
    bando_pts = [
        (+0.118, neck_e.y - 0.002, cl_cz + 0.006),
        (+0.104, y_clav + 0.008,   cl_cz + cl_rz + 0.046),
        (+0.072, y_pec + 0.002,    pc_cz + pc_rz + 0.056),
        (+0.004, s3_e.y + 0.024,   md_cz + md_rz + 0.048),
        (-0.092, pelv_e.y + 0.110, ws_cz + ws_rz + 0.036),
        (-0.186, pelv_e.y + 0.072, ws_cz + 0.016),
        (-0.145, pelv_e.y + 0.115, ws_cz - ws_rz - 0.034),
        (-0.035, s3_e.y + 0.025,   md_cz - md_rz - 0.040),
        (+0.088, y_pec + 0.012,    pc_cz - pc_rz - 0.044),
        (+0.108, y_clav + 0.008,   cl_cz - cl_rz - 0.042),
    ]
    o_bando = add_flat_strap_path_e(
        zone_upper, "MandAmmoBandolier", bando_pts,
        width=0.044, thickness=0.010, torso_center_e=(0.0, s3_e.y, md_cz), mat=bandolier_leather,
    )
    assign_uniform_weights(o_bando, {"spine_03": 0.55, "spine_02": 0.30, "spine_01": 0.15})
    # 5 Gleaming antique-brass blaster power cartridges strapped flush along chest bandolier
    for ci in range(5):
        t = (ci + 0.5) / 5.0
        cx_b = 0.088 * (1.0 - t) + (-0.082) * t
        cy_b = (y_pec + 0.005) * (1.0 - t) + (pelv_e.y + 0.115) * t
        cz_b = (pc_cz + pc_rz + 0.056) * (1.0 - t) + (ws_cz + ws_rz + 0.044) * t
        o_ct = add_cyl_e(
            zone_upper, f"MandBandoCell_{ci}",
            (cx_b - 0.010, cy_b - 0.012, cz_b), (cx_b + 0.010, cy_b + 0.012, cz_b),
            0.0075, 0.0075, segs=8, mat=beskar_bronze,
        )
        assign_uniform_weights(o_ct, {"spine_03": 0.55, "spine_02": 0.45})

    # Heavy Mandalorian Tactical Utility Belt + Beskar Buckle + 6 Pouches + Rear Thermal Detonator!
    y_belt = pelv_e.y + 0.068
    o_belt = add_sculpt_loft_y(
        zone_lower, "MandUtilityBelt",
        [
            (0.0, y_belt - 0.034, ws_cz, ws_rx + 0.020, ws_rz + 0.024, ws_rz + 0.024),
            (0.0, y_belt,         ws_cz, ws_rx + 0.024, ws_rz + 0.028, ws_rz + 0.028),
            (0.0, y_belt + 0.034, ws_cz, ws_rx + 0.020, ws_rz + 0.024, ws_rz + 0.024),
        ],
        segs=28, mat=bandolier_leather,
    )
    o_bkl = add_box_e(zone_lower, "MandBeltBuckle", (0.0, y_belt, ws_cz + ws_rz + 0.030), (0.042, 0.032, 0.012), mat=beskar_bronze, bevel_w=0.004)
    o_td = add_cyl_e(zone_lower, "MandThermalDet", (-0.062, y_belt, ws_zb - 0.036), (+0.062, y_belt, ws_zb - 0.036), 0.024, 0.024, segs=12, mat=common["chrome"])
    for ob in (o_belt, o_bkl, o_td):
        assign_uniform_weights(ob, {"pelvis": 0.72, "spine_01": 0.28})
    for a_deg in (-135, -90, -45, 45, 90, 135):
        ar = math.radians(a_deg)
        px = math.sin(ar) * (ws_rx + 0.032)
        pz = ws_cz + math.cos(ar) * (ws_rz + 0.034)
        o_p = add_box_e(zone_lower, f"MandBeltPouch_{a_deg}", (px, y_belt - 0.008, pz), (0.026, 0.036, 0.018), rot_e=(0.0, -ar, 0.0), mat=common["leather_dark"], bevel_w=0.004)
        assign_uniform_weights(o_p, {"pelvis": 0.78, "spine_01": 0.22})

    # === 7. MANDALORIAN GAUNTLET VAMBRACES, THIGH CUISSES, KNEE COPS & SHIN GREAVES ===
    for sgn, tag, el_e, wr_e, b_lo, b_ha in (
        (1.0, "L", el_l_e, wr_l_e, "lowerarm_l", "hand_l"),
        (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r", "hand_r"),
    ):
        # Tapered closed-manifold beskar forearm vambrace wrapping snugly over full flightsuit sleeves!
        o_vam = add_limb_armor_shell_e(
            zone_lower, f"MandGauntlet_{tag}", el_e, wr_e,
            [
                (0.16, 0.055, 0.055, 0.0),
                (0.56, 0.049, 0.049, 0.0),
                (0.88, 0.042, 0.042, 0.0),
            ],
            a_start=0.0, a_end=math.tau, segs_u=16, thickness=0.009, mat=beskar_blue,
        )
        assign_uniform_weights(o_vam, {b_lo: 0.90, b_ha: 0.10})
        # Dorsal wrist weapon housing (left: micro-missile launcher; right: twin flamethrower nozzles)
        mid_f = el_e.lerp(wr_e, 0.56)
        o_gw = add_box_e(zone_lower, f"MandGauntletPod_{tag}", tuple(mid_f + Vector((sgn * 0.036, 0.004, 0.018))), (0.016, 0.054, 0.018), rot_e=(0.0, 0.0, sgn * 0.42), mat=beskar_bronze, bevel_w=0.004)
        o_kn = add_box_e(zone_lower, f"MandKnuckleGuard_{tag}", tuple(wr_e.lerp(el_e, -0.14) + Vector((sgn * 0.020, 0.0, 0.012))), (0.018, 0.022, 0.014), mat=beskar_blue, bevel_w=0.003)
        assign_uniform_weights(o_gw, {b_lo: 1.0})
        assign_uniform_weights(o_kn, {b_ha: 1.0})

    for sgn, tag, th_e, kn_e, ft_e, b_th, b_sh in (
        (1.0, "L", th_l_e, kn_l_e, ft_l_e, "thigh_l", "calf_l"),
        (-1.0, "R", th_r_e, kn_r_e, ft_r_e, "thigh_r", "calf_r"),
    ):
        # Contoured armored beskar thigh cuisse wrapping front & OUTER thigh!
        # (`_limb_basis_e`: a=pi/2 is front, a=pi is +X_e outer-LEFT, a=0 is -X_e outer-RIGHT)
        o_th = add_limb_armor_shell_e(
            zone_lower, f"MandThighPlate_{tag}", th_e, kn_e,
            [
                (0.18, 0.105, 0.108, 0.012),
                (0.50, 0.098, 0.100, 0.014),
                (0.80, 0.086, 0.088, 0.012),
            ],
            a_start=math.pi * (0.22 if sgn > 0 else 0.04),
            a_end=math.pi * (0.96 if sgn > 0 else 0.78),
            segs_u=14, thickness=0.014, mat=beskar_blue,
        )
        assign_uniform_weights(o_th, {b_th: 1.0})
        # Low-slung leather drop-leg holster strapped to outer thigh
        hl_p = th_e.lerp(kn_e, 0.34) + Vector((sgn * 0.112, 0.0, 0.005))
        o_hol = add_box_e(zone_lower, f"MandThighHolster_{tag}", tuple(hl_p), (0.022, 0.072, 0.032), rot_e=(0.08, 0.0, sgn * -0.10), mat=bandolier_leather, bevel_w=0.005)
        assign_uniform_weights(o_hol, {b_th: 1.0})
        # Sculpted bronze-trimmed Mandalorian knee-pad cop + side dart emitters!
        o_knp = add_curved_plate_e(
            zone_lower, f"MandKneePad_{tag}",
            tuple(kn_e + Vector((0.0, 0.012, 0.014))), rx=0.076, ry=0.068, rz=0.078,
            a_span=math.radians(105.0), y_span=math.radians(78.0),
            thickness=0.014, mat=beskar_bronze, segs_u=12, segs_v=8,
        )
        assign_uniform_weights(o_knp, {b_sh: 0.60, b_th: 0.40})
        # Armored shin greave bolted cleanly over knee-high combat boot
        o_gr = add_limb_armor_shell_e(
            zone_lower, f"MandShinGreave_{tag}", kn_e, ft_e,
            [
                (0.14, 0.084, 0.088, 0.012),
                (0.50, 0.076, 0.080, 0.014),
                (0.84, 0.066, 0.072, 0.010),
            ],
            a_start=math.pi * 0.14, a_end=math.pi * 0.86,
            segs_u=14, thickness=0.013, mat=beskar_blue,
        )
        assign_uniform_weights(o_gr, {b_sh: 1.0})

    # === 8. GPU CYCLES 2-ZONE PBR BAKE (0% INVERTED UVS, BLOOM-SAFE, MATTE CLOTH vs FORGED BESKAR!) ===
    hero_up = bake_zone_uv_positive_bloom_safe("mand_HelmetAndCuirass", zone_upper, zone_lower, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.48)
    hero_lo = bake_zone_uv_positive_bloom_safe("mand_UndersuitAndLimbs", zone_lower, [hero_up] if hero_up else [], res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.48)
    export_meshes = [m for m in (hero_up, hero_lo) if m is not None]

    # === 9. TRANSFORM TO EXACT KOTOR II ODYSSEY SPACE (+Y FWD, +Z UP, Z=0..1.82m) & RIG ===
    joints_k2 = transform_to_odyssey_k2_and_ground(export_meshes, joints_b, target_height=1.820)
    for m_obj in export_meshes:
        remap_vertex_groups_to_k2(m_obj, fallback_bone="torsoUpr_g")

    arm_obj = build_k2_humanoid_armature("N_Mandalorian", joints_k2)
    add_shoulder_plate_bones(arm_obj, joints_k2)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    export_rigged_armor_glb(arm_obj, export_meshes, out_glb, includes_head=True)
    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    print(f"[build_mandalorian_armor] DONE: {out_glb.name} ({kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones) in {time.time() - t_start:.1f}s")


# ==============================================================================
# 2. ONDERON ROYAL MILITARY ARMOR (`pr_onderon_soldier.glb`, `includes_head=false`)
# ==============================================================================

def build_onderon_soldier(out_glb: Path, res: int = 1024) -> None:
    t_start = time.time()
    print(f"[build_onderon_soldier] Building 3951 BBY Iziz Royal Military Armor -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # Authentic 3951 BBY Onderon Royal Military Palette:
    # Antique bronze-gold + deep navy-teal enameled steel + matte navy-teal wool tunic + bone-cream Iziz sash
    ond_bronze_gold = make_forged_metal_mat(
        "Ond_AntiqueBronzeGold",
        (0.64, 0.49, 0.24), (0.45, 0.33, 0.14),
        rough=0.33, rough_var=0.06, metal=0.90, grain_scale=34.0, bump_str=0.16,
        crevice_dark=0.40, crev_rgb=(0.14, 0.10, 0.04), hammered=False,
    )
    ond_navy_steel = make_forged_metal_mat(
        "Ond_NavyTealSteel",
        (0.11, 0.24, 0.30), (0.17, 0.34, 0.42),
        rough=0.35, rough_var=0.06, metal=0.84, grain_scale=36.0, bump_str=0.18,
        crevice_dark=0.44, crev_rgb=(0.03, 0.07, 0.10), hammered=False,
    )
    ond_tunic_wool = make_v2_pbr_mat(
        "Ond_RoyalNavyWool",
        (0.10, 0.19, 0.24), (0.07, 0.14, 0.18),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.34,
        crev_rgb=(0.03, 0.055, 0.07), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.78,
    )
    ond_trouser_wool = make_v2_pbr_mat(
        "Ond_DarkSlateTrouser",
        (0.12, 0.14, 0.17), (0.085, 0.10, 0.13),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.32,
        crev_rgb=(0.035, 0.04, 0.05), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.76,
    )
    ond_sash_cream = make_v2_pbr_mat(
        "Ond_IzizCreamSash",
        (0.58, 0.54, 0.46), (0.44, 0.40, 0.33),
        rough=0.93, rough_var=0.04, metal=0.0, grain_scale=46.0, bump_str=0.36,
        crev_rgb=(0.16, 0.14, 0.11), pattern="cloth",
    )
    ond_oxblood_leather = make_v2_pbr_mat(
        "Ond_OxbloodLeather",
        (0.28, 0.13, 0.10), (0.19, 0.085, 0.065),
        rough=0.78, rough_var=0.06, metal=0.0, grain_scale=30.0, bump_str=0.30,
        crev_rgb=(0.06, 0.028, 0.02), pattern="leather",
    )
    ond_boot_leather = make_v2_pbr_mat(
        "Ond_MilitaryBoot",
        (0.15, 0.11, 0.095), (0.10, 0.075, 0.065),
        rough=0.70, rough_var=0.06, metal=0.02, grain_scale=32.0, bump_str=0.26,
        crev_rgb=(0.035, 0.025, 0.02), pattern="leather",
    )
    ond_neck_rib = make_v2_pbr_mat(
        "Ond_NeckBallisticPlug",
        (0.08, 0.10, 0.12), (0.05, 0.065, 0.08),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=48.0, bump_str=0.30,
        crev_rgb=(0.02, 0.025, 0.03), pattern="cloth",
    )

    # === 1. CC0 MPFB2 ATHLETIC SOLDIER BASE + MILITARY TUNIC + KNEE BOOTS ===
    human, rig, _ = create_mpfb_actor(
        gender=1.0, age=0.40, muscle=0.58, weight=0.47, height=0.64,
        add_eyes=False,
    )
    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit01",
        override_mat=ond_tunic_wool, solidify_t=0.0035,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "rehmanpolanski_viking_boots",
        override_mat=ond_boot_leather, solidify_t=0.004,
    )

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    neck_e = bone_pos_e(rig, "neck_01")
    pelv_e = bone_pos_e(rig, "pelvis")
    s1_e = bone_pos_e(rig, "spine_01")
    s2_e = bone_pos_e(rig, "spine_02")
    s3_e = bone_pos_e(rig, "spine_03")
    sh_l_e = bone_pos_e(rig, "upperarm_l")
    sh_r_e = bone_pos_e(rig, "upperarm_r")
    el_l_e = bone_pos_e(rig, "lowerarm_l")
    el_r_e = bone_pos_e(rig, "lowerarm_r")
    wr_l_e = bone_pos_e(rig, "hand_l")
    wr_r_e = bone_pos_e(rig, "hand_r")
    th_l_e = bone_pos_e(rig, "thigh_l")
    th_r_e = bone_pos_e(rig, "thigh_r")
    kn_l_e = bone_pos_e(rig, "calf_l")
    kn_r_e = bone_pos_e(rig, "calf_r")
    ft_l_e = bone_pos_e(rig, "foot_l")
    ft_r_e = bone_pos_e(rig, "foot_r")

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for g in (suit, boots):
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # Keep ONLY anatomical 5-fingered gloved hands from `human` (attached vanilla head on `headhook`!)
    human.data.materials.clear()
    human.data.materials.append(ond_boot_leather)
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_v = [
        v for v in bm_h.verts
        if (b2e(v.co) - wr_l_e).length >= 0.165 and (b2e(v.co) - wr_r_e).length >= 0.165
    ]
    if del_v:
        bmesh.ops.delete(bm_h, geom=del_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()

    # Tailor `suit`: navy-teal royal tunic above waist, charcoal-navy combat trousers below waist,
    # tucked cleanly inward beneath sculpted royal cuirass & backplate so ZERO cloth pokes through!
    suit.data.materials.clear()
    suit.data.materials.append(ond_tunic_wool)
    suit.data.materials.append(ond_trouser_wool)
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    sh_in_x = min(abs(sh_l_e.x), abs(sh_r_e.x)) - 0.018
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    del_sv = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y - 0.06]
    if del_sv:
        bmesh.ops.delete(bm_s, geom=del_sv, context="VERTS")
    for v in bm_s.verts:
        pe = b2e(v.co)
        if pelv_e.y + 0.05 < pe.y < neck_e.y - 0.015 and abs(pe.x) < sh_in_x:
            wx = max(0.0, min(1.0, (sh_in_x - abs(pe.x)) / 0.045))
            wy = max(0.0, min(1.0, min((pe.y - (pelv_e.y + 0.05)) / 0.05, ((neck_e.y - 0.015) - pe.y) / 0.04)))
            k = 1.0 - 0.14 * wx * wy
            v.co = e2b(pe.x * k, pe.y, pe.z * k)
    for f in bm_s.faces:
        c = b2e(f.calc_center_median())
        f.material_index = 1 if (c.y < pelv_e.y + 0.02) else 0
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    # Measure posed torso envelope across waist, lower ribs, TRUE upper pectorals (`y_pec`), & collarbone (`y_clav`)!
    y_pec = s3_e.y * 0.48 + neck_e.y * 0.52
    y_clav = neck_e.y - 0.036
    ws_rx, ws_zf, ws_zb, ws_cz = measure_torso_envelope_e(suit, pelv_e.y + 0.06)
    md_rx, md_zf, md_zb, md_cz = measure_torso_envelope_e(suit, s3_e.y + 0.01)
    pc_rx, pc_zf, pc_zb, pc_cz = measure_torso_envelope_e(suit, y_pec)
    cl_rx, cl_zf, cl_zb, cl_cz = measure_torso_envelope_e(suit, y_clav, y_band=0.04, x_lim=0.18)
    ws_rz = 0.5 * (ws_zf - ws_zb)
    md_rz = 0.5 * (md_zf - md_zb)
    pc_rz = 0.5 * (pc_zf - pc_zb)
    cl_rz = 0.5 * (cl_zf - cl_zb)
    ch_rx, ch_zf, ch_zb, ch_cz, ch_rz = pc_rx, pc_zf, pc_zb, pc_cz, pc_rz

    zone_armor: list[bpy.types.Object] = []
    zone_tunic: list[bpy.types.Object] = [suit, boots, human]

    # === 2. ZERO-GAP STANDING ROYAL GORGET COLLAR + SEALED BALLISTIC NECK PLUG ===
    # Attached vanilla `N_OndSoldierH` & human heads sit at `headhook Z = 1.530` with neck bottom Z = 1.499!
    # Inner dark ribbed neck sleeve rises cleanly up to `neck_e.y - 0.006` (capped smoothly INSIDE head socket!)
    o_nplug = add_sculpt_loft_y(
        zone_tunic, "OndInnerNeckPlug",
        [
            (0.0, neck_e.y - 0.065, neck_e.z - 0.004, 0.088, 0.084, 0.086),
            (0.0, neck_e.y - 0.025, neck_e.z - 0.004, 0.062, 0.062, 0.064),
            (0.0, neck_e.y - 0.004, neck_e.z - 0.004, 0.056, 0.056, 0.058),
        ],
        segs=20, mat=ond_neck_rib,
    )
    assign_uniform_weights(o_nplug, {"spine_03": 0.85, "neck_01": 0.15})

    # Sculpted standing navy-teal & antique-bronze Royal Gorget Collar:
    # Dips gently in front (clearing chin/helmet jaw!) and rises protectively behind nape!
    o_col_back = add_thick_draped_shell_e(
        zone_armor, "OndRoyalCollarBack",
        [
            (0.0, neck_e.y - 0.042, neck_e.z - 0.006, 0.114, 0.112),
            (0.0, neck_e.y + 0.002, neck_e.z - 0.006, 0.102, 0.100),
            (0.0, neck_e.y + 0.036, neck_e.z - 0.008, 0.104, 0.102),
        ],
        a_start=-math.pi * 1.18, a_end=math.pi * 0.18, segs_u=24, thickness=0.011, mat=ond_navy_steel,
    )
    o_col_trim = add_thick_draped_shell_e(
        zone_armor, "OndRoyalCollarGoldRim",
        [
            (0.0, neck_e.y + 0.030, neck_e.z - 0.008, 0.106, 0.104),
            (0.0, neck_e.y + 0.040, neck_e.z - 0.008, 0.107, 0.105),
        ],
        a_start=-math.pi * 1.18, a_end=math.pi * 0.18, segs_u=24, thickness=0.008, mat=ond_bronze_gold,
    )
    # Lower front antique-bronze gorget rim dipping cleanly below chin (`neck_e.y - 0.020`)
    o_col_front = add_thick_draped_shell_e(
        zone_armor, "OndRoyalGorgetFront",
        [
            (0.0, neck_e.y - 0.056, neck_e.z + 0.004, 0.128, 0.120),
            (0.0, neck_e.y - 0.018, neck_e.z + 0.002, 0.098, 0.096),
        ],
        a_start=math.pi * 0.16, a_end=math.pi * 0.84, segs_u=20, thickness=0.011, mat=ond_bronze_gold,
    )
    for ob in (o_col_back, o_col_trim, o_col_front):
        assign_uniform_weights(ob, {"spine_03": 0.90, "neck_01": 0.10})

    # === 3. FULL-HEIGHT SCULPTED ANTIQUE BRONZE-GOLD & DEEP NAVY-TEAL ROYAL BREASTPLATE + IZIZ CREST ===
    def ond_cuirass_fold(si: int, frac: float, a: float) -> float:
        keel = math.exp(-(((a - math.pi * 0.5) / 0.16) ** 2)) * 0.014
        return keel

    # Full-height athletic V-taper royal cuirass (waist -> ribs -> sculpted pectorals -> collarbone gorget!)
    o_bp = add_thick_draped_shell_e(
        zone_armor, "OndRoyalBreastplate",
        [
            (0.0, pelv_e.y + 0.095, ws_cz, ws_rx + 0.014, ws_rz + 0.020),
            (0.0, s3_e.y + 0.015,   md_cz, md_rx + 0.020, md_rz + 0.027),
            (0.0, y_pec,            pc_cz, pc_rx + 0.024, pc_rz + 0.032),
            (0.0, y_clav,           cl_cz, min(cl_rx + 0.014, 0.165), cl_rz + 0.026),
        ],
        a_start=math.pi * 0.16, a_end=math.pi * 0.84, segs_u=32, thickness=0.014,
        mat=ond_navy_steel, fold_fn=ond_cuirass_fold, subsurf=0,
    )
    # Raised antique bronze-gold perimeter filigree trim bands framing the royal breastplate cleanly!
    o_bp_top = add_thick_draped_shell_e(
        zone_armor, "OndBreastplateTopTrim",
        [
            (0.0, y_clav - 0.018, cl_cz, min(cl_rx + 0.018, 0.168), cl_rz + 0.030),
            (0.0, y_clav + 0.004, cl_cz, min(cl_rx + 0.016, 0.166), cl_rz + 0.028),
        ],
        a_start=math.pi * 0.19, a_end=math.pi * 0.81, segs_u=26, thickness=0.009, mat=ond_bronze_gold,
    )
    o_bp_bot = add_thick_draped_shell_e(
        zone_armor, "OndBreastplateBotTrim",
        [
            (0.0, pelv_e.y + 0.092, ws_cz, ws_rx + 0.017, ws_rz + 0.023),
            (0.0, pelv_e.y + 0.112, ws_cz, ws_rx + 0.019, ws_rz + 0.025),
        ],
        a_start=math.pi * 0.20, a_end=math.pi * 0.80, segs_u=26, thickness=0.008, mat=ond_bronze_gold,
    )
    # Matching full-height sculpted royal backplate with antique-gold spine rib (zero cloth bleed!)
    o_bkp = add_thick_draped_shell_e(
        zone_armor, "OndRoyalBackplate",
        [
            (0.0, pelv_e.y + 0.095, ws_cz, ws_rx + 0.014, ws_rz + 0.020),
            (0.0, s3_e.y + 0.015,   md_cz, md_rx + 0.020, md_rz + 0.026),
            (0.0, y_pec,            pc_cz, pc_rx + 0.022, pc_rz + 0.028),
            (0.0, y_clav,           cl_cz, min(cl_rx + 0.014, 0.165), cl_rz + 0.024),
        ],
        a_start=-math.pi * 0.84, a_end=-math.pi * 0.16, segs_u=28, thickness=0.014, mat=ond_navy_steel, subsurf=0,
    )
    o_bkp_top = add_thick_draped_shell_e(
        zone_armor, "OndBackplateTopTrim",
        [
            (0.0, y_clav - 0.018, cl_cz, min(cl_rx + 0.016, 0.166), cl_rz + 0.028),
            (0.0, y_clav + 0.004, cl_cz, min(cl_rx + 0.015, 0.165), cl_rz + 0.026),
        ],
        a_start=-math.pi * 0.80, a_end=-math.pi * 0.20, segs_u=24, thickness=0.009, mat=ond_bronze_gold,
    )
    o_spine = add_box_e(zone_armor, "OndBackSpineRib", (0.0, y_pec - 0.045, pc_cz - pc_rz - 0.036), (0.020, 0.155, 0.012), mat=ond_bronze_gold, bevel_w=0.004)
    for ob in (o_bp, o_bp_top, o_bp_bot, o_bkp, o_bkp_top, o_spine):
        assign_uniform_weights(ob, {"spine_03": 0.72, "spine_02": 0.28})

    # Embossed Iziz Beast-Rider Winged Sun-Crest Filigree Emblem proudly centered on UPPER PECTORALS!
    cr_y = y_pec + 0.006
    cr_z = pc_cz + pc_rz + 0.052
    o_cr0 = add_cyl_e(zone_armor, "OndCrestSun", (0.0, cr_y, cr_z - 0.006), (0.0, cr_y, cr_z + 0.010), 0.028, 0.021, segs=12, mat=ond_bronze_gold)
    o_cr1 = add_box_e(zone_armor, "OndCrestKeel", (0.0, cr_y - 0.075, cr_z - 0.004), (0.012, 0.075, 0.008), mat=ond_bronze_gold, bevel_w=0.003)
    assign_uniform_weights(o_cr0, {"spine_03": 1.0})
    assign_uniform_weights(o_cr1, {"spine_03": 0.75, "spine_02": 0.25})
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        for wi, (dy, reach, thick) in enumerate([(0.018, 0.100, 0.0075), (-0.002, 0.084, 0.0065), (-0.022, 0.064, 0.0055)]):
            w_pts = [
                (sgn * 0.018, cr_y + dy * 0.5, cr_z + 0.002),
                (sgn * (reach * 0.55), cr_y + dy + 0.010, cr_z - 0.008),
                (sgn * reach, cr_y + dy + 0.018, cr_z - 0.026),
            ]
            o_wg = add_tube_path_e(zone_armor, f"OndCrestWing_{tag}_{wi}", w_pts, thick, segs=8, mat=ond_bronze_gold)
            assign_uniform_weights(o_wg, {"spine_03": 1.0})

    # === 4. DUAL-LAME LAYERED ROYAL PAULDRONS ===
    for sgn, tag, ua_e, b_ua, b_cl in (
        (1.0, "L", sh_l_e, "upperarm_l", "clavicle_l"),
        (-1.0, "R", sh_r_e, "upperarm_r", "clavicle_r"),
    ):
        pc = ua_e + Vector((sgn * 0.014, 0.008, 0.004))
        # Upper antique bronze-gold royal pauldron cap cupping TOP & OUTER deltoid!
        o_pu = add_curved_plate_e(
            zone_armor, f"OndPauldronUpper_{tag}",
            tuple(pc + Vector((0.0, 0.014, 0.0))), rx=0.092, ry=0.086, rz=0.096,
            a_span=math.radians(124.0), y_span=math.radians(68.0),
            thickness=0.013, rot_e=(-math.radians(40.0), sgn * math.radians(88.0), 0.0),
            mat=ond_bronze_gold, segs_u=14, segs_v=8,
        )
        # Lower overlapping navy-teal steel pauldron lame
        o_pl = add_curved_plate_e(
            zone_armor, f"OndPauldronLower_{tag}",
            tuple(pc + Vector((sgn * 0.010, -0.022, 0.0))), rx=0.086, ry=0.072, rz=0.090,
            a_span=math.radians(118.0), y_span=math.radians(56.0),
            thickness=0.011, rot_e=(-math.radians(16.0), sgn * math.radians(86.0), 0.0),
            mat=ond_navy_steel, segs_u=12, segs_v=6,
        )
        for ob in (o_pu, o_pl):
            assign_uniform_weights(ob, {b_ua: 0.70, b_cl: 0.30})

    # === 5. CONTINUOUS FLUSH OXBLOOD LEATHER SAM BROWNE CROSS-STRAP, ROYAL BELT & POUCHES ===
    # Smooth 10-knot Catmull-Rom loop wrapping 100% continuously OVER top of right shoulder front <-> back!
    strap_pts = [
        (-0.116, neck_e.y - 0.002, cl_cz + 0.006),
        (-0.102, y_clav + 0.008,   cl_cz + cl_rz + 0.046),
        (-0.078, y_pec + 0.006,    pc_cz + pc_rz + 0.052),
        (-0.005, s3_e.y + 0.024,   md_cz + md_rz + 0.046),
        (+0.090, pelv_e.y + 0.110, ws_cz + ws_rz + 0.036),
        (+0.186, pelv_e.y + 0.072, ws_cz + 0.014),
        (+0.144, pelv_e.y + 0.115, ws_cz - ws_rz - 0.034),
        (+0.035, s3_e.y + 0.024,   md_cz - md_rz - 0.040),
        (-0.082, y_pec + 0.012,    pc_cz - pc_rz - 0.044),
        (-0.104, y_clav + 0.008,   cl_cz - cl_rz - 0.042),
    ]
    o_strap = add_flat_strap_path_e(
        zone_tunic, "OndSamBrowneStrap", strap_pts,
        width=0.034, thickness=0.009, torso_center_e=(0.0, s3_e.y, md_cz), mat=ond_oxblood_leather,
    )
    o_brooch = add_ellipsoid_e(
        zone_armor, "OndStrapBrooch",
        (-0.088, y_pec + 0.016, pc_cz + pc_rz + 0.054),
        (0.022, 0.022, 0.009), mat=ond_bronze_gold, u_segs=12, v_segs=8,
    )
    assign_uniform_weights(o_brooch, {"spine_03": 0.75, "clavicle_r": 0.25})
    assign_uniform_weights(o_strap, {"spine_03": 0.50, "spine_02": 0.35, "spine_01": 0.15})

    y_belt = pelv_e.y + 0.066
    o_belt = add_sculpt_loft_y(
        zone_tunic, "OndRoyalBelt",
        [
            (0.0, y_belt - 0.032, ws_cz, ws_rx + 0.018, ws_rz + 0.022, ws_rz + 0.022),
            (0.0, y_belt,         ws_cz, ws_rx + 0.022, ws_rz + 0.026, ws_rz + 0.026),
            (0.0, y_belt + 0.032, ws_cz, ws_rx + 0.018, ws_rz + 0.022, ws_rz + 0.022),
        ],
        segs=28, mat=ond_oxblood_leather,
    )
    o_bkl = add_box_e(zone_armor, "OndBeltBuckle", (0.0, y_belt, ws_cz + ws_rz + 0.028), (0.040, 0.032, 0.011), mat=ond_bronze_gold, bevel_w=0.004)
    for ob in (o_belt, o_bkl):
        assign_uniform_weights(ob, {"pelvis": 0.70, "spine_01": 0.30})
    # Signature bone-cream canvas & leather field pouches on hips (echoing vanilla `N_OndSoldM1`!)
    for a_deg, pw, ph, pmat in [(-108, 0.032, 0.056, ond_sash_cream), (-52, 0.026, 0.042, ond_oxblood_leather), (52, 0.026, 0.042, ond_oxblood_leather), (108, 0.032, 0.056, ond_sash_cream)]:
        ar = math.radians(a_deg)
        px = math.sin(ar) * (ws_rx + 0.030)
        pz = ws_cz + math.cos(ar) * (ws_rz + 0.032)
        o_p = add_box_e(zone_tunic, f"OndFieldPouch_{a_deg}", (px, y_belt - 0.022, pz), (pw, ph, 0.020), rot_e=(0.0, -ar, 0.0), mat=pmat, bevel_w=0.005)
        o_cl = add_box_e(zone_armor, f"OndPouchClasp_{a_deg}", (px * 1.07, y_belt - 0.012, pz * 1.06), (0.010, 0.012, 0.006), rot_e=(0.0, -ar, 0.0), mat=ond_bronze_gold, bevel_w=0.002)
        assign_uniform_weights(o_p, {"pelvis": 0.78, "spine_01": 0.22})
        assign_uniform_weights(o_cl, {"pelvis": 0.78, "spine_01": 0.22})

    # === 6. ROYAL FOREARM VAMBRACES, LAYERED THIGH TASSETS & ANTIQUE-BRONZE SHIN GREAVES ===
    for sgn, tag, el_e, wr_e, b_lo, b_ha in (
        (1.0, "L", el_l_e, wr_l_e, "lowerarm_l", "hand_l"),
        (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r", "hand_r"),
    ):
        o_vam = add_limb_armor_shell_e(
            zone_armor, f"OndVambrace_{tag}", el_e, wr_e,
            [
                (0.18, 0.053, 0.053, 0.0),
                (0.58, 0.047, 0.047, 0.0),
                (0.90, 0.041, 0.041, 0.0),
            ],
            a_start=0.0, a_end=math.tau, segs_u=16, thickness=0.008, mat=ond_navy_steel,
        )
        o_vcuf = add_limb_armor_shell_e(
            zone_armor, f"OndVambraceGoldCuff_{tag}", el_e, wr_e,
            [(0.78, 0.046, 0.046, 0.0), (0.91, 0.043, 0.043, 0.0)],
            a_start=0.0, a_end=math.tau, segs_u=16, thickness=0.007, mat=ond_bronze_gold,
        )
        assign_uniform_weights(o_vam, {b_lo: 0.90, b_ha: 0.10})
        assign_uniform_weights(o_vcuf, {b_lo: 0.85, b_ha: 0.15})

    for sgn, tag, th_e, kn_e, ft_e, b_th, b_sh in (
        (1.0, "L", th_l_e, kn_l_e, ft_l_e, "thigh_l", "calf_l"),
        (-1.0, "R", th_r_e, kn_r_e, ft_r_e, "thigh_r", "calf_r"),
    ):
        # Layered articulated royal thigh tasset plates wrapping front & OUTER thigh!
        o_tas = add_limb_armor_shell_e(
            zone_armor, f"OndThighTasset_{tag}", th_e, kn_e,
            [
                (0.06, 0.112, 0.112, 0.014),
                (0.32, 0.106, 0.106, 0.014),
                (0.56, 0.096, 0.098, 0.012),
            ],
            a_start=math.pi * (0.22 if sgn > 0 else 0.04),
            a_end=math.pi * (0.96 if sgn > 0 else 0.78),
            segs_u=14, thickness=0.012, mat=ond_navy_steel,
        )
        o_ttrim = add_limb_armor_shell_e(
            zone_armor, f"OndTassetGoldTrim_{tag}", th_e, kn_e,
            [(0.50, 0.099, 0.101, 0.014), (0.58, 0.097, 0.099, 0.014)],
            a_start=math.pi * (0.22 if sgn > 0 else 0.04),
            a_end=math.pi * (0.96 if sgn > 0 else 0.78),
            segs_u=14, thickness=0.010, mat=ond_bronze_gold,
        )
        assign_uniform_weights(o_tas, {b_th: 0.78, "pelvis": 0.22})
        assign_uniform_weights(o_ttrim, {b_th: 0.85, "pelvis": 0.15})

        # Sculpted antique-bronze knee boss + sweeping navy-teal & gold-trimmed royal shin greaves!
        o_knp = add_curved_plate_e(
            zone_armor, f"OndKneeBoss_{tag}",
            tuple(kn_e + Vector((0.0, 0.014, 0.014))), rx=0.074, ry=0.066, rz=0.076,
            a_span=math.radians(100.0), y_span=math.radians(74.0),
            thickness=0.013, mat=ond_bronze_gold, segs_u=12, segs_v=8,
        )
        assign_uniform_weights(o_knp, {b_sh: 0.62, b_th: 0.38})

        o_gr = add_limb_armor_shell_e(
            zone_armor, f"OndShinGreave_{tag}", kn_e, ft_e,
            [
                (0.14, 0.084, 0.088, 0.012),
                (0.50, 0.076, 0.080, 0.014),
                (0.84, 0.066, 0.072, 0.010),
            ],
            a_start=math.pi * 0.14, a_end=math.pi * 0.86,
            segs_u=14, thickness=0.013, mat=ond_navy_steel,
        )
        o_gtrim = add_limb_armor_shell_e(
            zone_armor, f"OndGreaveGoldRim_{tag}", kn_e, ft_e,
            [(0.12, 0.087, 0.091, 0.014), (0.20, 0.085, 0.089, 0.014)],
            a_start=math.pi * 0.14, a_end=math.pi * 0.86,
            segs_u=14, thickness=0.009, mat=ond_bronze_gold,
        )
        assign_uniform_weights(o_gr, {b_sh: 1.0})
        assign_uniform_weights(o_gtrim, {b_sh: 1.0})

    # === 7. GPU CYCLES 2-ZONE PBR BAKE (0% INVERTED UVS, BLOOM-SAFE, MATTE WOOL vs ANTIQUE BRONZE!) ===
    hero_ar = bake_zone_uv_positive_bloom_safe("ond_sold_RoyalArmor", zone_armor, zone_tunic, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.48)
    hero_tu = bake_zone_uv_positive_bloom_safe("ond_sold_TunicAndBoots", zone_tunic, [hero_ar] if hero_ar else [], res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.48)
    export_meshes = [m for m in (hero_ar, hero_tu) if m is not None]

    # === 8. TRANSFORM TO EXACT KOTOR II `N_OndSoldM1` `headhook Z = 1.5297` & GROUND BOOTS AT Z = 0.000! ===
    joints_k2 = transform_to_odyssey_k2_by_neck_z(export_meshes, joints_b, target_neck_z=1.5297)
    for m_obj in export_meshes:
        remap_vertex_groups_to_k2(m_obj, fallback_bone="torsoUpr_g")

    arm_obj = build_k2_humanoid_armature("N_OndSoldM1", joints_k2)
    align_headhook_exact(arm_obj, Vector((0.0, 0.0101, 1.5297)))
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    export_rigged_armor_glb(arm_obj, export_meshes, out_glb, includes_head=False)
    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    print(f"[build_onderon_soldier] DONE: {out_glb.name} ({kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones, headhook=(0,+0.010,+1.530)) in {time.time() - t_start:.1f}s")


# ==============================================================================
# MAIN DRIVER
# ==============================================================================

def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Round-8 Mandalorian & Onderon Royal Soldier 3D Rigged PBR Armors.")
    ap.add_argument("--only", choices=("all", "mandalorian", "onderon"), default="all")
    ap.add_argument("--res", type=int, default=1024)
    args = ap.parse_args(argv)

    models_dir = _REPO_ROOT / "pack" / "models"
    if args.only in ("all", "mandalorian"):
        build_mandalorian_armor(models_dir / "pr_mandalorian_armor.glb", res=args.res)
    if args.only in ("all", "onderon"):
        build_onderon_soldier(models_dir / "pr_onderon_soldier.glb", res=args.res)


if __name__ == "__main__":
    main()
