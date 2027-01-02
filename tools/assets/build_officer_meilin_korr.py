#!/usr/bin/env python3
"""
Project Redemption -- Wave 4E Hero NPC `PR_Human_v1` Character Asset:
Officer Mei-Lin Korr (`pack/models/pr_npc_meilin_korr.glb`)
Citadel Station TSF Orbital Traffic Dispatcher (`202tel` Entertainment Module 081 TSF HQ Back Offices)

100% Clean-Room 3951 BBY Star Wars Citadel Station Character (`LEGAL.md` / PR-SCL v1.0):
  - CC0 MPFB2 anatomical adult East Asian female base (`1.680 m`, `Odyssey +Z-up`, `+Y` forward
    matching KOTOR II `N_RepSold_F`/`s_female02`/`redeemed_glb.rs`, `min_z = 0.000`,
    `extras.odyssey_z_up = true`, `extras.includes_head = true`), preserving UNCUT MPFB2 facial
    quad loops (eyelids, nasolabial folds, lips, ears) and uncut 5-finger hands with ZERO QEM
    decimation on the face, dead-level Frankfurt horizontal gaze, plus subtle 5-8% real-human
    facial asymmetry.
  - Three-zone vascular dermal PBR + Cycles CPU (`-t 4`) ray-traced Ambient Occlusion (`ORM R` +
    glTF `occlusionTexture`), per-zone dermal roughness (`0.40-0.46` T-zone/lips/tear-rim,
    `0.54-0.64` cheeks/neck/hands, `0.74-0.80` brow/hairline roots, `metallic = 0.0`), and fine
    dermal micro-pore tangent normals.
  - Living recessed dual-layer eyes (`high-poly` outer globe, warm ivory-grey sclera, baked
    upper-lid ambient shadow over top 28% of iris, deep dark chestnut-espresso East Asian iris
    + crisp dark limbal ring, physical glossy cornea `roughness = 0.08`, zero fake painted
    catchlights), paired with CC0 MPFB2 3D alpha-cutout (`MASK`) upper/lower eyelashes
    (`eyelashes02`) and directional arched eyebrows (`eyebrow004`).
  - Pulled-back regulation TSF officer chignon bun (`rehmanpolanski_hair_bun_brown`) sculpted
    closely to the occiput and re-toned to natural deep jet-espresso East Asian hair with
    feathered alpha-cutout (`MASK`) hairline/temple/nape wisps, matte slate-navy bun wrap,
    feathered root-tinted scalp under-cap, matte-satin roughness (`0.66-0.76`), and dual-half
    UV packing guaranteeing `0.0%` inverted UVs.
  - Tailored TSF Citadel Security Service Dress Uniform (`male_casualsuit01` tailored to adult
    female silhouette + `toigo_ankle_boots_female`): matte slate-blue structured wool-twill
    officer tunic with crisp dark-navy standing collar, flush surface-conformed shoulder trim,
    3-pip burnished amber-bronze rank plaque & beveled TSF Citadel crest, deep charcoal duty
    trousers, polar-contoured matte leather utility belt with hip orbital-traffic datapad pouch
    & code cylinders, honest light orbital-desk wear (never battle-ravaged, never glossy plastic),
    and signature right-ear TSF orbital-traffic comlink earpiece + curved boom mic with bloom-safe
    status LED (`emissive <= 0.68`).
  - Canonical `PR_Human_v1` / `PMBIM` superset skeleton (68 bones: core body, 20 articulated
    finger bones, twist bones, `torsoMid_g`, facial bones `jaw_g`/`eye_L`/`eye_R`, and all
    required Odyssey sockets), `<= 29,000` tris Hero budget, max 4 influences/vertex summing `1.0`,
    `0` unbound verts, `0.0%` inverted UVs, `0` degenerate tris, `0` red backfaces, all textures
    power-of-two `<= 1024x1024`.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background -t 4 --python-exit-code 1 \
      --python tools/assets/build_officer_meilin_korr.py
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
from mathutils import Euler, Matrix, Quaternion, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import apply_all_modifiers, make_obj, srgb_to_lin  # noqa: E402
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
    bake_zone_uv_positive_bloom_safe,
    decimate_preserving_uvs_and_weights,
    flatten_mpfb_preserving_weights,
    make_v2_common_mats,
    make_v2_pbr_mat,
    mpfb_asset_dir,
    record_mpfb_joints_b,
    transform_to_odyssey_k2_and_ground,
)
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
    curl_fingers,
    e2b,
    equip_mpfb_garment,
    find_mpfb_asset,
)

from bl_ext.blender_org.mpfb.services.humanservice import HumanService  # noqa: E402
from bl_ext.blender_org.mpfb.services.locationservice import LocationService  # noqa: E402
from bl_ext.blender_org.mpfb.services.targetservice import TargetService  # noqa: E402


# ---------------------------------------------------------------------------
# 1. Deterministic Headless Cycles CPU-Only Scene & Texture Helpers (-t 4)
# ---------------------------------------------------------------------------

def reset_scene_cpu(threads: int = 4) -> None:
    """Resets Blender cleanly to deterministic Cycles CPU-only mode (`-t 4`)."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.render.threads_mode = "FIXED"
    scene.render.threads = int(max(1, threads))
    scene.cycles.samples = 12
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 2
    scene.cycles.diffuse_bounces = 1
    scene.cycles.glossy_bounces = 0
    scene.render.bake.margin = 16
    scene.render.bake.margin_type = "EXTEND"
    scene.render.bake.use_clear = True
    scene.render.bake.use_selected_to_active = False


def save_np_png_and_load(
    name: str,
    rgba_u8: np.ndarray,
    tmp_dir: Path,
    non_color: bool = False,
) -> bpy.types.Image:
    """Saves an `(H, W, 4)` uint8 RGBA top-down image to PNG via Blender, reloads & packs it."""
    h, w, c = rgba_u8.shape
    assert c == 4, f"Expected RGBA, got shape {rgba_u8.shape}"
    buf = (np.flipud(rgba_u8).astype(np.float32) / 255.0).reshape(-1)
    tmp_img = bpy.data.images.new(f"_tmp_{name}", width=w, height=h, alpha=True, float_buffer=False)
    tmp_img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    tmp_img.pixels.foreach_set(buf)
    tmp_img.update()
    png_path = tmp_dir / f"{name}.png"
    tmp_img.filepath_raw = str(png_path)
    tmp_img.file_format = "PNG"
    tmp_img.save()
    bpy.data.images.remove(tmp_img)

    img = bpy.data.images.load(str(png_path), check_existing=False)
    img.name = name
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pack()
    return img


def load_image_topdown_rgba(path: Path) -> np.ndarray:
    """Loads an image via Blender and returns top-down `(H, W, 4)` float32 in `[0, 1]`."""
    im = bpy.data.images.load(str(path), check_existing=False)
    w, h = im.size[0], im.size[1]
    arr = np.empty(w * h * 4, dtype=np.float32)
    im.pixels.foreach_get(arr)
    bpy.data.images.remove(im)
    return np.flipud(arr.reshape((h, w, 4)))


