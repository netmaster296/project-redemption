#!/usr/bin/env python3
"""
Project Redemption -- Wave 5 Lane C Hero Companion `PR_Human_v1` Character Asset:
Mikal (The Disciple) (`pack/models/pr_npc_mikal.glb`)
Republic Historian & Former Jedi Padawan (Dantooine Jedi Enclave Ruins -> Ebon Hawk Companion)

100% Clean-Room 3951 BBY Star Wars Character (`LEGAL.md` / PR-SCL v1.0):
  - CC0 MPFB2 anatomical adult Caucasian male base (`1.800 m`, 7.6H adult proportions,
    `Odyssey +Z-up`, `+Y` forward matching KOTOR II `PMBIM`/`redeemed_glb.rs`, `min_z = 0.000`,
    `extras.odyssey_z_up = true`, `extras.includes_head = true`), preserving UNCUT MPFB2 facial
    quad loops (eyelids, nasolabial folds, lips, ears) and uncut 5-finger hands with ZERO QEM
    decimation on the face, dead-level Frankfurt horizontal gaze, plus subtle 5-8% real-human
    facial asymmetry.
  - Three-zone vascular male dermal PBR + Cycles CPU (`-t 4`) ray-traced Ambient Occlusion
    (`ORM R` + glTF `occlusionTexture`), per-zone dermal roughness (`0.42` T-zone/lips/tear-rim,
    `0.55-0.64` cheeks/neck/hands, `0.74-0.78` brow/hairline/subtle travel jaw shadow,
    `metallic = 0.0`), and fine dermal micro-pore tangent normals.
  - Living recessed dual-layer eyes (`~24 mm` globes recessed cleanly behind masculine brow
    overhang & upper eyelids, warm ivory-grey sclera, baked upper-lid shadow over top 28% of
    iris, stormy steel-blue Republic historian iris + dark steel-navy limbal ring, glossy wet
    cornea `roughness = 0.08`, zero fake painted catchlights), paired with CC0 MPFB2 3D
    alpha-cutout (`MASK(0.45)`) natural male eyebrows (`eyebrow001`) and subtle short male
    eyelashes (`eyelashes01`).
  - Layered sandy-blond swept male hair (`short02`, CC0 alpha-cutout hair cards): re-toned to
    natural multi-tonal sun-warmed sandy-blond (warm ash-honey roots -> golden-sand mid-strands
    -> pale wheat crown highlights), dual-flipped `1024x1024` `MASK(0.45)` `doubleSided: true`
    atlas guaranteeing `0.0%` inverted UVs, silky matte-satin roughness (`0.64-0.76`), paired
    with blended radial normals and a recessed sandy-ash scalp under-cap strictly behind the
    feathered hairline.
  - 3951 BBY Republic Historian / Former Padawan Field Outfit (undecimated `male_casualsuit02`
    closed-crewneck tunic + `toigo_ankle_boots_male`): smooth worsted weathered olive-tan
    Republic field tunic (zero QEM chest faceting, razor-straight bisected tunic hem with real
    `+4.8 mm` overhang), sleek smooth-rolled muted Republic diplomatic cobalt-slate standing
    mandarin collar with tarnished bronze top piping, BVH surface-conformed chest V-trim &
    center placket, oiled saddle-leather cross-body archival satchel strap (with orthonormal
    bronze buckle) & hip Dantooine archival satchel with brass scroll tubes, polar-contoured
    leather utility belt, wrapped forearm cuffs, and dusty Dantooine ochre-patina field boots
    with mid-calf leather shafts (Rule 7 honest field wear!).
  - Canonical `PR_Human_v1` / `PMBIM` superset skeleton (68 bones), `<= 29,000` tris Hero
    budget, max 4 influences/vertex summing `1.0`, `0` unbound verts, `0.0%` inverted UVs,
    `0` degenerate tris, `0` red backfaces, all textures power-of-two `<= 1024x1024`,
    `0` `BLEND` materials.
  - Optional `--rembrandt-sheet <png>` renders the 4-panel 3/4 Rembrandt Lighting QA sheet
    (Neutral Clay Front + 90-deg Profile, Textured 3/4 Dialogue Close-Up 80 mm, Full-Body
    Front + Back 55 mm) directly in Cycles CPU (`-t 4`)!

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background -t 4 --python-exit-code 1 \
      --python tools/assets/build_companion_mikal_pbr.py -- \
      --out "<worktree>/pack/models/pr_npc_mikal.glb" \
      --rembrandt-sheet "<qa_dir>/mikal_rembrandt_4panel.png"
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
import time
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import apply_all_modifiers, make_obj, srgb_to_lin  # noqa: E402
from build_officer_meilin_korr import (  # noqa: E402
    apply_mpfb_target,
    build_alpha_mask_material,
    build_pr_human_v1_armature,
    ensure_outward_clothing_normals,
    load_image_topdown_rgba,
    make_polar_contoured_band,
    pack_dual_flipped_atlas_and_fix_uvs,
    record_all_pr_human_joints_b,
    remap_weights_pr_human_v1,
    reset_scene_cpu,
    resize_bilinear,
    save_np_png_and_load,
)
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
    decimate_preserving_uvs_and_weights,
    flatten_mpfb_preserving_weights,
    make_v2_common_mats,
    make_v2_pbr_mat,
    mpfb_asset_dir,
    transform_to_odyssey_k2_and_ground,
)
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_cyl_e,
    add_sculpt_loft_y,
    aim_bone_e,
    b2e,
    bone_pos_e,
    curl_fingers,
    e2b,
    equip_mpfb_garment,
    find_mpfb_asset,
)

from bl_ext.blender_org.mpfb.services.humanservice import HumanService  # noqa: E402
from bl_ext.blender_org.mpfb.services.targetservice import TargetService  # noqa: E402


# ---------------------------------------------------------------------------
# 1. Adult Male Republic Historian / Former Padawan MPFB2 Base & Rest A-Pose
# ---------------------------------------------------------------------------

def create_mikal_mpfb_actor() -> tuple[bpy.types.Object, bpy.types.Object]:
    """Creates Mikal (Disciple)'s adult Caucasian male CC0 MPFB2 base (~27yo, 1.800 m 7.6H
    athletic scholar proportions, strong brow overhang, sincere square-oval Republic historian
    jaw, and subtle 5-8% real-human facial asymmetry) rigged to MPFB2 `game_engine`."""
    md = TargetService.get_default_macro_info_dict()
    md["gender"] = 0.96       # Adult male
    md["age"] = 0.52          # ~26-28yo earnest Republic scholar & former Padawan
    md["muscle"] = 0.56       # Lean athletic former-Padawan shoulder/clavicle mass
    md["weight"] = 0.46       # Fit field-scholar build
    md["height"] = 0.62       # Natural 1.80 m 7.6H adult male proportions
    md["proportions"] = 0.54
    md["race"] = {"caucasian": 1.00, "asian": 0.00, "african": 0.00}

    human = HumanService.create_human(macro_detail_dict=md, mask_helpers=True, feet_on_ground=True)

    targets = [
        # Earnest sculpted masculine jaw, chin & cheekbone definition
        ("head/head-rectangular", 0.12),
        ("cheek/l-cheek-bones-incr", 0.18),
        ("cheek/r-cheek-bones-incr", 0.18),
        ("cheek/l-cheek-volume-decr", 0.12),
        ("cheek/r-cheek-volume-decr", 0.12),
        ("chin/chin-bones-incr", 0.22),
        ("chin/chin-prominent-incr", 0.14),
        ("chin/chin-width-incr", 0.10),
        # Masculine supraorbital brow overhang & deeply recessed eyes (upper lid covers ~24% iris!)
        ("eyebrows/eyebrows-trans-forward", 0.28),
        ("eyebrows/eyebrows-trans-down", 0.16),
        ("eyes/l-eye-eyefold-down", 0.30),
        ("eyes/r-eye-eyefold-down", 0.30),
        ("eyes/l-eye-height1-decr", 0.36),
        ("eyes/r-eye-height1-decr", 0.36),
        ("eyes/l-eye-height2-decr", 0.24),
        ("eyes/r-eye-height2-decr", 0.24),
        ("eyes/l-eye-push1-in", 0.26),
        ("eyes/r-eye-push1-in", 0.26),
        ("eyes/l-eye-scale-decr", 0.06),
        ("eyes/r-eye-scale-decr", 0.06),
        # Noble straight nose bridge & balanced nostrils
        ("nose/nose-greek-incr", 0.12),
        ("nose/nose-width1-decr", 0.08),
        ("nose/nose-flaring-decr", 0.06),
        # Sculpted calm closed lips with gentle scholarly composure
        ("mouth/mouth-cupidsbow-incr", 0.14),
        ("mouth/mouth-angles-up", 0.08),
        ("mouth/mouth-scale-vert-decr", 0.14),
        ("mouth/mouth-upperlip-middle-down", 0.10),
        ("mouth/mouth-lowerlip-middle-up", 0.14),
        # Subtle real-human asymmetry (5-8%) defeating CG mirror symmetry
        ("asym/asym-cheek-1-l", 0.07),
        ("asym/asym-eye-2-r", 0.06),
        ("asym/asym-mouth-1-l", 0.05),
        ("asym/asym-jaw-1-r", 0.06),
        ("asym/asym-ear-1-l", 0.05),
    ]
    for t_name, t_w in targets:
        apply_mpfb_target(human, t_name, t_w)

    bpy.context.view_layer.update()
    rig = HumanService.add_builtin_rig(human, "game_engine", import_weights=True)
    return human, rig


def pose_mpfb_mikal_apose(rig: bpy.types.Object) -> None:
    """Poses Mikal into a sturdy, upright KOTOR II `PMBIM` compatible rest A-pose with
    DEAD-LEVEL horizontal gaze (zero backward head tilt!)."""
    aim_bone_e(rig, "thigh_l", (0.085, -0.996, -0.015))
    aim_bone_e(rig, "calf_l",  (0.032, -0.999, -0.028))
    aim_bone_e(rig, "thigh_r", (-0.085, -0.996, -0.015))
    aim_bone_e(rig, "calf_r",  (-0.032, -0.999, -0.028))

    aim_bone_e(rig, "spine_01", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_03", (0.0, 1.0, 0.0))
    for bn in ("neck_01", "head"):
        pb = rig.pose.bones.get(bn)
        if pb is not None:
            pb.rotation_mode = "XYZ"
            pb.rotation_euler = Euler((0.0, 0.0, 0.0), "XYZ")

    aim_bone_e(rig, "upperarm_l", (0.55, -0.835, -0.02))
    aim_bone_e(rig, "lowerarm_l", (0.50, -0.862,  0.04))
    aim_bone_e(rig, "hand_l",     (0.46, -0.884,  0.06))

    aim_bone_e(rig, "upperarm_r", (-0.55, -0.835, -0.02))
    aim_bone_e(rig, "lowerarm_r", (-0.50, -0.862,  0.04))
    aim_bone_e(rig, "hand_r",     (-0.46, -0.884,  0.06))

    curl_fingers(rig, "l", 14.0)
    curl_fingers(rig, "r", 14.0)
    bpy.context.view_layer.update()


# ---------------------------------------------------------------------------
# 2. Living Three-Zone Male Dermal PBR + Cycles CPU AO Bake (Uncut Native UV!)
# ---------------------------------------------------------------------------

def gaussian_smooth_ao_channel(ao_2d: np.ndarray, valid_mask: np.ndarray, sigma: float = 1.8) -> np.ndarray:
    """Separable 2D UV-island-masked Gaussian smoothing (normalized convolution) on a baked AO
    channel so Monte Carlo grain & shadow-terminator stripes vanish with ZERO black-gutter bleed."""
    if sigma <= 0.05:
        return ao_2d
    rad = max(1, int(math.ceil(3.0 * sigma)))
    xs = np.arange(-rad, rad + 1, dtype=np.float32)
    kern = np.exp(-0.5 * (xs / float(sigma)) ** 2)
    kern /= float(kern.sum())

    def conv_sep(arr: np.ndarray) -> np.ndarray:
        p = np.pad(arr, ((0, 0), (rad, rad)), mode="edge")
        tmp = np.zeros_like(arr, dtype=np.float32)
        for idx, w in enumerate(kern):
            tmp += float(w) * p[:, idx : idx + arr.shape[1]]
        p2 = np.pad(tmp, ((rad, rad), (0, 0)), mode="edge")
        out = np.zeros_like(arr, dtype=np.float32)
        for idx, w in enumerate(kern):
            out += float(w) * p2[idx : idx + arr.shape[0], :]
        return out

    m = valid_mask.astype(np.float32)
    num = conv_sep(ao_2d.astype(np.float32) * m)
    den = conv_sep(m)
    return np.where(den > 1e-4, num / np.maximum(den, 1e-4), ao_2d.astype(np.float32))


def paint_mikal_dermal_zones(
    human_obj: bpy.types.Object,
    head_e: Vector,
    neck_e: Vector,
) -> None:
    """Paints exact 3D-landmark vertex color `DermalZones` on uncut MPFB2 male head, neck & hands:
      - R = T-zone / lips specular zone (`roughness 0.42`, excludes saturated lid sheen!)
      - G = Orbital / lower-eyelid desaturation & natural weathered male shadow mask!
      - B = Warm sandy-ash scalp under-cap strictly recessed behind hairline & clear of ears/neck!
      - A = Higher-roughness brow ridge, scalp hairline & subtle lower-jaw travel shadow"""
    mesh = human_obj.data
    if "DermalZones" in mesh.color_attributes:
        mesh.color_attributes.remove(mesh.color_attributes["DermalZones"])
    col_attr = mesh.color_attributes.new(name="DermalZones", type="BYTE_COLOR", domain="POINT")

    head_pts = [b2e(v.co) for v in mesh.vertices if b2e(v.co).y > neck_e.y + 0.03]
    nk_pts = [
        b2e(v.co) for v in mesh.vertices
        if (neck_e.y + 0.01) < b2e(v.co).y < (neck_e.y + 0.06)
        and abs(b2e(v.co).x) < 0.08
    ]
    head_cz = sum(p.z for p in nk_pts) / len(nk_pts) if nk_pts else neck_e.z
    crown_y = max((p.y for p in head_pts), default=head_e.y + 0.145)
    chin_y = min((p.y for p in head_pts if p.z > head_cz + 0.03), default=head_e.y - 0.080)
    head_h = max(crown_y - chin_y, 0.21)
    y_lips = chin_y + 0.215 * head_h
    y_nose = chin_y + 0.390 * head_h
    y_eye = chin_y + 0.500 * head_h
    y_brow = chin_y + 0.585 * head_h
    y_fore = chin_y + 0.680 * head_h
    y_hair = chin_y + 0.805 * head_h

    def g2(dx: float, dy: float, sx: float, sy: float) -> float:
        return math.exp(-0.5 * ((dx / sx) ** 2 + (dy / sy) ** 2))

    for idx, v in enumerate(mesh.vertices):
        p = b2e(v.co)
        if p.y < neck_e.y - 0.08:
            col_attr.data[idx].color = (0.10, 0.0, 0.0, 0.08)
            continue

        ax = abs(p.x)
        dz_h = p.z - head_cz
        in_front = max(0.0, min(1.0, (dz_h - 0.010) / 0.055))

        # R: T-zone & lips only (avoid low-roughness wet orange gleam on lower eyelids!)
        t_fore = g2(ax, p.y - y_fore, 0.036, 0.028) * in_front * 0.68
        t_nose = g2(ax, p.y - (y_nose + 0.012), 0.016, 0.034) * in_front * 0.88
        t_lips = g2(ax, p.y - y_lips, 0.027, 0.012) * in_front * 0.88
        t_chin = g2(ax, p.y - (chin_y + 0.030), 0.022, 0.016) * in_front * 0.42
        r_tzone = max(t_fore, t_nose, t_lips, t_chin)

        # G: Periorbital / lower-eyelid & inner-canthus desaturation mask (eliminates peach/orange
        #    "eyeliner" tint from MPFB2 base texture, leaving natural weathered adult male lids!)
        g_lid_l = g2(ax - 0.032, p.y - (y_eye - 0.004), 0.022, 0.014) * in_front
        g_canthus = g2(ax - 0.018, p.y - (y_eye - 0.003), 0.014, 0.012) * in_front
        g_orbit_desat = max(g_lid_l, g_canthus)

        # B: Warm sandy-ash scalp under-cap strictly recessed behind hairline & well clear of ears/neck!
        hairline_y = y_hair - 0.014 * max(0.0, (ax - 0.042) / 0.036)
        is_back = max(0.0, min(1.0, (-0.026 - dz_h) / 0.038))
        is_top = max(0.0, min(1.0, (p.y - hairline_y) / 0.028))
        is_back_nape = is_back * max(0.0, min(1.0, (p.y - (neck_e.y + 0.056)) / 0.038))
        is_temple_hair = (
            max(0.0, min(1.0, (ax - 0.066) / 0.016))
            * max(0.0, min(1.0, (0.008 - dz_h) / 0.028))
            * max(0.0, min(1.0, (p.y - (y_eye + 0.010)) / 0.036))
        )
        ear_keep = g2(ax - 0.076, p.y - (y_eye - 0.016), 0.038, 0.058)
        b_scalp = max(0.0, min(1.0, max(is_top, is_back_nape, is_temple_hair) * (1.0 - ear_keep * 0.995)))

        # A: Higher roughness along brow ridge, eyelids, scalp hairline & subtle lower-jaw shadow
        a_brow = g2(ax - 0.032, p.y - y_brow, 0.026, 0.011) * in_front * 0.85
        a_jaw = (
            max(0.0, min(1.0, (y_lips + 0.015 - p.y) / 0.045))
            * max(0.0, min(1.0, (p.y - (chin_y - 0.010)) / 0.030))
            * in_front
            * 0.42
        )
        a_hirough = max(a_brow, b_scalp * 0.90, a_jaw, g_orbit_desat * 0.45)

        col_attr.data[idx].color = (
            max(0.0, min(1.0, r_tzone)),
            max(0.0, min(1.0, g_orbit_desat)),
            max(0.0, min(1.0, b_scalp)),
            max(0.0, min(1.0, a_hirough)),
        )


def build_mikal_dermal_shader(skin_tex_path: Path) -> bpy.types.Material:
    """Living weathered Dantooine adult male dermal shader with desaturated natural periorbital
    eyelid rim (ZERO orange/peach eyeliner!) and ray-traced Cycles AO."""
    mat = bpy.data.materials.new("Mikal_DermalBakeMat")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    uv_n = nt.nodes.new("ShaderNodeUVMap")
    uv_n.uv_map = "UVMap"
    im_skin = bpy.data.images.load(str(skin_tex_path), check_existing=True)
    im_skin.colorspace_settings.name = "sRGB"
    tex_skin = nt.nodes.new("ShaderNodeTexImage")
    tex_skin.image = im_skin
    nt.links.new(uv_n.outputs["UV"], tex_skin.inputs["Vector"])

    # Natural weathered Caucasian male skin (balanced saturation, zero orange/peach oversaturation!)
    hsv = nt.nodes.new("ShaderNodeHueSaturation")
    hsv.inputs["Hue"].default_value = 0.502
    hsv.inputs["Saturation"].default_value = 0.96
    hsv.inputs["Value"].default_value = 0.84
    nt.links.new(tex_skin.outputs["Color"], hsv.inputs["Color"])

    # Subtle weathered neutral-warm tone balance across face, neck & hands
    warm_mul = nt.nodes.new("ShaderNodeMix")
    warm_mul.data_type = "RGBA"
    warm_mul.blend_type = "MULTIPLY"
    warm_mul.inputs["Factor"].default_value = 0.22
    nt.links.new(hsv.outputs["Color"], warm_mul.inputs["A"])
    warm_mul.inputs["B"].default_value = (*srgb_to_lin((0.97, 0.91, 0.85)), 1.0)

    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "DermalZones"
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(attr.outputs["Color"], sep.inputs["Color"])

    # Desaturate & subtly deepen lower eyelid rim / inner canthus (DermalZones.G) so eye sockets
    # read as natural weathered male dermis (ZERO bright orange/peach eyeliner or eyeshadow!)
    lid_hsv = nt.nodes.new("ShaderNodeHueSaturation")
    lid_hsv.inputs["Hue"].default_value = 0.505
    lid_hsv.inputs["Saturation"].default_value = 0.56
    lid_hsv.inputs["Value"].default_value = 0.78
    nt.links.new(warm_mul.outputs["Result"], lid_hsv.inputs["Color"])

    lid_mix = nt.nodes.new("ShaderNodeMix")
    lid_mix.data_type = "RGBA"
    lid_fac = nt.nodes.new("ShaderNodeMath")
    lid_fac.operation = "MULTIPLY"
    lid_fac.use_clamp = True
    lid_fac.inputs[1].default_value = 0.92
    nt.links.new(sep.outputs["Green"], lid_fac.inputs[0])
    nt.links.new(lid_fac.outputs[0], lid_mix.inputs["Factor"])
    nt.links.new(warm_mul.outputs["Result"], lid_mix.inputs["A"])
    nt.links.new(lid_hsv.outputs["Color"], lid_mix.inputs["B"])

    # Recessed warm golden-ash scalp under-cap matching mid-root sandy-blond hair cleanly!
    scalp_mix = nt.nodes.new("ShaderNodeMix")
    scalp_mix.data_type = "RGBA"
    scalp_fac = nt.nodes.new("ShaderNodeMath")
    scalp_fac.operation = "MULTIPLY"
    scalp_fac.inputs[1].default_value = 0.94
    nt.links.new(sep.outputs["Blue"], scalp_fac.inputs[0])
    nt.links.new(scalp_fac.outputs[0], scalp_mix.inputs["Factor"])
    nt.links.new(lid_mix.outputs["Result"], scalp_mix.inputs["A"])
    scalp_mix.inputs["B"].default_value = (*srgb_to_lin((0.36, 0.28, 0.175)), 1.0)

    # Ray-traced local anatomical dermal crevice AO ONLY (`only_local=True` -> ZERO floating
    # hair-card shadow blobs on forehead/cheeks, ZERO collar shadow seam below right ear!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 24
    ao.only_local = True
    ao.inputs["Distance"].default_value = 0.034

    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    ao_crev_fac = nt.nodes.new("ShaderNodeMath")
    ao_crev_fac.operation = "MULTIPLY"
    ao_crev_fac.use_clamp = True
    ao_crev_fac.inputs[1].default_value = 0.11
    nt.links.new(inv_ao.outputs[0], ao_crev_fac.inputs[0])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    # Warm-neutral dermal shadow tint (NEVER muddy grey-umber!)
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.48, 0.34, 0.27)), 1.0)
    nt.links.new(ao_crev_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(scalp_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Per-zone dermal roughness: T-zone/lips = 0.42, cheeks/neck/hands = 0.56-0.64, brow/jaw/scalp = 0.76
    tc = nt.nodes.new("ShaderNodeTexCoord")
    n_pore = nt.nodes.new("ShaderNodeTexNoise")
    n_pore.inputs["Scale"].default_value = 310.0
    n_pore.inputs["Detail"].default_value = 6.0
    n_pore.inputs["Roughness"].default_value = 0.62
    nt.links.new(tc.outputs["Object"], n_pore.inputs["Vector"])

    r_base = nt.nodes.new("ShaderNodeMapRange")
    r_base.clamp = True
    r_base.inputs["From Min"].default_value = 0.25
    r_base.inputs["From Max"].default_value = 0.75
    r_base.inputs["To Min"].default_value = 0.55
    r_base.inputs["To Max"].default_value = 0.64
    nt.links.new(n_pore.outputs["Fac"], r_base.inputs["Value"])

    r_tzone = nt.nodes.new("ShaderNodeMix")
    r_tzone.data_type = "FLOAT"
    nt.links.new(sep.outputs["Red"], r_tzone.inputs["Factor"])
    nt.links.new(r_base.outputs["Result"], r_tzone.inputs["A"])
    r_tzone.inputs["B"].default_value = 0.42

    r_final = nt.nodes.new("ShaderNodeMix")
    r_final.name = "ILM_ROUGH"
    r_final.data_type = "FLOAT"
    nt.links.new(attr.outputs["Alpha"], r_final.inputs["Factor"])
    nt.links.new(r_tzone.outputs["Result"], r_final.inputs["A"])
    r_final.inputs["B"].default_value = 0.76
    nt.links.new(r_final.outputs["Result"], bsdf.inputs["Roughness"])

    m_zero = nt.nodes.new("ShaderNodeMix")
    m_zero.name = "ILM_METAL"
    m_zero.data_type = "FLOAT"
    m_zero.inputs["Factor"].default_value = 0.0
    m_zero.inputs["A"].default_value = 0.0
    nt.links.new(m_zero.outputs["Result"], bsdf.inputs["Metallic"])

    bmp = nt.nodes.new("ShaderNodeBump")
    bmp.inputs["Strength"].default_value = 0.09
    bmp.inputs["Distance"].default_value = 0.0006
    nt.links.new(n_pore.outputs["Fac"], bmp.inputs["Height"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def bake_mikal_uncut_skin(
    human_obj: bpy.types.Object,
    hide_objs: list[bpy.types.Object],
    res: int = 1024,
) -> bpy.types.Object:
    """Bakes Albedo, high-sample Gaussian-smoothed ORM (Warm-Neutral Local Anatomical AO >= 0.68
    + Zonal Dermal Roughness + 0 Metallic) and Tangent Normal directly onto MPFB2's UNCUT native
    `UVMap` with EVERY non-skin object hidden so hair cards & collar NEVER stamp grey blotches
    or diagonal seams onto Mikal's forehead, cheeks, or right jawline/neck!"""
    t0 = time.time()
    apply_all_modifiers(human_obj)
    for p in human_obj.data.polygons:
        p.use_smooth = True
    for e in human_obj.data.edges:
        e.use_edge_sharp = False

    bm = bmesh.new()
    bm.from_mesh(human_obj.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    for f in bm.faces:
        f.smooth = True
    for e in bm.edges:
        e.smooth = True
    uv = bm.loops.layers.uv.active
    assert uv is not None, "MPFB2 human missing native UVMap"
    neg = 0
    for f in bm.faces:
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
            neg += 1
    assert neg == 0, f"Uncut Mikal skin has {neg} negative UV tris!"
    bm.to_mesh(human_obj.data)
    bm.free()
    human_obj.data.update()

    def mk_img(nm: str, non_col: bool) -> bpy.types.Image:
        im = bpy.data.images.new(nm, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_col else "sRGB"
        return im

    img_alb = mk_img("Mikal_Skin_Albedo", False)
    img_orm = mk_img("Mikal_Skin_ORM", True)
    img_nrm = mk_img("Mikal_Skin_Normal", True)

    mat = human_obj.data.materials[0]
    nt = mat.node_tree
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")
    bsdf = next(n for n in nt.nodes if n.type == "BSDF_PRINCIPLED")

    def prep_target(img: bpy.types.Image, mode: str | None) -> None:
        for nm in ("BAKE_TARGET", "BAKE_EMIT", "BAKE_ORM_COMB"):
            old = nt.nodes.get(nm)
            if old:
                nt.nodes.remove(old)
        tn = nt.nodes.new("ShaderNodeTexImage")
        tn.name = "BAKE_TARGET"
        tn.image = img
        nt.nodes.active = tn
        if mode == "ALBEDO":
            em = nt.nodes.new("ShaderNodeEmission")
            em.name = "BAKE_EMIT"
            nt.links.new(nt.nodes["ILM_ALBEDO"].outputs["Result"], em.inputs["Color"])
            nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
        elif mode == "ORM":
            em = nt.nodes.new("ShaderNodeEmission")
            em.name = "BAKE_EMIT"
            comb = nt.nodes.new("ShaderNodeCombineColor")
            comb.name = "BAKE_ORM_COMB"
            nt.links.new(nt.nodes["ILM_AO"].outputs["AO"], comb.inputs["Red"])
            nt.links.new(nt.nodes["ILM_ROUGH"].outputs["Result"], comb.inputs["Green"])
            nt.links.new(nt.nodes["ILM_METAL"].outputs["Result"], comb.inputs["Blue"])
            nt.links.new(comb.outputs["Color"], em.inputs["Color"])
            nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
        else:
            nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    # Hide EVERY non-skin object during skin bake so hair cards & collar cast ZERO blotches!
    saved_hide = [(ho, ho.hide_render) for ho in hide_objs]
    for ho in hide_objs:
        ho.hide_render = True

    bpy.ops.object.select_all(action="DESELECT")
    human_obj.select_set(True)
    bpy.context.view_layer.objects.active = human_obj
    bpy.context.scene.render.bake.margin = 16

    bpy.context.scene.cycles.samples = 16
    prep_target(img_alb, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")
    px = np.empty(res * res * 4, dtype=np.float32)
    img_alb.pixels.foreach_get(px)
    px = px.reshape((res, res, 4))
    valid_uv_mask = (px[:, :, 0] + px[:, :, 1] + px[:, :, 2]) > 0.015
    px[:, :, :3] = np.clip(px[:, :, :3], 0.0, 0.78)
    px[:, :, 3] = 1.0
    img_alb.pixels.foreach_set(px.ravel())
    img_alb.update()

    bpy.context.scene.cycles.samples = 32
    prep_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")
    orm_px = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm_px)
    orm_px = orm_px.reshape((res, res, 4))
    ao_smooth = gaussian_smooth_ao_channel(orm_px[:, :, 0], valid_uv_mask, sigma=2.0)
    orm_px[:, :, 0] = np.clip(0.68 + 0.32 * ao_smooth, 0.68, 1.0)
    orm_px[:, :, 1] = np.clip(orm_px[:, :, 1], 0.38, 0.84)
    orm_px[:, :, 2] = 0.0
    orm_px[:, :, 3] = 1.0
    img_orm.pixels.foreach_set(orm_px.ravel())
    img_orm.update()

    bpy.context.scene.cycles.samples = 8
    prep_target(img_nrm, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for ho, prev_h in saved_hide:
        ho.hide_render = prev_h

    for im in (img_alb, img_orm, img_nrm):
        im.pack()

    if "DermalZones" in human_obj.data.color_attributes:
        human_obj.data.color_attributes.remove(human_obj.data.color_attributes["DermalZones"])

    bmat = bpy.data.materials.new("Mikal_Skin_BakedPBR")
    bmat.use_nodes = True
    bmat.use_backface_culling = True
    bnt = bmat.node_tree
    bnt.nodes.clear()
    bout = bnt.nodes.new("ShaderNodeOutputMaterial")
    bbsdf = bnt.nodes.new("ShaderNodeBsdfPrincipled")
    bnt.links.new(bbsdf.outputs["BSDF"], bout.inputs["Surface"])

    n_a = bnt.nodes.new("ShaderNodeTexImage")
    n_a.image = img_alb
    n_o = bnt.nodes.new("ShaderNodeTexImage")
    n_o.image = img_orm
    sep = bnt.nodes.new("ShaderNodeSeparateColor")
    bnt.links.new(n_o.outputs["Color"], sep.inputs["Color"])
    bnt.links.new(n_a.outputs["Color"], bbsdf.inputs["Base Color"])
    bnt.links.new(sep.outputs["Green"], bbsdf.inputs["Roughness"])
    bnt.links.new(sep.outputs["Blue"], bbsdf.inputs["Metallic"])

    ng_name = "glTF Material Output"
    ng = bpy.data.node_groups.get(ng_name)
    if ng is None:
        ng = bpy.data.node_groups.new(ng_name, "ShaderNodeTree")
        ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_out = bnt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = ng
    bnt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    n_n = bnt.nodes.new("ShaderNodeTexImage")
    n_n.image = img_nrm
    nrm_m = bnt.nodes.new("ShaderNodeNormalMap")
    nrm_m.inputs["Strength"].default_value = 1.0
    bnt.links.new(n_n.outputs["Color"], nrm_m.inputs["Color"])
    bnt.links.new(nrm_m.outputs["Normal"], bbsdf.inputs["Normal"])

    human_obj.data.materials.clear()
    human_obj.data.materials.append(bmat)
    print(f"    [BAKED] Mikal_Skin_Uncut (local-AO, 32spp, sigma=2.0): {len(human_obj.data.polygons)} tris @ {res}px in {time.time() - t0:.1f}s")
    return human_obj


def bake_mikal_outfit_clean(
    zone_name: str,
    zone_objs: list[bpy.types.Object],
    hide_objs: list[bpy.types.Object],
    res: int = 1024,
    max_albedo_srgb: float = 0.78,
    ao_floor: float = 0.66,
) -> bpy.types.Object:
    """Zero-artifact Cycles CPU bake for Mikal's cloth/leather outfit:
      - Forces 100% smooth vertex normals (`use_smooth=True`, zero sharp edges/split normals)
      - Wide `island_margin=0.012` (~12 px) paired with `bake.margin=5` -> ZERO cross-island blocky bleed!
      - 32 spp Cycles AO + UV-island-masked Gaussian smoothing (`sigma=1.8 px`) + `ao_floor >= 0.66`
      - 100% positive UV winding (`0.0%` inverted UV tris!)"""
    t0 = time.time()
    for o in zone_objs:
        apply_all_modifiers(o)
        if not o.data.uv_layers:
            o.data.uv_layers.new(name="UVMap")
        else:
            o.data.uv_layers[0].name = "UVMap"
        for p in o.data.polygons:
            p.use_smooth = True
        for e in o.data.edges:
            e.use_edge_sharp = False

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    # Clear any stray custom split normals & triangulate while preserving smooth shading!
    try:
        bpy.ops.mesh.customdata_custom_splitnormals_clear()
    except Exception:
        pass
    bm = bmesh.new()
    bm.from_mesh(hero.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    for f in bm.faces:
        f.smooth = True
    for e in bm.edges:
        e.smooth = True
    bm.to_mesh(hero.data)
    bm.free()
    hero.data.update()

    # Dedicated wide-gutter BAKE_UV (`12 px` gutter at 1024px vs `5 px` bake margin -> ZERO bleed squares!)
    bake_uv = hero.data.uv_layers.new(name="BAKE_UV")
    hero.data.uv_layers.active = bake_uv
    bake_uv.active_render = True

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(78.0), island_margin=0.012, area_weight=0.25)
    bpy.ops.object.mode_set(mode="OBJECT")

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
                pad = 0.008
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

    saved_hide = [(ho, ho.hide_render) for ho in hide_objs]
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
            ao_n = nt.nodes.get("ILM_AO")
            if ao_n is not None:
                ao_n.samples = 24
                ao_n.inputs["Distance"].default_value = 0.08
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
                r_n, m_n = nt.nodes.get("ILM_ROUGH"), nt.nodes.get("ILM_METAL")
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
    bpy.context.scene.render.bake.margin = 5

    bpy.context.scene.cycles.samples = 16
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")
    px = np.empty(res * res * 4, dtype=np.float32)
    img_albedo.pixels.foreach_get(px)
    px = px.reshape((res, res, 4))
    valid_uv_mask = (px[:, :, 0] + px[:, :, 1] + px[:, :, 2]) > 0.015
    px[:, :, :3] = np.clip(px[:, :, :3], 0.0, max_albedo_srgb)
    px[:, :, 3] = 1.0
    img_albedo.pixels.foreach_set(px.ravel())
    img_albedo.update()

    bpy.context.scene.cycles.samples = 32
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")
    orm_px = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm_px)
    orm_px = orm_px.reshape((res, res, 4))
    ao_sm = gaussian_smooth_ao_channel(orm_px[:, :, 0], valid_uv_mask, sigma=1.8)
    orm_px[:, :, 0] = np.clip(ao_floor + (1.0 - ao_floor) * ao_sm, ao_floor, 1.0)
    orm_px[:, :, 1] = np.clip(orm_px[:, :, 1], 0.04, 0.98)
    orm_px[:, :, 2] = np.clip(orm_px[:, :, 2], 0.0, 0.95)
    orm_px[:, :, 3] = 1.0
    img_orm.pixels.foreach_set(orm_px.ravel())
    img_orm.update()

    bpy.context.scene.cycles.samples = 8
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for ho, prev_h in saved_hide:
        ho.hide_render = prev_h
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
    nrm_m = nt.nodes.new("ShaderNodeNormalMap")
    nrm_m.inputs["Strength"].default_value = 1.0
    nt.links.new(n_nrm.outputs["Color"], nrm_m.inputs["Color"])
    nt.links.new(nrm_m.outputs["Normal"], bsdf.inputs["Normal"])

    hero.data.materials.clear()
    hero.data.materials.append(bmat)
    print(f"    [BAKED] {zone_name} (clean 12px gutter, 32spp, sigma=1.8, ao>={ao_floor:.2f}): {len(hero.data.polygons)} tris @ {res}px in {time.time() - t0:.1f}s")
    return hero


# ---------------------------------------------------------------------------
# 3. Living Steel-Blue Eyes, 3D MASK Male Brows/Lashes & Sandy-Blond Swept Hair
# ---------------------------------------------------------------------------

def build_living_steel_blue_eyes(
    eyes_obj: bpy.types.Object,
    tmp_dir: Path,
    tex_size: int = 512,
) -> bpy.types.Object:
    """Rebuilds pristine positive-UV spherical eye globes recessed behind Mikal's brow ridge,
    with warm ivory-grey living sclera, clear stormy steel-blue Republic historian iris, dark
    steel-navy limbal ring, baked upper-lid shadow over top 28% of iris, and glossy cornea."""
    verts = [v.co.copy() for v in eyes_obj.data.vertices]
    l_vs = [p for p in verts if p.x > 0.0]
    r_vs = [p for p in verts if p.x <= 0.0]
    assert l_vs and r_vs, "MPFB2 high-poly eyes missing left/right globes"
    c_l = sum(l_vs, Vector((0.0, 0.0, 0.0))) / float(len(l_vs)) + Vector((0.0, 0.0024, 0.0))
    c_r = sum(r_vs, Vector((0.0, 0.0, 0.0))) / float(len(r_vs)) + Vector((0.0, 0.0024, 0.0))
    rad_l = max((p - (c_l - Vector((0.0, 0.0024, 0.0)))).length for p in l_vs)
    rad_r = max((p - (c_r - Vector((0.0, 0.0024, 0.0)))).length for p in r_vs)
    rad = max(0.0112, min(0.0126, 0.5 * (rad_l + rad_r) * 0.96))

    bm = bmesh.new()
    uv = bm.loops.layers.uv.new("UVMap")
    n_rings = 9
    n_segs = 18
    max_theta = math.radians(125.0)
    for center in (c_l, c_r):
        v_pole = bm.verts.new(center + Vector((0.0, -rad, 0.0)))
        rings = []
        for ri in range(1, n_rings + 1):
            th = max_theta * (ri / float(n_rings))
            st, ct = math.sin(th), math.cos(th)
            ring = []
            for si in range(n_segs):
                phi = math.tau * (si / float(n_segs))
                dx = math.cos(phi) * st
                dz = math.sin(phi) * st
                dy = -ct
                ring.append(bm.verts.new(center + Vector((dx * rad, dy * rad, dz * rad))))
            rings.append(ring)
        r0 = rings[0]
        for si in range(n_segs):
            bm.faces.new((v_pole, r0[si], r0[(si + 1) % n_segs]))
        for ri in range(len(rings) - 1):
            ra, rb = rings[ri], rings[ri + 1]
            for si in range(n_segs):
                sn = (si + 1) % n_segs
                bm.faces.new((ra[si], rb[si], rb[sn]))
                bm.faces.new((ra[si], rb[sn], ra[sn]))

    bm.normal_update()
    for f in bm.faces:
        fc = f.calc_center_median()
        center = c_l if fc.x > 0.0 else c_r
        if (fc - center).dot(f.normal) < 0.0:
            f.normal_flip()
    bm.normal_update()

    for f in bm.faces:
        fc = f.calc_center_median()
        center = c_l if fc.x > 0.0 else c_r
        for lp in f.loops:
            d = (lp.vert.co - center).normalized()
            fwd = max(-1.0, min(1.0, -d.y))
            ang = math.acos(fwd)
            r_xy = math.hypot(d.x, d.z)
            r_uv = (ang / max_theta) * 0.46
            if r_xy > 1e-6:
                u = 0.5 + (d.x / r_xy) * r_uv
                v = 0.5 + (d.z / r_xy) * r_uv
            else:
                u, v = 0.5, 0.5
            lp[uv].uv = (max(0.01, min(0.99, u)), max(0.01, min(0.99, v)))

    new_mesh = bpy.data.meshes.new("Mikal_EyesMesh")
    bm.to_mesh(new_mesh)
    bm.free()
    for p in new_mesh.polygons:
        p.use_smooth = True
    old_m = eyes_obj.data
    eyes_obj.data = new_mesh
    if old_m.users == 0:
        bpy.data.meshes.remove(old_m)
    eyes_obj.vertex_groups.clear()
    assign_uniform_weights(eyes_obj, {"head": 1.0})
    eyes_obj.data.uv_layers[0].name = "UVMap"
    eyes_obj.data.uv_layers[0].active = True
    eyes_obj.data.uv_layers[0].active_render = True

    S = tex_size
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    u = (xx + 0.5) / S
    v = 1.0 - (yy + 0.5) / S
    du = u - 0.5
    dv = v - 0.5
    r = np.sqrt(du * du + dv * dv)
    ang = np.arctan2(dv, du)

    r_pupil = 0.031
    r_iris = 0.098
    r_limbal = 0.084

    sclera_r = 0.65 + 0.05 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_g = 0.61 - 0.04 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_b = 0.57 - 0.06 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    rgb = np.stack([sclera_r, sclera_g, sclera_b], axis=-1)

    # Stormy slate-blue / steel-grey Republic scholar iris with subtle warm hazel-amber collarette ring!
    rng = np.random.default_rng(26201)
    fibers = (
        0.50
        + 0.26 * np.sin(ang * 44.0 + 1.2 * np.sin(r * 120.0))
        + 0.16 * np.cos(ang * 79.0 - 0.7 * np.cos(r * 90.0))
        + 0.08 * rng.standard_normal((S, S)).astype(np.float32) * 0.22
    )
    fibers = np.clip(fibers, 0.0, 1.0)
    iris_t = np.clip((r - r_pupil) / max(r_iris - r_pupil, 1e-4), 0.0, 1.0)
    collarette = np.exp(-((iris_t - 0.28) / 0.16) ** 2)
    iris_col = np.stack([
        0.13 + 0.14 * fibers * (1.0 - 0.35 * iris_t) + 0.11 * collarette,
        0.22 + 0.18 * fibers * (1.0 - 0.30 * iris_t) + 0.06 * collarette,
        0.31 + 0.22 * fibers * (1.0 - 0.25 * iris_t) - 0.03 * collarette,
    ], axis=-1)

    limbal = np.clip((r - r_limbal) / max(r_iris - r_limbal, 1e-4), 0.0, 1.0)
    iris_col *= (1.0 - 0.68 * limbal * limbal)[:, :, None]

    iris_mask = np.clip((r_iris + 0.005 - r) / 0.010, 0.0, 1.0)
    pupil_mask = np.clip((r_pupil + 0.004 - r) / 0.008, 0.0, 1.0)
    rgb = rgb * (1.0 - iris_mask[:, :, None]) + iris_col * iris_mask[:, :, None]
    rgb = rgb * (1.0 - pupil_mask[:, :, None]) + np.array([0.018, 0.018, 0.022], dtype=np.float32) * pupil_mask[:, :, None]

    lid_sh = np.clip((dv + 0.006) / 0.066, 0.0, 1.0)
    lid_sh = lid_sh * lid_sh * (3.0 - 2.0 * lid_sh)
    lwr_sh = np.clip((-dv - 0.062) / 0.048, 0.0, 1.0) * 0.26
    shadow_mul = np.clip(1.0 - lid_sh * 0.54 - lwr_sh, 0.40, 1.0)
    rgb *= shadow_mul[:, :, None]

    alb_u8 = np.concatenate([
        np.clip(np.rint(rgb * 255.0), 0.0, 200.0).astype(np.uint8),
        np.full((S, S, 1), 255, dtype=np.uint8),
    ], axis=-1)
    rough = 0.14 - 0.06 * iris_mask
    orm_u8 = np.stack([
        np.clip(np.rint(shadow_mul * 255.0), 112, 255).astype(np.uint8),
        np.clip(np.rint(rough * 255.0), 18, 42).astype(np.uint8),
        np.zeros((S, S), dtype=np.uint8),
        np.full((S, S), 255, dtype=np.uint8),
    ], axis=-1)

    eye_h = (
        0.50
        + 0.22 * iris_mask * (1.0 - pupil_mask)
        + 0.14 * fibers * iris_mask * (1.0 - pupil_mask)
        + 0.05 * np.sin(ang * 16.0 + r * 42.0) * (1.0 - iris_mask)
    )
    gx_e = (np.roll(eye_h, -1, axis=1) - np.roll(eye_h, 1, axis=1)) * 7.0
    gy_e = (np.roll(eye_h, -1, axis=0) - np.roll(eye_h, 1, axis=0)) * 7.0
    nx_e, ny_e, nz_e = -gx_e, gy_e, np.ones_like(eye_h)
    inv_e = 1.0 / np.sqrt(nx_e * nx_e + ny_e * ny_e + nz_e * nz_e + 1e-8)
    eye_nrm_u8 = np.stack([
        np.clip(np.rint((nx_e * inv_e * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((ny_e * inv_e * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((nz_e * inv_e * 0.5 + 0.5) * 255.0), 128, 255).astype(np.uint8),
        np.full((S, S), 255, dtype=np.uint8),
    ], axis=-1)

    im_alb = save_np_png_and_load("Mikal_Eyes_Albedo", alb_u8, tmp_dir, non_color=False)
    im_orm = save_np_png_and_load("Mikal_Eyes_ORM", orm_u8, tmp_dir, non_color=True)
    im_nrm = save_np_png_and_load("Mikal_Eyes_Normal", eye_nrm_u8, tmp_dir, non_color=True)

    mat = bpy.data.materials.new("Mikal_Eyes_PBR")
    mat.use_nodes = True
    mat.use_backface_culling = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    ta = nt.nodes.new("ShaderNodeTexImage")
    ta.image = im_alb
    to = nt.nodes.new("ShaderNodeTexImage")
    to.image = im_orm
    tn = nt.nodes.new("ShaderNodeTexImage")
    tn.image = im_nrm
    nmap = nt.nodes.new("ShaderNodeNormalMap")
    nmap.inputs["Strength"].default_value = 0.25
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(to.outputs["Color"], sep.inputs["Color"])
    nt.links.new(ta.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
    nt.links.new(tn.outputs["Color"], nmap.inputs["Color"])
    nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    ng_name = "glTF Material Output"
    ng = bpy.data.node_groups.get(ng_name)
    if ng is None:
        ng = bpy.data.node_groups.new(ng_name, "ShaderNodeTree")
        ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_out = nt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = ng
    nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    eyes_obj.data.materials.clear()
    eyes_obj.data.materials.append(mat)
    eyes_obj.name = "Mikal_Eyes"
    return eyes_obj


def process_mikal_sandy_blond_hair(
    hair_obj: bpy.types.Object,
    head_e: Vector,
    tmp_dir: Path,
) -> bpy.types.Object:
    """Upgrades CC0 `short02` alpha hair cards into Mikal's signature layered sandy-blond swept
    hair: multi-tonal warm ash-honey roots -> sun-warmed sandy-blond mid-strands -> pale wheat
    highlights, `MASK(0.45)` `doubleSided: true` dual-flipped `1024x1024` atlas (`0.0%` inv UVs!),
    silky matte-satin hair roughness (`0.64-0.76`), and blended radial + native strand normals."""
    src_dir = mpfb_asset_dir("hair", "short02")
    src = load_image_topdown_rgba(src_dir / "short02_diffuse.png")
    r, g, b, a = src[:, :, 0], src[:, :, 1], src[:, :, 2], src[:, :, 3]

    # Preserve fine strand luminance contrast & re-tone to authentic warm sandy-blond (zero neon yellow!)
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    lo_l = float(np.percentile(lum[a > 0.3], 8)) if np.any(a > 0.3) else 0.12
    hi_l = float(np.percentile(lum[a > 0.3], 95)) if np.any(a > 0.3) else 0.58
    t_str = np.clip((lum - lo_l) / max(hi_l - lo_l, 0.12), 0.0, 1.0)
    # Multi-tonal sandy-blond ramp: deep honey-ash shadow -> warm sandy gold -> pale wheat tip
    hair_r = 0.23 + 0.36 * t_str + 0.13 * (t_str ** 2)
    hair_g = 0.175 + 0.295 * t_str + 0.11 * (t_str ** 2)
    hair_b = 0.105 + 0.195 * t_str + 0.08 * (t_str ** 2)
    hair_rgb = np.clip(np.stack([hair_r, hair_g, hair_b], axis=-1), 0.0, 0.76)

    # Maintain rich full sandy-blond volume & feathered hairline breakup at exact `alphaCutoff = 0.45`
    alpha_adj = np.clip((a ** 0.48) * 1.34, 0.0, 1.0)
    out_rgba = np.concatenate([hair_rgb, alpha_adj[:, :, None]], axis=-1)

    # Pack dual-flipped atlas & fix every mirrored negative-UV hair card cleanly -> 0.0% inv UVs!
    atlas = pack_dual_flipped_atlas_and_fix_uvs(hair_obj, out_rgba, out_size=1024)
    alb_u8 = np.clip(np.rint(atlas * 255.0), 0.0, 255.0).astype(np.uint8)

    # Natural silky matte-satin blond hair ORM (root-to-tip AO + 0.64..0.76 roughness, 0 metallic)
    lum_a = 0.299 * atlas[:, :, 0] + 0.587 * atlas[:, :, 1] + 0.114 * atlas[:, :, 2]
    t_ao = np.clip((lum_a - 0.16) / 0.42, 0.0, 1.0)
    ao_h = np.clip(0.56 + 0.40 * t_ao, 0.56, 0.96)
    rough_h = np.clip(0.76 - 0.12 * t_ao, 0.64, 0.76)
    orm_u8 = np.stack([
        np.clip(np.rint(ao_h * 255.0), 140, 248).astype(np.uint8),
        np.clip(np.rint(rough_h * 255.0), 162, 196).astype(np.uint8),
        np.zeros((1024, 1024), dtype=np.uint8),
        np.full((1024, 1024), 255, dtype=np.uint8),
    ], axis=-1)

    # Synthesize crisp strand tangent-space normal map from dual-flipped luminance heightfield
    gx_h = (np.roll(lum_a, -1, axis=1) - np.roll(lum_a, 1, axis=1)) * 7.5
    gy_h = (np.roll(lum_a, -1, axis=0) - np.roll(lum_a, 1, axis=0)) * 7.5
    nx_h, ny_h, nz_h = -gx_h, gy_h, np.ones_like(lum_a)
    inv_h = 1.0 / np.sqrt(nx_h * nx_h + ny_h * ny_h + nz_h * nz_h + 1e-8)
    nrm_h_u8 = np.stack([
        np.clip(np.rint((nx_h * inv_h * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((ny_h * inv_h * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((nz_h * inv_h * 0.5 + 0.5) * 255.0), 128, 255).astype(np.uint8),
        np.full((1024, 1024), 255, dtype=np.uint8),
    ], axis=-1)

    mat = build_alpha_mask_material(
        "Mikal_SandyHair_MASK", alb_u8, orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=nrm_h_u8,
    )
    hair_obj.data.materials.clear()
    hair_obj.data.materials.append(mat)
    hair_obj.name = "Mikal_SandyHair"

    for p in hair_obj.data.polygons:
        p.use_smooth = True
    head_c_b = e2b(head_e.x, head_e.y + 0.06, head_e.z - 0.01)
    custom_nrms = []
    for p in hair_obj.data.polygons:
        for li in p.loop_indices:
            vi = hair_obj.data.loops[li].vertex_index
            v_co = hair_obj.data.vertices[vi].co
            rad_n = (v_co - head_c_b).normalized()
            orig_n = hair_obj.data.vertices[vi].normal
            blended = (orig_n * 0.65 + rad_n * 0.35).normalized()
            custom_nrms.append(blended)
    hair_obj.data.normals_split_custom_set(custom_nrms)
    hair_obj.data.update()
    return hair_obj


def process_mikal_brows_and_lashes(
    brow_obj: bpy.types.Object,
    lash_obj: bpy.types.Object,
    tmp_dir: Path,
) -> tuple[bpy.types.Object, bpy.types.Object]:
    """Prepares natural tapered adult male sandy-ash eyebrows (`eyebrow001`) & short subtle male
    eyelashes (`eyelashes01`) with `MASK(0.45)` `doubleSided: true` and `0.0%` inverted UVs."""
    brow_src_p = mpfb_asset_dir("eyebrows", "eyebrow001") / "eyebrow001.png"
    b_src = load_image_topdown_rgba(brow_src_p)
    # Natural warm sandy-ash male eyebrows with genuine hair-stroke breakup (never dense dark bars!)
    b_rgb = np.stack([
        np.full(b_src.shape[:2], 0.305, dtype=np.float32),
        np.full(b_src.shape[:2], 0.235, dtype=np.float32),
        np.full(b_src.shape[:2], 0.150, dtype=np.float32),
    ], axis=-1)
    b_alpha = np.clip((b_src[:, :, 3:4] ** 0.62) * 1.28, 0.0, 1.0)
    b_rgba = np.concatenate([b_rgb, b_alpha], axis=-1)
    b_atlas = pack_dual_flipped_atlas_and_fix_uvs(brow_obj, b_rgba, out_size=512)
    b_alb_u8 = np.clip(np.rint(b_atlas * 255.0), 0.0, 255.0).astype(np.uint8)
    by_g, bx_g = np.mgrid[0:512, 0:512].astype(np.float32) / 512.0
    b_wave = 0.5 + 0.5 * np.sin((bx_g * 26.0 + by_g * 9.0) * math.tau)
    b_a2 = b_atlas[:, :, 3]
    b_ao = np.clip(0.70 + 0.20 * b_a2 + 0.06 * b_wave, 0.64, 0.95)
    b_rough = np.clip(0.84 - 0.10 * b_a2 - 0.06 * b_wave, 0.66, 0.86)
    b_orm_u8 = np.stack([
        np.clip(np.rint(b_ao * 255.0), 162, 244).astype(np.uint8),
        np.clip(np.rint(b_rough * 255.0), 166, 222).astype(np.uint8),
        np.zeros((512, 512), dtype=np.uint8),
        np.full((512, 512), 255, dtype=np.uint8),
    ], axis=-1)
    b_h = b_a2 * 0.65 + 0.18 * b_wave
    gx_b = (np.roll(b_h, -1, axis=1) - np.roll(b_h, 1, axis=1)) * 6.5
    gy_b = (np.roll(b_h, -1, axis=0) - np.roll(b_h, 1, axis=0)) * 6.5
    nx_b, ny_b, nz_b = -gx_b, gy_b, np.ones_like(b_h)
    inv_b = 1.0 / np.sqrt(nx_b * nx_b + ny_b * ny_b + nz_b * nz_b + 1e-8)
    b_nrm_u8 = np.stack([
        np.clip(np.rint((nx_b * inv_b * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((ny_b * inv_b * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((nz_b * inv_b * 0.5 + 0.5) * 255.0), 128, 255).astype(np.uint8),
        np.full((512, 512), 255, dtype=np.uint8),
    ], axis=-1)
    for p in brow_obj.data.polygons:
        p.use_smooth = True
    brow_mat = build_alpha_mask_material(
        "Mikal_Eyebrows_MASK", b_alb_u8, b_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=b_nrm_u8,
    )
    brow_obj.data.materials.clear()
    brow_obj.data.materials.append(brow_mat)
    brow_obj.name = "Mikal_Eyebrows"

    lash_src_p = mpfb_asset_dir("eyelashes", "eyelashes01") / "eyelashes01.png"
    l_src = load_image_topdown_rgba(lash_src_p)
    l_rgb = np.stack([
        np.full(l_src.shape[:2], 0.155, dtype=np.float32),
        np.full(l_src.shape[:2], 0.118, dtype=np.float32),
        np.full(l_src.shape[:2], 0.082, dtype=np.float32),
    ], axis=-1)
    l_rgba = np.concatenate([l_rgb, np.clip((l_src[:, :, 3:4] ** 0.55) * 1.38, 0.0, 1.0)], axis=-1)
    l_atlas = pack_dual_flipped_atlas_and_fix_uvs(lash_obj, l_rgba, out_size=512)
    l_alb_u8 = np.clip(np.rint(l_atlas * 255.0), 0.0, 255.0).astype(np.uint8)
    l_wave = 0.5 + 0.5 * np.sin((bx_g * 32.0 + by_g * 6.0) * math.tau)
    l_a2 = l_atlas[:, :, 3]
    l_ao = np.clip(0.64 + 0.20 * l_a2 + 0.06 * l_wave, 0.58, 0.92)
    l_rough = np.clip(0.76 - 0.10 * l_a2 - 0.06 * l_wave, 0.58, 0.78)
    l_orm_u8 = np.stack([
        np.clip(np.rint(l_ao * 255.0), 146, 236).astype(np.uint8),
        np.clip(np.rint(l_rough * 255.0), 146, 202).astype(np.uint8),
        np.zeros((512, 512), dtype=np.uint8),
        np.full((512, 512), 255, dtype=np.uint8),
    ], axis=-1)
    l_h = l_a2 * 0.65 + 0.18 * l_wave
    gx_l = (np.roll(l_h, -1, axis=1) - np.roll(l_h, 1, axis=1)) * 6.5
    gy_l = (np.roll(l_h, -1, axis=0) - np.roll(l_h, 1, axis=0)) * 6.5
    nx_l, ny_l, nz_l = -gx_l, gy_l, np.ones_like(l_h)
    inv_l = 1.0 / np.sqrt(nx_l * nx_l + ny_l * ny_l + nz_l * nz_l + 1e-8)
    l_nrm_u8 = np.stack([
        np.clip(np.rint((nx_l * inv_l * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((ny_l * inv_l * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((nz_l * inv_l * 0.5 + 0.5) * 255.0), 128, 255).astype(np.uint8),
        np.full((512, 512), 255, dtype=np.uint8),
    ], axis=-1)
    for p in lash_obj.data.polygons:
        p.use_smooth = True
    lash_mat = build_alpha_mask_material(
        "Mikal_Eyelashes_MASK", l_alb_u8, l_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=l_nrm_u8,
    )
    lash_obj.data.materials.clear()
    lash_obj.data.materials.append(lash_mat)
    lash_obj.name = "Mikal_Eyelashes"

    return brow_obj, lash_obj


# ---------------------------------------------------------------------------
# 4. 3951 BBY Republic Historian Field Tunic Overlays, Satchel & Field Gaiters
# ---------------------------------------------------------------------------

def add_mikal_republic_scholar_gear(
    suit_obj: bpy.types.Object,
    human_obj: bpy.types.Object,
    boots_obj: bpy.types.Object,
    cloth_objs: list[bpy.types.Object],
    metal_objs: list[bpy.types.Object],
    bones: dict[str, Vector],
    mats: dict[str, bpy.types.Material],
) -> None:
    """Adds Mikal's 3951 BBY Republic Historian & Former Padawan field gear, ALL surface-conformed
    directly against his posed tunic, neck & boots (ZERO floating gaps, ZERO poke-through!)."""
    suit_vs = [b2e(v.co) for v in suit_obj.data.vertices]
    human_vs = [b2e(v.co) for v in human_obj.data.vertices]

    neck_e = bones["neck_01"]
    pelv_e = bones["pelvis"]
    s3_e = bones["spine_03"]
    sh_l, sh_r = bones["upperarm_l"], bones["upperarm_r"]
    el_l, el_r = bones["lowerarm_l"], bones["lowerarm_r"]
    wr_l, wr_r = bones["hand_l"], bones["hand_r"]
    cf_l, cf_r = bones["calf_l"], bones["calf_r"]

    # Build BVHTree directly on the undecimated, smooth closed-crewneck `male_casualsuit02` mesh
    # so EVERY chest trim strip, satchel strap, buckle & crest pin conforms to the true outer
    # cloth surface normal with mathematical precision (ZERO floating gaps, ZERO poke-through!).
    bm_bvh = bmesh.new()
    bm_bvh.from_mesh(suit_obj.data)
    bm_bvh.faces.ensure_lookup_table()
    bmesh.ops.triangulate(bm_bvh, faces=bm_bvh.faces)
    suit_bvh = BVHTree.FromBMesh(bm_bvh)
    bm_bvh.free()

    def raycast_suit_e(
        origin_e: tuple[float, float, float],
        dir_e: tuple[float, float, float],
        offset: float,
    ) -> tuple[Vector, Vector]:
        """Casts an exact ray in engine space onto `suit_bvh` (ZERO lateral/vertical slope drift!)
        and offsets `+offset` strictly along the verified outward surface normal."""
        orig_b = e2b(*origin_e)
        d_e = Vector(dir_e).normalized()
        dir_b = (e2b(d_e.x, d_e.y, d_e.z) - e2b(0.0, 0.0, 0.0)).normalized()
        loc_b, nrm_b, _idx, _dist = suit_bvh.ray_cast(orig_b, dir_b, 1.0)
        if loc_b is None:
            loc_b, nrm_b, _idx, _dist = suit_bvh.find_nearest(orig_b)
            if loc_b is None:
                v = Vector(origin_e)
                n = (-d_e).normalized()
                return v + n * offset, n
        p_e = b2e(loc_b)
        n_e = b2e(nrm_b).normalized()
        if n_e.dot(d_e) > 0.0:
            n_e = -n_e
        return p_e + n_e * offset, n_e

    def build_surface_ribbon_e(
        out_list: list[bpy.types.Object],
        name: str,
        pts_and_nrms: list[tuple[Vector, Vector]],
        half_w: float,
        half_t: float,
        mat: bpy.types.Material,
        closed_caps: bool = True,
    ) -> bpy.types.Object:
        """Builds a clean closed 6-sided beveled flat cloth/leather ribbon aligned at every
        station to the exact local outward surface normal `N` (ZERO twisting, ZERO clipping,
        ZERO backface slivers!)."""
        bm_r = bmesh.new()
        n_pts = len(pts_and_nrms)
        rings: list[list] = []
        # 6-point rounded-rectangle cross-section in (B = lateral width, N = outward thickness):
        profile = [
            (-half_w,        -half_t * 0.45),
            (-half_w * 0.84,  half_t),
            ( half_w * 0.84,  half_t),
            ( half_w,        -half_t * 0.45),
            ( half_w * 0.80, -half_t),
            (-half_w * 0.80, -half_t),
        ]
        prev_b = None
        for i, (p_e, n_e) in enumerate(pts_and_nrms):
            if i == 0:
                t_e = (pts_and_nrms[1][0] - p_e).normalized()
            elif i == n_pts - 1:
                t_e = (p_e - pts_and_nrms[i - 1][0]).normalized()
            else:
                t_e = (pts_and_nrms[i + 1][0] - pts_and_nrms[i - 1][0]).normalized()
            # Re-orthogonalize N against tangent T
            n_orth = (n_e - t_e * n_e.dot(t_e))
            if n_orth.length < 1e-5:
                n_orth = Vector((0.0, 0.0, 1.0))
            else:
                n_orth.normalize()
            b_e = t_e.cross(n_orth).normalized()
            if prev_b is not None and b_e.dot(prev_b) < 0.0:
                b_e = -b_e
            prev_b = b_e
            ring = []
            for bw, nt in profile:
                q_e = p_e + b_e * bw + n_orth * nt
                ring.append(bm_r.verts.new(e2b(q_e.x, q_e.y, q_e.z)))
            rings.append(ring)
        k_prof = len(profile)
        for ri in range(n_pts - 1):
            ra, rb = rings[ri], rings[ri + 1]
            for j in range(k_prof):
                jn = (j + 1) % k_prof
                bm_r.faces.new((ra[j], ra[jn], rb[jn], rb[j]))
        if closed_caps:
            bm_r.faces.new(list(reversed(rings[0])))
            bm_r.faces.new(rings[-1])
        bmesh.ops.recalc_face_normals(bm_r, faces=bm_r.faces)
        for f in bm_r.faces:
            f.smooth = True
        o_rib = make_obj(name, bm_r, mat, smooth=True)
        out_list.append(o_rib)
        return o_rib

    def add_oriented_bevel_box_e(
        out_list: list[bpy.types.Object],
        name: str,
        center_e: Vector,
        axis_t: Vector,
        axis_b: Vector,
        axis_n: Vector,
        half_ext: tuple[float, float, float],
        mat: bpy.types.Material,
        bevel_w: float = 0.0014,
    ) -> bpy.types.Object:
        """Creates a beveled box aligned strictly to an exact right-handed orthonormal frame
        `(axis_t, axis_b, axis_n)` in engine space -> ZERO Euler tilt or protruding bar!"""
        t_v = axis_t.normalized()
        n_v = (axis_n - t_v * axis_n.dot(t_v)).normalized()
        b_v = n_v.cross(t_v).normalized()
        if b_v.dot(axis_b) < 0.0:
            b_v = -b_v
        ht, hb, hn = half_ext
        bm_bx = bmesh.new()
        bmesh.ops.create_cube(bm_bx, size=2.0)
        for v in bm_bx.verts:
            p_e = center_e + t_v * (v.co.x * ht) + b_v * (v.co.y * hb) + n_v * (v.co.z * hn)
            v.co = e2b(p_e.x, p_e.y, p_e.z)
        if bevel_w > 0.0:
            bmesh.ops.bevel(bm_bx, geom=list(bm_bx.edges), offset=bevel_w, segments=1, affect="EDGES", clamp_overlap=True)
        bmesh.ops.recalc_face_normals(bm_bx, faces=bm_bx.faces)
        for f in bm_bx.faces:
            f.smooth = True
        o_bx = make_obj(name, bm_bx, mat, smooth=True)
        out_list.append(o_bx)
        return o_bx

    # 1. Sleek Smooth-Rolled 36-Segment Muted-Cobalt Standing Republic Mandarin Collar +
    #    Fine Tarnished Bronze Top Piping seated directly into `male_casualsuit02`'s real
    #    closed 360-deg crewneck (ZERO shoulder yoke capelet, ZERO boxy back slab, ZERO gap!)
    nk_pts = [
        p for p in human_vs
        if (neck_e.y + 0.008) < p.y < (neck_e.y + 0.056)
        and math.hypot(p.x, p.z - neck_e.z) < 0.078
    ]
    ncx = sum(p.x for p in nk_pts) / len(nk_pts) if nk_pts else 0.0
    ncz = sum(p.z for p in nk_pts) / len(nk_pts) if nk_pts else neck_e.z
    nk_rx = min(0.062, max((abs(p.x - ncx) for p in nk_pts), default=0.054))
    nk_rz = min(0.062, max((abs(p.z - ncz) for p in nk_pts), default=0.054))

    # Measure `male_casualsuit02`'s actual top neckline boundary ring azimuthally around (ncx, ncz)
    bm_snk = bmesh.new()
    bm_snk.from_mesh(suit_obj.data)
    nk_bndry_e = [
        b2e(v.co) for v in bm_snk.verts
        if v.is_boundary and b2e(v.co).y > s3_e.y + 0.02 and math.hypot(b2e(v.co).x - ncx, b2e(v.co).z - ncz) < 0.145
    ]
    bm_snk.free()
    if not nk_bndry_e:
        nk_bndry_e = [p for p in suit_vs if p.y > neck_e.y - 0.10 and math.hypot(p.x - ncx, p.z - ncz) < 0.125]
    nk_y_min = min(p.y for p in nk_bndry_e) if nk_bndry_e else (neck_e.y - 0.042)
    nk_y_max = max(p.y for p in nk_bndry_e) if nk_bndry_e else (neck_e.y - 0.012)
    print(f"    [mikal_pbr] Neckline ring: n=({len(nk_bndry_e)}), ncx={ncx:.4f}, ncz={ncz:.4f}, nk_rx={nk_rx:.4f}, nk_rz={nk_rz:.4f}, suit_nk_y=[{nk_y_min:.4f}..{nk_y_max:.4f}], neck_e.y={neck_e.y:.4f}")

    segs_u = 30
    # Azimuthally sample suit's real neckline (r, y) for each collar angle a_i, then smooth!
    base_r_az: list[float] = []
    base_y_az: list[float] = []
    for i in range(segs_u):
        a = math.tau * (i / float(segs_u))
        ca, sa = math.cos(a), math.sin(a)
        best_p = None
        best_dot = -2.0
        for p in nk_bndry_e:
            dx, dz = p.x - ncx, p.z - ncz
            rp = math.hypot(dx, dz)
            if rp > 1e-4:
                dp = (dx * ca + dz * sa) / rp
                if dp > best_dot:
                    best_dot = dp
                    best_p = p
        if best_p is not None:
            base_r_az.append(math.hypot(best_p.x - ncx, best_p.z - ncz))
            base_y_az.append(best_p.y)
        else:
            base_r_az.append(nk_rx + 0.014)
            base_y_az.append(neck_e.y - 0.025)
    # 2 passes of circular smoothing so the mandarin collar line flows with bespoke elegance
    for _ in range(2):
        base_r_az = [0.25 * base_r_az[(i - 1) % segs_u] + 0.50 * base_r_az[i] + 0.25 * base_r_az[(i + 1) % segs_u] for i in range(segs_u)]
        base_y_az = [0.25 * base_y_az[(i - 1) % segs_u] + 0.50 * base_y_az[i] + 0.25 * base_y_az[(i + 1) % segs_u] for i in range(segs_u)]

    def build_conformed_collar(
        name: str,
        t_levels: list[tuple[float, float, float]],
        thickness: float,
        mat: bpy.types.Material,
    ) -> bpy.types.Object:
        """Builds a watertight smooth-rolled standing mandarin collar anchored directly to
        `male_casualsuit02`'s real azimuthal neckline (`base_r_az`, `base_y_az`).
        `t_levels`: list of `(dy_above_neckline, r_blend_toward_neck, extra_r)`."""
        bm_c = bmesh.new()
        outer_rings: list[list] = []
        inner_rings: list[list] = []
        for dy_off, r_blend, extra_r in t_levels:
            o_r, i_r = [], []
            for i in range(segs_u):
                a = math.tau * (i / float(segs_u))
                ca, sa = math.cos(a), math.sin(a)
                r_neck_a = math.hypot(ca * (nk_rx + 0.0055), sa * (nk_rz + 0.0055))
                r_suit_a = max(base_r_az[i], r_neck_a + 0.003)
                r_in = r_suit_a * (1.0 - r_blend) + r_neck_a * r_blend + extra_r
                y_p = base_y_az[i] + dy_off
                o_r.append(bm_c.verts.new(e2b(ncx + ca * (r_in + thickness), y_p, ncz + sa * (r_in + thickness))))
                i_r.append(bm_c.verts.new(e2b(ncx + ca * r_in, y_p, ncz + sa * r_in)))
            outer_rings.append(o_r)
            inner_rings.append(i_r)
        for ri in range(len(t_levels) - 1):
            for i in range(segs_u):
                jn = (i + 1) % segs_u
                bm_c.faces.new((outer_rings[ri][i], outer_rings[ri][jn], outer_rings[ri + 1][jn], outer_rings[ri + 1][i]))
                bm_c.faces.new((inner_rings[ri][i], inner_rings[ri + 1][i], inner_rings[ri + 1][jn], inner_rings[ri][jn]))
        for i in range(segs_u):
            jn = (i + 1) % segs_u
            bm_c.faces.new((outer_rings[-1][i], outer_rings[-1][jn], inner_rings[-1][jn], inner_rings[-1][i]))
            bm_c.faces.new((outer_rings[0][i], inner_rings[0][i], inner_rings[0][jn], outer_rings[0][jn]))
        bmesh.ops.recalc_face_normals(bm_c, faces=bm_c.faces)
        for f in bm_c.faces:
            f.smooth = True
        return make_obj(name, bm_c, mat, smooth=True)

    # Bottom skirt extends 12 mm BELOW & flush over the crewneck seam, tapering smoothly into a
    # refined low-profile 20 mm standing Republic scholar mandarin collar (with subtle 3 mm front
    # throat relief so it frames Mikal's masculine jaw & throat cleanly!)
    o_col = build_conformed_collar(
        "Mikal_RepublicCollar",
        [
            (-0.014, 0.00,  0.0034),  # Base flange seated seamlessly over crewneck seam
            (-0.003, 0.28,  0.0028),  # Crewneck transition
            ( 0.008, 0.65,  0.0014),  # Mid standing mandarin wall
            ( 0.018, 0.88,  0.0005),  # Upper collar band hugging lower neck cleanly
            ( 0.021, 0.94,  0.0000),  # Soft rolled top lip
        ],
        thickness=0.0042, mat=mats["cobalt_trim"],
    )
    cloth_objs.append(o_col)
    assign_uniform_weights(o_col, {"spine_03": 0.82, "neck_01": 0.18})

    # Fine tarnished Republic bronze collar piping along the upper collar rim
    o_cpip = build_conformed_collar(
        "Mikal_CollarBronzePiping",
        [
            (0.0198, 0.93, 0.0001),
            (0.0220, 0.95, 0.0000),
        ],
        thickness=0.0047, mat=mats["archive_bronze"],
    )
    metal_objs.append(o_cpip)
    assign_uniform_weights(o_cpip, {"spine_03": 0.82, "neck_01": 0.18})

    # 2. Exact BVH Ray-Cast Muted-Cobalt 3951 BBY Republic Scholar V-Trim & Center Placket
    #    Horizontal `-Z` raycast onto `male_casualsuit02` guarantees ZERO vertical slope drift:
    #    both crisp straight V-bars start tucked seamlessly UNDER the cobalt mandarin collar rim
    #    and join cleanly into the center chest placket down to the belt!
    y_pec = (sh_l.y + s3_e.y) * 0.5 + 0.012
    wy = pelv_e.y + 0.082
    v_tip_y = y_pec + 0.002
    # Anchor top of V-trim right under the front-lateral collar base (exact collar rim radius & Y!)
    y_col_vtop = base_y_az[segs_u // 4] - 0.002

    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        lapel_sn: list[tuple[Vector, Vector]] = []
        for k in range(8):
            t = k / 7.0
            px = sgn * (0.056 * (1.0 - t) + 0.002 * t)
            py = y_col_vtop * (1.0 - t) + v_tip_y * t
            p_proj, n_proj = raycast_suit_e((px, py, 0.35), (0.0, 0.0, -1.0), offset=0.0026)
            lapel_sn.append((p_proj, n_proj))
        o_lap = build_surface_ribbon_e(
            cloth_objs, f"Mikal_RepublicTrimV_{tag}", lapel_sn,
            half_w=0.0120, half_t=0.0024, mat=mats["cobalt_trim"],
        )
        assign_uniform_weights(o_lap, {"spine_03": 0.85, "spine_02": 0.15})

    plack_sn: list[tuple[Vector, Vector]] = []
    for k in range(9):
        frac = k / 8.0
        py = (v_tip_y + 0.008) * (1.0 - frac) + (wy + 0.008) * frac
        p_proj, n_proj = raycast_suit_e((0.0, py, 0.35), (0.0, 0.0, -1.0), offset=0.0026)
        plack_sn.append((p_proj, n_proj))
    o_plk = build_surface_ribbon_e(
        cloth_objs, "Mikal_CobaltFrontTabard", plack_sn,
        half_w=0.0185, half_t=0.0024, mat=mats["cobalt_trim"],
    )
    assign_uniform_weights(o_plk, {"spine_03": 0.40, "spine_02": 0.35, "spine_01": 0.25})

    # Republic Scholar Diplomatic Crest Pin seated cleanly on RIGHT chest (-X, balancing left strap!)
    pin_pos, pin_n = raycast_suit_e((-0.092, y_pec + 0.016, 0.35), (0.0, 0.0, -1.0), offset=0.0026)
    pin_up = Vector((0.0, 1.0, 0.0))
    pin_lat = pin_up.cross(pin_n).normalized()
    o_pin_bg = add_oriented_bevel_box_e(
        metal_objs, "Mikal_RepublicCrestBase",
        pin_pos, pin_lat, pin_up, pin_n,
        (0.014, 0.017, 0.0024), mat=mats["gunmetal"], bevel_w=0.0012,
    )
    o_pin_in = add_oriented_bevel_box_e(
        metal_objs, "Mikal_RepublicCrestEmblem",
        pin_pos + pin_n * 0.0022, pin_lat, pin_up, pin_n,
        (0.009, 0.011, 0.0016), mat=mats["archive_bronze"], bevel_w=0.0007,
    )
    assign_uniform_weights(o_pin_bg, {"spine_03": 0.90, "spine_02": 0.10})
    assign_uniform_weights(o_pin_in, {"spine_03": 0.90, "spine_02": 0.10})

    # 3. Wrapped Oiled-Leather Forearm Field Cuffs with Muted-Cobalt Under-Trim & Bronze Studs
    for tag, el, wr, lo_k in (
        ("L", el_l, wr_l, "lowerarm_l"),
        ("R", el_r, wr_r, "lowerarm_r"),
    ):
        c0 = wr.lerp(el, 0.04)
        c1 = wr.lerp(el, 0.26)
        o_uc = add_cyl_e(cloth_objs, f"Mikal_CobaltCuff_{tag}", tuple(c0), tuple(wr.lerp(el, 0.10)), 0.041, 0.043, segs=14, mat=mats["cobalt_trim"])
        o_br = add_cyl_e(cloth_objs, f"Mikal_LeatherBracer_{tag}", tuple(wr.lerp(el, 0.09)), tuple(c1), 0.0425, 0.0465, segs=14, mat=mats["saddle_leather"])
        o_st = add_cyl_e(metal_objs, f"Mikal_BracerBand_{tag}", tuple(wr.lerp(el, 0.15)), tuple(wr.lerp(el, 0.19)), 0.0445, 0.0455, segs=14, mat=mats["archive_bronze"])
        for oc in (o_uc, o_br, o_st):
            assign_uniform_weights(oc, {lo_k: 1.0})

    # 4. Polar-Contoured Saddle-Leather Field Utility Belt + Bronze Buckle + Left Datapad Holster
    o_belt, belt_pts = make_polar_contoured_band(
        cloth_objs, "Mikal_FieldBelt", suit_vs,
        y_bot=wy - 0.024, y_top=wy + 0.024,
        radial_offset=0.0025, thickness=0.0090, mat=mats["saddle_leather"],
        segs=24, a_start=0.0, a_end=math.tau, max_r=0.25,
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.45, "spine_01": 0.55})

    b_front = max(belt_pts, key=lambda p: p[2])
    b_left = max(belt_pts, key=lambda p: p[0])
    b_right = min(belt_pts, key=lambda p: p[0])

    o_bk = add_box_e(
        metal_objs, "Mikal_BeltBuckle",
        (0.0, wy, b_front[2] + 0.003), (0.028, 0.025, 0.0056),
        mat=mats["archive_bronze"], bevel_w=0.0022,
    )
    o_bki = add_box_e(
        metal_objs, "Mikal_BeltBuckleInset",
        (0.0, wy, b_front[2] + 0.0072), (0.016, 0.015, 0.0024),
        mat=mats["gunmetal"], bevel_w=0.0010,
    )
    assign_uniform_weights(o_bk, {"pelvis": 0.45, "spine_01": 0.55})
    assign_uniform_weights(o_bki, {"pelvis": 0.45, "spine_01": 0.55})

    # Left-hip Archival Datapad Holster + Twin Tarnished-Brass Jedi Archive Scroll Cylinders!
    o_dp = add_box_e(
        cloth_objs, "Mikal_DatapadHolster",
        (b_left[0] + 0.009, wy - 0.026, b_left[2] + 0.018), (0.015, 0.050, 0.034),
        rot_e=(0.0, 0.14, 0.04), mat=mats["saddle_leather"], bevel_w=0.0040,
    )
    o_dpc = add_box_e(
        metal_objs, "Mikal_DatapadClasp",
        (b_left[0] + 0.022, wy - 0.010, b_left[2] + 0.020), (0.0040, 0.014, 0.012),
        rot_e=(0.0, 0.14, 0.04), mat=mats["archive_bronze"], bevel_w=0.0012,
    )
    for ci, cz_off in enumerate((-0.012, 0.012)):
        o_cyl = add_cyl_e(
            metal_objs, f"Mikal_ArchiveCylinder_{ci}",
            (b_left[0] + 0.012, wy + 0.008, b_left[2] - 0.034 + cz_off),
            (b_left[0] + 0.012, wy + 0.054, b_left[2] - 0.034 + cz_off),
            0.0060, 0.0058, segs=12, mat=mats["archive_bronze"],
        )
        assign_uniform_weights(o_cyl, {"pelvis": 0.55, "spine_01": 0.45})
    for op in (o_dp, o_dpc):
        assign_uniform_weights(op, {"pelvis": 0.55, "spine_01": 0.45})

    # 5. ONE Continuous Exact-Raycast Oiled-Leather Archival Satchel Strap + Right-Hip Satchel!
    #    Every single station uses exact BVH raycasts locked to its target X-plane -> ZERO lateral
    #    slope drift toward the collar (`sh_top_x = 0.146`, > 7.5 cm clear of mandarin collar!)
    #    and 100% continuous +5.4 mm outer clearance over chest, clavicle, shoulder crest & back!
    sh_top_x = 0.146
    sh_cy = sh_l.y - 0.012
    sh_cz = ncz - 0.012  # Centered on actual torso shoulder depth!
    strap_sn_raw: list[tuple[Vector, Vector]] = []

    # Anterior diagonal run: right-hip belt -> upper-left pectoral directly below shoulder arc
    for k in range(9):
        t = k / 8.0
        px = (b_right[0] - 0.004) * (1.0 - t) + sh_top_x * t
        py = (wy - 0.006) * (1.0 - t) + sh_cy * t
        off = 0.0076 if abs(px) < 0.048 else 0.0054
        p_proj, n_proj = raycast_suit_e((px, py, 0.40), (0.0, 0.0, -1.0), offset=off)
        strap_sn_raw.append((p_proj, n_proj))

    # Smooth 9-station radial raycast strictly in the vertical plane `x = sh_top_x` pointing
    # straight inward toward `(sh_top_x, sh_cy, sh_cz)` -> ZERO inward collar drift!
    for deg in (14.0, 32.0, 50.0, 70.0, 90.0, 110.0, 130.0, 148.0, 166.0):
        th = math.radians(deg)
        dy_r = math.sin(th)
        dz_r = math.cos(th)
        orig_e = (sh_top_x, sh_cy + dy_r * 0.34, sh_cz + dz_r * 0.34)
        p_proj, n_proj = raycast_suit_e(orig_e, (0.0, -dy_r, -dz_r), offset=0.0054)
        strap_sn_raw.append((p_proj, n_proj))

    # Posterior diagonal run: upper-left rear scapula -> right-hip belt
    for k in range(9):
        t = k / 8.0
        px = sh_top_x * (1.0 - t) + (b_right[0] - 0.004) * t
        py = sh_cy * (1.0 - t) + (wy - 0.010) * t
        p_proj, n_proj = raycast_suit_e((px, py, -0.40), (0.0, 0.0, 1.0), offset=0.0054)
        strap_sn_raw.append((p_proj, n_proj))

    # Lightly smooth normals & tangential spacing while keeping every station locked on outer surface!
    strap_sn: list[tuple[Vector, Vector]] = [strap_sn_raw[0]]
    for i in range(1, len(strap_sn_raw) - 1):
        p_sm = strap_sn_raw[i - 1][0] * 0.16 + strap_sn_raw[i][0] * 0.68 + strap_sn_raw[i + 1][0] * 0.16
        n_sm = (strap_sn_raw[i - 1][1] * 0.22 + strap_sn_raw[i][1] * 0.56 + strap_sn_raw[i + 1][1] * 0.22).normalized()
        # Re-shoot a micro-ray from `p_sm + n_sm * 0.08` inward along `-n_sm` to lock exact clearance
        # WITHOUT any lateral drift!
        extra_off = 0.0076 if (i < 9 and abs(p_sm.x) < 0.048) else 0.0054
        p_re, n_re = raycast_suit_e(
            (p_sm.x + n_sm.x * 0.08, p_sm.y + n_sm.y * 0.08, p_sm.z + n_sm.z * 0.08),
            (-n_sm.x, -n_sm.y, -n_sm.z),
            offset=extra_off,
        )
        n_fin = (n_sm * 0.55 + n_re * 0.45).normalized()
        strap_sn.append((p_re, n_fin))
    strap_sn.append(strap_sn_raw[-1])

    o_strap = build_surface_ribbon_e(
        cloth_objs, "Mikal_ArchivalSatchelStrap", strap_sn,
        half_w=0.0185, half_t=0.0036, mat=mats["saddle_leather"],
    )
    assign_uniform_weights(o_strap, {"spine_03": 0.45, "spine_02": 0.35, "spine_01": 0.20})

    # Exact orthonormal tangent-aligned forged bronze buckle slider seated flush around strap[6]!
    # (ZERO twisted Euler angles, ZERO protruding bar in clay or macro focus!)
    bk_idx = 6
    sb_pos, sb_nrm = strap_sn[bk_idx]
    sb_tan = (strap_sn[bk_idx + 1][0] - strap_sn[bk_idx - 1][0]).normalized()
    sb_n = (sb_nrm - sb_tan * sb_nrm.dot(sb_tan)).normalized()
    sb_b = sb_n.cross(sb_tan).normalized()
    o_sbk = add_oriented_bevel_box_e(
        metal_objs, "Mikal_SatchelStrapBuckle",
        sb_pos + sb_n * 0.0012, sb_tan, sb_b, sb_n,
        (0.013, 0.0215, 0.0044), mat=mats["archive_bronze"], bevel_w=0.0014,
    )
    assign_uniform_weights(o_sbk, {"spine_03": 0.72, "spine_02": 0.28})

    # Right-hip Structured Weathered-Leather Dantooine Archival Field Satchel (snug against thigh!)
    sat_x = b_right[0] - 0.018
    sat_y = wy - 0.072
    sat_z = b_right[2] - 0.004
    o_sat_body = add_box_e(
        cloth_objs, "Mikal_ArchivalSatchelBody",
        (sat_x, sat_y, sat_z), (0.028, 0.086, 0.070),
        rot_e=(0.0, -0.10, -0.05), mat=mats["saddle_leather"], bevel_w=0.008, bevel_seg=1,
    )
    o_sat_flap = add_box_e(
        cloth_objs, "Mikal_ArchivalSatchelFlap",
        (sat_x - 0.014, sat_y + 0.028, sat_z), (0.018, 0.054, 0.072),
        rot_e=(0.0, -0.10, -0.05), mat=mats["leather_dark"], bevel_w=0.006, bevel_seg=1,
    )
    o_sat_clasp1 = add_box_e(
        metal_objs, "Mikal_SatchelClaspA",
        (sat_x - 0.030, sat_y - 0.012, sat_z - 0.026), (0.005, 0.018, 0.011),
        rot_e=(0.0, -0.10, -0.05), mat=mats["archive_bronze"], bevel_w=0.0015,
    )
    o_sat_clasp2 = add_box_e(
        metal_objs, "Mikal_SatchelClaspB",
        (sat_x - 0.030, sat_y - 0.012, sat_z + 0.026), (0.005, 0.018, 0.011),
        rot_e=(0.0, -0.10, -0.05), mat=mats["archive_bronze"], bevel_w=0.0015,
    )
    o_scroll = add_cyl_e(
        metal_objs, "Mikal_ArchivalScrollTube",
        (sat_x - 0.004, sat_y + 0.086, sat_z - 0.068),
        (sat_x - 0.004, sat_y + 0.086, sat_z + 0.068),
        0.0125, 0.0125, segs=12, mat=mats["archive_bronze"],
    )
    for osat in (o_sat_body, o_sat_flap, o_sat_clasp1, o_sat_clasp2, o_scroll):
        assign_uniform_weights(osat, {"pelvis": 0.72, "spine_01": 0.28})

    # 6. Sleek Tapered Athletic Mid-Calf Leather Field Boot Shafts (trousers trimmed cleanly inside
    #    at boot_top_y + 0.055 so ZERO trouser fabric can EVER poke through boot leather!)
    boot_vs = [b2e(v.co) for v in boots_obj.data.vertices]
    boot_top_y = max(p.y for p in boot_vs)
    for sgn, tag, cf_e, sh_k in ((1.0, "L", cf_l, "calf_l"), (-1.0, "R", cf_r, "calf_r")):
        leg_vs = [p for p in suit_vs if (p.x > 0.0 if sgn > 0 else p.x < 0.0)]
        b_side = [p for p in boot_vs if (p.x > 0.0 if sgn > 0 else p.x < 0.0)]
        g_y0 = boot_top_y - 0.032
        g_y1 = min(cf_e.y - 0.080, boot_top_y + 0.110)
        b_top_pts = [p for p in b_side if abs(p.y - (boot_top_y - 0.014)) < 0.022]
        leg_hi_pts = [p for p in leg_vs if abs(p.y - g_y1) < 0.025]
        if not b_top_pts or not leg_hi_pts:
            continue
        bx = sum(p.x for p in b_top_pts) / len(b_top_pts)
        bz = sum(p.z for p in b_top_pts) / len(b_top_pts)
        tx = sum(p.x for p in leg_hi_pts) / len(leg_hi_pts)
        tz = sum(p.z for p in leg_hi_pts) / len(leg_hi_pts)
        b_rx = max((abs(p.x - bx) for p in b_top_pts), default=0.046) + 0.0020
        b_rzf = max((p.z - bz for p in b_top_pts), default=0.056) + 0.0020
        b_rzb = max((bz - p.z for p in b_top_pts), default=0.052) + 0.0020
        t_rx = max((abs(p.x - tx) for p in leg_hi_pts), default=0.054) + 0.0055
        t_rzf = max((p.z - tz for p in leg_hi_pts), default=0.056) + 0.0055
        t_rzb = max((tz - p.z for p in leg_hi_pts), default=0.056) + 0.0055
        rings_spec = []
        for frac in (0.0, 0.35, 0.70, 1.0):
            yy = g_y0 + (g_y1 - g_y0) * frac
            cx = bx * (1.0 - frac) + tx * frac
            cz = bz * (1.0 - frac) + tz * frac
            rx = b_rx * (1.0 - frac) + t_rx * frac
            rz_f = b_rzf * (1.0 - frac) + t_rzf * frac
            rz_b = b_rzb * (1.0 - frac) + t_rzb * frac
            rings_spec.append((cx, yy, cz, rx, rz_f, rz_b))
        o_gt = add_sculpt_loft_y(cloth_objs, f"Mikal_FieldBootShaft_{tag}", rings_spec, segs=14, mat=mats["dusty_boots"])
        r_hi = rings_spec[-1]
        r_md = rings_spec[-2]
        o_gs = add_sculpt_loft_y(
            cloth_objs, f"Mikal_BootStrap_{tag}",
            [
                (r_md[0] * 0.4 + r_hi[0] * 0.6, r_hi[1] - 0.022, r_md[2] * 0.4 + r_hi[2] * 0.6, r_hi[3] + 0.0022, r_hi[4] + 0.0022, r_hi[5] + 0.0022),
                (r_hi[0], r_hi[1] - 0.005, r_hi[2], r_hi[3] + 0.0024, r_hi[4] + 0.0024, r_hi[5] + 0.0024),
            ],
            segs=14, mat=mats["leather_dark"],
        )
        o_gcl = add_box_e(
            metal_objs, f"Mikal_BootBuckle_{tag}",
            (tx + sgn * (t_rx + 0.0032), g_y1 - 0.014, tz),
            (0.0038, 0.012, 0.011), mat=mats["archive_bronze"], bevel_w=0.0010,
        )
        for og in (o_gt, o_gs, o_gcl):
            assign_uniform_weights(og, {sh_k: 1.0})


# ---------------------------------------------------------------------------
# 5. Post-Export 7-Point Verification Gate (`1.800 m`, `<= 29K`, `0%` inv UV)
# ---------------------------------------------------------------------------

def patch_and_verify_mikal_glb(glb_path: Path, meshes: list[bpy.types.Object], arm_obj: bpy.types.Object) -> None:
    total_tris = 0
    min_z, max_z = 1e9, -1e9
    for m_obj in meshes:
        mesh = m_obj.data
        for v in mesh.vertices:
            assert all(math.isfinite(c) for c in v.co), f"NaN/Inf vertex in {m_obj.name}"
            min_z = min(min_z, v.co.z)
            max_z = max(max_z, v.co.z)
            assert len(v.groups) > 0, f"Unbound vertex {v.index} in {m_obj.name}"
            assert len(v.groups) <= 4, f">4 influences on vertex {v.index} in {m_obj.name}"
            w_sum = sum(g.weight for g in v.groups)
            assert abs(w_sum - 1.0) <= 1e-3, f"Bad weight sum {w_sum} on {m_obj.name}:{v.index}"
        bm = bmesh.new()
        bm.from_mesh(mesh)
        uv = bm.loops.layers.uv.active
        neg_uv = 0
        deg_3d = 0
        for f in bm.faces:
            total_tris += 1
            if f.calc_area() <= 1e-10:
                deg_3d += 1
            if uv is not None and len(f.loops) == 3:
                u0, v0 = f.loops[0][uv].uv
                u1, v1 = f.loops[1][uv].uv
                u2, v2 = f.loops[2][uv].uv
                if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
                    neg_uv += 1
        bm.free()
        assert neg_uv == 0, f"{m_obj.name}: {neg_uv} inverted UV tris!"
        assert deg_3d == 0, f"{m_obj.name}: {deg_3d} degenerate 3D tris!"

    assert abs(min_z) < 0.002, f"Expected min_z == 0.000, got {min_z:.4f}"
    assert 1.78 <= max_z <= 1.82, f"Expected height ~1.80 m, got {max_z:.4f}"
    assert total_tris <= 29000, f"Hero cap exceeded: {total_tris} > 29000 tris!"

    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "Invalid GLB magic"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    for holder in (g.setdefault("asset", {}), g):
        ex = holder.setdefault("extras", {})
        ex["odyssey_z_up"] = True
        ex["includes_head"] = True
    if g.get("scenes"):
        sex = g["scenes"][0].setdefault("extras", {})
        sex["odyssey_z_up"] = True
        sex["includes_head"] = True

    mask_mats_patched = 0
    for mat in g.get("materials", []):
        ef = mat.get("emissiveFactor")
        if ef:
            mat["emissiveFactor"] = [min(float(c), 0.72) for c in ef]
        ext_es = mat.get("extensions", {}).get("KHR_materials_emissive_strength")
        if ext_es and "emissiveStrength" in ext_es:
            ext_es["emissiveStrength"] = min(float(ext_es["emissiveStrength"]), 0.72)
        if "_MASK" in mat.get("name", ""):
            mat["alphaMode"] = "MASK"
            mat["alphaCutoff"] = 0.45
            mat["doubleSided"] = True
            mask_mats_patched += 1
        assert mat.get("alphaMode") != "BLEND", f"Disallowed alphaMode BLEND on {mat.get('name')}"
    assert mask_mats_patched == 3, f"Expected 3 MASK hair/brow/lash mats, patched {mask_mats_patched}"

    skins = g.get("skins", [])
    assert skins and len(skins[0].get("joints", [])) >= 55, "Expected PR_Human_v1 rig"
    assert len(g.get("meshes", [])) == len(meshes), f"Missing exported mesh: got {len(g.get('meshes', []))} != {len(meshes)}"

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

    kb = glb_path.stat().st_size / 1024.0
    print(
        f"[GATE OK] {glb_path.name}: {kb:.1f} KB, {total_tris} tris (<=29K), "
        f"{len(arm_obj.data.bones)} bones, {len(meshes)} meshes, Z=[{min_z:.4f}..{max_z:.4f}], "
        f"0% inv UVs, 0 deg tris, odyssey_z_up=true, includes_head=true"
    )


# ---------------------------------------------------------------------------
# 6. Sculptural 4-Panel 3/4 Rembrandt Lighting Studio QA Renderer (Cycles CPU)
# ---------------------------------------------------------------------------

def render_rembrandt_4panel(
    meshes: list[bpy.types.Object],
    out_sheet: Path,
    threads: int = 4,
) -> None:
    """Renders the mandatory 4-panel 3/4 Rembrandt lighting studio sheet directly from the
    exported Odyssey `+Z-up` (`+Y` forward) meshes in Cycles CPU (`-t 4`):
      - Top-Left:     Neutral Clay Head & Shoulders Front (`80 mm`)
      - Top-Right:    Neutral Clay Head & Shoulders 90-deg Right Profile (`80 mm`)
      - Bottom-Left:  Textured 3/4 Dialogue Close-Up (`80 mm`, Rembrandt key 40 deg / 35 deg)
      - Bottom-Right: Textured Full-Body Front + Back Composite (`55 mm`)"""
    t0 = time.time()
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.render.threads_mode = "FIXED"
    scene.render.threads = int(max(1, threads))
    scene.cycles.samples = 24
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 3
    scene.cycles.diffuse_bounces = 2
    scene.cycles.glossy_bounces = 1
    scene.cycles.transparent_max_bounces = 8
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.exposure = 0.25

    world = bpy.data.worlds.new("RembrandtStudioWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs["Color"].default_value = (0.022, 0.026, 0.032, 1.0)
        bg.inputs["Strength"].default_value = 0.35

    def add_area(name: str, loc: tuple[float, float, float], target: tuple[float, float, float], energy: float, size: float, col: tuple[float, float, float]) -> bpy.types.Object:
        ldata = bpy.data.lights.new(name, type="AREA")
        ldata.energy = energy
        ldata.size = size
        ldata.color = col
        lobj = bpy.data.objects.new(name, ldata)
        bpy.context.scene.collection.objects.link(lobj)
        lobj.location = Vector(loc)
        direction = Vector(target) - lobj.location
        lobj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
        return lobj

    # 3/4 Rembrandt lighting rig: single warm key 40 deg off-axis / 35 deg high, 28% cool fill, subtle rim
    lights = [
        add_area("RemKey",  (-1.35,  1.65, 2.38), (0.0, 0.0, 1.50), 195.0, 0.72, (1.00, 0.94, 0.86)),
        add_area("RemFill", ( 1.50,  1.30, 1.55), (0.0, 0.0, 1.45),  44.0, 1.25, (0.76, 0.86, 1.00)),
        add_area("RemRim",  ( 0.85, -1.60, 2.15), (0.0, 0.0, 1.50),  68.0, 0.85, (0.86, 0.92, 1.00)),
    ]

    cam_data = bpy.data.cameras.new("RemCam")
    cam_obj = bpy.data.objects.new("RemCam", cam_data)
    bpy.context.scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj

    def aim_cam(loc: tuple[float, float, float], target: tuple[float, float, float], lens: float) -> None:
        cam_data.lens = lens
        cam_obj.location = Vector(loc)
        cam_obj.rotation_euler = (Vector(target) - cam_obj.location).to_track_quat("-Z", "Y").to_euler()

    # Neutral clay override material (plus alpha-masked clay copies for hair/brows/lashes so
    # Panel 1 Front + Profile read as a pristine monochrome sculptural clay pass!)
    clay_mat = bpy.data.materials.new("RembrandtClay")
    clay_mat.use_nodes = True
    c_bsdf = next(n for n in clay_mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    c_bsdf.inputs["Base Color"].default_value = (0.56, 0.55, 0.53, 1.0)
    c_bsdf.inputs["Roughness"].default_value = 0.62
    c_bsdf.inputs["Metallic"].default_value = 0.0

    saved_mats = {m: list(m.data.materials) for m in meshes}
    mask_clay_cache: dict[str, bpy.types.Material] = {}
    for m, mlist in saved_mats.items():
        for mt in mlist:
            if mt and "_MASK" in mt.name and mt.name not in mask_clay_cache:
                cm = mt.copy()
                cm.name = f"{mt.name}_Clay"
                cnt = cm.node_tree
                cbsdf = next((n for n in cnt.nodes if n.type == "BSDF_PRINCIPLED"), None)
                if cbsdf is not None:
                    for lk in list(cbsdf.inputs["Base Color"].links):
                        cnt.links.remove(lk)
                    for lk in list(cbsdf.inputs["Roughness"].links):
                        cnt.links.remove(lk)
                    cbsdf.inputs["Base Color"].default_value = (0.50, 0.49, 0.47, 1.0)
                    cbsdf.inputs["Roughness"].default_value = 0.68
                mask_clay_cache[mt.name] = cm

    def set_clay(enabled: bool) -> None:
        for m in meshes:
            m.data.materials.clear()
            if enabled:
                orig = saved_mats[m][0] if saved_mats[m] else None
                if orig and orig.name in mask_clay_cache:
                    m.data.materials.append(mask_clay_cache[orig.name])
                else:
                    m.data.materials.append(clay_mat)
            else:
                for mt in saved_mats[m]:
                    m.data.materials.append(mt)

    with tempfile.TemporaryDirectory(prefix="pr_mikal_rem_") as td:
        tmp = Path(td)

        def snap(fname: str, w: int, h: int) -> np.ndarray:
            scene.render.resolution_x = w
            scene.render.resolution_y = h
            scene.render.resolution_percentage = 100
            scene.render.image_settings.file_format = "PNG"
            p = tmp / fname
            scene.render.filepath = str(p)
            bpy.ops.render.render(write_still=True)
            return load_image_topdown_rgba(p)[:, :, :3]

        # Panel 1A: Clay Head & Shoulders Front (80 mm)
        set_clay(True)
        aim_cam((0.0, 1.12, 1.60), (0.0, 0.0, 1.56), 80.0)
        p1_front = snap("p1_front.png", 640, 640)

        # Panel 1B: Clay Head & Shoulders 90-deg Profile (80 mm)
        aim_cam((-1.15, 0.02, 1.60), (0.0, 0.0, 1.56), 80.0)
        p1_side = snap("p1_side.png", 640, 640)

        # Panel 2: Textured 3/4 Dialogue Close-Up (80 mm)
        set_clay(False)
        aim_cam((-0.44, 0.94, 1.62), (0.0, 0.0, 1.58), 82.0)
        p2_close = snap("p2_close.png", 640, 640)

        # Panel 3: Full-Body Front (left half) + Full-Body Back (right half) at 55 mm
        aim_cam((0.0, 3.05, 0.96), (0.0, 0.0, 0.92), 55.0)
        p3_front = snap("p3_front.png", 320, 640)
        aim_cam((0.0, -3.05, 0.96), (0.0, 0.0, 0.92), 55.0)
        p3_back = snap("p3_back.png", 320, 640)
        p3_full = np.concatenate([p3_front, p3_back], axis=1)

        top_row = np.concatenate([p1_front, p1_side], axis=1)
        bot_row = np.concatenate([p2_close, p3_full], axis=1)
        sheet_rgb = np.concatenate([top_row, bot_row], axis=0)
        sheet_rgba = np.concatenate([
            np.clip(np.rint(sheet_rgb * 255.0), 0, 255).astype(np.uint8),
            np.full((sheet_rgb.shape[0], sheet_rgb.shape[1], 1), 255, dtype=np.uint8),
        ], axis=-1)

        out_sheet.parent.mkdir(parents=True, exist_ok=True)
        buf = (np.flipud(sheet_rgba).astype(np.float32) / 255.0).reshape(-1)
        im = bpy.data.images.new("_RemSheet", width=sheet_rgba.shape[1], height=sheet_rgba.shape[0], alpha=True)
        im.colorspace_settings.name = "sRGB"
        im.pixels.foreach_set(buf)
        im.update()
        im.filepath_raw = str(out_sheet)
        im.file_format = "PNG"
        im.save()
        bpy.data.images.remove(im)

    for obj in lights + [cam_obj]:
        bpy.data.objects.remove(obj, do_unlink=True)
    print(f"[mikal_pbr] Rendered 4-panel Rembrandt studio sheet -> {out_sheet} in {time.time() - t0:.1f}s")


# ---------------------------------------------------------------------------
# 7. Main Character Assembly & Export Pipeline
# ---------------------------------------------------------------------------

def build_companion_mikal(
    out_glb: Path,
    res: int = 1024,
    threads: int = 4,
    rembrandt_sheet: Path | None = None,
) -> None:
    t_start = time.time()
    print(f"[mikal_pbr] Building Mikal / Disciple (1.800 m PR_Human_v1, CPU -t {threads}) -> {out_glb}")
    reset_scene_cpu(threads=threads)

    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_mikal_pbr_"))
    common = make_v2_common_mats()

    # 1. Bespoke 3951 BBY Republic Historian & Former Padawan Field Materials (Rule 7 Honest Field Wear)
    boot_nrm = mpfb_asset_dir("clothes", "toigo_ankle_boots_male") / "BootsAnkle-norm.png"

    # Weathered olive-tan heavy spun-linen Republic field tunic (pure woven wool-linen bump,
    # low crevice_dark=0.08 so Cycles AO shades smoothly via ORM without muddy albedo facets!)
    tunic_olive = make_v2_pbr_mat(
        "Mikal_OliveTanFieldTunic", (0.41, 0.37, 0.26), (0.32, 0.29, 0.20),
        rough=0.89, rough_var=0.04, metal=0.0, grain_scale=165.0, bump_str=0.08, bump_dist=0.0006,
        crev_rgb=(0.18, 0.16, 0.11), crevice_dark=0.08, pattern="cloth",
    )
    # Muted Republic diplomatic cobalt-slate scholar trim (collar, tabard, hem border, cuff under-trim)
    cobalt_trim = make_v2_pbr_mat(
        "Mikal_MutedCobaltTrim", (0.16, 0.24, 0.37), (0.12, 0.18, 0.29),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=160.0, bump_str=0.08, bump_dist=0.0006,
        crev_rgb=(0.07, 0.10, 0.16), crevice_dark=0.10, pattern="cloth",
    )
    # Deep weathered charcoal-olive field trousers
    trousers_field = make_v2_pbr_mat(
        "Mikal_FieldTrousers", (0.19, 0.195, 0.175), (0.14, 0.145, 0.130),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=158.0, bump_str=0.09, bump_dist=0.0006,
        crev_rgb=(0.08, 0.08, 0.07), crevice_dark=0.10, pattern="cloth",
    )
    # Oiled weathered saddle-brown leather (cross-body archival satchel strap, belt, satchel, bracers)
    saddle_leather = make_v2_pbr_mat(
        "Mikal_OiledSaddleLeather", (0.28, 0.175, 0.105), (0.19, 0.115, 0.068),
        rough=0.56, rough_var=0.07, metal=0.0, grain_scale=34.0, bump_str=0.20,
        crev_rgb=(0.075, 0.045, 0.028), pattern="leather",
    )
    # Dusty Dantooine field boots (saddle leather warmed with honest Dantooine dry-earth patina!)
    dusty_boots = make_v2_pbr_mat(
        "Mikal_DantooineDustyBoots", (0.29, 0.215, 0.150), (0.18, 0.125, 0.085),
        rough=0.68, rough_var=0.08, metal=0.0, grain_scale=30.0, bump_str=0.24,
        crev_rgb=(0.085, 0.060, 0.040), pattern="leather",
        src_normal_path=boot_nrm, src_normal_str=0.72,
    )
    # Tarnished Old Republic archival bronze (belt buckle, satchel clasps, scroll tube, collar piping)
    archive_bronze = make_v2_pbr_mat(
        "Mikal_ArchiveBronze", (0.62, 0.43, 0.20), (0.44, 0.28, 0.12),
        rough=0.40, rough_var=0.05, metal=0.86, grain_scale=36.0, bump_str=0.14,
        crev_rgb=(0.15, 0.09, 0.035), pattern="brushed",
    )
    gunmetal = make_v2_pbr_mat(
        "Mikal_RepublicGunmetal", (0.27, 0.30, 0.34), (0.18, 0.20, 0.24),
        rough=0.42, rough_var=0.05, metal=0.84, grain_scale=36.0, bump_str=0.15,
        crev_rgb=(0.07, 0.08, 0.095), pattern="brushed",
    )

    mats = {
        "tunic_olive": tunic_olive,
        "cobalt_trim": cobalt_trim,
        "saddle_leather": saddle_leather,
        "dusty_boots": dusty_boots,
        "leather_dark": common["leather_dark"],
        "archive_bronze": archive_bronze,
        "gunmetal": gunmetal,
    }

    # 2. Create CC0 MPFB2 Adult Male Base & Equip Anatomical Parts + Republic Field Uniform
    human, rig = create_mikal_mpfb_actor()

    eyes = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyes", "high-poly"), human,
        asset_type="Eyes", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    eyebrows = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyebrows", "eyebrow001"), human,
        asset_type="Eyebrows", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    eyelashes = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyelashes", "eyelashes01"), human,
        asset_type="Eyelashes", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    hair = HumanService.add_mhclo_asset(
        find_mpfb_asset("hair", "short02"), human,
        asset_type="Hair", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit02",
        override_mat=tunic_olive, solidify_t=0.0,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "toigo_ankle_boots_male",
        override_mat=dusty_boots, solidify_t=0.0,
    )

    pose_mpfb_mikal_apose(rig)
    joints_b = record_all_pr_human_joints_b(rig)
    bones = {
        k: bone_pos_e(rig, k)
        for k in (
            "head", "neck_01", "pelvis", "spine_01", "spine_02", "spine_03",
            "upperarm_l", "upperarm_r", "lowerarm_l", "lowerarm_r",
            "hand_l", "hand_r", "thigh_l", "thigh_r", "calf_l", "calf_r",
        )
    }
    neck_e, head_e, pelv_e = bones["neck_01"], bones["head"], bones["pelvis"]
    wr_l_e, wr_r_e = bones["hand_l"], bones["hand_r"]

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for obj in (human, eyes, eyebrows, eyelashes, hair, suit, boots):
        flatten_mpfb_preserving_weights(obj, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # 3. Trim ONLY Hidden Covered Body Faces while keeping 100% UNCUT Head, Face, Ears, Neck &
    #    Intact Sandy-Ash Scalp Under-Cap! Optimize ONLY non-facial 5-finger hands cleanly.
    hands_obj = human.copy()
    hands_obj.data = human.data.copy()
    bpy.context.scene.collection.objects.link(hands_obj)

    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    # Compute exact neck column center so the ENTIRE unbroken head + neck/throat column
    # (`r <= 0.066`, descending 13 cm deep inside the closed crewneck collar!) stays 100% UNCUT
    # while 100% of covered shoulder, trapezius, upper-back, chest & torso skin is cleanly deleted!
    nk_body_pts = [
        b2e(v.co) for v in bm_h.verts
        if (neck_e.y + 0.008) < b2e(v.co).y < (neck_e.y + 0.056)
        and math.hypot(b2e(v.co).x, b2e(v.co).z - neck_e.z) < 0.078
    ]
    ncx_b = sum(p.x for p in nk_body_pts) / len(nk_body_pts) if nk_body_pts else 0.0
    ncz_b = sum(p.z for p in nk_body_pts) / len(nk_body_pts) if nk_body_pts else neck_e.z
    # Preserve 100% of the entire head AND unbroken throat/Adam's-apple column (`r <= 0.080`
    # down to `neck_e.y - 0.140`, well inside the closed crewneck) while deleting 100% of hidden
    # outer-shoulder, trapezius, upper-back, chest & torso skin (`r > 0.080` below `neck_e.y - 0.022`)!
    del_body_v = [
        v for v in bm_h.verts
        if b2e(v.co).y < neck_e.y - 0.140
        or (
            b2e(v.co).y < neck_e.y - 0.022
            and math.hypot(b2e(v.co).x - ncx_b, b2e(v.co).z - ncz_b) > 0.080
        )
    ]
    if del_body_v:
        bmesh.ops.delete(bm_h, geom=del_body_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()

    bm_hd = bmesh.new()
    bm_hd.from_mesh(hands_obj.data)
    del_non_hand = [
        v for v in bm_hd.verts
        if not ((b2e(v.co) - wr_l_e).length < 0.140 or (b2e(v.co) - wr_r_e).length < 0.140)
    ]
    if del_non_hand:
        bmesh.ops.delete(bm_hd, geom=del_non_hand, context="VERTS")
    bm_hd.to_mesh(hands_obj.data)
    bm_hd.free()
    hands_obj.data.update()
    decimate_preserving_uvs_and_weights(hands_obj, 0.36)

    bpy.ops.object.select_all(action="DESELECT")
    human.select_set(True)
    hands_obj.select_set(True)
    bpy.context.view_layer.objects.active = human
    bpy.ops.object.join()
    human.name = "Mikal_HeadAndHands"

    # 4. Catmull-Clark SUBSURF(1) Upper Republic Field Tunic (`male_casualsuit02` Closed Crewneck)
    #    + Razor-Straight Bisected Hem! Quadruples shoulder/upper-back/chest/sleeve smoothness
    #    (seam strictly hidden at waist under `Mikal_FieldBelt`) -> ZERO polygonal faceting!
    suit.data.materials.clear()
    suit.data.materials.append(tunic_olive)     # slot 0: Weathered olive-tan Republic field tunic
    suit.data.materials.append(trousers_field)  # slot 1: Dark charcoal-olive field trousers
    suit.data.materials.append(cobalt_trim)     # slot 2: Muted Republic cobalt-slate tunic hem border
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    tunic_hem_y = pelv_e.y - 0.082  # Slightly longer Republic scholar field-tunic skirt!
    wy_split = pelv_e.y + 0.082     # Exact waist centerline completely hidden under `Mikal_FieldBelt`!
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    # Trim trouser hem cleanly inside the mid-calf leather boot shaft (+0.055) -> ZERO trouser poke-through!
    del_sv = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y + 0.055]
    if del_sv:
        bmesh.ops.delete(bm_s, geom=del_sv, context="VERTS")

    # Gentle worsted tailoring press (keeping 100% of `male_casualsuit02`'s smooth closed crewneck!)
    inner_torso_vs = [v for v in bm_s.verts if not v.is_boundary and b2e(v.co).y >= tunic_hem_y - 0.02]
    inner_leg_vs = [v for v in bm_s.verts if not v.is_boundary and b2e(v.co).y < tunic_hem_y - 0.02]
    for _ in range(5):
        if inner_torso_vs:
            bmesh.ops.smooth_vert(bm_s, verts=inner_torso_vs, factor=0.38, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    for _ in range(3):
        if inner_leg_vs:
            bmesh.ops.smooth_vert(bm_s, verts=inner_leg_vs, factor=0.30, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    bmesh.ops.dissolve_degenerate(bm_s, dist=1e-5, edges=bm_s.edges)
    for f in bm_s.faces:
        f.smooth = True
    for e in bm_s.edges:
        e.smooth = True
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()

    # Apply 1-level Catmull-Clark Subdivision cleanly to the ENTIRE upper torso, shoulders, upper back
    # & sleeves (above belt line `wy_split`) while keeping trousers untouched -> silk-smooth shoulders!
    suit_upper = suit.copy()
    suit_upper.data = suit.data.copy()
    bpy.context.scene.collection.objects.link(suit_upper)

    bm_up = bmesh.new()
    bm_up.from_mesh(suit_upper.data)
    del_up = [f for f in bm_up.faces if b2e(f.calc_center_median()).y < wy_split - 0.010]
    if del_up:
        bmesh.ops.delete(bm_up, geom=del_up, context="FACES")
    bm_up.to_mesh(suit_upper.data)
    bm_up.free()
    suit_upper.data.update()

    bpy.ops.object.select_all(action="DESELECT")
    suit_upper.select_set(True)
    bpy.context.view_layer.objects.active = suit_upper
    sub = suit_upper.modifiers.new("SmoothShoulders", "SUBSURF")
    sub.subdivision_type = "CATMULL_CLARK"
    sub.levels = 1
    sub.render_levels = 1
    sub.uv_smooth = "PRESERVE_CORNERS"
    sub.boundary_smooth = "PRESERVE_CORNERS"
    bpy.ops.object.modifier_apply(modifier=sub.name)

    bm_lo = bmesh.new()
    bm_lo.from_mesh(suit.data)
    del_lo = [f for f in bm_lo.faces if b2e(f.calc_center_median()).y >= wy_split - 0.010]
    if del_lo:
        bmesh.ops.delete(bm_lo, geom=del_lo, context="FACES")
    bm_lo.to_mesh(suit.data)
    bm_lo.free()
    suit.data.update()

    bpy.ops.object.select_all(action="DESELECT")
    suit.select_set(True)
    suit_upper.select_set(True)
    bpy.context.view_layer.objects.active = suit
    bpy.ops.object.join()

    # Apply razor-straight horizontal plane bisects + subtle Republic tunic skirt overhang
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    for cut_y in (tunic_hem_y, tunic_hem_y + 0.026):
        geom_all = list(bm_s.verts) + list(bm_s.edges) + list(bm_s.faces)
        bmesh.ops.bisect_plane(
            bm_s, geom=geom_all,
            plane_co=Vector((0.0, 0.0, cut_y)),
            plane_no=Vector((0.0, 0.0, 1.0)),
            clear_inner=False, clear_outer=False,
        )
    bm_s.normal_update()
    for v in bm_s.verts:
        pe = b2e(v.co)
        if pe.y >= tunic_hem_y - 1e-4 and pe.y < pelv_e.y + 0.06:
            t_hem = max(0.0, min(1.0, (pelv_e.y + 0.06 - pe.y) / max(pelv_e.y + 0.06 - tunic_hem_y, 0.02)))
            rad_xy = Vector((v.co.x, v.co.y, 0.0))
            if rad_xy.length > 0.03:
                v.co += rad_xy.normalized() * (0.0012 + 0.0042 * t_hem)
    for f in bm_s.faces:
        cy = b2e(f.calc_center_median()).y
        if cy < tunic_hem_y - 1e-4:
            f.material_index = 1
        elif cy < tunic_hem_y + 0.026 - 1e-4:
            f.material_index = 2
        else:
            f.material_index = 0
    bmesh.ops.triangulate(bm_s, faces=bm_s.faces)
    bmesh.ops.dissolve_degenerate(bm_s, dist=1e-5, edges=bm_s.edges)
    for f in bm_s.faces:
        f.smooth = True
    for e in bm_s.edges:
        e.smooth = True
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    ensure_outward_clothing_normals(suit, pelv_e)

    bm_bt = bmesh.new()
    bm_bt.from_mesh(boots.data)
    bmesh.ops.dissolve_degenerate(bm_bt, dist=1e-5, edges=bm_bt.edges)
    bm_bt.to_mesh(boots.data)
    bm_bt.free()
    boots.data.update()
    decimate_preserving_uvs_and_weights(boots, 0.26)
    # Enforce strictly outward normals independently on LEFT & RIGHT boots relative to each boot's
    # own centroid (prevents disconnected right-boot inversion during decimation!)
    bm_bt = bmesh.new()
    bm_bt.from_mesh(boots.data)
    bmesh.ops.recalc_face_normals(bm_bt, faces=bm_bt.faces)
    bm_bt.normal_update()
    for side_sign in (1.0, -1.0):
        side_fs = [f for f in bm_bt.faces if (f.calc_center_median().x > 0.0 if side_sign > 0 else f.calc_center_median().x <= 0.0)]
        if not side_fs:
            continue
        c_boot = sum((f.calc_center_median() for f in side_fs), Vector((0.0, 0.0, 0.0))) / float(len(side_fs))
        out_votes = sum(1 for f in side_fs if (f.calc_center_median() - c_boot).dot(f.normal) > 0.0)
        if out_votes < len(side_fs) * 0.5:
            bmesh.ops.reverse_faces(bm_bt, faces=side_fs)
    for f in bm_bt.faces:
        f.smooth = True
    bm_bt.to_mesh(boots.data)
    bm_bt.free()
    boots.data.update()

    # 5. Add Republic Scholar Collar, Cobalt Tabard, Cross-Body Archival Satchel, Belt & Dusty Gaiters
    cloth_objs: list[bpy.types.Object] = [suit, boots]
    metal_objs: list[bpy.types.Object] = []
    add_mikal_republic_scholar_gear(suit, human, boots, cloth_objs, metal_objs, bones, mats)

    # 6. Process Living Steel-Blue Eyes, 3D MASK Male Brows/Lashes & Sandy-Blond Swept Hair
    eyes = build_living_steel_blue_eyes(eyes, tmp_dir, tex_size=512)
    eyebrows, eyelashes = process_mikal_brows_and_lashes(eyebrows, eyelashes, tmp_dir)
    hair = process_mikal_sandy_blond_hair(hair, head_e, tmp_dir)

    # 7. Bake Living 3-Zone Vascular Male Dermal PBR + Local Anatomical AO on UNCUT Native Head UV!
    #    HIDE EVERY NON-SKIN OBJECT (hair cards, brows, lashes, eyes, collar, tunic, metal) during
    #    the skin bake so ZERO hair-card blobs or collar shadow seams ever appear on forehead/cheeks/ear!
    skin_tex_path = mpfb_asset_dir("skins", "young_caucasian_male") / "young_lightskinned_male_diffuse.png"
    paint_mikal_dermal_zones(human, head_e, neck_e)
    dermal_mat = build_mikal_dermal_shader(skin_tex_path)
    human.data.materials.clear()
    human.data.materials.append(dermal_mat)

    hide_for_skin = [eyes, eyebrows, eyelashes, hair] + cloth_objs + metal_objs
    hero_skin = bake_mikal_uncut_skin(human, hide_objs=hide_for_skin, res=res)

    # 8. Cycles CPU Clean Wide-Gutter Bake of Republic Field Outfit & Archival Hardware (`0%` Inv UV!)
    hide_for_uniform = [hero_skin, eyes, eyebrows, eyelashes, hair] + metal_objs
    hero_uniform = bake_mikal_outfit_clean(
        "Mikal_RepublicFieldOutfit", cloth_objs, hide_for_uniform,
        res=res, max_albedo_srgb=0.78, ao_floor=0.66,
    )
    hide_for_metal = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_uniform]
    hero_metal = bake_mikal_outfit_clean(
        "Mikal_ArchiveHardware", metal_objs, hide_for_metal,
        res=512, max_albedo_srgb=0.78, ao_floor=0.60,
    )

    # Clean micro-degenerate tris & zero-area UV slivers cleanly before export
    export_meshes = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_uniform, hero_metal]
    for m_obj in export_meshes:
        bm_c = bmesh.new()
        bm_c.from_mesh(m_obj.data)
        bmesh.ops.dissolve_degenerate(bm_c, dist=1e-5, edges=bm_c.edges)
        bmesh.ops.triangulate(bm_c, faces=bm_c.faces)
        uv_c = bm_c.loops.layers.uv.active
        if uv_c is not None:
            bad_uv_f = []
            for f in bm_c.faces:
                if f.calc_area() <= 1e-10:
                    bad_uv_f.append(f)
                    continue
                if len(f.loops) == 3:
                    u0, v0 = f.loops[0][uv_c].uv
                    u1, v1 = f.loops[1][uv_c].uv
                    u2, v2 = f.loops[2][uv_c].uv
                    if abs((u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)) <= 1e-7:
                        bad_uv_f.append(f)
            if bad_uv_f:
                bmesh.ops.delete(bm_c, geom=bad_uv_f, context="FACES")
        bm_c.to_mesh(m_obj.data)
        bm_c.free()
        m_obj.data.validate(verbose=False)
        m_obj.data.update()

    # 9. Transform to Native KOTOR II Odyssey `+Z-up`, `+Y` Forward, `1.800 m`, `min_z = 0.000`
    joints_k2 = transform_to_odyssey_k2_and_ground(export_meshes, joints_b, target_height=1.800)
    for m_obj in export_meshes:
        fb = "head_g" if m_obj in (eyes, eyebrows, eyelashes, hair) else "torsoUpr_g"
        remap_weights_pr_human_v1(m_obj, fallback_bone=fb)

    arm_obj = build_pr_human_v1_armature("pr_npc_mikal", joints_k2)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    # 10. Export glTF 2.0 Binary `.glb` (`export_yup=False`) & Run 7-Point Verification Gate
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
    patch_and_verify_mikal_glb(out_glb, export_meshes, arm_obj)

    # 11. Optional 4-Panel 3/4 Rembrandt Lighting Studio QA Sheet (Cycles CPU -t 4)
    if rembrandt_sheet is not None:
        render_rembrandt_4panel(export_meshes, rembrandt_sheet, threads=threads)

    print(f"[mikal_pbr] Finished in {time.time() - t_start:.1f}s -> {out_glb}")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Mikal (Disciple) PR_Human_v1 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_npc_mikal.glb")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--rembrandt-sheet", type=Path, default=None)
    args = ap.parse_args(argv)
    build_companion_mikal(args.out, res=args.res, threads=args.threads, rembrandt_sheet=args.rembrandt_sheet)


if __name__ == "__main__":
    main()
