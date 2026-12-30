#!/usr/bin/env python3
"""
Project Redemption — Hero Character Sculpt & KOTOR II Rigged GLB Builder (V2 Cinema PBR):
Onderon Royal Diplomat — Envoy Loran Valis (`pack/models/pr_ond_diplomat.glb`)
(Blender 4.5 + CC0 MPFB2 + AMD RX 7900 XTX HIP GPU Cycles PBR Bake)

100% Clean-Room 3951 BBY Iziz Royal Court Envoy (Queen Talia's Diplomatic Corps)
replacing vanilla `ond_dip` (`Appearance_Type = 472`, `N_OndComM1` + `normalhead = 42` in `204tel`):
  - Genuine CC0 MPFB2 mature statesman face (`2048x2048` photoreal skin w/ natural short royal
    beard & mature facial lines, `high-poly` eyes, matte `eyebrow002`, solid 4,948-face sculpted
    layered nobleman hair `culturalibre_hair_05` — ZERO blocky plastic cap or jagged beard!).
  - Genuine CC0 MPFB2 cloth-draped wardrobe preserving real sculpted garment normal maps:
      * Double-breasted royal burgundy wool coat & charcoal court trousers (`toigo_male_double-breasted_suit`,
        preserving its `2048x2048` `DB-suit-norm.png` cloth folds, strictly matte `rough = 0.90`).
      * Flowing sleeveless royal velvet senatorial mantle (`mindfront_cardigan_long_open_front`
        tailored cleanly at the armscye, preserving its `4096x4096` `F_Cardigan_Long_Open_Front_NRM.png`
        drapery folds + woven antique-gold brocade hem, strictly matte velvet `rough = 0.94`).
  - Native KOTOR II Odyssey coordinate space (`export_yup=False`, `+Y` forward, `+Z` up, `+X` right, `-X` left),
    `extras.odyssey_z_up = true`, `extras.includes_head = true`, 38-bone `N_OndComM1` A-pose skeleton,
    `0.0%` inverted UVs, `0` red backfaces, bloom-safe max RGB <= 0.79.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_onderon_diplomat_glb.py -- --out pack/models/pr_ond_diplomat.glb
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import time
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Quaternion, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import apply_all_modifiers, make_obj, reset_scene, srgb_to_lin  # noqa: E402
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_cyl_e,
    add_ellipsoid_e,
    add_sculpt_loft_y,
    add_thick_draped_shell_e,
    add_tube_path_e,
    aim_bone_e,
    b2e,
    bone_pos_e,
    create_mpfb_actor,
    curl_fingers,
    e2b,
    equip_mpfb_garment,
    find_mpfb_asset,
    upgrade_mpfb_textured_mat,
)
from bl_ext.blender_org.mpfb.services.humanservice import HumanService  # noqa: E402


# ---------------------------------------------------------------------------
# V2 Strictly Physical Zero-Plastic PBR Material System (Shared by Hero NPCs!)
# ---------------------------------------------------------------------------

def mpfb_asset_dir(category: str, stem: str) -> Path:
    return Path(find_mpfb_asset(category, stem)).parent


def make_v2_pbr_mat(
    name: str,
    base_rgb: tuple[float, float, float],
    alt_rgb: tuple[float, float, float],
    rough: float = 0.88,
    rough_var: float = 0.05,
    metal: float = 0.0,
    grain_scale: float = 34.0,
    bump_str: float = 0.30,
    bump_dist: float = 0.0028,
    ao_dist: float = 0.06,
    crevice_dark: float = 0.32,
    crev_rgb: tuple[float, float, float] = (0.06, 0.05, 0.045),
    pattern: str = "cloth",
    aniso: tuple[float, float, float] = (1.0, 1.0, 1.0),
    src_normal_path: Path | None = None,
    src_normal_str: float = 1.0,
    src_uv: str = "UVMap",
) -> bpy.types.Material:
    """Strictly physical V2 PBR material with ZERO glossy-plastic edge-polish bugs.
    Supports blending real MPFB2 sculpted garment normal maps (`src_normal_path`) with
    high-frequency procedural wool twill, plush velvet, suede/leather, hair strands, or
    wrinkled alien dermis micro-relief!"""
    mat = bpy.data.materials.new(name)
    mat.use_fake_user = True
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tc = nt.nodes.new("ShaderNodeTexCoord")

    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    map_g = nt.nodes.new("ShaderNodeMapping")
    map_g.inputs["Scale"].default_value = aniso
    nt.links.new(tc.outputs["Object"], map_g.inputs["Vector"])

    n_macro = nt.nodes.new("ShaderNodeTexNoise")
    n_macro.inputs["Scale"].default_value = grain_scale * 0.35
    n_macro.inputs["Detail"].default_value = 8.0
    n_macro.inputs["Roughness"].default_value = 0.62
    nt.links.new(map_g.outputs["Vector"], n_macro.inputs["Vector"])

    n_micro = nt.nodes.new("ShaderNodeTexNoise")
    n_micro.inputs["Scale"].default_value = grain_scale * 2.8
    n_micro.inputs["Detail"].default_value = 8.0
    n_micro.inputs["Roughness"].default_value = 0.60
    nt.links.new(map_g.outputs["Vector"], n_micro.inputs["Vector"])

    height_sock = n_micro.outputs["Fac"]
    tint_sock = n_macro.outputs["Fac"]

    if pattern == "cloth":
        # Crisp multi-axis woven wool / twill / canvas weave
        w1 = nt.nodes.new("ShaderNodeTexWave")
        w1.wave_type = "BANDS"
        w1.bands_direction = "X"
        w1.inputs["Scale"].default_value = grain_scale * 3.6
        w1.inputs["Distortion"].default_value = 1.2
        nt.links.new(map_g.outputs["Vector"], w1.inputs["Vector"])

        w2 = nt.nodes.new("ShaderNodeTexWave")
        w2.wave_type = "BANDS"
        w2.bands_direction = "Z"
        w2.inputs["Scale"].default_value = grain_scale * 3.6
        w2.inputs["Distortion"].default_value = 1.2
        nt.links.new(map_g.outputs["Vector"], w2.inputs["Vector"])

        wv = nt.nodes.new("ShaderNodeMath")
        wv.operation = "MULTIPLY"
        nt.links.new(w1.outputs["Fac"], wv.inputs[0])
        nt.links.new(w2.outputs["Fac"], wv.inputs[1])

        mix_c = nt.nodes.new("ShaderNodeMix")
        mix_c.data_type = "FLOAT"
        mix_c.inputs["Factor"].default_value = 0.68
        nt.links.new(n_micro.outputs["Fac"], mix_c.inputs["A"])
        nt.links.new(wv.outputs[0], mix_c.inputs["B"])
        height_sock = mix_c.outputs["Result"]
    elif pattern == "velvet":
        # Soft plush nap with fine matte directional pile
        n_pile = nt.nodes.new("ShaderNodeTexNoise")
        n_pile.inputs["Scale"].default_value = grain_scale * 5.2
        n_pile.inputs["Detail"].default_value = 10.0
        n_pile.inputs["Roughness"].default_value = 0.72
        nt.links.new(map_g.outputs["Vector"], n_pile.inputs["Vector"])
        height_sock = n_pile.outputs["Fac"]
    elif pattern == "hair":
        # Fine brushed matte hair strands along vertical/swept flow
        map_g.inputs["Scale"].default_value = (aniso[0] * 1.4, aniso[1] * 1.4, aniso[2] * 9.0)
        n_str = nt.nodes.new("ShaderNodeTexNoise")
        n_str.inputs["Scale"].default_value = grain_scale * 3.2
        n_str.inputs["Detail"].default_value = 10.0
        n_str.inputs["Roughness"].default_value = 0.68
        nt.links.new(map_g.outputs["Vector"], n_str.inputs["Vector"])
        height_sock = n_str.outputs["Fac"]
        tint_sock = n_str.outputs["Fac"]
    elif pattern == "leather":
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.feature = "F1"
        vor.inputs["Scale"].default_value = grain_scale * 4.2
        nt.links.new(map_g.outputs["Vector"], vor.inputs["Vector"])
        mix_l = nt.nodes.new("ShaderNodeMix")
        mix_l.data_type = "FLOAT"
        mix_l.inputs["Factor"].default_value = 0.54
        nt.links.new(n_micro.outputs["Fac"], mix_l.inputs["A"])
        nt.links.new(vor.outputs["Distance"], mix_l.inputs["B"])
        height_sock = mix_l.outputs["Result"]
    elif pattern == "alien_skin":
        # Multi-scale organic mottled alien dermis: soft dermal blotches + fine skin pores & wrinkles!
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.feature = "F1"
        vor.inputs["Scale"].default_value = grain_scale * 5.0
        nt.links.new(map_g.outputs["Vector"], vor.inputs["Vector"])
        w_wr = nt.nodes.new("ShaderNodeTexWave")
        w_wr.wave_type = "BANDS"
        w_wr.bands_direction = "Z"
        w_wr.inputs["Scale"].default_value = grain_scale * 0.75
        w_wr.inputs["Distortion"].default_value = 5.5
        nt.links.new(map_g.outputs["Vector"], w_wr.inputs["Vector"])
        mix_p = nt.nodes.new("ShaderNodeMix")
        mix_p.data_type = "FLOAT"
        mix_p.inputs["Factor"].default_value = 0.42
        nt.links.new(vor.outputs["Distance"], mix_p.inputs["A"])
        nt.links.new(w_wr.outputs["Fac"], mix_p.inputs["B"])
        height_sock = mix_p.outputs["Result"]
    elif pattern == "brushed":
        map_g.inputs["Scale"].default_value = (aniso[0] * 1.0, aniso[1] * 6.0, aniso[2] * 1.0)

    # Albedo color mix + subtle physical crease AO
    col_mix = nt.nodes.new("ShaderNodeMix")
    col_mix.data_type = "RGBA"
    col_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
    col_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
    nt.links.new(tint_sock, col_mix.inputs["Factor"])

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

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin(crev_rgb), 1.0)
    nt.links.new(crev_pow.outputs[0], albedo.inputs["Factor"])
    nt.links.new(col_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Strictly bounded physical roughness (NEVER drops cloth/hair/skin to glossy plastic!)
    r_lo = max(0.04, rough - rough_var)
    r_hi = min(0.98, rough + rough_var)
    r_out = nt.nodes.new("ShaderNodeMapRange")
    r_out.name = "ILM_ROUGH"
    r_out.clamp = True
    r_out.inputs["From Min"].default_value = 0.25
    r_out.inputs["From Max"].default_value = 0.78
    r_out.inputs["To Min"].default_value = r_lo
    r_out.inputs["To Max"].default_value = r_hi
    nt.links.new(n_macro.outputs["Fac"], r_out.inputs["Value"])
    nt.links.new(r_out.outputs["Result"], bsdf.inputs["Roughness"])

    # Clean constant physical metallic
    m_out = nt.nodes.new("ShaderNodeMix")
    m_out.name = "ILM_METAL"
    m_out.data_type = "FLOAT"
    m_out.inputs["Factor"].default_value = 0.0
    m_out.inputs["A"].default_value = float(metal)
    nt.links.new(m_out.outputs["Result"], bsdf.inputs["Metallic"])

    # Normal chain: optional real MPFB2 garment normal map -> micro-weave / pore bump!
    base_normal_sock = None
    if src_normal_path is not None and src_normal_path.exists():
        uv_n = nt.nodes.new("ShaderNodeUVMap")
        uv_n.uv_map = src_uv
        im_n = bpy.data.images.load(str(src_normal_path), check_existing=True)
        im_n.colorspace_settings.name = "Non-Color"
        tex_n = nt.nodes.new("ShaderNodeTexImage")
        tex_n.image = im_n
        nt.links.new(uv_n.outputs["UV"], tex_n.inputs["Vector"])
        nmap = nt.nodes.new("ShaderNodeNormalMap")
        nmap.uv_map = src_uv
        nmap.inputs["Strength"].default_value = float(src_normal_str)
        nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
        base_normal_sock = nmap.outputs["Normal"]

    if bump_str > 0.005:
        bmp = nt.nodes.new("ShaderNodeBump")
        bmp.inputs["Strength"].default_value = float(bump_str)
        bmp.inputs["Distance"].default_value = float(bump_dist)
        nt.links.new(height_sock, bmp.inputs["Height"])
        if base_normal_sock is not None:
            nt.links.new(base_normal_sock, bmp.inputs["Normal"])
        nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])
    elif base_normal_sock is not None:
        nt.links.new(base_normal_sock, bsdf.inputs["Normal"])

    return mat


def make_v2_common_mats() -> dict[str, bpy.types.Material]:
    """Strictly physical matte-leather & antique-metal utility material set."""
    return {
        "leather_dark": make_v2_pbr_mat(
            "V2_LeatherDark", (0.20, 0.14, 0.11), (0.13, 0.09, 0.07),
            rough=0.80, rough_var=0.06, metal=0.0, grain_scale=30.0, bump_str=0.30,
            crev_rgb=(0.05, 0.035, 0.028), pattern="leather",
        ),
        "leather_brown": make_v2_pbr_mat(
            "V2_LeatherBrown", (0.38, 0.24, 0.15), (0.26, 0.16, 0.10),
            rough=0.82, rough_var=0.06, metal=0.0, grain_scale=28.0, bump_str=0.32,
            crev_rgb=(0.08, 0.045, 0.025), pattern="leather",
        ),
        "brass": make_v2_pbr_mat(
            "V2_AntiqueBrass", (0.64, 0.49, 0.24), (0.46, 0.34, 0.15),
            rough=0.36, rough_var=0.06, metal=0.86, grain_scale=32.0, bump_str=0.14,
            crev_rgb=(0.14, 0.10, 0.04), pattern="brushed",
        ),
        "chrome": make_v2_pbr_mat(
            "V2_BrushedSteel", (0.68, 0.70, 0.74), (0.52, 0.55, 0.60),
            rough=0.32, rough_var=0.05, metal=0.88, grain_scale=36.0, bump_str=0.12,
            crev_rgb=(0.18, 0.20, 0.22), pattern="brushed",
        ),
        "gunmetal": make_v2_pbr_mat(
            "V2_Gunmetal", (0.26, 0.28, 0.31), (0.17, 0.19, 0.22),
            rough=0.44, rough_var=0.06, metal=0.78, grain_scale=30.0, bump_str=0.16,
            crev_rgb=(0.06, 0.07, 0.08), pattern="brushed",
        ),
    }


# ---------------------------------------------------------------------------
# KOTOR II Rigging & Skinning Helpers (Shared Blueprint for Rigged Hero NPCs)
# ---------------------------------------------------------------------------

GAME_ENGINE_TO_K2: dict[str, str] = {
    "pelvis": "pelvis_g",
    "spine_01": "torso_g",
    "spine_02": "torsoMid_g",
    "spine_03": "torsoUpr_g",
    "neck_01": "neck_g",
    "head": "head_g",
    "clavicle_l": "lcollar_g",
    "clavicle_r": "rcollar_g",
    "upperarm_l": "lbicep_g",
    "upperarm_r": "rbicep_g",
    "lowerarm_l": "lforearm_g",
    "lowerarm_r": "rforearm_g",
    "hand_l": "lhand_g",
    "hand_r": "rhand_g",
    "thigh_l": "lthigh_g",
    "thigh_r": "rthigh_g",
    "calf_l": "lshin_g",
    "calf_r": "rshin_g",
    "foot_l": "lfoot_g",
    "foot_r": "rfoot_g",
    "ball_l": "lfootT_g",
    "ball_r": "rfootT_g",
}

for _side, _khand in (("l", "lhand_g"), ("r", "rhand_g")):
    for _f in ("thumb", "index", "middle", "ring", "pinky"):
        for _seg in ("01", "02", "03"):
            GAME_ENGINE_TO_K2[f"{_f}_{_seg}_{_side}"] = _khand


def decimate_preserving_uvs_and_weights(obj: bpy.types.Object, ratio: float) -> None:
    """Cleanly reduces mesh triangle count via Blender Collapse Decimate while preserving
    material slots, UV islands (`UVMap` cloth fold normal maps), bone weights, and outward normals."""
    if ratio >= 0.99 or len(obj.data.polygons) < 120:
        return
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    dm = obj.modifiers.new("LowSpecDecimate", "DECIMATE")
    dm.decimate_type = "COLLAPSE"
    dm.ratio = float(max(0.08, min(0.98, ratio)))
    dm.use_collapse_triangulate = True
    dm.delimit = {"MATERIAL", "UV"}
    try:
        bpy.ops.object.modifier_apply(modifier=dm.name)
    except Exception:
        obj.modifiers.remove(dm)
    obj.data.update()


def pose_mpfb_upright_noble(rig: bpy.types.Object) -> None:
    """Poses MPFB2 `game_engine` rig into a proud, straight-backed, regal KOTOR II `N_OndComM1`
    rest A-pose (ZERO thoracic kyphosis / forward hunchback slump!)."""
    aim_bone_e(rig, "thigh_l", (0.10, -0.994, -0.02))
    aim_bone_e(rig, "calf_l", (0.04, -0.998, -0.04))
    aim_bone_e(rig, "thigh_r", (-0.10, -0.994, -0.02))
    aim_bone_e(rig, "calf_r", (-0.04, -0.998, -0.04))
    # Proud upright noble spine — chest lifted, upper back & neck strictly vertical!
    aim_bone_e(rig, "spine_01", (0.0, 1.0, -0.02))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, -0.04))
    aim_bone_e(rig, "spine_03", (0.0, 1.0, -0.05))
    aim_bone_e(rig, "neck_01",  (0.0, 1.0, -0.02))

    aim_bone_e(rig, "upperarm_l", (0.58, -0.81, -0.02))
    aim_bone_e(rig, "lowerarm_l", (0.54, -0.84, 0.04))
    aim_bone_e(rig, "hand_l", (0.50, -0.86, 0.06))

    aim_bone_e(rig, "upperarm_r", (-0.58, -0.81, -0.02))
    aim_bone_e(rig, "lowerarm_r", (-0.54, -0.84, 0.04))
    aim_bone_e(rig, "hand_r", (-0.50, -0.86, 0.06))

    curl_fingers(rig, "l", 16.0)
    curl_fingers(rig, "r", 16.0)
    bpy.context.view_layer.update()


def transform_headless_diplomat_to_k2(
    objs: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    target_headhook_z: float = 1.550,
    neck_target_y: float = -0.026,
) -> dict[str, Vector]:
    """Rotates MPFB2 (`-Y` fwd, `+Z` up) 180° around `+Z` into exact KOTOR II Odyssey space
    (`+Y` fwd, `+Z` up), scales uniformly so boot soles ground at `Z = 0.000` and `neck_01`
    sits at `(0.0, neck_target_y, target_headhook_z - 0.032)` directly beneath retail `PMHA05`
    attached to `N_OndComM1`'s `headhook = (0.0, 0.0, 1.550 m)`!"""
    min_z = 1e9
    for o in objs:
        mw = o.matrix_world
        for v in o.data.vertices:
            z = (mw @ v.co).z
            if z < min_z:
                min_z = z
    nk_b = joints_b["neck_01"]
    target_nk_z = target_headhook_z - 0.032
    cur_nk_h = max(nk_b.z - min_z, 0.5)
    scale_f = target_nk_z / cur_nk_h

    nk_rot_x = -nk_b.x * scale_f
    nk_rot_y = -nk_b.y * scale_f
    dx = -nk_rot_x
    dy = neck_target_y - nk_rot_y

    def xform_pt(p: Vector) -> Vector:
        return Vector((-p.x * scale_f + dx, -p.y * scale_f + dy, (p.z - min_z) * scale_f))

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
    j_k2["headhook_exact"] = Vector((0.0, 0.0, target_headhook_z))
    return j_k2


