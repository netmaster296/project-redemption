#!/usr/bin/env python3
"""
Project Redemption -- Wave 5 Lane C Hero Companion `PR_Human_v1` Character Asset:
Brianna (The Handmaiden) (`pack/models/pr_npc_brianna.glb`)
Echani Handmaiden & Jedi Companion (Atris's Polar Academy `262tel` / Ebon Hawk `003ebo`)

100% Clean-Room 3951 BBY Star Wars Old Republic Companion Character (`LEGAL.md` / PR-SCL v1.0):
  - CC0 MPFB2 anatomical adult Echani female warrior base (`1.720 m`, `Odyssey +Z-up`, `+Y`
    forward matching KOTOR II `s_female02`/`P_Handmaiden`/`redeemed_glb.rs`, `min_z = 0.000`,
    `extras.odyssey_z_up = true`, `extras.includes_head = true`), preserving UNCUT MPFB2 facial
    quad loops (eyelids, brow overhang, cheekbones, lips, ears) and sculpted 5-finger hands with
    ZERO QEM decimation on the face, dead-level poised gaze, plus subtle 5-8% real-human
    facial asymmetry.
  - Pale athletic Echani three-zone vascular dermal PBR + Cycles CPU (`-t 4`) ray-traced Ambient
    Occlusion (`ORM R` + glTF `occlusionTexture`), per-zone dermal roughness (`0.40-0.46`
    T-zone/lips/tear-rim, `0.54-0.64` cheeks/neck/hands, `0.74-0.80` brow/hairline roots,
    `metallic = 0.0`) -- living cool-porcelain dermis with delicate rose cheek/ear/lip warmth
    (NEVER `#FFFFFF` chalk white or plastic doll sheen!).
  - Living recessed dual-layer Echani eyes (`high-poly` outer globe recessed cleanly behind brow
    overhang & relaxed upper eyelids, warm ivory-grey sclera, baked upper-lid ambient shadow
    over top 28% of iris, luminous icy glacial silver-blue/grey fibrous iris + crisp cool-slate
    limbal ring, physical glossy cornea `roughness = 0.08`, ZERO painted polka-dot catchlights),
    paired with 3D alpha-cutout (`MASK` `0.45`, `doubleSided = true`) pale ash-silver eyebrows
    (`eyebrow002`) and soft slate-charcoal eyelashes (`eyelashes02`).
  - Iconic cropped silver-white Echani Handmaiden hair (`short02`, UNCUT `3,344` tris, `0`
    inverted UVs, full `1024x1024` single-atlas pearl-platinum/silver-white strands with cool
    silver-slate root depth + native `short02_normal.png` directional strand normal map,
    `alphaMode = "MASK"`, `alphaCutoff = 0.45`, `doubleSided = true`, matte-satin roughness
    `0.62-0.74`, matching silver-ash scalp under-cap).
  - Authentic 3951 BBY Echani Martial Service Robe / Sparring Tunic (`rehmanpolanski_viking_tunic`
    kept UNDECIMATED/smooth with medieval belt ring stripped + `female_sportsuit01` sleek fitted
    martial leggings + `rehmanpolanski_viking_boots` mid-calf martial boots): matte warm ivory /
    bone-white worsted wool-linen martial surcoat (`sRGB <= 0.76`) over cool weathered slate-grey
    fitted under-sleeves and charcoal-slate martial leggings, low-profile tailored Echani
    cross-wrapped collar & brushed antique-silver rim piping (exposing graceful strong Echani
    neck & SCM columns -- ZERO double-collar neck brace!), draped slate-grey Echani martial
    tabard sash straps, polar-contoured honest sparring-worn dark charcoal-brown leather obi
    belt + octagonal brushed-silver clasp, wrapped leather forearm sparring bracers, and strapped
    mid-calf martial boots with light sparring-mat & polar-frost patina (Rule 7 honest wear!).
  - Canonical `PR_Human_v1` / `PMBIM` superset skeleton (68 bones: core body, 20 articulated
    finger bones, twist bones, `torsoMid_g`, facial bones `jaw_g`/`eye_L`/`eye_R`, and all
    required Odyssey sockets), `<= 29,000` tris Hero cap, max 4 influences/vertex summing `1.0`,
    `0` unbound verts, `0.0%` inverted UVs, `0` degenerate tris, `0` red backfaces, `0` `BLEND`
    materials, all textures power-of-two `<= 1024x1024`.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background -t 4 --python-exit-code 1 \
      --python tools/assets/build_companion_brianna_pbr.py
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
import time
from collections import deque
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Vector
from mathutils.bvhtree import BVHTree

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import apply_all_modifiers, make_obj, srgb_to_lin  # noqa: E402
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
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
    add_sculpt_loft_y,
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
    out_size: int = 512,
) -> np.ndarray:
    """Eliminates 100% of negative-UV triangles on mirrored MPFB2 assets (eyelashes) with ZERO
    visual distortion by packing original (`V in [0.5, 1.0]`) and horizontally flipped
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
    """Enforces strictly outward smooth normals PER CONNECTED COMPONENT on MPFB2 garments
    (zero red backfaces even on separate left/right legs or boots, zero custom split normals!)
    relative to exact per-component limb/body centerlines."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    bm.faces.index_update()
    bm.faces.ensure_lookup_table()
    # Check & orient every connected face-island independently so separate L/R leg tubes or boots
    # NEVER cancel each other out in a majority vote!
    visited: set[int] = set()
    for seed in bm.faces:
        if seed.index in visited:
            continue
        q = deque([seed])
        visited.add(seed.index)
        comp_fs = []
        while q:
            cf = q.popleft()
            comp_fs.append(cf)
            for e in cf.edges:
                for nf in e.link_faces:
                    if nf.index not in visited:
                        visited.add(nf.index)
                        q.append(nf)
        bmesh.ops.recalc_face_normals(bm, faces=comp_fs)
        bm.normal_update()
        pts_e = [b2e(f.calc_center_median()) for f in comp_fs]
        xs = [p.x for p in pts_e]
        single_side = (min(xs) > 0.01) or (max(xs) < -0.01)
        comp_cx = sum(xs) / float(len(xs)) if xs else 0.0
        comp_cz = sum(p.z for p in pts_e) / float(len(pts_e)) if pts_e else 0.0
        inward_count = 0
        total_checked = 0
        for f, pe in zip(comp_fs, pts_e):
            ne = b2e(f.normal)
            if single_side:
                ref = Vector((pe.x - comp_cx, 0.0, pe.z - comp_cz))
            elif pe.y < pelv_e.y - 0.05:
                cx = 0.11 if pe.x >= 0.0 else -0.11
                ref = Vector((pe.x - cx, 0.0, pe.z - comp_cz))
            elif abs(pe.x) > 0.24:
                ref = Vector((0.0, 0.0, pe.z - comp_cz))
            else:
                ref = Vector((pe.x, 0.0, pe.z - comp_cz))
            if ref.length > 0.012:
                total_checked += 1
                if ne.dot(ref) < 0.0:
                    inward_count += 1
        if total_checked > 0 and inward_count > total_checked * 0.5:
            bmesh.ops.reverse_faces(bm, faces=comp_fs)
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


def gaussian_blur_2d_masked(arr: np.ndarray, mask: np.ndarray, sigma: float = 1.8) -> np.ndarray:
    """Separable pure-NumPy mask-aware Gaussian blur strictly inside UV islands (`mask > 0.5`),
    eliminating Cycles Monte Carlo AO speckle with ZERO dark-background edge bleeding!"""
    if sigma <= 0.1:
        return arr.copy()
    rad = max(1, int(math.ceil(sigma * 3.0)))
    xs = np.arange(-rad, rad + 1, dtype=np.float32)
    kern = np.exp(-0.5 * (xs / float(sigma)) ** 2)
    kern /= kern.sum()

    def conv_1d(img: np.ndarray, axis: int) -> np.ndarray:
        pad = [(0, 0)] * img.ndim
        pad[axis] = (rad, rad)
        padded = np.pad(img, pad, mode="edge")
        out = np.zeros_like(img, dtype=np.float32)
        for ki, w in enumerate(kern):
            sl = [slice(None)] * img.ndim
            sl[axis] = slice(ki, ki + img.shape[axis])
            out += padded[tuple(sl)] * float(w)
        return out

    m = (mask > 0.5).astype(np.float32)
    is_3d = arr.ndim == 3
    num = arr * (m[:, :, None] if is_3d else m)
    num = conv_1d(conv_1d(num, axis=1), axis=0)
    den = conv_1d(conv_1d(m, axis=1), axis=0)
    den_safe = np.maximum(den, 1e-5)
    blurred = num / (den_safe[:, :, None] if is_3d else den_safe)
    return np.where((m[:, :, None] if is_3d else m) > 0.5, blurred, arr)


def dilate_uv_islands(arr: np.ndarray, mask: np.ndarray, iters: int = 18) -> np.ndarray:
    """Clean morphological UV-island margin dilation propagating valid island edge texels outward
    across empty UV background so bilinear/mipmap filtering NEVER bleeds black/dark seam artifacts."""
    out = arr.astype(np.float32, copy=True)
    known = (mask > 0.5)
    offsets = ((-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1))
    is_3d = out.ndim == 3
    for _ in range(iters):
        if known.all():
            break
        acc = np.zeros_like(out, dtype=np.float32)
        cnt = np.zeros(known.shape, dtype=np.float32)
        for dy, dx in offsets:
            k_sh = np.roll(np.roll(known, dy, axis=0), dx, axis=1)
            if dy > 0:
                k_sh[:dy, :] = False
            elif dy < 0:
                k_sh[dy:, :] = False
            if dx > 0:
                k_sh[:, :dx] = False
            elif dx < 0:
                k_sh[:, dx:] = False
            v_sh = np.roll(np.roll(out, dy, axis=0), dx, axis=1)
            kf = k_sh.astype(np.float32)
            acc += v_sh * (kf[:, :, None] if is_3d else kf)
            cnt += kf
        fill = (~known) & (cnt > 0.0)
        if not fill.any():
            break
        if is_3d:
            out[fill] = acc[fill] / cnt[fill][:, None]
        else:
            out[fill] = acc[fill] / cnt[fill]
        known |= fill
    return out


def sanitize_tangent_normal_map(nrm_rgba: np.ndarray, mask: np.ndarray, iters: int = 18) -> np.ndarray:
    """Sanitizes a Cycles-baked tangent-space normal map: repairs any degenerate/inverted seam
    texels (`nz < 0.72` -> neutral `(0, 0, 1)`), renormalizes to unit length, and cleanly dilates
    across UV margins (ZERO corrupt `min=[1 0 0]` olive specks!)."""
    rgb = nrm_rgba[:, :, :3].astype(np.float32, copy=True)
    nx = rgb[:, :, 0] * 2.0 - 1.0
    ny = rgb[:, :, 1] * 2.0 - 1.0
    nz = rgb[:, :, 2] * 2.0 - 1.0
    nlen = np.sqrt(nx * nx + ny * ny + nz * nz)
    bad = (mask <= 0.5) | (nz < 0.72) | (nlen < 0.5)
    nx = np.where(bad, 0.0, nx / np.maximum(nlen, 1e-5))
    ny = np.where(bad, 0.0, ny / np.maximum(nlen, 1e-5))
    nz = np.where(bad, 1.0, nz / np.maximum(nlen, 1e-5))
    # Subtle micro-smoothing inside islands to eliminate harsh single-texel bake spikes
    clean_rgb = np.stack([nx * 0.5 + 0.5, ny * 0.5 + 0.5, nz * 0.5 + 0.5], axis=-1)
    valid_n = (mask > 0.5) & (~bad)
    clean_rgb = dilate_uv_islands(clean_rgb, valid_n.astype(np.float32), iters=iters)
    # Re-normalize after dilation so every texel stays a valid unit normal with Z >= 0.72
    nx2 = clean_rgb[:, :, 0] * 2.0 - 1.0
    ny2 = clean_rgb[:, :, 1] * 2.0 - 1.0
    nz2 = np.maximum(clean_rgb[:, :, 2] * 2.0 - 1.0, 0.72)
    nl2 = np.sqrt(nx2 * nx2 + ny2 * ny2 + nz2 * nz2)
    out = np.empty_like(nrm_rgba, dtype=np.float32)
    out[:, :, 0] = np.clip(0.5 + 0.5 * (nx2 / nl2), 0.0, 1.0)
    out[:, :, 1] = np.clip(0.5 + 0.5 * (ny2 / nl2), 0.0, 1.0)
    out[:, :, 2] = np.clip(0.5 + 0.5 * (nz2 / nl2), 0.0, 1.0)
    out[:, :, 3] = 1.0
    return out


def bake_uv_coverage_mask(obj: bpy.types.Object, res: int, uv_name: str = "UVMap") -> np.ndarray:
    """Rasters the exact `(res, res)` binary UV-island coverage mask via a 1-sample Blender EMIT
    bake with `margin = 0` so island-aware Gaussian smoothing & dilation never bleed background."""
    img_m = bpy.data.images.new(f"_tmp_mask_{obj.name}", width=res, height=res, alpha=False, float_buffer=False)
    img_m.colorspace_settings.name = "Non-Color"
    old_mats = list(obj.data.materials)
    saved_mat_idx = [p.material_index for p in obj.data.polygons]
    m_mat = bpy.data.materials.new(f"_tmp_mask_mat_{obj.name}")
    m_mat.use_nodes = True
    nt = m_mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    em = nt.nodes.new("ShaderNodeEmission")
    em.inputs["Color"].default_value = (1.0, 1.0, 1.0, 1.0)
    nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
    tn = nt.nodes.new("ShaderNodeTexImage")
    tn.image = img_m
    uvn = nt.nodes.new("ShaderNodeUVMap")
    uvn.uv_map = uv_name
    nt.links.new(uvn.outputs["UV"], tn.inputs["Vector"])
    nt.nodes.active = tn

    obj.data.materials.clear()
    obj.data.materials.append(m_mat)
    prev_margin = bpy.context.scene.render.bake.margin
    prev_samples = bpy.context.scene.cycles.samples
    bpy.context.scene.render.bake.margin = 0
    bpy.context.scene.cycles.samples = 1
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.bake(type="EMIT")

    buf = np.empty(res * res * 4, dtype=np.float32)
    img_m.pixels.foreach_get(buf)
    mask = (buf.reshape((res, res, 4))[:, :, 0] > 0.5).astype(np.float32)

    bpy.context.scene.render.bake.margin = prev_margin
    bpy.context.scene.cycles.samples = prev_samples
    obj.data.materials.clear()
    for om in old_mats:
        obj.data.materials.append(om)
    for p, mi in zip(obj.data.polygons, saved_mat_idx):
        p.material_index = mi
    bpy.data.materials.remove(m_mat)
    bpy.data.images.remove(img_m)
    return mask


def bake_clean_pbr_zone(
    zone_name: str,
    zone_objs: list[bpy.types.Object],
    hide_objs: list[bpy.types.Object],
    res: int = 1024,
    max_albedo_srgb: float = 0.77,
    ao_floor: float = 0.70,
    ao_sigma: float = 1.8,
    ao_samples: int = 36,
    ao_distance: float = 0.09,
    ao_only_local: bool = False,
) -> bpy.types.Object:
    """Clean, high-craft Cycles CPU zone baker that:
      - Preserves verified outward smooth vertex normals (NEVER scrambles normals with
        `recalc_face_normals` on open garments, clears custom split normals, `use_smooth = True`)
      - Unwraps with `area_weight = 1.0`, `angle_limit = 78 deg`, `island_margin = 0.008` so
        shoulders/chest/sleeves stay huge cohesive high-density islands (ZERO blocky squares!)
      - Enforces 100% strictly positive UV winding (`0/N` inverted tris)
      - Bakes high-sample Cycles AO (`ao_samples >= 32`) + mask-aware Gaussian smoothing inside
        UV islands + 18px morphological dilation + sanitized tangent-space normal map (`Z >= 0.72`)."""
    t0 = time.time()
    for o in zone_objs:
        bpy.context.view_layer.objects.active = o
        bpy.ops.object.select_all(action="DESELECT")
        o.select_set(True)
        for mod in list(o.modifiers):
            try:
                bpy.ops.object.modifier_apply(modifier=mod.name)
            except Exception:
                pass
        if o.data.has_custom_normals:
            bpy.ops.mesh.customdata_custom_splitnormals_clear()
        if not o.data.uv_layers:
            o.data.uv_layers.new(name="UVMap")
        else:
            o.data.uv_layers[0].name = "UVMap"
        for p in o.data.polygons:
            p.use_smooth = True
        o.data.update()

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    # Triangulate & enforce smooth vertex normals strictly BEFORE baking!
    bm = bmesh.new()
    bm.from_mesh(hero.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    for f in bm.faces:
        f.smooth = True
    for e in bm.edges:
        e.smooth = True
    bm.to_mesh(hero.data)
    bm.free()
    if hero.data.has_custom_normals:
        bpy.ops.mesh.customdata_custom_splitnormals_clear()
    hero.data.update()

    bake_uv = hero.data.uv_layers.new(name="BAKE_UV")
    hero.data.uv_layers.active = bake_uv
    bake_uv.active_render = True

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(
        angle_limit=math.radians(78.0),
        island_margin=0.008,
        area_weight=1.0,
        correct_aspect=True,
    )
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
        still_neg = sum(
            1 for f in bm.faces if len(f.loops) >= 3
            and (f.loops[1][uv_layer].uv[0] - f.loops[0][uv_layer].uv[0])
            * (f.loops[2][uv_layer].uv[1] - f.loops[0][uv_layer].uv[1])
            - (f.loops[1][uv_layer].uv[1] - f.loops[0][uv_layer].uv[1])
            * (f.loops[2][uv_layer].uv[0] - f.loops[0][uv_layer].uv[0]) < -1e-12
        )
        assert still_neg == 0, f"{zone_name}: {still_neg} negative UV tris remain!"
    bm.to_mesh(hero.data)
    bm.free()
    hero.data.update()

    # Tune all AmbientOcclusion nodes on zone materials for crisp, smooth, low-noise crevice AO
    for mat in hero.data.materials:
        if mat is None or not mat.use_nodes:
            continue
        for node in mat.node_tree.nodes:
            if node.type == "AMBIENT_OCCLUSION":
                node.samples = 32
                node.only_local = bool(ao_only_local)
                node.inputs["Distance"].default_value = float(ao_distance)

    for ho in hide_objs:
        ho.hide_render = True

    uv_mask = bake_uv_coverage_mask(hero, res=res, uv_name="BAKE_UV")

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
    bpy.context.scene.render.bake.margin = 0

    # 1. Albedo bake (high samples so procedural weave + subtle warm AO has zero noise)
    bpy.context.scene.cycles.samples = 12
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")
    alb = np.empty(res * res * 4, dtype=np.float32)
    img_albedo.pixels.foreach_get(alb)
    alb = alb.reshape((res, res, 4))
    # Luminance-preserving proportional bloom-safe clamp (never clips single channel to grey!)
    max_ch = np.max(alb[:, :, :3], axis=-1, keepdims=True)
    scale = np.where(max_ch > max_albedo_srgb, max_albedo_srgb / np.maximum(max_ch, 1e-6), 1.0)
    alb[:, :, :3] = np.clip(alb[:, :, :3] * scale, 0.0, max_albedo_srgb)
    alb[:, :, :3] = gaussian_blur_2d_masked(alb[:, :, :3], uv_mask, sigma=0.75)
    alb[:, :, :3] = dilate_uv_islands(alb[:, :, :3], uv_mask, iters=18)
    alb[:, :, 3] = 1.0
    img_albedo.pixels.foreach_set(alb.ravel())
    img_albedo.update()

    # 2. High-sample Cycles AO + Roughness + Metallic bake with mask-aware Gaussian AO smoothing!
    bpy.context.scene.cycles.samples = int(max(32, ao_samples))
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")
    orm = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm)
    orm = orm.reshape((res, res, 4))
    ao_sm = gaussian_blur_2d_masked(orm[:, :, 0], uv_mask, sigma=ao_sigma)
    orm[:, :, 0] = np.clip(ao_floor + (1.0 - ao_floor) * ao_sm, ao_floor, 1.0)
    orm[:, :, 1] = np.clip(orm[:, :, 1], 0.04, 0.98)
    orm[:, :, 2] = np.clip(orm[:, :, 2], 0.0, 0.95)
    orm[:, :, :3] = dilate_uv_islands(orm[:, :, :3], uv_mask, iters=18)
    orm[:, :, 3] = 1.0
    img_orm.pixels.foreach_set(orm.ravel())
    img_orm.update()

    # 3. Clean tangent-space normal bake + sanitizer (zero corrupt `Z=0` olive seam specks!)
    bpy.context.scene.cycles.samples = 8
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")
    nrm = np.empty(res * res * 4, dtype=np.float32)
    img_normal.pixels.foreach_get(nrm)
    nrm = sanitize_tangent_normal_map(nrm.reshape((res, res, 4)), uv_mask, iters=18)
    img_normal.pixels.foreach_set(nrm.ravel())
    img_normal.update()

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
    nrm_map.inputs["Strength"].default_value = 0.85
    nt.links.new(n_nrm.outputs["Color"], nrm_map.inputs["Color"])
    nt.links.new(nrm_map.outputs["Normal"], bsdf.inputs["Normal"])

    hero.data.materials.clear()
    hero.data.materials.append(bmat)

    for ho in hide_objs:
        ho.hide_render = False

    print(
        f"    [BAKED CLEAN] {zone_name}: {len(hero.data.polygons)} tris @ {res}px "
        f"(ao_floor={ao_floor:.2f}, sigma={ao_sigma:.1f}) in {time.time() - t0:.1f}s"
    )
    return hero


# ---------------------------------------------------------------------------
# 2. Adult Echani Female Warrior MPFB2 Anatomy & Poised Martial Rest A-Pose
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


def create_brianna_mpfb_actor() -> tuple[bpy.types.Object, bpy.types.Object]:
    """Creates Brianna (The Handmaiden)'s athletic adult Echani female CC0 MPFB2 base (~24-26yo,
    tall lithe martial build `1.720 m`, defined cheekbones, strong poised jawline, calm focused
    orbital depth, subtle 5-8% real-human asymmetry) rigged to MPFB2 `game_engine`."""
    md = TargetService.get_default_macro_info_dict()
    md["gender"] = 0.02       # Adult female
    md["age"] = 0.50          # ~25yo prime Echani warrior (0.50 = 25yo adult)
    md["muscle"] = 0.58       # Athletic Echani martial tone (strong clavicles, shoulders, arms)
    md["weight"] = 0.41       # Lean, agile martial artist silhouette
    md["height"] = 0.56       # Tall lithe 7.5H proportions (scaled cleanly to 1.720 m)
    md["proportions"] = 0.54
    md["cupsize"] = 0.46
    md["firmness"] = 0.62
    md["race"] = {"caucasian": 0.96, "asian": 0.04, "african": 0.00}

    human = HumanService.create_human(macro_detail_dict=md, mask_helpers=True, feet_on_ground=True)

    targets = [
        # Sculpted Echani cheekbones, refined oval-heart warrior facial structure
        ("cheek/l-cheek-bones-incr", 0.28),
        ("cheek/r-cheek-bones-incr", 0.28),
        ("cheek/l-cheek-volume-decr", 0.14),
        ("cheek/r-cheek-volume-decr", 0.14),
        ("head/head-oval", 0.12),
        # Calm focused recessed orbital depth with relaxed upper eyelid over top ~24% of iris
        ("eyes/l-eye-eyefold-down", 0.26),
        ("eyes/r-eye-eyefold-down", 0.26),
        ("eyes/l-eye-height1-decr", 0.34),
        ("eyes/r-eye-height1-decr", 0.34),
        ("eyes/l-eye-height2-decr", 0.26),
        ("eyes/r-eye-height2-decr", 0.26),
        ("eyes/l-eye-push1-in", 0.24),
        ("eyes/r-eye-push1-in", 0.24),
        ("eyes/l-eye-scale-decr", 0.06),
        ("eyes/r-eye-scale-decr", 0.06),
        # Straight regal Echani nose bridge & refined tip
        ("nose/nose-width1-decr", 0.16),
        ("nose/nose-flaring-decr", 0.12),
        ("nose/nose-point-up", 0.06),
        # Sculpted Cupid's bow, philtrum & composed closed resolute expression
        ("mouth/mouth-cupidsbow-incr", 0.18),
        ("mouth/mouth-philtrum-volume-incr", 0.14),
        ("mouth/mouth-angles-up", 0.08),
        ("mouth/mouth-scale-vert-decr", 0.16),
        ("mouth/mouth-upperlip-middle-down", 0.10),
        ("mouth/mouth-lowerlip-middle-up", 0.14),
        ("mouth/mouth-lowerlip-volume-incr", 0.06),
        ("mouth/mouth-upperlip-volume-incr", 0.05),
        # Defined resolute Echani jaw & chin
        ("chin/chin-width-decr", 0.08),
        ("chin/chin-prominent-incr", 0.12),
        # Subtle real-human asymmetry (5-8%) defeating sterile CG mirror symmetry
        ("asym/asym-cheek-1-l", 0.06),
        ("asym/asym-eye-2-r", 0.05),
        ("asym/asym-mouth-1-l", 0.05),
        ("asym/asym-jaw-1-r", 0.06),
        ("asym/asym-ear-1-l", 0.05),
    ]
    for t_name, t_w in targets:
        apply_mpfb_target(human, t_name, t_w)

    bpy.context.view_layer.update()
    rig = HumanService.add_builtin_rig(human, "game_engine", import_weights=True)
    return human, rig


def pose_mpfb_echani_apose(rig: bpy.types.Object) -> None:
    """Poses Brianna into a poised, upright KOTOR II `s_female02` / `P_Handmaiden` compatible rest
    A-pose with DEAD-LEVEL horizontal gaze and athletic martial stance."""
    aim_bone_e(rig, "thigh_l", (0.085, -0.996, -0.014))
    aim_bone_e(rig, "calf_l",  (0.032, -0.999, -0.028))
    aim_bone_e(rig, "thigh_r", (-0.085, -0.996, -0.014))
    aim_bone_e(rig, "calf_r",  (-0.032, -0.999, -0.028))

    aim_bone_e(rig, "spine_01", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_02", (0.0, 1.0, 0.0))
    aim_bone_e(rig, "spine_03", (0.0, 1.0, 0.0))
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

    curl_fingers(rig, "l", 16.0)
    curl_fingers(rig, "r", 16.0)
    bpy.context.view_layer.update()


# ---------------------------------------------------------------------------
# 3. Pale Athletic Echani Three-Zone Vascular Dermal PBR + Cycles CPU Bake
# ---------------------------------------------------------------------------

def paint_echani_dermal_zones(
    human_obj: bpy.types.Object,
    head_e: Vector,
    neck_e: Vector,
) -> None:
    """Paints a 3D-landmark vertex color attribute (`DermalZones`) on Brianna's uncut MPFB2 head,
    neck & hands so Cycles CPU bakes realistic pale Echani living skin:
      - R = T-zone / lips / lower-lid tear-rim mask (`roughness 0.40-0.46`)
      - G = Subtle cool-rose vascular flush (cheeks, nose bridge, ears, lips -- polar cold-air life!)
      - B = Matte cool silver-ash scalp under-cap mask strictly behind feathered `short02` hairline!
      - A = Brow & scalp root higher-roughness zone (`0.74-0.80`)"""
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
    # Keep silver-ash scalp under-cap strictly recessed behind `short02` forehead bangs so her
    # living forehead skin below the bangs stays 100% clean porcelain with ZERO grey halo!
    y_hair = chin_y + 0.858 * head_h

    def g2(dx: float, dy: float, sx: float, sy: float) -> float:
        return math.exp(-0.5 * ((dx / sx) ** 2 + (dy / sy) ** 2))

    for idx, v in enumerate(mesh.vertices):
        p = b2e(v.co)
        if p.y < neck_e.y - 0.08:
            col_attr.data[idx].color = (0.12, 0.18, 0.0, 0.10)
            continue

        ax = abs(p.x)
        in_front = max(0.0, min(1.0, (p.z - 0.015) / 0.055))

        t_fore = g2(ax, p.y - y_fore, 0.034, 0.028) * in_front * 0.72
        t_nose = g2(ax, p.y - (y_nose + 0.012), 0.015, 0.032) * in_front * 0.90
        t_lips = g2(ax, p.y - y_lips, 0.026, 0.012) * in_front * 0.94
        t_chin = g2(ax, p.y - (chin_y + 0.030), 0.020, 0.015) * in_front * 0.48
        t_tear = g2(ax - 0.031, p.y - (y_eye - 0.008), 0.015, 0.007) * in_front * 0.80
        r_tzone = max(t_fore, t_nose, t_lips, t_chin, t_tear)

        # Delicate healthy polar-air rosy flush on cheeks, lateral masseter, nose tip, ears & lips
        eye_excl = 1.0 - 0.95 * g2(ax - 0.031, p.y - y_eye, 0.020, 0.016)
        side_cheek = max(0.0, min(1.0, (p.z + 0.010) / 0.065))
        v_cheek = g2(ax - 0.046, p.y - (y_nose - 0.004), 0.028, 0.022) * in_front * 0.58 * eye_excl
        v_lat_cheek = g2(ax - 0.058, p.y - (y_nose - 0.026), 0.026, 0.028) * side_cheek * 0.34 * eye_excl
        v_nose = g2(ax, p.y - y_nose, 0.015, 0.014) * in_front * 0.42
        v_lips = g2(ax, p.y - y_lips, 0.027, 0.012) * in_front * 1.18
        v_ear = g2(ax - 0.072, p.y - (y_eye - 0.015), 0.016, 0.028) * (1.0 - in_front * 0.6) * 0.55
        g_vasc = max(v_cheek, v_lat_cheek, v_nose, v_lips, v_ear)

        # Matte cool silver-ash scalp under-cap strictly BEHIND `short02`'s feathered hairline!
        hairline_y = y_hair - 0.014 * max(0.0, (ax - 0.042) / 0.032)
        is_back = max(0.0, min(1.0, (-0.006 - p.z) / 0.036))
        is_top = max(0.0, min(1.0, (p.y - hairline_y) / 0.024))
        is_back_nape = is_back * max(0.0, min(1.0, (p.y - (chin_y + 0.046)) / 0.038))
        is_temple_hair = (
            max(0.0, min(1.0, (ax - 0.062) / 0.016))
            * max(0.0, min(1.0, (0.002 - p.z) / 0.024))
            * max(0.0, min(1.0, (p.y - (y_eye + 0.016)) / 0.034))
        )
        ear_keep = g2(ax - 0.075, p.y - (y_eye - 0.015), 0.017, 0.038)
        b_scalp = max(0.0, min(1.0, max(is_top, is_back_nape, is_temple_hair) * (1.0 - ear_keep * 0.98)))

        a_brow = g2(ax - 0.031, p.y - y_brow, 0.024, 0.010) * in_front * 0.88
        a_hirough = max(a_brow, b_scalp * 0.92)

        col_attr.data[idx].color = (
            max(0.0, min(1.0, r_tzone)),
            max(0.0, min(1.0, g_vasc)),
            max(0.0, min(1.0, b_scalp)),
            max(0.0, min(1.0, a_hirough)),
        )


def prepare_warm_porcelain_skin_image(skin_tex_path: Path, tmp_dir: Path) -> bpy.types.Image:
    """Pre-filters CC0 `young_lightskinned_female_diffuse.png` to neutralize the faint baked
    cool olive-grey shadow cast on MakeHuman's lower cheek/masseter/jawline while keeping 100%
    natural pore micro-variation and lip/nostril tone."""
    src = load_image_topdown_rgba(skin_tex_path)
    rgb = src[:, :, :3].astype(np.float32, copy=True)
    h, w, _ = rgb.shape
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = (xx + 0.5) / float(w)
    # Neutralize olive-grey dips specifically on the face/neck UV island (`u > 0.58`) where
    # red-vs-green warmth drops on darker lower-cheek/masseter studio-shadow pixels
    r, g, b = rgb[:, :, 0], rgb[:, :, 1], rgb[:, :, 2]
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    warmth = r - g
    # Identify skin-tone pixels on face island that lean cool/olive (`warmth < 0.095` & mid-lum)
    face_island = (u > 0.58).astype(np.float32)
    olive_t = np.clip((0.105 - warmth) / 0.085, 0.0, 1.0) * np.clip((lum - 0.32) / 0.22, 0.0, 1.0) * np.clip((0.82 - lum) / 0.18, 0.0, 1.0)
    fix_w = face_island * olive_t * 0.52
    target_r = np.maximum(r, lum * 1.09 + 0.045)
    target_g = np.maximum(g, lum * 0.99 + 0.012)
    target_b = np.maximum(b, lum * 0.96 + 0.008)
    rgb[:, :, 0] = np.clip(r * (1.0 - fix_w) + target_r * fix_w, 0.0, 0.96)
    rgb[:, :, 1] = np.clip(g * (1.0 - fix_w) + target_g * fix_w, 0.0, 0.92)
    rgb[:, :, 2] = np.clip(b * (1.0 - fix_w) + target_b * fix_w, 0.0, 0.90)
    out_u8 = np.concatenate([
        np.clip(np.rint(rgb * 255.0), 0, 255).astype(np.uint8),
        np.full((h, w, 1), 255, dtype=np.uint8),
    ], axis=-1)
    return save_np_png_and_load("Brianna_CleanBaseSkin", out_u8, tmp_dir, non_color=False)


def build_echani_dermal_shader_for_bake(skin_tex_path: Path, tmp_dir: Path) -> bpy.types.Material:
    """Builds Brianna's living pale athletic Echani three-zone dermal shader reading `DermalZones`
    + olive-neutralized CC0 `young_caucasian_female` base skin + fine dermal pores & local AO."""
    mat = bpy.data.materials.new("Brianna_EchaniDermalBakeMat")
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    uv_n = nt.nodes.new("ShaderNodeUVMap")
    uv_n.uv_map = "UVMap"
    im_skin = prepare_warm_porcelain_skin_image(skin_tex_path, tmp_dir)
    tex_skin = nt.nodes.new("ShaderNodeTexImage")
    tex_skin.image = im_skin
    nt.links.new(uv_n.outputs["UV"], tex_skin.inputs["Vector"])

    # Fair cool-porcelain athletic Echani complexion calibrated cleanly inside sRGB [0.46..0.76]
    # so ZERO single-channel clipping turns cheekbones bright flat white vs olive-grey lower jaw!
    hsv = nt.nodes.new("ShaderNodeHueSaturation")
    hsv.inputs["Hue"].default_value = 0.502
    hsv.inputs["Saturation"].default_value = 0.82
    hsv.inputs["Value"].default_value = 0.80
    nt.links.new(tex_skin.outputs["Color"], hsv.inputs["Color"])

    # Subtle warm-alabaster Echani undertone (living porcelain warmth, zero cool olive cast!)
    echani_mul = nt.nodes.new("ShaderNodeMix")
    echani_mul.data_type = "RGBA"
    echani_mul.blend_type = "MULTIPLY"
    echani_mul.inputs["Factor"].default_value = 0.34
    nt.links.new(hsv.outputs["Color"], echani_mul.inputs["A"])
    echani_mul.inputs["B"].default_value = (*srgb_to_lin((0.99, 0.92, 0.91)), 1.0)

    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "DermalZones"
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(attr.outputs["Color"], sep.inputs["Color"])

    # Living rose-peach polar-air vascular blush on cheeks/lateral cheek/nose/ears/lips!
    vasc_mix = nt.nodes.new("ShaderNodeMix")
    vasc_mix.data_type = "RGBA"
    vasc_mix.blend_type = "MULTIPLY"
    vasc_fac = nt.nodes.new("ShaderNodeMath")
    vasc_fac.operation = "MULTIPLY"
    vasc_fac.inputs[1].default_value = 0.24
    nt.links.new(sep.outputs["Green"], vasc_fac.inputs[0])
    nt.links.new(vasc_fac.outputs[0], vasc_mix.inputs["Factor"])
    nt.links.new(echani_mul.outputs["Result"], vasc_mix.inputs["A"])
    vasc_mix.inputs["B"].default_value = (*srgb_to_lin((0.98, 0.75, 0.74)), 1.0)

    # Seamless cool silver-ash scalp under-cap beneath `short02` silver-white hair cards!
    scalp_mix = nt.nodes.new("ShaderNodeMix")
    scalp_mix.data_type = "RGBA"
    scalp_mix.blend_type = "MIX"
    scalp_fac = nt.nodes.new("ShaderNodeMath")
    scalp_fac.operation = "MULTIPLY"
    scalp_fac.inputs[1].default_value = 0.88
    nt.links.new(sep.outputs["Blue"], scalp_fac.inputs[0])
    nt.links.new(scalp_fac.outputs[0], scalp_mix.inputs["Factor"])
    nt.links.new(vasc_mix.outputs["Result"], scalp_mix.inputs["A"])
    scalp_mix.inputs["B"].default_value = (*srgb_to_lin((0.52, 0.54, 0.58)), 1.0)

    # Tight local warm-rose dermal crevice AO strictly in nostrils/ear concha/eyelid crease
    # (`only_local = True`, `samples = 32`, `Distance = 0.026` -> ZERO olive-grey cheek/jaw dip!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 32
    ao.only_local = True
    ao.inputs["Distance"].default_value = 0.026

    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    ao_crev_fac = nt.nodes.new("ShaderNodeMath")
    ao_crev_fac.operation = "MULTIPLY"
    ao_crev_fac.use_clamp = True
    ao_crev_fac.inputs[1].default_value = 0.09
    nt.links.new(inv_ao.outputs[0], ao_crev_fac.inputs[0])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.68, 0.49, 0.46)), 1.0)
    nt.links.new(ao_crev_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(scalp_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Per-zone dermal roughness: T-zone/lips = 0.42, cheeks/neck/hands = 0.55-0.63, brow/scalp = 0.76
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

    img_alb = mk_img("Brianna_Skin_Albedo", False)
    img_orm = mk_img("Brianna_Skin_ORM", True)
    img_nrm = mk_img("Brianna_Skin_Normal", True)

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
    if human_obj.data.has_custom_normals:
        bpy.ops.mesh.customdata_custom_splitnormals_clear()

    uv_mask = bake_uv_coverage_mask(human_obj, res=res, uv_name="UVMap")
    bpy.context.scene.render.bake.margin = 0

    bpy.context.scene.cycles.samples = 12
    prep_target(img_alb, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")
    px = np.empty(res * res * 4, dtype=np.float32)
    img_alb.pixels.foreach_get(px)
    px = px.reshape((res, res, 4))
    # Luminance-preserving proportional soft clamp (`<= 0.77`) so cheekbones never hard-clip red
    # into a harsh olive-grey lower-jaw contour ring!
    max_ch = np.max(px[:, :, :3], axis=-1, keepdims=True)
    scale = np.where(max_ch > 0.77, 0.77 / np.maximum(max_ch, 1e-6), 1.0)
    px[:, :, :3] = np.clip(px[:, :, :3] * scale, 0.0, 0.77)
    px[:, :, :3] = gaussian_blur_2d_masked(px[:, :, :3], uv_mask, sigma=0.70)
    px[:, :, :3] = dilate_uv_islands(px[:, :, :3], uv_mask, iters=18)
    px[:, :, 3] = 1.0
    img_alb.pixels.foreach_set(px.ravel())
    img_alb.update()

    bpy.context.scene.cycles.samples = 36
    prep_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")
    orm_px = np.empty(res * res * 4, dtype=np.float32)
    img_orm.pixels.foreach_get(orm_px)
    orm_px = orm_px.reshape((res, res, 4))
    # Mask-aware Gaussian smoothing (`sigma = 2.0 px`) + clean dermal AO floor `>= 0.78`!
    ao_sm = gaussian_blur_2d_masked(orm_px[:, :, 0], uv_mask, sigma=2.0)
    orm_px[:, :, 0] = np.clip(0.78 + 0.22 * ao_sm, 0.78, 1.0)
    orm_px[:, :, 1] = np.clip(orm_px[:, :, 1], 0.38, 0.84)
    orm_px[:, :, 2] = 0.0
    orm_px[:, :, :3] = dilate_uv_islands(orm_px[:, :, :3], uv_mask, iters=18)
    orm_px[:, :, 3] = 1.0
    img_orm.pixels.foreach_set(orm_px.ravel())
    img_orm.update()

    bpy.context.scene.cycles.samples = 8
    prep_target(img_nrm, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")
    nrm_px = np.empty(res * res * 4, dtype=np.float32)
    img_nrm.pixels.foreach_get(nrm_px)
    nrm_px = sanitize_tangent_normal_map(nrm_px.reshape((res, res, 4)), uv_mask, iters=18)
    img_nrm.pixels.foreach_set(nrm_px.ravel())
    img_nrm.update()

    for im in (img_alb, img_orm, img_nrm):
        im.pack()

    if "DermalZones" in human_obj.data.color_attributes:
        human_obj.data.color_attributes.remove(human_obj.data.color_attributes["DermalZones"])

    bmat = bpy.data.materials.new("Brianna_Skin_BakedPBR")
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
    print(f"    [BAKED] Brianna_Skin_Uncut: {len(human_obj.data.polygons)} tris @ {res}px in {time.time() - t0:.1f}s")
    return human_obj


# ---------------------------------------------------------------------------
# 4. Living Echani Icy Silver-Blue Eyes, MASK Brows/Lashes & Cropped Silver Hair
# ---------------------------------------------------------------------------

def build_living_echani_eyes(
    eyes_obj: bpy.types.Object,
    tmp_dir: Path,
    tex_size: int = 512,
) -> bpy.types.Object:
    """Rebuilds clean, positive-UV spherical eye globes recessed cleanly behind the brow & upper
    eyelids, textured with Brianna's iconic piercing Echani glacial silver-blue / grey irises:
      - Warm ivory-grey living sclera (never `#FFFFFF`)
      - Luminous glacial silver-blue/steel-grey radial fibrous iris + deep slate limbal ring
      - Baked upper-eyelid ambient shadow band across top 28% of visible sclera & iris
      - Physical glossy cornea (`roughness = 0.08`, `metallic = 0.0`, ZERO painted catchlights!)"""
    verts = [v.co.copy() for v in eyes_obj.data.vertices]
    l_vs = [p for p in verts if p.x > 0.0]
    r_vs = [p for p in verts if p.x <= 0.0]
    assert l_vs and r_vs, "MPFB2 high-poly eyes missing left/right globes"
    c_l = sum(l_vs, Vector((0.0, 0.0, 0.0))) / float(len(l_vs)) + Vector((0.0, 0.0026, 0.0))
    c_r = sum(r_vs, Vector((0.0, 0.0, 0.0))) / float(len(r_vs)) + Vector((0.0, 0.0026, 0.0))
    rad_l = max((p - (c_l - Vector((0.0, 0.0026, 0.0)))).length for p in l_vs)
    rad_r = max((p - (c_r - Vector((0.0, 0.0026, 0.0)))).length for p in r_vs)
    rad = max(0.0110, min(0.0124, 0.5 * (rad_l + rad_r) * 0.96))

    bm = bmesh.new()
    uv = bm.loops.layers.uv.new("UVMap")
    n_rings = 10
    n_segs = 20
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

    neg_e = 0
    for f in bm.faces:
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
            neg_e += 1
    assert neg_e == 0, f"Eyes have {neg_e} negative UV tris!"

    new_mesh = bpy.data.meshes.new("Brianna_EyesMesh")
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

    r_pupil = 0.030
    r_iris = 0.100
    r_limbal = 0.084

    sclera_r = 0.65 + 0.05 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_g = 0.61 - 0.03 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    sclera_b = 0.60 - 0.04 * np.clip((r - r_iris) / 0.18, 0.0, 1.0)
    rgb = np.stack([sclera_r, sclera_g, sclera_b], axis=-1)

    # Signature piercing Echani glacial silver-blue / pale steel-grey iris with crisp radial fibers
    rng = np.random.default_rng(262454)
    fibers = (
        0.50
        + 0.26 * np.sin(ang * 44.0 + 1.4 * np.sin(r * 120.0))
        + 0.16 * np.cos(ang * 79.0 - 0.9 * np.cos(r * 90.0))
        + 0.08 * rng.standard_normal((S, S)).astype(np.float32) * 0.25
    )
    fibers = np.clip(fibers, 0.0, 1.0)
    iris_t = np.clip((r - r_pupil) / max(r_iris - r_pupil, 1e-4), 0.0, 1.0)
    # Subtle warm silver-amber peripupillary ring fading into luminous steel-blue/silver outer iris
    inner_ring = np.exp(-((iris_t - 0.18) / 0.16) ** 2) * 0.12
    iris_col = np.stack([
        0.24 + 0.24 * fibers * (1.0 - 0.35 * iris_t) + inner_ring * 0.70,
        0.31 + 0.27 * fibers * (1.0 - 0.32 * iris_t) + inner_ring * 0.55,
        0.38 + 0.30 * fibers * (1.0 - 0.28 * iris_t),
    ], axis=-1)

    # Crisp dark cool-slate limbal ring along outer 16% of iris
    limbal = np.clip((r - r_limbal) / max(r_iris - r_limbal, 1e-4), 0.0, 1.0)
    iris_col *= (1.0 - 0.70 * limbal * limbal)[:, :, None]

    iris_mask = np.clip((r_iris + 0.005 - r) / 0.010, 0.0, 1.0)
    pupil_mask = np.clip((r_pupil + 0.004 - r) / 0.008, 0.0, 1.0)
    rgb = rgb * (1.0 - iris_mask[:, :, None]) + iris_col * iris_mask[:, :, None]
    rgb = rgb * (1.0 - pupil_mask[:, :, None]) + np.array([0.016, 0.018, 0.022], dtype=np.float32) * pupil_mask[:, :, None]

    # Baked natural upper-eyelid ambient shadow band across top ~35% of visible sclera & iris!
    lid_sh = np.clip((dv + 0.006) / 0.068, 0.0, 1.0)
    lid_sh = lid_sh * lid_sh * (3.0 - 2.0 * lid_sh)
    lwr_sh = np.clip((-dv - 0.062) / 0.048, 0.0, 1.0) * 0.26
    shadow_mul = np.clip(1.0 - lid_sh * 0.56 - lwr_sh, 0.38, 1.0)
    rgb *= shadow_mul[:, :, None]

    alb_u8 = np.concatenate([
        np.clip(np.rint(rgb * 255.0), 0.0, 198.0).astype(np.uint8),
        np.full((S, S, 1), 255, dtype=np.uint8),
    ], axis=-1)
    rough = 0.14 - 0.06 * iris_mask
    orm_u8 = np.stack([
        np.clip(np.rint(shadow_mul * 255.0), 112, 255).astype(np.uint8),
        np.clip(np.rint(rough * 255.0), 18, 42).astype(np.uint8),
        np.zeros((S, S), dtype=np.uint8),
        np.full((S, S), 255, dtype=np.uint8),
    ], axis=-1)

    # Synthesize subtle anatomical cornea/iris micro-relief normal map (radial iris crypt fibers +
    # limbal ring contour + delicate conjunctiva grain) for full Entry #153 PBR fidelity!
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

    im_alb = save_np_png_and_load("Brianna_Eyes_Albedo", alb_u8, tmp_dir, non_color=False)
    im_orm = save_np_png_and_load("Brianna_Eyes_ORM", orm_u8, tmp_dir, non_color=True)
    im_nrm = save_np_png_and_load("Brianna_Eyes_Normal", eye_nrm_u8, tmp_dir, non_color=True)

    mat = bpy.data.materials.new("Brianna_Eyes_PBR")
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
    eyes_obj.name = "Brianna_Eyes"
    return eyes_obj


def build_alpha_mask_material(
    name: str,
    rgba_u8: np.ndarray,
    orm_u8: np.ndarray,
    tmp_dir: Path,
    alpha_cutoff: float = 0.45,
    double_sided: bool = True,
    nrm_u8: np.ndarray | None = None,
) -> bpy.types.Material:
    """Creates a clean glTF 2.0 `alphaMode: MASK` (`alphaCutoff: 0.45`, `doubleSided: true`)
    PBR material with `occlusionTexture` and optional directional hair-strand normal map."""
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


def process_echani_silver_hair(
    hair_obj: bpy.types.Object,
    head_e: Vector,
    tmp_dir: Path,
) -> bpy.types.Object:
    """Upgrades CC0 `short02` (`3,344` UNCUT tris, `0` inverted UVs!) into Brianna's iconic
    KOTOR II cropped silver-white / pearl-platinum Echani Handmaiden haircut:
      - Full `1024x1024` single-atlas luminous silver-white strands (`sRGB 0.44..0.76`, bloom-safe,
        rich cool silver-slate root depth so individual cropped strands read crisply!)
      - Preserves `short02_normal.png` directional hair-strand normal map at `1024x1024`
      - Natural matte-satin brushed hair roughness (`0.60..0.74`, zero plastic sheen!)
      - Strict `alphaMode: "MASK"`, `alphaCutoff: 0.45`, `doubleSided: true`."""
    h_dir = mpfb_asset_dir("hair", "short02")
    src = resize_bilinear(load_image_topdown_rgba(h_dir / "short02_diffuse.png"), 1024, 1024)
    nrm_src = resize_bilinear(load_image_topdown_rgba(h_dir / "short02_normal.png"), 1024, 1024)

    r, g, b, a = src[:, :, 0], src[:, :, 1], src[:, :, 2], src[:, :, 3]
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    # Normalize internal strand luminance contrast across actual hair pixels (`a > 0.2`)
    valid = lum[a > 0.20]
    lo = float(np.percentile(valid, 5)) if len(valid) else 0.10
    hi = float(np.percentile(valid, 95)) if len(valid) else 0.65
    strand_t = np.clip((lum - lo) / max(hi - lo, 0.08), 0.0, 1.0)

    # Luminous Echani silver-white / pale pearl-platinum with cool silver-slate root contrast
    hair_rgb = np.stack([
        0.44 + 0.31 * strand_t,
        0.45 + 0.31 * strand_t,
        0.49 + 0.29 * strand_t,
    ], axis=-1)
    # Crisp feathered strand alpha calibrated specifically for `alphaCutoff = 0.45`!
    alpha_adj = np.clip((a ** 0.58) * 1.24, 0.0, 1.0)
    rgba_f = np.concatenate([np.clip(hair_rgb, 0.0, 0.78), alpha_adj[:, :, None]], axis=-1)
    alb_u8 = np.clip(np.rint(rgba_f * 255.0), 0.0, 255.0).astype(np.uint8)

    ao_h = np.clip(0.56 + 0.40 * strand_t, 0.56, 0.96)
    rough_h = np.clip(0.74 - 0.14 * strand_t, 0.60, 0.74)
    orm_u8 = np.stack([
        np.clip(np.rint(ao_h * 255.0), 140, 248).astype(np.uint8),
        np.clip(np.rint(rough_h * 255.0), 152, 192).astype(np.uint8),
        np.zeros((1024, 1024), dtype=np.uint8),
        np.full((1024, 1024), 255, dtype=np.uint8),
    ], axis=-1)

    nrm_u8 = np.clip(np.rint(nrm_src * 255.0), 0.0, 255.0).astype(np.uint8)
    nrm_u8[:, :, 3] = 255

    bm = bmesh.new()
    bm.from_mesh(hair_obj.data)
    # Nestle the front-most cropped bang tips 2.5 mm closer to the upper forehead so zero harsh
    # shadow slot forms between the bangs and forehead skin!
    for v in bm.verts:
        pe = b2e(v.co)
        if pe.z > 0.068 and pe.y < head_e.y + 0.118 and abs(pe.x) < 0.065:
            t_f = max(0.0, min(1.0, (pe.z - 0.068) / 0.028))
            pe.z -= 0.0028 * t_f
            v.co = e2b(pe.x, pe.y, pe.z)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    uv = bm.loops.layers.uv.active
    assert uv is not None, "short02 missing UVMap"
    neg_h = 0
    for f in bm.faces:
        f.smooth = True
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
            neg_h += 1
    assert neg_h == 0, f"short02 hair has {neg_h} inverted UVs!"
    bm.to_mesh(hair_obj.data)
    bm.free()
    hair_obj.data.update()

    mat = build_alpha_mask_material(
        "Brianna_SilverHair_MASK", alb_u8, orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=nrm_u8,
    )
    hair_obj.data.materials.clear()
    hair_obj.data.materials.append(mat)
    hair_obj.name = "Brianna_Hair"

    # Blend 30% radial skull normal so cropped hair strands shade softly & cohesively in Rembrandt light!
    head_c_b = e2b(head_e.x, head_e.y + 0.06, head_e.z - 0.01)
    custom_nrms = []
    for p in hair_obj.data.polygons:
        p.use_smooth = True
        for li in p.loop_indices:
            vi = hair_obj.data.loops[li].vertex_index
            v_co = hair_obj.data.vertices[vi].co
            rad_n = (v_co - head_c_b).normalized()
            orig_n = hair_obj.data.vertices[vi].normal
            custom_nrms.append((orig_n * 0.72 + rad_n * 0.28).normalized())
    hair_obj.data.normals_split_custom_set(custom_nrms)
    hair_obj.data.update()
    return hair_obj


def process_echani_brows_and_lashes(
    brow_obj: bpy.types.Object,
    lash_obj: bpy.types.Object,
    tmp_dir: Path,
) -> tuple[bpy.types.Object, bpy.types.Object]:
    """Prepares crisp 3D alpha-cutout (`MASK`, `0.45`, `doubleSided: true`) natural Echani
    pale ash-silver eyebrows & soft slate-charcoal eyelashes with `0.0%` inverted UVs."""
    brow_src_p = mpfb_asset_dir("eyebrows", "eyebrow002") / "eyebrow002.png"
    b_src = resize_bilinear(load_image_topdown_rgba(brow_src_p), 512, 512)
    # Natural pale cool ash-silver Echani eyebrows harmonizing smoothly with silver-white hair!
    b_rgb = np.stack([
        np.full((512, 512), 0.43, dtype=np.float32),
        np.full((512, 512), 0.44, dtype=np.float32),
        np.full((512, 512), 0.47, dtype=np.float32),
    ], axis=-1)
    b_alpha = np.clip((b_src[:, :, 3:4] ** 0.40) * 1.62, 0.0, 1.0)
    b_alb_u8 = np.clip(np.rint(np.concatenate([b_rgb, b_alpha], axis=-1) * 255.0), 0.0, 255.0).astype(np.uint8)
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
    for f in bm_b.faces:
        f.smooth = True
    bm_b.to_mesh(brow_obj.data)
    bm_b.free()
    brow_obj.data.update()
    brow_mat = build_alpha_mask_material(
        "Brianna_Eyebrows_MASK", b_alb_u8, b_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=b_nrm_u8,
    )
    brow_obj.data.materials.clear()
    brow_obj.data.materials.append(brow_mat)
    brow_obj.name = "Brianna_Eyebrows"

    lash_src_p = mpfb_asset_dir("eyelashes", "eyelashes02") / "eyelashes02.png"
    l_src = load_image_topdown_rgba(lash_src_p)
    l_rgb = np.stack([
        np.full(l_src.shape[:2], 0.16, dtype=np.float32),
        np.full(l_src.shape[:2], 0.17, dtype=np.float32),
        np.full(l_src.shape[:2], 0.20, dtype=np.float32),
    ], axis=-1)
    l_rgba = np.concatenate([l_rgb, np.clip((l_src[:, :, 3:4] ** 0.50) * 1.48, 0.0, 1.0)], axis=-1)
    l_atlas = pack_dual_flipped_atlas_and_fix_uvs(lash_obj, l_rgba, out_size=512)
    l_alb_u8 = np.clip(np.rint(l_atlas * 255.0), 0.0, 255.0).astype(np.uint8)
    l_wave = 0.5 + 0.5 * np.sin((bx_g * 32.0 + by_g * 6.0) * math.tau)
    l_a2 = l_atlas[:, :, 3]
    l_ao = np.clip(0.66 + 0.20 * l_a2 + 0.06 * l_wave, 0.60, 0.94)
    l_rough = np.clip(0.76 - 0.10 * l_a2 - 0.06 * l_wave, 0.58, 0.78)
    l_orm_u8 = np.stack([
        np.clip(np.rint(l_ao * 255.0), 150, 240).astype(np.uint8),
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
    lash_mat = build_alpha_mask_material(
        "Brianna_Eyelashes_MASK", l_alb_u8, l_orm_u8, tmp_dir,
        alpha_cutoff=0.45, double_sided=True, nrm_u8=l_nrm_u8,
    )
    lash_obj.data.materials.clear()
    lash_obj.data.materials.append(lash_mat)
    lash_obj.name = "Brianna_Eyelashes"

    return brow_obj, lash_obj


# ---------------------------------------------------------------------------
# 5. Authentic 3951 BBY Echani Martial Tunic, Sparring Obi, Tabards & Bracers
# ---------------------------------------------------------------------------

def surf_front_z(verts_e: list[Vector], x: float, y: float, fallback: float, win_x: float = 0.030, win_y: float = 0.028) -> float:
    zs = [p.z for p in verts_e if abs(p.x - x) < win_x and abs(p.y - y) < win_y and p.z > -0.02]
    return max(zs) if zs else fallback


def surf_back_z(verts_e: list[Vector], x: float, y: float, fallback: float, win_x: float = 0.030, win_y: float = 0.028) -> float:
    zs = [p.z for p in verts_e if abs(p.x - x) < win_x and abs(p.y - y) < win_y and p.z < 0.02]
    return min(zs) if zs else fallback


def surf_top_y(verts_e: list[Vector], x: float, z: float, fallback: float, win_x: float = 0.026, win_z: float = 0.026) -> float:
    ys = [p.y for p in verts_e if abs(p.x - x) < win_x and abs(p.z - z) < win_z and p.y > fallback - 0.10]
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
    segs: int = 32,
    max_r: float = 0.23,
) -> tuple[bpy.types.Object, list[tuple[float, float, float]]]:
    """Builds a watertight polar-contoured Echani leather obi belt band conforming snugly to the
    exact posed waist contour of the tunic."""
    y_mid = 0.5 * (y_bot + y_top)
    y_band = max(0.028, (y_top - y_bot) * 0.70)
    ring_vs = [p for p in surf_verts_e if abs(p.y - y_mid) < y_band and math.hypot(p.x, p.z) < max_r]
    cx = sum(p.x for p in ring_vs) / len(ring_vs) if ring_vs else 0.0
    cz = sum(p.z for p in ring_vs) / len(ring_vs) if ring_vs else 0.0

    radii = []
    angles = []
    for i in range(segs):
        a = math.tau * (i / float(segs))
        angles.append(a)
        ca, sa = math.cos(a), math.sin(a)
        r_best = 0.070
        for p in ring_vs:
            dx, dz = p.x - cx, p.z - cz
            r_p = math.hypot(dx, dz)
            if r_p < 1e-4:
                continue
            if (dx * ca + dz * sa) / r_p > 0.965 and r_p > r_best:
                r_best = r_p
        radii.append(r_best + radial_offset)

    sm_r = [0.25 * radii[(i - 1) % segs] + 0.50 * radii[i] + 0.25 * radii[(i + 1) % segs] for i in range(segs)]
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

    for i in range(segs):
        jn = (i + 1) % segs
        bm.faces.new((out_bot[i], out_bot[jn], out_top[jn], out_top[i]))
        bm.faces.new((in_bot[i], in_top[i], in_top[jn], in_bot[jn]))
        bm.faces.new((out_top[i], out_top[jn], in_top[jn], in_top[i]))
        bm.faces.new((out_bot[i], in_bot[i], in_bot[jn], out_bot[jn]))

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    for f in bm.faces:
        f.smooth = True
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj, contour_mid


def strip_medieval_belt_components(tunic_obj: bpy.types.Object) -> None:
    """Removes ONLY the separate medieval Viking belt & round-ring buckle connected components
    (`comp 1` & `comp 2`) from `rehmanpolanski_viking_tunic`, keeping the sleek sleeved martial
    surcoat + mid-thigh tunic skirt (`comp 0`) 100% intact for Brianna's 3951 BBY Echani kit."""
    bm = bmesh.new()
    bm.from_mesh(tunic_obj.data)
    bm.verts.ensure_lookup_table()
    vis: set[int] = set()
    comps: list[list] = []
    for v in bm.verts:
        if v.index in vis:
            continue
        q = deque([v])
        vis.add(v.index)
        vs = []
        while q:
            cur = q.popleft()
            vs.append(cur)
            for e in cur.link_edges:
                o = e.other_vert(cur)
                if o.index not in vis:
                    vis.add(o.index)
                    q.append(o)
        comps.append(vs)
    comps.sort(key=len, reverse=True)
    if len(comps) > 1:
        del_vs = [v for c in comps[1:] for v in c]
        bmesh.ops.delete(bm, geom=del_vs, context="VERTS")
    bm.to_mesh(tunic_obj.data)
    bm.free()
    tunic_obj.data.update()


