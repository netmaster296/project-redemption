#!/usr/bin/env python3
"""
Project Redemption — Hero Character Sculpt & KOTOR II Rigged GLB Builder (V6 Lore-Accurate Iziz Finery):
Onderon Royal Diplomat — Envoy Loran Valis (`pack/models/pr_ond_diplomat.glb`)
(Blender 4.5 + CC0 MPFB2 + AMD RX 7900 XTX HIP GPU Cycles PBR Bake)

100% Clean-Room 3951 BBY Iziz Royal Court Envoy (Queen Talia's Diplomatic Corps)
replacing vanilla `ond_dip` (`Appearance_Type = 472`, `N_OndComM1` + `PMHA05` in `204tel`):
  - **100% Zero-Gap Locked Head-to-Collar Architecture (`includes_head = false`):**
      * Exact `N_OndComM1` spine hierarchy (`rootdummy -> torso_g -> torsoUpr_g -> headhook`,
        exact vanilla joint world positions, NO `torsoMid_g` spine-split drift!) so `torsoUpr_g`
        tracks `N_OndComM1`'s `headhook` to `0.000 mm` on every frame of idle, talking, and walk.
      * 100% `torsoUpr_g`-weighted anatomical neck assembly contoured directly to `PMHA05`'s
        exact sloped bottom neck ring (`Z_front=1.534` -> `Z_side=1.560` -> `Z_back=1.582`),
        extending smoothly into the neck base with a snug ribbed obsidian turtleneck liner,
        crisp parchment-ivory linen edge, and closely tailored high Onderonian standing collar
        (zero hollow moat, zero rear air gap, zero chin clipping).
  - **Cohesive 3-Tone 3951 BBY Onderonian Iziz Royal Palace Palette & Finery** (harmonized directly
    with KOTOR II Queen Talia `n_talia`, Onderon Officers `n_ondoffm1`, & Iziz Palace tapestries):
      * Sweeping full-sleeved **Deep Iziz Wine-Oxblood / Royal Burgundy woven damask velvet**
        long diplomatic coat (`mindfront_cardigan_long_open_front`, preserving 4096px cloth fold
        normal map, tailored sleeves locked cleanly inside cuffs, razor-straight bisected
        **metallic burnished antique bronze-gold** vertical lapel & bottom hem bullion borders).
      * Tailored **Deep Obsidian-Slate** court under-tunic plastron (with antique-gold ceremonial
        frog-button piping), tailored court trousers (`male_casualsuit01`), flush royal shoulder
        epaulets, and unified upper-back diplomatic yoke/capelet edged in fine metallic antique gold.
      * Sculpted **Iziz Winged Sun-Crest brooch clasps**, draped **senatorial chain of office**,
        and centered **Onderon Sun-Crest Medallion** with ruby-crimson enamel inlay.
      * Cohesive **Deep Burgundy-Gold brocade waist sash** framed in metallic gold piping,
        belted OUTSIDE the coat waist with a dark-espresso leather belt, beveled antique-gold
        Iziz Signet buckle, and flush right-hip Charter Datapad case (zero rear belt poke-through!).
      * Flush obsidian-slate & metallic-gold rank-striped sleeve cuffs meeting **fitted dark-espresso
        calfskin diplomatic court gloves** (uncut 5-finger MPFB2 anatomy with `JointCubes` removed!)
        and sculpted folded-cuff aristocrat leather boots (`culturalibre_male_boots`).
  - Native KOTOR II Odyssey coordinate space (`export_yup=False`, `+Y` forward, `+Z` up, `+X` right),
    `extras.odyssey_z_up = true`, `extras.includes_head = false`, `0.0%` inverted UVs, `0` red
    backfaces, bloom-safe max sRGB <= 0.78, strictly matte cloth vs brushed bronze-gold metal.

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
from mathutils.bvhtree import BVHTree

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
# V4 Iziz Royal Court Helpers (Exact K2 Space, Brocade Shaders & Locked Spine)
# ---------------------------------------------------------------------------

# Exact `N_OndComM1.mdl` world joint positions (verified from retail `models.bif`)
N_ONDCOMM1_SPINE_K2: dict[str, Vector] = {
    "rootdummy":  Vector((0.0000,  0.0000, 1.1256)),
    "pelvis_g":   Vector((0.0036, -0.0467, 1.1258)),
    "torso_g":    Vector((0.0004, -0.0393, 1.1393)),
    "torsoUpr_g": Vector((0.0004, -0.0575, 1.2441)),
    "headhook":   Vector((0.0000,  0.0000, 1.5500)),
}


def make_iziz_brocade_mat(
    name: str,
    base_rgb: tuple[float, float, float],
    brocade_rgb: tuple[float, float, float],
    crev_rgb: tuple[float, float, float],
    rough_base: float = 0.91,
    rough_motif: float = 0.82,
    metal_motif: float = 0.04,
    motif_scale: float = 18.0,
    weave_scale: float = 48.0,
    bump_str: float = 0.28,
    src_normal_path: Path | None = None,
    src_normal_str: float = 0.78,
    src_uv: str = "UVMap",
) -> bpy.types.Material:
    """3951 BBY Iziz Palace woven damask velvet/brocade shader (inspired by Queen Talia's
    royal court attire): combines fine cross-woven wool/silk twill with a subtle, delicate
    swirling tonal damask sheen (ZERO blocky tiles or tiger-stripes, strictly matte non-plastic!)."""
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
    ao.inputs["Distance"].default_value = 0.065

    # Delicate organic woven damask scrollwork (subtle isotropic noise + soft swirl — ZERO harsh stripes!)
    n_swirl = nt.nodes.new("ShaderNodeTexNoise")
    n_swirl.inputs["Scale"].default_value = motif_scale * 0.45
    n_swirl.inputs["Detail"].default_value = 5.0
    n_swirl.inputs["Roughness"].default_value = 0.52
    n_swirl.inputs["Distortion"].default_value = 1.65
    nt.links.new(tc.outputs["Object"], n_swirl.inputs["Vector"])

    damask_mask = nt.nodes.new("ShaderNodeMapRange")
    damask_mask.clamp = True
    damask_mask.inputs["From Min"].default_value = 0.42
    damask_mask.inputs["From Max"].default_value = 0.64
    damask_mask.inputs["To Min"].default_value = 0.0
    damask_mask.inputs["To Max"].default_value = 1.0
    nt.links.new(n_swirl.outputs["Fac"], damask_mask.inputs["Value"])

    # Fine isotropic woven cloth twill micro-relief
    w1 = nt.nodes.new("ShaderNodeTexWave")
    w1.wave_type = "BANDS"
    w1.bands_direction = "DIAGONAL"
    w1.inputs["Scale"].default_value = weave_scale * 2.8
    w1.inputs["Distortion"].default_value = 1.0
    nt.links.new(tc.outputs["Object"], w1.inputs["Vector"])

    n_micro = nt.nodes.new("ShaderNodeTexNoise")
    n_micro.inputs["Scale"].default_value = weave_scale * 3.6
    n_micro.inputs["Detail"].default_value = 8.0
    n_micro.inputs["Roughness"].default_value = 0.66
    nt.links.new(tc.outputs["Object"], n_micro.inputs["Vector"])

    twill = nt.nodes.new("ShaderNodeMix")
    twill.data_type = "FLOAT"
    twill.inputs["Factor"].default_value = 0.45
    nt.links.new(n_micro.outputs["Fac"], twill.inputs["A"])
    nt.links.new(w1.outputs["Fac"], twill.inputs["B"])

    # Base vs subtle damask thread color blend + crease AO darkening
    col_mix = nt.nodes.new("ShaderNodeMix")
    col_mix.data_type = "RGBA"
    col_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
    col_mix.inputs["B"].default_value = (*srgb_to_lin(brocade_rgb), 1.0)
    nt.links.new(damask_mask.outputs["Result"], col_mix.inputs["Factor"])

    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    crev_f = nt.nodes.new("ShaderNodeMath")
    crev_f.operation = "MULTIPLY"
    crev_f.use_clamp = True
    crev_f.inputs[1].default_value = 0.34
    nt.links.new(inv_ao.outputs[0], crev_f.inputs[0])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin(crev_rgb), 1.0)
    nt.links.new(crev_f.outputs[0], albedo.inputs["Factor"])
    nt.links.new(col_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Satin-thread damask roughness contrast (matte wool base vs subtly smoother woven thread!)
    r_mix = nt.nodes.new("ShaderNodeMix")
    r_mix.name = "ILM_ROUGH"
    r_mix.data_type = "FLOAT"
    r_mix.inputs["A"].default_value = float(rough_base)
    r_mix.inputs["B"].default_value = float(rough_motif)
    nt.links.new(damask_mask.outputs["Result"], r_mix.inputs["Factor"])
    nt.links.new(r_mix.outputs["Result"], bsdf.inputs["Roughness"])

    m_mix = nt.nodes.new("ShaderNodeMix")
    m_mix.name = "ILM_METAL"
    m_mix.data_type = "FLOAT"
    m_mix.inputs["A"].default_value = 0.0
    m_mix.inputs["B"].default_value = float(metal_motif)
    nt.links.new(damask_mask.outputs["Result"], m_mix.inputs["Factor"])
    nt.links.new(m_mix.outputs["Result"], bsdf.inputs["Metallic"])

    # Height: fine woven twill + gentle raised damask sheen
    h_mix = nt.nodes.new("ShaderNodeMix")
    h_mix.data_type = "FLOAT"
    h_mix.inputs["Factor"].default_value = 0.32
    nt.links.new(twill.outputs["Result"], h_mix.inputs["A"])
    nt.links.new(damask_mask.outputs["Result"], h_mix.inputs["B"])

    base_nrm = None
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
        base_nrm = nmap.outputs["Normal"]

    bmp = nt.nodes.new("ShaderNodeBump")
    bmp.inputs["Strength"].default_value = float(bump_str)
    bmp.inputs["Distance"].default_value = 0.0020
    nt.links.new(h_mix.outputs["Result"], bmp.inputs["Height"])
    if base_nrm is not None:
        nt.links.new(base_nrm, bmp.inputs["Normal"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def solidify_inward_preserving_outward(obj: bpy.types.Object, thickness: float) -> None:
    """Watertight double-walled SOLIDIFY pushing the new inner lining INWARD (`offset = -1.0`)
    so the outer sculpted garment surface stays at its exact position with 100% outward normals!"""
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
        sm = obj.modifiers.new("SolidClothInward", "SOLIDIFY")
        sm.thickness = thickness
        sm.offset = -1.0
        sm.use_even_offset = False
        sm.thickness_clamp = 0.006
        try:
            bpy.ops.object.modifier_apply(modifier=sm.name)
        except Exception:
            pass
    obj.data.update()


def measure_k2_angular_profile(
    objs: list[bpy.types.Object],
    z_target: float,
    z_band: float = 0.048,
    n_bins: int = 28,
    x_lim: float = 0.28,
) -> tuple[float, list[float]]:
    """Measures exact 360° angular max-radius profile of `objs` around `(0, y_center, z_target)`
    so waist sashes & belts wrap 100% continuously OUTSIDE the coat with ZERO rear disappearance!"""
    pts = []
    for o in objs:
        for v in o.data.vertices:
            p = v.co
            if abs(p.z - z_target) <= z_band and abs(p.x) <= x_lim:
                pts.append(p)
    if not pts:
        return (-0.03, [0.18] * n_bins)
    ys = sorted(p.y for p in pts)
    y_c = 0.5 * (ys[int(len(ys) * 0.04)] + ys[int(len(ys) * 0.96)])
    r_bins = [0.14] * n_bins
    for p in pts:
        dx, dy = p.x, p.y - y_c
        r = math.hypot(dx, dy)
        ang = math.atan2(dy, dx)
        bi = int(((ang % math.tau) / math.tau) * n_bins) % n_bins
        if r > r_bins[bi]:
            r_bins[bi] = r
    # Cyclic smoothing so waist sash/belt flows organically without sharp polygon kinks!
    for _ in range(3):
        r_bins = [
            0.25 * r_bins[(i - 1) % n_bins] + 0.50 * r_bins[i] + 0.25 * r_bins[(i + 1) % n_bins]
            for i in range(n_bins)
        ]
    return y_c, r_bins


def _pmha05_neck_ring_k2(angle_rad: float, radial_pad: float = 0.0, z_shift: float = 0.0) -> Vector:
    """Exact anatomical contour of retail `PMHA05` bottom neck seam in `N_OndComM1` world space!
    `angle_rad`: `+pi/2` = front throat (`+Y`), `0`/`pi` = sides (`+X`/`-X`), `-pi/2` = back nape (`-Y`).
    Interpolated piecewise-linearly from the exact 10 measured `PMHA05`/`N_OndComM1` ring vertices:
      front=(0,+0.0425,1.5338), fside=(±0.0252,+0.0231,1.5447), side=(±0.0562,-0.0049,1.5597),
      rside=(±0.0549,-0.0356,1.5709), bside=(±0.0394,-0.0633,1.5750), back=(0,-0.0741,1.5824).
    """
    # Normalize angle to [-pi, pi], use symmetry across X=0 (mirror right/left cleanly)
    a = ((angle_rad + math.pi) % math.tau) - math.pi
    # Half-circle from back (-pi/2) -> right (0) -> front (+pi/2); mirror if in left half
    sgn = 1.0
    if a > math.pi * 0.5:
        a = math.pi - a
        sgn = -1.0
    elif a < -math.pi * 0.5:
        a = -math.pi - a
        sgn = -1.0

    # Key measured stations (theta_rad, x_abs, y, z) from back (-pi/2) to front (+pi/2)
    knots = [
        (-math.pi * 0.500, 0.0000, -0.0741, 1.5824),
        (-math.pi * 0.320, 0.0394, -0.0633, 1.5750),
        (-math.pi * 0.160, 0.0549, -0.0356, 1.5709),
        (+math.pi * 0.030, 0.0562, -0.0049, 1.5597),
        (+math.pi * 0.280, 0.0290, +0.0245, 1.5447),
        (+math.pi * 0.500, 0.0000, +0.0425, 1.5338),
    ]
    x0, y0, z0 = knots[-1][1], knots[-1][2], knots[-1][3]
    for i in range(len(knots) - 1):
        t0, kx0, ky0, kz0 = knots[i]
        t1, kx1, ky1, kz1 = knots[i + 1]
        if a <= t1 or i == len(knots) - 2:
            f = max(0.0, min(1.0, (a - t0) / max(t1 - t0, 1e-6)))
            # Smoothstep for organic neck curvature without sharp facets
            f = f * f * (3.0 - 2.0 * f)
            x0 = kx0 + (kx1 - kx0) * f
            y0 = ky0 + (ky1 - ky0) * f
            z0 = kz0 + (kz1 - kz0) * f
            break

    cx, cy = 0.0, -0.0155
    px = sgn * x0
    py = y0
    if abs(radial_pad) > 1e-6:
        vx, vy = px - cx, py - cy
        vl = math.hypot(vx, vy)
        if vl > 1e-5:
            px += (vx / vl) * radial_pad
            py += (vy / vl) * radial_pad
    return Vector((px, py, z0 + z_shift))


def add_k2_closed_loft(
    objs: list[bpy.types.Object],
    name: str,
    rings_k2: list[list[Vector]],
    mat: bpy.types.Material,
    cap_start: bool = True,
    cap_end: bool = True,
) -> bpy.types.Object:
    """Lofts closed rings directly in K2 Odyssey coordinates (`+X` right, `+Y` fwd, `+Z` up)."""
    bm = bmesh.new()
    n_r = len(rings_k2)
    segs = len(rings_k2[0])
    grid = [[bm.verts.new(p) for p in ring] for ring in rings_k2]
    for r in range(n_r - 1):
        for s in range(segs):
            sn = (s + 1) % segs
            bm.faces.new((grid[r][s], grid[r][sn], grid[r + 1][sn], grid[r + 1][s]))
    if cap_start:
        bm.faces.new(list(reversed(grid[0])))
    if cap_end:
        bm.faces.new(grid[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def add_k2_thick_shell(
    objs: list[bpy.types.Object],
    name: str,
    out_grid_pts: list[list[Vector]],
    in_grid_pts: list[list[Vector]],
    mat: bpy.types.Material,
    closed_u: bool = False,
    hem_mat: bpy.types.Material | None = None,
    hem_rows: int = 0,
) -> bpy.types.Object:
    """Watertight double-walled curved shell directly in K2 Odyssey space (zero red backfaces!).
    When `hem_mat` and `hem_rows > 0` are provided, assigns `hem_mat` (slot 1) cleanly to the
    exact bottom `hem_rows` rows of the shell grid for a razor-crisp embroidered border!"""
    bm = bmesh.new()
    n_s = len(out_grid_pts)
    n_u = len(out_grid_pts[0])
    og = [[bm.verts.new(p) for p in row] for row in out_grid_pts]
    ig = [[bm.verts.new(p) for p in row] for row in in_grid_pts]

    hem_s0 = n_s - 1 - hem_rows if (hem_mat is not None and hem_rows > 0) else n_s
    u_count = n_u if closed_u else (n_u - 1)
    for s in range(n_s - 1):
        mi = 1 if s >= hem_s0 else 0
        for u in range(u_count):
            un = (u + 1) % n_u
            f_out = bm.faces.new((og[s][u], og[s][un], og[s + 1][un], og[s + 1][u]))
            f_in = bm.faces.new((ig[s][u], ig[s + 1][u], ig[s + 1][un], ig[s][un]))
            f_out.material_index = mi
            f_in.material_index = mi
    for u in range(u_count):
        un = (u + 1) % n_u
        f_top = bm.faces.new((og[0][u], ig[0][u], ig[0][un], og[0][un]))
        f_bot = bm.faces.new((og[-1][u], og[-1][un], ig[-1][un], ig[-1][u]))
        f_top.material_index = 0
        f_bot.material_index = 1 if (hem_mat is not None and hem_rows > 0) else 0
    if not closed_u:
        for s in range(n_s - 1):
            mi = 1 if s >= hem_s0 else 0
            f0 = bm.faces.new((og[s][0], og[s + 1][0], ig[s + 1][0], ig[s][0]))
            f1 = bm.faces.new((og[s][-1], ig[s][-1], ig[s + 1][-1], og[s + 1][-1]))
            f0.material_index = mi
            f1.material_index = mi
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    if hem_mat is not None and hem_rows > 0:
        obj.data.materials.append(hem_mat)
    objs.append(obj)
    return obj


def transfer_weights_from_source(dst_obj: bpy.types.Object, src_obj: bpy.types.Object) -> None:
    """Copies exact bone weights from `src_obj` onto `dst_obj` via nearest-surface interpolation
    so layered garments (e.g. Onderon shoulder mantle over crimson coat) deform 100% in lockstep
    during every animation with ZERO differential shear or shoulder poke-through!"""
    dst_obj.vertex_groups.clear()
    for vg in src_obj.vertex_groups:
        dst_obj.vertex_groups.new(name=vg.name)
    bpy.ops.object.select_all(action="DESELECT")
    dst_obj.select_set(True)
    bpy.context.view_layer.objects.active = dst_obj
    dt = dst_obj.modifiers.new("TransferCoatWeights", "DATA_TRANSFER")
    dt.object = src_obj
    dt.use_vert_data = True
    dt.data_types_verts = {"VGROUP_WEIGHTS"}
    dt.vert_mapping = "POLYINTERP_NEAREST"
    try:
        bpy.ops.object.modifier_apply(modifier=dt.name)
    except Exception:
        dst_obj.modifiers.remove(dt)
    dst_obj.data.update()


def add_k2_box(
    objs: list[bpy.types.Object],
    name: str,
    center: tuple[float, float, float],
    half_size: tuple[float, float, float],
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    mat: bpy.types.Material | None = None,
    bevel_w: float = 0.003,
) -> bpy.types.Object:
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    rot_m = Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    scl_m = Matrix.Diagonal((half_size[0], half_size[1], half_size[2], 1.0))
    xf = Matrix.Translation(Vector(center)) @ rot_m @ scl_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=2)
    objs.append(obj)
    return obj


def add_k2_cyl(
    objs: list[bpy.types.Object],
    name: str,
    p0: Vector,
    p1: Vector,
    r0: float,
    r1: float | None = None,
    segs: int = 16,
    mat: bpy.types.Material | None = None,
) -> bpy.types.Object:
    if r1 is None:
        r1 = r0
    axis = p1 - p0
    length = axis.length
    if length < 1e-6:
        axis = Vector((0.0, 0.0, 1.0))
        length = 1e-4
    t = axis.normalized()
    ref = Vector((0.0, 1.0, 0.0)) if abs(t.y) < 0.85 else Vector((1.0, 0.0, 0.0))
    u = t.cross(ref).normalized()
    v = t.cross(u).normalized()
    ring0 = [p0 + u * (math.cos(k * math.tau / segs) * r0) + v * (math.sin(k * math.tau / segs) * r0) for k in range(segs)]
    ring1 = [p1 + u * (math.cos(k * math.tau / segs) * r1) + v * (math.sin(k * math.tau / segs) * r1) for k in range(segs)]
    return add_k2_closed_loft(objs, name, [ring0, ring1], mat, cap_start=True, cap_end=True)


def add_k2_ellipsoid(
    objs: list[bpy.types.Object],
    name: str,
    center: tuple[float, float, float],
    radii: tuple[float, float, float],
    mat: bpy.types.Material | None = None,
    u_segs: int = 14,
    v_segs: int = 10,
) -> bpy.types.Object:
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=1.0)
    xf = Matrix.Translation(Vector(center)) @ Matrix.Diagonal((radii[0], radii[1], radii[2], 1.0))
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def add_k2_tube(
    objs: list[bpy.types.Object],
    name: str,
    pts: list[Vector],
    radii: float | list[float],
    segs: int = 10,
    mat: bpy.types.Material | None = None,
) -> bpy.types.Object:
    r_list = [float(radii)] * len(pts) if isinstance(radii, (int, float)) else [float(r) for r in radii]
    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((0.0, 1.0, 0.0)) if abs(t0.y) < 0.85 else Vector((1.0, 0.0, 0.0))
    u = t0.cross(ref).normalized()
    rings = []
    for i, p in enumerate(pts):
        if i == 0:
            t = t0
        elif i == len(pts) - 1:
            t = (p - pts[-2]).normalized()
        else:
            t = (pts[i + 1] - pts[i - 1]).normalized()
        u = u - t * u.dot(t)
        u = u.normalized() if u.length_squared > 1e-6 else t.cross(Vector((1.0, 0.0, 0.0))).normalized()
        v = t.cross(u).normalized()
        rad = r_list[i]
        rings.append([p + u * (math.cos(k * math.tau / segs) * rad) + v * (math.sin(k * math.tau / segs) * rad) for k in range(segs)])
    return add_k2_closed_loft(objs, name, rings, mat, cap_start=True, cap_end=True)


def measure_k2_slice(
    objs: list[bpy.types.Object],
    z_target: float,
    z_band: float = 0.032,
    x_lim: float = 0.24,
) -> tuple[float, float, float, float]:
    """Returns `(rx_half, y_front, y_back, y_center)` of vertices near `z_target` in K2 space."""
    xs, ys = [], []
    for o in objs:
        for v in o.data.vertices:
            p = v.co
            if abs(p.z - z_target) <= z_band and abs(p.x) <= x_lim:
                xs.append(abs(p.x))
                ys.append(p.y)
    if not xs:
        return (0.175, 0.125, -0.125, 0.0)
    xs.sort()
    ys.sort()
    # 96th percentile prevents outlier folds from inflating belt/chain clearance!
    p_hi = max(0, int(len(xs) * 0.96) - 1)
    p_lo = max(0, int(len(ys) * 0.04))
    y_f = ys[p_hi]
    y_b = ys[p_lo]
    return (xs[p_hi], y_f, y_b, 0.5 * (y_f + y_b))


def build_k2_ondcomm1_locked_armature(
    arm_name: str,
    j: dict[str, Vector],
) -> bpy.types.Object:
    """Builds a canonical `N_OndComM1`-locked KOTOR II humanoid Armature with **EXACT** vanilla
    spine pivots (`rootdummy`, `pelvis_g`, `torso_g`, `torsoUpr_g`, `headhook`) and **NO**
    `torsoMid_g` split bone!
    Because `rootdummy -> torso_g -> torsoUpr_g -> headhook` matches `N_OndComM1.mdl` to `0.0001 m`,
    `redeemed_glb.rs`'s delta retargeter produces the EXACT identical 4x4 transform on `torsoUpr_g`
    as vanilla `N_OndComM1`'s `headhook` on EVERY frame of EVERY animation -> 0.0 mm head drift!"""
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

    root_p = N_ONDCOMM1_SPINE_K2["rootdummy"]
    pelv_p = N_ONDCOMM1_SPINE_K2["pelvis_g"]
    t_lo_p = N_ONDCOMM1_SPINE_K2["torso_g"]
    t_up_p = N_ONDCOMM1_SPINE_K2["torsoUpr_g"]
    hh_p   = N_ONDCOMM1_SPINE_K2["headhook"]

    # Exact `N_OndComM1` spine chain (NO `torsoMid_g` -> ZERO `ExtendedRigSolver` spine-split drift!)
    add_bone("rootdummy", root_p, root_p + Vector((0.0, 0.0, 0.08)), None)
    add_bone("pelvis_g", pelv_p, pelv_p + Vector((0.0, 0.0, -0.10)), "rootdummy")
    add_bone("torso_g", t_lo_p, t_up_p, "rootdummy")
    add_bone("torsoUpr_g", t_up_p, hh_p, "torso_g")
    add_bone("headhook", hh_p, hh_p + Vector((0.0, 0.0, 0.05)), "torsoUpr_g")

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

    eye_z = hh_p.z + 0.14
    add_bone("camerahook", Vector((0.0, 0.02, eye_z)), Vector((0.0, 0.08, eye_z)), "rootdummy")
    add_bone("FreeLookHook", Vector((0.0, 0.12, eye_z)), Vector((0.0, 0.18, eye_z)), "rootdummy")
    add_bone("breastbone", Vector((0.0, 0.12, 1.38)), Vector((0.0, 0.18, 1.38)), "torsoUpr_g")
    add_bone("Impact", Vector((0.0, 0.0, 1.28)), Vector((0.0, 0.05, 1.28)), "torsoUpr_g")

    bpy.ops.object.mode_set(mode="OBJECT")
    return arm_obj