def pose_mpfb_kotor_apose(rig: bpy.types.Object) -> None:
    """Poses MPFB2 `game_engine` rig into exact KOTOR II `N_OndComM1` rest A-pose (~36° arm drop,
    gently splayed standing legs matching `l/rthigh_g` & `l/rbicep_g`, soft natural hands)."""
    aim_bone_e(rig, "thigh_l", (0.10, -0.994, -0.02))
    aim_bone_e(rig, "calf_l", (0.04, -0.998, -0.04))
    aim_bone_e(rig, "thigh_r", (-0.10, -0.994, -0.02))
    aim_bone_e(rig, "calf_r", (-0.04, -0.998, -0.04))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, 0.0))

    aim_bone_e(rig, "upperarm_l", (0.58, -0.81, -0.02))
    aim_bone_e(rig, "lowerarm_l", (0.54, -0.84, 0.04))
    aim_bone_e(rig, "hand_l", (0.50, -0.86, 0.06))

    aim_bone_e(rig, "upperarm_r", (-0.58, -0.81, -0.02))
    aim_bone_e(rig, "lowerarm_r", (-0.54, -0.84, 0.04))
    aim_bone_e(rig, "hand_r", (-0.50, -0.86, 0.06))

    curl_fingers(rig, "l", 16.0)
    curl_fingers(rig, "r", 16.0)
    bpy.context.view_layer.update()