def resize_bilinear(arr: np.ndarray, out_h: int, out_w: int) -> np.ndarray:
    """Clean vectorized NumPy bilinear image resize for `(H, W, C)` float32 arrays."""
    h, w, _ = arr.shape
    if h == out_h and w == out_w:
        return arr.copy()
    ys = np.linspace(0.0, h - 1.0, out_h, dtype=np.float32)
    xs = np.linspace(0.0, w - 1.0, out_w, dtype=np.float32)
    y0 = np.floor(ys).astype(np.int32)
    x0 = np.floor(xs).astype(np.int32)
    y1 = np.minimum(y0 + 1, h - 1)
    x1 = np.minimum(x0 + 1, w - 1)
    fy = (ys - y0)[:, None, None]
    fx = (xs - x0)[None, :, None]
    v00 = arr[y0[:, None], x0[None, :]]
    v10 = arr[y0[:, None], x1[None, :]]
    v01 = arr[y1[:, None], x0[None, :]]
    v11 = arr[y1[:, None], x1[None, :]]
    return (v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy


def pack_dual_flipped_atlas_and_fix_uvs(
    obj: bpy.types.Object,
    src_rgba: np.ndarray,
    out_size: int = 1024,
) -> np.ndarray:
    """Eliminates 100% of negative-UV triangles on mirrored MPFB2 assets (hair cards, eyelashes)
    with ZERO visual distortion by packing original (`V in [0.5, 1.0]`) and horizontally flipped
    (`V in [0.0, 0.5]`) halves into one power-of-two atlas."""
    half_h = out_size // 2
    top_half = resize_bilinear(src_rgba, half_h, out_size)
    bot_half = np.ascontiguousarray(top_half[:, ::-1, :])
    atlas = np.concatenate([top_half, bot_half], axis=0)

    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    uv = bm.loops.layers.uv.active
    if uv is not None:
        for f in bm.faces:
            u0, v0 = f.loops[0][uv].uv
            u1, v1 = f.loops[1][uv].uv
            u2, v2 = f.loops[2][uv].uv
            area2 = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
            if area2 < 0.0:
                for lp in f.loops:
                    u, v = lp[uv].uv
                    lp[uv].uv = (1.0 - u, max(0.002, min(0.498, v * 0.5)))
            else:
                for lp in f.loops:
                    u, v = lp[uv].uv
                    lp[uv].uv = (u, max(0.502, min(0.998, 0.5 + v * 0.5)))
    for f in bm.faces:
        f.smooth = True
    bm.to_mesh(obj.data)
    bm.free()
    obj.data.update()
    return atlas


def ensure_outward_clothing_normals(obj: bpy.types.Object, pelv_e: Vector) -> None:
    """Verifies & enforces strictly outward normals on single-shell MPFB2 garments (zero red
    backfaces!) by comparing majority face-normal orientation against the body spine/limb center."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    inward_count = 0
    total_checked = 0
    for f in bm.faces:
        pe = b2e(f.calc_center_median())
        ne = b2e(f.normal)
        # Reference spine axis: X=0 for torso/head, X=+/-0.10 for legs below pelvis, limb ray for arms
        if pe.y < pelv_e.y - 0.05:
            cx = 0.095 if pe.x >= 0.0 else -0.095
            ref = Vector((pe.x - cx, 0.0, pe.z))
        elif abs(pe.x) > 0.24:
            # Arms: outward perpendicular to arm axis in Y/Z
            ref = Vector((0.0, 0.0, pe.z))
        else:
            ref = Vector((pe.x, 0.0, pe.z))
        if ref.length > 0.03:
            total_checked += 1
            if ne.dot(ref) < 0.0:
                inward_count += 1
    if total_checked > 0 and inward_count > total_checked * 0.5:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
        bm.normal_update()
    for f in bm.faces:
        f.smooth = True
    for e in bm.edges:
        e.smooth = True
    bm.to_mesh(obj.data)
    bm.free()
    if obj.data.has_custom_normals:
        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj
        bpy.ops.mesh.customdata_custom_splitnormals_clear()
    obj.data.update()


# ---------------------------------------------------------------------------
# 2. Adult East Asian Female MPFB2 Anatomy & Level Composed TSF Posture
# ---------------------------------------------------------------------------

def apply_mpfb_target(human: bpy.types.Object, rel_name: str, weight: float) -> None:
    """Applies a single MPFB2 anatomical target cleanly if present on disk."""
    try:
        t_root = Path(LocationService.get_mpfb_data("targets"))
        cand = [
            t_root / f"{rel_name}.target.gz",
            t_root / f"{rel_name}.target",
        ]
        full_p = next((p for p in cand if p.exists()), None)
        if full_p is None:
            stem = rel_name.split("/")[-1]
            tp = TargetService.target_full_path(stem)
            if tp and Path(tp).exists():
                full_p = Path(tp)
        if full_p is not None:
            TargetService.load_target(human, str(full_p), weight=float(weight))
        else:
            print(f"    [WARN] target `{rel_name}` not found on disk")
    except Exception as exc:
        print(f"    [WARN] target `{rel_name}` skipped: {exc}")


def create_meilin_mpfb_actor() -> tuple[bpy.types.Object, bpy.types.Object]:
    """Creates Officer Mei-Lin Korr's adult East Asian female CC0 MPFB2 base (~29yo, composed,
    fit-slender adult proportions, realistic zygomatic/orbital/epicanthic/lip anatomy + subtle
    5-8% real-human asymmetry) rigged to MPFB2 `game_engine`."""
    md = TargetService.get_default_macro_info_dict()
    md["gender"] = 0.03       # Adult female
    md["age"] = 0.54          # ~28-30yo composed veteran TSF officer (0.50 = 25yo adult)
    md["muscle"] = 0.44       # Poised, fit, natural clavicle/deltoid definition
    md["weight"] = 0.42       # Natural slender-athletic adult build
    md["height"] = 0.49       # ~1.68 m natural 7.4H adult proportions
    md["proportions"] = 0.52
    md["cupsize"] = 0.44
    md["firmness"] = 0.55
    md["race"] = {"asian": 0.92, "caucasian": 0.08, "african": 0.00}

    human = HumanService.create_human(macro_detail_dict=md, mask_helpers=True, feet_on_ground=True)

    targets = [
        # Defined zygomatic cheekbones & balanced oval face
        ("cheek/l-cheek-bones-incr", 0.22),
        ("cheek/r-cheek-bones-incr", 0.22),
        ("cheek/l-cheek-volume-decr", 0.08),
        ("cheek/r-cheek-volume-decr", 0.08),
        ("head/head-oval", 0.14),
        # Natural recessed orbital depth, relaxed composed upper lid (covers top ~24% of iris!)
        # & authentic East Asian epicanthic almond eye contour (ZERO bug-eyed stare!)
        ("eyes/l-eye-epicanthus-in", 0.34),
        ("eyes/r-eye-epicanthus-in", 0.34),
        ("eyes/l-eye-eyefold-down", 0.36),
        ("eyes/r-eye-eyefold-down", 0.36),
        ("eyes/l-eye-height1-decr", 0.44),
        ("eyes/r-eye-height1-decr", 0.44),
        ("eyes/l-eye-height2-decr", 0.34),
        ("eyes/r-eye-height2-decr", 0.34),
        ("eyes/l-eye-corner2-up", 0.14),
        ("eyes/r-eye-corner2-up", 0.14),
        ("eyes/l-eye-push1-in", 0.22),
        ("eyes/r-eye-push1-in", 0.22),
        ("eyes/l-eye-scale-decr", 0.08),
        ("eyes/r-eye-scale-decr", 0.08),
        # Refined natural nose bridge & nostrils
        ("nose/nose-width1-decr", 0.14),
        ("nose/nose-flaring-decr", 0.10),
        ("nose/nose-point-up", 0.06),
        ("nose/nose-scale-depth-decr", 0.08),
        # Sculpted philtrum, Cupid's bow & naturally CLOSED composed calm expression (zero open mouth!)
        ("mouth/mouth-cupidsbow-incr", 0.16),
        ("mouth/mouth-philtrum-volume-incr", 0.14),
        ("mouth/mouth-angles-up", 0.14),
        ("mouth/mouth-scale-vert-decr", 0.18),
        ("mouth/mouth-upperlip-middle-down", 0.12),
        ("mouth/mouth-lowerlip-middle-up", 0.16),
        ("mouth/mouth-lowerlip-volume-incr", 0.06),
        ("mouth/mouth-upperlip-volume-incr", 0.06),
        # Clean tapered jaw & chin balance
        ("chin/chin-width-decr", 0.10),
        ("chin/chin-prominent-incr", 0.08),
        # Subtle real-human asymmetry (5-8%) defeating sterile CG mirror symmetry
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


def pose_mpfb_composed_officer_apose(rig: bpy.types.Object) -> None:
    """Poses Mei-Lin into a poised, upright KOTOR II `s_female02` / `N_RepSold_F` compatible rest
    A-pose with DEAD-LEVEL horizontal gaze (zero backward head tilt!)."""
    aim_bone_e(rig, "thigh_l", (0.08, -0.996, -0.015))
    aim_bone_e(rig, "calf_l",  (0.03, -0.999, -0.030))
    aim_bone_e(rig, "thigh_r", (-0.08, -0.996, -0.015))
    aim_bone_e(rig, "calf_r",  (-0.03, -0.999, -0.030))

    # Neutral poised upright torso (keep head & neck 100% level -- NEVER pitch head upward!)
    aim_bone_e(rig, "spine_01", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_03", (0.0, 1.0, 0.0))
    # Subtle natural anatomical 5-deg neck poise while keeping head bone strictly upright (gaze dead-level!)
    pb_neck = rig.pose.bones.get("neck_01")
    pb_head = rig.pose.bones.get("head")
    if pb_neck is not None:
        pb_neck.rotation_mode = "XYZ"
        pb_neck.rotation_euler = Euler((0.0, 0.0, 0.0), "XYZ")
    if pb_head is not None:
        pb_head.rotation_mode = "XYZ"
        pb_head.rotation_euler = Euler((0.0, 0.0, 0.0), "XYZ")

    aim_bone_e(rig, "upperarm_l", (0.54, -0.84, -0.02))
    aim_bone_e(rig, "lowerarm_l", (0.50, -0.86,  0.04))
    aim_bone_e(rig, "hand_l",     (0.46, -0.88,  0.06))

    aim_bone_e(rig, "upperarm_r", (-0.54, -0.84, -0.02))
    aim_bone_e(rig, "lowerarm_r", (-0.50, -0.86,  0.04))
    aim_bone_e(rig, "hand_r",     (-0.46, -0.88,  0.06))

    curl_fingers(rig, "l", 14.0)
    curl_fingers(rig, "r", 14.0)
    bpy.context.view_layer.update()


# ---------------------------------------------------------------------------
# 3. Three-Zone Vascular Dermal PBR + Cycles CPU Bake (Preserving Uncut Face UV!)
# ---------------------------------------------------------------------------

def paint_dermal_anatomical_zones(
    human_obj: bpy.types.Object,
    head_e: Vector,
    neck_e: Vector,
) -> None:
    """Paints an exact 3D-landmark vertex color attribute (`DermalZones`) on the uncut MPFB2 head,
    neck & hands so Cycles CPU bakes physically accurate:
      - R = T-zone / lips / lower-lid tear-rim mask (`roughness 0.40-0.46`)
      - G = Subtle midface vascular rose-warm flush (cheeks, nose tip, ears, lips -- NOT eye lids!)
      - B = Scalp / hairline / nape root darkening mask (blends under hair cards seamlessly!)
      - A = Brow & hairline root higher-roughness zone (`0.72-0.78`)"""
    mesh = human_obj.data
    if "DermalZones" in mesh.color_attributes:
        mesh.color_attributes.remove(mesh.color_attributes["DermalZones"])
    col_attr = mesh.color_attributes.new(name="DermalZones", type="BYTE_COLOR", domain="POINT")

    head_pts = [b2e(v.co) for v in mesh.vertices if b2e(v.co).y > neck_e.y + 0.03]
    crown_y = max((p.y for p in head_pts), default=head_e.y + 0.14)
    chin_y = min((p.y for p in head_pts if p.z > 0.04), default=head_e.y - 0.075)
    head_h = max(crown_y - chin_y, 0.20)
    y_lips = chin_y + 0.215 * head_h
    y_nose = chin_y + 0.385 * head_h
    y_eye = chin_y + 0.500 * head_h
    y_brow = chin_y + 0.585 * head_h
    y_fore = chin_y + 0.675 * head_h
    # Keep hairline root tint recessed 1.8 cm behind visible forehead/temple edge so feathered
    # alpha hair wisps blend organically over living warm skin (ZERO dark painted helmet edge!)
    y_hair = chin_y + 0.825 * head_h

    def g2(dx: float, dy: float, sx: float, sy: float) -> float:
        return math.exp(-0.5 * ((dx / sx) ** 2 + (dy / sy) ** 2))

    for idx, v in enumerate(mesh.vertices):
        p = b2e(v.co)
        if p.y < neck_e.y - 0.08:
            col_attr.data[idx].color = (0.10, 0.16, 0.0, 0.08)
            continue

        ax = abs(p.x)
        in_front = max(0.0, min(1.0, (p.z - 0.015) / 0.055))

        # R: T-zone, lips, lower-lid tear rim (`roughness ~0.42`)
        t_fore = g2(ax, p.y - y_fore, 0.034, 0.028) * in_front * 0.75
        t_nose = g2(ax, p.y - (y_nose + 0.012), 0.015, 0.032) * in_front * 0.92
        t_lips = g2(ax, p.y - y_lips, 0.026, 0.012) * in_front * 0.95
        t_chin = g2(ax, p.y - (chin_y + 0.030), 0.020, 0.015) * in_front * 0.50
        t_tear = g2(ax - 0.031, p.y - (y_eye - 0.008), 0.015, 0.007) * in_front * 0.80
        r_tzone = max(t_fore, t_nose, t_lips, t_chin, t_tear)

        # G: Delicate healthy midface warmth & natural rose-terracotta lips (strictly exclude eye sockets!)
        eye_excl = 1.0 - 0.95 * g2(ax - 0.031, p.y - y_eye, 0.020, 0.016)
        v_cheek = g2(ax - 0.046, p.y - (y_nose - 0.004), 0.026, 0.020) * in_front * 0.55 * eye_excl
        v_nose = g2(ax, p.y - y_nose, 0.015, 0.014) * in_front * 0.38
        v_lips = g2(ax, p.y - y_lips, 0.026, 0.011) * in_front * 1.00
        v_ear = g2(ax - 0.072, p.y - (y_eye - 0.015), 0.016, 0.028) * (1.0 - in_front * 0.6) * 0.50
        g_vasc = max(v_cheek, v_nose, v_lips, v_ear)

        # B: Recessed espresso-charcoal scalp under-cap strictly BEHIND the feathered hairline
        hairline_y = y_hair - 0.018 * max(0.0, (ax - 0.040) / 0.035)
        is_back = max(0.0, min(1.0, (-0.004 - p.z) / 0.040))
        is_top = max(0.0, min(1.0, (p.y - hairline_y) / 0.028))
        is_back_nape = is_back * max(0.0, min(1.0, (p.y - (chin_y + 0.022)) / 0.042))
        is_temple_hair = (
            max(0.0, min(1.0, (ax - 0.058) / 0.018))
            * max(0.0, min(1.0, (0.022 - p.z) / 0.028))
            * max(0.0, min(1.0, (p.y - y_eye) / 0.042))
        )
        ear_keep = g2(ax - 0.075, p.y - (y_eye - 0.015), 0.016, 0.036)
        b_scalp = max(0.0, min(1.0, max(is_top, is_back_nape, is_temple_hair) * (1.0 - ear_keep * 0.98)))

        # A: Higher roughness along brow ridge & scalp hairline roots
        a_brow = g2(ax - 0.031, p.y - y_brow, 0.024, 0.010) * in_front * 0.88
        a_hirough = max(a_brow, b_scalp * 0.90)

        col_attr.data[idx].color = (
            max(0.0, min(1.0, r_tzone)),
            max(0.0, min(1.0, g_vasc)),
            max(0.0, min(1.0, b_scalp)),
            max(0.0, min(1.0, a_hirough)),
        )


def build_dermal_shader_for_bake(skin_tex_path: Path) -> bpy.types.Material:
    """Builds a living East Asian three-zone vascular dermal shader reading `DermalZones`
    + CC0 `young_asian_female` 2048px base skin + fine dermal pores & Cycles ray-traced AO."""
    mat = bpy.data.materials.new("MeiLin_DermalBakeMat")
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

    # Warm healthy East Asian golden-peach living dermis (ZERO chalk-pale mannequin skin!)
    hsv = nt.nodes.new("ShaderNodeHueSaturation")
    hsv.inputs["Hue"].default_value = 0.496
    hsv.inputs["Saturation"].default_value = 1.24
    hsv.inputs["Value"].default_value = 0.84
    nt.links.new(tex_skin.outputs["Color"], hsv.inputs["Color"])

    # Warm living dermal undertone multiplier (golden-peach warmth across face, neck & hands)
    warm_mul = nt.nodes.new("ShaderNodeMix")
    warm_mul.data_type = "RGBA"
    warm_mul.blend_type = "MULTIPLY"
    warm_mul.inputs["Factor"].default_value = 0.55
    nt.links.new(hsv.outputs["Color"], warm_mul.inputs["A"])
    warm_mul.inputs["B"].default_value = (*srgb_to_lin((1.00, 0.88, 0.77)), 1.0)

    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "DermalZones"
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(attr.outputs["Color"], sep.inputs["Color"])

    # Subtle living rosy-terracotta warmth on cheeks/lips/ears (zero redness around eyes!)
    vasc_mix = nt.nodes.new("ShaderNodeMix")
    vasc_mix.data_type = "RGBA"
    vasc_mix.blend_type = "MULTIPLY"
    vasc_fac = nt.nodes.new("ShaderNodeMath")
    vasc_fac.operation = "MULTIPLY"
    vasc_fac.inputs[1].default_value = 0.24
    nt.links.new(sep.outputs["Green"], vasc_fac.inputs[0])
    nt.links.new(vasc_fac.outputs[0], vasc_mix.inputs["Factor"])
    nt.links.new(warm_mul.outputs["Result"], vasc_mix.inputs["A"])
    vasc_mix.inputs["B"].default_value = (*srgb_to_lin((0.95, 0.72, 0.66)), 1.0)

    # Seamless deep espresso-charcoal scalp under-cap beneath hair cards!
    scalp_mix = nt.nodes.new("ShaderNodeMix")
    scalp_mix.data_type = "RGBA"
    scalp_fac = nt.nodes.new("ShaderNodeMath")
    scalp_fac.operation = "MULTIPLY"
    scalp_fac.inputs[1].default_value = 0.94
    nt.links.new(sep.outputs["Blue"], scalp_fac.inputs[0])
    nt.links.new(scalp_fac.outputs[0], scalp_mix.inputs["Factor"])
    nt.links.new(vasc_mix.outputs["Result"], scalp_mix.inputs["A"])
    scalp_mix.inputs["B"].default_value = (*srgb_to_lin((0.060, 0.052, 0.048)), 1.0)

    # Warm living dermal crease AO (tinted warm peach-umber in nostrils/ear concha/under-chin!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = 0.060

    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    ao_crev_fac = nt.nodes.new("ShaderNodeMath")
    ao_crev_fac.operation = "MULTIPLY"
    ao_crev_fac.use_clamp = True
    ao_crev_fac.inputs[1].default_value = 0.28
    nt.links.new(inv_ao.outputs[0], ao_crev_fac.inputs[0])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.38, 0.23, 0.18)), 1.0)
    nt.links.new(ao_crev_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(scalp_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Per-zone dermal roughness: T-zone/lips = 0.42, cheeks/neck/hands = 0.56-0.63, brow/scalp = 0.76
    tc = nt.nodes.new("ShaderNodeTexCoord")
    n_pore = nt.nodes.new("ShaderNodeTexNoise")
    n_pore.inputs["Scale"].default_value = 320.0
    n_pore.inputs["Detail"].default_value = 6.0
    n_pore.inputs["Roughness"].default_value = 0.60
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
    bmp.inputs["Strength"].default_value = 0.08
    bmp.inputs["Distance"].default_value = 0.0006
    nt.links.new(n_pore.outputs["Fac"], bmp.inputs["Height"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def bake_uncut_skin_preserving_native_uv(
    human_obj: bpy.types.Object,
    res: int = 1024,
) -> bpy.types.Object:
    """Bakes Albedo, ORM (Ray-Traced AO + Zonal Dermal Roughness + 0 Metallic), and Tangent Normal
    directly onto MPFB2's UNCUT native `UVMap` (`0` inverted UVs, ZERO QEM decimation on face!)."""
    t0 = time.time()
    apply_all_modifiers(human_obj)
    for p in human_obj.data.polygons:
        p.use_smooth = True

    bm = bmesh.new()
    bm.from_mesh(human_obj.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    uv = bm.loops.layers.uv.active
    assert uv is not None, "MPFB2 human missing native UVMap"
    neg = 0
    for f in bm.faces:
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
            neg += 1
    assert neg == 0, f"Uncut human skin has {neg} negative UV tris!"
    bm.to_mesh(human_obj.data)
    bm.free()
    human_obj.data.update()

    def mk_img(nm: str, non_col: bool) -> bpy.types.Image:
        im = bpy.data.images.new(nm, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_col else "sRGB"
        return im

    img_alb = mk_img("MeiLin_Skin_Albedo", False)
    img_orm = mk_img("MeiLin_Skin_ORM", True)
    img_nrm = mk_img("MeiLin_Skin_Normal", True)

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

    bpy.ops.object.select_all(action="DESELECT")
    human_obj.select_set(True)
    bpy.context.view_layer.objects.active = human_obj
    bpy.context.scene.render.bake.margin = 16

    bpy.context.scene.cycles.samples = 4
    prep_target(img_alb, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")
    px = np.empty(res * res * 4, dtype=np.float32)
    img_alb.pixels.foreach_get(px)
    px = px.reshape((-1, 4))
    px[:, :3] = np.clip(px[:, :3], 0.0, 0.78)
    px[:, 3] = 1.0
    img_alb.pixels.foreach_set(px.ravel())
    img_alb.update()

    bpy.context.scene.cycles.samples = 14
    prep_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")
    orm_px = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm_px)
    orm_px = orm_px.reshape((-1, 4))
    orm_px[:, 0] = np.clip(0.50 + 0.50 * orm_px[:, 0], 0.50, 1.0)
    orm_px[:, 1] = np.clip(orm_px[:, 1], 0.38, 0.84)
    orm_px[:, 2] = 0.0
    orm_px[:, 3] = 1.0
    img_orm.pixels.foreach_set(orm_px.ravel())
    img_orm.update()

    bpy.context.scene.cycles.samples = 4
    prep_target(img_nrm, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for im in (img_alb, img_orm, img_nrm):
        im.pack()

    # Remove unused `DermalZones` color attr so glTF export emits zero unused-attribute warnings
    if "DermalZones" in human_obj.data.color_attributes:
        human_obj.data.color_attributes.remove(human_obj.data.color_attributes["DermalZones"])

    bmat = bpy.data.materials.new("MeiLin_Skin_BakedPBR")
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
    print(f"    [BAKED] MeiLin_Skin_Uncut: {len(human_obj.data.polygons)} tris @ {res}px in {time.time() - t0:.1f}s")
    return human_obj


# ---------------------------------------------------------------------------
# 4. Living Dual-Layer Eyes, 3D Alpha-Cutout Brows/Lashes & Pulled-Back Hair
# ---------------------------------------------------------------------------

def build_living_east_asian_eyes(
    eyes_obj: bpy.types.Object,
    tmp_dir: Path,
    tex_size: int = 512,
) -> bpy.types.Object:
    """Rebuilds clean, positive-UV spherical eye globes directly from MPFB2 `high-poly` eyeball
    positions (`~24 mm` globes recessed cleanly behind the brow & upper eyelids), removes any
    inner concave duplicate faces, and applies a photoreal East Asian eye map:
      - Warm ivory-grey sclera (never `#FFFFFF`), subtle warm peripheral tint
      - Deep dark chestnut-espresso fibrous iris + dark limbal ring (`13%` outer band)
      - Baked natural upper-eyelid ambient shadow band across top 28% of sclera & iris
      - Physical wet cornea gloss (`roughness = 0.08`, `metallic = 0.0`, ZERO painted white dots!)"""
    # Measure exact MPFB2 left & right eyeball centers & radii from evaluated `high-poly` mesh
    verts = [v.co.copy() for v in eyes_obj.data.vertices]
    l_vs = [p for p in verts if p.x > 0.0]
    r_vs = [p for p in verts if p.x <= 0.0]
    assert l_vs and r_vs, "MPFB2 high-poly eyes missing left/right globes"
    # Recess eyeballs +2.6 mm deeper into orbital sockets (+Y in MPFB2 space) so brow ridge & upper
    # eyelid genuinely overhang and shadow the top 25% of the iris (ZERO bug-eyed mannequin stare!)
    c_l = sum(l_vs, Vector((0.0, 0.0, 0.0))) / float(len(l_vs)) + Vector((0.0, 0.0026, 0.0))
    c_r = sum(r_vs, Vector((0.0, 0.0, 0.0))) / float(len(r_vs)) + Vector((0.0, 0.0026, 0.0))
    rad_l = max((p - (c_l - Vector((0.0, 0.0026, 0.0)))).length for p in l_vs)
    rad_r = max((p - (c_r - Vector((0.0, 0.0026, 0.0)))).length for p in r_vs)
    rad = max(0.0110, min(0.0124, 0.5 * (rad_l + rad_r) * 0.96))

    # Build two pristine outward-normal front-hemisphere+eyeball globes (zero inner concave shell,
    # zero rear-pole seam inversions, 100% positive front-projected spherical UVs!)
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new("UVMap")
    n_rings = 10
    n_segs = 20
    max_theta = math.radians(125.0)  # covers entire visible front + recessed margin (zero hidden rear pole!)
    for center in (c_l, c_r):
        # Center pupil vertex (`theta = 0`, pointing straight along MPFB2 forward `-Y`)
        v_pole = bm.verts.new(center + Vector((0.0, -rad, 0.0)))
        rings = []
        for ri in range(1, n_rings + 1):
            th = max_theta * (ri / float(n_rings))
            st, ct = math.sin(th), math.cos(th)
            ring = []
            for si in range(n_segs):
                phi = math.tau * (si / float(n_segs))
                # Right-handed frame around outward normal `-Y`: (+X) x (+Z) = -Y!
                dx = math.cos(phi) * st
                dz = math.sin(phi) * st
                dy = -ct
                ring.append(bm.verts.new(center + Vector((dx * rad, dy * rad, dz * rad))))
            rings.append(ring)

        # Pupil fan triangles (strictly outward normal `-Y` AND strictly positive UV area!)
        r0 = rings[0]
        for si in range(n_segs):
            v1 = r0[si]
            v2 = r0[(si + 1) % n_segs]
            bm.faces.new((v_pole, v1, v2))
        # Concentric rings (strictly outward normal `-Y` AND strictly positive UV area!)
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

    # Assign exact front-projected polar UVs centered at `(0.5, 0.5)`: (+X, +Z) -> (+U, +V) => area > 0!
    for f in bm.faces:
        fc = f.calc_center_median()
        center = c_l if fc.x > 0.0 else c_r
        for lp in f.loops:
            d = (lp.vert.co - center).normalized()
            fwd = max(-1.0, min(1.0, -d.y))
            ang = math.acos(fwd)
            u_dir = d.x
            v_dir = d.z
            r_xy = math.hypot(u_dir, v_dir)
            r_uv = (ang / max_theta) * 0.46
            if r_xy > 1e-6:
                u = 0.5 + (u_dir / r_xy) * r_uv
                v = 0.5 + (v_dir / r_xy) * r_uv
            else:
                u, v = 0.5, 0.5
            lp[uv].uv = (max(0.01, min(0.99, u)), max(0.01, min(0.99, v)))

    neg_e = 0
    for f in bm.faces:
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
            neg_e += 1
    assert neg_e == 0, f"Eyes have {neg_e} negative UV tris!"

    new_mesh = bpy.data.meshes.new("MeiLin_EyesMesh")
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
    assert len(eyes_obj.data.polygons) >= 400, f"Unexpected eye tri count: {len(eyes_obj.data.polygons)}"

    # Synthesize photoreal 512x512 East Asian Eye Albedo + ORM
    S = tex_size
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    u = (xx + 0.5) / S
    v = 1.0 - (yy + 0.5) / S
    du = u - 0.5
    dv = v - 0.5
    r = np.sqrt(du * du + dv * dv)
    ang = np.arctan2(dv, du)

    # Natural East Asian iris proportions (`~11.6 mm` on `24 mm` globe -> `r_uv = 0.100`, crisp pupil `0.032`)
    r_pupil = 0.032
    r_iris = 0.100
    r_limbal = 0.086

    # Soft warm ivory-grey living sclera (NEVER #FFFFFF!) with subtle warm medial/lateral gradient
    sclera_r = 0.64 + 0.05 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_g = 0.60 - 0.04 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_b = 0.56 - 0.06 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    rgb = np.stack([sclera_r, sclera_g, sclera_b], axis=-1)

    # Deep rich dark espresso-chestnut East Asian iris with delicate fibrous radial depth
    rng = np.random.default_rng(20251)
    fibers = (
        0.50
        + 0.25 * np.sin(ang * 40.0 + 1.3 * np.sin(r * 115.0))
        + 0.16 * np.cos(ang * 73.0 - 0.8 * np.cos(r * 85.0))
        + 0.09 * rng.standard_normal((S, S)).astype(np.float32) * 0.25
    )
    fibers = np.clip(fibers, 0.0, 1.0)
    iris_t = np.clip((r - r_pupil) / max(r_iris - r_pupil, 1e-4), 0.0, 1.0)
    iris_col = np.stack([
        0.105 + 0.115 * fibers * (1.0 - 0.48 * iris_t),
        0.062 + 0.066 * fibers * (1.0 - 0.48 * iris_t),
        0.040 + 0.038 * fibers * (1.0 - 0.44 * iris_t),
    ], axis=-1)

    # Crisp dark limbal ring along outer 14% of iris
    limbal = np.clip((r - r_limbal) / max(r_iris - r_limbal, 1e-4), 0.0, 1.0)
    iris_col *= (1.0 - 0.62 * limbal * limbal)[:, :, None]

    iris_mask = np.clip((r_iris + 0.005 - r) / 0.010, 0.0, 1.0)
    pupil_mask = np.clip((r_pupil + 0.004 - r) / 0.008, 0.0, 1.0)
    rgb = rgb * (1.0 - iris_mask[:, :, None]) + iris_col * iris_mask[:, :, None]
    rgb = rgb * (1.0 - pupil_mask[:, :, None]) + np.array([0.018, 0.016, 0.018], dtype=np.float32) * pupil_mask[:, :, None]

    # Baked natural upper-eyelid ambient shadow band across top ~35% of visible sclera & iris!
    lid_sh = np.clip((dv + 0.006) / 0.068, 0.0, 1.0)
    lid_sh = lid_sh * lid_sh * (3.0 - 2.0 * lid_sh)
    lwr_sh = np.clip((-dv - 0.062) / 0.048, 0.0, 1.0) * 0.28
    shadow_mul = np.clip(1.0 - lid_sh * 0.56 - lwr_sh, 0.38, 1.0)
    rgb *= shadow_mul[:, :, None]

    alb_u8 = np.concatenate([
        np.clip(np.rint(rgb * 255.0), 0.0, 196.0).astype(np.uint8),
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

    im_alb = save_np_png_and_load("MeiLin_Eyes_Albedo", alb_u8, tmp_dir, non_color=False)
    im_orm = save_np_png_and_load("MeiLin_Eyes_ORM", orm_u8, tmp_dir, non_color=True)
    im_nrm = save_np_png_and_load("MeiLin_Eyes_Normal", eye_nrm_u8, tmp_dir, non_color=True)

    mat = bpy.data.materials.new("MeiLin_Eyes_PBR")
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
    eyes_obj.name = "MeiLin_Eyes"
    return eyes_obj


def build_alpha_mask_material(
    name: str,
    rgba_u8: np.ndarray,
    orm_u8: np.ndarray,
    tmp_dir: Path,
    alpha_cutoff: float = 0.42,
    double_sided: bool = True,
    nrm_u8: np.ndarray | None = None,
) -> bpy.types.Material:
    """Creates a clean glTF 2.0 `alphaMode: MASK` PBR material with `occlusionTexture` and optional
    fine directional hair-strand tangent-space normal map."""
    im_alb = save_np_png_and_load(f"{name}_Albedo", rgba_u8, tmp_dir, non_color=False)
    im_orm = save_np_png_and_load(f"{name}_ORM", orm_u8, tmp_dir, non_color=True)

    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.use_backface_culling = not double_sided
    mat.blend_method = "CLIP"
    mat.alpha_threshold = float(alpha_cutoff)
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    ta = nt.nodes.new("ShaderNodeTexImage")
    ta.image = im_alb
    to = nt.nodes.new("ShaderNodeTexImage")
    to.image = im_orm
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(to.outputs["Color"], sep.inputs["Color"])
    nt.links.new(ta.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(ta.outputs["Alpha"], bsdf.inputs["Alpha"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    if nrm_u8 is not None:
        im_nrm = save_np_png_and_load(f"{name}_Normal", nrm_u8, tmp_dir, non_color=True)
        tn = nt.nodes.new("ShaderNodeTexImage")
        tn.image = im_nrm
        nmap = nt.nodes.new("ShaderNodeNormalMap")
        nmap.inputs["Strength"].default_value = 0.85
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

    return mat


def process_officer_hair_bun(
    hair_obj: bpy.types.Object,
    head_e: Vector,
    tmp_dir: Path,
) -> bpy.types.Object:
    """Upgrades CC0 `rehmanpolanski_hair_bun_brown` into Officer Mei-Lin Korr's sleek pulled-back
    regulation East Asian dark jet-espresso chignon bun:
      - Softly sculpts the protruding back torus closer into a refined gathered officer chignon
        housed naturally at the back occiput (eliminates raw donut-hole protrusion!)
      - Re-tones brown strands to deep matte-satin jet-espresso with warm dark-umber flow
      - Re-colors the red bun tie into matte TSF slate-navy
      - Raises roughness to `0.68-0.78` (natural brushed hair -- ZERO blue vinyl sheen!)
      - Packs dual-flipped `1024x1024` alpha-cutout (`MASK`) atlas -> `0.0%` inverted UVs."""
    # Sculpt the protruding back torus closer into a refined gathered officer chignon bun
    # tucked naturally against the occiput (eliminates protruding wheel/donut silhouette!)
    bm_s = bmesh.new()
    bm_s.from_mesh(hair_obj.data)
    bun_vs = [v for v in bm_s.verts if b2e(v.co).z < -0.090]
    if bun_vs:
        bun_pts = [b2e(v.co) for v in bun_vs]
        bc_y = sum(p.y for p in bun_pts) / len(bun_pts)
        z_anchor = -0.090
        for v in bun_vs:
            pe = b2e(v.co)
            depth = z_anchor - pe.z  # > 0 behind occiput
            t = max(0.0, min(1.0, depth / 0.050))
            r_xy = math.hypot(pe.x, pe.y - bc_y)
            # Compress protrusion depth 32%, tuck forward toward skull & fill outer center dimple smoothly
            pinch_fill = 0.020 * math.exp(-((r_xy / 0.024) ** 2)) * t
            new_z = z_anchor - depth * 0.68 + 0.008 * t - pinch_fill
            new_y = bc_y + (pe.y - bc_y) * (1.0 - 0.10 * t) - 0.012 * t
            new_x = pe.x * (1.0 - 0.12 * t)
            v.co = e2b(new_x, new_y, new_z)
    bm_s.to_mesh(hair_obj.data)
    bm_s.free()
    hair_obj.data.update()

    src_path = mpfb_asset_dir("hair", "rehmanpolanski_hair_bun_brown") / "Hair_bun_brown.png"
    src = load_image_topdown_rgba(src_path)
    sh, sw, _ = src.shape
    r, g, b, a = src[:, :, 0], src[:, :, 1], src[:, :, 2], src[:, :, 3]
    # Strictly restrict tie mask to the lower-right red tie UV island (`row > 62%`, `col > 65%`)
    # so warm chestnut highlights on crown strands are NEVER misclassified as the tie!
    yy_h, xx_h = np.mgrid[0:sh, 0:sw]
    in_tie_uv = (yy_h > int(sh * 0.62)) & (xx_h > int(sw * 0.65))
    is_red_tie = (in_tie_uv & (r > 0.25) & ((r - g) > 0.12) & ((r - b) > 0.12)).astype(np.float32)

    # Rich natural jet-espresso East Asian hair with crisp warm dark-umber strand flow!
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    strand_hi = np.clip((lum - 0.10) / 0.48, 0.0, 1.0)
    hair_rgb = np.stack([
        0.048 + 0.115 * strand_hi,
        0.040 + 0.092 * strand_hi,
        0.036 + 0.080 * strand_hi,
    ], axis=-1)

    tie_rgb = np.stack([
        0.13 + 0.08 * strand_hi,
        0.18 + 0.09 * strand_hi,
        0.26 + 0.10 * strand_hi,
    ], axis=-1)
    recolored = hair_rgb * (1.0 - is_red_tie[:, :, None]) + tie_rgb * is_red_tie[:, :, None]

    # Thicken semi-transparent bun strand alpha cleanly for `alphaMode: MASK` (`alphaCutoff = 0.45`)
    # while keeping delicate feathered wisps at the forehead/nape hairline!
    alpha_adj = np.clip((a ** 0.54) * 1.22, 0.0, 1.0)
    out_rgba = np.concatenate([recolored, alpha_adj[:, :, None]], axis=-1)

    atlas = pack_dual_flipped_atlas_and_fix_uvs(hair_obj, out_rgba, out_size=1024)

    # Tuck a compact opaque jet-espresso inner chignon core strictly inside the back bun cavity
    # (UV-mapped onto a guaranteed `alpha = 1.0` dark-strand patch!) so layered rear bun hair cards
    # NEVER show dark radial transparency-spoke holes from any rear/3/4 camera angle!
    if bun_vs:
        top_a = atlas[:512, :, 3]
        solid_ys, solid_xs = np.where(top_a > 0.96)
        if len(solid_ys) > 0:
            su = float(np.median(solid_xs)) / 1024.0
            sv = 1.0 - float(np.median(solid_ys)) / 1024.0
        else:
            su, sv = 0.25, 0.85
        su = max(0.06, min(0.94, su))
        sv = max(0.56, min(0.94, sv))
        bm_core = bmesh.new()
        bm_core.from_mesh(hair_obj.data)
        uv_hc = bm_core.loops.layers.uv.active
        # Measure sculpted bun center & size
        sc_bun_pts = [b2e(v.co) for v in bm_core.verts if b2e(v.co).z < -0.092]
        if sc_bun_pts:
            cx_b = sum(p.x for p in sc_bun_pts) / len(sc_bun_pts)
            cy_b = sum(p.y for p in sc_bun_pts) / len(sc_bun_pts)
            cz_b = sum(p.z for p in sc_bun_pts) / len(sc_bun_pts) + 0.004
            ret = bmesh.ops.create_uvsphere(bm_core, u_segments=12, v_segments=8, radius=1.0)
            core_vs = ret["verts"]
            for cv in core_vs:
                pe_c = Vector((cx_b + cv.co.x * 0.036, cy_b + cv.co.y * 0.036, cz_b + cv.co.z * 0.018))
                cv.co = e2b(pe_c.x, pe_c.y, pe_c.z)
            core_fs = list({f for cv in core_vs for f in cv.link_faces})
            bmesh.ops.triangulate(bm_core, faces=core_fs)
            core_fs = list({f for cv in core_vs for f in cv.link_faces})
            for f in core_fs:
                f.smooth = True
                # Strictly outward normals from bun core center
                fc = b2e(f.calc_center_median())
                if b2e(f.normal).dot(fc - Vector((cx_b, cy_b, cz_b))) < 0.0:
                    f.normal_flip()
                if uv_hc is not None and len(f.loops) == 3:
                    # Strictly positive-area micro triangle inside the guaranteed alpha=1.0 hair patch!
                    f.loops[0][uv_hc].uv = (su - 0.012, sv - 0.012)
                    f.loops[1][uv_hc].uv = (su + 0.012, sv - 0.012)
                    f.loops[2][uv_hc].uv = (su,         sv + 0.014)
            bm_core.to_mesh(hair_obj.data)
            bm_core.free()
            hair_obj.data.update()
            # Ensure newly added bun-core vertices are bound 100% to `head`
            vg_hd = hair_obj.vertex_groups.get("head") or hair_obj.vertex_groups.new(name="head")
            for v in hair_obj.data.vertices:
                if len(v.groups) == 0:
                    vg_hd.add([v.index], 1.0, "REPLACE")

    alb_u8 = np.clip(np.rint(atlas * 255.0), 0.0, 255.0).astype(np.uint8)

    # Natural brushed hair roughness (`0.65..0.78` -- silky matte-satin, zero plastic circular sheen!)
    lum_a = 0.299 * atlas[:, :, 0] + 0.587 * atlas[:, :, 1] + 0.114 * atlas[:, :, 2]
    ao_h = np.clip(0.58 + 0.38 * (lum_a / 0.16), 0.58, 0.96)
    rough_h = np.clip(0.78 - 0.13 * (lum_a / 0.16), 0.65, 0.78)
    orm_u8 = np.stack([
        np.clip(np.rint(ao_h * 255.0), 140, 248).astype(np.uint8),
        np.clip(np.rint(rough_h * 255.0), 166, 200).astype(np.uint8),
        np.zeros((1024, 1024), dtype=np.uint8),
        np.full((1024, 1024), 255, dtype=np.uint8),
    ], axis=-1)

    # Synthesize crisp fine hair-strand tangent-space normal map from strand luminance heightfield!
    gx_h = (np.roll(lum_a, -1, axis=1) - np.roll(lum_a, 1, axis=1)) * 12.0
    gy_h = (np.roll(lum_a, -1, axis=0) - np.roll(lum_a, 1, axis=0)) * 12.0
    nx_h, ny_h, nz_h = -gx_h, gy_h, np.ones_like(lum_a)
    inv_h = 1.0 / np.sqrt(nx_h * nx_h + ny_h * ny_h + nz_h * nz_h + 1e-8)
    nrm_h_u8 = np.stack([
        np.clip(np.rint((nx_h * inv_h * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((ny_h * inv_h * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8),
        np.clip(np.rint((nz_h * inv_h * 0.5 + 0.5) * 255.0), 128, 255).astype(np.uint8),
        np.full((1024, 1024), 255, dtype=np.uint8),
    ], axis=-1)

    mat = build_alpha_mask_material(
        "MeiLin_HairBun_MASK", alb_u8, orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=nrm_h_u8,
    )
    hair_obj.data.materials.clear()
    hair_obj.data.materials.append(mat)
    hair_obj.name = "MeiLin_HairBun"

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
            blended = (orig_n * 0.70 + rad_n * 0.30).normalized()
            custom_nrms.append(blended)
    hair_obj.data.normals_split_custom_set(custom_nrms)
    hair_obj.data.update()
    return hair_obj


def process_brows_and_lashes(
    brow_obj: bpy.types.Object,
    lash_obj: bpy.types.Object,
    tmp_dir: Path,
) -> tuple[bpy.types.Object, bpy.types.Object]:
    """Prepares crisp 3D alpha-cutout (`MASK`) East Asian dark-espresso eyebrows & upper/lower
    eyelashes with `0.0%` inverted UVs and zero barcode flatness."""
    brow_src_p = mpfb_asset_dir("eyebrows", "eyebrow002") / "eyebrow002.png"
    b_src = resize_bilinear(load_image_topdown_rgba(brow_src_p), 512, 512)
    b_rgb = np.stack([
        np.full((512, 512), 0.062, dtype=np.float32),
        np.full((512, 512), 0.050, dtype=np.float32),
        np.full((512, 512), 0.044, dtype=np.float32),
    ], axis=-1)
    # Preserve full feathered individual brow hairs cleanly at exact `alphaCutoff = 0.45`!
    b_alpha = np.clip((b_src[:, :, 3:4] ** 0.40) * 1.62, 0.0, 1.0)
    b_rgba = np.concatenate([b_rgb, b_alpha], axis=-1)
    b_alb_u8 = np.clip(np.rint(b_rgba * 255.0), 0.0, 255.0).astype(np.uint8)
    by_g, bx_g = np.mgrid[0:512, 0:512].astype(np.float32) / 512.0
    b_wave = 0.5 + 0.5 * np.sin((bx_g * 26.0 + by_g * 9.0) * math.tau)
    b_a2 = b_alpha[:, :, 0]
    b_ao = np.clip(0.72 + 0.20 * b_a2 + 0.06 * b_wave, 0.66, 0.96)
    b_rough = np.clip(0.84 - 0.10 * b_a2 - 0.06 * b_wave, 0.66, 0.86)
    b_orm_u8 = np.stack([
        np.clip(np.rint(b_ao * 255.0), 164, 246).astype(np.uint8),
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
    bm_b = bmesh.new()
    bm_b.from_mesh(brow_obj.data)
    bmesh.ops.triangulate(bm_b, faces=bm_b.faces)
    bm_b.to_mesh(brow_obj.data)
    bm_b.free()
    brow_obj.data.update()
    for p in brow_obj.data.polygons:
        p.use_smooth = True
    brow_mat = build_alpha_mask_material(
        "MeiLin_Eyebrows_MASK", b_alb_u8, b_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=b_nrm_u8,
    )
    brow_obj.data.materials.clear()
    brow_obj.data.materials.append(brow_mat)
    brow_obj.name = "MeiLin_Eyebrows"

    lash_src_p = mpfb_asset_dir("eyelashes", "eyelashes02") / "eyelashes02.png"
    l_src = load_image_topdown_rgba(lash_src_p)
    l_rgb = np.stack([
        np.full(l_src.shape[:2], 0.042, dtype=np.float32),
        np.full(l_src.shape[:2], 0.036, dtype=np.float32),
        np.full(l_src.shape[:2], 0.034, dtype=np.float32),
    ], axis=-1)
    l_rgba = np.concatenate([l_rgb, np.clip((l_src[:, :, 3:4] ** 0.50) * 1.48, 0.0, 1.0)], axis=-1)
    l_atlas = pack_dual_flipped_atlas_and_fix_uvs(lash_obj, l_rgba, out_size=512)
    l_alb_u8 = np.clip(np.rint(l_atlas * 255.0), 0.0, 255.0).astype(np.uint8)
    l_wave = 0.5 + 0.5 * np.sin((bx_g * 32.0 + by_g * 6.0) * math.tau)
    l_a2 = l_atlas[:, :, 3]
    l_ao = np.clip(0.64 + 0.20 * l_a2 + 0.06 * l_wave, 0.58, 0.92)
    l_rough = np.clip(0.75 - 0.10 * l_a2 - 0.06 * l_wave, 0.57, 0.77)
    l_orm_u8 = np.stack([
        np.clip(np.rint(l_ao * 255.0), 146, 236).astype(np.uint8),
        np.clip(np.rint(l_rough * 255.0), 144, 198).astype(np.uint8),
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
        "MeiLin_Eyelashes_MASK", l_alb_u8, l_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=l_nrm_u8,
    )
    lash_obj.data.materials.clear()
    lash_obj.data.materials.append(lash_mat)
    lash_obj.name = "MeiLin_Eyelashes"

    return brow_obj, lash_obj


# ---------------------------------------------------------------------------
# 5. Surface-Conforming TSF Service Dress Uniform, Polar Belt & Orbital Comlink
# ---------------------------------------------------------------------------

def surf_front_z(verts_e: list[Vector], x: float, y: float, fallback: float, win_x: float = 0.032, win_y: float = 0.030) -> float:
    """Samples exact outer front `+Z` chest/torso surface directly on the posed uniform mesh."""
    zs = [p.z for p in verts_e if abs(p.x - x) < win_x and abs(p.y - y) < win_y and p.z > -0.02]
    return max(zs) if zs else fallback


def surf_top_y(verts_e: list[Vector], x: float, z: float, fallback: float, win_x: float = 0.025, win_z: float = 0.028) -> float:
    """Samples exact top `+Y` shoulder crest directly on the posed uniform mesh."""
    ys = [p.y for p in verts_e if abs(p.x - x) < win_x and abs(p.z - z) < win_z and p.y > fallback - 0.12]
    return max(ys) if ys else fallback


def make_polar_contoured_band(
    objs: list[bpy.types.Object],
    name: str,
    surf_verts_e: list[Vector],
    y_bot: float,
    y_top: float,
    radial_offset: float,
    thickness: float,
    mat: bpy.types.Material,
    segs: int = 36,
    a_start: float = 0.0,
    a_end: float = math.tau,
    max_r: float = 0.24,
) -> tuple[bpy.types.Object, list[tuple[float, float, float]]]:
    """Builds a watertight curved belt or standing collar band whose inner contour conforms
    millimeter-for-millimeter to the actual polar radius `r(angle)` of the posed body/suit!"""
    y_mid = 0.5 * (y_bot + y_top)
    y_band = max(0.028, (y_top - y_bot) * 0.75)
    ring_vs = [p for p in surf_verts_e if abs(p.y - y_mid) < y_band and math.hypot(p.x, p.z) < max_r]
    cx = sum(p.x for p in ring_vs) / len(ring_vs) if ring_vs else 0.0
    cz = sum(p.z for p in ring_vs) / len(ring_vs) if ring_vs else 0.0

    is_closed = abs((a_end - a_start) - math.tau) < 1e-3
    n_u = segs if is_closed else segs + 1
    radii = []
    angles = []
    for i in range(n_u):
        a = a_start + (a_end - a_start) * (i / float(segs))
        angles.append(a)
        ca, sa = math.cos(a), math.sin(a)
        # Find max radius within a +/-14 deg wedge around angle `a`
        r_best = 0.055
        for p in ring_vs:
            dx, dz = p.x - cx, p.z - cz
            r_p = math.hypot(dx, dz)
            if r_p < 1e-4:
                continue
            dot = (dx * ca + dz * sa) / r_p
            if dot > 0.965 and r_p > r_best:
                r_best = r_p
        radii.append(r_best + radial_offset)

    # Smooth 3-tap wrap filter so belt/collar curves organically with zero spikes!
    sm_r = []
    for i in range(n_u):
        if is_closed:
            r_prev, r_cur, r_next = radii[(i - 1) % n_u], radii[i], radii[(i + 1) % n_u]
        else:
            r_prev = radii[max(0, i - 1)]
            r_cur = radii[i]
            r_next = radii[min(n_u - 1, i + 1)]
        sm_r.append(0.25 * r_prev + 0.50 * r_cur + 0.25 * r_next)

    bm = bmesh.new()
    out_bot, out_top, in_bot, in_top = [], [], [], []
    contour_mid = []
    for a, r_in in zip(angles, sm_r):
        ca, sa = math.cos(a), math.sin(a)
        r_out = r_in + thickness
        out_bot.append(bm.verts.new(e2b(cx + ca * r_out, y_bot, cz + sa * r_out)))
        out_top.append(bm.verts.new(e2b(cx + ca * r_out, y_top, cz + sa * r_out)))
        in_bot.append(bm.verts.new(e2b(cx + ca * r_in, y_bot, cz + sa * r_in)))
        in_top.append(bm.verts.new(e2b(cx + ca * r_in, y_top, cz + sa * r_in)))
        contour_mid.append((cx + ca * (r_out + 0.002), y_mid, cz + sa * (r_out + 0.002)))

    n_quads = segs
    for i in range(n_quads):
        jn = (i + 1) % n_u if is_closed else i + 1
        # Outer wall, inner wall, top rim, bottom rim (strictly watertight!)
        bm.faces.new((out_bot[i], out_bot[jn], out_top[jn], out_top[i]))
        bm.faces.new((in_bot[i], in_top[i], in_top[jn], in_bot[jn]))
        bm.faces.new((out_top[i], out_top[jn], in_top[jn], in_top[i]))
        bm.faces.new((out_bot[i], in_bot[i], in_bot[jn], out_bot[jn]))
    if not is_closed:
        bm.faces.new((out_bot[0], out_top[0], in_top[0], in_bot[0]))
        bm.faces.new((out_bot[-1], in_bot[-1], in_top[-1], out_top[-1]))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj, contour_mid


def add_meilin_service_dress_accessories(
    suit_obj: bpy.types.Object,
    human_obj: bpy.types.Object,
    cloth_objs: list[bpy.types.Object],
    metal_objs: list[bpy.types.Object],
    led_objs: list[bpy.types.Object],
    bones: dict[str, Vector],
    mats: dict[str, bpy.types.Material],
) -> None:
    """Adds Officer Mei-Lin Korr's 3951 BBY TSF Citadel Service Dress details, ALL surface-conformed
    directly against her posed uniform & neck vertices (ZERO floating gaps, ZERO poke-through!)."""
    suit_vs = [b2e(v.co) for v in suit_obj.data.vertices]
    human_vs = [b2e(v.co) for v in human_obj.data.vertices]

    neck_e = bones["neck_01"]
    head_e = bones["head"]
    pelv_e = bones["pelvis"]
    s3_e = bones["spine_03"]
    sh_l, sh_r = bones["upperarm_l"], bones["upperarm_r"]
    el_l, el_r = bones["lowerarm_l"], bones["lowerarm_r"]
    wr_l, wr_r = bones["hand_l"], bones["hand_r"]
    y_pec = (sh_l.y + s3_e.y) * 0.5 + 0.015

    # 1. ONE Cohesive, Sleek, Low-Profile Tailored 3951 BBY Star Wars Republic/TSF Mandarin Collar!
    #    Seats cleanly around the lower neck/suprasternal notch (~2.8 cm tall, sloping naturally lower
    #    in front by 11 mm so 6.5 cm of graceful SCM neck & jawline remain cleanly exposed -- ZERO
    #    double-collar neck-brace silhouette and ZERO stray collar-rim clip!).
    nk_pts = [
        p for p in human_vs
        if (neck_e.y + 0.004) < p.y < (neck_e.y + 0.042)
        and p.z < 0.045
        and math.hypot(p.x, p.z + 0.015) < 0.075
    ]
    ncx = sum(p.x for p in nk_pts) / len(nk_pts) if nk_pts else 0.0
    ncz = sum(p.z for p in nk_pts) / len(nk_pts) if nk_pts else -0.018
    nk_rx = min(0.056, max((abs(p.x - ncx) for p in nk_pts), default=0.048))
    nk_rz = min(0.056, max((abs(p.z - ncz) for p in nk_pts), default=0.048))

    def build_sloped_collar_ring(
        name: str,
        rings_spec: list[tuple],
        thickness: float,
        mat: bpy.types.Material,
        segs_u: int = 32,
    ) -> bpy.types.Object:
        """Builds a watertight closed sloped mandarin collar, yoke, or rim piping where each ring is
        `(y_center, front_drop, rx, rz_front[, rz_back])` sloping anatomically toward the suprasternal notch."""
        bm_c = bmesh.new()
        outer_rings: list[list] = []
        inner_rings: list[list] = []
        for spec in rings_spec:
            if len(spec) == 5:
                y_c, f_drop, rx_i, rzf_i, rzb_i = spec
            else:
                y_c, f_drop, rx_i, rzf_i = spec
                rzb_i = rzf_i
            o_r, i_r = [], []
            for i in range(segs_u):
                a = math.tau * (i / float(segs_u))
                ca, sa = math.cos(a), math.sin(a)
                rz_i = rzf_i if sa >= 0.0 else rzb_i
                y_p = y_c - f_drop * sa
                o_r.append(bm_c.verts.new(e2b(ncx + ca * (rx_i + thickness), y_p, ncz + sa * (rz_i + thickness))))
                i_r.append(bm_c.verts.new(e2b(ncx + ca * rx_i, y_p, ncz + sa * rz_i)))
            outer_rings.append(o_r)
            inner_rings.append(i_r)
        n_r = len(rings_spec)
        for ri in range(n_r - 1):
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

    # Low-profile tailored Old Republic / TSF mandarin collar seated cleanly atop a smooth
    # matching slate-blue tailored shoulder yoke (flush front, full back-nape overlap -> ZERO
    # neck-opening gap, ZERO red backfaces, ZERO double-collar flaps, ZERO sawtooth!).
    # Front top = neck_e.y - 0.002 (clean suprasternal & jawline clearance!), Back top = neck_e.y + 0.022!
    o_yoke = build_sloped_collar_ring(
        "MeiLin_ShoulderYoke",
        [
            (neck_e.y - 0.034, 0.012, 0.104, 0.050, 0.078),
            (neck_e.y - 0.008, 0.014, 0.094, 0.054, 0.074),
            (neck_e.y + 0.002, 0.012, nk_rx + 0.008, nk_rz + 0.008, nk_rz + 0.010),
        ],
        thickness=0.0034, mat=mats["tunic_slate"], segs_u=32,
    )
    cloth_objs.append(o_yoke)
    assign_uniform_weights(o_yoke, {"spine_03": 0.88, "neck_01": 0.12})

    o_col = build_sloped_collar_ring(
        "MeiLin_StandingOfficerCollar",
        [
            (neck_e.y - 0.014, 0.012, nk_rx + 0.013, nk_rz + 0.012),
            (neck_e.y - 0.002, 0.012, nk_rx + 0.008, nk_rz + 0.008),
            (neck_e.y + 0.010, 0.012, nk_rx + 0.006, nk_rz + 0.006),
        ],
        thickness=0.0040, mat=mats["tunic_trim"], segs_u=32,
    )
    cloth_objs.append(o_col)
    assign_uniform_weights(o_col, {"spine_03": 0.84, "neck_01": 0.16})

    # Tight inner base gasket strictly INSIDE the lower mandarin collar (zero gap into torso!)
    o_liner = add_sculpt_loft_y(
        cloth_objs, "MeiLin_InnerCollarLiner",
        [
            (ncx, neck_e.y - 0.044, ncz + 0.003, nk_rx + 0.020, nk_rz + 0.018, nk_rz + 0.016),
            (ncx, neck_e.y - 0.018, ncz + 0.001, nk_rx + 0.008, nk_rz + 0.008, nk_rz + 0.008),
            (ncx, neck_e.y - 0.002, ncz,         nk_rx + 0.003, nk_rz + 0.003, nk_rz + 0.003),
        ],
        segs=24, mat=mats["tunic_trim"],
    )
    assign_uniform_weights(o_liner, {"spine_03": 0.88, "neck_01": 0.12})

    # Whisper-clean 2.2 mm burnished amber-bronze piping flush along the sloped top rim!
    o_cpip = build_sloped_collar_ring(
        "MeiLin_CollarBronzePiping",
        [
            (neck_e.y + 0.0096, 0.012, nk_rx + 0.0060, nk_rz + 0.0060),
            (neck_e.y + 0.0118, 0.012, nk_rx + 0.0060, nk_rz + 0.0060),
        ],
        thickness=0.0048, mat=mats["amber_bronze"], segs_u=32,
    )
    metal_objs.append(o_cpip)
    assign_uniform_weights(o_cpip, {"spine_03": 0.84, "neck_01": 0.16})
    col_y0 = neck_e.y - 0.024

    # 2. Flush Low-Profile Tailored Shoulder Epaulette Straps Seated Strictly Along Shoulder Slope!
    for sgn, tag, sh, cl_k, up_k in (
        (1.0, "L", sh_l, "clavicle_l", "upperarm_l"),
        (-1.0, "R", sh_r, "clavicle_r", "upperarm_r"),
    ):
        x_in = sgn * 0.072
        x_out = sgn * min(abs(sh.x) + 0.004, 0.146)
        z_sh = ncz - 0.002
        pts_ep = []
        for frac in (0.0, 0.33, 0.67, 1.0):
            px = x_in + (x_out - x_in) * frac
            # Sample strictly on shoulder (exclude collar bump above neck_e.y + 0.005!)
            sh_ys = [p.y for p in suit_vs if abs(p.x - px) < 0.018 and abs(p.z - z_sh) < 0.024 and p.y < neck_e.y + 0.002]
            py = (max(sh_ys) if sh_ys else sh.y + 0.042) + 0.0022
            pts_ep.append((px, py, z_sh))
        o_ep = add_tube_path_e(cloth_objs, f"MeiLin_Epaulette_{tag}", pts_ep, (0.0028, 0.015), segs=8, mat=mats["tunic_trim"])
        pts_b = [(x, y + 0.0020, z) for (x, y, z) in pts_ep]
        o_epb = add_tube_path_e(metal_objs, f"MeiLin_EpauletteBronze_{tag}", pts_b, (0.0015, 0.010), segs=8, mat=mats["amber_bronze"])
        assign_uniform_weights(o_ep, {cl_k: 0.72, up_k: 0.28})
        assign_uniform_weights(o_epb, {cl_k: 0.72, up_k: 0.28})

    # 3. 12-Point Surface-Conforming Center Tunic Placket + Left TSF Shield Crest + Right 3-Pip Rank Plaque
    wy = pelv_e.y + 0.078
    plack_pts = []
    for k in range(12):
        frac = k / 11.0
        # Join cleanly into the front base of the low-profile mandarin collar (`col_y0 - 0.008`)!
        py = (col_y0 - 0.008) * (1.0 - frac) + (wy + 0.012) * frac
        pz = surf_front_z(suit_vs, 0.0, py, 0.100, win_x=0.022, win_y=0.016) + 0.0018
        plack_pts.append((0.0, py, pz))
    o_plk = add_tube_path_e(cloth_objs, "MeiLin_FrontPlacket", plack_pts, (0.011, 0.0022), segs=8, mat=mats["tunic_trim"])
    assign_uniform_weights(o_plk, {"spine_03": 0.50, "spine_02": 0.30, "spine_01": 0.20})

    # Left-chest beveled TSF Citadel Shield Crest (+X is character LEFT)
    lx, ly = 0.066, y_pec + 0.022
    lz = surf_front_z(suit_vs, lx, ly, 0.105, win_x=0.022, win_y=0.022) + 0.0025
    o_cr_bg = add_box_e(
        metal_objs, "MeiLin_TSFShieldBase",
        (lx, ly, lz), (0.015, 0.019, 0.0028),
        rot_e=(0.20, -0.22, 0.0), mat=mats["gunmetal"], bevel_w=0.0014, bevel_seg=1,
    )
    o_cr_in = add_box_e(
        metal_objs, "MeiLin_TSFShieldEmblem",
        (lx + 0.0005, ly, lz + 0.0026), (0.010, 0.013, 0.0018),
        rot_e=(0.20, -0.22, 0.0), mat=mats["amber_bronze"], bevel_w=0.0008, bevel_seg=1,
    )
    assign_uniform_weights(o_cr_bg, {"spine_03": 0.90, "spine_02": 0.10})
    assign_uniform_weights(o_cr_in, {"spine_03": 0.90, "spine_02": 0.10})

    # Right-chest 3-pip burnished amber-bronze Officer Rank Plaque (-X is character RIGHT)
    rx, ry = -0.064, y_pec + 0.024
    rz = surf_front_z(suit_vs, rx, ry, 0.105, win_x=0.022, win_y=0.022) + 0.0025
    o_rk_bg = add_box_e(
        metal_objs, "MeiLin_RankPlaqueBack",
        (rx, ry, rz), (0.021, 0.0080, 0.0024),
        rot_e=(0.20, 0.22, 0.0), mat=mats["gunmetal"], bevel_w=0.0010, bevel_seg=1,
    )
    assign_uniform_weights(o_rk_bg, {"spine_03": 0.90, "spine_02": 0.10})
    for i in range(3):
        px = rx + (i - 1) * 0.0115
        pz = surf_front_z(suit_vs, px, ry, rz - 0.0025, win_x=0.020, win_y=0.020) + 0.0052
        o_p = add_box_e(
            metal_objs, f"MeiLin_RankPip_{i}",
            (px, ry, pz), (0.0040, 0.0050, 0.0018),
            rot_e=(0.20, 0.22, 0.0), mat=mats["amber_bronze"], bevel_w=0.0006, bevel_seg=1,
        )
        assign_uniform_weights(o_p, {"spine_03": 0.90, "spine_02": 0.10})

    # 4. Tailored Officer Wrist Cuffs with Twin Burnished Amber-Bronze Service Stripes
    for sgn, tag, el, wr, lo_k in (
        (1.0, "L", el_l, wr_l, "lowerarm_l"),
        (-1.0, "R", el_r, wr_r, "lowerarm_r"),
    ):
        c0 = wr.lerp(el, 0.06)
        c1 = wr.lerp(el, 0.22)
        o_cf = add_cyl_e(cloth_objs, f"MeiLin_Cuff_{tag}", tuple(c0), tuple(c1), 0.036, 0.040, segs=14, mat=mats["tunic_trim"])
        o_cb1 = add_cyl_e(metal_objs, f"MeiLin_CuffBronze1_{tag}", tuple(c0.lerp(c1, 0.58)), tuple(c0.lerp(c1, 0.68)), 0.0402, 0.0406, segs=14, mat=mats["amber_bronze"])
        o_cb2 = add_cyl_e(metal_objs, f"MeiLin_CuffBronze2_{tag}", tuple(c0.lerp(c1, 0.76)), tuple(c0.lerp(c1, 0.86)), 0.0408, 0.0412, segs=14, mat=mats["amber_bronze"])
        for oc in (o_cf, o_cb1, o_cb2):
            assign_uniform_weights(oc, {lo_k: 1.0})

    # 5. Snug Polar-Contoured Matte Leather TSF Duty Belt + Burnished Bronze Buckle + Flush Hip Pouches!
    o_belt, belt_pts = make_polar_contoured_band(
        cloth_objs, "MeiLin_DutyBelt", suit_vs,
        y_bot=wy - 0.020, y_top=wy + 0.020,
        radial_offset=0.002, thickness=0.0075, mat=mats["leather_dark"],
        segs=28, a_start=0.0, a_end=math.tau, max_r=0.22,
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.45, "spine_01": 0.55})

    # Find exact front, left-hip & right-hip points directly on the polar-contoured belt!
    b_front = max(belt_pts, key=lambda p: p[2])
    b_left = max(belt_pts, key=lambda p: p[0])
    b_right = min(belt_pts, key=lambda p: p[0])

    o_bk = add_box_e(
        metal_objs, "MeiLin_BeltBuckle",
        (0.0, wy, b_front[2] + 0.0025), (0.024, 0.022, 0.0050),
        mat=mats["amber_bronze"], bevel_w=0.0020,
    )
    o_bki = add_box_e(
        metal_objs, "MeiLin_BeltBuckleInset",
        (0.0, wy, b_front[2] + 0.0062), (0.014, 0.013, 0.0022),
        mat=mats["gunmetal"], bevel_w=0.0009,
    )
    assign_uniform_weights(o_bk, {"pelvis": 0.45, "spine_01": 0.55})
    assign_uniform_weights(o_bki, {"pelvis": 0.45, "spine_01": 0.55})

    # Left-hip slim Orbital Traffic Datapad Pouch seated flush on belt
    o_dp = add_box_e(
        cloth_objs, "MeiLin_DatapadPouch",
        (b_left[0] + 0.009, wy - 0.022, b_left[2] + 0.015), (0.013, 0.044, 0.032),
        rot_e=(0.0, 0.14, 0.05), mat=mats["leather_dark"], bevel_w=0.0035,
    )
    o_dpl = add_box_e(
        metal_objs, "MeiLin_DatapadClasp",
        (b_left[0] + 0.020, wy - 0.008, b_left[2] + 0.017), (0.0035, 0.012, 0.010),
        rot_e=(0.0, 0.14, 0.05), mat=mats["amber_bronze"], bevel_w=0.0010,
    )
    # Right-hip compact TSF comlink pouch + twin burnished bronze orbital code cylinders
    o_rp = add_box_e(
        cloth_objs, "MeiLin_ComlinkPouch",
        (b_right[0] - 0.008, wy - 0.012, b_right[2] + 0.012), (0.012, 0.028, 0.022),
        rot_e=(0.0, -0.14, -0.05), mat=mats["leather_dark"], bevel_w=0.0030,
    )
    for ci, cz_off in enumerate((-0.009, 0.011)):
        o_cyl = add_cyl_e(
            metal_objs, f"MeiLin_CodeCylinder_{ci}",
            (b_right[0] - 0.010, wy + 0.010, b_right[2] + 0.012 + cz_off),
            (b_right[0] - 0.010, wy + 0.038, b_right[2] + 0.012 + cz_off),
            0.0044, 0.0042, segs=12, mat=mats["amber_bronze"],
        )
        assign_uniform_weights(o_cyl, {"pelvis": 0.55, "spine_01": 0.45})
    for op in (o_dp, o_dpl, o_rp):
        assign_uniform_weights(op, {"pelvis": 0.55, "spine_01": 0.45})

    # 6. Signature Right-Ear TSF Orbital Traffic Comlink Earpiece, Curved Boom Mic & Collar Transceiver
    #    Anchored directly to Mei-Lin's actual right-ear helix coordinates!
    ear_vs = [p for p in human_vs if p.x < -0.068 and abs(p.y - (head_e.y + 0.032)) < 0.035 and abs(p.z - head_e.z) < 0.035]
    ear_x = (min(p.x for p in ear_vs) if ear_vs else -0.078) - 0.0055
    ear_y = (sum(p.y for p in ear_vs) / len(ear_vs) if ear_vs else head_e.y + 0.030)
    ear_z = (sum(p.z for p in ear_vs) / len(ear_vs) if ear_vs else head_e.z + 0.005) + 0.004

    o_ear = add_box_e(
        metal_objs, "MeiLin_ComlinkPod",
        (ear_x, ear_y, ear_z), (0.0068, 0.016, 0.011),
        rot_e=(0.08, -0.10, 0.0), mat=mats["gunmetal"], bevel_w=0.0022,
    )
    o_ear_b = add_box_e(
        metal_objs, "MeiLin_ComlinkTrim",
        (ear_x - 0.0050, ear_y, ear_z), (0.0026, 0.011, 0.0068),
        rot_e=(0.08, -0.10, 0.0), mat=mats["amber_bronze"], bevel_w=0.0009,
    )
    o_led = add_ellipsoid_e(
        led_objs, "MeiLin_ComlinkLED",
        (ear_x - 0.0068, ear_y + 0.005, ear_z + 0.004), (0.0020, 0.0020, 0.0020),
        mat=mats["comlink_led"], u_segs=10, v_segs=8,
    )
    hook_pts = [
        (ear_x + 0.002, ear_y + 0.014, ear_z + 0.002),
        (ear_x + 0.006, ear_y + 0.023, ear_z - 0.010),
        (ear_x + 0.007, ear_y + 0.014, ear_z - 0.020),
        (ear_x + 0.006, ear_y - 0.004, ear_z - 0.018),
    ]
    o_hook = add_tube_path_e(metal_objs, "MeiLin_ComlinkHook", hook_pts, 0.0022, segs=8, mat=mats["gunmetal"])
    boom_pts = [
        (ear_x - 0.002, ear_y - 0.007, ear_z + 0.008),
        (ear_x + 0.005, ear_y - 0.024, ear_z + 0.036),
        (ear_x + 0.020, ear_y - 0.035, ear_z + 0.064),
        (ear_x + 0.035, ear_y - 0.038, ear_z + 0.082),
    ]
    o_boom = add_tube_path_e(metal_objs, "MeiLin_ComlinkBoom", boom_pts, (0.0020, 0.0017), segs=8, mat=mats["gunmetal"])
    o_mictip = add_ellipsoid_e(
        metal_objs, "MeiLin_ComlinkMicTip",
        (ear_x + 0.037, ear_y - 0.038, ear_z + 0.085), (0.0035, 0.0035, 0.0050),
        mat=mats["amber_bronze"], u_segs=10, v_segs=8,
    )
    for oe in (o_ear, o_ear_b, o_led, o_hook, o_boom, o_mictip):
        assign_uniform_weights(oe, {"head": 1.0})


# ---------------------------------------------------------------------------
# 6. Canonical `PR_Human_v1` / `PMBIM` Superset Rig & Post-Export Gate
# ---------------------------------------------------------------------------

PR_HUMAN_V1_WEIGHT_MAP: dict[str, str] = {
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

for _side, _cap in (("l", "L"), ("r", "R")):
    PR_HUMAN_V1_WEIGHT_MAP[f"thumb_01_{_side}"] = f"{_cap}ThumbB_g"
    PR_HUMAN_V1_WEIGHT_MAP[f"thumb_02_{_side}"] = f"{_cap}ThumbB_g"
    PR_HUMAN_V1_WEIGHT_MAP[f"thumb_03_{_side}"] = f"{_cap}ThumbT_g"
    for _fn, _letter in (("index", "a"), ("middle", "b"), ("ring", "c"), ("pinky", "d")):
        PR_HUMAN_V1_WEIGHT_MAP[f"{_fn}_01_{_side}"] = f"{_cap}{_letter}FngrB_g"
        PR_HUMAN_V1_WEIGHT_MAP[f"{_fn}_02_{_side}"] = f"{_cap}{_letter}FngrB_g"
        PR_HUMAN_V1_WEIGHT_MAP[f"{_fn}_03_{_side}"] = f"{_cap}{_letter}FngrT_g"


def record_all_pr_human_joints_b(rig: bpy.types.Object) -> dict[str, Vector]:
    """Records posed world positions of all body & finger MPFB2 joints in Blender Z-up space."""
    joints = record_mpfb_joints_b(rig)
    for side in ("l", "r"):
        for fn in ("thumb", "index", "middle", "ring", "pinky"):
            for seg in ("01", "02", "03"):
                bn = f"{fn}_{seg}_{side}"
                pb = rig.pose.bones.get(bn)
                if pb is not None:
                    joints[bn] = (rig.matrix_world @ pb.head).copy()
                    if seg == "03":
                        joints[f"{bn}_tail"] = (rig.matrix_world @ pb.tail).copy()
    return joints


def remap_weights_pr_human_v1(obj: bpy.types.Object, fallback_bone: str = "torsoUpr_g") -> None:
    """Remaps all MPFB2 vertex groups onto canonical `PR_Human_v1` / `PMBIM` bone names,
    clamped strictly to <= 4 influences/vertex summing `1.0 +/- 1e-4` with `0` unbound verts."""
    old_names = {vg.index: vg.name for vg in obj.vertex_groups}
    n_verts = len(obj.data.vertices)
    acc: list[dict[str, float]] = [{} for _ in range(n_verts)]
    for v in obj.data.vertices:
        d = acc[v.index]
        for g in v.groups:
            if g.weight <= 1e-5:
                continue
            onm = old_names.get(g.group, "")
            knm = PR_HUMAN_V1_WEIGHT_MAP.get(onm, onm if onm.endswith("_g") else None)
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


def build_pr_human_v1_armature(arm_name: str, j: dict[str, Vector]) -> bpy.types.Object:
    """Builds the full `PR_Human_v1` / `PMBIM` superset skeleton (68 bones) positioned at exact
    Odyssey `+Z-up` transformed anatomical joints."""
    arm_data = bpy.data.armatures.new(arm_name)
    arm_obj = bpy.data.objects.new(arm_name, arm_data)
    bpy.context.scene.collection.objects.link(arm_obj)
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm_data.edit_bones

    def add_bone(name: str, head: Vector, tail: Vector, parent_name: str | None = None) -> None:
        assert len(name.encode("ascii")) <= 31, f"Bone name exceeds 31 bytes: {name}"
        b = eb.new(name)
        b.head = head.copy()
        if (tail - head).length < 0.012:
            tail = head + Vector((0.0, 0.0, 0.035))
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

    add_bone("cutscenedummy", Vector((0.0, 0.0, 0.0)), Vector((0.0, 0.0, 0.05)), None)
    add_bone("rootdummy", Vector((0.0, 0.0, pelv.z)), Vector((0.0, 0.0, pelv.z + 0.08)), "cutscenedummy")
    add_bone("pelvis_g", pelv, pelv + Vector((0.0, 0.0, -0.10)), "rootdummy")
    add_bone("torso_g", s1, s2, "rootdummy")
    add_bone("torsoMid_g", s2, s3, "torso_g")
    add_bone("torsoUpr_g", s3, nk, "torsoMid_g")

    add_bone("headhook", nk, nk + Vector((0.0, 0.0, 0.04)), "torsoUpr_g")
    add_bone("necklwr_g", nk, nk.lerp(hd, 0.35), "headhook")
    add_bone("neck_g", nk.lerp(hd, 0.25), hd, "necklwr_g")
    add_bone("Hturn_g", hd, hd + Vector((0.0, 0.0, 0.04)), "neck_g")
    add_bone("head_g", hd, hd_tip, "Hturn_g")
    add_bone("jaw_g", hd + Vector((0.0, 0.025, -0.025)), hd + Vector((0.0, 0.085, -0.055)), "head_g")
    add_bone("eye_L", hd + Vector((-0.030, 0.078, 0.045)), hd + Vector((-0.030, 0.108, 0.045)), "head_g")
    add_bone("eye_R", hd + Vector(( 0.030, 0.078, 0.045)), hd + Vector(( 0.030, 0.108, 0.045)), "head_g")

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
        ha_t = j.get(f"hand_{side}_tail", ha + (ha - la).normalized() * 0.085)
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
        if side == "l":
            add_bone("lforearm", la_mid, la_mid + Vector((0.0, 0.04, 0.0)), "lforearm_g")

        t1 = j.get(f"thumb_01_{side}", ha + Vector((0.0, 0.02, -0.02)))
        t2 = j.get(f"thumb_02_{side}", t1 + Vector((0.0, 0.02, -0.02)))
        t3 = j.get(f"thumb_03_{side}_tail", t2 + Vector((0.0, 0.02, -0.02)))
        add_bone(f"{cap}ThumbB_g", t1, t2, f"{side}hand_g")
        add_bone(f"{cap}ThumbT_g", t2, t3, f"{cap}ThumbB_g")
        for fn, letter in (("index", "a"), ("middle", "b"), ("ring", "c"), ("pinky", "d")):
            f1 = j.get(f"{fn}_01_{side}", ha_t)
            f2 = j.get(f"{fn}_02_{side}", f1 + Vector((0.0, 0.0, -0.025)))
            f3 = j.get(f"{fn}_03_{side}_tail", f2 + Vector((0.0, 0.0, -0.025)))
            add_bone(f"{cap}{letter}FngrB_g", f1, f2, f"{side}hand_g")
            add_bone(f"{cap}{letter}FngrT_g", f2, f3, f"{cap}{letter}FngrB_g")

    eye_z = hd.z + 0.055
    add_bone("camerahook", Vector((0.0, 0.02, eye_z)), Vector((0.0, 0.08, eye_z)), "rootdummy")
    add_bone("FreeLookHook", Vector((0.0, 0.12, eye_z)), Vector((0.0, 0.18, eye_z)), "rootdummy")
    add_bone("headconjure", Vector((0.0, 0.08, hd_tip.z + 0.05)), Vector((0.0, 0.08, hd_tip.z + 0.10)), "rootdummy")
    add_bone("LightsaberHook", Vector((0.0, 0.0, pelv.z)), Vector((0.0, 0.05, pelv.z)), "rootdummy")
    add_bone("DeflectHook", Vector((0.0, 0.18, s2.z)), Vector((0.0, 0.24, s2.z)), "rootdummy")
    add_bone("handconjure", Vector((0.0, 0.24, s2.z)), Vector((0.0, 0.30, s2.z)), "rootdummy")
    add_bone("impact_bolt", Vector((0.0, 0.0, s2.z)), Vector((0.0, 0.05, s2.z)), "rootdummy")
    add_bone("breastbone", Vector((0.0, 0.11, s3.z)), Vector((0.0, 0.16, s3.z)), "torsoUpr_g")
    add_bone("Impact", Vector((0.0, 0.0, s2.z)), Vector((0.0, 0.05, s2.z)), "torsoUpr_g")

    bpy.ops.object.mode_set(mode="OBJECT")
    return arm_obj


def patch_and_verify_glb(glb_path: Path, meshes: list[bpy.types.Object], arm_obj: bpy.types.Object) -> None:
    """Patches `odyssey_z_up = true` & `includes_head = true`, clamps any emissiveFactor <= 0.72,
    and executes automated 7-point character post-export validation!"""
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
    assert 1.66 <= max_z <= 1.70, f"Expected height ~1.68 m, got {max_z:.4f}"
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
# 7. Main Character Assembly & Export Pipeline
# ---------------------------------------------------------------------------

def build_officer_meilin_korr(out_glb: Path, res: int = 1024, threads: int = 4) -> None:
    t_start = time.time()
    print(f"[meilin_korr] Building Officer Mei-Lin Korr (1.68 m PR_Human_v1, CPU -t {threads}) -> {out_glb}")
    reset_scene_cpu(threads=threads)

    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_meilin_korr_"))
    common = make_v2_common_mats()

    # 1. Bespoke 3951 BBY TSF Citadel Security Service Dress Uniform Materials
    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"
    boot_nrm = mpfb_asset_dir("clothes", "toigo_ankle_boots_female") / "BootsAnkle-norm.png"

    # Fine tailored worsted wool-twill weave (`grain_scale=150`, subtle micro-bump `0.11`, light
    # tailored drape normal `0.24` -- ZERO noisy men's-shirt crumples!)
    tsf_slate_tunic = make_v2_pbr_mat(
        "TSF_MeiLin_SlateBlueTunic", (0.21, 0.29, 0.40), (0.16, 0.23, 0.33),
        rough=0.89, rough_var=0.04, metal=0.0, grain_scale=150.0, bump_str=0.11, bump_dist=0.0008,
        crev_rgb=(0.05, 0.075, 0.11), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.24,
    )
    tsf_tunic_trim = make_v2_pbr_mat(
        "TSF_MeiLin_SlateNavyTrim", (0.14, 0.20, 0.30), (0.10, 0.15, 0.23),
        rough=0.90, rough_var=0.03, metal=0.0, grain_scale=155.0, bump_str=0.10, bump_dist=0.0008,
        crev_rgb=(0.035, 0.05, 0.085), pattern="cloth",
    )
    tsf_collar_dark = make_v2_pbr_mat(
        "TSF_MeiLin_InnerCollar", (0.11, 0.14, 0.19), (0.08, 0.10, 0.14),
        rough=0.91, rough_var=0.03, metal=0.0, grain_scale=160.0, bump_str=0.10, bump_dist=0.0008,
        crev_rgb=(0.03, 0.04, 0.055), pattern="cloth",
    )
    tsf_charcoal_slacks = make_v2_pbr_mat(
        "TSF_MeiLin_CharcoalTrousers", (0.15, 0.17, 0.21), (0.11, 0.13, 0.16),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=150.0, bump_str=0.11, bump_dist=0.0008,
        crev_rgb=(0.04, 0.045, 0.06), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.28,
    )
    tsf_amber_bronze = make_v2_pbr_mat(
        "TSF_MeiLin_BurnishedAmberBronze", (0.66, 0.44, 0.19), (0.48, 0.30, 0.12),
        rough=0.38, rough_var=0.05, metal=0.86, grain_scale=36.0, bump_str=0.14,
        crev_rgb=(0.16, 0.09, 0.03), pattern="brushed",
    )
    tsf_gunmetal = make_v2_pbr_mat(
        "TSF_MeiLin_DispatchGunmetal", (0.28, 0.31, 0.36), (0.19, 0.21, 0.26),
        rough=0.40, rough_var=0.05, metal=0.84, grain_scale=36.0, bump_str=0.15,
        crev_rgb=(0.07, 0.08, 0.10), pattern="brushed",
    )
    tsf_service_boots = make_v2_pbr_mat(
        "TSF_MeiLin_ServiceBoots", (0.15, 0.135, 0.13), (0.10, 0.09, 0.088),
        rough=0.58, rough_var=0.06, metal=0.0, grain_scale=32.0, bump_str=0.22,
        crev_rgb=(0.04, 0.035, 0.032), pattern="leather",
        src_normal_path=boot_nrm, src_normal_str=0.72,
    )
    comlink_led_mat = bpy.data.materials.new("TSF_MeiLin_ComlinkLED")
    comlink_led_mat.use_fake_user = True
    comlink_led_mat.use_nodes = True
    lnt = comlink_led_mat.node_tree
    lbsdf = next(n for n in lnt.nodes if n.type == "BSDF_PRINCIPLED")
    lbsdf.inputs["Base Color"].default_value = (*srgb_to_lin((0.22, 0.62, 0.68)), 1.0)
    lbsdf.inputs["Roughness"].default_value = 0.28
    lbsdf.inputs["Metallic"].default_value = 0.10
    lbsdf.inputs["Emission Color"].default_value = (*srgb_to_lin((0.22, 0.64, 0.68)), 1.0)
    lbsdf.inputs["Emission Strength"].default_value = 0.66

    mats = {
        "tunic_slate": tsf_slate_tunic,
        "tunic_trim": tsf_tunic_trim,
        "collar_dark": tsf_collar_dark,
        "amber_bronze": tsf_amber_bronze,
        "gunmetal": tsf_gunmetal,
        "leather_dark": common["leather_dark"],
        "comlink_led": comlink_led_mat,
    }

    # 2. Create CC0 MPFB2 Adult East Asian Female Base & Equip Anatomical Parts + Clean Uniform
    human, rig = create_meilin_mpfb_actor()

    eyes = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyes", "high-poly"), human,
        asset_type="Eyes", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    eyebrows = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyebrows", "eyebrow002"), human,
        asset_type="Eyebrows", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    eyelashes = HumanService.add_mhclo_asset(
        find_mpfb_asset("eyelashes", "eyelashes02"), human,
        asset_type="Eyelashes", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    hair = HumanService.add_mhclo_asset(
        find_mpfb_asset("hair", "rehmanpolanski_hair_bun_brown"), human,
        asset_type="Hair", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    # Clean Star Wars military tunic + fitted trousers (`male_casualsuit01` -- ZERO necktie, ZERO inverted normals!)
    suit = equip_mpfb_garment(
        human, "clothes", "male_casualsuit01",
        override_mat=tsf_slate_tunic, solidify_t=0.0,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "toigo_ankle_boots_female",
        override_mat=tsf_service_boots, solidify_t=0.0,
    )

    pose_mpfb_composed_officer_apose(rig)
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
    #    FULL INTACT Dark-Espresso Scalp Under-Cap (ZERO transparent sky gaps through hair cards!).
    #    Non-facial hands ONLY are cleanly optimized (preserving all 5 anatomical sculpted fingers!)
    #    so the tailored uniform keeps silky-smooth high-res wool drapery within the 29K hero cap!
    hands_obj = human.copy()
    hands_obj.data = human.data.copy()
    bpy.context.scene.collection.objects.link(hands_obj)

    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    # Preserve 100% of her front throat & full anatomical neck cylinder down to `neck_e.y - 0.056`,
    # trimming ONLY the covered lateral/rear trapezius & upper-spine skin (`z < -0.005 & |x| > 0.054`
    # or `z < -0.028 & y < neck_e.y - 0.002` well inside the rear collar) so zero skin ever pokes
    # through the back of the uniform while her front throat stays 100% solid!
    del_body_v = [
        v for v in bm_h.verts
        if b2e(v.co).y <= neck_e.y - 0.056
        or (
            b2e(v.co).y < neck_e.y + 0.015
            and b2e(v.co).z < -0.005
            and abs(b2e(v.co).x) > 0.054
        )
        or (
            b2e(v.co).y < neck_e.y - 0.002
            and b2e(v.co).z < -0.028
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
        if not ((b2e(v.co) - wr_l_e).length < 0.130 or (b2e(v.co) - wr_r_e).length < 0.130)
    ]
    if del_non_hand:
        bmesh.ops.delete(bm_hd, geom=del_non_hand, context="VERTS")
    bm_hd.to_mesh(hands_obj.data)
    bm_hd.free()
    hands_obj.data.update()
    decimate_preserving_uvs_and_weights(hands_obj, 0.56)

    bpy.ops.object.select_all(action="DESELECT")
    human.select_set(True)
    hands_obj.select_set(True)
    bpy.context.view_layer.objects.active = human
    bpy.ops.object.join()
    human.name = "MeiLin_HeadAndHands"

    # 4. Smooth High-Res Tailored Uniform + POST-DECIMATE Razor-Straight Bisected Tunic Hem
    #    with Real +5 mm Tailored Jacket Overhang over Charcoal Duty Trousers!
    suit.data.materials.clear()
    suit.data.materials.append(tsf_slate_tunic)     # slot 0: Matte slate-blue structured tunic
    suit.data.materials.append(tsf_charcoal_slacks) # slot 1: Tailored charcoal duty trousers
    suit.data.materials.append(tsf_tunic_trim)      # slot 2: Dark-navy tunic hem trim border
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    tunic_hem_y = pelv_e.y - 0.068
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    del_sv = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y - 0.032]
    if del_sv:
        bmesh.ops.delete(bm_s, geom=del_sv, context="VERTS")

    # Cleanly remove ONLY `male_casualsuit01`'s rising folded Earth business-shirt collar flaps
    # strictly inside the neck opening (`r_nk < 0.072`) while keeping 100% of her trapezius
    # shoulders (`r_nk >= 0.072`) closed and watertight under the tailored shoulder yoke!
    del_col_vs = []
    for v in bm_s.verts:
        pe = b2e(v.co)
        r_nk = math.hypot(pe.x, pe.z - neck_e.z)
        cut_y = neck_e.y + 0.002 - 0.24 * max(0.0, pe.z - neck_e.z)
        if r_nk < 0.072 and pe.y > cut_y:
            del_col_vs.append(v)
    if del_col_vs:
        bmesh.ops.delete(bm_s, geom=del_col_vs, context="VERTS")

    # Smoothly tuck any remaining raised Earth shirt lapel corners strictly inside the tailored
    # shoulder yoke (`r_nk < 0.092, y > neck_e.y - 0.036`) so shoulders stay 100% smooth & closed!
    for v in bm_s.verts:
        pe = b2e(v.co)
        r_nk = math.hypot(pe.x, pe.z - neck_e.z)
        if pe.y > neck_e.y - 0.036 and r_nk < 0.092:
            max_y = neck_e.y - 0.004 - 0.16 * max(0.0, pe.z - neck_e.z)
            if pe.y > max_y:
                pe.y = max_y
            # Flatten outward-flaring lapel tips cleanly under the shoulder yoke
            if pe.z > 0.015 and abs(pe.x) < 0.082:
                pe.z -= 0.007
                pe.y -= 0.005
            v.co = e2b(pe.x, pe.y, pe.z)

    # Iron out wrinkled men's-shirt chest/clavicle/shoulder creases BEFORE decimation so the
    # tailored worsted-wool service tunic has butter-smooth cloth shading in CLAY, NORMALS & BEAUTY!
    inner_torso_vs = [v for v in bm_s.verts if not v.is_boundary and b2e(v.co).y >= tunic_hem_y - 0.02]
    inner_leg_vs = [v for v in bm_s.verts if not v.is_boundary and b2e(v.co).y < tunic_hem_y - 0.02]
    for _ in range(10):
        if inner_torso_vs:
            bmesh.ops.smooth_vert(bm_s, verts=inner_torso_vs, factor=0.52, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    for _ in range(4):
        if inner_leg_vs:
            bmesh.ops.smooth_vert(bm_s, verts=inner_leg_vs, factor=0.36, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    bmesh.ops.dissolve_degenerate(bm_s, dist=1e-5, edges=bm_s.edges)
    for f in bm_s.faces:
        f.smooth = True
    for e in bm_s.edges:
        e.smooth = True
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()

    # Smooth high-resolution tailored drape (`~5,500` tris -> ZERO low-poly faceting, <= 29K cap!)
    decimate_preserving_uvs_and_weights(suit, 0.36)

    # POST-DECIMATE exact horizontal plane bisects (`Z` in Blender = `Y` in Engine!) so the tunic hem
    # & navy trim stripe are 100.00% geometrically RAZOR-STRAIGHT with ZERO zigzag triangles!
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    for cut_y in (tunic_hem_y, tunic_hem_y + 0.022):
        geom_all = list(bm_s.verts) + list(bm_s.edges) + list(bm_s.faces)
        bmesh.ops.bisect_plane(
            bm_s, geom=geom_all,
            plane_co=Vector((0.0, 0.0, cut_y)),
            plane_no=Vector((0.0, 0.0, 1.0)),
            clear_inner=False, clear_outer=False,
        )
    bm_s.normal_update()
    # Gentle post-decimate smoothing on interior upper-torso verts (strictly pinning boundaries & hem rings!)
    post_torso_vs = [
        v for v in bm_s.verts
        if not v.is_boundary
        and b2e(v.co).y > tunic_hem_y + 0.032
        and abs(b2e(v.co).y - tunic_hem_y) > 0.005
    ]
    for _ in range(3):
        if post_torso_vs:
            bmesh.ops.smooth_vert(bm_s, verts=post_torso_vs, factor=0.35, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    # Gentle +4.5 mm tailored jacket hem step outward above `tunic_hem_y` so tunic reads distinctly over trousers!
    for v in bm_s.verts:
        pe = b2e(v.co)
        if pe.y >= tunic_hem_y - 1e-4 and pe.y < pelv_e.y + 0.06:
            # Smooth outward jacket skirt step tapering from +4.5mm at hem to +1mm at waist
            t_hem = max(0.0, min(1.0, (pelv_e.y + 0.06 - pe.y) / max(pelv_e.y + 0.06 - tunic_hem_y, 0.02)))
            rad_xy = Vector((v.co.x, v.co.y, 0.0))
            if rad_xy.length > 0.03:
                v.co += rad_xy.normalized() * (0.001 + 0.0038 * t_hem)
    for f in bm_s.faces:
        cy = b2e(f.calc_center_median()).y
        if cy < tunic_hem_y - 1e-4:
            f.material_index = 1
        elif cy < tunic_hem_y + 0.022 - 1e-4:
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
    decimate_preserving_uvs_and_weights(boots, 0.34)
    ensure_outward_clothing_normals(boots, pelv_e)

    # 5. Add Surface-Conforming Collar, Epaulettes, Crest/Rank Pips, Polar Belt & Orbital Comlink
    cloth_objs: list[bpy.types.Object] = [suit, boots]
    metal_objs: list[bpy.types.Object] = []
    led_objs: list[bpy.types.Object] = []
    add_meilin_service_dress_accessories(suit, human, cloth_objs, metal_objs, led_objs, bones, mats)

    # 6. Process Living Eyes, 3D Alpha-Cutout Eyebrows/Eyelashes & Sleek Chignon Hair Bun
    eyes = build_living_east_asian_eyes(eyes, tmp_dir, tex_size=512)
    eyebrows, eyelashes = process_brows_and_lashes(eyebrows, eyelashes, tmp_dir)
    hair = process_officer_hair_bun(hair, head_e, tmp_dir)

    # 7. Bake Living Three-Zone Vascular Dermal PBR + Ray-Traced AO on UNCUT Native Head UV!
    skin_tex_path = mpfb_asset_dir("skins", "young_asian_female") / "young_lightskinned_female_diffuse3.png"
    paint_dermal_anatomical_zones(human, head_e, neck_e)
    dermal_mat = build_dermal_shader_for_bake(skin_tex_path)
    human.data.materials.clear()
    human.data.materials.append(dermal_mat)

    for ho in (eyebrows, eyelashes):
        ho.hide_render = True
    hero_skin = bake_uncut_skin_preserving_native_uv(human, res=res)
    for ho in (eyebrows, eyelashes):
        ho.hide_render = False

    # 8. Cycles CPU Bake of Tailored Uniform/Leather & Metallic Insignia/Comlink (`0%` Inverted UVs!)
    hide_for_uniform = [hero_skin, eyes, eyebrows, eyelashes, hair] + metal_objs + led_objs
    hero_uniform = bake_zone_uv_positive_bloom_safe(
        "MeiLin_TSF_Uniform", cloth_objs, hide_for_uniform,
        res=res, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.54,
    )
    hide_for_metal = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_uniform] + led_objs
    hero_metal = bake_zone_uv_positive_bloom_safe(
        "MeiLin_TSF_Hardware", metal_objs, hide_for_metal,
        res=512, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.56,
    )

    hero_led = led_objs[0]
    hero_led.name = "MeiLin_ComlinkLED"
    bm_l = bmesh.new()
    bm_l.from_mesh(hero_led.data)
    bmesh.ops.triangulate(bm_l, faces=bm_l.faces)
    uv_l = bm_l.loops.layers.uv.active or bm_l.loops.layers.uv.new("UVMap")
    for f in bm_l.faces:
        f.loops[0][uv_l].uv = (0.1, 0.1)
        f.loops[1][uv_l].uv = (0.9, 0.1)
        f.loops[2][uv_l].uv = (0.5, 0.9)
    bm_l.to_mesh(hero_led.data)
    bm_l.free()
    hero_led.data.update()

    # Clean any micro-degenerate triangles & validate every mesh cleanly before export
    export_meshes = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_uniform, hero_metal, hero_led]
    for m_obj in export_meshes:
        bm_c = bmesh.new()
        bm_c.from_mesh(m_obj.data)
        bmesh.ops.dissolve_degenerate(bm_c, dist=1e-5, edges=bm_c.edges)
        bmesh.ops.triangulate(bm_c, faces=bm_c.faces)
        # Also remove any zero-area UV degenerate slivers that could trigger uv-check warnings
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

    # 9. Transform to Native KOTOR II Odyssey `+Z-up`, `+Y` Forward, `1.680 m`, `min_z = 0.000`
    joints_k2 = transform_to_odyssey_k2_and_ground(export_meshes, joints_b, target_height=1.680)
    for m_obj in export_meshes:
        fb = "head_g" if m_obj in (eyes, eyebrows, eyelashes, hair, hero_led) else "torsoUpr_g"
        remap_weights_pr_human_v1(m_obj, fallback_bone=fb)

    arm_obj = build_pr_human_v1_armature("pr_npc_meilin_korr", joints_k2)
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
    patch_and_verify_glb(out_glb, export_meshes, arm_obj)
    print(f"[meilin_korr] Finished in {time.time() - t_start:.1f}s -> {out_glb}")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Officer Mei-Lin Korr PR_Human_v1 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_npc_meilin_korr.glb")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--threads", type=int, default=4)
    args = ap.parse_args(argv)
    build_officer_meilin_korr(args.out, res=args.res, threads=args.threads)


if __name__ == "__main__":
    main()