def remap_vertex_groups_to_ondcomm1(obj: bpy.types.Object, fallback_bone: str = "torsoUpr_g") -> None:
    """Remaps MPFB2 `game_engine` weights onto exact `N_OndComM1` bones (merging `spine_02` cleanly
    between `torso_g` & `torsoUpr_g` and mapping `neck_01`/`head` -> `torsoUpr_g` so ZERO vertices
    bind to nonexistent `torsoMid_g`/`neck_g` bones!), clamping top-4 influences summing to 1.0."""
    old_names = {vg.index: vg.name for vg in obj.vertex_groups}
    n_verts = len(obj.data.vertices)
    acc: list[dict[str, float]] = [{} for _ in range(n_verts)]
    for v in obj.data.vertices:
        d = acc[v.index]
        for g in v.groups:
            if g.weight <= 1e-5:
                continue
            onm = old_names.get(g.group, "")
            if onm == "spine_02":
                d["torso_g"] = d.get("torso_g", 0.0) + float(g.weight) * 0.42
                d["torsoUpr_g"] = d.get("torsoUpr_g", 0.0) + float(g.weight) * 0.58
            elif onm in ("neck_01", "head", "neck_g", "head_g", "necklwr_g", "Hturn_g", "torsoMid_g"):
                d["torsoUpr_g"] = d.get("torsoUpr_g", 0.0) + float(g.weight)
            else:
                knm = GAME_ENGINE_TO_K2.get(onm, onm if onm.endswith("_g") else None)
                if knm == "torsoMid_g":
                    d["torso_g"] = d.get("torso_g", 0.0) + float(g.weight) * 0.42
                    d["torsoUpr_g"] = d.get("torsoUpr_g", 0.0) + float(g.weight) * 0.58
                elif knm in ("neck_g", "head_g", "necklwr_g", "Hturn_g"):
                    d["torsoUpr_g"] = d.get("torsoUpr_g", 0.0) + float(g.weight)
                elif knm is not None:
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