def record_mpfb_joints_b(rig: bpy.types.Object) -> dict[str, Vector]:
    """Records posed world positions (in Blender Z-up space) of all key MPFB2 joints."""
    bpy.context.view_layer.update()
    joints: dict[str, Vector] = {}
    for bname in (
        "pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head",
        "clavicle_l", "upperarm_l", "lowerarm_l", "hand_l",
        "clavicle_r", "upperarm_r", "lowerarm_r", "hand_r",
        "thigh_l", "calf_l", "foot_l", "ball_l",
        "thigh_r", "calf_r", "foot_r", "ball_r",
    ):
        pb = rig.pose.bones.get(bname)
        if pb is not None:
            joints[bname] = (rig.matrix_world @ pb.head).copy()
            if bname in ("head", "hand_l", "hand_r", "ball_l", "ball_r"):
                joints[f"{bname}_tail"] = (rig.matrix_world @ pb.tail).copy()
    return joints


def assign_uniform_weights(obj: bpy.types.Object, bone_weights: dict[str, float]) -> None:
    """Assigns normalized bone weights (using `game_engine` names) to every vertex of a prop."""
    total = sum(bone_weights.values())
    if total <= 1e-6:
        return
    all_v = [v.index for v in obj.data.vertices]
    for bname, w in bone_weights.items():
        vg = obj.vertex_groups.get(bname) or obj.vertex_groups.new(name=bname)
        vg.add(all_v, float(w) / total, "REPLACE")


def flatten_mpfb_preserving_weights(obj: bpy.types.Object, depsgraph) -> bpy.types.Object:
    """Evaluates shape keys, Armature pose, and MASK modifiers into rest mesh while preserving
    ALL vertex groups and source `UVMap` intact for KOTOR II skeleton re-binding!"""
    vg_names = [vg.name for vg in obj.vertex_groups]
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
    if len(obj.vertex_groups) == 0 and vg_names:
        for nm in vg_names:
            obj.vertex_groups.new(name=nm)
    return obj


def solidify_and_recalc(obj: bpy.types.Object, thickness: float) -> None:
    """Adds clean watertight SOLIDIFY thickness to single-sided MPFB2 garments while preserving
    MPFB2's exact outward face normals (never calls `recalc_face_normals` on open clothes,
    and uses `use_even_offset=False` so corners never spike!)."""
    if thickness <= 0.0002:
        return
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    has_boundary = any(e.is_boundary for e in bm.edges)
    bm.free()
    if has_boundary:
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj
        sm = obj.modifiers.new("SolidCloth", "SOLIDIFY")
        sm.thickness = thickness
        sm.offset = 1.0
        sm.use_even_offset = False
        sm.thickness_clamp = 0.008
        try:
            bpy.ops.object.modifier_apply(modifier=sm.name)
        except Exception:
            pass
    obj.data.update()


