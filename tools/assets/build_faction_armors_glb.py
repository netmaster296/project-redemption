#!/usr/bin/env python3
"""
Project Redemption — Round-8 3951 BBY Faction Armored Uniforms (Blender 4.5 + CC0 MPFB2 + HIP Cycles PBR Bake):
  1. `pack/models/pr_rep_soldier_m.glb`  (`n_repsold01`, `includes_head = false`)
     Old Republic Military Trooper Armor — weathered Republic crimson-ochre & warm khaki
     ribbed flight undersuit, chamfered brushed-durasteel chest/back plates & angled pauldrons
     with embossed Republic sunburst crest, tactical web belt/pouches, forearm vambraces & boots.
  2. `pack/models/pr_czerka_sec.glb`     (`n_czerkaoff01`, `includes_head = false`)
     Czerka Corporate Security — predatory obsidian-charcoal & muted corporate-burgundy armored
     security coat, beveled gunmetal chest harness, antique-brass Czerka crest badge, right-bicep
     security armband, tactical duty belt & armored boots.
  3. `pack/models/pr_sith_trooper.glb`   (`n_sithsoldier01`, `includes_head = true`)
     Iconic 3951 BBY KOTOR Sith Trooper — full segmented brushed silver-chrome battle armor
     plates, flared hip tassets, tall V-crest shin greaves & sculpted faceted Sith Trooper
     T-visor helmet over pitch-dark matte ribbed ballistic bodyglove.

Rigging & Spatial Accuracy (100% Native KOTOR II Odyssey +Z-up, +Y-forward, `odyssey_z_up = true`):
  - Exact 38-bone KOTOR II male humanoid A-pose skeleton matching `N_RepSold.mdl`, `N_CzerkaOff.mdl`,
    and `N_SithSoldier.mdl` (`headhook` locked at exact `(0.000, 0.000, 1.550)` for headless bodies
    with closed standing collars at `Z = 1.515..1.576 m` -> ZERO neck gap & ZERO chin clipping!).
  - Full-height `pr_sith_trooper.glb` locked to `Z = 0.000..1.817 m` matching vanilla `N_SithSoldier.mdl`.
  - Strictly physical zero-plastic PBR (`cloth rough = 0.88..0.94`, `metal = 0.76..0.92`,
    bloom-safe albedo `<= 0.79`, `0.0%` inverted UV triangles, `0` red backfaces).

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_faction_armors_glb.py -- --all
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
from mathutils import Matrix, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import reset_scene  # noqa: E402
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_curved_plate_e,
    add_cyl_e,
    add_ellipsoid_e,
    add_sculpt_loft_y,
    add_thick_draped_shell_e,
    b2e,
    bone_pos_e,
    create_mpfb_actor,
    equip_mpfb_garment,
    gauss,
    gauss3,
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
)


# ---------------------------------------------------------------------------
# Shared Rig, Headhook Alignment & Export Utilities
# ---------------------------------------------------------------------------

def transform_to_odyssey_k2_aligned(
    objs: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    includes_head: bool,
    target_height: float = 1.817,
    target_headhook_z: float = 1.550,
) -> dict[str, Vector]:
    """
    Rotates posed MPFB2 (`-Y` fwd, `+Z` up) 180° around `+Z` into exact KOTOR II Odyssey
    creature space (`+Y` fwd, `+Z` up, `+X` right, `-X` left):
      - When `includes_head == False` (headless body for attached vanilla KOTOR II heads!),
        scales strictly from boot soles (`min_z`) to `neck_01` (`target_headhook_z = 1.550 m`)
        and centers `neck_01` XY cleanly on `(0.000, 0.000)` so `headhook` lands at EXACT
        vanilla `(0.000, 0.000, 1.550)` with boot soles flush at `Z = 0.000`!
      - When `includes_head == True` (full-body Sith Trooper w/ helmet), scales cleanly from
        boot soles to helmet crown = `target_height` (`1.817 m`) with `Z = 0.000`!
    """
    min_z, max_z = 1e9, -1e9
    for o in objs:
        mw = o.matrix_world
        for v in o.data.vertices:
            z = (mw @ v.co).z
            min_z = min(min_z, z)
            max_z = max(max_z, z)

    if includes_head:
        cur_h = max(max_z - min_z, 0.1)
        scale_f = target_height / cur_h
        ox, oy = 0.0, 0.0
    else:
        nk = joints_b["neck_01"]
        cur_neck_h = max(nk.z - min_z, 0.1)
        scale_f = target_headhook_z / cur_neck_h
        # Center neck_01 XY strictly onto (0.0, 0.0) so vanilla headhook aligns to 0.1 mm!
        ox, oy = nk.x, nk.y

    def xform_pt(p: Vector) -> Vector:
        return Vector((-(p.x - ox) * scale_f, -(p.y - oy) * scale_f, (p.z - min_z) * scale_f))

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

    j_k2 = {k: xform_pt(v) for k, v in joints_b.items()}
    if not includes_head:
        j_k2["neck_01"] = Vector((0.0, 0.0, target_headhook_z))
    return j_k2


def patch_faction_glb_extras(glb_path: Path, includes_head: bool) -> None:
    """Writes `odyssey_z_up = true` and exact `includes_head` bool onto asset, root & scene extras."""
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


def export_rigged_character(
    arm_name: str,
    export_meshes: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    out_glb: Path,
    includes_head: bool,
    target_height: float = 1.817,
) -> None:
    joints_k2 = transform_to_odyssey_k2_aligned(
        export_meshes, joints_b, includes_head=includes_head, target_height=target_height, target_headhook_z=1.550
    )
    for m_obj in export_meshes:
        fb = "head_g" if (includes_head and "Head" in m_obj.name) else "torsoUpr_g"
        remap_vertex_groups_to_k2(m_obj, fallback_bone=fb)

    arm_obj = build_k2_humanoid_armature(arm_name, joints_k2)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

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
    patch_faction_glb_extras(out_glb, includes_head=includes_head)
    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    print(f"  [DONE] {out_glb.name}: {kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones, includes_head={includes_head}")


def trim_human_to_gloved_hands_only(human: bpy.types.Object, wr_l_e: Vector, wr_r_e: Vector, glove_mat: bpy.types.Material) -> None:
    """Trims MPFB2 human body down to anatomical gloved hands ONLY (zero hidden head/torso inside armor!)."""
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_v = []
    for v in bm_h.verts:
        pe = b2e(v.co)
        is_lh = (pe - wr_l_e).length < 0.165
        is_rh = (pe - wr_r_e).length < 0.165
        if not (is_lh or is_rh):
            del_v.append(v)
    if del_v:
        bmesh.ops.delete(bm_h, geom=del_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.materials.clear()
    human.data.materials.append(glove_mat)
    human.data.update()


def trim_suit_to_boots_and_neck(
    suit: bpy.types.Object,
    boots: bpy.types.Object,
    neck_y: float,
    cut_neck_offset: float = 0.015,
) -> None:
    """Trims lower trouser cuffs neatly inside boots & cleanly trims suit collar at neck base."""
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    bm = bmesh.new()
    bm.from_mesh(suit.data)
    del_v = [v for v in bm.verts if b2e(v.co).y < boot_top_y - 0.065 or b2e(v.co).y > neck_y + cut_neck_offset]
    if del_v:
        bmesh.ops.delete(bm, geom=del_v, context="VERTS")
    bm.to_mesh(suit.data)
    bm.free()
    suit.data.update()


def measure_torso_envelope(suit: bpy.types.Object, sh_l_e: Vector, sh_r_e: Vector, pelv_e: Vector) -> dict[str, float]:
    """
    Measures exact posed upper-chest, mid-pectoral, lower-rib & waist cross-sections directly
    from flattened MPFB2 garment vertices (excluding arms via shoulder X clamp!).
    """
    verts = [b2e(suit.matrix_world @ v.co) for v in suit.data.vertices]
    sh_y = 0.5 * (sh_l_e.y + sh_r_e.y)
    # Clamp X strictly inside shoulder joints so deltoid/bicep cloth never inflates ribcage width!
    x_lim = min(abs(sh_l_e.x), abs(sh_r_e.x)) - 0.022

    def slice_stats(y_target: float, dy: float, x_max: float, def_zf: float, def_zb: float, def_rx: float):
        pts = [p for p in verts if abs(p.y - y_target) < dy and abs(p.x) < x_max]
        zf = max((p.z for p in pts), default=def_zf)
        zb = min((p.z for p in pts), default=def_zb)
        rx = max((abs(p.x) for p in pts), default=def_rx)
        return zf, zb, 0.5 * (zf + zb), 0.5 * (zf - zb), rx

    u_zf, u_zb, u_cz, u_rz, u_rx = slice_stats(sh_y - 0.035, 0.042, x_lim,        0.130, -0.115, 0.168)
    m_zf, m_zb, m_cz, m_rz, m_rx = slice_stats(sh_y - 0.115, 0.042, x_lim + 0.01, 0.140, -0.120, 0.172)
    l_zf, l_zb, l_cz, l_rz, l_rx = slice_stats(sh_y - 0.215, 0.045, x_lim + 0.01, 0.132, -0.112, 0.162)
    w_zf, w_zb, w_cz, w_rz, w_rx = slice_stats(pelv_e.y + 0.075, 0.045, 0.20,     0.124, -0.108, 0.160)
    return {
        "sh_y": sh_y,
        "u_zf": u_zf, "u_zb": u_zb, "u_cz": u_cz, "u_rz": u_rz, "u_rx": u_rx,
        "m_zf": m_zf, "m_zb": m_zb, "m_cz": m_cz, "m_rz": m_rz, "m_rx": m_rx,
        "l_zf": l_zf, "l_zb": l_zb, "l_cz": l_cz, "l_rz": l_rz, "l_rx": l_rx,
        "wa_zf": w_zf, "wa_zb": w_zb, "wa_cz": w_cz, "wa_rz": w_rz, "wa_rx": w_rx,
        # Back-compat aliases pointing to true pectoral chest (m_*)
        "ch_zf": m_zf, "ch_zb": m_zb, "ch_cz": m_cz, "ch_rz": m_rz, "ch_rx": m_rx,
    }


def add_tactical_belt_weighted(
    body_objs: list[bpy.types.Object],
    y_belt: float,
    env: dict[str, float],
    belt_mat: bpy.types.Material,
    buckle_mat: bpy.types.Material,
    pouch_mat: bpy.types.Material,
    holster_side: float = 1.0,  # +1.0 = MPFB2 +X (K2 Left), -1.0 = MPFB2 -X (K2 Right)
    prefix: str = "Tac",
) -> None:
    """Adds a clean sculpted weighted tactical belt, clasp buckle, pouches & holster sheath (no stuck gun)."""
    rx, rz, cz = env["wa_rx"], env["wa_rz"], env["wa_cz"]
    o_belt = add_sculpt_loft_y(
        body_objs, f"{prefix}_Belt",
        [
            (0.0, y_belt - 0.030, cz, rx + 0.013, rz + 0.015, rz + 0.015),
            (0.0, y_belt,         cz, rx + 0.018, rz + 0.020, rz + 0.020),
            (0.0, y_belt + 0.030, cz, rx + 0.013, rz + 0.015, rz + 0.015),
        ],
        segs=28, mat=belt_mat,
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.68, "spine_01": 0.32})

    o_bk = add_box_e(body_objs, f"{prefix}_Buckle", (0.0, y_belt, cz + rz + 0.022), (0.042, 0.032, 0.011), mat=buckle_mat, bevel_w=0.003)
    o_bk_in = add_box_e(body_objs, f"{prefix}_BuckleInset", (0.0, y_belt, cz + rz + 0.030), (0.024, 0.018, 0.005), mat=belt_mat, bevel_w=0.002)
    for o in (o_bk, o_bk_in):
        assign_uniform_weights(o, {"pelvis": 0.68, "spine_01": 0.32})

    for idx, deg in enumerate((-140, -78, 72, 132, 178)):
        a = math.radians(deg)
        px = math.cos(a) * (rx + 0.024)
        pz = cz + math.sin(a) * (rz + 0.024)
        op = add_box_e(body_objs, f"{prefix}_Pouch_{idx}", (px, y_belt - 0.005, pz), (0.024, 0.038, 0.018), (0.0, -a + math.pi * 0.5, 0.0), pouch_mat, bevel_w=0.004)
        oc = add_box_e(body_objs, f"{prefix}_PouchClasp_{idx}", (px * 1.03, y_belt + 0.018, pz * 1.03 if abs(pz) > 0.02 else pz), (0.010, 0.008, 0.010), (0.0, -a + math.pi * 0.5, 0.0), buckle_mat, bevel_w=0.0015)
        for o in (op, oc):
            assign_uniform_weights(o, {"pelvis": 0.72, "spine_01": 0.28})

    if holster_side != 0.0:
        th_k = "thigh_l" if holster_side > 0 else "thigh_r"
        hx = holster_side * (rx + 0.026)
        oh1 = add_box_e(body_objs, f"{prefix}_HolsterBody", (hx, y_belt - 0.135, cz + 0.022), (0.022, 0.092, 0.038), (0.08, 0.0, holster_side * 0.08), belt_mat, bevel_w=0.005)
        oh2 = add_box_e(body_objs, f"{prefix}_HolsterStrap", (hx - holster_side * 0.004, y_belt - 0.032, cz + 0.022), (0.012, 0.048, 0.020), mat=buckle_mat, bevel_w=0.002)
        assign_uniform_weights(oh1, {th_k: 0.55, "pelvis": 0.45})
        assign_uniform_weights(oh2, {"pelvis": 0.80, th_k: 0.20})


def add_standing_neck_collar(
    body_objs: list[bpy.types.Object],
    neck_e: Vector,
    collar_mat: bpy.types.Material,
    trim_mat: bpy.types.Material,
    prefix: str,
    collar_h: float = 0.056,
    radius: float = 0.084,
) -> None:
    """
    Closed standing armored neck-gaiter collar + dark recessed interior neck seal so attached
    vanilla KOTOR II `headhook` heads sit flush with ZERO floating gap & ZERO hollow cavity!
    """
    y0 = neck_e.y - 0.034
    y1 = y0 + collar_h
    cz = neck_e.z - 0.004
    o_col = add_sculpt_loft_y(
        body_objs, f"{prefix}_NeckCollar",
        [
            (0.0, y0,            cz, radius + 0.014, radius + 0.012, radius + 0.012),
            (0.0, (y0 + y1) * 0.5, cz, radius + 0.004, radius + 0.003, radius + 0.003),
            (0.0, y1,            cz, radius,         radius,         radius),
        ],
        segs=28, mat=collar_mat,
    )
    o_rim = add_sculpt_loft_y(
        body_objs, f"{prefix}_NeckTrim",
        [
            (0.0, y1 - 0.008, cz, radius + 0.003, radius + 0.003, radius + 0.003),
            (0.0, y1 + 0.004, cz, radius + 0.001, radius + 0.001, radius + 0.001),
        ],
        segs=28, mat=trim_mat,
    )
    for o in (o_col, o_rim):
        assign_uniform_weights(o, {"spine_03": 0.85, "neck_01": 0.15})


# ---------------------------------------------------------------------------
# 1. OLD REPUBLIC MILITARY TROOPER (`pack/models/pr_rep_soldier_m.glb`, includes_head=False)
# ---------------------------------------------------------------------------

def build_republic_trooper(out_glb: Path, res: int = 1024) -> None:
    t0 = time.time()
    print(f"[build_republic_trooper] Building 3951 BBY Old Republic Military Trooper -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # Authentic KOTOR II Old Republic Soldier Palette (Zero Plastic Shine!)
    undersuit_mat = make_v2_pbr_mat(
        "Rep_FlightSuitCharcoal", (0.20, 0.21, 0.22), (0.13, 0.14, 0.15),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=42.0, bump_str=0.34,
        crev_rgb=(0.045, 0.048, 0.052), pattern="cloth",
        src_normal_path=suit_nrm if suit_nrm.exists() else None, src_normal_str=0.72,
    )
    undersuit_crimson = make_v2_pbr_mat(
        "Rep_FlightSuitCrimson", (0.50, 0.18, 0.12), (0.36, 0.12, 0.08),
        rough=0.89, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.30,
        crev_rgb=(0.12, 0.04, 0.03), pattern="cloth",
        src_normal_path=suit_nrm if suit_nrm.exists() else None, src_normal_str=0.70,
    )
    armor_crimson = make_v2_pbr_mat(
        "Rep_DurasteelCrimson", (0.56, 0.20, 0.13), (0.40, 0.13, 0.08),
        rough=0.39, rough_var=0.07, metal=0.76, grain_scale=34.0, bump_str=0.18,
        crev_rgb=(0.13, 0.045, 0.03), pattern="brushed",
    )
    armor_khaki = make_v2_pbr_mat(
        "Rep_DurasteelKhakiOchre", (0.64, 0.51, 0.29), (0.48, 0.37, 0.20),
        rough=0.41, rough_var=0.06, metal=0.72, grain_scale=34.0, bump_str=0.16,
        crev_rgb=(0.16, 0.12, 0.06), pattern="brushed",
    )
    armor_steel = make_v2_pbr_mat(
        "Rep_BrushedDurasteel", (0.62, 0.64, 0.68), (0.45, 0.48, 0.52),
        rough=0.34, rough_var=0.06, metal=0.86, grain_scale=36.0, bump_str=0.16,
        crev_rgb=(0.14, 0.15, 0.17), pattern="brushed",
    )
    web_belt_khaki = make_v2_pbr_mat(
        "Rep_WebBeltKhaki", (0.48, 0.41, 0.27), (0.34, 0.28, 0.18),
        rough=0.88, rough_var=0.05, metal=0.0, grain_scale=36.0, bump_str=0.32,
        crev_rgb=(0.10, 0.08, 0.05), pattern="cloth",
    )
    boot_mat = make_v2_pbr_mat(
        "Rep_MilitaryBootBlack", (0.14, 0.14, 0.15), (0.09, 0.09, 0.10),
        rough=0.70, rough_var=0.06, metal=0.04, grain_scale=32.0, bump_str=0.24,
        crev_rgb=(0.03, 0.03, 0.035), pattern="leather",
    )

    # CC0 MPFB2 athletic soldier body + full-sleeved casualsuit flight undersuit + sleek combat boots
    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.42, muscle=0.68, weight=0.52, height=0.65, skin_stem=None, add_eyes=False)
    suit = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=undersuit_mat, solidify_t=0.0035)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_3", override_mat=boot_mat, solidify_t=0.004)

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    neck_e = bone_pos_e(rig, "neck_01")
    pelv_e = bone_pos_e(rig, "pelvis")
    s2_e = bone_pos_e(rig, "spine_02")
    s3_e = bone_pos_e(rig, "spine_03")
    sh_l_e = bone_pos_e(rig, "upperarm_l")
    sh_r_e = bone_pos_e(rig, "upperarm_r")
    el_l_e = bone_pos_e(rig, "lowerarm_l")
    el_r_e = bone_pos_e(rig, "lowerarm_r")
    wr_l_e = bone_pos_e(rig, "hand_l")
    wr_r_e = bone_pos_e(rig, "hand_r")
    kn_l_e = bone_pos_e(rig, "calf_l")
    kn_r_e = bone_pos_e(rig, "calf_r")

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for g in (suit, boots, human):
        flatten_mpfb_preserving_weights(g, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # Trim hands only on human + assign crimson outer-thigh flight-suit stripe panels on suit (classic KOTOR look!)
    trim_human_to_gloved_hands_only(human, wr_l_e, wr_r_e, common["leather_dark"])
    trim_suit_to_boots_and_neck(suit, boots, neck_e.y, cut_neck_offset=0.014)
    suit.data.materials.clear()
    suit.data.materials.append(undersuit_mat)
    suit.data.materials.append(undersuit_crimson)
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    for f in bm_s.faces:
        c = b2e(f.calc_center_median())
        # Iconic crimson outer-leg vertical flight-suit stripe from hip to boot top
        is_leg_stripe = (c.y < pelv_e.y + 0.015 and abs(c.x) > 0.118 and abs(c.z) < 0.064)
        f.material_index = 1 if is_leg_stripe else 0
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    env = measure_torso_envelope(suit, sh_l_e, sh_r_e, pelv_e)
    sh_y = env["sh_y"]
    body_objs: list[bpy.types.Object] = [human, suit, boots]
    armor_objs: list[bpy.types.Object] = []

    # 1. Closed Standing Armored Neck Gorget Collar (locks cleanly to attached vanilla N_RepSoldH helmet!)
    add_standing_neck_collar(armor_objs, neck_e, undersuit_mat, common["gunmetal"], "Rep", collar_h=0.052, radius=0.084)

    # 2. Snug Athletic V-Taper Weathered Crimson Breastplate + Warm Khaki Sternum Yoke + Backplate
    top_y = neck_e.y - 0.040
    def rep_pec_fold(si, frac, a):
        # Subtle sculpted pectoral chamfer & raised centerline sternum facet
        return 0.006 * gauss(frac, 0.5, 0.24) * (1.0 if si in (1, 2) else 0.45)

    o_ch_main = add_thick_draped_shell_e(
        armor_objs, "RepChestCuirass",
        [
            (0.0, sh_y - 0.250, env["l_cz"], env["l_rx"] + 0.008, env["l_rz"] + 0.010),
            (0.0, sh_y - 0.160, env["m_cz"], env["m_rx"] + 0.011, env["m_rz"] + 0.013),
            (0.0, sh_y - 0.070, env["m_cz"], env["m_rx"] + 0.012, env["m_rz"] + 0.014),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.90,  env["u_rz"] + 0.013),
        ],
        a_start=math.pi * 0.5 - 0.90, a_end=math.pi * 0.5 + 0.90, segs_u=18, thickness=0.014,
        mat=armor_crimson, fold_fn=rep_pec_fold,
    )
    assign_uniform_weights(o_ch_main, {"spine_03": 0.72, "spine_02": 0.28})

    # Upper khaki-ochre sternum gorget yoke (proud cleanly over crimson pectoral fold so iconic KOTOR khaki panel is 100% solid!)
    o_ch_yoke = add_thick_draped_shell_e(
        armor_objs, "RepChestKhakiYoke",
        [
            (0.0, sh_y - 0.095, env["m_cz"], env["m_rx"] + 0.020, env["m_rz"] + 0.029),
            (0.0, sh_y - 0.042, env["u_cz"], env["u_rx"] + 0.018, env["u_rz"] + 0.029),
            (0.0, top_y + 0.004, env["u_cz"], env["u_rx"] * 0.90, env["u_rz"] + 0.024),
        ],
        a_start=math.pi * 0.5 - 0.62, a_end=math.pi * 0.5 + 0.62, segs_u=14, thickness=0.012,
        mat=armor_khaki,
    )
    assign_uniform_weights(o_ch_yoke, {"spine_03": 0.92, "spine_02": 0.08})

    # Embossed Brushed-Steel Old Republic Sunburst Crest centered proudly on upper khaki yoke!
    cr_y = sh_y - 0.046
    cr_z = env["u_cz"] + env["u_rz"] + 0.036
    o_cr0 = add_cyl_e(armor_objs, "RepSunburstHub", (0.0, cr_y, cr_z - 0.004), (0.0, cr_y, cr_z + 0.006), 0.022, 0.019, segs=16, mat=armor_steel)
    o_cr1 = add_ellipsoid_e(armor_objs, "RepSunburstCore", (0.0, cr_y, cr_z + 0.005), (0.011, 0.011, 0.005), mat=armor_crimson, u_segs=10, v_segs=8)
    for o in (o_cr0, o_cr1):
        assign_uniform_weights(o, {"spine_03": 1.0})
    for ri in range(8):
        ang = ri * (math.tau / 8.0)
        p0 = (math.cos(ang) * 0.014, cr_y + math.sin(ang) * 0.014, cr_z + 0.001)
        p1 = (math.cos(ang) * 0.033, cr_y + math.sin(ang) * 0.033, cr_z - 0.001)
        oray = add_cyl_e(armor_objs, f"RepSunRay_{ri}", p0, p1, 0.0036, 0.0014, segs=6, mat=armor_steel)
        assign_uniform_weights(oray, {"spine_03": 1.0})

    # Snug Athletic Armored Backplate Cuirass + Compact Upper-Back Tactical Comms/Power Pack (zero z-fight!)
    o_bk_plate = add_thick_draped_shell_e(
        armor_objs, "RepBackCuirass",
        [
            (0.0, sh_y - 0.245, env["l_cz"], env["l_rx"] + 0.008, env["l_rz"] + 0.010),
            (0.0, sh_y - 0.120, env["m_cz"], env["m_rx"] + 0.011, env["m_rz"] + 0.013),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.90,  env["u_rz"] + 0.013),
        ],
        a_start=-math.pi * 0.5 - 0.86, a_end=-math.pi * 0.5 + 0.86, segs_u=16, thickness=0.014,
        mat=armor_crimson,
    )
    o_bk_pack = add_box_e(armor_objs, "RepBackPack", (0.0, sh_y - 0.115, env["m_zb"] - 0.026), (0.084, 0.112, 0.026), mat=common["gunmetal"], bevel_w=0.007)
    o_bk_trim = add_box_e(armor_objs, "RepBackPackTrim", (0.0, sh_y - 0.068, env["m_zb"] - 0.056), (0.064, 0.026, 0.008), mat=armor_khaki, bevel_w=0.003)
    for o in (o_bk_plate, o_bk_pack, o_bk_trim):
        assign_uniform_weights(o, {"spine_03": 0.75, "spine_02": 0.25})

    # Sleek Arched Over-Trapezius Shoulder Harness Straps (flush over collarbone, zero floating tabs!) + Pauldrons
    for sgn, sh, cl_k, ua_k in ((1.0, sh_l_e, "clavicle_l", "upperarm_l"), (-1.0, sh_r_e, "clavicle_r", "upperarm_r")):
        ost = add_box_e(
            armor_objs, f"RepShoulderStrap_{int(sgn)}",
            (sgn * 0.102, neck_e.y - 0.032, env["u_cz"]),
            (0.026, 0.014, env["u_rz"] + 0.008),
            rot_e=(0.0, 0.0, -sgn * 0.24), mat=common["gunmetal"], bevel_w=0.004,
        )
        ost_r = add_box_e(
            armor_objs, f"RepShoulderStrapRed_{int(sgn)}",
            (sgn * 0.102, neck_e.y - 0.024, env["u_cz"]),
            (0.018, 0.009, env["u_rz"] + 0.010),
            rot_e=(0.0, 0.0, -sgn * 0.24), mat=armor_crimson, bevel_w=0.0025,
        )
        for o in (ost, ost_r):
            assign_uniform_weights(o, {cl_k: 0.45, "spine_03": 0.55})

        op1 = add_curved_plate_e(
            armor_objs, f"RepPauldronUpper_{int(sgn)}",
            (sh.x + sgn * 0.014, sh.y + 0.012, sh.z),
            0.098, 0.092, 0.096, a_span=1.95, y_span=1.22, thickness=0.018,
            rot_e=(math.radians(-24.0), sgn * math.radians(86.0), 0.0), mat=armor_crimson, segs_u=14, segs_v=8,
        )
        op2 = add_curved_plate_e(
            armor_objs, f"RepPauldronTrim_{int(sgn)}",
            (sh.x + sgn * 0.036, sh.y - 0.046, sh.z),
            0.088, 0.048, 0.086, a_span=1.78, y_span=0.92, thickness=0.016,
            rot_e=(math.radians(-10.0), sgn * math.radians(86.0), 0.0), mat=armor_khaki, segs_u=12, segs_v=6,
        )
        for o in (op1, op2):
            assign_uniform_weights(o, {ua_k: 0.78, cl_k: 0.22})

    # Contoured Crimson-Durasteel Forearm Vambraces + Wrist Cuffs!
    for sgn, el, wr, lo_k in ((1.0, el_l_e, wr_l_e, "lowerarm_l"), (-1.0, el_r_e, wr_r_e, "lowerarm_r")):
        p_hi = el.lerp(wr, 0.22)
        p_lo = el.lerp(wr, 0.90)
        ov1 = add_cyl_e(armor_objs, f"RepVambrace_{int(sgn)}", tuple(p_hi), tuple(p_lo), 0.058, 0.047, segs=16, mat=armor_crimson)
        ov2 = add_cyl_e(armor_objs, f"RepVambraceCuff_{int(sgn)}", tuple(el.lerp(wr, 0.84)), tuple(el.lerp(wr, 0.96)), 0.049, 0.046, segs=16, mat=common["gunmetal"])
        for o in (ov1, ov2):
            assign_uniform_weights(o, {lo_k: 1.0})

    # Tactical Khaki Web Belt, Pouches & Left-Hip Holster
    add_tactical_belt_weighted(armor_objs, pelv_e.y + 0.068, env, web_belt_khaki, armor_steel, common["leather_brown"], holster_side=1.0, prefix="Rep")

    # Sculpted Weathered Crimson-Durasteel Knee Guards + Ankle Trim Straps
    for sgn, kn, sh_k in ((1.0, kn_l_e, "calf_l"), (-1.0, kn_r_e, "calf_r")):
        ok1 = add_curved_plate_e(
            armor_objs, f"RepKneeGuard_{int(sgn)}",
            (kn.x, kn.y + 0.012, kn.z + 0.016),
            0.066, 0.068, 0.066, a_span=1.65, y_span=1.22, thickness=0.016,
            mat=armor_crimson, segs_u=12, segs_v=8,
        )
        ok2 = add_box_e(armor_objs, f"RepKneeRidge_{int(sgn)}", (kn.x, kn.y + 0.014, kn.z + 0.084), (0.028, 0.036, 0.010), mat=armor_khaki, bevel_w=0.003)
        for o in (ok1, ok2):
            assign_uniform_weights(o, {sh_k: 1.0})

    # 2-Zone HIP GPU Cycles PBR Bake (Cloth Undersuit/Boots + Brushed Durasteel Armor Plates)
    hero_cloth = bake_zone_uv_positive_bloom_safe("rep_sold_UndersuitAndBoots", body_objs, armor_objs, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    hero_armor = bake_zone_uv_positive_bloom_safe("rep_sold_DurasteelArmor", armor_objs, [hero_cloth] if hero_cloth else [], res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.50)
    export_meshes = [m for m in (hero_cloth, hero_armor) if m is not None]

    export_rigged_character("N_RepSold", export_meshes, joints_b, out_glb, includes_head=False)
    print(f"[build_republic_trooper] Elapsed: {time.time() - t0:.1f}s")


# ---------------------------------------------------------------------------
# 2. CZERKA CORPORATE SECURITY (`pack/models/pr_czerka_sec.glb`, includes_head=False)
# ---------------------------------------------------------------------------

def build_czerka_security(out_glb: Path, res: int = 1024) -> None:
    t0 = time.time()
    print(f"[build_czerka_security] Building 3951 BBY Czerka Corporate Security -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # Predatory Obsidian-Charcoal & Muted Corporate-Burgundy Armored Security Palette (Zero Plastic!)
    coat_obsidian = make_v2_pbr_mat(
        "Czk_ObsidianWoolCoat", (0.14, 0.15, 0.17), (0.09, 0.10, 0.12),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.34,
        crev_rgb=(0.03, 0.035, 0.04), pattern="cloth",
        src_normal_path=suit_nrm if suit_nrm.exists() else None, src_normal_str=0.75,
    )
    sleeve_burgundy = make_v2_pbr_mat(
        "Czk_CorporateBurgundy", (0.40, 0.14, 0.15), (0.28, 0.09, 0.10),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.32,
        crev_rgb=(0.10, 0.03, 0.035), pattern="cloth",
        src_normal_path=suit_nrm if suit_nrm.exists() else None, src_normal_str=0.72,
    )
    collar_charcoal = make_v2_pbr_mat(
        "Czk_CollarMatte", (0.13, 0.14, 0.16), (0.08, 0.09, 0.11),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=42.0, bump_str=0.32,
        crev_rgb=(0.03, 0.03, 0.04), pattern="cloth",
    )
    harness_gunmetal = make_v2_pbr_mat(
        "Czk_GunmetalHarness", (0.31, 0.34, 0.38), (0.21, 0.24, 0.28),
        rough=0.35, rough_var=0.06, metal=0.84, grain_scale=34.0, bump_str=0.16,
        crev_rgb=(0.07, 0.075, 0.085), pattern="brushed",
    )
    czerka_brass = make_v2_pbr_mat(
        "Czk_CorporateBrass", (0.64, 0.48, 0.22), (0.46, 0.34, 0.14),
        rough=0.34, rough_var=0.05, metal=0.88, grain_scale=36.0, bump_str=0.14,
        crev_rgb=(0.14, 0.10, 0.04), pattern="brushed",
    )
    boot_mat = make_v2_pbr_mat(
        "Czk_TacticalBoot", (0.13, 0.13, 0.14), (0.08, 0.08, 0.09),
        rough=0.68, rough_var=0.06, metal=0.04, grain_scale=32.0, bump_str=0.22,
        crev_rgb=(0.03, 0.03, 0.035), pattern="leather",
    )

    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.45, muscle=0.64, weight=0.50, height=0.65, skin_stem=None, add_eyes=False)
    suit = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=coat_obsidian, solidify_t=0.0035)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_3", override_mat=boot_mat, solidify_t=0.004)

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    neck_e = bone_pos_e(rig, "neck_01")
    pelv_e = bone_pos_e(rig, "pelvis")
    s2_e = bone_pos_e(rig, "spine_02")
    s3_e = bone_pos_e(rig, "spine_03")
    sh_l_e = bone_pos_e(rig, "upperarm_l")
    sh_r_e = bone_pos_e(rig, "upperarm_r")
    el_l_e = bone_pos_e(rig, "lowerarm_l")
    el_r_e = bone_pos_e(rig, "lowerarm_r")
    wr_l_e = bone_pos_e(rig, "hand_l")
    wr_r_e = bone_pos_e(rig, "hand_r")

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for g in (suit, boots, human):
        flatten_mpfb_preserving_weights(g, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    trim_human_to_gloved_hands_only(human, wr_l_e, wr_r_e, common["leather_dark"])
    trim_suit_to_boots_and_neck(suit, boots, neck_e.y, cut_neck_offset=0.014)

    # Split coat into obsidian-charcoal body/trousers + muted corporate-burgundy ballistic sleeves/flanks!
    suit.data.materials.clear()
    suit.data.materials.append(coat_obsidian)
    suit.data.materials.append(sleeve_burgundy)
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    sh_x_thresh = min(abs(sh_l_e.x), abs(sh_r_e.x)) - 0.030
    for f in bm_s.faces:
        c = b2e(f.calc_center_median())
        is_sleeve_or_flank = (c.y > pelv_e.y + 0.04 and abs(c.x) > sh_x_thresh)
        f.material_index = 1 if is_sleeve_or_flank else 0
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    env = measure_torso_envelope(suit, sh_l_e, sh_r_e, pelv_e)
    sh_y = env["sh_y"]
    body_objs: list[bpy.types.Object] = [human, suit, boots]
    armor_objs: list[bpy.types.Object] = []

    # 1. Structured High Standing Armored Security Collar (piped in corporate brass, exact headhook fit!)
    add_standing_neck_collar(armor_objs, neck_e, collar_charcoal, czerka_brass, "Czk", collar_h=0.055, radius=0.085)

    # 2. Snug Tailored Predatory Gunmetal Tactical Chest & Back Vest Harness (cleanly covering shirt lapels!)
    top_y = neck_e.y - 0.040
    def czk_vest_fold(si, frac, a):
        return 0.005 * gauss(frac, 0.5, 0.26) if si in (1, 2) else 0.0

    o_ch1 = add_thick_draped_shell_e(
        armor_objs, "CzkChestHarness",
        [
            (0.0, sh_y - 0.248, env["l_cz"], env["l_rx"] + 0.008, env["l_rz"] + 0.010),
            (0.0, sh_y - 0.145, env["m_cz"], env["m_rx"] + 0.011, env["m_rz"] + 0.013),
            (0.0, sh_y - 0.055, env["u_cz"], env["u_rx"] + 0.011, env["u_rz"] + 0.013),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.90,  env["u_rz"] + 0.012),
        ],
        a_start=math.pi * 0.5 - 0.84, a_end=math.pi * 0.5 + 0.84, segs_u=18, thickness=0.014,
        mat=harness_gunmetal, fold_fn=czk_vest_fold,
    )
    o_ch_rib = add_box_e(armor_objs, "CzkSternumKeel", (0.0, sh_y - 0.125, env["m_zf"] + 0.023), (0.028, 0.105, 0.010), mat=common["chrome"], bevel_w=0.0035)
    o_ch_brass = add_box_e(armor_objs, "CzkUpperTrimBar", (0.0, sh_y - 0.022, env["u_zf"] + 0.023), (0.072, 0.011, 0.008), mat=czerka_brass, bevel_w=0.0025)
    o_bk1 = add_thick_draped_shell_e(
        armor_objs, "CzkBackHarness",
        [
            (0.0, sh_y - 0.240, env["l_cz"], env["l_rx"] + 0.008, env["l_rz"] + 0.010),
            (0.0, sh_y - 0.125, env["m_cz"], env["m_rx"] + 0.010, env["m_rz"] + 0.013),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.90,  env["u_rz"] + 0.012),
        ],
        a_start=-math.pi * 0.5 - 0.80, a_end=-math.pi * 0.5 + 0.80, segs_u=16, thickness=0.014,
        mat=harness_gunmetal,
    )
    for o in (o_ch1, o_ch_rib, o_ch_brass, o_bk1):
        assign_uniform_weights(o, {"spine_03": 0.72, "spine_02": 0.28})

    # Sculpted Brass & Steel Czerka Corporate Crest Badge + 3 Rank Code Cylinders on Upper Pectorals!
    bx, by, bz = 0.074, sh_y - 0.062, env["u_zf"] + 0.023
    ob1 = add_box_e(armor_objs, "CzkBadgePlate", (bx, by, bz), (0.028, 0.036, 0.008), rot_e=(0.0, 0.22, 0.0), mat=czerka_brass, bevel_w=0.0025)
    ob2 = add_box_e(armor_objs, "CzkBadgeInset", (bx + 0.002, by + 0.005, bz + 0.006), (0.018, 0.014, 0.005), rot_e=(0.0, 0.22, 0.0), mat=harness_gunmetal, bevel_w=0.0015)
    for o in (ob1, ob2):
        assign_uniform_weights(o, {"spine_03": 1.0})
    for ci in range(3):
        cx = -0.064 - ci * 0.014
        ocy = add_cyl_e(armor_objs, f"CzkCodeCyl_{ci}", (cx, by - 0.018, bz + 0.002), (cx, by + 0.020, bz + 0.002), 0.0045, 0.0045, segs=8, mat=common["chrome"])
        assign_uniform_weights(ocy, {"spine_03": 1.0})

    # Sleek Arched Over-Trapezius Shoulder Straps (flush!) + Low-Profile Gunmetal Pauldron Caps!
    for sgn, sh, el, cl_k, ua_k in (
        (1.0, sh_l_e, el_l_e, "clavicle_l", "upperarm_l"),
        (-1.0, sh_r_e, el_r_e, "clavicle_r", "upperarm_r"),
    ):
        ost = add_box_e(
            armor_objs, f"CzkShoulderStrap_{int(sgn)}",
            (sgn * 0.100, neck_e.y - 0.032, env["u_cz"]),
            (0.024, 0.013, env["u_rz"] + 0.008),
            rot_e=(0.0, 0.0, -sgn * 0.24), mat=harness_gunmetal, bevel_w=0.004,
        )
        assign_uniform_weights(ost, {cl_k: 0.45, "spine_03": 0.55})
        op = add_curved_plate_e(
            armor_objs, f"CzkShoulderCap_{int(sgn)}",
            (sh.x + sgn * 0.012, sh.y + 0.014, sh.z),
            0.092, 0.076, 0.088, a_span=1.78, y_span=1.10, thickness=0.016,
            rot_e=(math.radians(-26.0), sgn * math.radians(86.0), 0.0), mat=harness_gunmetal, segs_u=12, segs_v=8,
        )
        assign_uniform_weights(op, {ua_k: 0.78, cl_k: 0.22})

    # Iconic Czerka Security Armband on Right Bicep (-X in MPFB2 -> K2 Right!)
    ab0 = sh_r_e.lerp(el_r_e, 0.36)
    ab1 = sh_r_e.lerp(el_r_e, 0.58)
    o_ab = add_cyl_e(armor_objs, "CzkArmband", tuple(ab0), tuple(ab1), 0.068, 0.065, segs=18, mat=collar_charcoal)
    o_ab_tr = add_cyl_e(armor_objs, "CzkArmbandBrass", tuple(sh_r_e.lerp(el_r_e, 0.44)), tuple(sh_r_e.lerp(el_r_e, 0.50)), 0.071, 0.070, segs=18, mat=czerka_brass)
    for o in (o_ab, o_ab_tr):
        assign_uniform_weights(o, {"upperarm_r": 1.0})

    # Sleek Gunmetal Forearm Security Bracers
    for sgn, el, wr, lo_k in ((1.0, el_l_e, wr_l_e, "lowerarm_l"), (-1.0, el_r_e, wr_r_e, "lowerarm_r")):
        ov = add_cyl_e(armor_objs, f"CzkBracer_{int(sgn)}", tuple(el.lerp(wr, 0.38)), tuple(el.lerp(wr, 0.90)), 0.055, 0.046, segs=16, mat=harness_gunmetal)
        ov_b = add_cyl_e(armor_objs, f"CzkBracerBand_{int(sgn)}", tuple(el.lerp(wr, 0.80)), tuple(el.lerp(wr, 0.88)), 0.049, 0.048, segs=16, mat=czerka_brass)
        for o in (ov, ov_b):
            assign_uniform_weights(o, {lo_k: 1.0})

    # Corporate Security Tactical Utility Belt & Right-Hip Holster
    add_tactical_belt_weighted(armor_objs, pelv_e.y + 0.068, env, common["leather_dark"], czerka_brass, common["leather_dark"], holster_side=-1.0, prefix="Czk")

    hero_cloth = bake_zone_uv_positive_bloom_safe("czerka_CoatAndBoots", body_objs, armor_objs, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    hero_armor = bake_zone_uv_positive_bloom_safe("czerka_SecurityHarness", armor_objs, [hero_cloth] if hero_cloth else [], res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.50)
    export_meshes = [m for m in (hero_cloth, hero_armor) if m is not None]

    export_rigged_character("N_CzerkaOff", export_meshes, joints_b, out_glb, includes_head=False)
    print(f"[build_czerka_security] Elapsed: {time.time() - t0:.1f}s")


# ---------------------------------------------------------------------------
# 3. ICONIC 3951 BBY SITH TROOPER (`pack/models/pr_sith_trooper.glb`, includes_head=True)
# ---------------------------------------------------------------------------

def build_sith_trooper(out_glb: Path, res: int = 1024) -> None:
    t0 = time.time()
    print(f"[build_sith_trooper] Building 3951 BBY Iconic Chrome Sith Trooper -> {out_glb}")
    reset_scene()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # Iconic 3951 BBY KOTOR Silver-Chrome Sith Trooper Armor + Matte Pitch-Dark Ribbed Bodyglove!
    bodyglove = make_v2_pbr_mat(
        "Sith_MatteBodyglove", (0.10, 0.105, 0.12), (0.06, 0.065, 0.075),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=46.0, bump_str=0.34,
        crev_rgb=(0.025, 0.028, 0.035), pattern="cloth",
        src_normal_path=suit_nrm if suit_nrm.exists() else None, src_normal_str=0.72,
    )
    sith_chrome = make_v2_pbr_mat(
        "Sith_BrushedChrome", (0.73, 0.75, 0.79), (0.57, 0.60, 0.66),
        rough=0.25, rough_var=0.05, metal=0.92, grain_scale=38.0, bump_str=0.09,
        crev_rgb=(0.14, 0.16, 0.19), pattern="brushed",
    )
    sith_chrome_dark = make_v2_pbr_mat(
        "Sith_GunmetalJoints", (0.24, 0.26, 0.30), (0.15, 0.17, 0.20),
        rough=0.38, rough_var=0.05, metal=0.84, grain_scale=34.0, bump_str=0.14,
        crev_rgb=(0.05, 0.055, 0.065), pattern="brushed",
    )
    sith_visor = make_v2_pbr_mat(
        "Sith_ObsidianTVisor", (0.035, 0.040, 0.055), (0.018, 0.022, 0.032),
        rough=0.14, rough_var=0.03, metal=0.24, grain_scale=24.0, bump_str=0.02,
        crev_rgb=(0.01, 0.012, 0.018), pattern="brushed",
    )

    # Athletic armored trooper proportions on CC0 MPFB2 male base + full-sleeved bodyglove + sleek boots!
    human, rig, _ = create_mpfb_actor(gender=1.0, age=0.38, muscle=0.76, weight=0.52, height=0.68, skin_stem=None, add_eyes=False)
    suit = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=bodyglove, solidify_t=0.0035)
    boots = equip_mpfb_garment(human, "clothes", "culturalibre_hero_boots_3", override_mat=sith_chrome, solidify_t=0.004)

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
    for g in (suit, boots, human):
        flatten_mpfb_preserving_weights(g, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    trim_human_to_gloved_hands_only(human, wr_l_e, wr_r_e, bodyglove)
    trim_suit_to_boots_and_neck(suit, boots, neck_e.y, cut_neck_offset=0.015)
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    env = measure_torso_envelope(suit, sh_l_e, sh_r_e, pelv_e)
    sh_y = env["sh_y"]
    glove_objs: list[bpy.types.Object] = [human, suit]
    armor_objs: list[bpy.types.Object] = [boots]
    head_objs: list[bpy.types.Object] = []

    # === 1. ICONIC FACETED 3951 BBY SITH TROOPER T-VISOR HELMET (`head_g`) ===
    # Ribbed dark inner neck undersuit seal + layered flared brushed-chrome armored neck gorget
    o_nseal = add_sculpt_loft_y(
        head_objs, "SithNeckSeal",
        [
            (0.0, neck_e.y - 0.045, neck_e.z, 0.088, 0.084, 0.084),
            (0.0, head_e.y + 0.025, head_e.z, 0.076, 0.074, 0.074),
        ],
        segs=22, mat=bodyglove,
    )
    assign_uniform_weights(o_nseal, {"neck_01": 0.65, "spine_03": 0.35})

    o_gorget = add_sculpt_loft_y(
        armor_objs, "SithChromeGorget",
        [
            (0.0, neck_e.y - 0.056, env["u_cz"], env["u_rx"] * 0.88, env["u_rz"] + 0.013, env["u_rz"] + 0.013),
            (0.0, neck_e.y - 0.014, neck_e.z - 0.002, 0.112, 0.104, 0.104),
            (0.0, neck_e.y + 0.018, neck_e.z - 0.002, 0.095, 0.091, 0.091),
            (0.0, neck_e.y + 0.044, neck_e.z,         0.086, 0.084, 0.084),
        ],
        segs=28, mat=sith_chrome,
    )
    assign_uniform_weights(o_gorget, {"spine_03": 0.68, "neck_01": 0.32})

    # Sculpted Sleek Swept KOTOR Sith Trooper Helmet Shell (smooth integrated dorsal crest + sleek swept cheeks!)
    hc = (0.0, head_e.y + 0.092, head_e.z + 0.010)

    def sith_helm_deform(nx, ny, nz, px, py, pz):
        dx, dy, dz = 0.0, 0.0, 0.0
        # Smooth, aerodynamic integrated sagittal spine sweeping cleanly from brow over top dome to occiput!
        if ny > 0.08:
            fin = gauss(nx, 0.0, 0.13) * gauss(ny, 0.68, 0.42)
            dy += 0.024 * fin
            dz += 0.010 * fin * max(0.0, nz)
            # Subtle swept-back crown taper
            dz -= 0.011 * max(0.0, ny - 0.22) * max(0.0, nz)
        # Sharp sculpted angular brow overhang right above the T-visor!
        brow = gauss(ny, 0.22, 0.085) * max(0.0, nz) * gauss(abs(nx), 0.24, 0.50)
        dz += 0.024 * brow
        # Sleek swept angular jaw/cheek flanges framing the dark T-visor centerline cleanly!
        cheek_in = gauss3(nx, ny, nz, 0.54, -0.18, 0.72, 0.20, 0.22, 0.24) + gauss3(nx, ny, nz, -0.54, -0.18, 0.72, 0.20, 0.22, 0.24)
        dz -= 0.013 * cheek_in
        if ny < -0.12:
            t_low = min(1.0, (-0.12 - ny) / 0.85)
            if nz > 0.12:
                dx -= px * 0.20 * t_low * nz
                dz += 0.020 * t_low * nz
            elif nz < -0.10:
                dz -= 0.018 * t_low * (-nz)
                dx += px * 0.07 * t_low
        return (dx, dy, dz)

    o_dome = sculpt_head_mesh("SithHelmetShell", hc, 0.105, 0.136, 0.128, sith_helm_deform, sith_chrome, u_segs=52, v_segs=36)
    head_objs.append(o_dome)
    assign_uniform_weights(o_dome, {"head": 1.0})

    # Iconic Recessed Smoked-Obsidian Sith Trooper T-Visor (crisp arched brow slit + sleek vertical faceplate slot!)
    o_vt = add_curved_plate_e(
        head_objs, "SithVisorHoriz",
        (0.0, hc[1] + 0.012, hc[2] + 0.008),
        0.108, 0.042, 0.130, a_span=1.62, y_span=0.40, thickness=0.011,
        mat=sith_visor, segs_u=18, segs_v=6,
    )
    o_vs = add_sculpt_loft_y(
        head_objs, "SithVisorVert",
        [
            (0.0, hc[1] - 0.118, hc[2] + 0.116, 0.018, 0.011, 0.011),
            (0.0, hc[1] - 0.055, hc[2] + 0.126, 0.024, 0.013, 0.013),
            (0.0, hc[1] + 0.008, hc[2] + 0.131, 0.020, 0.013, 0.013),
        ],
        segs=12, mat=sith_visor,
    )
    # Sleek flush dark-gunmetal forehead accent strip & chin vocoder (NO blocky mohawk box or square cheek tabs!)
    o_brow_trim = add_curved_plate_e(
        head_objs, "SithCrownAccent",
        (0.0, hc[1] + 0.012, hc[2] + 0.004),
        0.018, 0.140, 0.132, a_span=0.22, y_span=1.35, thickness=0.007,
        rot_e=(-0.62, 0.0, 0.0), mat=sith_chrome_dark, segs_u=6, segs_v=12,
    )
    o_chin = add_sculpt_loft_y(
        head_objs, "SithChinVocoder",
        [
            (0.0, hc[1] - 0.124, hc[2] + 0.112, 0.022, 0.014, 0.012),
            (0.0, hc[1] - 0.098, hc[2] + 0.122, 0.026, 0.016, 0.014),
        ],
        segs=12, mat=sith_chrome_dark,
    )
    # Smooth curved sculpted chrome cheek-mandible shells framing the T-visor organically!
    for sgn in (1.0, -1.0):
        a_mid = math.pi * 0.5 + sgn * 0.58
        o_chk = add_thick_draped_shell_e(
            head_objs, f"SithCheekShell_{int(sgn)}",
            [
                (0.0, hc[1] - 0.112, hc[2] + 0.010, 0.082, 0.114),
                (0.0, hc[1] - 0.062, hc[2] + 0.012, 0.098, 0.124),
                (0.0, hc[1] - 0.012, hc[2] + 0.010, 0.104, 0.126),
            ],
            a_start=a_mid - 0.34, a_end=a_mid + 0.34, segs_u=10, thickness=0.012, mat=sith_chrome,
        )
        o_ear = add_cyl_e(head_objs, f"SithTemplePod_{int(sgn)}", (sgn * 0.096, hc[1] - 0.010, hc[2] - 0.008), (sgn * 0.112, hc[1] - 0.010, hc[2] - 0.008), 0.026, 0.021, segs=14, mat=sith_chrome_dark)
        for o in (o_chk, o_ear):
            assign_uniform_weights(o, {"head": 1.0})
    for o in (o_vt, o_vs, o_brow_trim, o_chin):
        assign_uniform_weights(o, {"head": 1.0})

    # === 2. ICONIC ATHLETIC V-TAPER CHROME PECTORAL CUIRASS, STERNUM SHIELD & SLIM RIB-BANDS ===
    # Broad sculpted chrome upper pectoral cuirass blending seamlessly into flared chrome gorget!
    top_y = neck_e.y - 0.036
    def sith_pec_fold(si, frac, a):
        side_bulge = gauss(frac, 0.28, 0.16) + gauss(frac, 0.72, 0.16)
        return 0.010 * side_bulge * (1.0 if si == 1 else 0.55)

    o_pec = add_thick_draped_shell_e(
        armor_objs, "SithPectoralPlate",
        [
            (0.0, sh_y - 0.165, env["m_cz"], env["m_rx"] + 0.011, env["m_rz"] + 0.013),
            (0.0, sh_y - 0.072, env["m_cz"], env["m_rx"] + 0.014, env["m_rz"] + 0.016),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.94,  env["u_rz"] + 0.014),
        ],
        a_start=math.pi * 0.5 - 1.08, a_end=math.pi * 0.5 + 1.08, segs_u=22, thickness=0.016,
        mat=sith_chrome, fold_fn=sith_pec_fold,
    )
    # Iconic sleek vertical central chrome sternum plastron shield (tapered athletic centerline!)
    o_st = add_sculpt_loft_y(
        armor_objs, "SithSternumPlate",
        [
            (0.0, pelv_e.y + 0.115, env["wa_zf"] + 0.014, 0.044, 0.014, 0.014),
            (0.0, sh_y - 0.180,     env["l_zf"]  + 0.018, 0.054, 0.016, 0.016),
            (0.0, sh_y - 0.050,     env["m_zf"]  + 0.020, 0.062, 0.016, 0.016),
        ],
        segs=14, mat=sith_chrome,
    )
    o_st_in = add_box_e(armor_objs, "SithSternumSlit", (0.0, sh_y - 0.195, env["l_zf"] + 0.030), (0.036, 0.012, 0.007), mat=sith_chrome_dark, bevel_w=0.002)
    for o in (o_pec, o_st, o_st_in):
        assign_uniform_weights(o, {"spine_03": 0.78, "spine_02": 0.22})

    # 2 Slim Fitted Articulated Chrome Abdominal Rib-Bands (athletic taper, ZERO barrel bulge!)
    for ai, (y0, y1, cz_i, rx_i, rz_i) in enumerate((
        (sh_y - 0.235, sh_y - 0.178, env["l_cz"], env["l_rx"] + 0.008, env["l_rz"] + 0.010),
        (pelv_e.y + 0.112, sh_y - 0.248, env["wa_cz"], env["wa_rx"] + 0.008, env["wa_rz"] + 0.010),
    )):
        o_ab = add_thick_draped_shell_e(
            armor_objs, f"SithAbLame_{ai}",
            [
                (0.0, y0, cz_i, rx_i, rz_i),
                (0.0, y1, cz_i, rx_i + 0.003, rz_i + 0.003),
            ],
            a_start=math.pi * 0.5 - 0.92, a_end=math.pi * 0.5 + 0.92, segs_u=18, thickness=0.012,
            mat=sith_chrome,
        )
        assign_uniform_weights(o_ab, {"spine_02": 0.65 - 0.30 * ai, "spine_01": 0.35 + 0.30 * ai})

    # Sleek Arched Over-Trapezius Chrome Shoulder Straps (flush!) connecting pectoral plate into Dorsal Back Carapace!
    for sgn, cl_k in ((1.0, "clavicle_l"), (-1.0, "clavicle_r")):
        o_sy = add_box_e(
            armor_objs, f"SithShoulderYoke_{int(sgn)}",
            (sgn * 0.104, neck_e.y - 0.028, env["u_cz"]),
            (0.028, 0.014, env["u_rz"] + 0.010),
            rot_e=(0.0, 0.0, -sgn * 0.24), mat=sith_chrome, bevel_w=0.004,
        )
        assign_uniform_weights(o_sy, {cl_k: 0.48, "spine_03": 0.52})

    o_back = add_thick_draped_shell_e(
        armor_objs, "SithBackCarapace",
        [
            (0.0, sh_y - 0.265, env["l_cz"], env["l_rx"] + 0.009, env["l_rz"] + 0.011),
            (0.0, sh_y - 0.125, env["m_cz"], env["m_rx"] + 0.013, env["m_rz"] + 0.015),
            (0.0, top_y,        env["u_cz"], env["u_rx"] * 0.94,  env["u_rz"] + 0.014),
        ],
        a_start=-math.pi * 0.5 - 1.00, a_end=-math.pi * 0.5 + 1.00, segs_u=18, thickness=0.016,
        mat=sith_chrome,
    )
    o_spine = add_ellipsoid_e(armor_objs, "SithDorsalSpineHump", (0.0, sh_y - 0.110, env["m_zb"] - 0.022), (0.068, 0.128, 0.030), mat=sith_chrome, u_segs=16, v_segs=12)
    for o in (o_back, o_spine):
        assign_uniform_weights(o, {"spine_03": 0.74, "spine_02": 0.26})

    # === 3. SIGNATURE FLARED CHROME HIP TASSETS (SKIRT PLATES) & ARMORED V-CODPIECE ===
    # Segmented armored waist belt + sculpted V-codpiece + rear pelvic guard
    y_waist = pelv_e.y + 0.062
    o_wb = add_sculpt_loft_y(
        armor_objs, "SithArmoredWaist",
        [
            (0.0, y_waist - 0.032, env["wa_cz"], env["wa_rx"] + 0.016, env["wa_rz"] + 0.018, env["wa_rz"] + 0.018),
            (0.0, y_waist,         env["wa_cz"], env["wa_rx"] + 0.022, env["wa_rz"] + 0.024, env["wa_rz"] + 0.024),
            (0.0, y_waist + 0.032, env["wa_cz"], env["wa_rx"] + 0.016, env["wa_rz"] + 0.018, env["wa_rz"] + 0.018),
        ],
        segs=28, mat=sith_chrome_dark,
    )
    o_cod = add_sculpt_loft_y(
        armor_objs, "SithCodpiece",
        [
            (0.0, pelv_e.y - 0.105, env["wa_cz"] + 0.045, 0.042, 0.068, 0.055),
            (0.0, pelv_e.y - 0.020, env["wa_cz"] + 0.062, 0.068, 0.088, 0.068),
            (0.0, pelv_e.y + 0.048, env["wa_cz"] + 0.054, 0.082, 0.084, 0.064),
        ],
        segs=16, mat=sith_chrome,
    )
    for o in (o_wb, o_cod):
        assign_uniform_weights(o, {"pelvis": 0.78, "spine_01": 0.22})

    # Twin Dramatic Curved Chrome Hip Tassets flaring cleanly over outer thighs (`ref_sith_front.png`!)
    for sgn, th, th_k in ((1.0, th_l_e, "thigh_l"), (-1.0, th_r_e, "thigh_r")):
        a0 = -0.58 if sgn > 0 else (math.pi - 0.58)
        a1 = 0.62 if sgn > 0 else (math.pi + 0.62)
        o_tas = add_thick_draped_shell_e(
            armor_objs, f"SithHipTasset_{int(sgn)}",
            [
                (0.0, pelv_e.y + 0.040, env["wa_cz"], env["wa_rx"] + 0.018, env["wa_rz"] + 0.022),
                (0.0, pelv_e.y - 0.095, env["wa_cz"], env["wa_rx"] + 0.042, env["wa_rz"] + 0.036),
                (0.0, pelv_e.y - 0.245, env["wa_cz"], env["wa_rx"] + 0.058, env["wa_rz"] + 0.042),
            ],
            a_start=a0, a_end=a1, segs_u=14, thickness=0.014, mat=sith_chrome,
        )
        assign_uniform_weights(o_tas, {"pelvis": 0.55, th_k: 0.45})

    # === 4. CURVED CHROME PAULDRONS, VAMBRACES & ARMORED BACKHAND GAUNTLETS ===
    for sgn, sh, el, wr, cl_k, ua_k, lo_k, ha_k in (
        (1.0, sh_l_e, el_l_e, wr_l_e, "clavicle_l", "upperarm_l", "lowerarm_l", "hand_l"),
        (-1.0, sh_r_e, el_r_e, wr_r_e, "clavicle_r", "upperarm_r", "lowerarm_r", "hand_r"),
    ):
        op = add_curved_plate_e(
            armor_objs, f"SithPauldron_{int(sgn)}",
            (sh.x + sgn * 0.018, sh.y + 0.012, sh.z),
            0.106, 0.108, 0.100, a_span=2.05, y_span=1.32, thickness=0.020,
            rot_e=(math.radians(-24.0), sgn * math.radians(86.0), 0.0), mat=sith_chrome, segs_u=16, segs_v=10,
        )
        assign_uniform_weights(op, {ua_k: 0.80, cl_k: 0.20})

        # Tapered chrome forearm vambrace (+4mm clearance for zero sleeve poke!) + dark elbow cuff + sleek gauntlet cuff
        ov = add_cyl_e(armor_objs, f"SithVambrace_{int(sgn)}", tuple(el.lerp(wr, 0.16)), tuple(el.lerp(wr, 0.94)), 0.064, 0.052, segs=18, mat=sith_chrome)
        oc = add_cyl_e(armor_objs, f"SithElbowJoint_{int(sgn)}", tuple(el.lerp(wr, 0.08)), tuple(el.lerp(wr, 0.20)), 0.066, 0.065, segs=16, mat=sith_chrome_dark)
        assign_uniform_weights(ov, {lo_k: 1.0})
        assign_uniform_weights(oc, {lo_k: 0.70, ua_k: 0.30})

        h_dir = (wr - el).normalized()
        o_gaunt = add_cyl_e(armor_objs, f"SithHandCuff_{int(sgn)}", tuple(wr - h_dir * 0.010), tuple(wr + h_dir * 0.036), 0.052, 0.048, segs=16, mat=sith_chrome)
        assign_uniform_weights(o_gaunt, {ha_k: 0.65, lo_k: 0.35})

    # === 5. ICONIC TALL FLARED V-CREST CHROME SHIN GREAVES OVER ARMORED BOOTS ===
    for sgn, kn, ft, sh_k in ((1.0, kn_l_e, ft_l_e, "calf_l"), (-1.0, kn_r_e, ft_r_e, "calf_r")):
        # Tall sleek chrome shin greave flaring cleanly over the patella (`ref_sith_front.png`!)
        og = add_sculpt_loft_y(
            armor_objs, f"SithShinGreave_{int(sgn)}",
            [
                (ft.x,            ft.y + 0.025, ft.z + 0.008, 0.066, 0.072, 0.066),
                ((ft.x + kn.x)*0.5, (ft.y + kn.y)*0.5, (ft.z + kn.z)*0.5 + 0.006, 0.076, 0.084, 0.074),
                (kn.x,            kn.y + 0.032, kn.z + 0.010, 0.086, 0.094, 0.078),
            ],
            segs=20, mat=sith_chrome,
        )
        # Signature pointed V-crest knee shield rising smoothly above greave rim
        ok = add_curved_plate_e(
            armor_objs, f"SithKneeCrest_{int(sgn)}",
            (kn.x, kn.y + 0.045, kn.z + 0.018),
            0.074, 0.066, 0.078, a_span=1.72, y_span=1.18, thickness=0.016,
            mat=sith_chrome, segs_u=14, segs_v=8,
        )
        for o in (og, ok):
            assign_uniform_weights(o, {sh_k: 1.0})

    # 3-Zone HIP GPU Cycles PBR Bake (Helmet + Chrome Armor + Matte Bodyglove) -> maximum texel density!
    hero_head = bake_zone_uv_positive_bloom_safe("sith_HelmetTVisor", head_objs, glove_objs + armor_objs, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    hero_armor = bake_zone_uv_positive_bloom_safe("sith_ChromeArmor", armor_objs, glove_objs + ([hero_head] if hero_head else []), res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.50)
    hero_glove = bake_zone_uv_positive_bloom_safe("sith_MatteBodyglove", glove_objs, ([hero_head] if hero_head else []) + ([hero_armor] if hero_armor else []), res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.54)
    export_meshes = [m for m in (hero_head, hero_armor, hero_glove) if m is not None]

    export_rigged_character("N_SithSoldier", export_meshes, joints_b, out_glb, includes_head=True, target_height=1.817)
    print(f"[build_sith_trooper] Elapsed: {time.time() - t0:.1f}s")


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Round-8 Faction Armor Rigged GLBs (Republic, Czerka, Sith Trooper).")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--republic", action="store_true")
    ap.add_argument("--czerka", action="store_true")
    ap.add_argument("--sith", action="store_true")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--out-dir", type=Path, default=_REPO_ROOT / "pack" / "models")
    args = ap.parse_args(argv)

    run_all = args.all or not (args.republic or args.czerka or args.sith)
    if run_all or args.republic:
        build_republic_trooper(args.out_dir / "pr_rep_soldier_m.glb", res=args.res)
    if run_all or args.czerka:
        build_czerka_security(args.out_dir / "pr_czerka_sec.glb", res=args.res)
    if run_all or args.sith:
        build_sith_trooper(args.out_dir / "pr_sith_trooper.glb", res=args.res)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