def add_echani_handmaiden_martial_kit(
    tunic_obj: bpy.types.Object,
    boots_obj: bpy.types.Object,
    human_obj: bpy.types.Object,
    tunic_objs: list[bpy.types.Object],
    gear_objs: list[bpy.types.Object],
    metal_objs: list[bpy.types.Object],
    bones: dict[str, Vector],
    mats: dict[str, bpy.types.Material],
) -> None:
    """Adds Brianna's authentic 3951 BBY Echani Handmaiden martial dress details, ALL strictly
    surface-conformed to her posed tunic & boots (sleek curved Echani mandarin collar with ZERO
    rear trapezoid wedge, continuous outer shoulder stoles, ZERO floating gaps!)."""
    tunic_vs = [b2e(v.co) for v in tunic_obj.data.vertices]
    boots_vs = [b2e(v.co) for v in boots_obj.data.vertices]
    human_vs = [b2e(v.co) for v in human_obj.data.vertices]

    neck_e = bones["neck_01"]
    pelv_e = bones["pelvis"]
    s3_e = bones["spine_03"]
    sh_l, sh_r = bones["upperarm_l"], bones["upperarm_r"]
    el_l, el_r = bones["lowerarm_l"], bones["lowerarm_r"]
    wr_l, wr_r = bones["hand_l"], bones["hand_r"]
    cl_l, cl_r = bones["calf_l"], bones["calf_r"]

    # 1. BVH-Rooted Sculpted 360-deg Curved Echani Mandarin Collar + Exact Surface-Snapped Stoles
    #    Build a `BVHTree` directly on the finalized smoothed `tunic_obj` so BOTH the collar skirt
    #    and BOTH shoulder stoles seat tightly ONTO/INTO the exact tunic surface (ZERO floating gaps,
    #    ZERO triangular background voids, ZERO rear white corner notches!).
    bm_bvh = bmesh.new()
    bm_bvh.from_mesh(tunic_obj.data)
    bm_bvh.normal_update()
    tunic_bvh = BVHTree.FromBMesh(bm_bvh)

    nk_pts = [
        p for p in human_vs
        if (neck_e.y + 0.005) < p.y < (neck_e.y + 0.045)
        and p.z < 0.045
        and math.hypot(p.x, p.z + 0.015) < 0.075
    ]
    ncx = sum(p.x for p in nk_pts) / len(nk_pts) if nk_pts else 0.0
    ncz = sum(p.z for p in nk_pts) / len(nk_pts) if nk_pts else -0.018
    nk_rx = min(0.056, max((abs(p.x - ncx) for p in nk_pts), default=0.048))
    nk_rz = min(0.056, max((abs(p.z - ncz) for p in nk_pts), default=0.048))

    # Measure exact top ivory tunic surface Y around the collar base perimeter via vertical downward
    # BVH raycast so ring 0 roots -5 mm INTO the solid watertight ivory yoke (ZERO floating void!)
    # while ring 1..4 rise cleanly PROUD above the tunic all 360 deg (ZERO rear white notches!).
    segs_col = 36
    base_rx = nk_rx + 0.025
    base_rz = nk_rz + 0.023
    col_thick = 0.0050
    down_dir_b = Vector((0.0, 0.0, -1.0))  # Engine -Y is Blender -Z

    def sample_tunic_top_y(ex: float, ez: float, fallback: float) -> float:
        orig_b = e2b(ex, neck_e.y + 0.14, ez)
        loc, _, _, _ = tunic_bvh.ray_cast(orig_b, down_dir_b, 0.35)
        if loc is not None:
            return b2e(loc).y
        loc2, _, _, _ = tunic_bvh.find_nearest(e2b(ex, fallback, ez))
        return b2e(loc2).y if loc2 is not None else fallback

    raw_base_y: list[float] = []
    raw_clear_y: list[float] = []
    for i in range(segs_col):
        a = math.tau * (i / float(segs_col))
        ca, sa = math.cos(a), math.sin(a)
        fb = neck_e.y - 0.024 - 0.012 * sa
        y_outer = sample_tunic_top_y(ncx + ca * (base_rx + col_thick), ncz + sa * (base_rz + col_thick), fb)
        # Also sample inner/mid collar footprint so ring 1 clears ANY nearby trapezius slope!
        y_mid = sample_tunic_top_y(ncx + ca * (nk_rx + 0.017), ncz + sa * (nk_rz + 0.016), fb)
        y_far = sample_tunic_top_y(ncx + ca * (base_rx + col_thick + 0.005), ncz + sa * (base_rz + col_thick + 0.005), fb)
        raw_base_y.append(min(neck_e.y - 0.010, max(neck_e.y - 0.048, y_outer)))
        raw_clear_y.append(min(neck_e.y - 0.006, max(y_outer, y_mid, y_far)))

    sm_base_y = list(raw_base_y)
    sm_clear_y = list(raw_clear_y)
    for _ in range(3):
        sm_base_y = [
            0.25 * sm_base_y[(i - 1) % segs_col] + 0.50 * sm_base_y[i] + 0.25 * sm_base_y[(i + 1) % segs_col]
            for i in range(segs_col)
        ]
        sm_clear_y = [
            0.25 * sm_clear_y[(i - 1) % segs_col] + 0.50 * sm_clear_y[i] + 0.25 * sm_clear_y[(i + 1) % segs_col]
            for i in range(segs_col)
        ]

    def build_bvh_seated_collar(
        name: str,
        fracs_and_radii: list[tuple[float, float, float]],
        thickness: float,
        mat: bpy.types.Material,
        y_top_offset: float = 0.009,
        f_drop_top: float = 0.013,
    ) -> bpy.types.Object:
        """Builds a watertight curved mandarin collar whose bottom skirt (`frac = 0.0`) roots
        cleanly `-5.5 mm` BELOW the exact raycast ivory tunic yoke while upper rings (`frac > 0`)
        remain strictly proud above `tunic_bvh` across all 360 degrees."""
        bm_c = bmesh.new()
        outer_rings: list[list] = []
        inner_rings: list[list] = []
        for frac, rx_i, rz_i in fracs_and_radii:
            o_r, i_r = [], []
            for i in range(segs_col):
                a = math.tau * (i / float(segs_col))
                ca, sa = math.cos(a), math.sin(a)
                back_t = 0.5 * (1.0 - sa)
                y_bot_i = sm_base_y[i] - 0.0065
                y_top_i = max(sm_clear_y[i] + 0.017, neck_e.y + y_top_offset - f_drop_top * sa + 0.005 * (back_t * back_t))
                y_p = y_bot_i * (1.0 - frac) + y_top_i * frac
                if 0.05 < frac < 0.95:
                    # Guarantee every proud intermediate ring clears the solid ivory tunic surface!
                    y_floor = sm_clear_y[i] + 0.0032 * min(1.0, frac / 0.28)
                    y_p = max(y_p, y_floor)
                o_r.append(bm_c.verts.new(e2b(ncx + ca * (rx_i + thickness), y_p, ncz + sa * (rz_i + thickness))))
                i_r.append(bm_c.verts.new(e2b(ncx + ca * rx_i, y_p, ncz + sa * rz_i)))
            outer_rings.append(o_r)
            inner_rings.append(i_r)
        for ri in range(len(fracs_and_radii) - 1):
            for i in range(segs_col):
                jn = (i + 1) % segs_col
                bm_c.faces.new((outer_rings[ri][i], outer_rings[ri][jn], outer_rings[ri + 1][jn], outer_rings[ri + 1][i]))
                bm_c.faces.new((inner_rings[ri][i], inner_rings[ri + 1][i], inner_rings[ri + 1][jn], inner_rings[ri][jn]))
        for i in range(segs_col):
            jn = (i + 1) % segs_col
            bm_c.faces.new((outer_rings[-1][i], outer_rings[-1][jn], inner_rings[-1][jn], inner_rings[-1][i]))
            bm_c.faces.new((outer_rings[0][i], inner_rings[0][i], inner_rings[0][jn], outer_rings[0][jn]))
        bmesh.ops.recalc_face_normals(bm_c, faces=bm_c.faces)
        for f in bm_c.faces:
            f.smooth = True
        for e in bm_c.edges:
            e.smooth = True
        return make_obj(name, bm_c, mat, smooth=True)

    # 5-ring raycast-seated curved Echani mandarin collar: bottom rooted -6.5 mm INTO the solid
    # ivory yoke while upper rings clear `sm_clear_y` all 360 deg -> ZERO voids & ZERO white notches!
    o_col = build_bvh_seated_collar(
        "Brianna_EchaniCollarTrim",
        [
            (0.00, base_rx,       base_rz),
            (0.28, nk_rx + 0.020, nk_rz + 0.018),
            (0.56, nk_rx + 0.015, nk_rz + 0.014),
            (0.80, nk_rx + 0.010, nk_rz + 0.010),
            (1.00, nk_rx + 0.008, nk_rz + 0.008),
        ],
        thickness=col_thick, mat=mats["echani_slate"], y_top_offset=0.009, f_drop_top=0.013,
    )
    tunic_objs.append(o_col)
    assign_uniform_weights(o_col, {"spine_03": 0.84, "neck_01": 0.16})

    # Tight concealed inner collar gasket strictly inside base so zero gap opens into torso
    o_liner = add_sculpt_loft_y(
        tunic_objs, "Brianna_InnerCollarGasket",
        [
            (ncx, neck_e.y - 0.052, ncz + 0.001, nk_rx + 0.024, nk_rz + 0.021, nk_rz + 0.021),
            (ncx, neck_e.y - 0.020, ncz + 0.001, nk_rx + 0.009, nk_rz + 0.009, nk_rz + 0.009),
            (ncx, neck_e.y - 0.002, ncz,         nk_rx + 0.004, nk_rz + 0.004, nk_rz + 0.004),
        ],
        segs=24, mat=mats["echani_slate"],
    )
    assign_uniform_weights(o_liner, {"spine_03": 0.88, "neck_01": 0.12})

    # Subtle 1.6 mm brushed antique-silver Echani piping tucked cleanly along the curved top rim
    o_cpip = build_bvh_seated_collar(
        "Brianna_CollarSilverPiping",
        [
            (0.99, nk_rx + 0.0081, nk_rz + 0.0081),
            (1.05, nk_rx + 0.0081, nk_rz + 0.0081),
        ],
        thickness=0.0045, mat=mats["echani_silver"], y_top_offset=0.009, f_drop_top=0.013,
    )
    metal_objs.append(o_cpip)
    assign_uniform_weights(o_cpip, {"spine_03": 0.84, "neck_01": 0.16})

    # 2. Dense 44-Station BVH-Edge-Snapped Tailored Echani Shoulder Stoles (L & R)!
    #    Every station snaps center + left edge + right edge directly onto `tunic_bvh` with outer
    #    surface +2.2 mm proud and inner surface rooted -2.2 mm INSIDE `tunic` -> ZERO elevated
    #    square-horned tubes and ZERO triangular see-through neck/shoulder background void gaps!
    wy = pelv_e.y + 0.072

    def build_bvh_conformed_stole(name: str, sgn: float) -> bpy.types.Object:
        # Smooth continuous 44-point guide path hugging chest -> clavicle/trapezius -> upper back
        raw_guides_b: list[Vector] = []
        # Front ascent (16 stations: waist obi -> clavicle base)
        for k in range(16):
            t = k / 15.0
            ts = t * t * (3.0 - 2.0 * t)
            px = sgn * (0.036 * (1.0 - ts) + 0.090 * ts)
            py = (wy + 0.002) * (1.0 - t) + (neck_e.y - 0.034) * t
            pz = surf_front_z(tunic_vs, px, py, 0.095, win_x=0.022, win_y=0.018)
            raw_guides_b.append(e2b(px, py, pz))
        # Over-shoulder crest arc (12 dense stations following exact curved trapezius!)
        for k in range(1, 13):
            t = k / 13.0
            ang = math.pi * t
            px = sgn * (0.090 + 0.008 * math.sin(ang))
            pz = 0.065 * math.cos(ang) - 0.012
            py = neck_e.y + 0.020
            raw_guides_b.append(e2b(px, py, pz))
        # Rear descent (16 stations: upper back -> rear waist obi)
        for k in range(16):
            t = k / 15.0
            ts = t * t * (3.0 - 2.0 * t)
            px = sgn * (0.090 * (1.0 - ts) + 0.038 * ts)
            py = (neck_e.y - 0.032) * (1.0 - t) + (wy + 0.002) * t
            pz = surf_back_z(tunic_vs, px, py, -0.092, win_x=0.022, win_y=0.018)
            raw_guides_b.append(e2b(px, py, pz))

        # Snap every spine station directly onto `tunic_bvh` and smooth gently so curve flows like silk
        snapped_c: list[Vector] = []
        snapped_n: list[Vector] = []
        for g_b in raw_guides_b:
            loc, nrm, _, _ = tunic_bvh.find_nearest(g_b)
            if loc is not None and nrm is not None and nrm.length > 1e-5:
                snapped_c.append(loc.copy())
                snapped_n.append(nrm.normalized())
            else:
                snapped_c.append(g_b.copy())
                snapped_n.append(Vector((sgn * 0.2, 0.0, 0.98)).normalized())

        for _ in range(3):
            nc = [snapped_c[0]]
            nn = [snapped_n[0]]
            for idx_s in range(1, len(snapped_c) - 1):
                p_sm = 0.25 * snapped_c[idx_s - 1] + 0.50 * snapped_c[idx_s] + 0.25 * snapped_c[idx_s + 1]
                loc, nrm, _, _ = tunic_bvh.find_nearest(p_sm)
                if loc is not None and nrm is not None and nrm.length > 1e-5:
                    nc.append(loc.copy())
                    nn.append((0.5 * snapped_n[idx_s] + 0.5 * nrm.normalized()).normalized())
                else:
                    nc.append(p_sm)
                    nn.append(snapped_n[idx_s])
            nc.append(snapped_c[-1])
            nn.append(snapped_n[-1])
            snapped_c, snapped_n = nc, nn

        # Build watertight 8-point-per-ring curved cloth ribbon (5 outer BVH-snapped cross-section
        # points + 3 inner tunic-rooted anchor points) with +3.8/+4.6 mm outer lift and +1.5 mm
        # shoulder-crest clearance boost -> ZERO ivory shoulder-crest poke-through!
        half_w = 0.0195
        bm_s = bmesh.new()
        rings_s: list[list] = []
        n_st = len(snapped_c)
        for i in range(n_st):
            p_c = snapped_c[i]
            n_c = snapped_n[i]
            if i == 0:
                tang = (snapped_c[1] - p_c).normalized()
            elif i == n_st - 1:
                tang = (p_c - snapped_c[-2]).normalized()
            else:
                tang = (snapped_c[i + 1] - snapped_c[i - 1]).normalized()
            w_ax = tang.cross(n_c)
            if w_ax.length < 1e-5:
                w_ax = Vector((1.0, 0.0, 0.0))
            else:
                w_ax.normalize()

            # Smooth +1.5 mm shoulder-crest boost across trapezius/upper-back crest stations (13..31)
            crest_u = max(0.0, 1.0 - abs((float(i) - 22.0) / 10.0))
            crest_boost = 0.0015 * crest_u * crest_u * (3.0 - 2.0 * crest_u)

            # Snap 5 outer cross-section points (-half_w, -0.5*half_w, 0, +0.5*half_w, +half_w) to `tunic_bvh`
            def snap_edge(offset_w: float) -> tuple[Vector, Vector]:
                cand = p_c + w_ax * offset_w
                loc, nrm, _, _ = tunic_bvh.find_nearest(cand)
                if loc is not None and nrm is not None and nrm.length > 1e-5:
                    n_out = nrm.normalized()
                    if n_out.dot(n_c) < 0.0:
                        n_out = -n_out
                    return loc.copy(), (0.65 * n_out + 0.35 * n_c).normalized()
                return cand, n_c

            p_l, n_l = snap_edge(-half_w)
            p_ml, n_ml = snap_edge(-0.5 * half_w)
            p_mr, n_mr = snap_edge(0.5 * half_w)
            p_r, n_r = snap_edge(half_w)
            # 8-vertex closed loop: 5 outer snapped points (+3.8/+4.4/+4.6 mm + crest boost) + 3 inner rooted points
            ring_v = [
                bm_s.verts.new(p_l + n_l * (0.0038 + crest_boost)),
                bm_s.verts.new(p_ml + n_ml * (0.0044 + crest_boost)),
                bm_s.verts.new(p_c + n_c * (0.0046 + crest_boost)),
                bm_s.verts.new(p_mr + n_mr * (0.0044 + crest_boost)),
                bm_s.verts.new(p_r + n_r * (0.0038 + crest_boost)),
                bm_s.verts.new(p_r - n_r * 0.0024),
                bm_s.verts.new(p_c - n_c * 0.0024),
                bm_s.verts.new(p_l - n_l * 0.0024),
            ]
            rings_s.append(ring_v)

        for i in range(n_st - 1):
            ra, rb = rings_s[i], rings_s[i + 1]
            for j in range(8):
                jn = (j + 1) % 8
                bm_s.faces.new((ra[j], ra[jn], rb[jn], rb[j]))
        bm_s.faces.new(list(reversed(rings_s[0])))
        bm_s.faces.new(rings_s[-1])
        bmesh.ops.recalc_face_normals(bm_s, faces=bm_s.faces)
        for f in bm_s.faces:
            f.smooth = True
        for e in bm_s.edges:
            e.smooth = True
        obj_s = make_obj(name, bm_s, mats["echani_slate"], smooth=True)
        tunic_objs.append(obj_s)
        return obj_s

    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        o_stole = build_bvh_conformed_stole(f"Brianna_TabardStole_{tag}", sgn)
        assign_uniform_weights(o_stole, {"spine_03": 0.55, "spine_02": 0.30, "spine_01": 0.15})

    bm_bvh.free()

    # Crisp layered short-sleeve cuff trim bands centered & sized directly to the ACTUAL posed
    # tricep/bicep tunic cross-section (+4.5 mm proud 360-deg clearance -> ZERO sleeve poke-through!)
    for sgn, tag, sh, el, up_k in ((1.0, "L", sh_l, el_l, "upperarm_l"), (-1.0, "R", sh_r, el_r, "upperarm_r")):
        ua_v = el - sh
        ua_l2 = max(ua_v.length_squared, 1e-4)
        ua_dir = ua_v.normalized()
        c0_raw = sh.lerp(el, 0.630)
        c1_raw = sh.lerp(el, 0.725)
        band_pts = [
            p for p in tunic_vs
            if (p.x * sgn) > 0.16 and p.y > pelv_e.y + 0.10
            and 0.60 <= ((p - sh).dot(ua_v) / ua_l2) <= 0.75
        ]
        if band_pts:
            # Compute actual radial center offset perpendicular to arm bone axis (captures tricep!)
            perps = [(p - sh) - ua_dir * (p - sh).dot(ua_dir) for p in band_pts]
            p_off = sum(perps, Vector((0.0, 0.0, 0.0))) / float(len(perps))
            c0 = c0_raw + p_off
            c1 = c1_raw + p_off
            r_top = max(
                (((p - c0) - ua_dir * (p - c0).dot(ua_dir)).length for p in band_pts if ((p - sh).dot(ua_v) / ua_l2) <= 0.68),
                default=0.056,
            ) + 0.0048
            r_bot = max(
                (((p - c1) - ua_dir * (p - c1).dot(ua_dir)).length for p in band_pts if ((p - sh).dot(ua_v) / ua_l2) >= 0.67),
                default=0.053,
            ) + 0.0048
            r0 = max(0.058, min(0.072, r_top))
            r1 = max(0.055, min(0.068, r_bot))
        else:
            c0, c1, r0, r1 = c0_raw, c1_raw, 0.063, 0.060
        o_sc = add_cyl_e(tunic_objs, f"Brianna_ShortSleeveCuff_{tag}", tuple(c0), tuple(c1), r0, r1, segs=20, mat=mats["echani_slate"])
        assign_uniform_weights(o_sc, {up_k: 1.0})

    # 3. Layered Honest Sparring-Worn Matte Leather Echani Obi Belt + Narrow Over-Strap + Antique-Silver Clasp
    o_obi, obi_pts = make_polar_contoured_band(
        gear_objs, "Brianna_EchaniObiWrap", tunic_vs,
        y_bot=wy - 0.036, y_top=wy + 0.036,
        radial_offset=0.002, thickness=0.0068, mat=mats["leather_obi"],
        segs=32, max_r=0.23,
    )
    o_strap, strap_pts = make_polar_contoured_band(
        gear_objs, "Brianna_EchaniBeltStrap", tunic_vs,
        y_bot=wy - 0.014, y_top=wy + 0.014,
        radial_offset=0.0082, thickness=0.0046, mat=mats["leather_dark"],
        segs=32, max_r=0.24,
    )
    assign_uniform_weights(o_obi, {"pelvis": 0.45, "spine_01": 0.55})
    assign_uniform_weights(o_strap, {"pelvis": 0.45, "spine_01": 0.55})

    # Front brushed antique-silver Echani octagonal martial clasp seated flush on obi strap
    b_front = max(strap_pts, key=lambda p: p[2])
    o_bk = add_box_e(
        metal_objs, "Brianna_ObiClaspFrame",
        (0.0, wy, b_front[2] + 0.0022), (0.026, 0.021, 0.0048),
        mat=mats["echani_silver"], bevel_w=0.0032, bevel_seg=1,
    )
    o_bki = add_box_e(
        metal_objs, "Brianna_ObiClaspCenter",
        (0.0, wy, b_front[2] + 0.0056), (0.013, 0.011, 0.0024),
        mat=mats["echani_gunmetal"], bevel_w=0.0012, bevel_seg=1,
    )
    assign_uniform_weights(o_bk, {"pelvis": 0.45, "spine_01": 0.55})
    assign_uniform_weights(o_bki, {"pelvis": 0.45, "spine_01": 0.55})

    # Dual subtle slate-grey cloth front hanging obi tabard panel (flush against tunic skirt!)
    tab_pts = []
    for k in range(8):
        t = k / 7.0
        py = (wy - 0.028) * (1.0 - t) + (pelv_e.y - 0.165) * t
        pz = surf_front_z(tunic_vs, 0.0, py, 0.115, win_x=0.036, win_y=0.020) + 0.0045
        tab_pts.append((0.0, py, pz))
    o_fpanel = add_tube_path_e(tunic_objs, "Brianna_ObiFrontPanel", tab_pts, (0.042, 0.0036), segs=10, mat=mats["echani_slate"])
    assign_uniform_weights(o_fpanel, {"pelvis": 0.80, "spine_01": 0.20})

    # 4. Honest Sparring-Worn Wrapped Matte Leather Echani Forearm Bracers (L & R)
    for tag, el, wr, lo_k in (
        ("L", el_l, wr_l, "lowerarm_l"),
        ("R", el_r, wr_r, "lowerarm_r"),
    ):
        b0 = wr.lerp(el, 0.08)
        b1 = wr.lerp(el, 0.58)
        o_br = add_cyl_e(gear_objs, f"Brianna_Bracer_{tag}", tuple(b0), tuple(b1), 0.0355, 0.0445, segs=16, mat=mats["leather_dark"])
        assign_uniform_weights(o_br, {lo_k: 1.0})
        # Three staggered leather sparring-wrap straps + brushed silver trim cuff!
        for wi, wf in enumerate((0.16, 0.48, 0.80)):
            s0 = b0.lerp(b1, wf - 0.05)
            s1 = b0.lerp(b1, wf + 0.05)
            r_w = 0.0368 + (0.0458 - 0.0368) * wf
            o_ws = add_cyl_e(gear_objs, f"Brianna_BracerStrap_{tag}_{wi}", tuple(s0), tuple(s1), r_w, r_w + 0.0008, segs=16, mat=mats["leather_obi"])
            assign_uniform_weights(o_ws, {lo_k: 1.0})
        o_bm = add_cyl_e(
            metal_objs, f"Brianna_BracerTrim_{tag}",
            tuple(b0.lerp(b1, 0.88)), tuple(b0.lerp(b1, 0.96)),
            0.0452, 0.0456, segs=16, mat=mats["echani_silver"],
        )
        assign_uniform_weights(o_bm, {lo_k: 1.0})

    # 5. Subtle Strapped Martial Boot Cuff Accents with Brushed-Silver Side Buckles (L & R)
    boot_top_y = max(p.y for p in boots_vs)
    for sgn, tag, cf, sh_k in ((1.0, "L", cl_l, "calf_l"), (-1.0, "R", cl_r, "calf_r")):
        b_side = [p for p in boots_vs if (p.x * sgn) > 0.02 and abs(p.y - (boot_top_y - 0.035)) < 0.028]
        if b_side:
            cx_b = sum(p.x for p in b_side) / len(b_side)
            cz_b = sum(p.z for p in b_side) / len(b_side)
            rx_b = max(abs(p.x - cx_b) for p in b_side) + 0.003
            rz_b = max(abs(p.z - cz_b) for p in b_side) + 0.003
            r_c = max(0.052, min(0.068, 0.5 * (rx_b + rz_b)))
            o_bs = add_cyl_e(
                gear_objs, f"Brianna_BootStrap_{tag}",
                (cx_b, boot_top_y - 0.045, cz_b), (cx_b, boot_top_y - 0.022, cz_b),
                r_c, r_c + 0.001, segs=14, mat=mats["leather_obi"],
            )
            o_bb = add_box_e(
                metal_objs, f"Brianna_BootBuckle_{tag}",
                (cx_b + sgn * (r_c + 0.002), boot_top_y - 0.033, cz_b), (0.0030, 0.011, 0.009),
                mat=mats["echani_silver"], bevel_w=0.0010,
            )
            assign_uniform_weights(o_bs, {sh_k: 1.0})
            assign_uniform_weights(o_bb, {sh_k: 1.0})