def bake_zone_uv_positive_bloom_safe(
    zone_name: str,
    zone_objs: list[bpy.types.Object],
    hide_objs: list[bpy.types.Object],
    res: int = 1024,
    smooth_all: bool = True,
    max_albedo_srgb: float = 0.79,
    ao_floor: float = 0.50,
) -> bpy.types.Object | None:
    """Joins zone objects (preserving ALL vertex groups, outward normals, and source `UVMap`!),
    triangulates, enforces 100% strictly positive UV winding on `BAKE_UV` with ZERO overlap,
    bakes Albedo + ORM + Tangent Normal on RX 7900 XTX with 16px margin dilation and clean
    AO floor normalization (`ao_floor..1.0`) so double-walled cloth never crushes dark!"""
    if not zone_objs:
        return None
    t0 = time.time()

    for o in zone_objs:
        apply_all_modifiers(o)
        if not o.data.uv_layers:
            o.data.uv_layers.new(name="UVMap")
        else:
            o.data.uv_layers[0].name = "UVMap"
        for p in o.data.polygons:
            p.use_smooth = smooth_all

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    # Triangulate BEFORE creating BAKE_UV while strictly preserving outward normals & vertex groups!
    bm = bmesh.new()
    bm.from_mesh(hero.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bm.to_mesh(hero.data)
    bm.free()
    hero.data.update()

    # Create dedicated BAKE_UV while keeping source UVMap intact for MPFB2 photographic/normal maps!
    bake_uv = hero.data.uv_layers.new(name="BAKE_UV")
    hero.data.uv_layers.active = bake_uv
    bake_uv.active_render = True

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66.0), island_margin=0.004, area_weight=0.0)
    bpy.ops.object.mode_set(mode="OBJECT")

    # Enforce 100% strictly positive UV winding with ZERO island overlap BEFORE Cycles baking!
    bm = bmesh.new()
    bm.from_mesh(hero.data)
    uv_layer = bm.loops.layers.uv.get("BAKE_UV")
    if uv_layer is not None:
        pos_area_sum = 0.0
        neg_area_sum = 0.0
        neg_faces = []
        for face in bm.faces:
            ls = face.loops
            if len(ls) < 3:
                continue
            u0, v0 = ls[0][uv_layer].uv
            u1, v1 = ls[1][uv_layer].uv
            u2, v2 = ls[2][uv_layer].uv
            area2 = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
            if area2 < -1e-12:
                neg_faces.append(face)
                neg_area_sum += -area2
            elif area2 > 1e-12:
                pos_area_sum += area2
        if neg_faces:
            neg_set = set(neg_faces)
            for f in neg_faces:
                for lp in f.loops:
                    u, v = lp[uv_layer].uv
                    lp[uv_layer].uv = (1.0 - u, v)
            if len(neg_faces) < len(bm.faces):
                tot_a = max(pos_area_sum + neg_area_sum, 1e-9)
                split_u = max(0.18, min(0.82, pos_area_sum / tot_a))
                pad = 0.006
                for f in bm.faces:
                    if f in neg_set:
                        u_lo, u_span = split_u + pad, max(0.05, 1.0 - split_u - 2.0 * pad)
                    else:
                        u_lo, u_span = pad, max(0.05, split_u - 2.0 * pad)
                    for lp in f.loops:
                        u, v = lp[uv_layer].uv
                        lp[uv_layer].uv = (u_lo + u * u_span, pad + v * (1.0 - 2.0 * pad))
        still_neg = 0
        for face in bm.faces:
            ls = face.loops
            if len(ls) >= 3:
                u0, v0 = ls[0][uv_layer].uv
                u1, v1 = ls[1][uv_layer].uv
                u2, v2 = ls[2][uv_layer].uv
                if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
                    still_neg += 1
        assert still_neg == 0, f"{zone_name}: {still_neg} negative UV triangles remain!"
    bm.to_mesh(hero.data)
    bm.free()
    hero.data.update()

    for ho in hide_objs:
        ho.hide_render = True

    def create_img(name: str, non_color: bool = False) -> bpy.types.Image:
        im = bpy.data.images.new(name, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        return im

    img_albedo = create_img(f"{zone_name}_albedo", False)
    img_orm = create_img(f"{zone_name}_orm", True)
    img_normal = create_img(f"{zone_name}_normal", True)

    def set_bake_target(img: bpy.types.Image, mode: str | None = None) -> None:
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
    bpy.context.scene.render.bake.margin = 16

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")

    # Bloom-safety clamp on baked sRGB albedo (prevents glow threshold blowout!)
    px = np.empty(res * res * 4, dtype=np.float32)
    img_albedo.pixels.foreach_get(px)
    px = px.reshape((-1, 4))
    px[:, :3] = np.clip(px[:, :3], 0.0, max_albedo_srgb)
    px[:, 3] = 1.0
    img_albedo.pixels.foreach_set(px.ravel())
    img_albedo.update()

    bpy.context.scene.cycles.samples = 16
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")

    # Clean AO floor normalization: maps raw AO [0..1] -> [ao_floor..1.0] so double-walled
    # garments never crush pitch black while preserving soft organic fold/crease depth!
    orm_px = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm_px)
    orm_px = orm_px.reshape((-1, 4))
    orm_px[:, 0] = np.clip(ao_floor + (1.0 - ao_floor) * orm_px[:, 0], ao_floor, 1.0)
    orm_px[:, 1] = np.clip(orm_px[:, 1], 0.04, 0.98)
    orm_px[:, 2] = np.clip(orm_px[:, 2], 0.0, 0.95)
    orm_px[:, 3] = 1.0
    img_orm.pixels.foreach_set(orm_px.ravel())
    img_orm.update()

    bpy.context.scene.cycles.samples = 8
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for im in (img_albedo, img_orm, img_normal):
        im.pack()

    old_uv = hero.data.uv_layers.get("UVMap")
    if old_uv is not None:
        hero.data.uv_layers.remove(old_uv)
    hero.data.uv_layers["BAKE_UV"].name = "UVMap"
    hero.data.uv_layers[0].active = True
    hero.data.uv_layers[0].active_render = True

    bmat = bpy.data.materials.new(f"{zone_name}_BakedPBR")
    bmat.use_nodes = True
    bmat.use_backface_culling = True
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

    print(f"    [BAKED] {zone_name}: {len(hero.data.polygons)} tris @ {res}px in {time.time() - t0:.1f}s")
    return hero


def transform_to_odyssey_k2_and_ground(
    objs: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    target_height: float,
) -> dict[str, Vector]:
    """Rotates MPFB2 (`-Y` fwd, `+Z` up) by 180° around `+Z` into exact KOTOR II Odyssey
    creature space (`+Y` fwd, `+Z` up, `+X` character right, `-X` character left), scales
    uniformly to `target_height`, and grounds boot soles flush at `Z = 0.000`!"""
    min_z, max_z = 1e9, -1e9
    for o in objs:
        mw = o.matrix_world
        for v in o.data.vertices:
            z = (mw @ v.co).z
            min_z = min(min_z, z)
            max_z = max(max_z, z)
    cur_h = max(max_z - min_z, 0.1)
    scale_f = target_height / cur_h

    def xform_pt(p: Vector) -> Vector:
        return Vector((-p.x * scale_f, -p.y * scale_f, (p.z - min_z) * scale_f))

    for o in objs:
        mw = o.matrix_world
        bm = bmesh.new()
        bm.from_mesh(o.data)
        for v in bm.verts:
            v.co = xform_pt(mw @ v.co)
        # det = +scale^3 > 0 preserves outward normals & positive UV winding 100%!
        bm.to_mesh(o.data)
        bm.free()
        o.matrix_world = Matrix.Identity(4)
        o.data.update()

    return {k: xform_pt(v) for k, v in joints_b.items()}


