#!/usr/bin/env python3
"""
Clean-room Blender 4.5 procedural hero generator for Superboss #1:
  Prototype Mining Droid (`pack/models/pr_furnace_boss.glb`)

Builds a photoreal, multi-material, heavily beveled ~45k-tri industrial blast-furnace
mining mech with 2048px procedural PBR texture sets (Albedo, ORM, Tangent Normal, Emissive),
true 3D helical carbide mining drills, deeply recessed iron-grated molten furnace hearth,
exposed chrome hydraulic pistons, oxidized copper Tesla capacitor coils, twin rear ion
thruster nacelles, and exact 32-joint Odyssey `C_CondrdM` (`s_pr_furnace_boss.mdl`) skinning
with `extras.odyssey_z_up = true`.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/assets/build_furnace_boss_glb.py
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import tempfile
import zlib
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Quaternion, Vector


REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_GLB = REPO_ROOT / "pack" / "models" / "pr_furnace_boss.glb"

# Exact 32-joint Odyssey C_CondrdM (`s_pr_furnace_boss.mdl`) skeleton in native +Z-up space.
# Preserves 1:1 bone names, hierarchy, rest TRS, and inverseBindMatrices across all 16+ clips.
SKELETON_JOINTS: list[dict] = [
    {"name": "c_condrdm", "parent": None, "t": [0.0, 0.0, 0.0], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "camerahook", "parent": "c_condrdm", "t": [0.00667669, 0.175777, 2.37482], "r": [-8.438e-6, 0.00157405, 0.0059016, 0.99998134]},
    {"name": "cutscenedummy", "parent": "c_condrdm", "t": [-0.00161813, 2.30521e-5, 0.0], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "rootdummy", "parent": "cutscenedummy", "t": [-0.00294479, -0.0281093, 1.41752], "r": [0.5000007, 0.5000007, 0.5000007, 0.49999788]},
    {"name": "pelvis_g", "parent": "rootdummy", "t": [-0.01191381, -0.00751879, -0.00044227], "r": [-0.50000006, -0.50000006, -0.50000012, 0.49999982]},
    {"name": "lthigh_g", "parent": "pelvis_g", "t": [-0.21, 0.01, -0.18], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "lshin_g", "parent": "lthigh_g", "t": [-0.01, 0.0, -0.53], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "lfoot_g", "parent": "lshin_g", "t": [-0.01, 0.01, -0.56], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "rthigh_g", "parent": "pelvis_g", "t": [0.21, 0.01, -0.18], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "rshin", "parent": "rthigh_g", "t": [0.01, 0.0, -0.53], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "rfoot_g", "parent": "rshin", "t": [0.01, 0.01, -0.56], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "torso_g", "parent": "pelvis_g", "t": [0.0, 0.01, 0.27], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "head_g", "parent": "torso_g", "t": [0.0, -0.01, 0.57], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "talkdummy", "parent": "head_g", "t": [-0.0008251, 0.160492, -0.00302739], "r": [0.5049845, 0.49496472, 0.5049836, 0.4949668]},
    {"name": "impact", "parent": "torso_g", "t": [-0.0204273, 0.268028, 0.297605], "r": [0.5000007, 0.5000007, 0.5000007, 0.4999979]},
    {"name": "lupper_g", "parent": "torso_g", "t": [-0.49, -0.04, 0.33], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "lforearm_g", "parent": "lupper_g", "t": [-0.40, -0.01, 0.0], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "lfngr01_g", "parent": "lforearm_g", "t": [-0.56, 0.04, 0.08], "r": [-0.20037037, 0.0, 0.0, 0.97972023]},
    {"name": "lfngr02_g", "parent": "lforearm_g", "t": [-0.57, 0.06, -0.05], "r": [-0.9223953, 0.0328935, -0.0806281, 0.3763032]},
    {"name": "lfngr03_g", "parent": "lforearm_g", "t": [-0.56, -0.07, -0.01], "r": [0.7055159, 0.04740186, 0.04740181, 0.70551646]},
    {"name": "l_drill_spin", "parent": "lforearm_g", "t": [-0.53, 0.0, 0.002], "r": [0.0, 0.0, 0.7071058, 0.7071077]},
    {"name": "rupper_g", "parent": "torso_g", "t": [0.49, -0.04, 0.33], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "rforearm_g", "parent": "rupper_g", "t": [0.40, -0.01, -0.01], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "handconjure", "parent": "rforearm_g", "t": [0.6670788, 0.035475, 0.0241886], "r": [-0.0011071, -0.7029222, 0.001119, 0.7112651]},
    {"name": "rbullet", "parent": "rforearm_g", "t": [0.6628719, 0.0362475, 0.0245533], "r": [0.0, -0.7071082, 0.0, 0.70710534]},
    {"name": "rfngr01_g", "parent": "rforearm_g", "t": [0.56, 0.04, 0.09], "r": [-0.1884679, -0.0511773, 0.0086167, 0.9807072]},
    {"name": "rfngr02_g", "parent": "rforearm_g", "t": [0.56, 0.05, -0.04], "r": [-0.9256019, -0.0228393, 0.0565931, 0.3735461]},
    {"name": "rfngr03_g", "parent": "rforearm_g", "t": [0.56, -0.06, 0.01], "r": [0.704162, -0.0435068, -0.043704, 0.7073564]},
    {"name": "r_drill_spin", "parent": "rforearm_g", "t": [0.53, 0.0, 0.012], "r": [0.0, 0.0, -0.7071077, 0.7071058]},
    {"name": "headconjure", "parent": "c_condrdm", "t": [0.00783812, 0.197508, 2.82519], "r": [-8.438e-6, 0.00157405, 0.0059016, 0.99998134]},
    {"name": "neck", "parent": "c_condrdm", "t": [0.0201296, -0.120707, 1.40212], "r": [0.0, 0.0, 0.0, 1.0]},
    {"name": "waist01", "parent": "c_condrdm", "t": [0.02, -0.01, 1.59], "r": [0.0, 0.0, 0.0, 1.0]},
]

JOINT_INDEX = {j["name"]: idx for idx, j in enumerate(SKELETON_JOINTS)}


def compute_joint_world_matrices() -> list[np.ndarray]:
    def q_to_m(q):
        x, y, z, w = q
        n = math.sqrt(x * x + y * y + z * z + w * w)
        if n > 1e-8:
            x, y, z, w = x / n, y / n, z / n, w / n
        return np.array([
            [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w), 0.0],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w), 0.0],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y), 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ], dtype=np.float64)

    world: dict[str, np.ndarray] = {}
    out: list[np.ndarray] = []
    for j in SKELETON_JOINTS:
        M = q_to_m(j["r"])
        M[:3, 3] = j["t"]
        if j["parent"] is not None:
            M = world[j["parent"]] @ M
        world[j["name"]] = M
        out.append(M)
    return out


JOINT_WORLD = compute_joint_world_matrices()
JOINT_POS = {SKELETON_JOINTS[i]["name"]: Vector(JOINT_WORLD[i][:3, 3]) for i in range(len(SKELETON_JOINTS))}


# ---------------------------------------------------------------------------
# Procedural High-Res Photoreal PBR Texture Generators (NumPy -> PNG -> Blender)
# ---------------------------------------------------------------------------

def tileable_noise(res: int, freq: int, seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    grid = rng.random((freq, freq), dtype=np.float32)
    y = np.linspace(0, freq, res, endpoint=False, dtype=np.float32)
    x = np.linspace(0, freq, res, endpoint=False, dtype=np.float32)
    yi = np.floor(y).astype(np.int32)
    xi = np.floor(x).astype(np.int32)
    yf = y - yi
    xf = x - xi
    yf = yf * yf * (3.0 - 2.0 * yf)
    xf = xf * xf * (3.0 - 2.0 * xf)
    y0 = yi % freq
    y1 = (yi + 1) % freq
    x0 = xi % freq
    x1 = (xi + 1) % freq
    g00 = grid[np.ix_(y0, x0)]
    g10 = grid[np.ix_(y1, x0)]
    g01 = grid[np.ix_(y0, x1)]
    g11 = grid[np.ix_(y1, x1)]
    top = g00 * (1.0 - xf[None, :]) + g01 * xf[None, :]
    bot = g10 * (1.0 - xf[None, :]) + g11 * xf[None, :]
    return top * (1.0 - yf[:, None]) + bot * yf[:, None]


def fbm(res: int, octaves: list[tuple[int, float]], seed: int) -> np.ndarray:
    acc = np.zeros((res, res), dtype=np.float32)
    wsum = 0.0
    for k, (freq, amp) in enumerate(octaves):
        acc += amp * tileable_noise(res, freq, seed + k * 37)
        wsum += amp
    return acc / max(wsum, 1e-6)


def height_to_normal(height: np.ndarray, strength: float = 2.8) -> np.ndarray:
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    dy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx = -dx
    ny = dy  # OpenGL +Y tangent-space normal
    nz = np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    rgb = np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1)
    return np.clip(rgb, 0.0, 1.0)


def _encode_png_rgba(rgba_u8: np.ndarray) -> bytes:
    """Pure-Python deterministic RGBA8 PNG encoder (zero external deps, immune to Blender headless pack bugs)."""
    h, w, _ = rgba_u8.shape
    raw_rows = np.concatenate([np.zeros((h, 1), dtype=np.uint8), rgba_u8.reshape(h, w * 4)], axis=1).tobytes()
    compressed = zlib.compress(raw_rows, level=6)

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", compressed)
        + chunk(b"IEND", b"")
    )


def write_png_and_load(name: str, rgb: np.ndarray, tmp_dir: Path, non_color: bool = False):
    h, w = rgb.shape[:2]
    if rgb.shape[2] == 3:
        rgba = np.concatenate([rgb, np.ones((h, w, 1), dtype=np.float32)], axis=-1)
    else:
        rgba = rgb
    rgba_u8 = np.clip(np.rint(rgba * 255.0), 0, 255).astype(np.uint8)
    path = tmp_dir / f"{name}.png"
    path.write_bytes(_encode_png_rgba(rgba_u8))
    img = bpy.data.images.load(str(path), check_existing=False)
    img.name = name
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pack()
    return img


def make_pbr_material(
    name: str,
    tmp_dir: Path,
    albedo: np.ndarray,
    orm: np.ndarray,
    normal: np.ndarray,
    emissive: np.ndarray | None = None,
    emissive_strength: float = 1.0,
) -> bpy.types.Material:
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    # BaseColor
    t_alb = nt.nodes.new("ShaderNodeTexImage")
    t_alb.image = write_png_and_load(f"{name}_albedo", albedo, tmp_dir, non_color=False)
    nt.links.new(t_alb.outputs["Color"], bsdf.inputs["Base Color"])

    # ORM (R=AO, G=Roughness, B=Metallic)
    t_orm = nt.nodes.new("ShaderNodeTexImage")
    t_orm.image = write_png_and_load(f"{name}_orm", orm, tmp_dir, non_color=True)
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(t_orm.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    # glTF AO socket node group (standard Blender glTF exporter hook)
    gltf_ao = nt.nodes.new("ShaderNodeGroup")
    ao_tree = bpy.data.node_groups.get("glTF Material Output")
    if ao_tree is None:
        ao_tree = bpy.data.node_groups.new("glTF Material Output", "ShaderNodeTree")
        ao_tree.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_ao.node_tree = ao_tree
    nt.links.new(sep.outputs["Red"], gltf_ao.inputs["Occlusion"])

    # Tangent Normal
    t_nrm = nt.nodes.new("ShaderNodeTexImage")
    t_nrm.image = write_png_and_load(f"{name}_normal", normal, tmp_dir, non_color=True)
    nmap = nt.nodes.new("ShaderNodeNormalMap")
    nmap.inputs["Strength"].default_value = 1.0
    nt.links.new(t_nrm.outputs["Color"], nmap.inputs["Color"])
    nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    # Emissive (Entry #153 bloom-safe clamp <= 0.72)
    if emissive is not None:
        t_em = nt.nodes.new("ShaderNodeTexImage")
        t_em.image = write_png_and_load(f"{name}_emissive", emissive, tmp_dir, non_color=False)
        nt.links.new(t_em.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = min(float(emissive_strength), 0.72)

    return mat


def build_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}

    # 1. M_CastIron_Carapace (1024x1024): photoreal forged sand-cast gunmetal iron with organic
    #    cast pitting, irregular hammered roughness, warm Peragus rust blooms, vertical oil/soot
    #    streaks, and subtle chipped steel micro-scratches (zero artificial checkerboard grid!).
    res = 1024
    n_macro = fbm(res, [(4, 0.45), (8, 0.30), (16, 0.15), (32, 0.10)], 101)
    n_micro = fbm(res, [(32, 0.35), (64, 0.35), (128, 0.30)], 202)
    n_pitting = tileable_noise(res, 256, 211)
    n_rust = fbm(res, [(6, 0.45), (16, 0.35), (48, 0.20)], 303)
    n_scratch = tileable_noise(res, 128, 404)

    yy, xx = np.mgrid[0:res, 0:res].astype(np.float32) / res
    # Organic vertical oil/soot gravity streaks & foundry heat discoloration
    n_streak = tileable_noise(res, 24, 419)
    streak_drip = np.clip((np.sin(xx * math.tau * 14.0 + n_streak * 6.5) * 0.5 + 0.5) * (0.35 + 0.65 * (1.0 - yy)), 0.0, 1.0)

    # Subtle recessed welded foundry plate seams (2x2 large plates, dark recessed only — NO bright grid outlines!)
    gx = np.minimum(np.mod(xx * 2.0, 1.0), 1.0 - np.mod(xx * 2.0, 1.0))
    gy = np.minimum(np.mod(yy * 2.0, 1.0), 1.0 - np.mod(yy * 2.0, 1.0))
    seam = np.clip(1.0 - np.minimum(gx, gy) * 165.0, 0.0, 1.0) * (0.45 + 0.55 * n_micro)

    # Fine organic scratches, crevice iron-oxide rust blooms, and dark foundry soot
    scratches = np.clip((n_scratch - 0.87) * 9.0, 0.0, 1.0) * np.clip(n_macro * 1.3, 0.0, 1.0)
    rust_mask = np.clip((n_rust - 0.50) * 3.4, 0.0, 1.0) * (0.55 + 0.45 * (1.0 - n_macro))
    soot_mask = np.clip((1.0 - n_macro) * 0.95 - 0.22 + streak_drip * 0.26, 0.0, 1.0)
    pits = np.clip((0.28 - n_pitting) * 4.5, 0.0, 1.0)

    # Deep forged gunmetal charcoal cast-iron base -> warm Peragus rust -> carbon soot -> fine silver edge chips
    base = np.zeros((res, res, 3), dtype=np.float32)
    base[..., 0] = 0.155 + 0.078 * n_macro + 0.036 * n_micro - 0.04 * pits
    base[..., 1] = 0.165 + 0.082 * n_macro + 0.036 * n_micro - 0.04 * pits
    base[..., 2] = 0.184 + 0.088 * n_macro + 0.038 * n_micro - 0.04 * pits
    # Warm Peragus iron-oxide rust blooms
    rust_col = np.array([0.42, 0.17, 0.075], dtype=np.float32)
    base = base * (1.0 - rust_mask[..., None] * 0.68) + rust_col * (rust_mask[..., None] * 0.68)
    # Carbon soot & oil streaks
    base *= (1.0 - soot_mask[..., None] * 0.42)
    # Organic fine bare-steel scratches & weld highlights (NO uniform grid!)
    steel_col = np.array([0.68, 0.72, 0.78], dtype=np.float32)
    wear_amt = np.clip(scratches * 0.72 + np.clip((n_micro - 0.74) * 3.2, 0.0, 0.35), 0.0, 0.78)
    base = base * (1.0 - wear_amt[..., None]) + steel_col * wear_amt[..., None]
    base *= (1.0 - seam[..., None] * 0.70)

    ao = np.clip(1.0 - seam * 0.65 - soot_mask * 0.20 - pits * 0.22 - rust_mask * 0.12, 0.24, 1.0)
    rough = np.clip(0.48 + 0.24 * n_micro + 0.22 * rust_mask + 0.16 * soot_mask - 0.24 * wear_amt, 0.22, 0.88)
    metal = np.clip(0.68 - 0.45 * rust_mask - 0.30 * soot_mask + 0.20 * wear_amt, 0.14, 0.90)
    orm = np.stack([ao, rough, metal], axis=-1)

    height = 0.50 * n_micro + 0.25 * n_macro - 0.55 * seam - 0.35 * pits - 0.18 * scratches
    nrm = height_to_normal(height, strength=3.6)
    mats["cast_iron"] = make_pbr_material("M_CastIron_Carapace", tmp_dir, np.clip(base, 0, 1), orm, nrm)

    # 2. M_Hazard_Trim (512x512): heavily worn, oil-stained weathered industrial ochre & charcoal chevrons
    res_h = 512
    nh1 = fbm(res_h, [(6, 0.5), (16, 0.3), (48, 0.2)], 505)
    nh2 = fbm(res_h, [(32, 0.5), (96, 0.5)], 606)
    yh, xh = np.mgrid[0:res_h, 0:res_h].astype(np.float32) / res_h
    diag = np.mod((xh + yh) * 7.0, 1.0)
    stripe = np.clip((np.abs(diag - 0.5) - 0.23) * 38.0 + 0.5, 0.0, 1.0)
    chip = np.clip((nh2 - 0.62) * 5.2 + (nh1 - 0.66) * 3.0, 0.0, 1.0)
    ochre = np.array([0.70, 0.46, 0.12], dtype=np.float32)  # realistic weathered industrial ochre (sRGB)
    charcoal = np.array([0.11, 0.12, 0.14], dtype=np.float32)
    bare = np.array([0.66, 0.70, 0.75], dtype=np.float32)
    alb_h = ochre * stripe[..., None] + charcoal * (1.0 - stripe[..., None])
    alb_h *= (0.72 + 0.34 * nh1[..., None])
    alb_h = alb_h * (1.0 - chip[..., None] * 0.85) + bare * (chip[..., None] * 0.85)
    ao_h = np.clip(0.84 + 0.16 * nh1, 0.52, 1.0)
    rough_h = np.clip(0.56 + 0.20 * nh2 - 0.30 * chip, 0.26, 0.84)
    metal_h = np.clip(0.16 + 0.64 * chip, 0.10, 0.84)
    orm_h = np.stack([ao_h, rough_h, metal_h], axis=-1)
    nrm_h = height_to_normal(0.35 * nh2 - 0.28 * chip + 0.08 * stripe, strength=2.6)
    mats["hazard_trim"] = make_pbr_material("M_Hazard_Trim", tmp_dir, np.clip(alb_h, 0, 1), orm_h, nrm_h)

    # 3. M_Machined_Steel (1024x1024): gleaming anisotropic brushed steel & chrome hydraulics
    res_s = 1024
    ns_macro = fbm(res_s, [(8, 0.5), (24, 0.3), (64, 0.2)], 707)
    ns_fine = tileable_noise(res_s, 128, 808)
    streak = tileable_noise(res_s, 64, 909)
    ys, xs = np.mgrid[0:res_s, 0:res_s].astype(np.float32) / res_s
    lathe = 0.5 + 0.5 * np.sin(ys * math.tau * 140.0 + streak * 2.5)
    alb_s = np.zeros((res_s, res_s, 3), dtype=np.float32)
    alb_s[..., 0] = 0.70 + 0.12 * ns_macro + 0.06 * lathe
    alb_s[..., 1] = 0.74 + 0.12 * ns_macro + 0.06 * lathe
    alb_s[..., 2] = 0.80 + 0.12 * ns_macro + 0.06 * lathe
    grime_s = np.clip((0.40 - ns_macro) * 2.6, 0.0, 1.0)
    alb_s *= (1.0 - grime_s[..., None] * 0.44)
    ao_s = np.clip(0.86 + 0.14 * ns_macro, 0.56, 1.0)
    rough_s = np.clip(0.20 + 0.14 * ns_fine + 0.26 * grime_s - 0.04 * lathe, 0.14, 0.56)
    metal_s = np.clip(0.84 - 0.32 * grime_s, 0.45, 0.90)
    orm_s = np.stack([ao_s, rough_s, metal_s], axis=-1)
    nrm_s = height_to_normal(0.32 * lathe + 0.28 * ns_fine + 0.20 * ns_macro, strength=2.0)
    mats["machined_steel"] = make_pbr_material("M_Machined_Steel", tmp_dir, np.clip(alb_s, 0, 1), orm_s, nrm_s)

    # 4. M_Drill_Carbide (512x512): forged dark tungsten-carbide drill augers with authentic straw ->
    #    cobalt heat-blued temper bands AND blazing incandescent orange-red scorching drill TIPS!
    res_d = 512
    nd = fbm(res_d, [(12, 0.5), (48, 0.3), (128, 0.2)], 1111)
    yd, xd = np.mgrid[0:res_d, 0:res_d].astype(np.float32) / res_d
    # yd=0 (top of PNG = glTF v=0 = drill BASE after UV fix) -> yd=1 (bottom of PNG = glTF v=1 = drill TIP!)
    tip_heat = np.clip((yd - 0.56) / 0.44, 0.0, 1.0)
    blue_band = np.exp(-((yd - 0.64) / 0.12) ** 2)
    straw_band = np.exp(-((yd - 0.46) / 0.12) ** 2)
    alb_d = np.zeros((res_d, res_d, 3), dtype=np.float32)
    alb_d[..., 0] = 0.26 + 0.14 * nd + 0.28 * straw_band + 0.10 * blue_band
    alb_d[..., 1] = 0.28 + 0.14 * nd + 0.18 * straw_band + 0.16 * blue_band
    alb_d[..., 2] = 0.32 + 0.15 * nd - 0.04 * straw_band + 0.38 * blue_band
    em_d = np.zeros((res_d, res_d, 3), dtype=np.float32)
    glow_tip = np.clip((yd - 0.72) / 0.28, 0.0, 1.0) ** 1.35 * (0.72 + 0.28 * nd)
    em_d[..., 0] = glow_tip * 1.0
    em_d[..., 1] = glow_tip * 0.44
    em_d[..., 2] = glow_tip * 0.08
    rough_d = np.clip(0.24 + 0.18 * nd - 0.06 * tip_heat, 0.16, 0.50)
    metal_d = np.clip(0.82 - 0.10 * nd, 0.65, 0.88)
    orm_d = np.stack([np.ones_like(nd) * 0.92, rough_d, metal_d], axis=-1)
    flute_grooves = 0.5 + 0.5 * np.sin((xd * 12.0 + yd * 6.0) * math.tau)
    nrm_d = height_to_normal(0.40 * nd + 0.22 * flute_grooves, strength=2.6)
    mats["drill_carbide"] = make_pbr_material(
        "M_Drill_Carbide", tmp_dir, np.clip(alb_d, 0, 1), orm_d, nrm_d, emissive=np.clip(em_d, 0, 1), emissive_strength=0.72
    )

    # 5. M_Copper_Coils (512x512): burnished oxidized copper/bronze Tesla induction windings & verdigris patina
    res_c = 512
    nc = fbm(res_c, [(8, 0.5), (32, 0.3), (96, 0.2)], 1212)
    yc, xc = np.mgrid[0:res_c, 0:res_c].astype(np.float32) / res_c
    windings = 0.5 + 0.5 * np.sin(yc * math.tau * 56.0)
    patina = np.clip((nc - 0.64) * 3.4, 0.0, 1.0)
    copper = np.array([0.84, 0.46, 0.22], dtype=np.float32)
    oxide = np.array([0.24, 0.44, 0.38], dtype=np.float32)
    alb_c = copper * (0.76 + 0.28 * windings[..., None])
    alb_c = alb_c * (1.0 - patina[..., None] * 0.45) + oxide * (patina[..., None] * 0.45)
    ao_c = np.clip(0.74 + 0.26 * windings, 0.48, 1.0)
    rough_c = np.clip(0.24 + 0.20 * nc + 0.30 * patina, 0.18, 0.72)
    metal_c = np.clip(0.82 - 0.42 * patina, 0.34, 0.88)
    orm_c = np.stack([ao_c, rough_c, metal_c], axis=-1)
    nrm_c = height_to_normal(0.60 * windings + 0.22 * nc, strength=3.2)
    mats["copper_coils"] = make_pbr_material("M_Copper_Coils", tmp_dir, np.clip(alb_c, 0, 1), orm_c, nrm_c)

    # 6. M_Dark_Rubber (512x512): deeply ribbed vulcanized charcoal industrial rubber bellows & braided cables
    res_r = 512
    nr = fbm(res_r, [(16, 0.6), (64, 0.4)], 1313)
    yr, xr = np.mgrid[0:res_r, 0:res_r].astype(np.float32) / res_r
    ribs = 0.5 + 0.5 * np.sin(yr * math.tau * 28.0)
    alb_r = np.stack([0.10 + 0.045 * nr + 0.04 * ribs, 0.105 + 0.045 * nr + 0.04 * ribs, 0.12 + 0.048 * nr + 0.04 * ribs], axis=-1)
    orm_r = np.stack([np.clip(0.58 + 0.42 * ribs, 0.38, 1.0), np.clip(0.72 + 0.14 * nr, 0.60, 0.90), np.full_like(nr, 0.06)], axis=-1)
    nrm_r = height_to_normal(0.75 * ribs + 0.20 * nr, strength=3.8)
    mats["dark_rubber"] = make_pbr_material("M_Dark_Rubber", tmp_dir, np.clip(alb_r, 0, 1), orm_r, nrm_r)

    # 7. M_Furnace_Magma (512x512): roaring molten orange-crimson blast-furnace coal/slag bed
    #    with dark cracked obsidian slag islands and incandescent gold-amber fire veins (no headlight blow-out!)
    res_m = 512
    nm1 = fbm(res_m, [(4, 0.42), (8, 0.32), (16, 0.16), (48, 0.10)], 1414)
    nm2 = fbm(res_m, [(12, 0.5), (32, 0.3), (96, 0.2)], 1515)
    ym, xm = np.mgrid[0:res_m, 0:res_m].astype(np.float32) / res_m
    dist_c = np.sqrt((xm - 0.5) ** 2 + (ym - 0.5) ** 2)
    radial = np.clip(1.0 - dist_c * 1.48, 0.10, 1.0)
    # Sharp fiery magma fissures weaving between dark cooled furnace slag chunks!
    fissures = np.clip(1.0 - np.abs(nm1 - 0.5) * 4.8, 0.0, 1.0) ** 1.3
    embers = np.clip((nm2 - 0.32) * 1.65, 0.0, 1.0)
    heat = np.clip((fissures * 0.85 + embers * 0.45) * (0.45 + 0.85 * radial), 0.0, 1.0)
    em_m = np.zeros((res_m, res_m, 3), dtype=np.float32)
    # Rich molten red -> blazing furnace orange -> selective golden-white center hotspots
    em_m[..., 0] = np.clip(heat * 1.35 + 0.16 * radial, 0.08, 1.0)
    em_m[..., 1] = np.clip((heat - 0.26) * 0.92, 0.01, 0.78) ** 1.25
    em_m[..., 2] = np.clip((heat - 0.72) * 1.35, 0.0, 0.34) ** 1.6
    alb_m = np.stack([
        0.07 + 0.48 * em_m[..., 0],
        0.04 + 0.26 * em_m[..., 1],
        0.03 + 0.08 * em_m[..., 2],
    ], axis=-1)
    orm_m = np.stack([np.ones_like(heat), np.clip(0.86 - 0.42 * heat, 0.28, 0.90), np.full_like(heat, 0.10)], axis=-1)
    nrm_m = height_to_normal((1.0 - fissures) * 0.72 + 0.28 * nm2, strength=3.4)
    mats["furnace_magma"] = make_pbr_material(
        "M_Furnace_Magma", tmp_dir, np.clip(alb_m, 0, 1), orm_m, nrm_m, emissive=np.clip(em_m, 0, 1), emissive_strength=0.72
    )

    # 8. M_Ion_Nozzle_Glow (256x256): recessed twin-ion turbine glow with dark concentric stator rings & deep blue rim!
    res_i = 256
    ni = fbm(res_i, [(8, 0.6), (24, 0.4)], 1616)
    yi, xi = np.mgrid[0:res_i, 0:res_i].astype(np.float32) / res_i
    di = np.sqrt((xi - 0.5) ** 2 + (yi - 0.5) ** 2)
    ri = np.clip(1.0 - di * 1.85, 0.04, 1.0)
    rings = 0.62 + 0.38 * np.sin(di * math.tau * 9.0)
    core = np.clip(ri * rings * (0.78 + 0.22 * ni), 0.04, 1.0)
    em_i = np.stack([
        np.clip((core ** 2.2) * 0.65, 0.01, 0.75),
        np.clip((core ** 1.35) * 0.92, 0.06, 0.95),
        np.clip(core * 1.25, 0.14, 1.0),
    ], axis=-1)
    alb_i = np.clip(em_i * 0.55 + 0.06, 0.0, 1.0)
    orm_i = np.stack([
        np.clip(0.82 + 0.18 * rings, 0.55, 1.0),
        np.clip(0.16 + 0.22 * (1.0 - core) + 0.08 * ni, 0.10, 0.50),
        np.clip(0.38 + 0.32 * (1.0 - core), 0.22, 0.78),
    ], axis=-1)
    nrm_i = height_to_normal(rings * 0.6 + ni * 0.4, strength=2.6)
    mats["ion_glow"] = make_pbr_material(
        "M_Ion_Nozzle_Glow", tmp_dir, alb_i, orm_i, nrm_i, emissive=np.clip(em_i, 0, 1), emissive_strength=0.72
    )

    # 9. M_Optic_Red (256x256): blazing crimson photoreceptor visor lens with molten amber-white center!
    ro = np.clip(1.0 - np.sqrt((xi - 0.5) ** 2 + (yi - 0.5) ** 2) * 1.05, 0.50, 1.0)
    em_o = np.stack([
        np.full((res_i, res_i), 1.0, dtype=np.float32),
        np.clip(0.24 + 0.42 * (ro ** 2) + 0.08 * ni, 0.0, 1.0),
        np.clip(0.06 + 0.22 * (ro ** 3), 0.0, 1.0),
    ], axis=-1)
    alb_o = np.clip(em_o * 0.78, 0.0, 1.0)
    orm_o = np.stack([
        np.clip(0.86 + 0.14 * ro, 0.60, 1.0),
        np.clip(0.08 + 0.18 * (1.0 - ro) + 0.08 * ni, 0.06, 0.34),
        np.clip(0.06 + 0.12 * (1.0 - ro), 0.04, 0.24),
    ], axis=-1)
    mats["optic_red"] = make_pbr_material(
        "M_Optic_Red", tmp_dir, alb_o, orm_o, nrm_i, emissive=em_o, emissive_strength=0.72
    )

    return mats


# ---------------------------------------------------------------------------
# BMesh Mechanical Primitives (All Beveled, Auto-UV'd, Bone-Tagged)
# ---------------------------------------------------------------------------

class MechBuilder:
    """Accumulates high-detail mechanical parts per (material, bone_name) bucket."""

    def __init__(self, mat_names: list[str]):
        self.mat_index = {m: i for i, m in enumerate(mat_names)}
        self.parts: list[tuple[bmesh.types.BMesh, int, list[tuple[int, float]]]] = []

    def add_bm(self, bm: bmesh.types.BMesh, mat_name: str, weights: list[tuple[str, float]], uv_scale: float = 1.6, uv_mode: str = "box"):
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        uv_layer = bm.loops.layers.uv.verify()
        if uv_mode == "drill_x":
            # Map X distance from drill base -> Blender V=1 (top of PNG = base) down to V=0 (bottom of PNG = glowing TIP!)
            xs = [abs(v.co.x) for v in bm.verts]
            xmin, xmax = (min(xs), max(xs)) if xs else (0.0, 1.0)
            span = max(xmax - xmin, 1e-4)
            for f in bm.faces:
                for lp in f.loops:
                    co = lp.vert.co
                    v = 1.0 - (abs(co.x) - xmin) / span
                    ang = math.atan2(co.z - 2.012, co.y + 0.08) / math.tau + 0.5
                    lp[uv_layer].uv = (ang * 2.0, v)
        elif uv_mode == "planar_y":
            # Planar front-facing projection for furnace magma core (centered 0..1)
            xs = [v.co.x for v in bm.verts]
            zs = [v.co.z for v in bm.verts]
            xmin, xmax = min(xs), max(xs)
            zmin, zmax = min(zs), max(zs)
            xspan = max(xmax - xmin, 1e-4)
            zspan = max(zmax - zmin, 1e-4)
            for f in bm.faces:
                for lp in f.loops:
                    co = lp.vert.co
                    lp[uv_layer].uv = ((co.x - xmin) / xspan, (co.z - zmin) / zspan)
        else:
            # Clean triplanar box projection
            for f in bm.faces:
                n = f.normal
                ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
                for lp in f.loops:
                    co = lp.vert.co
                    if az >= ax and az >= ay:
                        u, v = co.x * uv_scale, co.y * uv_scale
                    elif ax >= ay:
                        u, v = co.y * uv_scale, co.z * uv_scale
                    else:
                        u, v = co.x * uv_scale, co.z * uv_scale
                    lp[uv_layer].uv = (u, v)

        total_w = sum(w for _, w in weights)
        norm_w = [(JOINT_INDEX[bn], w / total_w) for bn, w in weights]
        self.parts.append((bm, self.mat_index[mat_name], norm_w))

    def box(
        self,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        mat: str,
        bone: str | list[tuple[str, float]],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.014,
        bevel_segs: int = 2,
        taper_z: tuple[float, float] = (1.0, 1.0),
        uv_scale: float = 1.6,
    ):
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=1.0)
        sx, sy, sz = size
        tx, ty = taper_z
        for v in bm.verts:
            if v.co.z > 0.0:
                v.co.x *= tx
                v.co.y *= ty
            v.co.x *= sx
            v.co.y *= sy
            v.co.z *= sz
        if bevel > 0.0:
            bmesh.ops.bevel(
                bm,
                geom=list(bm.edges),
                offset=min(bevel, min(size) * 0.38),
                segments=bevel_segs,
                affect="EDGES",
                clamp_overlap=True,
            )
        M = Matrix.Translation(center) @ Euler([math.radians(a) for a in rot_deg], "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(bm, matrix=M, verts=bm.verts)
        for f in bm.faces:
            f.smooth = True
        w = [(bone, 1.0)] if isinstance(bone, str) else bone
        self.add_bm(bm, mat, w, uv_scale=uv_scale)

    def cyl(
        self,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        r0: float,
        r1: float,
        mat: str,
        bone: str | list[tuple[str, float]],
        segs: int = 20,
        bevel: float = 0.008,
        uv_scale: float = 1.8,
        uv_mode: str = "box",
    ):
        v0, v1 = Vector(p0), Vector(p1)
        d = v1 - v0
        length = d.length
        if length < 1e-5:
            return
        bm = bmesh.new()
        bmesh.ops.create_cone(
            bm,
            cap_ends=True,
            cap_tris=False,
            segments=segs,
            radius1=r0,
            radius2=r1,
            depth=length,
        )
        if bevel > 0.0:
            cap_edges = [e for e in bm.edges if any(abs(v.co.z) > length * 0.45 for v in e.verts) and abs(e.verts[0].co.z - e.verts[1].co.z) < 1e-4]
            if cap_edges:
                bmesh.ops.bevel(
                    bm,
                    geom=cap_edges,
                    offset=min(bevel, min(r0, r1) * 0.42, length * 0.25),
                    segments=2,
                    affect="EDGES",
                    clamp_overlap=True,
                )
        q = Vector((0, 0, 1)).rotation_difference(d.normalized())
        mid = (v0 + v1) * 0.5
        M = Matrix.Translation(mid) @ q.to_matrix().to_4x4()
        bmesh.ops.transform(bm, matrix=M, verts=bm.verts)
        for f in bm.faces:
            f.smooth = True
        w = [(bone, 1.0)] if isinstance(bone, str) else bone
        self.add_bm(bm, mat, w, uv_scale=uv_scale, uv_mode=uv_mode)

    def torus(
        self,
        center: tuple[float, float, float],
        axis: tuple[float, float, float],
        major_r: float,
        minor_r: float,
        mat: str,
        bone: str | list[tuple[str, float]],
        major_segs: int = 28,
        minor_segs: int = 12,
        arc_start: float = 0.0,
        arc_end: float = math.tau,
        uv_scale: float = 2.2,
    ):
        bm = bmesh.new()
        rings = []
        closed = abs((arc_end - arc_start) - math.tau) < 1e-3
        n_steps = major_segs if closed else major_segs + 1
        for i in range(n_steps):
            t = i / major_segs
            a = arc_start + (arc_end - arc_start) * t
            ca, sa = math.cos(a), math.sin(a)
            ring = []
            for j in range(minor_segs):
                b = j / minor_segs * math.tau
                cb, sb = math.cos(b), math.sin(b)
                r = major_r + minor_r * cb
                ring.append(bm.verts.new((r * ca, r * sa, minor_r * sb)))
            rings.append(ring)
        for i in range(major_segs):
            rA = rings[i]
            rB = rings[(i + 1) % major_segs] if closed else rings[i + 1]
            for j in range(minor_segs):
                jn = (j + 1) % minor_segs
                bm.faces.new((rA[j], rB[j], rB[jn], rA[jn]))
        if not closed:
            bm.faces.new(rings[0][::-1])
            bm.faces.new(rings[-1])
        q = Vector((0, 0, 1)).rotation_difference(Vector(axis).normalized())
        M = Matrix.Translation(center) @ q.to_matrix().to_4x4()
        bmesh.ops.transform(bm, matrix=M, verts=bm.verts)
        for f in bm.faces:
            f.smooth = True
        w = [(bone, 1.0)] if isinstance(bone, str) else bone
        self.add_bm(bm, mat, w, uv_scale=uv_scale)

    def sphere(
        self,
        center: tuple[float, float, float],
        radii: tuple[float, float, float],
        mat: str,
        bone: str | list[tuple[str, float]],
        u_segs: int = 24,
        v_segs: int = 16,
        uv_scale: float = 1.8,
        uv_mode: str = "box",
    ):
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=1.0)
        rx, ry, rz = radii
        for v in bm.verts:
            v.co.x *= rx
            v.co.y *= ry
            v.co.z *= rz
            v.co += Vector(center)
        for f in bm.faces:
            f.smooth = True
        w = [(bone, 1.0)] if isinstance(bone, str) else bone
        self.add_bm(bm, mat, w, uv_scale=uv_scale, uv_mode=uv_mode)

    def pipe_curve(
        self,
        pts: list[tuple[float, float, float]],
        radius: float,
        mat: str,
        bone: str | list[tuple[str, float]],
        segs: int = 10,
    ):
        vecs = [Vector(p) for p in pts]
        if len(vecs) < 2:
            return
        bm = bmesh.new()
        rings = []
        for idx, p in enumerate(vecs):
            if idx == 0:
                tang = (vecs[1] - vecs[0]).normalized()
            elif idx == len(vecs) - 1:
                tang = (vecs[-1] - vecs[-2]).normalized()
            else:
                tang = (vecs[idx + 1] - vecs[idx - 1]).normalized()
            ref = Vector((0, 0, 1)) if abs(tang.z) < 0.9 else Vector((1, 0, 0))
            u = tang.cross(ref).normalized()
            v = tang.cross(u).normalized()
            ring = []
            for j in range(segs):
                a = j / segs * math.tau
                ring.append(bm.verts.new(p + (u * math.cos(a) + v * math.sin(a)) * radius))
            rings.append(ring)
        for i in range(len(rings) - 1):
            for j in range(segs):
                jn = (j + 1) % segs
                bm.faces.new((rings[i][j], rings[i + 1][j], rings[i + 1][jn], rings[i][jn]))
        bm.faces.new(rings[0][::-1])
        bm.faces.new(rings[-1])
        for f in bm.faces:
            f.smooth = True
        w = [(bone, 1.0)] if isinstance(bone, str) else bone
        self.add_bm(bm, mat, w, uv_scale=3.0)

    def hollow_nozzle(
        self,
        p_in: tuple[float, float, float],
        p_out: tuple[float, float, float],
        r_in: float,
        r_out: float,
        wall: float,
        outer_mat: str,
        glow_mat: str,
        bone: str,
        segs: int = 22,
    ):
        """True open-mouthed flared thruster nozzle bell with recessed glowing plasma core."""
        v0, v1 = Vector(p_in), Vector(p_out)
        d = v1 - v0
        length = d.length
        if length < 1e-5:
            return
        q = Vector((0, 0, 1)).rotation_difference(d.normalized())
        M = Matrix.Translation(v0) @ q.to_matrix().to_4x4()

        # Hollow flared outer shell + beveled thick exhaust lip + inner darkened cone wall
        bm = bmesh.new()
        profile = [
            (r_in, 0.0),
            (r_out, length),
            (max(r_out - wall, 0.01), length),
            (max(r_in - wall * 0.85, 0.01), length * 0.22),
        ]
        rings = []
        for rad, zz in profile:
            ring = []
            for j in range(segs):
                a = j / segs * math.tau
                ring.append(bm.verts.new((math.cos(a) * rad, math.sin(a) * rad, zz)))
            rings.append(ring)
        for i in range(len(rings) - 1):
            for j in range(segs):
                jn = (j + 1) % segs
                bm.faces.new((rings[i][j], rings[i][jn], rings[i + 1][jn], rings[i + 1][j]))
        bmesh.ops.transform(bm, matrix=M, verts=bm.verts)
        for f in bm.faces:
            f.smooth = True
        self.add_bm(bm, outer_mat, [(bone, 1.0)], uv_scale=2.0)

        # Recessed blazing ion plasma core dome deep inside the open nozzle throat!
        bm_g = bmesh.new()
        bmesh.ops.create_uvsphere(bm_g, u_segments=segs, v_segments=10, radius=1.0)
        core_r = max(r_out - wall * 1.45, 0.02)
        for v in bm_g.verts:
            v.co.x *= core_r
            v.co.y *= core_r
            v.co.z = length * 0.24 + v.co.z * (length * 0.18)
        bmesh.ops.transform(bm_g, matrix=M, verts=bm_g.verts)
        for f in bm_g.faces:
            f.smooth = True
        self.add_bm(bm_g, glow_mat, [(bone, 1.0)], uv_mode="planar_y")

        # Center dark-steel turbine stator cone inside the glowing ion throat!
        bm_s = bmesh.new()
        bmesh.ops.create_cone(bm_s, cap_ends=True, cap_tris=False, segments=12, radius1=core_r * 0.36, radius2=core_r * 0.08, depth=length * 0.42)
        for v in bm_s.verts:
            v.co.z += length * 0.38
        bmesh.ops.transform(bm_s, matrix=M, verts=bm_s.verts)
        for f in bm_s.faces:
            f.smooth = True
        self.add_bm(bm_s, "cast_iron", [(bone, 1.0)], uv_scale=2.5)

    def bolt_ring(
        self,
        center: tuple[float, float, float],
        axis: tuple[float, float, float],
        ring_r: float,
        count: int,
        bolt_r: float,
        bolt_h: float,
        bone: str,
        mat: str = "machined_steel",
    ):
        c = Vector(center)
        ax = Vector(axis).normalized()
        ref = Vector((0, 0, 1)) if abs(ax.z) < 0.9 else Vector((1, 0, 0))
        u = ax.cross(ref).normalized()
        v = ax.cross(u).normalized()
        for k in range(count):
            a = k / count * math.tau
            p0 = c + (u * math.cos(a) + v * math.sin(a)) * ring_r - ax * (bolt_h * 0.4)
            p1 = p0 + ax * bolt_h
            self.cyl(tuple(p0), tuple(p1), bolt_r, bolt_r * 0.88, mat, bone, segs=6, bevel=0.002)

    def helical_drill(self, sign: float, bone: str):
        """True 3D 3-flute helical tungsten-carbide mining auger extending along +/-X."""
        origin = Vector((sign * 1.42, -0.08, 2.012))
        length = 0.64
        r_base = 0.165
        r_tip = 0.020

        # 1. Core tapered tungsten spindle
        self.cyl(
            tuple(origin),
            tuple(origin + Vector((sign * length, 0.0, 0.0))),
            r_base * 0.82,
            r_tip,
            "drill_carbide",
            bone,
            segs=24,
            bevel=0.005,
            uv_mode="drill_x",
        )
        # 2. Heavy machined base chuck collar + locking ring + bolt crown
        self.cyl(
            tuple(origin - Vector((sign * 0.05, 0.0, 0.0))),
            tuple(origin + Vector((sign * 0.08, 0.0, 0.0))),
            r_base * 1.18,
            r_base * 1.06,
            "machined_steel",
            bone,
            segs=24,
            bevel=0.010,
        )
        self.bolt_ring(
            tuple(origin + Vector((sign * 0.04, 0.0, 0.0))),
            (sign, 0.0, 0.0),
            r_base * 1.14,
            10,
            0.014,
            0.024,
            bone,
        )

        # 3. Three continuous twisted 3D helical carbide cutting flights + carbide cutter teeth!
        turns = 2.35
        steps = 40
        for flute_i in range(3):
            phase0 = flute_i * (math.tau / 3.0)
            bm = bmesh.new()
            profiles = []
            for s in range(steps + 1):
                t = s / steps
                x = origin.x + sign * (0.06 + t * (length - 0.07))
                r_core = (r_base * 0.78) * (1.0 - t) + r_tip * t
                fin_h = (0.058 * (1.0 - 0.72 * t)) * math.sin(min(t * 7.0, 1.0) * math.pi * 0.5)
                r_outer = r_core + fin_h
                ang = phase0 + sign * t * turns * math.tau
                d_ang = 0.22 * (1.0 - 0.35 * t)
                # 4-vertex beveled trapezoidal fin cross-section
                pts_ring = [
                    (r_core, ang - d_ang),
                    (r_outer, ang - d_ang * 0.32),
                    (r_outer, ang + d_ang * 0.32),
                    (r_core, ang + d_ang),
                ]
                ring = []
                for rad, a in pts_ring:
                    y = origin.y + math.cos(a) * rad
                    z = origin.z + math.sin(a) * rad
                    ring.append(bm.verts.new((x, y, z)))
                profiles.append(ring)
            for s in range(steps):
                rA = profiles[s]
                rB = profiles[s + 1]
                for k in range(4):
                    kn = (k + 1) % 4
                    if sign > 0:
                        bm.faces.new((rA[k], rB[k], rB[kn], rA[kn]))
                    else:
                        bm.faces.new((rA[k], rA[kn], rB[kn], rB[k]))
            bm.faces.new(profiles[0][::-1] if sign > 0 else profiles[0])
            bm.faces.new(profiles[-1] if sign > 0 else profiles[-1][::-1])
            for f in bm.faces:
                f.smooth = True
            self.add_bm(bm, "drill_carbide", [(bone, 1.0)], uv_mode="drill_x")

            # Raised carbide cutting teeth along each helical crest!
            for s in range(4, steps - 2, 5):
                t = s / steps
                x = origin.x + sign * (0.06 + t * (length - 0.07))
                r_core = (r_base * 0.78) * (1.0 - t) + r_tip * t
                r_outer = r_core + 0.058 * (1.0 - 0.72 * t)
                ang = phase0 + sign * t * turns * math.tau
                p0 = Vector((x, origin.y + math.cos(ang) * (r_outer - 0.01), origin.z + math.sin(ang) * (r_outer - 0.01)))
                p1 = Vector((x + sign * 0.012, origin.y + math.cos(ang) * (r_outer + 0.022), origin.z + math.sin(ang) * (r_outer + 0.022)))
                self.cyl(tuple(p0), tuple(p1), 0.015 * (1.0 - 0.45 * t), 0.005, "machined_steel", bone, segs=6, bevel=0.001)


def build_furnace_droid_geometry(mb: MechBuilder):
    """Sculpts the complete multi-layered photoreal Prototype Mining Droid chassis."""

    # =========================================================================
    # 1. TORSO & RECESSED INDUSTRIAL BLAST FURNACE HEARTH (`torso_g`)
    # =========================================================================
    # Primary cast-iron barrel furnace hull (octagonal beveled heavy armored boiler)
    mb.cyl((0.0, -0.05, 1.56), (0.0, -0.05, 2.24), 0.44, 0.47, "cast_iron", "torso_g", segs=16, bevel=0.032)
    # Layered front chest carapace breastplates (left/right sloped cheek armor around furnace)
    for sx in (-1.0, 1.0):
        mb.box((sx * 0.34, 0.14, 1.94), (0.28, 0.34, 0.56), "cast_iron", "torso_g", rot_deg=(4.0, sx * -10.0, sx * -24.0), bevel=0.022)
        mb.box((sx * 0.36, 0.16, 1.72), (0.22, 0.28, 0.24), "hazard_trim", "torso_g", rot_deg=(-8.0, sx * -8.0, sx * -26.0), bevel=0.016)
        # Side radiator rib plates + armored coolant pipes
        for rz in (1.72, 1.84, 1.96, 2.08):
            mb.box((sx * 0.45, -0.04, rz), (0.09, 0.34, 0.055), "machined_steel", "torso_g", rot_deg=(0.0, sx * 8.0, 0.0), bevel=0.008)
        mb.pipe_curve([
            (sx * 0.38, -0.26, 2.18),
            (sx * 0.46, -0.14, 2.12),
            (sx * 0.46, 0.06, 1.82),
            (sx * 0.32, 0.14, 1.60),
        ], 0.024, "copper_coils", "torso_g", segs=10)

    # Heavy upper shoulder yoke / collar cowl
    mb.box((0.0, -0.04, 2.22), (0.98, 0.58, 0.19), "cast_iron", "torso_g", taper_z=(0.86, 0.84), bevel=0.026)
    mb.box((0.0, 0.16, 2.26), (0.54, 0.26, 0.11), "machined_steel", "torso_g", rot_deg=(-12.0, 0.0, 0.0), bevel=0.014)
    # Armored roll-cage hoop arches over collar
    for sx in (-1.0, 1.0):
        mb.pipe_curve([
            (sx * 0.24, 0.24, 2.24),
            (sx * 0.28, 0.12, 2.48),
            (sx * 0.28, -0.16, 2.52),
            (sx * 0.24, -0.32, 2.28),
        ], 0.022, "machined_steel", "torso_g", segs=10)

    # --- DEEPLY RECESSED MOLTEN FURNACE HEARTH (CLEARLY VISIBLE PROUD OF BARREL HULL!) ---
    # Heavy protruding cast-iron firebox housing collar emerging cleanly past barrel wall (`y = 0.38..0.46`)
    mb.cyl((0.0, 0.28, 1.92), (0.0, 0.44, 1.92), 0.32, 0.30, "cast_iron", "torso_g", segs=24, bevel=0.018)
    # Blazing incandescent molten magma/coal hearth dome sitting squarely inside the open firebox (`y = 0.43..0.475`)!
    mb.sphere((0.0, 0.425, 1.92), (0.255, 0.055, 0.245), "furnace_magma", "torso_g", u_segs=26, v_segs=18, uv_mode="planar_y")
    # Heavy cast-iron circular furnace frame surround + gleaming machined inner retaining ring + 14 bolts
    mb.torus((0.0, 0.455, 1.92), (0.0, 1.0, 0.0), 0.278, 0.054, "cast_iron", "torso_g", major_segs=28, minor_segs=12)
    mb.torus((0.0, 0.482, 1.92), (0.0, 1.0, 0.0), 0.268, 0.019, "machined_steel", "torso_g", major_segs=28, minor_segs=10)
    mb.bolt_ring((0.0, 0.495, 1.92), (0.0, 1.0, 0.0), 0.282, 14, 0.014, 0.022, "torso_g")
    # Curved 3D forged-iron furnace grate bars standing proud IN FRONT of the blazing magma (`y = 0.495..0.535`)!
    for gx in (-0.15, -0.05, 0.05, 0.15):
        h_bar = math.sqrt(max(0.255 * 0.255 - gx * gx, 0.02)) * 2.0
        bulge = 0.038 * (1.0 - (gx / 0.26) ** 2)
        mb.box((gx, 0.495 + bulge, 1.92), (0.020, 0.032, h_bar), "cast_iron", "torso_g", bevel=0.004)
    for gz in (1.83, 2.01):
        w_bar = math.sqrt(max(0.255 * 0.255 - (gz - 1.92) ** 2, 0.02)) * 2.0
        mb.box((0.0, 0.510, gz), (w_bar, 0.026, 0.020), "cast_iron", "torso_g", bevel=0.004)
    # Left furnace hinge brackets & right heavy copper locking handwheel
    for hz in (1.83, 2.01):
        mb.box((-0.315, 0.465, hz), (0.08, 0.07, 0.055), "machined_steel", "torso_g", bevel=0.007)
    mb.torus((0.325, 0.470, 1.92), (0.0, 1.0, 0.0), 0.056, 0.013, "copper_coils", "torso_g", major_segs=16, minor_segs=8)
    mb.cyl((0.285, 0.420, 1.92), (0.335, 0.485, 1.92), 0.018, 0.018, "machined_steel", "torso_g", segs=10)
    # Lower slag-ash hopper & grate chin under furnace
    mb.box((0.0, 0.26, 1.62), (0.44, 0.26, 0.14), "cast_iron", "torso_g", rot_deg=(16.0, 0.0, 0.0), taper_z=(1.12, 1.0), bevel=0.016)
    mb.box((0.0, 0.37, 1.63), (0.28, 0.06, 0.06), "hazard_trim", "torso_g", rot_deg=(16.0, 0.0, 0.0), bevel=0.008)

    # --- TWIN BACK HOLLOW ION THRUSTERS, SPINE VERTEBRAE, RADIATOR FINS & COPPER TESLA COILS ---
    mb.box((0.0, -0.34, 1.90), (0.72, 0.34, 0.56), "cast_iron", "torso_g", taper_z=(0.90, 0.88), bevel=0.024)
    # Armored center spine vertebrae & vertical radiator fins between the twin back thrusters
    for sz in (1.66, 1.78, 1.90, 2.02, 2.14):
        mb.box((0.0, -0.51, sz), (0.14, 0.10, 0.075), "machined_steel", "torso_g", bevel=0.010)
        mb.box((0.0, -0.54, sz), (0.07, 0.06, 0.045), "cast_iron", "torso_g", bevel=0.006)
    mb.box((0.0, -0.50, 1.72), (0.26, 0.08, 0.07), "hazard_trim", "torso_g", bevel=0.008)
    for sx in (-1.0, 1.0):
        # Angled rear ion thruster nacelle + TRUE HOLLOW flared tungsten exhaust bell with blazing blue-white ion throat!
        p_top = (sx * 0.27, -0.44, 2.08)
        p_mid = (sx * 0.30, -0.55, 1.86)
        p_end = (sx * 0.32, -0.68, 1.63)
        mb.cyl(p_top, p_mid, 0.155, 0.138, "cast_iron", "torso_g", segs=20, bevel=0.012)
        mb.hollow_nozzle(p_mid, p_end, 0.130, 0.180, 0.024, "machined_steel", "ion_glow", "torso_g", segs=22)
        mb.torus(p_mid, (0.05 * sx, -0.46, -0.88), 0.148, 0.022, "copper_coils", "torso_g", major_segs=20, minor_segs=8)
        # Heavy power conduit routing from Tesla coil down into rear reactor core
        mb.pipe_curve([
            (sx * 0.34, -0.34, 2.20),
            (sx * 0.24, -0.50, 2.12),
            (sx * 0.14, -0.52, 1.92),
            (sx * 0.16, -0.46, 1.68),
        ], 0.022, "dark_rubber", "torso_g", segs=8)
        # Shoulder-back Tesla capacitor coils (copper induction rings + ribbed ceramic insulator towers!)
        c_base = (sx * 0.34, -0.30, 2.16)
        c_top = (sx * 0.38, -0.34, 2.52)
        mb.cyl(c_base, c_top, 0.068, 0.056, "dark_rubber", "torso_g", segs=16, bevel=0.006)
        for kz in range(5):
            t = 0.16 + kz * 0.18
            pz = 2.16 + t * 0.36
            px = sx * (0.34 + t * 0.04)
            py = -0.30 - t * 0.04
            mb.torus((px, py, pz), (0.10 * sx, -0.10, 1.0), 0.088, 0.018, "copper_coils", "torso_g", major_segs=18, minor_segs=8)
        mb.sphere(c_top, (0.068, 0.068, 0.052), "machined_steel", "torso_g", u_segs=16, v_segs=10)
        # Vertical soot-blackened furnace exhaust chimneys behind collar
        mb.cyl((sx * 0.15, -0.34, 2.16), (sx * 0.18, -0.42, 2.58), 0.055, 0.062, "cast_iron", "torso_g", segs=14, bevel=0.008)
        mb.torus((sx * 0.18, -0.42, 2.56), (0.08 * sx, -0.22, 0.97), 0.064, 0.012, "machined_steel", "torso_g", major_segs=14, minor_segs=8)

    # =========================================================================
    # 2. ARMORED FURNACE HEAD & GLOWING CRIMSON VISOR (`head_g`)
    # =========================================================================
    # Ribbed flexible dark rubber neck boot + twin front hydraulic neck pistons
    mb.cyl((0.0, -0.03, 2.18), (0.0, -0.03, 2.32), 0.155, 0.140, "dark_rubber", [("torso_g", 0.45), ("head_g", 0.55)], segs=18, bevel=0.006)
    for sx in (-1.0, 1.0):
        mb.cyl((sx * 0.15, 0.06, 2.20), (sx * 0.12, 0.04, 2.36), 0.022, 0.018, "machined_steel", [("torso_g", 0.4), ("head_g", 0.6)], segs=10)
    # Heavy bolted diving-bell / blast-furnace armored skull dome
    mb.sphere((0.0, -0.02, 2.43), (0.215, 0.235, 0.225), "cast_iron", "head_g", u_segs=26, v_segs=18)
    mb.box((0.0, 0.04, 2.57), (0.28, 0.34, 0.11), "cast_iron", "head_g", rot_deg=(-8.0, 0.0, 0.0), taper_z=(0.78, 0.82), bevel=0.018)
    # Dorsal steel mohawk crest fin + raised brow visor hood (keeps crimson optic blazing even when bowed!)
    mb.box((0.0, -0.04, 2.64), (0.055, 0.34, 0.095), "machined_steel", "head_g", taper_z=(0.65, 0.85), bevel=0.008)
    mb.box((0.0, 0.16, 2.53), (0.31, 0.15, 0.055), "cast_iron", "head_g", rot_deg=(10.0, 0.0, 0.0), bevel=0.010)
    mb.box((0.0, 0.15, 2.32), (0.29, 0.14, 0.068), "cast_iron", "head_g", rot_deg=(-10.0, 0.0, 0.0), bevel=0.010)
    # Blazing recessed crimson photoreceptor slit + proud armored vertical grill bars!
    mb.sphere((0.0, 0.155, 2.43), (0.158, 0.098, 0.082), "optic_red", "head_g", u_segs=20, v_segs=12)
    for vx in (-0.095, -0.047, 0.0, 0.047, 0.095):
        mb.box((vx, 0.244 - abs(vx) * 0.18, 2.43), (0.014, 0.024, 0.132), "cast_iron", "head_g", bevel=0.003)
    # Side ear gyro-sensor pods, glowing red micro-optics & copper antennae
    for sx in (-1.0, 1.0):
        mb.cyl((sx * 0.19, -0.02, 2.43), (sx * 0.255, -0.02, 2.43), 0.072, 0.058, "machined_steel", "head_g", segs=16, bevel=0.008)
        mb.sphere((sx * 0.255, -0.02, 2.43), (0.016, 0.026, 0.026), "optic_red", "head_g", u_segs=10, v_segs=8)
        mb.cyl((sx * 0.23, -0.04, 2.48), (sx * 0.25, -0.06, 2.68), 0.011, 0.006, "copper_coils", "head_g", segs=8)

    # =========================================================================
    # 3. PELVIS, WAIST BELLOWS & HIP GIMBALS (`pelvis_g`)
    # =========================================================================
    # Ribbed dark rubber waist joint connecting pelvis -> torso
    mb.cyl((0.0, -0.04, 1.44), (0.0, -0.04, 1.64), 0.24, 0.27, "dark_rubber", [("pelvis_g", 0.55), ("torso_g", 0.45)], segs=20, bevel=0.008)
    for sx in (-1.0, 1.0):
        mb.cyl((sx * 0.24, 0.08, 1.43), (sx * 0.27, 0.10, 1.64), 0.032, 0.028, "machined_steel", [("pelvis_g", 0.5), ("torso_g", 0.5)], segs=12)
        mb.cyl((sx * 0.22, -0.16, 1.43), (sx * 0.26, -0.18, 1.64), 0.032, 0.028, "machined_steel", [("pelvis_g", 0.5), ("torso_g", 0.5)], segs=12)
    # Heavy beveled iron pelvis block + front groin blast plate + rear hydraulic manifold
    mb.box((0.0, -0.04, 1.38), (0.56, 0.38, 0.24), "cast_iron", "pelvis_g", taper_z=(1.08, 1.06), bevel=0.022)
    mb.box((0.0, 0.13, 1.30), (0.26, 0.16, 0.26), "cast_iron", "pelvis_g", rot_deg=(14.0, 0.0, 0.0), taper_z=(1.18, 1.0), bevel=0.018)
    mb.box((0.0, 0.16, 1.36), (0.20, 0.08, 0.08), "hazard_trim", "pelvis_g", bevel=0.010)
    mb.box((0.0, -0.22, 1.38), (0.42, 0.18, 0.22), "machined_steel", "pelvis_g", bevel=0.016)
    # Hip rotary axle & twin side gimbal drums
    mb.cyl((-0.34, -0.03, 1.25), (0.34, -0.03, 1.25), 0.095, 0.095, "machined_steel", "pelvis_g", segs=18, bevel=0.010)

    # =========================================================================
    # 4. HEAVY HYDRAULIC LEGS & 3-CLAW MINING FEET (`lthigh_g`/`rthigh_g`, `lshin_g`/`rshin`, `lfoot_g`/`rfoot_g`)
    # =========================================================================
    for sx, thigh_b, shin_b, foot_b in [
        (-1.0, "lthigh_g", "lshin_g", "lfoot_g"),
        (1.0, "rthigh_g", "rshin", "rfoot_g"),
    ]:
        tx = sx * 0.215
        # Hip armored socket cuff + upper hydraulic femur strut
        mb.sphere((tx, -0.03, 1.23), (0.145, 0.145, 0.135), "dark_rubber", [("pelvis_g", 0.35), (thigh_b, 0.65)], u_segs=18, v_segs=12)
        mb.cyl((tx, -0.03, 1.22), (tx + sx * 0.01, -0.03, 0.72), 0.105, 0.095, "machined_steel", thigh_b, segs=18, bevel=0.008)
        # Sloped front & outer thigh iron armor plates
        mb.box((tx + sx * 0.02, 0.04, 0.99), (0.24, 0.26, 0.44), "cast_iron", thigh_b, rot_deg=(-4.0, sx * 4.0, 0.0), taper_z=(1.08, 1.06), bevel=0.022)
        mb.box((tx + sx * 0.12, -0.02, 1.00), (0.09, 0.24, 0.36), "cast_iron", thigh_b, rot_deg=(0.0, sx * 8.0, 0.0), bevel=0.014)
        # Exterior chrome hydraulic damper piston alongside thigh
        mb.cyl((tx + sx * 0.14, 0.07, 1.18), (tx + sx * 0.14, 0.06, 0.76), 0.028, 0.024, "machined_steel", thigh_b, segs=12)
        mb.cyl((tx + sx * 0.14, 0.07, 1.14), (tx + sx * 0.14, 0.065, 0.94), 0.040, 0.040, "copper_coils", thigh_b, segs=12, bevel=0.006)

        # Articulated rotary knee joint drum + beveled knee guard with worn hazard chevron accent
        kx = sx * 0.225
        mb.cyl((kx - 0.14, -0.03, 0.70), (kx + 0.14, -0.03, 0.70), 0.105, 0.105, "machined_steel", shin_b, segs=18, bevel=0.010)
        mb.bolt_ring((kx + sx * 0.145, -0.03, 0.70), (sx, 0.0, 0.0), 0.068, 6, 0.012, 0.018, shin_b)
        mb.box((kx, 0.10, 0.70), (0.23, 0.14, 0.19), "cast_iron", shin_b, rot_deg=(10.0, 0.0, 0.0), bevel=0.018)
        mb.box((kx, 0.145, 0.70), (0.17, 0.07, 0.11), "hazard_trim", shin_b, rot_deg=(10.0, 0.0, 0.0), bevel=0.010)
        mb.sphere((kx, -0.08, 0.70), (0.10, 0.10, 0.11), "dark_rubber", [(thigh_b, 0.5), (shin_b, 0.5)], u_segs=14, v_segs=10)

        # Heavy sloped armored shin greave + twin front chrome hydraulic pistons + rear skate stabilizer thruster!
        mb.cyl((kx, -0.03, 0.68), (sx * 0.235, -0.02, 0.16), 0.10, 0.09, "machined_steel", shin_b, segs=18, bevel=0.008)
        mb.box((sx * 0.23, 0.03, 0.42), (0.27, 0.28, 0.44), "cast_iron", shin_b, rot_deg=(5.0, 0.0, 0.0), taper_z=(0.88, 0.86), bevel=0.022)
        mb.box((sx * 0.23, 0.14, 0.34), (0.20, 0.08, 0.14), "hazard_trim", shin_b, rot_deg=(5.0, 0.0, 0.0), bevel=0.012)
        for ox in (-0.075, 0.075):
            mb.cyl((kx + ox, 0.12, 0.62), (sx * 0.235 + ox, 0.13, 0.18), 0.022, 0.020, "machined_steel", shin_b, segs=10)
        # Rear ankle rocket-skate hollow thruster pod with glowing ion throat
        mb.hollow_nozzle((sx * 0.23, -0.17, 0.42), (sx * 0.23, -0.27, 0.23), 0.066, 0.088, 0.014, "machined_steel", "ion_glow", shin_b, segs=16)

        # Planted 3-Claw Heavy Industrial Foot (`z = 0.000` dead-flush on floor!)
        fx = sx * 0.235
        mb.cyl((fx - 0.12, -0.02, 0.14), (fx + 0.12, -0.02, 0.14), 0.075, 0.075, "machined_steel", foot_b, segs=16, bevel=0.008)
        mb.box((fx, 0.02, 0.085), (0.28, 0.34, 0.13), "cast_iron", foot_b, taper_z=(0.82, 0.84), bevel=0.018)
        # Twin heavy articulated forward mining stabilizer toes (bottom at z = 0.000!)
        for tx_off in (-0.095, 0.095):
            mb.box((fx + tx_off, 0.20, 0.052), (0.11, 0.22, 0.104), "cast_iron", foot_b, rot_deg=(0.0, 0.0, tx_off * -90.0), taper_z=(0.76, 0.72), bevel=0.014)
            mb.box((fx + tx_off, 0.28, 0.028), (0.085, 0.08, 0.056), "machined_steel", foot_b, bevel=0.008)
        # Heavy rear heel stabilizer spur (bottom at z = 0.000!)
        mb.box((fx, -0.19, 0.048), (0.18, 0.16, 0.096), "cast_iron", foot_b, taper_z=(0.78, 0.72), bevel=0.014)
        mb.box((fx, 0.02, 0.014), (0.29, 0.36, 0.028), "machined_steel", foot_b, bevel=0.006)

    # =========================================================================
    # 5. MASSIVE PAULDRONS, HYDRAULIC DRILL ARMS & HELICAL AUGERS
    # =========================================================================
    for sx, upper_b, fore_b, drill_b, f1_b, f2_b, f3_b in [
        (-1.0, "lupper_g", "lforearm_g", "l_drill_spin", "lfngr01_g", "lfngr02_g", "lfngr03_g"),
        (1.0, "rupper_g", "rforearm_g", "r_drill_spin", "rfngr01_g", "rfngr02_g", "rfngr03_g"),
    ]:
        sh = Vector((sx * 0.49, -0.07, 2.01))
        el = Vector((sx * 0.89, -0.08, 2.01))
        wr = Vector((sx * 1.42, -0.08, 2.012))

        # Inner rubber shoulder joint + massive layered cast-iron dome pauldron + welded roll-cage!
        mb.sphere(tuple(sh), (0.18, 0.18, 0.18), "dark_rubber", [("torso_g", 0.35), (upper_b, 0.65)], u_segs=18, v_segs=12)
        mb.sphere(tuple(sh + Vector((sx * 0.07, 0.0, 0.11))), (0.25, 0.27, 0.22), "cast_iron", upper_b, u_segs=22, v_segs=14)
        mb.box(tuple(sh + Vector((sx * 0.12, 0.0, 0.20))), (0.30, 0.36, 0.12), "cast_iron", upper_b, rot_deg=(0.0, sx * 18.0, 0.0), taper_z=(0.82, 0.86), bevel=0.020)
        mb.box(tuple(sh + Vector((sx * 0.16, 0.13, 0.12))), (0.22, 0.09, 0.12), "hazard_trim", upper_b, rot_deg=(0.0, sx * 14.0, 0.0), bevel=0.012)
        # Shoulder bumper roll-cage bar
        mb.pipe_curve([
            tuple(sh + Vector((sx * 0.02, 0.24, 0.16))),
            tuple(sh + Vector((sx * 0.18, 0.22, 0.31))),
            tuple(sh + Vector((sx * 0.26, -0.02, 0.32))),
            tuple(sh + Vector((sx * 0.18, -0.24, 0.28))),
            tuple(sh + Vector((sx * 0.02, -0.24, 0.14))),
        ], 0.019, "machined_steel", upper_b, segs=10)

        # Heavy upper-arm cylinder + exposed twin hydraulic pistons + armored bicep shield
        mb.cyl(tuple(sh), tuple(el), 0.135, 0.125, "machined_steel", upper_b, segs=20, bevel=0.010)
        mb.box(tuple((sh + el) * 0.5 + Vector((0.0, 0.02, 0.06))), (0.30, 0.26, 0.22), "cast_iron", upper_b, bevel=0.020)
        mb.cyl(tuple(sh + Vector((sx * 0.04, 0.14, -0.08))), tuple(el + Vector((0.0, 0.13, -0.06))), 0.028, 0.024, "machined_steel", upper_b, segs=12)
        mb.cyl(tuple(sh + Vector((sx * 0.04, -0.14, 0.05))), tuple(el + Vector((0.0, -0.13, 0.05))), 0.024, 0.022, "copper_coils", upper_b, segs=12)

        # Articulated rotary elbow joint drum + armored elbow cap + rubber bellows
        mb.cyl(tuple(el + Vector((0.0, -0.15, 0.0))), tuple(el + Vector((0.0, 0.15, 0.0))), 0.125, 0.125, "machined_steel", fore_b, segs=18, bevel=0.010)
        mb.bolt_ring(tuple(el + Vector((0.0, 0.155, 0.0))), (0.0, 1.0, 0.0), 0.078, 6, 0.013, 0.020, fore_b)
        mb.sphere(tuple(el), (0.115, 0.115, 0.115), "dark_rubber", [(upper_b, 0.45), (fore_b, 0.55)], u_segs=14, v_segs=10)

        # Heavy pneumatic rotary drill-motor forearm housing + cooling fins + worn hazard band + twin hoses!
        mb.cyl(tuple(el + Vector((sx * 0.04, 0.0, 0.0))), tuple(wr), 0.165, 0.195, "cast_iron", fore_b, segs=22, bevel=0.016)
        # Beveled armored splash shroud plates around forearm motor
        mb.box(tuple((el + wr) * 0.5 + Vector((0.0, 0.0, 0.13))), (0.42, 0.28, 0.11), "cast_iron", fore_b, bevel=0.016)
        mb.box(tuple((el + wr) * 0.5 + Vector((0.0, 0.0, -0.13))), (0.40, 0.26, 0.10), "cast_iron", fore_b, bevel=0.016)
        # Worn hazard collar ring near wrist chuck
        mb.cyl(tuple(wr - Vector((sx * 0.20, 0.0, 0.0))), tuple(wr - Vector((sx * 0.07, 0.0, 0.0))), 0.205, 0.208, "hazard_trim", fore_b, segs=22, bevel=0.010)
        # Exposed copper cooling coils & chrome drive pistons on forearm
        for kx in (0.14, 0.22, 0.30):
            mb.torus(tuple(el + Vector((sx * kx, 0.0, 0.0))), (sx, 0.0, 0.0), 0.192, 0.015, "copper_coils", fore_b, major_segs=20, minor_segs=8)
        for ang_p in (0.55, -0.55, math.pi - 0.55, math.pi + 0.55):
            dy = math.cos(ang_p) * 0.195
            dz = math.sin(ang_p) * 0.195
            mb.cyl(tuple(el + Vector((sx * 0.08, dy, dz))), tuple(wr - Vector((sx * 0.04, dy * 1.05, dz * 1.05))), 0.020, 0.018, "machined_steel", fore_b, segs=10)
        mb.pipe_curve([
            tuple(el + Vector((sx * 0.06, -0.16, 0.12))),
            tuple((el + wr) * 0.5 + Vector((0.0, -0.23, 0.15))),
            tuple(wr - Vector((sx * 0.08, 0.17, -0.09))),
        ], 0.018, "dark_rubber", fore_b, segs=8)

        # Articulated ore-clamp stabilizer jaws (`lfngr01..03_g` / `rfngr01..03_g`) around the drill chuck
        for fb, off_y, off_z in [
            (f1_b, 0.08, 0.15),
            (f2_b, 0.12, -0.11),
            (f3_b, -0.14, -0.02),
        ]:
            j0 = wr + Vector((sx * 0.02, off_y, off_z))
            j1 = wr + Vector((sx * 0.20, off_y * 1.18, off_z * 1.18))
            j2 = wr + Vector((sx * 0.34, off_y * 0.72, off_z * 0.72))
            mb.cyl(tuple(j0), tuple(j1), 0.036, 0.028, "cast_iron", fb, segs=10, bevel=0.005)
            mb.cyl(tuple(j1), tuple(j2), 0.026, 0.014, "machined_steel", fb, segs=10, bevel=0.003)

        # TRUE 3D HELICAL TUNGSTEN-CARBIDE MINING DRILL (`l_drill_spin` / `r_drill_spin`)!
        mb.helical_drill(sx, drill_b)


# ---------------------------------------------------------------------------
# Blender Export + Exact 32-Joint Odyssey Skin Injection
# ---------------------------------------------------------------------------

def build_and_export():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_furnace_pbr_"))
    mats_dict = build_materials(tmp_dir)
    mat_order = [
        "cast_iron",
        "hazard_trim",
        "machined_steel",
        "drill_carbide",
        "copper_coils",
        "dark_rubber",
        "furnace_magma",
        "ion_glow",
        "optic_red",
    ]
    mat_objs = [mats_dict[k] for k in mat_order]

    mb = MechBuilder(mat_order)
    build_furnace_droid_geometry(mb)

    # Assemble single multi-material Blender mesh with exact per-vertex joint weights via vertex groups!
    merged_bm = bmesh.new()
    uv_dst = merged_bm.loops.layers.uv.verify()
    dvert_dst = merged_bm.verts.layers.deform.verify()

    for sub_bm, mat_idx, norm_w in mb.parts:
        sub_bm.verts.ensure_lookup_table()
        uv_src = sub_bm.loops.layers.uv.active
        vmap = []
        for v in sub_bm.verts:
            nv = merged_bm.verts.new(v.co)
            dv = nv[dvert_dst]
            for j_idx, w in norm_w:
                dv[j_idx] = w
            vmap.append(nv)
        for f in sub_bm.faces:
            try:
                nf = merged_bm.faces.new([vmap[v.index] for v in f.verts])
            except ValueError:
                continue
            nf.material_index = mat_idx
            nf.smooth = f.smooth
            if uv_src is not None:
                for lp_s, lp_d in zip(f.loops, nf.loops):
                    lp_d[uv_dst].uv = lp_s[uv_src].uv
        sub_bm.free()

    bmesh.ops.triangulate(merged_bm, faces=merged_bm.faces)
    # Ensure 0.0% inverted UV winding across every triangle (mirror U -> 1.0 - U to stay in [0,1]).
    for face in merged_bm.faces:
        loops = list(face.loops)
        if len(loops) < 3:
            continue
        u0, v0 = loops[0][uv_dst].uv
        area2 = 0.0
        for i in range(1, len(loops) - 1):
            u1, v1 = loops[i][uv_dst].uv
            u2, v2 = loops[i + 1][uv_dst].uv
            area2 += (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
        if area2 < -1e-13:
            for loop in loops:
                u, v = loop[uv_dst].uv
                loop[uv_dst].uv = (1.0 - u, v)

    mesh = bpy.data.meshes.new("pr_furnace_boss_mesh")
    merged_bm.to_mesh(mesh)
    merged_bm.free()

    for m in mat_objs:
        mesh.materials.append(m)

    # Create a matching Blender Armature strictly so Blender's glTF exporter emits `JOINTS_0` & `WEIGHTS_0`
    # + MikkTSpace tangents cleanly; afterwards we patch the GLB's `nodes` & `skins[0]` to the EXACT
    # 32-joint Odyssey `C_CondrdM` rest hierarchy + `inverseBindMatrices` + `extras.odyssey_z_up = true`!
    arm_data = bpy.data.armatures.new("pr_furnace_boss_rig")
    arm_obj = bpy.data.objects.new("pr_furnace_boss_rig", arm_data)
    bpy.context.collection.objects.link(arm_obj)
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    ebones = {}
    for j in SKELETON_JOINTS:
        eb = arm_data.edit_bones.new(j["name"])
        pos = JOINT_POS[j["name"]]
        eb.head = pos
        eb.tail = pos + Vector((0.0, 0.0, 0.12))
        if j["parent"] is not None:
            eb.parent = ebones[j["parent"]]
        ebones[j["name"]] = eb
    bpy.ops.object.mode_set(mode="OBJECT")

    mesh_obj = bpy.data.objects.new("pr_furnace_boss_mesh", mesh)
    bpy.context.collection.objects.link(mesh_obj)
    # Create vertex groups in EXACT SKELETON_JOINTS order!
    for j in SKELETON_JOINTS:
        mesh_obj.vertex_groups.new(name=j["name"])
    mesh_obj.parent = arm_obj
    mod = mesh_obj.modifiers.new("Armature", "ARMATURE")
    mod.object = arm_obj

    raw_glb = tmp_dir / "raw_export.glb"
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.gltf(
        filepath=str(raw_glb),
        export_format="GLB",
        export_yup=False,
        export_normals=True,
        export_tangents=True,
        export_texcoords=True,
        export_materials="EXPORT",
        export_skins=True,
        export_all_influences=False,
        export_animations=False,
    )

    patch_glb_exact_odyssey_skin(raw_glb, OUT_GLB)
    print(f"Wrote photoreal Prototype Mining Droid -> {OUT_GLB} ({OUT_GLB.stat().st_size:,} bytes)")


def patch_glb_exact_odyssey_skin(src: Path, dst: Path):
    """Rewrites `nodes`, `skins[0]`, `inverseBindMatrices`, and `extras.odyssey_z_up` in the exported
    GLB to match `C_CondrdM`'s exact 32-joint Odyssey skeleton bit-for-bit while keeping all exported
    high-res meshes, MikkTSpace tangents, multi-material PBR textures, and vertex weights intact!"""
    raw = src.read_bytes()
    assert raw[:4] == b"glTF"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = bytearray(raw[28 + jlen : 28 + jlen + blen])

    # Build remapping from Blender's exported joint indices -> our canonical SKELETON_JOINTS order
    old_skin = g["skins"][0]
    old_joint_names = [g["nodes"][nidx]["name"] for nidx in old_skin["joints"]]
    old_to_new = [JOINT_INDEX[name] for name in old_joint_names]

    # Remap every primitive's JOINTS_0 accessor in place
    for mesh in g["meshes"]:
        for prim in mesh["primitives"]:
            acc_idx = prim["attributes"]["JOINTS_0"]
            acc = g["accessors"][acc_idx]
            bv = g["bufferViews"][acc["bufferView"]]
            off = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
            ct = acc["componentType"]
            count = acc["count"] * 4
            if ct == 5121:  # UNSIGNED_BYTE
                arr = np.frombuffer(bin_buf, dtype=np.uint8, count=count, offset=off).copy()
                for k in range(count):
                    arr[k] = old_to_new[int(arr[k])]
                bin_buf[off : off + count] = arr.tobytes()
            elif ct == 5123:  # UNSIGNED_SHORT
                arr = np.frombuffer(bin_buf, dtype=np.uint16, count=count, offset=off).copy()
                for k in range(count):
                    arr[k] = old_to_new[int(arr[k])]
                bin_buf[off : off + count * 2] = arr.tobytes()

    # Build exact 32 joint nodes (indices 0..31) + mesh node (32)
    children_map: dict[int, list[int]] = {i: [] for i in range(len(SKELETON_JOINTS))}
    for i, j in enumerate(SKELETON_JOINTS):
        if j["parent"] is not None:
            children_map[JOINT_INDEX[j["parent"]]].append(i)

    new_nodes = []
    for i, j in enumerate(SKELETON_JOINTS):
        nd: dict = {"name": j["name"]}
        if any(abs(x) > 1e-8 for x in j["t"]):
            nd["translation"] = [float(x) for x in j["t"]]
        if abs(j["r"][0]) > 1e-8 or abs(j["r"][1]) > 1e-8 or abs(j["r"][2]) > 1e-8 or abs(j["r"][3] - 1.0) > 1e-8:
            nd["rotation"] = [float(x) for x in j["r"]]
        if children_map[i]:
            nd["children"] = children_map[i]
        new_nodes.append(nd)

    mesh_node_idx = len(new_nodes)
    new_nodes.append({"name": "pr_furnace_boss_mesh", "mesh": 0, "skin": 0})
    rig_node_idx = len(new_nodes)
    new_nodes.append({"name": "pr_furnace_boss_rig", "children": [0, mesh_node_idx]})

    # Compute exact inverseBindMatrices (column-major float32 for glTF 2.0)
    ibms = np.zeros((len(SKELETON_JOINTS), 4, 4), dtype=np.float32)
    for i, W in enumerate(JOINT_WORLD):
        inv = np.linalg.inv(W)
        ibms[i] = inv.T.astype(np.float32)  # glTF stores matrices column-major

    while len(bin_buf) % 4 != 0:
        bin_buf.append(0)
    ibm_offset = len(bin_buf)
    ibm_bytes = ibms.tobytes()
    bin_buf.extend(ibm_bytes)
    while len(bin_buf) % 4 != 0:
        bin_buf.append(0)

    ibm_bv_idx = len(g["bufferViews"])
    g["bufferViews"].append({"buffer": 0, "byteOffset": ibm_offset, "byteLength": len(ibm_bytes)})
    ibm_acc_idx = len(g["accessors"])
    g["accessors"].append({
        "bufferView": ibm_bv_idx,
        "componentType": 5126,
        "count": len(SKELETON_JOINTS),
        "type": "MAT4",
    })

    g["nodes"] = new_nodes
    g["scenes"] = [{"name": "Scene", "nodes": [rig_node_idx]}]
    g["scene"] = 0
    g["skins"] = [{"name": "pr_furnace_boss_rig", "joints": list(range(len(SKELETON_JOINTS))), "inverseBindMatrices": ibm_acc_idx}]
    g["buffers"][0]["byteLength"] = len(bin_buf)
    g.setdefault("asset", {}).setdefault("extras", {})["odyssey_z_up"] = True
    g.setdefault("extras", {})["odyssey_z_up"] = True
    for m in g.get("materials", []):
        ef = m.get("emissiveFactor")
        if isinstance(ef, list):
            m["emissiveFactor"] = [min(float(v), 0.72) for v in ef]
        exts = m.get("extensions")
        if isinstance(exts, dict) and "KHR_materials_emissive_strength" in exts:
            es = exts["KHR_materials_emissive_strength"]
            if isinstance(es, dict) and float(es.get("emissiveStrength", 1.0)) > 1.0:
                del exts["KHR_materials_emissive_strength"]
            if not exts:
                del m["extensions"]
    if isinstance(g.get("extensionsUsed"), list):
        if not any(
            isinstance(m.get("extensions"), dict) and "KHR_materials_emissive_strength" in m["extensions"]
            for m in g.get("materials", [])
        ):
            g["extensionsUsed"] = [e for e in g["extensionsUsed"] if e != "KHR_materials_emissive_strength"]
            if not g["extensionsUsed"]:
                del g["extensionsUsed"]

    json_bytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4 != 0:
        json_bytes += b" "

    total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_buf)
    dst.parent.mkdir(parents=True, exist_ok=True)
    with dst.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
        f.write(json_bytes)
        f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
        f.write(bin_buf)


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Prototype Mining Droid hero GLB (pr_furnace_boss.glb)")
    ap.add_argument("--pack-dir", type=Path, default=REPO_ROOT / "pack")
    args = ap.parse_args(argv)
    OUT_GLB = args.pack_dir.resolve() / "models" / "pr_furnace_boss.glb"
    build_and_export()