# ---------------------------------------------------------------------------
# 6. Canonical `PR_Human_v1` / `PMBIM` Superset Rig & 7-Point Verification Gate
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
    hd_tip = hd + Vector((0.0, 0.0, 0.145))

    add_bone("cutscenedummy", Vector((0.0, 0.0, 0.0)), Vector((0.0, 0.0, 0.08)), None)
    add_bone("rootdummy", pelv, pelv + Vector((0.0, 0.0, 0.10)), "cutscenedummy")
    add_bone("pelvis_g", pelv, s1, "rootdummy")
    add_bone("torso_g", s1, s2, "rootdummy")
    add_bone("torsoMid_g", s2, s3, "torso_g")
    add_bone("torsoUpr_g", s3, nk, "torsoMid_g")

    add_bone("headhook", nk + Vector((0.0, 0.0, 0.025)), hd, "torsoUpr_g")
    add_bone("necklwr_g", s3.lerp(nk, 0.55), nk, "headhook")
    add_bone("neck_g", nk, hd, "necklwr_g")
    add_bone("Hturn_g", hd, hd + Vector((0.0, 0.0, 0.04)), "neck_g")
    add_bone("head_g", hd, hd_tip, "Hturn_g")
    add_bone("jaw_g", hd + Vector((0.0, 0.038, -0.022)), hd + Vector((0.0, 0.082, -0.045)), "head_g")
    add_bone("eye_L", hd + Vector((-0.032, 0.075, 0.055)), hd + Vector((-0.032, 0.105, 0.055)), "head_g")
    add_bone("eye_R", hd + Vector((0.032, 0.075, 0.055)), hd + Vector((0.032, 0.105, 0.055)), "head_g")

    for side in ("l", "r"):
        th, cf, ft = j[f"thigh_{side}"], j[f"calf_{side}"], j[f"foot_{side}"]
        bl = j.get(f"ball_{side}", ft + Vector((0.0, 0.10, -0.03)))
        add_bone(f"{side}thigh_g", th, cf, "pelvis_g")
        add_bone(f"{side}shin_g", cf, ft, f"{side}thigh_g")
        add_bone(f"{side}foot_g", ft, bl, f"{side}shin_g")
        add_bone(f"{side}footT_g", bl, bl + Vector((0.0, 0.055, 0.0)), f"{side}foot_g")

    for side, cap in (("l", "L"), ("r", "R")):
        cl = j[f"clavicle_{side}"]
        ua = j[f"upperarm_{side}"]
        la = j[f"lowerarm_{side}"]
        ha = j[f"hand_{side}"]
        add_bone(f"{side}collar_dum", s3.lerp(cl, 0.5), cl, "torsoUpr_g")
        add_bone(f"{side}collar_g", cl, ua, f"{side}collar_dum")
        add_bone(f"{side}bicep_g", ua, la, f"{side}collar_g")
        add_bone(f"{cap}bicepL_g", ua.lerp(la, 0.5), la, f"{side}bicep_g")
        add_bone(f"{side}forearm_g", la, ha, f"{side}bicep_g")
        if side == "l":
            add_bone("lforearm", la.lerp(ha, 0.5), ha, "lforearm_g")
        add_bone(f"{cap}forearmL_g", la.lerp(ha, 0.5), ha, f"{side}forearm_g")
        ha_dir = (ha - la).normalized()
        add_bone(f"{side}hand_g", ha, ha + ha_dir * 0.08, f"{side}forearm_g")
        add_bone(f"{side}hand", ha + ha_dir * 0.04, ha + ha_dir * 0.09, f"{side}hand_g")

        t1 = j.get(f"thumb_01_{side}", ha + ha_dir * 0.03)
        t2 = j.get(f"thumb_02_{side}", t1 + ha_dir * 0.025)
        t3 = j.get(f"thumb_03_{side}_tail", t2 + ha_dir * 0.025)
        add_bone(f"{cap}ThumbB_g", t1, t2, f"{side}hand_g")
        add_bone(f"{cap}ThumbT_g", t2, t3, f"{cap}ThumbB_g")
        for fn, letter in (("index", "a"), ("middle", "b"), ("ring", "c"), ("pinky", "d")):
            f1 = j.get(f"{fn}_01_{side}", ha + ha_dir * 0.05)
            f2 = j.get(f"{fn}_02_{side}", f1 + ha_dir * 0.03)
            f3 = j.get(f"{fn}_03_{side}_tail", f2 + ha_dir * 0.03)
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
    """Patches `odyssey_z_up = true` & `includes_head = true`, enforces `alphaMode = MASK`
    (`alphaCutoff = 0.45`, `doubleSided = true`, `0` `BLEND`), clamps emissive <= 0.72, and
    executes the automated 7-point character post-export validation gate!"""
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
    assert 1.70 <= max_z <= 1.74, f"Expected height ~1.72 m, got {max_z:.4f}"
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
    assert skins and len(skins[0].get("joints", [])) == 68, "Expected 68-joint PR_Human_v1 rig"
    assert len(g.get("meshes", [])) == len(meshes), f"Missing exported mesh: {len(g.get('meshes', []))} != {len(meshes)}"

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
        f"0% inv UVs, 0 deg tris, 3/3 MASK(0.45), odyssey_z_up=true, includes_head=true"
    )