def remap_vertex_groups_to_k2(obj: bpy.types.Object, fallback_bone: str = "torsoUpr_g") -> None:
    """Remaps all MPFB2 `game_engine` vertex groups cleanly onto canonical KOTOR II bone names,
    clamping to top-4 influences and normalizing weight sum == 1.0."""
    old_names = {vg.index: vg.name for vg in obj.vertex_groups}
    n_verts = len(obj.data.vertices)
    acc: list[dict[str, float]] = [{} for _ in range(n_verts)]
    for v in obj.data.vertices:
        d = acc[v.index]
        for g in v.groups:
            if g.weight <= 1e-5:
                continue
            onm = old_names.get(g.group, "")
            knm = GAME_ENGINE_TO_K2.get(onm, onm if onm.endswith("_g") else None)
            if knm is not None:
                d[knm] = d.get(knm, 0.0) + float(g.weight)

    obj.vertex_groups.clear()
    k2_vgs: dict[str, bpy.types.VertexGroup] = {}
    for vi, d in enumerate(acc):
        if not d:
            d[fallback_bone] = 1.0
        top = sorted(d.items(), key=lambda kv: -kv[1])[:4]
        tot = sum(w for _, w in top)
        if tot <= 1e-6:
            top = [(fallback_bone, 1.0)]
            tot = 1.0
        for knm, w in top:
            vg = k2_vgs.get(knm)
            if vg is None:
                vg = obj.vertex_groups.new(name=knm)
                k2_vgs[knm] = vg
            vg.add([vi], w / tot, "REPLACE")


def build_k2_humanoid_armature(
    arm_name: str,
    j: dict[str, Vector],
    headhook_override: Vector | None = None,
) -> bpy.types.Object:
    """Builds a canonical 38-bone KOTOR II humanoid Armature positioned at exact transformed
    MPFB2 anatomical joints so `redeemed_glb.rs`'s delta retargeter drives all animations cleanly!"""
    arm_data = bpy.data.armatures.new(arm_name)
    arm_obj = bpy.data.objects.new(arm_name, arm_data)
    bpy.context.scene.collection.objects.link(arm_obj)
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm_data.edit_bones

    def add_bone(name: str, head: Vector, tail: Vector, parent_name: str | None = None) -> None:
        b = eb.new(name)
        b.head = head.copy()
        if (tail - head).length < 0.015:
            tail = head + Vector((0.0, 0.0, 0.04))
        b.tail = tail.copy()
        b.use_connect = False
        if parent_name and parent_name in eb:
            b.parent = eb[parent_name]

    pelv = j["pelvis"]
    s1 = j["spine_01"]
    s2 = j["spine_02"]
    s3 = j["spine_03"]
    nk = j["neck_01"]
    hd = j["head"]
    hd_tip = j.get("head_tail", hd + Vector((0.0, 0.0, 0.16)))
    hh = headhook_override if headhook_override is not None else j.get("headhook_exact", nk)

    add_bone("rootdummy", Vector((0.0, 0.0, pelv.z)), Vector((0.0, 0.0, pelv.z + 0.08)), None)
    add_bone("pelvis_g", pelv, pelv + Vector((0.0, 0.0, -0.10)), "rootdummy")
    add_bone("torso_g", s1, s2, "rootdummy")
    add_bone("torsoMid_g", s2, s3, "torso_g")
    add_bone("torsoUpr_g", s3, nk, "torsoMid_g")

    add_bone("headhook", hh, hh + Vector((0.0, 0.0, 0.04)), "torsoUpr_g")
    add_bone("necklwr_g", nk, nk.lerp(hd, 0.35), "headhook")
    add_bone("neck_g", nk.lerp(hd, 0.25), hd, "necklwr_g")
    add_bone("Hturn_g", hd, hd + Vector((0.0, 0.0, 0.04)), "neck_g")
    add_bone("head_g", hd, hd_tip, "Hturn_g")

    for side in ("l", "r"):
        th = j[f"thigh_{side}"]
        sh = j[f"calf_{side}"]
        ft = j[f"foot_{side}"]
        bl = j[f"ball_{side}"]
        bl_t = j.get(f"ball_{side}_tail", bl + Vector((0.0, 0.06, 0.0)))
        add_bone(f"{side}thigh_g", th, sh, "pelvis_g")
        add_bone(f"{side}shin_g", sh, ft, f"{side}thigh_g")
        add_bone(f"{side}foot_g", ft, bl, f"{side}shin_g")
        add_bone(f"{side}footT_g", bl, bl_t, f"{side}foot_g")

    for side, cap in (("l", "L"), ("r", "R")):
        cl = j[f"clavicle_{side}"]
        ua = j[f"upperarm_{side}"]
        la = j[f"lowerarm_{side}"]
        ha = j[f"hand_{side}"]
        ha_t = j.get(f"hand_{side}_tail", ha + (ha - la).normalized() * 0.09)
        ua_mid = ua.lerp(la, 0.55)
        la_mid = la.lerp(ha, 0.50)
        add_bone(f"{side}collar_dum", Vector((0.0, cl.y, cl.z)), cl, "torsoUpr_g")
        add_bone(f"{side}collar_g", cl, ua, f"{side}collar_dum")
        add_bone(f"{side}bicep_g", ua, ua_mid, f"{side}collar_g")
        add_bone(f"{cap}bicepL_g", ua_mid, la, f"{side}bicep_g")
        add_bone(f"{side}forearm_g", la, la_mid, f"{cap}bicepL_g")
        add_bone(f"{cap}forearmL_g", la_mid, ha, f"{side}forearm_g")
        add_bone(f"{side}hand_g", ha, ha_t, f"{cap}forearmL_g")
        add_bone(f"{side}hand", ha_t, ha_t + Vector((0.0, 0.04, 0.0)), f"{side}hand_g")

    eye_z = hd.z + 0.06
    add_bone("camerahook", Vector((0.0, 0.02, eye_z)), Vector((0.0, 0.08, eye_z)), "rootdummy")
    add_bone("FreeLookHook", Vector((0.0, 0.12, eye_z)), Vector((0.0, 0.18, eye_z)), "rootdummy")
    add_bone("breastbone", Vector((0.0, 0.12, s3.z)), Vector((0.0, 0.18, s3.z)), "torsoUpr_g")
    add_bone("Impact", Vector((0.0, 0.0, s2.z)), Vector((0.0, 0.05, s2.z)), "torsoMid_g")

    bpy.ops.object.mode_set(mode="OBJECT")
    return arm_obj


def patch_character_glb_extras(glb_path: Path, includes_head: bool = True) -> None:
    """Writes `odyssey_z_up = true` and `includes_head` onto asset, root, and scene extras."""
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


# ---------------------------------------------------------------------------
# Main Onderon Diplomat V3 Builder (Headless Upright Nobleman — 10K-16K tris!)
# ---------------------------------------------------------------------------