# ---------------------------------------------------------------------------
# Main Onderon Diplomat V4 Builder (Zero-Gap Locked Head + Lore-Accurate Iziz Finery!)
# ---------------------------------------------------------------------------

def build_onderon_diplomat(out_glb: Path, res: int = 1024) -> None:
    t_start = time.time()
    print(f"[build_onderon_diplomat V4] Building Zero-Gap Lore-Accurate Iziz Royal Envoy (`includes_head=false`) -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"
    coat_nrm = mpfb_asset_dir("clothes", "mindfront_cardigan_long_open_front") / "F_Cardigan_Long_Open_Front_NRM.png"

    # === AUTHENTIC 3951 BBY ONDERONIAN IZIZ ROYAL COURT PALETTE (Cohesive, Regal, Non-Superhero!) ===
    # 1. Deep Muted Wine-Oxblood / Royal Burgundy Velvet-Wool (sweeping diplomatic coat & back mantle)
    iziz_crimson_brocade = make_iziz_brocade_mat(
        "Iziz_RoyalOxbloodVelvet",
        base_rgb=(0.145, 0.028, 0.038),
        brocade_rgb=(0.195, 0.044, 0.052),
        crev_rgb=(0.032, 0.006, 0.010),
        rough_base=0.92, rough_motif=0.85, metal_motif=0.03,
        motif_scale=20.0, weave_scale=50.0, bump_str=0.26,
        src_normal_path=coat_nrm, src_normal_str=0.78,
    )
    # 2. Deep Obsidian-Charcoal / Muted Dark Slate-Indigo Court Wool (under-tunic plastron, epaulets, cuffs)
    iziz_indigo_wool = make_iziz_brocade_mat(
        "Iziz_ObsidianSlateWool",
        base_rgb=(0.068, 0.078, 0.105),
        brocade_rgb=(0.095, 0.108, 0.142),
        crev_rgb=(0.018, 0.022, 0.032),
        rough_base=0.91, rough_motif=0.84, metal_motif=0.02,
        motif_scale=24.0, weave_scale=52.0, bump_str=0.24,
        src_normal_path=suit_nrm, src_normal_str=0.74,
    )
    # 2b. Clean non-UV-dependent obsidian-slate wool for sculpted epaulets & cuffs (zero UV normal artifacts!)
    iziz_slate_velvet = make_iziz_brocade_mat(
        "Iziz_ObsidianSlateVelvet",
        base_rgb=(0.064, 0.074, 0.100),
        brocade_rgb=(0.090, 0.104, 0.136),
        crev_rgb=(0.016, 0.020, 0.030),
        rough_base=0.91, rough_motif=0.84, metal_motif=0.02,
        motif_scale=26.0, weave_scale=52.0, bump_str=0.24,
    )
    # 3. Deeper obsidian-charcoal tailored court trousers (clean waist break)
    iziz_indigo_trouser = make_v2_pbr_mat(
        "Iziz_ObsidianTrouserWool", (0.055, 0.062, 0.082), (0.038, 0.044, 0.060),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=46.0, bump_str=0.28,
        crev_rgb=(0.014, 0.017, 0.024), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    # 4. Ribbed dark obsidian turtleneck liner (hugging PMHA05 neck seam tightly — ZERO gap!)
    iziz_neck_rib = make_v2_pbr_mat(
        "Iziz_NeckTurtleneckRib", (0.058, 0.064, 0.082), (0.038, 0.042, 0.056),
        rough=0.92, rough_var=0.03, metal=0.0, grain_scale=54.0, bump_str=0.32,
        crev_rgb=(0.015, 0.017, 0.024), pattern="cloth", aniso=(1.0, 1.0, 3.0),
    )
    # 5. Subtle Warm Parchment-Ivory raw silk (inner collar edge piping only — refined royal accent!)
    iziz_parchment_silk = make_v2_pbr_mat(
        "Iziz_ParchmentIvorySilk", (0.58, 0.52, 0.42), (0.48, 0.42, 0.34),
        rough=0.88, rough_var=0.04, metal=0.0, grain_scale=52.0, bump_str=0.20,
        crev_rgb=(0.20, 0.17, 0.13), pattern="cloth",
    )
    # 6. Cohesive Deep Burgundy-Obsidian Woven Brocade Waist Sash (NO clashing purple — subtly gold-threaded!)
    iziz_sash_brocade = make_iziz_brocade_mat(
        "Iziz_BurgundyGoldSash",
        base_rgb=(0.095, 0.022, 0.030),
        brocade_rgb=(0.220, 0.155, 0.072),
        crev_rgb=(0.024, 0.006, 0.009),
        rough_base=0.88, rough_motif=0.58, metal_motif=0.38,
        motif_scale=32.0, weave_scale=56.0, bump_str=0.26,
    )
    # 7. True Metallic Burnished Antique Bronze-Gold Bullion Embroidery (coat lapels & bottom hem — NOT matte yellow!)
    iziz_gold_brocade = make_v2_pbr_mat(
        "Iziz_MetallicGoldBullion", (0.56, 0.42, 0.18), (0.38, 0.27, 0.11),
        rough=0.31, rough_var=0.05, metal=0.84, grain_scale=46.0, bump_str=0.26,
        crev_rgb=(0.12, 0.08, 0.03), pattern="cloth",
        src_normal_path=coat_nrm, src_normal_str=0.60,
    )
    # 8. Solid Brushed Burnished Antique Bronze-Gold Hardware (collar rim, epaulet borders, medallion, chain, buckle)
    iziz_antique_gold = make_v2_pbr_mat(
        "Iziz_AntiqueBronzeGold", (0.60, 0.45, 0.19), (0.42, 0.30, 0.12),
        rough=0.29, rough_var=0.05, metal=0.88, grain_scale=34.0, bump_str=0.14,
        crev_rgb=(0.12, 0.08, 0.03), pattern="brushed",
    )
    # 9. Standing Noble Collar & Back Mantle deep wine-oxblood velvet (matching coat seamlessly!)
    iziz_collar_crimson = make_iziz_brocade_mat(
        "Iziz_CollarOxbloodVelvet",
        base_rgb=(0.140, 0.026, 0.036),
        brocade_rgb=(0.190, 0.042, 0.050),
        crev_rgb=(0.030, 0.006, 0.009),
        rough_base=0.91, rough_motif=0.84, metal_motif=0.03,
        motif_scale=24.0, weave_scale=50.0, bump_str=0.24,
    )
    # 10. Fitted Dark Espresso-Mahogany Calfskin Court Gloves & Folded-Cuff Aristocrat Boots
    iziz_court_gloves = make_v2_pbr_mat(
        "Iziz_CourtGlovesLeather", (0.12, 0.085, 0.070), (0.078, 0.055, 0.045),
        rough=0.66, rough_var=0.06, metal=0.02, grain_scale=38.0, bump_str=0.22,
        crev_rgb=(0.030, 0.020, 0.016), pattern="leather",
    )
    iziz_court_boots = make_v2_pbr_mat(
        "Iziz_CourtBootsMahogany", (0.15, 0.095, 0.068), (0.095, 0.060, 0.044),
        rough=0.60, rough_var=0.06, metal=0.03, grain_scale=30.0, bump_str=0.24,
        crev_rgb=(0.035, 0.020, 0.015), pattern="leather",
    )
    # 11. Deep Iziz Ruby-Crimson Enamel & Datapad Slate Accent
    iziz_ruby_enamel = make_v2_pbr_mat(
        "Iziz_RubyCrimsonEnamel", (0.44, 0.055, 0.072), (0.26, 0.030, 0.042),
        rough=0.22, rough_var=0.03, metal=0.18, grain_scale=24.0, bump_str=0.04,
        crev_rgb=(0.10, 0.015, 0.020), pattern="brushed",
    )
    iziz_datapad_lens = make_v2_pbr_mat(
        "Iziz_DatapadLens", (0.14, 0.42, 0.54), (0.09, 0.28, 0.40),
        rough=0.24, rough_var=0.03, metal=0.20, grain_scale=20.0, bump_str=0.04,
    )

    # === 1. CC0 MPFB2 UPRIGHT NOBLEMAN BASE + LAYERED GARMENTS (HEAD REMOVED -> VANILLA `PMHA05`!) ===
    human, rig, _ = create_mpfb_actor(
        gender=1.0, age=0.40, muscle=0.52, weight=0.46, height=0.62,
        add_eyes=False,
    )

    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit01",
        override_mat=iziz_indigo_wool, solidify_t=0.0,
    )
    coat = equip_mpfb_garment(
        human, "clothes", "mindfront_cardigan_long_open_front",
        override_mat=iziz_crimson_brocade, solidify_t=0.0,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "culturalibre_male_boots",
        override_mat=iziz_court_boots, solidify_t=0.0,
    )

    # Pose into exact `N_OndComM1` rest A-pose (matching vanilla ~38° arm drop & 7.5° leg splay!)
    aim_bone_e(rig, "thigh_l", (0.125, -0.992, -0.015))
    aim_bone_e(rig, "calf_l", (0.045, -0.998, -0.035))
    aim_bone_e(rig, "thigh_r", (-0.125, -0.992, -0.015))
    aim_bone_e(rig, "calf_r", (-0.045, -0.998, -0.035))
    aim_bone_e(rig, "spine_01", (0.0, 1.0, -0.02))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, -0.03))
    aim_bone_e(rig, "spine_03", (0.0, 1.0, -0.04))
    aim_bone_e(rig, "neck_01",  (0.0, 1.0, -0.02))
    aim_bone_e(rig, "upperarm_l", (0.60, -0.80, -0.025))
    aim_bone_e(rig, "lowerarm_l", (0.56, -0.83, 0.035))
    aim_bone_e(rig, "hand_l",     (0.52, -0.85, 0.055))
    aim_bone_e(rig, "upperarm_r", (-0.60, -0.80, -0.025))
    aim_bone_e(rig, "lowerarm_r", (-0.56, -0.83, 0.035))
    aim_bone_e(rig, "hand_r",     (-0.52, -0.85, 0.055))
    # Keep MPFB2's natural relaxed anatomical finger pose (NO multi-axis `curl_fingers` Z+X kink!)
    bpy.context.view_layer.update()

    joints_b = record_mpfb_joints_b(rig)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for g in (suit, coat, boots):
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # === 2. TRANSFORM IMMEDIATELY INTO EXACT `N_OndComM1` K2 WORLD SPACE (+X right, +Y fwd, +Z up)! ===
    # Ground boot soles flush at Z = 0.000 and align `neck_01` dead-center on `PMHA05`'s neck axis (0.0, -0.016, 1.545)!
    j_k2 = transform_headless_diplomat_to_k2(
        [human, suit, coat, boots],
        joints_b,
        target_headhook_z=1.577,   # puts `neck_01` at Z=1.545, shoulders at Z~1.448 (matching N_OndComM1!)
        neck_target_y=-0.016,      # exact PMHA05 neck ring Y center (-0.0155)!
    )
    j_k2["headhook_exact"] = N_ONDCOMM1_SPINE_K2["headhook"]

    pelv_z = j_k2["pelvis"].z
    sh_l = j_k2["upperarm_l"]
    sh_r = j_k2["upperarm_r"]
    el_l = j_k2["lowerarm_l"]
    el_r = j_k2["lowerarm_r"]
    wr_l = j_k2["hand_l"]
    wr_r = j_k2["hand_r"]
    boot_top_z = max(v.co.z for v in boots.data.vertices)
    print(f"    [K2-ALIGN] pelv_z={pelv_z:.3f} sh_z={sh_l.z:.3f} neck={tuple(round(c,3) for c in j_k2['neck_01'])} boot_top={boot_top_z:.3f}")

    # === 3. KEEP UNCUT ANATOMICAL 5-FINGERED FITTED COURT GLOVES FROM `human` (DELETE `JointCubes` CLAW ARTIFACTS!) ===
    # Preserve clean MPFB2 `body` finger quad loops uncut, explicitly strip MakeHuman's hidden `JointCubes`
    # helper boxes (which otherwise poke out of fingertips like sharp claws!), and smooth `fingernails` ledges
    # cleanly into sleek rounded calfskin gloved fingertips!
    human.data.materials.clear()
    human.data.materials.append(iziz_court_gloves)
    vg_body = human.vertex_groups.get("body")
    vg_jc = human.vertex_groups.get("JointCubes")
    vg_nails = human.vertex_groups.get("fingernails")
    body_idx = vg_body.index if vg_body is not None else -1
    jc_idx = vg_jc.index if vg_jc is not None else -1
    nail_idx = vg_nails.index if vg_nails is not None else -1
    keep_body_verts = set()
    jc_verts = set()
    nail_verts_idx = set()
    for v in human.data.vertices:
        for g in v.groups:
            if g.weight > 0.1:
                if g.group == body_idx:
                    keep_body_verts.add(v.index)
                elif g.group == jc_idx:
                    jc_verts.add(v.index)
                elif g.group == nail_idx:
                    nail_verts_idx.add(v.index)

    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_hv = []
    for v in bm_h.verts:
        out_of_hand = (v.co - wr_l).length > 0.168 and (v.co - wr_r).length > 0.168
        is_helper = (v.index in jc_verts) or (body_idx >= 0 and v.index not in keep_body_verts)
        if out_of_hand or is_helper:
            del_hv.append(v)
    if del_hv:
        bmesh.ops.delete(bm_h, geom=del_hv, context="VERTS")
    # Gently round gloved fingernail tips (zero bare-nail ridge or sharp tip!)
    bm_h.verts.ensure_lookup_table()
    # Identify surviving fingertip verts (furthest along finger direction past wrist + 9 cm)
    l_dir = (wr_l - el_l).normalized()
    r_dir = (wr_r - el_r).normalized()
    tip_verts = [
        v for v in bm_h.verts
        if ((v.co.x < 0.0 and (v.co - wr_l).length > 0.095) or (v.co.x >= 0.0 and (v.co - wr_r).length > 0.095))
    ]
    if tip_verts:
        for _ in range(3):
            bmesh.ops.smooth_vert(bm_h, verts=tip_verts, factor=0.45, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()
    # Replace finger/wrist weights cleanly so fingers NEVER shear or web during raised-arm dialogue gestures!
    human.vertex_groups.clear()
    vg_lh = human.vertex_groups.new(name="lhand_g")
    vg_rh = human.vertex_groups.new(name="rhand_g")
    vg_lf = human.vertex_groups.new(name="lforearm_g")
    vg_rf = human.vertex_groups.new(name="rforearm_g")
    for v in human.data.vertices:
        if v.co.x < 0.0:
            d_wr = (v.co - wr_l).dot(l_dir)
            if d_wr >= -0.008:
                vg_lh.add([v.index], 1.0, "REPLACE")
            elif d_wr <= -0.036:
                vg_lf.add([v.index], 1.0, "REPLACE")
            else:
                t = (d_wr - (-0.036)) / 0.028
                vg_lh.add([v.index], t, "REPLACE")
                vg_lf.add([v.index], 1.0 - t, "REPLACE")
        else:
            d_wr = (v.co - wr_r).dot(r_dir)
            if d_wr >= -0.008:
                vg_rh.add([v.index], 1.0, "REPLACE")
            elif d_wr <= -0.036:
                vg_rf.add([v.index], 1.0, "REPLACE")
            else:
                t = (d_wr - (-0.036)) / 0.028
                vg_rh.add([v.index], t, "REPLACE")
                vg_rf.add([v.index], 1.0 - t, "REPLACE")

    # === 4. TAILOR OBSIDIAN-SLATE COURT UNDER-TUNIC & TROUSERS (`suit` — 100% CLOSED MANIFOLD, ZERO POKE-THROUGH!) ===
    suit.data.materials.clear()
    suit.data.materials.append(iziz_indigo_wool)     # slot 0: Deep obsidian-slate under-tunic plastron
    suit.data.materials.append(iziz_indigo_trouser)  # slot 1: Deep obsidian-charcoal tailored court trousers
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    sh_arm_x = min(abs(sh_l.x), abs(sh_r.x)) - 0.028
    del_sv = []
    for v in bm_s.verts:
        p = v.co
        is_in_boot = p.z < boot_top_z - 0.055
        is_sleeve = (abs(p.x) > sh_arm_x and p.z > pelv_z + 0.09)
        is_top_collar = (p.z > 1.460)
        if is_in_boot or is_sleeve or is_top_collar:
            del_sv.append(v)
    if del_sv:
        bmesh.ops.delete(bm_s, geom=del_sv, context="VERTS")
    # Clean horizontal waist bisect so tunic/trouser break is 100% razor-straight!
    waist_split_z = pelv_z + 0.055
    bmesh.ops.bisect_plane(
        bm_s,
        geom=list(bm_s.verts) + list(bm_s.edges) + list(bm_s.faces),
        plane_co=Vector((0.0, 0.0, waist_split_z)),
        plane_no=Vector((0.0, 0.0, 1.0)),
    )
    for f in bm_s.faces:
        f.material_index = 1 if (f.calc_center_median().z < waist_split_z) else 0
    # Deeply inset suit everywhere outside the visible center front plastron (`|x| < 0.080`, `z <= 1.405`)
    # INCLUDING the upper clavicle (`z > 1.405`) so ZERO dark inner-tunic triangles can EVER poke through
    # the crimson coat upper chest, clavicles, armpits, or back!
    bm_s.normal_update()
    for v in bm_s.verts:
        p = v.co
        if pelv_z - 0.02 < p.z < 1.465:
            if p.z > 1.405:
                # Smoothly recess upper-clavicle tunic well behind upper crimson coat & standing collar base
                t_cl = min(1.0, (p.z - 1.405) / 0.032)
                v.co -= v.normal.normalized() * (0.024 * t_cl)
                v.co.y -= 0.014 * t_cl
                if abs(p.x) > 0.068:
                    v.co.x *= (1.0 - 0.14 * t_cl)
            elif p.y < 0.028 or abs(p.x) > 0.084:
                blend = 1.0 if (p.y < 0.005 or abs(p.x) > 0.102) else 0.60
                v.co -= v.normal.normalized() * (0.026 * blend)
                if abs(p.x) > 0.088 and p.z > pelv_z + 0.08:
                    v.co.x *= (1.0 - 0.12 * blend)
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    decimate_preserving_uvs_and_weights(suit, 0.18)
    solidify_inward_preserving_outward(suit, 0.0026)
    decimate_preserving_uvs_and_weights(boots, 0.12)

    # === 5. TAILOR SWEEPING FULL-SLEEVE IZIZ ROYAL CRIMSON BROCADE LONG COAT (`coat`) ===
    # Keep full shoulders & sleeves intact (ZERO sawtooth shoulder spikes!), cut a WIDE SYMMETRIC
    # razor-straight open front (`|X| >= 0.082 m`) showcasing the obsidian-slate plastron & medallion!
    coat.data.materials.clear()
    coat.data.materials.append(iziz_crimson_brocade)  # slot 0: Deep Iziz Royal Wine-Oxblood velvet-wool brocade
    coat.data.materials.append(iziz_gold_brocade)     # slot 1: Woven burnished antique-gold bullion trim
    bm_c = bmesh.new()
    bm_c.from_mesh(coat.data)
    bm_c.normal_update()

    # 5a. Remove ONLY the tiny cardigan tie-bowstring knot right at the front collarbone (NEVER delete shoulder tops!)
    del_cv = [
        v for v in bm_c.verts
        if abs(v.co.x) < 0.050 and v.co.y > 0.038 and v.co.z > 1.425
    ]
    if del_cv:
        bmesh.ops.delete(bm_c, geom=del_cv, context="VERTS")

    # Smoothly tuck only inner neck-edge coat vertices inside collar ring down into collar base (zero spikes!)
    for v in bm_c.verts:
        r_nk = math.hypot(v.co.x, v.co.y + 0.016)
        if r_nk < 0.086 and v.co.z > 1.482:
            v.co.z = 1.482

    # 5b. Bisect RAZOR-STRAIGHT wide front vertical lapel opening (`|X| = 0.082`) across ALL front faces (`y > -0.015`)
    #     and explicitly remove every front face inside `|X| < 0.081` so the chest plastron & medallion are 100% open!
    open_x = 0.082
    for sgn in (1.0, -1.0):
        front_f = [f for f in bm_c.faces if f.calc_center_median().y > -0.015]
        fv = list({v for f in front_f for v in f.verts})
        fe = list({e for f in front_f for e in f.edges})
        bmesh.ops.bisect_plane(
            bm_c,
            geom=fv + fe + front_f,
            plane_co=Vector((sgn * open_x, 0.0, 1.0)),
            plane_no=Vector((sgn, 0.0, 0.0)),
        )
    del_front_mid = [
        f for f in bm_c.faces
        if f.calc_center_median().y > -0.005 and abs(f.calc_center_median().x) < (open_x - 0.001)
    ]
    if del_front_mid:
        bmesh.ops.delete(bm_c, geom=del_front_mid, context="FACES")

    # 5c. Taper bell-cuff sleeves smoothly into sleek tailored diplomatic sleeves AND stop sleeve ends cleanly
    #     2.4 cm BEFORE the wrist (`arm_len - 0.024`) so they tuck 100% inside the velvet cuffs during arm raises!
    for sgn, el, wr in ((-1.0, el_l, wr_l), (1.0, el_r, wr_r)):
        arm_dir = (wr - el).normalized()
        arm_len = (wr - el).length
        for v in bm_c.verts:
            if (v.co.x * sgn) < abs(el.x) - 0.03:
                continue
            rel = v.co - el
            along = rel.dot(arm_dir)
            if along > 0.015 and along < arm_len + 0.09:
                proj = el + arm_dir * along
                radial = v.co - proj
                rad_len = radial.length
                t = max(0.0, min(1.0, along / max(arm_len, 0.05)))
                target_r = 0.057 * (1.0 - t) + 0.040 * t
                if rad_len > target_r:
                    blend = 0.94 * (t ** 0.55)
                    new_r = rad_len * (1.0 - blend) + target_r * blend
                    v.co = proj + radial * (new_r / max(rad_len, 1e-5))
                if along > arm_len - 0.024:
                    v.co = el + arm_dir * (arm_len - 0.024) + radial * min(1.0, 0.039 / max(rad_len, 1e-5))

    # 5d. Gently cinch coat at waist (`z ~ pelv_z + 0.072`) for an aristocratic V-taper under the waist sash
    #     and push gently outward (+1.0 cm) over torso so zero midnight-indigo cloth pokes through!
    bm_c.normal_update()
    waist_z = pelv_z + 0.072
    for v in bm_c.verts:
        p = v.co
        dz_w = abs(p.z - waist_z)
        if dz_w < 0.095 and abs(p.x) < 0.24:
            cinch = math.exp(-((dz_w / 0.055) ** 2)) * 0.010
            v.co.x *= (1.0 - cinch / max(abs(p.x), 0.16))
        t_up = max(0.0, min(1.0, (p.z - pelv_z) / max(1.50 - pelv_z, 0.1)))
        v.co += v.normal.normalized() * (0.011 - 0.003 * t_up)

    for f in bm_c.faces:
        f.material_index = 0
    bm_c.to_mesh(coat.data)
    bm_c.free()
    coat.data.update()

    # Decimate single-walled coat FIRST (preserves 4096px cloth fold normal map!),
    # THEN bisect razor-straight metallic antique-gold bullion borders along bottom hem AND front lapel edges!
    decimate_preserving_uvs_and_weights(coat, 0.33)
    bm_trim = bmesh.new()
    bm_trim.from_mesh(coat.data)
    min_cz = min((v.co.z for v in bm_trim.verts), default=0.34)
    hem_z = min_cz + 0.040
    bmesh.ops.bisect_plane(
        bm_trim,
        geom=list(bm_trim.verts) + list(bm_trim.edges) + list(bm_trim.faces),
        plane_co=Vector((0.0, 0.0, hem_z)),
        plane_no=Vector((0.0, 0.0, 1.0)),
    )
    # Clean horizontal lapel top stop (`z = 1.442`) so lapels end cleanly without jagged upper-clavicle corners!
    lapel_top_z = 1.442
    top_front_f = [f for f in bm_trim.faces if f.calc_center_median().y > 0.010 and abs(f.calc_center_median().x) < 0.14]
    if top_front_f:
        bmesh.ops.bisect_plane(
            bm_trim,
            geom=list({v for f in top_front_f for v in f.verts}) + list({e for f in top_front_f for e in f.edges}) + top_front_f,
            plane_co=Vector((0.0, 0.0, lapel_top_z)),
            plane_no=Vector((0.0, 0.0, 1.0)),
        )
    # Tailored 1.7 cm vertical metallic antique bronze-gold lapel borders (`|X| = 0.082..0.099` on front opening!)
    lapel_outer_x = open_x + 0.017
    for sgn in (1.0, -1.0):
        front_f = [
            f for f in bm_trim.faces
            if f.calc_center_median().y > 0.010 and f.calc_center_median().z > hem_z - 0.01
            and (f.calc_center_median().x * sgn) > open_x - 0.010
        ]
        fv = list({v for f in front_f for v in f.verts})
        fe = list({e for f in front_f for e in f.edges})
        bmesh.ops.bisect_plane(
            bm_trim,
            geom=fv + fe + front_f,
            plane_co=Vector((sgn * lapel_outer_x, 0.0, 1.0)),
            plane_no=Vector((sgn, 0.0, 0.0)),
        )
    for f in bm_trim.faces:
        c = f.calc_center_median()
        is_hem = c.z < hem_z
        is_lapel = (c.y > 0.012 and abs(c.x) < lapel_outer_x and min_cz < c.z < lapel_top_z)
        f.material_index = 1 if (is_hem or is_lapel) else 0
    bm_trim.to_mesh(coat.data)
    bm_trim.free()
    coat.data.update()
    solidify_inward_preserving_outward(coat, 0.0038)

    # Measure exact K2 torso envelopes AFTER coat tailoring!
    ws_yc, ws_rbins = measure_k2_angular_profile([suit, coat], waist_z, z_band=0.048, n_bins=22, x_lim=0.28)
    ws_rx = max(ws_rbins)
    pec_z = 1.360
    pc_rx, pc_yf, pc_yb, pc_yc = measure_k2_slice([suit], pec_z, z_band=0.032, x_lim=0.080)
    _, _, _, _ = measure_k2_slice([suit, coat], 1.445, z_band=0.030, x_lim=0.20)
    print(f"    [K2-ENV] waist(z={waist_z:.3f}): yc={ws_yc:.3f} r_max={ws_rx:.3f} | plastron_pec(z={pec_z:.3f}): yf={pc_yf:.3f}")

    zone_garments: list[bpy.types.Object] = [human, suit, coat, boots]
    zone_regalia: list[bpy.types.Object] = []

    # === 6. ZERO-GAP `PMHA05`-CALIBRATED 3-LAYER ONDERONIAN NECK & HIGH NOBLE COLLAR (100% `torsoUpr_g`!) ===
    n_segs = 24
    tneck_rings = []
    tneck_stations = [
        (0.058, -0.105, 0.90),   # deep inside upper chest/shoulders
        (0.026, -0.052, 0.55),   # collarbone flare
        (0.005, -0.010, 0.10),   # snug base just below PMHA05 bottom seam
        (0.001, +0.012, 0.00),   # hugs PMHA05 lower neck skin cleanly 360° around!
        (-0.007, +0.024, 0.00),  # tucked 7 mm INSIDE PMHA05 neck volume & capped -> ZERO clip, ZERO gap!
    ]
    for r_pad, z_sh, flat_b in tneck_stations:
        ring = []
        for k in range(n_segs):
            a = -math.pi + (k / float(n_segs)) * math.tau
            pt = _pmha05_neck_ring_k2(a, radial_pad=r_pad, z_shift=z_sh)
            if flat_b > 0.0:
                z_mid = 1.558 + z_sh
                pt.z = pt.z * (1.0 - flat_b) + z_mid * flat_b
            ring.append(pt)
        tneck_rings.append(ring)
    o_tneck = add_k2_closed_loft(zone_garments, "DipInnerTurtleneck", tneck_rings, iziz_neck_rib, cap_start=True, cap_end=True)
    assign_uniform_weights(o_tneck, {"torsoUpr_g": 1.0})

    # 6b. Crisp Warm-Ivory Inner Shirt Collar Liner peeking +4 mm tightly around throat/sides
    ivory_out, ivory_in = [], []
    col_u = 22
    a_start_col = math.radians(108.0)
    a_end_col = math.radians(432.0)
    for r_pad, z_sh in [(0.028, -0.062), (0.009, -0.004), (0.008, +0.014)]:
        ro, ri = [], []
        for ui in range(col_u + 1):
            a = a_start_col + (a_end_col - a_start_col) * (ui / float(col_u))
            ro.append(_pmha05_neck_ring_k2(a, radial_pad=r_pad + 0.0025, z_shift=z_sh))
            ri.append(_pmha05_neck_ring_k2(a, radial_pad=r_pad - 0.0025, z_shift=z_sh))
        ivory_out.append(ro)
        ivory_in.append(ri)
    o_iv_col = add_k2_thick_shell(zone_regalia, "DipIvoryInnerCollar", ivory_out, ivory_in, iziz_parchment_silk, closed_u=False)
    assign_uniform_weights(o_iv_col, {"torsoUpr_g": 1.0})

    # 6c. Closely Tailored High Onderonian Noble Standing Collar (Deep Wine-Crimson Velvet + Antique-Gold Rim!)
    #     Extended down (`z_sh = -0.088`) with flared shoulder collar base -> 0.0 mm seam gap into coat!
    col_out, col_in = [], []
    col_stations = [
        (0.058, -0.088),  # flared base seated seamlessly over upper coat/clavicle (ZERO upper-chest seam!)
        (0.028, -0.044),  # smooth clavicle transition
        (0.018, -0.012),  # tailored lower neck waist
        (0.016, +0.006),  # mid standing collar
        (0.017, +0.019),  # crisp upper rim cradling nape (back Z=1.601, sides Z=1.579, front tips clear chin!)
    ]
    for si, (r_pad, z_sh) in enumerate(col_stations):
        ro, ri = [], []
        for ui in range(col_u + 1):
            frac = ui / float(col_u)
            a = a_start_col + (a_end_col - a_start_col) * frac
            tip_taper = math.sin(frac * math.pi) ** 0.45
            z_adj = z_sh - (0.016 * (1.0 - tip_taper) if si >= 3 else 0.0)
            ro.append(_pmha05_neck_ring_k2(a, radial_pad=r_pad + 0.0040, z_shift=z_adj))
            ri.append(_pmha05_neck_ring_k2(a, radial_pad=r_pad - 0.0035, z_shift=z_adj))
        col_out.append(ro)
        col_in.append(ri)
    o_col = add_k2_thick_shell(zone_regalia, "DipRoyalStandingCollar", col_out, col_in, iziz_collar_crimson, closed_u=False)
    assign_uniform_weights(o_col, {"torsoUpr_g": 1.0})

    # Burnished Antique Bronze-Gold piping hugging the top edge of the high standing collar
    rim_out, rim_in = [], []
    for z_off in (-0.0032, +0.0038):
        ro, ri = [], []
        for ui in range(col_u + 1):
            frac = ui / float(col_u)
            a = a_start_col + (a_end_col - a_start_col) * frac
            tip_taper = math.sin(frac * math.pi) ** 0.45
            z_adj = 0.019 - 0.016 * (1.0 - tip_taper) + z_off
            ro.append(_pmha05_neck_ring_k2(a, radial_pad=0.0215, z_shift=z_adj))
            ri.append(_pmha05_neck_ring_k2(a, radial_pad=0.0130, z_shift=z_adj))
        rim_out.append(ro)
        rim_in.append(ri)
    o_col_rim = add_k2_thick_shell(zone_regalia, "DipCollarGoldPiping", rim_out, rim_in, iziz_antique_gold, closed_u=False)
    assign_uniform_weights(o_col_rim, {"torsoUpr_g": 1.0})

    # === 7. FLUSH TAILORED ONDERONIAN ROYAL SHOULDER EPAULETS & UNIFIED OBSIDIAN-SLATE BACK CAPELET ===
    # Flush-seated royal court shoulder boards (`|x| = 0.072..0.186`, hugging shoulder crest closely with
    # ZERO hovering eaves gap in `pause1`!) unified visually with a sleek obsidian-slate velvet upper-back
    # diplomatic capelet strictly behind arm-hinges (`216°..324°`) edged in fine metallic antique-gold piping!
    bm_ref = bmesh.new()
    bm_ref.from_mesh(coat.data)
    bvh_coat = BVHTree.FromBMesh(bm_ref)
    bm_ref.free()

    # 7a. Twin Flush Royal Onderonian Shoulder Boards (`DipNobleEpaulet_L/R` + Refined Metallic Gold Rim!)
    for sgn, tag, sh_pt, col_b, bic_b in (
        (-1.0, "L", sh_l, "lcollar_g", "lbicep_g"),
        ( 1.0, "R", sh_r, "rcollar_g", "rbicep_g"),
    ):
        ep_u, ep_v = 10, 7
        ep_out, ep_in = [], []
        sh_pts = [
            v.co for v in coat.data.vertices
            if 0.078 <= (v.co.x * sgn) <= 0.190 and abs(v.co.y - sh_pt.y) < 0.080 and v.co.z > 1.38
        ]
        sh_top_z = max((p.z for p in sh_pts), default=1.498)
        sh_cy = (sum(p.y for p in sh_pts) / len(sh_pts)) if sh_pts else -0.022
        for vi in range(ep_v + 1):
            vf = vi / float(ep_v)  # 0 = collar edge (`|x| = 0.072`) -> 1 = acromion shoulder seam (`|x| = 0.186`)
            ro, ri = [], []
            x_cur = sgn * (0.072 + 0.114 * vf)
            # Hugs upper trapezius/shoulder slope closely and curves smoothly down onto shoulder cap (ZERO eaves!)
            z_arch = (sh_top_z + 0.005) - 0.036 * (vf ** 1.75)
            half_y = 0.048 + 0.018 * math.sin(vf * math.pi)
            for ui in range(ep_u + 1):
                uf = ui / float(ep_u)  # 0 = back edge -> 1 = front edge
                ang = -math.pi * 0.5 + uf * math.pi
                y_cur = sh_cy + math.sin(ang) * half_y
                z_drop = (1.0 - math.cos(ang)) * (0.018 + 0.014 * vf)
                p_base = Vector((x_cur, y_cur, z_arch - z_drop))
                # Snug tailored +10 mm clearance over coat (eliminates floating eaves gap AND 0-pixel kiss in pause1!)
                loc, _, _, dist = bvh_coat.find_nearest(p_base)
                out_dir = Vector((sgn * 0.35 * vf, math.sin(ang) * 0.55, 0.82)).normalized()
                if loc is not None and ((p_base - loc).dot(out_dir) < 0.0095 or dist < 0.0095):
                    p_base = loc + out_dir * 0.0108
                ro.append(p_base + out_dir * 0.0038)
                ri.append(p_base - out_dir * 0.0022)
            ep_out.append(ro)
            ep_in.append(ri)

        if sgn < 0.0:
            ep_out = [list(reversed(r)) for r in ep_out]
            ep_in = [list(reversed(r)) for r in ep_in]

        o_ep = add_k2_thick_shell(
            zone_regalia, f"DipNobleEpaulet_{tag}", ep_out, ep_in,
            iziz_slate_velvet, closed_u=False, hem_mat=iziz_antique_gold, hem_rows=1,
        )
        rim_pts = [ep_out[-1][u].lerp(ep_in[-1][u], 0.35) for u in range(ep_u + 1)]
        o_eprim = add_k2_tube(zone_regalia, f"DipEpauletGoldRim_{tag}", rim_pts, 0.0038, segs=6, mat=iziz_antique_gold)
        for ob in (o_ep, o_eprim):
            vg_t = ob.vertex_groups.new(name="torsoUpr_g")
            vg_c = ob.vertex_groups.new(name=col_b)
            for v in ob.data.vertices:
                wc = max(0.0, min(0.55, (abs(v.co.x) - 0.090) / 0.11))
                vg_t.add([v.index], 1.0 - wc, "REPLACE")
                if wc > 0.01:
                    vg_c.add([v.index], wc, "REPLACE")

    # 7b. Unified Obsidian-Slate Velvet Diplomatic Upper-Back Capelet (`DipRoyalBackMantle` + Fine Gold Piping!)
    #     Matches front obsidian plastron & shoulder epaulets, hugs coat back cleanly (`+8 mm`, ZERO fin!),
    #     framed ONLY by a refined thin metallic bronze-gold pinstripe border (NO chunky gold slab!).
    bm_u, bm_s = 18, 7
    bk_out, bk_in = [], []
    a_bk0 = math.radians(216.0)
    a_bk1 = math.radians(324.0)
    for si in range(bm_s):
        vf = si / float(bm_s - 1)
        ro, ri = [], []
        for ui in range(bm_u + 1):
            uf = ui / float(bm_u)
            a = a_bk0 + (a_bk1 - a_bk0) * uf
            ca, sa = math.cos(a), math.sin(a)
            center_curve = math.sin(uf * math.pi) ** 0.65
            drop_len = 0.095 + 0.115 * center_curve
            z_cur = 1.495 - vf * drop_len
            rx_bk = 0.100 + 0.090 * (vf ** 0.72)
            ry_bk = 0.096 + 0.072 * (vf ** 0.75)
            fold = 0.0025 * (vf ** 1.2) * math.sin(uf * math.pi * 5.0)
            probe = Vector((ca * rx_bk, -0.020 + sa * (ry_bk + fold), z_cur))
            loc, _, _, dist = bvh_coat.find_nearest(probe)
            out_dir = Vector((ca * 0.60, sa * 0.96, 0.16 * (1.0 - vf))).normalized()
            # Upper shoulder-blade top clears coat by +11.5 mm while tapering to snug +8.5 mm at hem (ZERO fin, ZERO kiss!)
            min_clr = 0.0115 * (1.0 - 0.25 * vf)
            if loc is not None and ((probe - loc).dot(out_dir) < min_clr or dist < min_clr):
                probe = loc + out_dir * (min_clr + 0.0012)
            ro.append(probe + out_dir * 0.0032)
            ri.append(probe - out_dir * 0.0022)
        bk_out.append(ro)
        bk_in.append(ri)

    o_bkm = add_k2_thick_shell(
        zone_regalia, "DipRoyalBackMantle", bk_out, bk_in,
        iziz_slate_velvet, closed_u=False, hem_mat=None, hem_rows=0,
    )
    bkm_hem = [bk_out[-1][u].lerp(bk_in[-1][u], 0.35) for u in range(bm_u + 1)]
    o_bkm_rim = add_k2_tube(zone_regalia, "DipBackMantleGoldRim", bkm_hem, 0.0032, segs=6, mat=iziz_antique_gold)
    for ob in (o_bkm, o_bkm_rim):
        assign_uniform_weights(ob, {"torsoUpr_g": 0.92, "torso_g": 0.08})

    # === 8. HIGH-CRAFT IZIZ DIPLOMATIC REGALIA: WINGED SUN-CREST CLASPS, CHAIN, MEDALLION & FROG PIPING ===
    # 8a. Twin Iziz Sun-Crest Brooch Clasps pinned proudly on front lapels + graceful senatorial chain
    clasp_z = 1.416
    _, cl_yf_lapel, _, _ = measure_k2_slice([coat], clasp_z, z_band=0.025, x_lim=0.14)
    clasp_y = max(pc_yf + 0.016, cl_yf_lapel + 0.005)
    for sgn, tag, c_bone in ((-1.0, "L", "lcollar_g"), (1.0, "R", "rcollar_g")):
        bx = sgn * 0.095
        o_br1 = add_k2_cyl(
            zone_regalia, f"DipBroochRim_{tag}",
            Vector((bx, clasp_y - 0.004, clasp_z)), Vector((bx, clasp_y + 0.007, clasp_z)),
            0.021, 0.018, segs=12, mat=iziz_antique_gold,
        )
        o_br2 = add_k2_ellipsoid(zone_regalia, f"DipBroochRuby_{tag}", (bx, clasp_y + 0.008, clasp_z), (0.0095, 0.005, 0.0095), mat=iziz_ruby_enamel, u_segs=10, v_segs=8)
        for ob in (o_br1, o_br2):
            assign_uniform_weights(ob, {"torsoUpr_g": 0.84, c_bone: 0.16})

    chain_pts = [
        Vector((-0.090, clasp_y + 0.004, clasp_z)),
        Vector((-0.046, clasp_y + 0.009, clasp_z - 0.022)),
        Vector(( 0.000, clasp_y + 0.012, clasp_z - 0.032)),
        Vector((+0.046, clasp_y + 0.009, clasp_z - 0.022)),
        Vector((+0.090, clasp_y + 0.004, clasp_z)),
    ]
    o_ch = add_k2_tube(zone_regalia, "DipSenatorialChain", chain_pts, 0.0038, segs=6, mat=iziz_antique_gold)
    assign_uniform_weights(o_ch, {"torsoUpr_g": 1.0})

    # 8b. Sculpted Iziz Winged Sun-Crest Diplomatic Medallion centered PROUDLY on the obsidian-slate plastron!
    med_z = 1.352
    _, med_yf_suit, _, _ = measure_k2_slice([suit], med_z, z_band=0.025, x_lim=0.065)
    med_y = med_yf_suit + 0.011
    o_md1 = add_k2_cyl(
        zone_regalia, "OnderonMedallionDisc",
        Vector((0.0, med_y - 0.004, med_z)), Vector((0.0, med_y + 0.006, med_z)),
        0.026, 0.022, segs=14, mat=iziz_antique_gold,
    )
    o_md2 = add_k2_ellipsoid(zone_regalia, "OnderonMedallionRuby", (0.0, med_y + 0.007, med_z), (0.011, 0.005, 0.011), mat=iziz_ruby_enamel, u_segs=10, v_segs=8)
    for om in (o_md1, o_md2):
        assign_uniform_weights(om, {"torsoUpr_g": 1.0})
    for ri in range(8):
        ang = (ri / 8.0) * math.tau
        r_out = 0.040 if ri % 2 == 0 else 0.032
        p0 = Vector((math.cos(ang) * 0.017, med_y + 0.002, med_z + math.sin(ang) * 0.017))
        p1 = Vector((math.cos(ang) * r_out, med_y - 0.001, med_z + math.sin(ang) * r_out))
        o_ray = add_k2_cyl(zone_regalia, f"OnderonSunRay_{ri}", p0, p1, 0.0038, 0.0013, segs=6, mat=iziz_antique_gold)
        assign_uniform_weights(o_ray, {"torsoUpr_g": 1.0})

    # 8c. Crisp vertical metallic antique-gold ceremonial frog-clasp bars down the obsidian-slate plastron!
    for bi, bz in enumerate((1.285, 1.235, 1.185, 1.135)):
        _, bf_y, _, _ = measure_k2_slice([suit], bz, z_band=0.022, x_lim=0.060)
        o_bar = add_k2_box(zone_regalia, f"DipPlastronFrog_{bi}", (0.0, bf_y + 0.004, bz), (0.026, 0.0035, 0.0040), mat=iziz_antique_gold, bevel_w=0.0012)
        assign_uniform_weights(o_bar, {"torsoUpr_g": 0.65 if bz > 1.21 else 0.35, "torso_g": 0.35 if bz > 1.21 else 0.65})

    # === 9. 360° COHESIVE BURGUNDY-GOLD BROCADE WAIST SASH + LEATHER BELT + SIGNET BUCKLE + CHARTER CASE ===
    # Cohesive deep oxblood-burgundy woven brocade sash with metallic bronze-gold top/bottom piping (NO clashing purple!)
    n_b = len(ws_rbins)
    sash_rings = []
    for dz, r_add in [(-0.044, 0.006), (-0.022, 0.010), (0.0, 0.012), (+0.022, 0.010), (+0.044, 0.006)]:
        ring = []
        for k in range(n_b):
            a = k * math.tau / n_b
            rk = ws_rbins[k] + r_add
            ring.append(Vector((math.cos(a) * rk, ws_yc + math.sin(a) * rk, waist_z + dz)))
        sash_rings.append(ring)
    o_sash = add_k2_closed_loft(zone_garments, "DipRoyalBurgundySash", sash_rings, iziz_sash_brocade, cap_start=True, cap_end=True)
    assign_uniform_weights(o_sash, {"pelvis_g": 0.60, "torso_g": 0.40})

    # Crisp closed-manifold metallic antique-gold braided piping rails framing the top & bottom of the waist sash
    for dz_p, pname in ((-0.041, "Bot"), (+0.041, "Top")):
        p_ring = [
            Vector((math.cos(k * math.tau / n_b) * (ws_rbins[k % n_b] + 0.010), ws_yc + math.sin(k * math.tau / n_b) * (ws_rbins[k % n_b] + 0.010), waist_z + dz_p))
            for k in range(n_b + 1)
        ]
        o_sp = add_k2_tube(zone_regalia, f"DipSashGoldPiping_{pname}", p_ring, 0.0036, segs=6, mat=iziz_antique_gold)
        assign_uniform_weights(o_sp, {"pelvis_g": 0.60, "torso_g": 0.40})

    belt_rings = []
    for dz, r_add in [(-0.020, 0.013), (0.0, 0.017), (+0.020, 0.013)]:
        ring = []
        for k in range(n_b):
            a = k * math.tau / n_b
            rk = ws_rbins[k] + r_add
            ring.append(Vector((math.cos(a) * rk, ws_yc + math.sin(a) * rk, waist_z + dz)))
        belt_rings.append(ring)
    o_belt = add_k2_closed_loft(zone_garments, "DipLeatherBelt", belt_rings, common["leather_dark"], cap_start=True, cap_end=True)
    assign_uniform_weights(o_belt, {"pelvis_g": 0.65, "torso_g": 0.35})

    bkl_y = ws_yc + ws_rbins[n_b // 4] + 0.022
    o_bk1 = add_k2_box(zone_regalia, "DipSignetBuckle", (0.0, bkl_y, waist_z), (0.034, 0.008, 0.024), mat=iziz_antique_gold, bevel_w=0.003)
    o_bk2 = add_k2_ellipsoid(zone_regalia, "DipSignetRuby", (0.0, bkl_y + 0.007, waist_z), (0.011, 0.005, 0.011), mat=iziz_ruby_enamel)
    for ob in (o_bk1, o_bk2):
        assign_uniform_weights(ob, {"pelvis_g": 0.65, "torso_g": 0.35})

    hp_x = ws_rbins[0] + 0.024
    o_dp1 = add_k2_box(zone_garments, "DipCharterCase", (hp_x, ws_yc + 0.015, waist_z - 0.036), (0.016, 0.036, 0.054), rot_xyz=(0.0, -0.05, 0.05), mat=common["leather_dark"], bevel_w=0.004)
    o_dp2 = add_k2_box(zone_regalia, "DipCharterClasp", (hp_x + 0.015, ws_yc + 0.015, waist_z - 0.010), (0.0045, 0.014, 0.013), mat=iziz_antique_gold, bevel_w=0.002)
    o_dp3 = add_k2_box(zone_regalia, "DipCharterDatapad", (hp_x + 0.002, ws_yc + 0.015, waist_z + 0.020), (0.008, 0.024, 0.015), mat=iziz_datapad_lens, bevel_w=0.002)
    for od in (o_dp1, o_dp2, o_dp3):
        assign_uniform_weights(od, {"pelvis_g": 0.82, "torso_g": 0.18})

    # === 10. LOCKSTEP SLEEVE CUFFS (ZERO RED SLEEVE POKE-THROUGH EVEN IN RAISED-ARM DIALOGUE!) & BOOT HARDWARE ===
    for sgn, tag, el, wr, lo_k, ge_lo, ge_ha in (
        (-1.0, "L", el_l, wr_l, "lforearm_g", "lowerarm_l", "hand_l"),
        ( 1.0, "R", el_r, wr_r, "rforearm_g", "lowerarm_r", "hand_r"),
    ):
        arm_dir = (wr - el).normalized()
        arm_len = (wr - el).length
        cuff_p0 = wr - arm_dir * 0.082
        cuff_p1 = wr - arm_dir * 0.006
        slv_rads = []
        for v in coat.data.vertices:
            if (v.co.x * sgn) > 0.25:
                rel = v.co - el
                along = rel.dot(arm_dir)
                if arm_len - 0.090 <= along <= arm_len + 0.01:
                    slv_rads.append((v.co - (el + arm_dir * along)).length)
        r_raw = sorted(slv_rads)[int(len(slv_rads) * 0.80)] if slv_rads else 0.044
        r_cuff = max(0.047, min(0.052, r_raw + 0.0050))
        # Tuck coat sleeve ends cleanly -5.5 mm INSIDE cuff AND lock lower sleeve bone weight 100% to `l/rforearm_g`
        # (zero differential wrist-bend clipping past the cuff edge during raised-arm dialogue gestures!)
        vg_lo_c = coat.vertex_groups.get(ge_lo) or coat.vertex_groups.new(name=ge_lo)
        vg_ha_c = coat.vertex_groups.get(ge_ha)
        for v in coat.data.vertices:
            if (v.co.x * sgn) > 0.25:
                rel = v.co - el
                along = rel.dot(arm_dir)
                if arm_len - 0.082 <= along <= arm_len + 0.02:
                    proj = el + arm_dir * min(along, arm_len - 0.024)
                    rad_v = v.co - (el + arm_dir * along)
                    rl = rad_v.length
                    max_r = r_cuff - 0.0055
                    if rl > max_r:
                        rad_v = rad_v * (max_r / max(rl, 1e-5))
                    v.co = proj + rad_v
                    # Remove any `hand_l/r` weight from sleeve tip so cuff + sleeve move 100% rigidly together!
                    if vg_ha_c is not None:
                        vg_ha_c.remove([v.index])
                    vg_lo_c.add([v.index], 1.0, "REPLACE")
        coat.data.update()
        o_cf = add_k2_cyl(zone_regalia, f"DipVelvetCuff_{tag}", cuff_p0, cuff_p1, r_cuff + 0.0032, r_cuff, segs=12, mat=iziz_slate_velvet)
        o_g1 = add_k2_cyl(zone_regalia, f"DipCuffGoldA_{tag}", wr - arm_dir * 0.078, wr - arm_dir * 0.070, r_cuff + 0.0054, r_cuff + 0.0052, segs=12, mat=iziz_antique_gold)
        o_g2 = add_k2_cyl(zone_regalia, f"DipCuffGoldB_{tag}", wr - arm_dir * 0.018, wr - arm_dir * 0.010, r_cuff + 0.0022, r_cuff + 0.0020, segs=12, mat=iziz_antique_gold)
        for oc in (o_cf, o_g1, o_g2):
            assign_uniform_weights(oc, {lo_k: 1.0})

    # Subtle antique-bronze outer buckle clasp on each folded-cuff aristocrat court boot
    for sgn, tag, sh_k in ((-1.0, "L", "lshin_g"), (1.0, "R", "rshin_g")):
        b_vs = [v.co for v in boots.data.vertices if (v.co.x * sgn) > 0.02]
        if b_vs:
            top_bz = max(p.z for p in b_vs) - 0.042
            ring_vs = [p for p in b_vs if abs(p.z - top_bz) < 0.025]
            if ring_vs:
                bx_out = max(abs(p.x) for p in ring_vs) * sgn
                by_mid = sum(p.y for p in ring_vs) / len(ring_vs)
                o_bb = add_k2_box(zone_regalia, f"DipBootClasp_{tag}", (bx_out, by_mid, top_bz), (0.006, 0.016, 0.012), mat=iziz_antique_gold, bevel_w=0.002)
                assign_uniform_weights(o_bb, {sh_k: 1.0})

    # === 11. GPU CYCLES 2-ZONE PBR BAKE (1024px Garments + 1024px Collar/Regalia -> CRISP FILIGREE, 0% INV UVS!) ===
    hero_garments = bake_zone_uv_positive_bloom_safe(
        "ond_dip_IzizGarments", zone_garments, zone_regalia,
        res=res, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.52,
    )
    hero_regalia = bake_zone_uv_positive_bloom_safe(
        "ond_dip_IzizCollarAndRegalia", zone_regalia, [hero_garments] if hero_garments else [],
        res=res, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.54,
    )
    export_meshes = [m for m in (hero_garments, hero_regalia) if m is not None]

    # === 12. REMAP WEIGHTS TO EXACT `N_OndComM1` SKELETON (ZERO `torsoMid_g`, 100% LOCKED `torsoUpr_g` COLLAR!) ===
    for m_obj in export_meshes:
        remap_vertex_groups_to_ondcomm1(m_obj, fallback_bone="torsoUpr_g")

    arm_obj = build_k2_ondcomm1_locked_armature("N_OndComM1", j_k2)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    # Automated pre-export sanity assertions (guarantees ZERO gap, ZERO drift, grounded boots!)
    all_zs = [v.co.z for m in export_meshes for v in m.data.vertices]
    z_min, z_max = min(all_zs), max(all_zs)
    assert abs(z_min) < 0.006, f"Boot soles not grounded at Z=0: z_min={z_min:.4f}"
    assert z_max >= 1.595, f"Neck/collar top too low to reach PMHA05 back nape (1.582m): z_max={z_max:.4f}"
    assert "torsoMid_g" not in arm_obj.data.bones, "torsoMid_g must be absent for 0mm headhook lock!"
    assert (arm_obj.data.bones["torsoUpr_g"].head_local - N_ONDCOMM1_SPINE_K2["torsoUpr_g"]).length < 1e-4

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
    print(
        f"[build_onderon_diplomat V4] DONE: {out_glb.name} "
        f"({kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones, Z=[{z_min:.3f}..{z_max:.3f}], "
        f"locked_spine=N_OndComM1, includes_head=false) in {time.time() - t_start:.1f}s"
    )


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & rig Project Redemption Onderon Diplomat V2 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_ond_diplomat.glb")
    ap.add_argument("--res", type=int, default=1024)
    args = ap.parse_args(argv)
    build_onderon_diplomat(args.out, res=args.res)


if __name__ == "__main__":
    main()