# ---------------------------------------------------------------------------
# 7. Main Character Assembly & Export Pipeline
# ---------------------------------------------------------------------------

def build_companion_brianna(out_glb: Path, res: int = 1024, threads: int = 4) -> None:
    t_start = time.time()
    print(f"[brianna] Building Brianna (The Handmaiden) (1.72 m PR_Human_v1, CPU -t {threads}) -> {out_glb}")
    reset_scene_cpu(threads=threads)

    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_brianna_"))
    common = make_v2_common_mats()

    # 1. Bespoke 3951 BBY Echani Martial Tunic & Honest Sparring-Worn Leather Materials (Rule 7!)
    echani_ivory = make_v2_pbr_mat(
        "Echani_IvoryMartialWool", (0.71, 0.69, 0.65), (0.62, 0.60, 0.55),
        rough=0.88, rough_var=0.03, metal=0.0, grain_scale=165.0, bump_str=0.07, bump_dist=0.0006,
        crev_rgb=(0.48, 0.45, 0.41), pattern="cloth",
    )
    echani_slate = make_v2_pbr_mat(
        "Echani_SlateGreyUndercloth", (0.29, 0.32, 0.37), (0.22, 0.25, 0.30),
        rough=0.89, rough_var=0.03, metal=0.0, grain_scale=165.0, bump_str=0.07, bump_dist=0.0006,
        crev_rgb=(0.14, 0.16, 0.19), pattern="cloth",
    )
    echani_leggings = make_v2_pbr_mat(
        "Echani_CharcoalLeggings", (0.19, 0.21, 0.25), (0.14, 0.16, 0.19),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=160.0, bump_str=0.10, bump_dist=0.0008,
        crev_rgb=(0.05, 0.055, 0.07), pattern="cloth",
    )
    echani_leather_obi = make_v2_pbr_mat(
        "Echani_SparringLeatherObi", (0.22, 0.19, 0.175), (0.15, 0.13, 0.12),
        rough=0.60, rough_var=0.06, metal=0.0, grain_scale=36.0, bump_str=0.18,
        crev_rgb=(0.05, 0.045, 0.04), pattern="leather",
    )
    echani_leather_dark = make_v2_pbr_mat(
        "Echani_SparringLeatherDark", (0.15, 0.135, 0.13), (0.10, 0.09, 0.088),
        rough=0.58, rough_var=0.06, metal=0.0, grain_scale=34.0, bump_str=0.20,
        crev_rgb=(0.038, 0.035, 0.032), pattern="leather",
    )
    echani_silver = make_v2_pbr_mat(
        "Echani_BrushedAntiqueSilver", (0.64, 0.66, 0.70), (0.46, 0.48, 0.52),
        rough=0.38, rough_var=0.05, metal=0.86, grain_scale=38.0, bump_str=0.14,
        crev_rgb=(0.14, 0.15, 0.17), pattern="brushed",
    )
    echani_gunmetal = make_v2_pbr_mat(
        "Echani_DarkSteelInset", (0.26, 0.28, 0.32), (0.18, 0.20, 0.23),
        rough=0.42, rough_var=0.05, metal=0.84, grain_scale=38.0, bump_str=0.14,
        crev_rgb=(0.06, 0.07, 0.08), pattern="brushed",
    )

    mats = {
        "echani_ivory": echani_ivory,
        "echani_slate": echani_slate,
        "echani_leggings": echani_leggings,
        "leather_obi": echani_leather_obi,
        "leather_dark": echani_leather_dark,
        "echani_silver": echani_silver,
        "echani_gunmetal": echani_gunmetal,
    }

    # 2. Create CC0 MPFB2 Athletic Echani Female Base & Equip Hair + Authentic Martial Garments
    human, rig = create_brianna_mpfb_actor()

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
        find_mpfb_asset("hair", "short02"), human,
        asset_type="Hair", subdiv_levels=0, material_type="MAKESKIN",
        set_up_rigging=True, interpolate_weights=True,
    )
    tunic = equip_mpfb_garment(
        human, "clothes", "rehmanpolanski_viking_tunic",
        override_mat=echani_ivory, solidify_t=0.0,
    )
    leggings = equip_mpfb_garment(
        human, "clothes", "female_sportsuit01",
        override_mat=echani_leggings, solidify_t=0.0,
    )
    boots = equip_mpfb_garment(
        human, "clothes", "rehmanpolanski_viking_boots",
        override_mat=echani_leather_dark, solidify_t=0.0,
    )

    pose_mpfb_echani_apose(rig)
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
    sh_l_e, el_l_e = bones["upperarm_l"], bones["lowerarm_l"]
    sh_r_e, el_r_e = bones["upperarm_r"], bones["lowerarm_r"]

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()
    for obj in (human, eyes, eyebrows, eyelashes, hair, tunic, leggings, boots):
        flatten_mpfb_preserving_weights(obj, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # 3. Trim ONLY Hidden Covered Body Faces while preserving 100% UNCUT Head, Face, Ears, Full
    #    Anatomical Neck & Intact Silver-Ash Scalp Under-Cap + Sculpted 5-Finger Martial Hands!
    hands_obj = human.copy()
    hands_obj.data = human.data.copy()
    bpy.context.scene.collection.objects.link(hands_obj)

    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    # Keep 100% of Brianna's exposed neck intact down to `neck_e.y - 0.022` (well BELOW the low
    # collar rim!) so ZERO black gap ever appears at the side/back neck base, while trimming only
    # covered torso skin below the collar!
    del_body_v = [
        v for v in bm_h.verts
        if b2e(v.co).y <= neck_e.y - 0.052
        or (
            b2e(v.co).y < neck_e.y - 0.018
            and b2e(v.co).z < -0.005
            and abs(b2e(v.co).x) > 0.058
        )
        or (
            b2e(v.co).y < neck_e.y - 0.018
            and b2e(v.co).z < -0.030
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
    human.name = "Brianna_HeadAndHands"

    # 4. Prepare UNDECIMATED Smooth Echani Martial Tunic (ZERO QEM chest faceting!)
    #    Strip medieval Viking belt ring (`comp 1` & `comp 2`), smooth interior cloth gently,
    #    and assign ivory outer surcoat vs slate-grey long under-sleeves + crisp slate skirt hem!
    strip_medieval_belt_components(tunic)
    tunic.data.materials.clear()
    tunic.data.materials.append(echani_ivory)  # slot 0: Echani ivory martial surcoat + skirt
    tunic.data.materials.append(echani_slate)  # slot 1: Cool weathered slate-grey under-sleeves & hem border

    bm_t = bmesh.new()
    bm_t.from_mesh(tunic.data)
    # Compute exact neck center & radii from `human` so the sealed tunic yoke matches the collar 1:1!
    h_nk_pts = [
        b2e(v.co) for v in human.data.vertices
        if (neck_e.y + 0.005) < b2e(v.co).y < (neck_e.y + 0.045)
        and b2e(v.co).z < 0.045
        and math.hypot(b2e(v.co).x, b2e(v.co).z + 0.015) < 0.075
    ]
    t_ncx = sum(p.x for p in h_nk_pts) / len(h_nk_pts) if h_nk_pts else 0.0
    t_ncz = sum(p.z for p in h_nk_pts) / len(h_nk_pts) if h_nk_pts else -0.018
    t_nk_rx = min(0.056, max((abs(p.x - t_ncx) for p in h_nk_pts), default=0.048))
    t_nk_rz = min(0.056, max((abs(p.z - t_ncz) for p in h_nk_pts), default=0.048))

    # 1. Seal the open top neck hole of `rehmanpolanski_viking_tunic` completely with a watertight
    #    extruded ivory shoulder-yoke ring right up to Brianna's neck column (`r = t_nk_rx + 0.003`),
    #    eliminating 100% of dark open cavity slots between the curved collar and shoulder stoles!
    neck_bdr_es = [
        e for e in bm_t.edges
        if e.is_boundary
        and b2e(e.verts[0].co).y > neck_e.y - 0.068
        and math.hypot(b2e(e.verts[0].co).x - t_ncx, b2e(e.verts[0].co).z - t_ncz) < 0.118
    ]
    if neck_bdr_es:
        # Gently level the wide neck-hole rim onto a smooth symmetrical shoulder-yoke contour first
        bdr_vs = list({v for e in neck_bdr_es for v in e.verts})
        for v in bdr_vs:
            pe = b2e(v.co)
            dx, dz = pe.x - t_ncx, pe.z - t_ncz
            r = max(math.hypot(dx, dz), 1e-4)
            sa = dz / r
            y_target = neck_e.y - 0.025 - 0.012 * sa
            pe.y = 0.35 * pe.y + 0.65 * y_target
            v.co = e2b(pe.x, pe.y, pe.z)

        ext = bmesh.ops.extrude_edge_only(bm_t, edges=neck_bdr_es)
        ext_vs = [g for g in ext["geom"] if isinstance(g, bmesh.types.BMVert)]
        ext_fs = [g for g in ext["geom"] if isinstance(g, bmesh.types.BMFace)]
        for v in ext_vs:
            pe = b2e(v.co)
            dx, dz = pe.x - t_ncx, pe.z - t_ncz
            r = max(math.hypot(dx, dz), 1e-4)
            ca, sa = dx / r, dz / r
            pe.x = t_ncx + ca * (t_nk_rx + 0.003)
            pe.z = t_ncz + sa * (t_nk_rz + 0.003)
            pe.y = neck_e.y - 0.020 - 0.011 * sa
            v.co = e2b(pe.x, pe.y, pe.z)
        bm_t.normal_update()
        for f in ext_fs:
            f.material_index = 0
            f.smooth = True
            if b2e(f.normal).y < 0.0:
                f.normal_flip()

    # Pure Laplacian cloth ironing (NO negative Taubin fold-sharpening!) + dedicated smooth-only
    # ironing on the front-side anterior deltoid/pectoral crease zone so jagged sawtooth staircase
    # ridges vanish completely while gentle outward normal inflation (+2.0 mm) preserves silhouette!
    inner_tv = [v for v in bm_t.verts if not v.is_boundary]
    for _ in range(8):
        if inner_tv:
            bmesh.ops.smooth_vert(bm_t, verts=inner_tv, factor=0.45, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    pect_deltoid_vs = [
        v for v in inner_tv
        if b2e(v.co).y > pelv_e.y + 0.18
        and 0.055 < abs(b2e(v.co).x) < 0.245
        and b2e(v.co).z > -0.020
    ]
    for _ in range(10):
        if pect_deltoid_vs:
            bmesh.ops.smooth_vert(bm_t, verts=pect_deltoid_vs, factor=0.58, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    bm_t.normal_update()
    for v in inner_tv:
        pe = b2e(v.co)
        # Gentle +2.0 mm outward lift on smoothed upper torso so smoothing never shrinks into body
        if pe.y > pelv_e.y + 0.10 and math.hypot(pe.x - t_ncx, pe.z - t_ncz) > 0.088:
            v.co += v.normal.normalized() * 0.0020

    # Level the skirt hem cleanly with an exact horizontal bisect so the slate-grey bottom border
    # runs uniformly 2.2 cm high all around the skirt with ZERO vertical climbing side patches!
    skirt_bdr_ys = [b2e(v.co).y for v in bm_t.verts if v.is_boundary and b2e(v.co).y < pelv_e.y - 0.10]
    skirt_cut_y = (sorted(skirt_bdr_ys)[int(len(skirt_bdr_ys) * 0.75)] if skirt_bdr_ys else pelv_e.y - 0.25)
    hem_trim_y = skirt_cut_y + 0.022
    geom_t = list(bm_t.verts) + list(bm_t.edges) + list(bm_t.faces)
    bmesh.ops.bisect_plane(
        bm_t, geom=geom_t,
        plane_co=Vector((0.0, 0.0, skirt_cut_y)),
        plane_no=Vector((0.0, 0.0, 1.0)),
        clear_inner=True, clear_outer=False,
    )
    geom_t2 = list(bm_t.verts) + list(bm_t.edges) + list(bm_t.faces)
    bmesh.ops.bisect_plane(
        bm_t, geom=geom_t2,
        plane_co=Vector((0.0, 0.0, hem_trim_y)),
        plane_no=Vector((0.0, 0.0, 1.0)),
        clear_inner=False, clear_outer=False,
    )

    # Razor-straight sleeve cuff bisect on BOTH left & right upper arms (`t_arm = 0.675`) so the
    # ivory surcoat-to-slate under-sleeve seam has ZERO blocky pixelated stair-step triangles!
    ua_l_vec = (el_l_e - sh_l_e)
    ua_l_len = max(ua_l_vec.length, 0.1)
    ua_r_vec = (el_r_e - sh_r_e)
    ua_r_len = max(ua_r_vec.length, 0.1)
    for sgn, sh_p, ua_v in ((1.0, sh_l_e, ua_l_vec), (-1.0, sh_r_e, ua_r_vec)):
        cut_e = sh_p + ua_v * 0.675
        cut_co_b = e2b(cut_e.x, cut_e.y, cut_e.z)
        ua_dir_e = ua_v.normalized()
        cut_no_b = e2b(ua_dir_e.x, ua_dir_e.y, ua_dir_e.z).normalized()
        arm_fs = [
            f for f in bm_t.faces
            if (b2e(f.calc_center_median()).x * sgn) > 0.16
            and b2e(f.calc_center_median()).y > pelv_e.y + 0.10
        ]
        arm_es = list({e for f in arm_fs for e in f.edges})
        arm_vs = list({v for f in arm_fs for v in f.verts})
        if arm_fs:
            bmesh.ops.bisect_plane(
                bm_t, geom=arm_vs + arm_es + arm_fs,
                plane_co=cut_co_b,
                plane_no=cut_no_b,
                clear_inner=False, clear_outer=False,
            )
    bm_t.normal_update()

    # Separate ivory short-sleeve surcoat from cool slate-grey fitted lower under-sleeves cleanly!
    # Restrict sleeve check strictly above waist (`c.y > pelv_e.y + 0.10`) so skirt sides stay ivory!
    for f in bm_t.faces:
        c = b2e(f.calc_center_median())
        in_lower_sleeve = False
        if c.y > pelv_e.y + 0.10:
            if c.x > 0.16:
                t_arm = (c - sh_l_e).dot(ua_l_vec) / (ua_l_len * ua_l_len)
                if t_arm > 0.675 + 1e-4:
                    in_lower_sleeve = True
            elif c.x < -0.16:
                t_arm = (c - sh_r_e).dot(ua_r_vec) / (ua_r_len * ua_r_len)
                if t_arm > 0.675 + 1e-4:
                    in_lower_sleeve = True
        if c.y < hem_trim_y - 1e-4 or in_lower_sleeve:
            f.material_index = 1
        else:
            f.material_index = 0

    bmesh.ops.triangulate(bm_t, faces=bm_t.faces, quad_method="BEAUTY")
    bmesh.ops.dissolve_degenerate(bm_t, dist=1e-5, edges=bm_t.edges)
    for f in bm_t.faces:
        f.smooth = True
    for e in bm_t.edges:
        e.smooth = True
    bm_t.to_mesh(tunic.data)
    bm_t.free()
    tunic.data.update()
    ensure_outward_clothing_normals(tunic, pelv_e)

    # 5. Trim `female_sportsuit01` strictly to Sleek Fitted Charcoal-Slate Echani Martial Leggings
    #    starting cleanly at mid-hip (`pelv_e.y - 0.12`, 13 cm tucked INSIDE the mid-thigh tunic
    #    skirt!) down into the mid-calf boots -> ZERO hip poke-through through the ivory tunic skirt!
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    bm_lg = bmesh.new()
    bm_lg.from_mesh(leggings.data)
    del_lg_v = [
        v for v in bm_lg.verts
        if b2e(v.co).y > pelv_e.y - 0.12 or b2e(v.co).y < boot_top_y - 0.045
    ]
    if del_lg_v:
        bmesh.ops.delete(bm_lg, geom=del_lg_v, context="VERTS")
    bmesh.ops.dissolve_degenerate(bm_lg, dist=1e-5, edges=bm_lg.edges)
    # Cap open top (hidden inside tunic skirt) & bottom (hidden inside boots) loops of both leg
    # tubes into watertight closed manifolds so `apply_all_modifiers` / `recalc_face_normals` is
    # mathematically guaranteed to orient 100% of leg normals strictly OUTWARD before Cycles baking!
    bdr_edges = [e for e in bm_lg.edges if e.is_boundary]
    if bdr_edges:
        bmesh.ops.holes_fill(bm_lg, edges=bdr_edges, sides=0)
    bmesh.ops.triangulate(bm_lg, faces=bm_lg.faces)
    bmesh.ops.recalc_face_normals(bm_lg, faces=bm_lg.faces)
    for f in bm_lg.faces:
        f.smooth = True
    bm_lg.to_mesh(leggings.data)
    bm_lg.free()
    leggings.data.update()
    ensure_outward_clothing_normals(leggings, pelv_e)

    # 6. Smooth Mid-Calf Dark Sparring-Worn Leather Martial Boots (`~1,800` tris smooth!)
    bm_bt = bmesh.new()
    bm_bt.from_mesh(boots.data)
    inner_bv = [v for v in bm_bt.verts if not v.is_boundary and b2e(v.co).y > 0.035]
    for _ in range(3):
        if inner_bv:
            bmesh.ops.smooth_vert(bm_bt, verts=inner_bv, factor=0.35, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    bmesh.ops.dissolve_degenerate(bm_bt, dist=1e-5, edges=bm_bt.edges)
    bm_bt.to_mesh(boots.data)
    bm_bt.free()
    boots.data.update()
    decimate_preserving_uvs_and_weights(boots, 0.30)
    ensure_outward_clothing_normals(boots, pelv_e)

    # 7. Add Surface-Conformed Curved Echani Collar, Outer Shoulder Stoles, Obi, Bracers & Buckles
    tunic_objs: list[bpy.types.Object] = [tunic]
    gear_objs: list[bpy.types.Object] = [leggings, boots]
    metal_objs: list[bpy.types.Object] = []
    add_echani_handmaiden_martial_kit(tunic, boots, human, tunic_objs, gear_objs, metal_objs, bones, mats)

    # 8. Process Living Icy Echani Eyes, MASK Brows/Lashes & UNCUT Silver-White `short02` Hair
    eyes = build_living_echani_eyes(eyes, tmp_dir, tex_size=512)
    eyebrows, eyelashes = process_echani_brows_and_lashes(eyebrows, eyelashes, tmp_dir)
    hair = process_echani_silver_hair(hair, head_e, tmp_dir)

    # 9. Bake Living Pale Echani Three-Zone Dermal PBR + Smooth Local AO on UNCUT Native Head UV!
    #    Hide ALL non-skin occluders so hair/collar NEVER cast noisy grey-olive AO onto cheek/jaw!
    skin_tex_path = mpfb_asset_dir("skins", "young_caucasian_female") / "young_lightskinned_female_diffuse.png"
    paint_echani_dermal_zones(human, head_e, neck_e)
    dermal_mat = build_echani_dermal_shader_for_bake(skin_tex_path, tmp_dir)
    human.data.materials.clear()
    human.data.materials.append(dermal_mat)

    skin_occluders = [eyes, eyebrows, eyelashes, hair] + tunic_objs + gear_objs + metal_objs
    for ho in skin_occluders:
        ho.hide_render = True
    hero_skin = bake_uncut_skin_preserving_native_uv(human, res=res)
    for ho in skin_occluders:
        ho.hide_render = False

    # 10. Dedicated High-Density Smooth-AO Cycles CPU Bakes (Tunic / Leather Gear / Silver Hardware)!
    hide_for_tunic = [hero_skin, eyes, eyebrows, eyelashes, hair] + gear_objs + metal_objs
    hero_tunic = bake_clean_pbr_zone(
        "Brianna_Echani_Tunic", tunic_objs, hide_for_tunic,
        res=res, max_albedo_srgb=0.77, ao_floor=0.72, ao_sigma=1.8, ao_samples=36, ao_distance=0.08,
    )
    hide_for_gear = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_tunic] + metal_objs
    hero_gear = bake_clean_pbr_zone(
        "Brianna_Echani_Gear", gear_objs, hide_for_gear,
        res=res, max_albedo_srgb=0.77, ao_floor=0.66, ao_sigma=1.6, ao_samples=36, ao_distance=0.10,
    )
    hide_for_metal = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_tunic, hero_gear]
    hero_metal = bake_clean_pbr_zone(
        "Brianna_Echani_Hardware", metal_objs, hide_for_metal,
        res=512, max_albedo_srgb=0.77, ao_floor=0.66, ao_sigma=1.5, ao_samples=32, ao_distance=0.07,
    )

    export_meshes = [hero_skin, eyes, eyebrows, eyelashes, hair, hero_tunic, hero_gear, hero_metal]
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

    # 11. Transform to Native KOTOR II Odyssey `+Z-up`, `+Y` Forward, `1.720 m`, `min_z = 0.000`
    joints_k2 = transform_to_odyssey_k2_and_ground(export_meshes, joints_b, target_height=1.720)
    for m_obj in export_meshes:
        fb = "head_g" if m_obj in (eyes, eyebrows, eyelashes, hair) else "torsoUpr_g"
        remap_weights_pr_human_v1(m_obj, fallback_bone=fb)

    arm_obj = build_pr_human_v1_armature("pr_npc_brianna", joints_k2)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    # 12. Export glTF 2.0 Binary `.glb` (`export_yup=False`) & Run 7-Point Verification Gate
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
    print(f"[brianna] Finished in {time.time() - t_start:.1f}s -> {out_glb}")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Brianna (The Handmaiden) PR_Human_v1 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_npc_brianna.glb")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--threads", type=int, default=4)
    args = ap.parse_args(argv)
    build_companion_brianna(args.out, res=args.res, threads=args.threads)


if __name__ == "__main__":
    main()