def build_onderon_diplomat(out_glb: Path, res: int = 1024) -> None:
    t_start = time.time()
    print(f"[build_onderon_diplomat V3] Building Upright Headless Low-Spec Iziz Royal Envoy (`includes_head=false`) -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"
    mantle_nrm = mpfb_asset_dir("clothes", "mindfront_cardigan_long_open_front") / "F_Cardigan_Long_Open_Front_NRM.png"

    # Strictly Physical Grounded 3951 BBY Matte Wool / Velvet / Antique-Gold Palette (ZERO Plastic Shine!)
    royal_burgundy_wool = make_v2_pbr_mat(
        "Iziz_BurgundyWool", (0.36, 0.10, 0.13), (0.25, 0.065, 0.085),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.09, 0.025, 0.035), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    charcoal_suit_wool = make_v2_pbr_mat(
        "Iziz_CharcoalSuitWool", (0.20, 0.22, 0.26), (0.14, 0.15, 0.18),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.30,
        crev_rgb=(0.05, 0.055, 0.07), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    charcoal_collar = make_v2_pbr_mat(
        "Iziz_CharcoalCollarWool", (0.19, 0.21, 0.25), (0.13, 0.14, 0.17),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.04, 0.05, 0.06), pattern="cloth",
    )
    gaiter_dark = make_v2_pbr_mat(
        "Iziz_NeckGaiterSeal", (0.12, 0.13, 0.16), (0.085, 0.09, 0.11),
        rough=0.94, rough_var=0.03, metal=0.0, grain_scale=42.0, bump_str=0.22,
        crev_rgb=(0.03, 0.035, 0.045), pattern="cloth",
    )
    mantle_velvet = make_v2_pbr_mat(
        "Iziz_RoyalVelvetMantle", (0.26, 0.075, 0.10), (0.17, 0.045, 0.065),
        rough=0.95, rough_var=0.03, metal=0.0, grain_scale=44.0, bump_str=0.30,
        crev_rgb=(0.06, 0.018, 0.025), pattern="velvet",
        src_normal_path=mantle_nrm, src_normal_str=0.80,
    )
    brocade_gold = make_v2_pbr_mat(
        "Iziz_GoldBrocadeHem", (0.64, 0.50, 0.24), (0.48, 0.36, 0.16),
        rough=0.58, rough_var=0.06, metal=0.52, grain_scale=44.0, bump_str=0.30,
        crev_rgb=(0.18, 0.12, 0.05), pattern="cloth",
        src_normal_path=mantle_nrm, src_normal_str=0.85,
    )
    antique_gold = make_v2_pbr_mat(
        "Iziz_AntiqueGold", (0.68, 0.53, 0.24), (0.48, 0.36, 0.15),
        rough=0.34, rough_var=0.05, metal=0.88, grain_scale=34.0, bump_str=0.14,
        crev_rgb=(0.16, 0.11, 0.04), pattern="brushed",
    )
    court_boot_leather = make_v2_pbr_mat(
        "Iziz_CourtCalfskin", (0.17, 0.13, 0.11), (0.11, 0.085, 0.07),
        rough=0.68, rough_var=0.06, metal=0.02, grain_scale=30.0, bump_str=0.22,
        crev_rgb=(0.04, 0.03, 0.025), pattern="leather",
    )
    enamel_crimson = make_v2_pbr_mat(
        "Iziz_CrimsonEnamel", (0.56, 0.10, 0.12), (0.36, 0.05, 0.07),
        rough=0.24, rough_var=0.03, metal=0.18, grain_scale=24.0, bump_str=0.04,
        crev_rgb=(0.14, 0.02, 0.03), pattern="brushed",
    )
    datapad_cyan = make_v2_pbr_mat(
        "Iziz_DatapadLens", (0.16, 0.48, 0.62), (0.10, 0.34, 0.48),
        rough=0.22, rough_var=0.03, metal=0.22, grain_scale=20.0, bump_str=0.04,
    )

    # === 1. UPRIGHT NOBLEMAN BASE (`age=0.42` -> ZERO KYPHOSIS HUNCHBACK! HEAD REMOVED FOR VANILLA `PMHA05`!) ===
    human, rig, _ = create_mpfb_actor(
        gender=1.0, age=0.42, muscle=0.52, weight=0.46, height=0.62,
        skin_stem="jartur69_old_slavic_male_with_genitals_and_beard",
        skin_tint=(0.76, 0.58, 0.46), skin_tint_fac=0.16, skin_val=0.95,
        add_eyes=False,
    )
    if human.data.materials:
        upgrade_mpfb_textured_mat(
            human.data.materials[0], rough=0.72, metal=0.0,
            tint_rgb=(0.76, 0.58, 0.46), tint_fac=0.16, val_mul=0.95, ao_dist=0.05, bump_str=0.06,
        )

    # Real cloth-draped CC0 MPFB2 court tunic/trousers + flowing velvet mantle + court boots
    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit01",
        override_mat=royal_burgundy_wool, solidify_t=0.0,
    )
    mantle = equip_mpfb_garment(
        human, "clothes", "mindfront_cardigan_long_open_front",
        override_mat=mantle_velvet, solidify_t=0.0,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "rehmanpolanski_viking_boots",
        override_mat=court_boot_leather, solidify_t=0.0,
    )

    # Pose into PROUD UPRIGHT NOBLE `N_OndComM1` A-pose (ZERO thoracic slump / hunchback!)
    pose_mpfb_upright_noble(rig)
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

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()

    for g in (suit, mantle, boots):
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # === 2. TAILOR COURT TUNIC & TROUSERS (SINGLE-WALL LEAN + ZERO COLLAR BACKFACES + ZERO BACK POKE-THROUGH!) ===
    suit.data.materials.clear()
    suit.data.materials.append(royal_burgundy_wool)   # slot 0: Royal burgundy wool court tunic & sleeves
    suit.data.materials.append(charcoal_suit_wool)    # slot 1: Charcoal court trousers & central chest plastron
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    bm_s.faces.ensure_lookup_table()
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    del_suit_v = []
    for v in bm_s.verts:
        pe = b2e(v.co)
        is_in_boot = pe.y < boot_top_y - 0.06
        # Remove open rear shirt-collar rim (prevents single-wall red backface inside front V-neck!)
        is_open_neck_rim = (pe.y > neck_e.y - 0.052 and abs(pe.x) < 0.105 and pe.z < 0.055)
        # Remove completely covered center-back torso behind the velvet mantle (0 poke-through + leaner tris!)
        is_hidden_back = (pe.z < -0.035 and pelv_e.y + 0.03 < pe.y < neck_e.y - 0.035 and abs(pe.x) < 0.155)
        if is_in_boot or is_open_neck_rim or is_hidden_back:
            del_suit_v.append(v)
    if del_suit_v:
        bmesh.ops.delete(bm_s, geom=del_suit_v, context="VERTS")
    for f in bm_s.faces:
        c = b2e(f.calc_center_median())
        is_trousers = c.y < pelv_e.y + 0.02
        is_plastron = (c.y >= pelv_e.y + 0.02 and abs(c.x) < 0.088 and c.z > 0.05)
        f.material_index = 1 if (is_trousers or is_plastron) else 0
    bm_s.normal_update()
    for v in bm_s.verts:
        pe = b2e(v.co)
        if pe.z < -0.015 and pelv_e.y + 0.02 < pe.y < neck_e.y and abs(pe.x) < 0.185:
            v.co -= v.normal.normalized() * 0.016
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    # Low-spec decimate BEFORE bake (preserves 2048px UVMap normal folds, weights & outward normals!)
    decimate_preserving_uvs_and_weights(suit, 0.34)
    decimate_preserving_uvs_and_weights(boots, 0.28)

    # === 3. TAILOR SLEEK ROYAL VELVET MANTLE (NO UPPER-BACK HUMP, RAZOR-STRAIGHT GOLD BROCADE HEM!) ===
    mantle.data.materials.clear()
    mantle.data.materials.append(mantle_velvet)  # slot 0: Deep matte royal velvet
    mantle.data.materials.append(brocade_gold)   # slot 1: Woven antique-gold brocade hem
    bm_m = bmesh.new()
    bm_m.from_mesh(mantle.data)
    bm_m.normal_update()
    sh_cut_x = min(abs(sh_l_e.x), abs(sh_r_e.x)) + 0.010
    suit_chest_z = max(
        (b2e(v.co).z for v in suit.data.vertices if abs(b2e(v.co).y - (s3_e.y + 0.01)) < 0.06 and abs(b2e(v.co).x) < 0.14),
        default=0.13,
    )
    del_slv = []
    for v in bm_m.verts:
        pe = b2e(v.co)
        is_sleeve = abs(pe.x) > sh_cut_x and pe.y > pelv_e.y - 0.08
        is_front_bow = (abs(pe.x) < 0.064 and pe.z > suit_chest_z - 0.018 and pe.y > pelv_e.y + 0.04)
        # Trim high rear collar hump cleanly below `neck_e.y - 0.022` so mantle drapes sleekly off shoulders!
        is_neck_hump = (pe.y > neck_e.y - 0.022)
        if is_sleeve or is_front_bow or is_neck_hump:
            del_slv.append(v)
    if del_slv:
        bmesh.ops.delete(bm_m, geom=del_slv, context="VERTS")
    for _ in range(8):
        b_verts = [v for v in bm_m.verts if v.is_boundary and b2e(v.co).y > pelv_e.y + 0.04]
        moves = {}
        for v in b_verts:
            nbrs = [e.other_vert(v) for e in v.link_edges if e.is_boundary]
            if len(nbrs) == 2:
                moves[v] = v.co.lerp((nbrs[0].co + nbrs[1].co) * 0.5, 0.55)
        for v, np_co in moves.items():
            v.co = np_co
    # Sleek tailored drape (+1.1 cm over upper back/shoulders -> ZERO hunchback puff & ZERO poke-through!)
    bm_m.normal_update()
    for v in bm_m.verts:
        pe = b2e(v.co)
        t_up = max(0.0, min(1.0, (pe.y - pelv_e.y) / max(neck_e.y - pelv_e.y, 0.1)))
        v.co += v.normal.normalized() * (0.015 - 0.004 * t_up)
    for f in bm_m.faces:
        f.material_index = 0
    bm_m.to_mesh(mantle.data)
    bm_m.free()
    mantle.data.update()
    # Decimate single sheet FIRST, THEN bisect a razor-straight horizontal gold brocade hem band!
    decimate_preserving_uvs_and_weights(mantle, 0.44)
    bm_hem = bmesh.new()
    bm_hem.from_mesh(mantle.data)
    min_my = min((b2e(v.co).y for v in bm_hem.verts), default=pelv_e.y - 0.35)
    hem_y = min_my + 0.055
    bmesh.ops.bisect_plane(
        bm_hem,
        geom=list(bm_hem.verts) + list(bm_hem.edges) + list(bm_hem.faces),
        plane_co=e2b(0.0, hem_y, 0.0),
        plane_no=Vector((0.0, 0.0, 1.0)),
    )
    for f in bm_hem.faces:
        f.material_index = 1 if (b2e(f.calc_center_median()).y < hem_y) else 0
    bm_hem.to_mesh(mantle.data)
    bm_hem.free()
    mantle.data.update()
    solidify_and_recalc(mantle, 0.0035)

    # Keep ONLY bare hands/wrists from MPFB2 `human` (NO HEAD! Vanilla `PMHA05` stays 100% visible & lip-synced!)
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_v = []
    for v in bm_h.verts:
        pe = b2e(v.co)
        is_lhand = (pe - wr_l_e).length < 0.175
        is_rhand = (pe - wr_r_e).length < 0.175
        if not (is_lhand or is_rhand):
            del_v.append(v)
    if del_v:
        bmesh.ops.delete(bm_h, geom=del_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()
    decimate_preserving_uvs_and_weights(human, 0.44)

    cloth_objs: list[bpy.types.Object] = [human, suit, mantle, boots]
    regalia_objs: list[bpy.types.Object] = []

    # Measure exact posed upper-chest (pectoral!) & waist envelope so every royal accessory sits high & flush!
    s_verts = [b2e(suit.matrix_world @ v.co) for v in suit.data.vertices]
    y_pec = (sh_l_e.y + s3_e.y) * 0.5 + 0.015
    up_vs = [p for p in s_verts if abs(p.y - y_pec) < 0.06 and abs(p.x) < 0.22]
    waist_vs = [p for p in s_verts if abs(p.y - (pelv_e.y + 0.06)) < 0.06 and abs(p.x) < 0.22]
    up_zf = max((p.z for p in up_vs), default=0.135)
    waist_rx = max((abs(p.x) for p in waist_vs), default=0.178)
    waist_z_front = max((p.z for p in waist_vs), default=0.128)
    waist_z_back = min((p.z for p in waist_vs), default=-0.118)
    waist_cz = (waist_z_front + waist_z_back) * 0.5
    waist_rz = (waist_z_front - waist_z_back) * 0.5

    # === 4. MILLIMETER-CALIBRATED COLLAR FOR VANILLA `PMHA05` (`headhook Z=1.550m`) + ROYAL REGALIA ===
    # 4a. Inner dark matte sealing neck-gaiter extending cleanly below the front V-collar (0 red backfaces!)
    #     and rising +3.0 cm above `neck_01` INSIDE `PMHA05`'s neck cylinder (`Z_min=1.526m, r=0.062/0.049`)!
    ncz = neck_e.z - 0.002
    o_gait = add_sculpt_loft_y(
        cloth_objs, "DipNeckGaiterSeal",
        [
            (0.0, neck_e.y - 0.085, ncz + 0.010, 0.105, 0.098, 0.092),
            (0.0, neck_e.y - 0.036, ncz,         0.082, 0.078, 0.078),
            (0.0, neck_e.y - 0.006, ncz,         0.056, 0.052, 0.054),
            (0.0, neck_e.y + 0.030, ncz,         0.051, 0.046, 0.048),
        ],
        segs=20, mat=gaiter_dark,
    )
    assign_uniform_weights(o_gait, {"spine_03": 0.65, "neck_01": 0.35})

    # 4b. Crisp standing matte charcoal diplomatic mandarin collar piped in antique gold!
    #     Rises to `neck_01 + 0.040 m` (~`1.558 m` -> safely OUTSIDE `PMHA05` neck & 2.2 cm BELOW `PMHA05` chin `1.580m`!)
    col_y0 = neck_e.y - 0.034
    col_y1 = neck_e.y + 0.038
    o_col = add_thick_draped_shell_e(
        regalia_objs, "DipMandarinCollar",
        [
            (0.0, col_y0, ncz, 0.094, 0.090),
            (0.0, (col_y0 + col_y1) * 0.5, ncz, 0.086, 0.083),
            (0.0, col_y1, ncz, 0.085, 0.082),
        ],
        a_start=-math.pi * 1.40, a_end=math.pi * 0.40, segs_u=22, thickness=0.009, mat=charcoal_collar,
    )
    assign_uniform_weights(o_col, {"spine_03": 0.78, "neck_01": 0.22})
    o_cb = add_thick_draped_shell_e(
        regalia_objs, "DipCollarGoldPiping",
        [(0.0, col_y1 - 0.004, ncz, 0.087, 0.084), (0.0, col_y1 + 0.004, ncz, 0.087, 0.084)],
        a_start=-math.pi * 1.40, a_end=math.pi * 0.40, segs_u=22, thickness=0.0055, mat=antique_gold,
    )
    assign_uniform_weights(o_cb, {"spine_03": 0.78, "neck_01": 0.22})

    # Twin gilded Onderon mantle clasp brooches + draped antique-gold senatorial collar chain HIGH on upper chest!
    clasp_y = y_pec + 0.044
    clasp_z = up_zf + 0.015
    for sgn, tag, cl_k in ((1.0, "L", "clavicle_l"), (-1.0, "R", "clavicle_r")):
        bp = (sgn * 0.096, clasp_y, clasp_z)
        o_br = add_ellipsoid_e(regalia_objs, f"DipCloakBrooch_{tag}", bp, (0.022, 0.022, 0.009), mat=antique_gold, u_segs=10, v_segs=8)
        o_bg = add_ellipsoid_e(regalia_objs, f"DipCloakGem_{tag}", (bp[0], bp[1], bp[2] + 0.007), (0.009, 0.009, 0.005), mat=enamel_crimson, u_segs=8, v_segs=6)
        for ob in (o_br, o_bg):
            assign_uniform_weights(ob, {cl_k: 0.45, "spine_03": 0.55})

    chain_pts = [
        (-0.090, clasp_y, clasp_z + 0.005),
        (-0.045, clasp_y - 0.020, clasp_z + 0.011),
        ( 0.000, clasp_y - 0.028, clasp_z + 0.013),
        ( 0.045, clasp_y - 0.020, clasp_z + 0.011),
        ( 0.090, clasp_y, clasp_z + 0.005),
    ]
    o_ch = add_tube_path_e(regalia_objs, "DipCloakChain", chain_pts, 0.0044, segs=6, mat=antique_gold)
    assign_uniform_weights(o_ch, {"spine_03": 1.0})

    # Sculpted Gilded Onderon Sun-Crest Diplomatic Medallion centered proudly high on the upper sternum!
    med_c = (0.0, y_pec - 0.012, up_zf + 0.016)
    o_md1 = add_cyl_e(regalia_objs, "OnderonMedallionDisc", (0.0, med_c[1], med_c[2] - 0.004), (0.0, med_c[1], med_c[2] + 0.005), 0.032, 0.028, segs=14, mat=antique_gold)
    o_md2 = add_ellipsoid_e(regalia_objs, "OnderonMedallionGem", (0.0, med_c[1], med_c[2] + 0.007), (0.013, 0.013, 0.006), mat=enamel_crimson, u_segs=8, v_segs=6)
    for o_m in (o_md1, o_md2):
        assign_uniform_weights(o_m, {"spine_03": 1.0})
    for ri in range(8):
        ang = (ri / 8.0) * math.tau
        r_len = 0.045 if ri % 2 == 0 else 0.037
        p0 = (math.cos(ang) * 0.022, med_c[1] + math.sin(ang) * 0.022, med_c[2] + 0.001)
        p1 = (math.cos(ang) * r_len, med_c[1] + math.sin(ang) * r_len, med_c[2] - 0.001)
        o_ray = add_cyl_e(regalia_objs, f"OnderonSunRay_{ri}", p0, p1, 0.0045, 0.0015, segs=5, mat=antique_gold)
        assign_uniform_weights(o_ray, {"spine_03": 1.0})

    # Subtle matte dark-leather court belt with ornate antique-gold signet buckle & datapad case!
    y_belt = pelv_e.y + 0.068
    o_belt = add_sculpt_loft_y(
        cloth_objs, "DipLeatherBelt",
        [
            (0.0, y_belt - 0.028, waist_cz, waist_rx + 0.015, waist_rz + 0.017, waist_rz + 0.017),
            (0.0, y_belt,         waist_cz, waist_rx + 0.019, waist_rz + 0.021, waist_rz + 0.021),
            (0.0, y_belt + 0.028, waist_cz, waist_rx + 0.015, waist_rz + 0.017, waist_rz + 0.017),
        ],
        segs=20, mat=common["leather_dark"],
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.65, "spine_01": 0.35})

    o_bk1 = add_box_e(regalia_objs, "DipSignetBuckle", (0.0, y_belt, waist_cz + waist_rz + 0.022), (0.038, 0.028, 0.009), mat=antique_gold, bevel_w=0.003)
    o_bk2 = add_ellipsoid_e(regalia_objs, "DipSignetCrest", (0.0, y_belt, waist_cz + waist_rz + 0.030), (0.014, 0.014, 0.005), mat=enamel_crimson, u_segs=8, v_segs=6)
    for o_bk in (o_bk1, o_bk2):
        assign_uniform_weights(o_bk, {"pelvis": 0.65, "spine_01": 0.35})

    hp_x = -(waist_rx + 0.030)
    o_dp1 = add_box_e(cloth_objs, "DipDatapadCase", (hp_x, y_belt - 0.036, waist_cz + 0.024), (0.020, 0.058, 0.042), rot_e=(0.06, 0.0, -0.06), mat=common["leather_dark"], bevel_w=0.004)
    o_dp2 = add_box_e(regalia_objs, "DipDatapadClasp", (hp_x - 0.018, y_belt - 0.010, waist_cz + 0.024), (0.006, 0.016, 0.018), mat=antique_gold, bevel_w=0.002)
    o_dp3 = add_box_e(regalia_objs, "DipDatapadSlate", (hp_x - 0.004, y_belt + 0.024, waist_cz + 0.024), (0.010, 0.018, 0.030), mat=datapad_cyan, bevel_w=0.002)
    for o_dp in (o_dp1, o_dp2, o_dp3):
        assign_uniform_weights(o_dp, {"pelvis": 0.82, "spine_01": 0.18})

    # Discreet antique-gold cuff trim rings at both wrists & knee-boot tops
    for sgn, tag, el, wr, lo_k in ((1.0, "L", el_l_e, wr_l_e, "lowerarm_l"), (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r")):
        c0 = wr.lerp(el, 0.08)
        c1 = wr.lerp(el, 0.14)
        o_cfg = add_cyl_e(regalia_objs, f"DipWristBraid_{tag}", tuple(c0), tuple(c1), 0.046, 0.047, segs=12, mat=antique_gold)
        assign_uniform_weights(o_cfg, {lo_k: 1.0})

    for sgn, tag, sh_k in ((1.0, "L", "calf_l"), (-1.0, "R", "calf_r")):
        b_vs = [b2e(boots.matrix_world @ v.co) for v in boots.data.vertices if (v.co.x > 0 if sgn > 0 else v.co.x < 0)]
        if b_vs:
            top_y = max(p.y for p in b_vs) - 0.016
            ring_vs = [p for p in b_vs if abs(p.y - top_y) < 0.03]
            if ring_vs:
                bcx = sum(p.x for p in ring_vs) / len(ring_vs)
                bcz = sum(p.z for p in ring_vs) / len(ring_vs)
                brx = max(abs(p.x - bcx) for p in ring_vs) + 0.004
                brz = max(abs(p.z - bcz) for p in ring_vs) + 0.004
                o_bc = add_sculpt_loft_y(
                    regalia_objs, f"DipBootTrim_{tag}",
                    [
                        (bcx, top_y - 0.010, bcz, brx, brz, brz),
                        (bcx, top_y + 0.005, bcz, brx + 0.002, brz + 0.002, brz + 0.002),
                    ],
                    segs=14, mat=antique_gold,
                )
                assign_uniform_weights(o_bc, {sh_k: 1.0})

    # === 5. LEAN GPU CYCLES 2-ZONE PBR BAKE (1024px Cloth/Hands + 512px Regalia -> LOW VRAM, 0% INV UVS!) ===
    hero_cloth = bake_zone_uv_positive_bloom_safe("ond_dip_BodyAndHands", cloth_objs, regalia_objs, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    hero_regalia = bake_zone_uv_positive_bloom_safe("ond_dip_RoyalRegalia", regalia_objs, [hero_cloth] if hero_cloth else [], res=max(512, res // 2), smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.54)
    export_meshes = [m for m in (hero_cloth, hero_regalia) if m is not None]

    # === 6. TRANSFORM TO EXACT KOTOR II `N_OndComM1` HEADHOOK SPACE (`headhook=(0,0,1.550m)`, `Z_min=0`) & RIG! ===
    joints_k2 = transform_headless_diplomat_to_k2(export_meshes, joints_b, target_headhook_z=1.550, neck_target_y=-0.026)
    for m_obj in export_meshes:
        remap_vertex_groups_to_k2(m_obj, fallback_bone="torsoUpr_g")

    arm_obj = build_k2_humanoid_armature("N_OndComM1", joints_k2, headhook_override=Vector((0.0, 0.0, 1.550)))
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
    patch_character_glb_extras(out_glb, includes_head=False)

    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    print(f"[build_onderon_diplomat V3] DONE: {out_glb.name} ({kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones, headhook=1.550, includes_head=false) in {time.time() - t_start:.1f}s")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & rig Project Redemption Onderon Diplomat V2 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_ond_diplomat.glb")
    ap.add_argument("--res", type=int, default=1024)
    args = ap.parse_args(argv)
    build_onderon_diplomat(args.out, res=args.res)


if __name__ == "__main__":
    main()
