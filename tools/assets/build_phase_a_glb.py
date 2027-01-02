#!/usr/bin/env python3
"""
Project Redemption — Phase A Ultra-Quality Procedural PBR `.glb` Asset Builder (Blender 4.5, V3)

Generates 6 clean-room, multi-material Cook-Torrance PBR `.glb` assets with real
MikkTSpace tangents and embedded procedural Albedo, Tangent-Space Normal, ORM
(AO/Roughness/Metallic), and Emissive PNG textures calibrated for `redeemed_glb.rs`:
  1. `pr_holonet_kiosk.glb`   — Galactic HoloNet News Terminal with cantilevered emitter arch, holo-globe & feeds
  2. `pr_nar_stall_spice.glb` — Nar Shaddaa Bazaar Canopy Stall (Crimson/Gold, curtains, amphorae, spice bowls & lanterns)
  3. `pr_nar_stall_arms.glb`  — Nar Shaddaa Bazaar Canopy Stall (Teal/Copper, 3D vibroblades, blasters, gauntlets & vents)
  4. `pr_nar_bazaar_arch.glb` — Curved Nar Shaddaa Truss Archway with catenary festoon lanterns & street-facing banners
  5. `pr_nar_crates_lux.glb`  — Fringed Outer-Rim Rug, Armored Cargo Trunks, Brass Barrel, Amphora & Market Lantern
  6. `pr_pit_ring_pylon.glb`  — Galactic Unarmed Championship Pylon with Buttress Fins, Stadium Floodlights & Holo-Crest
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector


# ---------------------------------------------------------------------------
# Procedural PBR Texture Forge (Bulletproof PNG Write + Reload + Pack)
# ---------------------------------------------------------------------------

def _hash_noise(h: int, w: int, seed: int) -> np.ndarray:
    return np.random.default_rng(seed).random((h, w), dtype=np.float32)


def _fbm(h: int, w: int, seed: int, octaves: int = 4) -> np.ndarray:
    out = np.zeros((h, w), dtype=np.float32)
    amp = 0.5
    norm = 0.0
    for oct_i in range(octaves):
        step = max(2, 1 << (octaves - oct_i + 2))
        gh, gw = max(2, h // step), max(2, w // step)
        grid = _hash_noise(gh, gw, seed + oct_i * 97)
        ys = np.linspace(0, gh, h, endpoint=False, dtype=np.float32)
        xs = np.linspace(0, gw, w, endpoint=False, dtype=np.float32)
        y0 = np.floor(ys).astype(np.int32) % gh
        x0 = np.floor(xs).astype(np.int32) % gw
        y1 = (y0 + 1) % gh
        x1 = (x0 + 1) % gw
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00 = grid[y0[:, None], x0[None, :]]
        v10 = grid[y0[:, None], x1[None, :]]
        v01 = grid[y1[:, None], x0[None, :]]
        v11 = grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1 - fx) + v10 * fx) * (1 - fy) + (v01 * (1 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.5
    return out / max(norm, 1e-6)


def height_to_normal(height: np.ndarray, strength: float = 2.6) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1), 0.0, 1.0).astype(np.float32)


def write_png_and_load(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False) -> bpy.types.Image:
    """Writes a genuine RGBA PNG to disk via Blender's image saver, then reloads & packs it."""
    h, w, c = arr.shape
    if c == 3:
        rgba = np.concatenate([arr, np.ones((h, w, 1), dtype=np.float32)], axis=-1)
    else:
        rgba = arr
    rgba = np.clip(rgba, 0.0, 1.0).astype(np.float32)

    png_path = tmp_dir / f"{name}.png"
    tmp_img = bpy.data.images.new(name=f"_tmp_{name}", width=w, height=h, alpha=True, float_buffer=False)
    tmp_img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    tmp_img.pixels.foreach_set(np.flipud(rgba).reshape(-1).tolist())
    tmp_img.update()
    tmp_img.filepath_raw = str(png_path)
    tmp_img.file_format = "PNG"
    tmp_img.save()
    bpy.data.images.remove(tmp_img)

    loaded = bpy.data.images.load(str(png_path), check_existing=False)
    loaded.name = name
    loaded.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    loaded.pack()
    return loaded


def build_pbr_material(
    name: str,
    tmp_dir: Path,
    albedo: np.ndarray,
    normal: np.ndarray | None = None,
    orm: np.ndarray | None = None,
    emissive: np.ndarray | None = None,
    emissive_strength: float = 1.0,
    metallic: float = 0.0,
    roughness: float = 0.5,
    alpha_mode: str = "OPAQUE",
    double_sided: bool = False,
) -> bpy.types.Material:
    if name in bpy.data.materials:
        bpy.data.materials.remove(bpy.data.materials[name])
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    mat.use_backface_culling = not double_sided
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_base = nt.nodes.new("ShaderNodeTexImage")
    tex_base.image = write_png_and_load(f"{name}_base", albedo, tmp_dir, non_color=False)
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])
    if alpha_mode == "BLEND":
        mat.blend_method = "BLEND"
        nt.links.new(tex_base.outputs["Alpha"], bsdf.inputs["Alpha"])
    elif alpha_mode == "CLIP":
        mat.blend_method = "CLIP"
        mat.alpha_threshold = 0.45
        nt.links.new(tex_base.outputs["Alpha"], bsdf.inputs["Alpha"])

    if orm is not None:
        tex_orm = nt.nodes.new("ShaderNodeTexImage")
        tex_orm.image = write_png_and_load(f"{name}_orm", orm, tmp_dir, non_color=True)
        sep = nt.nodes.new("ShaderNodeSeparateColor")
        nt.links.new(tex_orm.outputs["Color"], sep.inputs["Color"])
        nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
        nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
    else:
        bsdf.inputs["Metallic"].default_value = metallic
        bsdf.inputs["Roughness"].default_value = roughness

    if normal is not None:
        tex_n = nt.nodes.new("ShaderNodeTexImage")
        tex_n.image = write_png_and_load(f"{name}_nrm", normal, tmp_dir, non_color=True)
        nmap = nt.nodes.new("ShaderNodeNormalMap")
        nmap.inputs["Strength"].default_value = 1.0
        nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
        nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    if emissive is not None:
        tex_em = nt.nodes.new("ShaderNodeTexImage")
        tex_em.image = write_png_and_load(f"{name}_em", emissive, tmp_dir, non_color=False)
        nt.links.new(tex_em.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = min(float(emissive_strength), 0.72)

    return mat


def _draw_segment(canvas: np.ndarray, xx: np.ndarray, yy: np.ndarray, p0: tuple[float, float], p1: tuple[float, float], half_w: float) -> None:
    """Anti-aliased line segment in normalized [0,1]x[0,1] space."""
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((xx - p0[0]) * vx + (yy - p0[1]) * vy) / l2, 0.0, 1.0)
    dx = xx - (p0[0] + t * vx)
    dy = yy - (p0[1] + t * vy)
    d = np.sqrt(dx * dx + dy * dy)
    val = np.clip((half_w - d) / (half_w * 0.35 + 1e-4), 0.0, 1.0)
    np.maximum(canvas, val, out=canvas)


# 12 authentic non-Latin Star Wars Aurebesh-inspired angular glyphs (wedge chevrons, split brackets, twin-bars)
_GALACTIC_GLYPHS: list[list[tuple[tuple[float, float], tuple[float, float]]]] = [
    [((0.14, 0.86), (0.86, 0.62)), ((0.86, 0.62), (0.14, 0.14)), ((0.14, 0.56), (0.50, 0.44))],
    [((0.16, 0.84), (0.84, 0.84)), ((0.16, 0.16), (0.84, 0.16)), ((0.78, 0.84), (0.78, 0.48)), ((0.22, 0.52), (0.22, 0.16))],
    [((0.16, 0.86), (0.50, 0.52)), ((0.50, 0.52), (0.84, 0.86)), ((0.50, 0.52), (0.50, 0.14)), ((0.22, 0.14), (0.78, 0.14))],
    [((0.16, 0.24), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.16)), ((0.22, 0.78), (0.52, 0.78))],
    [((0.16, 0.84), (0.16, 0.16)), ((0.16, 0.84), (0.78, 0.84)), ((0.52, 0.50), (0.84, 0.50)), ((0.84, 0.50), (0.84, 0.16))],
    [((0.18, 0.66), (0.50, 0.88)), ((0.50, 0.88), (0.82, 0.66)), ((0.18, 0.34), (0.82, 0.34)), ((0.50, 0.34), (0.50, 0.14))],
    [((0.14, 0.84), (0.44, 0.84)), ((0.44, 0.84), (0.84, 0.16)), ((0.16, 0.16), (0.46, 0.44))],
    [((0.18, 0.86), (0.18, 0.44)), ((0.18, 0.44), (0.82, 0.14)), ((0.82, 0.86), (0.82, 0.44)), ((0.46, 0.72), (0.82, 0.72))],
    [((0.16, 0.50), (0.50, 0.86)), ((0.50, 0.86), (0.84, 0.50)), ((0.16, 0.50), (0.84, 0.50)), ((0.50, 0.34), (0.50, 0.14))],
    [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.54), (0.84, 0.54)), ((0.50, 0.86), (0.24, 0.14)), ((0.82, 0.28), (0.82, 0.14))],
    [((0.16, 0.16), (0.16, 0.72)), ((0.16, 0.72), (0.84, 0.86)), ((0.46, 0.48), (0.84, 0.16))],
    [((0.16, 0.84), (0.84, 0.66)), ((0.84, 0.66), (0.84, 0.16)), ((0.16, 0.42), (0.56, 0.32)), ((0.16, 0.16), (0.56, 0.16))],
]


def _render_galactic_word(H: int, W: int, glyph_indices: list[int], x0: float, x1: float, y0: float, y1: float, stroke: float = 0.011, vertical: bool = False) -> np.ndarray:
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    yy = 1.0 - (yy / H)
    xx /= W
    canvas = np.zeros((H, W), dtype=np.float32)
    n = len(glyph_indices)
    for i, gi in enumerate(glyph_indices):
        segs = _GALACTIC_GLYPHS[gi % len(_GALACTIC_GLYPHS)]
        if not vertical:
            cw = (x1 - x0) / n
            bx0, bx1 = x0 + i * cw + cw * 0.10, x0 + (i + 1) * cw - cw * 0.10
            by0, by1 = y0, y1
        else:
            ch = (y1 - y0) / n
            bx0, bx1 = x0, x1
            # Top-to-bottom reading
            by1 = y1 - i * ch - ch * 0.10
            by0 = y1 - (i + 1) * ch + ch * 0.10
        for (ax, ay), (bx, by) in segs:
            p0 = (bx0 + ax * (bx1 - bx0), by0 + ay * (by1 - by0))
            p1 = (bx0 + bx * (bx1 - bx0), by0 + by * (by1 - by0))
            _draw_segment(canvas, xx, yy, p0, p1, stroke)
    return canvas


def create_material_library(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S

    # 1. Brushed Weathered Durasteel Panels (2x2 large industrial plating with subtle seams + edge wear)
    n1 = _fbm(S, S, 11, 5)
    brush = _fbm(S, S, 19, 3)
    brush = np.mean(np.stack([np.roll(brush, k, axis=1) for k in (-8, -4, 0, 4, 8)]), axis=0)
    seam_x = (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
    seam_y = (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
    rivets = np.zeros((S, S), dtype=np.float32)
    for rx in (0.06, 0.94):
        for ry in (0.06, 0.94):
            rivets = np.maximum(rivets, np.clip(1.0 - np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2) / 0.022, 0.0, 1.0))
    height = np.clip(0.55 + 0.12 * brush + 0.08 * n1 - 0.42 * seams + 0.25 * rivets, 0.0, 1.0)
    wear = np.clip((n1 - 0.48) * 2.2, 0.0, 1.0) * (1.0 - seams)
    base = np.stack([
        0.31 + 0.16 * brush + 0.11 * wear - 0.15 * seams,
        0.34 + 0.16 * brush + 0.12 * wear - 0.15 * seams,
        0.39 + 0.18 * brush + 0.13 * wear - 0.15 * seams,
    ], axis=-1)
    orm = np.stack([
        np.clip(1.0 - 0.50 * seams - 0.14 * (1.0 - n1), 0.28, 1.0),
        np.clip(0.29 + 0.20 * (1.0 - brush) + 0.26 * seams - 0.09 * wear, 0.16, 0.86),
        np.clip(0.84 - 0.36 * seams + 0.10 * wear, 0.24, 0.96),
    ], axis=-1)
    mats["durasteel"] = build_pbr_material("pr_durasteel", tmp_dir, base, height_to_normal(height, 3.0), orm)

    # 2. Dark Forged Structural Carbon-Alloy (Clean architectural gunmetal with fine micro-grain — NO distracting mini-grid!)
    nd = _fbm(S, S, 29, 5)
    flute = (np.sin(xx * math.tau * 6.0) * 0.5 + 0.5) * 0.08
    hd = np.clip(0.5 + flute + 0.16 * nd, 0.0, 1.0)
    bd = np.stack([
        0.14 + 0.09 * nd + 0.06 * wear,
        0.15 + 0.09 * nd + 0.06 * wear,
        0.19 + 0.10 * nd + 0.07 * wear,
    ], axis=-1)
    orm_d = np.stack([
        np.clip(0.88 + 0.12 * nd, 0.45, 1.0),
        np.clip(0.36 + 0.24 * (1.0 - nd), 0.18, 0.78),
        np.clip(0.76 + 0.12 * wear, 0.45, 0.94),
    ], axis=-1)
    mats["dark_alloy"] = build_pbr_material("pr_dark_alloy", tmp_dir, bd, height_to_normal(hd, 2.2), orm_d)

    # 3. Warm Hammered Outer-Rim Brass / Championship Gold
    nb = _fbm(S, S, 43, 5)
    hb = np.clip(0.5 + 0.18 * nb + 0.12 * rivets, 0.0, 1.0)
    bb = np.stack([
        0.82 + 0.14 * nb,
        0.61 + 0.14 * nb,
        0.23 + 0.10 * nb,
    ], axis=-1)
    orm_b = np.stack([
        np.clip(0.84 + 0.16 * nb, 0.48, 1.0),
        np.clip(0.19 + 0.20 * (1.0 - nb), 0.12, 0.48),
        np.full((S, S), 0.94, dtype=np.float32),
    ], axis=-1)
    mats["brass"] = build_pbr_material("pr_brass", tmp_dir, bb, height_to_normal(hb, 2.2), orm_b)

    # 4. Weathered Rust-Crimson & Faded Ochre Bazaar Canvas (3951 BBY Nar Shaddaa smog & acid-rain grime)
    nf = _fbm(S, S, 61, 4)
    streak = _fbm(S, S, 73, 3)
    streak = np.mean(np.stack([np.roll(streak, k, axis=0) for k in (-10, -5, 0, 5, 10)]), axis=0)
    weave = (np.sin(xx * math.tau * 88.0) * np.sin(yy * math.tau * 88.0)) * 0.5 + 0.5
    stripe = ((np.abs(xx - 0.11) < 0.036) | (np.abs(xx - 0.89) < 0.036) | (np.abs(yy - 0.10) < 0.034)).astype(np.float32)
    sub_stripe = ((np.abs(xx - 0.17) < 0.012) | (np.abs(xx - 0.83) < 0.012)).astype(np.float32)
    dirt = np.clip((0.28 - yy) * 2.2 + 0.24 * streak, 0.0, 0.52)
    hf = np.clip(0.5 + 0.18 * weave + 0.10 * nf, 0.0, 1.0)
    bc = np.stack([
        (0.42 + 0.11 * nf) * (1 - stripe) + 0.62 * stripe + 0.14 * sub_stripe,
        (0.11 + 0.05 * nf) * (1 - stripe) + 0.44 * stripe + 0.09 * sub_stripe,
        (0.10 + 0.04 * nf) * (1 - stripe) + 0.16 * stripe + 0.04 * sub_stripe,
    ], axis=-1) * (1.0 - dirt[:, :, None] * 0.62)
    orm_f = np.stack([
        np.clip(0.92 - dirt * 0.4, 0.4, 1.0),
        np.clip(0.86 + 0.10 * (1.0 - weave), 0.76, 0.98),
        np.zeros((S, S), dtype=np.float32),
    ], axis=-1)
    mats["fabric_crimson"] = build_pbr_material("pr_fab_crimson", tmp_dir, bc, height_to_normal(hf, 2.8), orm_f, double_sided=True)

    # 5. Smog-Stained Oxidized Slate-Teal & Tarnished Copper Bazaar Canvas
    bt = np.stack([
        (0.11 + 0.05 * nf) * (1 - stripe) + 0.54 * stripe + 0.12 * sub_stripe,
        (0.24 + 0.09 * nf) * (1 - stripe) + 0.30 * stripe + 0.09 * sub_stripe,
        (0.28 + 0.09 * nf) * (1 - stripe) + 0.15 * stripe + 0.04 * sub_stripe,
    ], axis=-1) * (1.0 - dirt[:, :, None] * 0.62)
    mats["fabric_teal"] = build_pbr_material("pr_fab_teal", tmp_dir, bt, height_to_normal(hf, 2.8), orm_f, double_sided=True)

    # 6. Dusty Worn Outer-Rim Bazaar Wool Rug
    dx, dy = np.abs(xx - 0.5), np.abs(yy - 0.5)
    border = ((dx > 0.37) | (dy > 0.37)).astype(np.float32)
    gold_trim = (((np.abs(dx - 0.355) < 0.014) & (dy < 0.37)) | ((np.abs(dy - 0.355) < 0.014) & (dx < 0.37))).astype(np.float32)
    diamond = (np.abs(((dx + dy) * 6.0) % 1.0 - 0.5) < 0.15).astype(np.float32) * (1.0 - border)
    medallion = ((dx + dy) < 0.19).astype(np.float32)
    br = np.stack([
        (0.28 + 0.22 * border + 0.24 * diamond + 0.18 * medallion + 0.28 * gold_trim - 0.08 * nf),
        (0.11 + 0.16 * border + 0.18 * diamond + 0.10 * medallion + 0.34 * gold_trim),
        (0.14 + 0.06 * border + 0.07 * diamond + 0.16 * medallion + 0.08 * gold_trim),
    ], axis=-1) * (0.82 + 0.18 * nf[:, :, None])
    mats["bazaar_rug"] = build_pbr_material("pr_bazaar_rug", tmp_dir, br, height_to_normal(hf, 3.2), orm_f, double_sided=True)

    # 7. Warm Frosted Amber-Gold Market Lantern Glass with Ornate Brass Lattice
    lat_u = (np.abs((xx * 6.0) % 1.0 - 0.5) > 0.43).astype(np.float32)
    lat_v = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.42).astype(np.float32)
    cage = np.maximum(lat_u, lat_v)
    glow_grad = np.clip(1.0 - 0.36 * np.abs(yy - 0.5) * 2.0, 0.52, 1.0)
    bl = np.stack([
        0.92 * glow_grad * (1 - cage) + 0.16 * cage,
        0.64 * glow_grad * (1 - cage) + 0.11 * cage,
        0.24 * glow_grad * (1 - cage) + 0.05 * cage,
    ], axis=-1)
    em_l = np.stack([
        0.94 * glow_grad * (1 - cage),
        0.58 * glow_grad * (1 - cage),
        0.18 * glow_grad * (1 - cage),
    ], axis=-1)
    h_lan = np.clip(0.42 + 0.42 * cage + 0.14 * nf, 0.0, 1.0)
    orm_lan = np.stack([
        np.clip(0.86 - 0.18 * cage + 0.12 * nf, 0.45, 1.0),
        np.clip(0.18 + 0.24 * cage + 0.12 * (1.0 - nf), 0.14, 0.62),
        np.clip(0.08 + 0.74 * cage, 0.05, 0.88),
    ], axis=-1)
    mats["lantern_amber"] = build_pbr_material(
        "pr_lantern_amber", tmp_dir, bl, normal=height_to_normal(h_lan, 2.8), orm=orm_lan,
        emissive=em_l, emissive_strength=0.72
    )

    # 8. Muted CRT Cyan Accent & Emitter (grounded 2004 KOTOR II tone)
    em_c = np.broadcast_to(np.array([0.14, 0.66, 0.74], dtype=np.float32), (64, 64, 3)).copy()
    mats["neon_cyan"] = build_pbr_material("pr_neon_cyan", tmp_dir, em_c, emissive=em_c, emissive_strength=0.70, metallic=0.1, roughness=0.24)

    # 9. Weathered Gold-Crimson Championship Arena Emitter
    em_g = np.broadcast_to(np.array([0.90, 0.44, 0.12], dtype=np.float32), (64, 64, 3)).copy()
    mats["neon_arena"] = build_pbr_material("pr_neon_arena", tmp_dir, em_g, emissive=em_g, emissive_strength=0.72, metallic=0.1, roughness=0.22)

    # 10. HoloNet Galactic Wire Console Display (Sharp cyan/gold newsroom interface + star chart)
    scan = 0.86 + 0.14 * np.sin(yy * math.tau * 110.0)
    frame_m = ((xx < 0.045) | (xx > 0.955) | (yy < 0.055) | (yy > 0.945)).astype(np.float32)
    hdr_bar = ((yy > 0.80) & (yy < 0.91) & (xx > 0.07) & (xx < 0.93)).astype(np.float32)
    hdr_txt = _render_galactic_word(S, S, [0, 3, 7, 1, 9, 4, 11], 0.10, 0.68, 0.82, 0.89, stroke=0.008)
    rows = ((np.sin(yy * math.tau * 22.0) > 0.18) & (xx > 0.08) & (xx < 0.56) & (yy > 0.15) & (yy < 0.72)).astype(np.float32)
    gaps = (np.sin(xx * math.tau * 15.0 + np.floor(yy * 22.0) * 2.1) > -0.20).astype(np.float32)
    glyphs = rows * gaps
    rc = np.sqrt((xx - 0.76) ** 2 + (yy - 0.45) ** 2)
    radar = ((np.abs(rc - 0.145) < 0.013) | (np.abs(rc - 0.082) < 0.009) | ((rc < 0.155) & ((np.abs(xx - 0.76) < 0.006) | (np.abs(yy - 0.45) < 0.006)))).astype(np.float32)
    scr = np.stack([
        0.04 + 0.14 * frame_m + 0.85 * hdr_bar * (1.0 - 0.7 * hdr_txt) + 0.20 * glyphs + 0.42 * radar,
        0.13 + 0.54 * frame_m + 0.66 * hdr_bar * (1.0 - 0.7 * hdr_txt) + 0.92 * glyphs + 0.95 * radar,
        0.22 + 0.68 * frame_m + 0.18 * hdr_bar * (1.0 - 0.7 * hdr_txt) + 0.98 * glyphs + 1.00 * radar,
    ], axis=-1) * scan[:, :, None]
    mats["holonet_screen"] = build_pbr_material("pr_holonet_screen", tmp_dir, scr, emissive=scr, emissive_strength=0.72, metallic=0.05, roughness=0.14)

    # 11. Translucent Holographic Galactic Globe + Ticker Panes
    lat = (np.abs((yy * 10.0) % 1.0 - 0.5) > 0.43).astype(np.float32)
    lon = (np.abs((xx * 16.0) % 1.0 - 0.5) > 0.44).astype(np.float32)
    eq = (np.abs(yy - 0.5) < 0.024).astype(np.float32)
    grid_h = np.clip(np.maximum(lat, lon) * 0.90 + eq, 0.0, 1.0)
    dots = ((_fbm(S, S, 77, 3) > 0.60) & (np.abs(yy - 0.5) < 0.36)).astype(np.float32)
    alpha_h = np.clip(0.18 + 0.72 * grid_h + 0.60 * dots, 0.0, 0.95) * scan
    holo_rgb = np.stack([
        0.14 + 0.86 * eq + 0.78 * dots,
        0.84 + 0.16 * eq + 0.14 * dots,
        1.00 * (1 - eq * 0.60),
    ], axis=-1)
    holo_rgba = np.concatenate([np.clip(holo_rgb, 0, 1), alpha_h[:, :, None]], axis=-1)
    mats["holo_globe"] = build_pbr_material(
        "pr_holo_globe", tmp_dir, holo_rgba, emissive=np.clip(holo_rgb * alpha_h[:, :, None], 0, 1),
        emissive_strength=0.72, metallic=0.0, roughness=0.18, alpha_mode="BLEND", double_sided=True
    )

    # 12. Crisp Asymmetric Galactic Neon Signs (Horizontal Fascia + Street-Facing Vertical Banners!)
    def make_neon_sign(
        name_s: str,
        glyphs_seq: list[int],
        c_main: tuple[float, float, float],
        c_acc: tuple[float, float, float],
        vertical: bool = False,
    ) -> bpy.types.Material:
        bdr = ((xx < 0.035) | (xx > 0.965) | (yy < 0.06) | (yy > 0.94)).astype(np.float32)
        if not vertical:
            inner_b = (((np.abs(xx - 0.055) < 0.011) | (np.abs(xx - 0.945) < 0.011) | (np.abs(yy - 0.11) < 0.018) | (np.abs(yy - 0.89) < 0.018)) & (bdr < 0.5)).astype(np.float32)
            pat = _render_galactic_word(S, S, glyphs_seq, 0.09, 0.91, 0.28, 0.78, stroke=0.015, vertical=False)
            sub_bar = ((yy > 0.16) & (yy < 0.21) & (xx > 0.12) & (xx < 0.88) & (np.sin(xx * math.tau * 18.0) > -0.1)).astype(np.float32) * 0.65
        else:
            inner_b = (((np.abs(xx - 0.09) < 0.020) | (np.abs(xx - 0.91) < 0.020) | (np.abs(yy - 0.06) < 0.012) | (np.abs(yy - 0.94) < 0.012)) & (bdr < 0.5)).astype(np.float32)
            pat = _render_galactic_word(S, S, glyphs_seq, 0.20, 0.80, 0.12, 0.88, stroke=0.022, vertical=True)
            sub_bar = ((yy > 0.07) & (yy < 0.10) & (xx > 0.18) & (xx < 0.82)).astype(np.float32) * 0.80
        grime = 0.86 + 0.14 * _fbm(S, S, 91, 3)
        rgb = np.stack([
            (0.05 + bdr * 0.06 + inner_b * c_acc[0] + pat * c_main[0] + sub_bar * c_acc[0]) * grime,
            (0.05 + bdr * 0.06 + inner_b * c_acc[1] + pat * c_main[1] + sub_bar * c_acc[1]) * grime,
            (0.08 + bdr * 0.07 + inner_b * c_acc[2] + pat * c_main[2] + sub_bar * c_acc[2]) * grime,
        ], axis=-1) * scan[:, :, None]
        em = np.stack([
            inner_b * c_acc[0] * 0.85 + pat * c_main[0] + sub_bar * c_acc[0],
            inner_b * c_acc[1] * 0.85 + pat * c_main[1] + sub_bar * c_acc[1],
            inner_b * c_acc[2] * 0.85 + pat * c_main[2] + sub_bar * c_acc[2],
        ], axis=-1) * scan[:, :, None]
        return build_pbr_material(name_s, tmp_dir, np.clip(rgb, 0, 1), emissive=np.clip(em, 0, 1), emissive_strength=0.72, metallic=0.22, roughness=0.28, double_sided=True)

    mats["sign_amber"] = make_neon_sign("pr_sign_amber", [0, 3, 6, 1, 8, 4, 11, 5], (1.00, 0.66, 0.14), (0.18, 0.92, 1.00))
    mats["sign_cyan"] = make_neon_sign("pr_sign_cyan", [2, 7, 9, 10, 1, 6, 3, 8], (0.18, 0.94, 1.00), (1.00, 0.36, 0.48))
    mats["sign_arch"] = make_neon_sign("pr_sign_arch", [5, 0, 11, 3, 8, 2, 7, 1, 4], (1.00, 0.72, 0.18), (0.20, 0.90, 1.00))
    mats["banner_amber"] = make_neon_sign("pr_banner_amber", [0, 7, 3, 11, 6], (1.00, 0.62, 0.14), (1.00, 0.24, 0.34), vertical=True)
    mats["banner_cyan"] = make_neon_sign("pr_banner_cyan", [2, 8, 5, 1, 9], (0.16, 0.94, 1.00), (1.00, 0.68, 0.18), vertical=True)

    # 13. Championship Pit Ring Holographic Crest (Gold/Crimson Gauntlet & Laurel)
    r_c = np.sqrt((xx - 0.5) ** 2 + (yy - 0.5) ** 2)
    ring1 = (np.abs(r_c - 0.40) < 0.028).astype(np.float32)
    ring2 = (np.abs(r_c - 0.32) < 0.016).astype(np.float32)
    chev = ((np.abs(np.abs(xx - 0.5) - (yy - 0.20) * 0.65) < 0.036) & (yy > 0.20) & (yy < 0.72)).astype(np.float32)
    fist = ((np.abs(xx - 0.5) < 0.12) & (yy > 0.38) & (yy < 0.68)).astype(np.float32)
    knuck = ((np.abs(((xx - 0.38) / 0.24 * 4.0) % 1.0 - 0.5) > 0.40) & (yy > 0.54) & (yy < 0.68)).astype(np.float32)
    crest = np.clip(ring1 + ring2 * 0.85 + chev * 0.95 + fist * (1.0 - knuck * 0.72), 0.0, 1.0)
    alpha_cr = np.clip(crest * 0.95 + ((r_c < 0.40).astype(np.float32) * 0.14), 0.0, 0.96) * scan
    cr_rgb = np.stack([
        1.00 * (ring1 + fist + chev) + 0.94 * ring2,
        0.68 * (ring1 + fist) + 0.28 * (ring2 + chev),
        0.14 * (ring1 + fist) + 0.08 * ring2,
    ], axis=-1)
    cr_rgba = np.concatenate([np.clip(cr_rgb, 0, 1), alpha_cr[:, :, None]], axis=-1)
    mats["holo_ufc_crest"] = build_pbr_material(
        "pr_holo_ufc", tmp_dir, cr_rgba, emissive=np.clip(cr_rgb * alpha_cr[:, :, None], 0, 1),
        emissive_strength=0.72, metallic=0.0, roughness=0.18, alpha_mode="BLEND", double_sided=True
    )

    # 14. Spice Jars & Tech Canisters & Saffron Spice Mounds (granular procedural PBR)
    S_sp = 256
    y_sp, x_sp = np.mgrid[0:S_sp, 0:S_sp].astype(np.float32) / float(S_sp)
    for idx_sp, (cname, rgb_v, em_f) in enumerate([
        ("spice_emerald", (0.14, 0.86, 0.46), 0.55),
        ("spice_ruby", (0.94, 0.22, 0.24), 0.55),
        ("spice_saffron", (0.96, 0.68, 0.12), 0.24),
    ]):
        n_sp1 = _fbm(S_sp, S_sp, 401 + idx_sp * 29, 5)
        n_sp2 = _fbm(S_sp, S_sp, 509 + idx_sp * 31, 4)
        grain = np.sin((x_sp * 28.0 + n_sp1 * 3.0) * math.tau) * np.sin((y_sp * 28.0 + n_sp2 * 3.0) * math.tau) * 0.5 + 0.5
        h_sp = np.clip(0.32 + 0.40 * n_sp1 + 0.28 * grain, 0.0, 1.0)
        shade = 0.68 + 0.42 * h_sp
        arr = np.clip(np.array(rgb_v, dtype=np.float32)[None, None, :] * shade[:, :, None], 0.0, 1.0)
        orm_sp = np.stack([
            np.clip(0.72 + 0.28 * h_sp, 0.42, 1.0),
            np.clip(0.28 + 0.42 * (1.0 - n_sp2) + 0.12 * (1.0 - grain), 0.16, 0.86),
            np.clip(0.06 + 0.16 * grain * (1.0 if cname != "spice_saffron" else 0.2), 0.02, 0.28),
        ], axis=-1)
        mats[cname] = build_pbr_material(
            f"pr_{cname}", tmp_dir, arr, normal=height_to_normal(h_sp, 3.2), orm=orm_sp,
            emissive=np.clip(arr * em_f, 0.0, 1.0), emissive_strength=0.68
        )

    return mats


# ---------------------------------------------------------------------------
# Triangulated Clean BMesh Primitives (100% MikkTSpace Tangent Clean!)
# ---------------------------------------------------------------------------

def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def ensure_positive_uvs(bm: bmesh.types.BMesh) -> None:
    uv_layer = bm.loops.layers.uv.active
    if uv_layer is None:
        return
    for face in bm.faces:
        loops = list(face.loops)
        if len(loops) < 3:
            continue
        area2 = 0.0
        for i in range(len(loops)):
            u0, v0 = loops[i][uv_layer].uv
            u1, v1 = loops[(i + 1) % len(loops)][uv_layer].uv
            area2 += u0 * v1 - u1 * v0
        if area2 < -1e-9:
            for loop in loops:
                u, v = loop[uv_layer].uv
                loop[uv_layer].uv = (-u, v)


def auto_box_uv(bm: bmesh.types.BMesh, scale: float = 0.55) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                u, v = co.x * scale, co.y * scale
            elif ax >= ay:
                u, v = co.y * scale, co.z * scale
            else:
                u, v = co.x * scale, co.z * scale
            loop[uv_layer].uv = (u, v)
    ensure_positive_uvs(bm)


def planar_uv_quad(bm: bmesh.types.BMesh, verts: list[bmesh.types.BMVert]) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    face = bm.faces.new(verts)
    for loop, uv in zip(face.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
        loop[uv_layer].uv = uv


def make_mesh_obj(name: str, bm: bmesh.types.BMesh, mat: bpy.types.Material, smooth: bool = False) -> bpy.types.Object | None:
    if len(bm.verts) == 0 or len(bm.faces) == 0:
        bm.free()
        return None
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    for f in bm.faces:
        f.smooth = smooth
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.data.materials.append(mat)
    return obj


def _merge_sub(parent: bmesh.types.BMesh, sub: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp")
    sub.to_mesh(tmp)
    sub.free()
    parent.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_beveled_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    bevel: float = 0.025,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
    if bevel > 0.001:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bevel, min(size) * 0.28), segments=2, affect="EDGES")
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub)
    _merge_sub(bm, sub)


def add_cylinder(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    r1: float,
    r2: float,
    depth: float,
    segs: int = 16,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r1, radius2=r2, depth=depth)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub)
    _merge_sub(bm, sub)


def add_tube_between(bm: bmesh.types.BMesh, p0: tuple[float, float, float], p1: tuple[float, float, float], radius: float, segs: int = 8) -> None:
    v0, v1 = Vector(p0), Vector(p1)
    d = v1 - v0
    length = d.length
    if length < 1e-5:
        return
    mid = (v0 + v1) * 0.5
    q = Vector((0, 0, 1)).rotation_difference(d.normalized())
    sub = bmesh.new()
    bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=radius, radius2=radius, depth=length)
    m = Matrix.Translation(mid) @ q.to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub)
    _merge_sub(bm, sub)


def add_torus_ring(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    major_r: float,
    minor_r: float,
    major_segs: int = 28,
    minor_segs: int = 8,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings = []
    for i in range(major_segs):
        a = (i / major_segs) * math.tau
        ca, sa = math.cos(a), math.sin(a)
        ring = []
        for j in range(minor_segs):
            b = (j / minor_segs) * math.tau
            r = major_r + minor_r * math.cos(b)
            z = minor_r * math.sin(b)
            ring.append(sub.verts.new(Vector((r * ca, r * sa, z))))
        rings.append(ring)
    for i in range(major_segs):
        ni = (i + 1) % major_segs
        for j in range(minor_segs):
            nj = (j + 1) % minor_segs
            f = sub.faces.new([rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]])
            for loop, uv in zip(f.loops, [(i / major_segs, j / minor_segs), ((i + 1) / major_segs, j / minor_segs), ((i + 1) / major_segs, (j + 1) / minor_segs), (i / major_segs, (j + 1) / minor_segs)]):
                loop[uv_layer].uv = uv
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    _merge_sub(bm, sub)


def add_uv_sphere(bm: bmesh.types.BMesh, center: tuple[float, float, float], radius: float, u_segs: int = 24, v_segs: int = 16) -> None:
    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=u_segs, v_segments=v_segs, radius=radius)
    uv_layer = sub.loops.layers.uv.verify()
    for face in sub.faces:
        for loop in face.loops:
            p = loop.vert.co.normalized()
            loop[uv_layer].uv = (0.5 + math.atan2(p.y, p.x) / math.tau, 0.5 + math.asin(max(-1.0, min(1.0, p.z))) / math.pi)
    bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(center)), verts=sub.verts)
    _merge_sub(bm, sub)


def add_quad_panel(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width: float,
    height: float,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    hw, hh = width * 0.5, height * 0.5
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    pts = [Vector((-hw, 0.0, -hh)), Vector((hw, 0.0, -hh)), Vector((hw, 0.0, hh)), Vector((-hw, 0.0, hh))]
    planar_uv_quad(bm, [bm.verts.new(m @ p) for p in pts])


def add_draped_awning(
    bm: bmesh.types.BMesh,
    width: float,
    depth: float,
    z_back: float,
    z_front: float,
    sag: float = 0.14,
    nx: int = 16,
    ny: int = 10,
) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    for iy in range(ny + 1):
        v = iy / ny
        y = (v - 0.5) * depth
        z_line = z_back * (1.0 - v) + z_front * v
        row: list[bmesh.types.BMVert] = []
        for ix in range(nx + 1):
            u = ix / nx
            x = (u - 0.5) * width
            bay = (u * 2.0) % 1.0
            droop = math.sin(bay * math.pi) * math.sin(v * math.pi)
            ripple = 0.018 * math.sin(u * math.tau * 3.0) * math.sin(v * math.pi)
            z = z_line - sag * (0.65 * droop + 0.35 * math.sin(v * math.pi)) + ripple
            row.append(bm.verts.new(Vector((x, y, z))))
        grid.append(row)
    for iy in range(ny):
        for ix in range(nx):
            f = bm.faces.new([grid[iy][ix], grid[iy][ix + 1], grid[iy + 1][ix + 1], grid[iy + 1][ix]])
            for loop, uv in zip(f.loops, [(ix / nx, iy / ny), ((ix + 1) / nx, iy / ny), ((ix + 1) / nx, (iy + 1) / ny), (ix / nx, (iy + 1) / ny)]):
                loop[uv_layer].uv = uv
    val_bot = []
    for ix in range(nx + 1):
        u = ix / nx
        scallop = 0.075 * abs(math.sin(u * math.pi * 6.0))
        top_v = grid[ny][ix].co
        val_bot.append(bm.verts.new(Vector((top_v.x, top_v.y + 0.02, top_v.z - 0.25 - scallop))))
    for ix in range(nx):
        f = bm.faces.new([grid[ny][ix], val_bot[ix], val_bot[ix + 1], grid[ny][ix + 1]])
        for loop, uv in zip(f.loops, [(ix / nx, 0.16), (ix / nx, 0.0), ((ix + 1) / nx, 0.0), ((ix + 1) / nx, 0.16)]):
            loop[uv_layer].uv = uv


def add_side_curtain(bm: bmesh.types.BMesh, x_pos: float, y_back: float, y_front: float, z_bot: float, z_top: float) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    ny, nz = 8, 10
    grid = []
    for iz in range(nz + 1):
        vz = iz / nz
        z = z_bot + (z_top - z_bot) * vz
        pinch = math.exp(-((vz - 0.38) * 4.5) ** 2)
        row = []
        for iy in range(ny + 1):
            vy = iy / ny
            y = y_back + (y_front - y_back) * vy * (1.0 - 0.42 * pinch)
            pleat = 0.055 * math.sin(vy * math.pi * 4.0) * (1.0 - 0.5 * pinch)
            row.append(bm.verts.new(Vector((x_pos + pleat, y, z))))
        grid.append(row)
    for iz in range(nz):
        for iy in range(ny):
            f = bm.faces.new([grid[iz][iy], grid[iz][iy + 1], grid[iz + 1][iy + 1], grid[iz + 1][iy]])
            for loop, uv in zip(f.loops, [(iy / ny, iz / nz), ((iy + 1) / ny, iz / nz), ((iy + 1) / ny, (iz + 1) / nz), (iy / ny, (iz + 1) / nz)]):
                loop[uv_layer].uv = uv


def add_lantern(bm_metal: bmesh.types.BMesh, bm_glow: bmesh.types.BMesh, top_pos: tuple[float, float, float], chain_len: float = 0.30) -> None:
    x, y, z = top_pos
    add_cylinder(bm_metal, (x, y, z - chain_len * 0.5), 0.014, 0.014, chain_len, segs=8)
    lz = z - chain_len
    add_cylinder(bm_metal, (x, y, lz - 0.032), 0.14, 0.04, 0.070, segs=12)
    add_cylinder(bm_glow, (x, y, lz - 0.175), 0.105, 0.130, 0.24, segs=12)
    add_cylinder(bm_metal, (x, y, lz - 0.315), 0.045, 0.115, 0.065, segs=12)


def add_amphora(bm_body: bmesh.types.BMesh, bm_brass: bmesh.types.BMesh, pos: tuple[float, float, float], scale: float = 1.0) -> None:
    """Sculpted Outer-Rim tapered spice amphora with flanged neck & brass collar."""
    x, y, z = pos
    add_cylinder(bm_brass, (x, y, z + 0.025 * scale), 0.07 * scale, 0.08 * scale, 0.05 * scale, segs=12)
    add_cylinder(bm_body, (x, y, z + 0.12 * scale), 0.075 * scale, 0.115 * scale, 0.16 * scale, segs=12)
    add_cylinder(bm_body, (x, y, z + 0.24 * scale), 0.115 * scale, 0.052 * scale, 0.10 * scale, segs=12)
    add_cylinder(bm_brass, (x, y, z + 0.32 * scale), 0.052 * scale, 0.068 * scale, 0.07 * scale, segs=12)
    add_cylinder(bm_brass, (x, y, z + 0.37 * scale), 0.048 * scale, 0.032 * scale, 0.04 * scale, segs=10)


def add_vibroblade(bm_steel: bmesh.types.BMesh, bm_dark: bmesh.types.BMesh, bm_brass: bmesh.types.BMesh, bm_glow: bmesh.types.BMesh, pos: tuple[float, float, float]) -> None:
    """Recognizable KOTOR II style mounted vibroblade."""
    x, y, z = pos
    add_cylinder(bm_dark, (x - 0.56, y, z), 0.026, 0.024, 0.28, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
    add_beveled_box(bm_brass, (x - 0.40, y, z), (0.06, 0.06, 0.16), bevel=0.01)
    add_beveled_box(bm_steel, (x + 0.12, y, z + 0.006), (0.98, 0.026, 0.095), bevel=0.008)
    add_beveled_box(bm_glow, (x + 0.14, y + 0.008, z - 0.044), (0.94, 0.014, 0.018), bevel=0.003)


def add_blaster_carbine(bm_dark: bmesh.types.BMesh, bm_steel: bmesh.types.BMesh, bm_brass: bmesh.types.BMesh, bm_glow: bmesh.types.BMesh, pos: tuple[float, float, float]) -> None:
    """Recognizable Star Wars heavy blaster carbine."""
    x, y, z = pos
    add_beveled_box(bm_dark, (x - 0.10, y, z), (0.56, 0.07, 0.13), bevel=0.012)
    add_cylinder(bm_steel, (x + 0.38, y, z + 0.02), 0.028, 0.025, 0.48, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
    add_cylinder(bm_brass, (x + 0.62, y, z + 0.02), 0.036, 0.042, 0.09, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
    add_cylinder(bm_dark, (x - 0.04, y, z + 0.11), 0.024, 0.024, 0.28, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
    add_beveled_box(bm_dark, (x - 0.22, y, z - 0.12), (0.09, 0.055, 0.16), bevel=0.01, rot_xyz=(0, 0.28, 0))
    add_beveled_box(bm_dark, (x - 0.48, y, z - 0.03), (0.28, 0.055, 0.10), bevel=0.01)
    add_beveled_box(bm_glow, (x + 0.08, y + 0.036, z + 0.01), (0.14, 0.012, 0.026), bevel=0.003)


# ---------------------------------------------------------------------------
# 6 Ultra-Quality Hero Assets
# ---------------------------------------------------------------------------

def build_holonet_kiosk(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_steel, bm_dark, bm_brass = bmesh.new(), bmesh.new(), bmesh.new()
    bm_cyan, bm_screen, bm_holo = bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy octagonal pedestal + glowing floor halo + brass anchor lugs
    add_cylinder(bm_dark, (0, 0, 0.08), 0.78, 0.68, 0.16, segs=8)
    add_cylinder(bm_steel, (0, 0, 0.20), 0.62, 0.54, 0.12, segs=8)
    add_torus_ring(bm_cyan, (0, 0, 0.165), 0.68, 0.018, major_segs=28, minor_segs=8)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        add_beveled_box(bm_brass, (math.cos(ang) * 0.60, math.sin(ang) * 0.60, 0.14), (0.24, 0.10, 0.18), bevel=0.012, rot_xyz=(0, 0, ang))

    # Central spine + angled acoustic privacy wings + brass twin relay antennae
    add_beveled_box(bm_dark, (0, -0.10, 0.86), (0.62, 0.48, 1.22), bevel=0.04)
    add_beveled_box(bm_steel, (0, -0.18, 0.90), (0.76, 0.34, 1.04), bevel=0.03)
    for sx in (-0.44, 0.44):
        add_beveled_box(bm_steel, (sx, 0.08, 1.18), (0.075, 0.52, 0.82), bevel=0.02, rot_xyz=(0, 0, -0.18 if sx > 0 else 0.18))
        add_beveled_box(bm_brass, (sx * 0.86, -0.12, 0.84), (0.06, 0.42, 0.94), bevel=0.012)
        add_cylinder(bm_brass, (sx * 1.06, -0.26, 1.54), 0.022, 0.011, 1.08, segs=10)
        add_cylinder(bm_cyan, (sx * 1.06, -0.26, 2.10), 0.034, 0.016, 0.08, segs=10)

    # Cantilevered curved overhead holo-emitter hood framing the globe!
    add_beveled_box(bm_dark, (0, -0.36, 1.88), (0.24, 0.18, 1.38), bevel=0.025)
    add_beveled_box(bm_steel, (0, -0.24, 2.52), (0.30, 0.48, 0.14), bevel=0.025, rot_xyz=(0.24, 0, 0))
    add_cylinder(bm_brass, (0, -0.06, 2.48), 0.16, 0.22, 0.08, segs=14)
    add_cylinder(bm_cyan, (0, -0.06, 2.43), 0.13, 0.13, 0.025, segs=14)

    # Ergonomic forward console + glowing HoloNet screen + illuminated button keys
    add_beveled_box(bm_steel, (0, 0.25, 1.10), (0.94, 0.56, 0.14), bevel=0.03, rot_xyz=(-0.46, 0, 0))
    add_beveled_box(bm_dark, (0, 0.27, 1.15), (0.82, 0.46, 0.05), bevel=0.015, rot_xyz=(-0.46, 0, 0))
    add_quad_panel(bm_screen, (0, 0.29, 1.20), 0.76, 0.40, rot_xyz=(-math.pi * 0.5 - 0.46, 0, math.pi))
    for kx in (-0.28, -0.14, 0.0, 0.14, 0.28):
        add_beveled_box(bm_cyan, (kx, 0.47, 1.00), (0.085, 0.048, 0.026), bevel=0.005, rot_xyz=(-0.46, 0, 0))

    # Emitter crown + translucent holographic Galactic Globe + 3D wire halos + side news panes
    add_cylinder(bm_dark, (0, -0.06, 1.46), 0.38, 0.32, 0.14, segs=12)
    add_cylinder(bm_brass, (0, -0.06, 1.55), 0.32, 0.26, 0.06, segs=16)
    add_cylinder(bm_cyan, (0, -0.06, 1.59), 0.23, 0.21, 0.030, segs=16)
    add_uv_sphere(bm_holo, (0, -0.06, 2.02), 0.32, u_segs=24, v_segs=16)
    add_torus_ring(bm_cyan, (0, -0.06, 2.02), 0.42, 0.015, rot_xyz=(0.45, 0.28, 0.0))
    add_torus_ring(bm_brass, (0, -0.06, 2.02), 0.48, 0.011, rot_xyz=(-0.38, 0.52, 0.0))
    add_torus_ring(bm_cyan, (0, -0.06, 2.02), 0.335, 0.008, rot_xyz=(0.0, 0.0, 0.0))
    # Twin orbiting holo-satellites
    add_uv_sphere(bm_cyan, (0.38, 0.14, 2.18), 0.032, u_segs=10, v_segs=8)
    add_uv_sphere(bm_brass, (-0.40, 0.10, 1.88), 0.028, u_segs=10, v_segs=8)
    add_quad_panel(bm_holo, (-0.54, 0.06, 2.02), 0.44, 0.30, rot_xyz=(0, 0, 0.44))
    add_quad_panel(bm_holo, (0.54, 0.06, 2.02), 0.44, 0.30, rot_xyz=(0, 0, -0.44))

    return [o for o in [
        make_mesh_obj("holonet_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("holonet_dark", bm_dark, mats["dark_alloy"]),
        make_mesh_obj("holonet_brass", bm_brass, mats["brass"], smooth=True),
        make_mesh_obj("holonet_cyan", bm_cyan, mats["neon_cyan"], smooth=True),
        make_mesh_obj("holonet_screen", bm_screen, mats["holonet_screen"]),
        make_mesh_obj("holonet_holo", bm_holo, mats["holo_globe"], smooth=True),
    ] if o is not None]


def build_bazaar_stall(mats: dict[str, bpy.types.Material], variant: str) -> list[bpy.types.Object]:
    is_spice = variant == "spice"
    bm_steel, bm_dark, bm_brass = bmesh.new(), bmesh.new(), bmesh.new()
    bm_fab, bm_sign, bm_glow = bmesh.new(), bmesh.new(), bmesh.new()
    bm_acc_a, bm_acc_b, bm_saffron = bmesh.new(), bmesh.new(), bmesh.new()

    W, D = 3.8, 2.4
    hw, hd = W * 0.5, D * 0.5

    # Deck platform + corner structural posts + brass footings + recessed neon trim strips
    add_beveled_box(bm_dark, (0, 0, 0.05), (W + 0.16, D + 0.16, 0.10), bevel=0.025)
    for sx in (-hw + 0.13, hw - 0.13):
        add_beveled_box(bm_dark, (sx, -hd + 0.13, 1.54), (0.15, 0.15, 2.98), bevel=0.02)
        add_beveled_box(bm_dark, (sx, hd - 0.13, 1.38), (0.14, 0.14, 2.66), bevel=0.02)
        add_beveled_box(bm_brass, (sx, hd - 0.13, 0.24), (0.20, 0.20, 0.34), bevel=0.02)
        add_beveled_box(bm_glow if is_spice else bm_acc_a, (sx, hd - 0.04, 1.55), (0.042, 0.032, 1.38), bevel=0.008)
        add_beveled_box(bm_dark, (sx, 0.0, 2.86), (0.11, D + 0.42, 0.11), bevel=0.015, rot_xyz=(-0.12, 0, 0))
        add_beveled_box(bm_brass, (sx, hd - 0.42, 2.48), (0.08, 0.55, 0.08), bevel=0.01, rot_xyz=(0.68, 0, 0))
    add_beveled_box(bm_dark, (0, -hd + 0.13, 2.98), (W, 0.12, 0.12), bevel=0.02)
    add_beveled_box(bm_dark, (0, hd - 0.13, 2.68), (W, 0.12, 0.12), bevel=0.02)
    add_beveled_box(bm_dark, (0, 0.0, 2.88), (0.10, D + 0.28, 0.10), bevel=0.015, rot_xyz=(-0.12, 0, 0))

    # Front display counter with RECESSED ARMORED LOUVERED VENT BAY + brass ribs (ZERO blank neon block!)
    add_beveled_box(bm_steel, (0, hd - 0.44, 0.53), (W - 0.36, 0.74, 0.94), bevel=0.035)
    add_beveled_box(bm_dark, (0, hd - 0.44, 1.01), (W - 0.24, 0.86, 0.09), bevel=0.02)
    add_beveled_box(bm_brass, (0, hd - 0.04, 0.84), (W - 0.44, 0.05, 0.06), bevel=0.012)
    # Recessed front light-strip framed by armored louvers & vertical brass stanchions
    add_beveled_box(bm_dark, (0, hd - 0.05, 0.46), (W - 0.72, 0.06, 0.46), bevel=0.015)
    strip_tgt = bm_glow if is_spice else bm_acc_a
    add_beveled_box(strip_tgt, (0, hd - 0.065, 0.46), (W - 0.90, 0.025, 0.30), bevel=0.005)
    for lz in (0.36, 0.46, 0.56):
        add_beveled_box(bm_dark, (0, hd - 0.032, lz), (W - 0.84, 0.04, 0.042), bevel=0.006)
    for vx in (-0.82, 0.0, 0.82):
        add_beveled_box(bm_brass, (vx, hd - 0.028, 0.46), (0.065, 0.055, 0.48), bevel=0.01)

    # Rear shelving + backdrop wall
    add_beveled_box(bm_dark, (0, -hd + 0.26, 1.28), (W - 0.36, 0.10, 2.36), bevel=0.02)
    for sz in (0.74, 1.40, 2.02):
        add_beveled_box(bm_steel, (0, -hd + 0.48, sz), (W - 0.48, 0.40, 0.065), bevel=0.012)

    # Overhead double-sided crisp galactic neon fascia signboard
    add_beveled_box(bm_dark, (0, hd + 0.08, 3.04), (2.92, 0.18, 0.60), bevel=0.025)
    add_beveled_box(bm_brass, (0, hd + 0.08, 3.35), (2.98, 0.22, 0.05), bevel=0.01)
    add_quad_panel(bm_sign, (0, hd + 0.18, 3.04), 2.74, 0.48, rot_xyz=(0, 0, math.pi))
    add_quad_panel(bm_sign, (0, hd - 0.02, 3.04), 2.74, 0.48, rot_xyz=(0, 0, 0))

    # Draped sagging woven awning + tied-back side bazaar curtains
    add_draped_awning(bm_fab, W + 0.34, D + 0.64, z_back=3.08, z_front=2.70, sag=0.15)
    add_side_curtain(bm_fab, -hw + 0.14, -hd + 0.22, hd - 0.24, 0.18, 2.68)
    add_side_curtain(bm_fab, hw - 0.14, -hd + 0.22, hd - 0.24, 0.18, 2.68)

    # 3 Warm Glowing Bazaar Lanterns suspended along front eave
    for lx in (-1.38, 0.0, 1.38):
        add_lantern(bm_brass, bm_glow, (lx, hd + 0.25, 2.66), chain_len=0.24)

    # Rich Star Wars 3D merchandise!
    if is_spice:
        # Tapered spice amphorae + open brass bowls heaped with glowing saffron/ruby/emerald spices!
        for i, px in enumerate((-1.26, -0.94, 0.94, 1.26)):
            add_amphora(bm_acc_a if i % 2 == 0 else bm_acc_b, bm_brass, (px, hd - 0.44, 1.055), scale=0.92)
        for bx, bm_sp in [(-0.46, bm_saffron), (0.0, bm_acc_b), (0.46, bm_acc_a)]:
            add_cylinder(bm_brass, (bx, hd - 0.44, 1.11), 0.12, 0.19, 0.11, segs=14)
            add_uv_sphere(bm_sp, (bx, hd - 0.44, 1.16), 0.135, u_segs=12, v_segs=8)
        for i, px in enumerate((-1.20, -0.60, 0.0, 0.60, 1.20)):
            add_beveled_box(bm_steel, (px, -hd + 0.48, 0.93), (0.42, 0.30, 0.30), bevel=0.02)
            add_amphora(bm_acc_a if i % 2 == 0 else bm_acc_b, bm_brass, (px, -hd + 0.48, 1.43), scale=1.02)
            add_amphora(bm_brass, bm_dark, (px, -hd + 0.48, 2.05), scale=0.88)
    else:
        # 3D Star Wars Weapons, Blasters & Unarmed Championship Gauntlets!
        # Counterfront: glowing power canisters + armored fighting gauntlets on brass display plinths
        for px in (-1.28, -0.94):
            add_cylinder(bm_steel, (px, hd - 0.44, 1.19), 0.105, 0.105, 0.26, segs=12)
            add_cylinder(bm_acc_a, (px, hd - 0.44, 1.19), 0.114, 0.114, 0.060, segs=12)
        # Pair of armored combat gauntlets / wraps in center-right showcase!
        for gx in (0.64, 1.06):
            add_beveled_box(bm_dark, (gx, hd - 0.44, 1.10), (0.28, 0.24, 0.08), bevel=0.015)
            add_beveled_box(bm_brass, (gx, hd - 0.44, 1.22), (0.14, 0.18, 0.16), bevel=0.025)
            add_beveled_box(bm_acc_b, (gx, hd - 0.34, 1.24), (0.12, 0.03, 0.045), bevel=0.008)
        # Center counter: open tactical weapon case + blaster carbine
        add_blaster_carbine(bm_dark, bm_steel, bm_brass, bm_acc_a, (-0.12, hd - 0.46, 1.18))
        # Rear weapon rack: mounted vibroblades & heavy blaster carbine!
        add_vibroblade(bm_steel, bm_dark, bm_brass, bm_acc_a, (-0.68, -hd + 0.44, 1.72))
        add_vibroblade(bm_steel, bm_dark, bm_brass, bm_acc_b, (0.72, -hd + 0.44, 1.72))
        add_blaster_carbine(bm_dark, bm_steel, bm_brass, bm_acc_a, (-0.64, -hd + 0.44, 2.26))
        add_blaster_carbine(bm_dark, bm_steel, bm_brass, bm_acc_b, (0.66, -hd + 0.44, 2.26))
        for px in (-1.22, -0.42, 0.42, 1.22):
            add_beveled_box(bm_dark, (px, -hd + 0.48, 0.94), (0.46, 0.32, 0.34), bevel=0.02)
            add_beveled_box(bm_acc_b, (px, -hd + 0.65, 0.96), (0.12, 0.02, 0.04), bevel=0.004)

    return [o for o in [
        make_mesh_obj(f"stall_{variant}_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj(f"stall_{variant}_dark", bm_dark, mats["dark_alloy"]),
        make_mesh_obj(f"stall_{variant}_brass", bm_brass, mats["brass"], smooth=True),
        make_mesh_obj(f"stall_{variant}_fab", bm_fab, mats["fabric_crimson" if is_spice else "fabric_teal"], smooth=True),
        make_mesh_obj(f"stall_{variant}_sign", bm_sign, mats["sign_amber" if is_spice else "sign_cyan"]),
        make_mesh_obj(f"stall_{variant}_glow", bm_glow, mats["lantern_amber"], smooth=True),
        make_mesh_obj(f"stall_{variant}_acc_a", bm_acc_a, mats["spice_emerald" if is_spice else "neon_cyan"], smooth=True),
        make_mesh_obj(f"stall_{variant}_acc_b", bm_acc_b, mats["spice_ruby" if is_spice else "neon_arena"], smooth=True),
        make_mesh_obj(f"stall_{variant}_saffron", bm_saffron, mats["spice_saffron"], smooth=True),
    ] if o is not None]


def build_bazaar_arch(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_dark, bm_steel, bm_brass = bmesh.new(), bmesh.new(), bmesh.new()
    bm_glow, bm_sign, bm_ban_a, bm_ban_b, bm_cyan = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    span = 5.4
    hs = span * 0.5
    H = 4.10

    # Twin tapered industrial portal piers + brass capitals + street-facing vertical neon banners!
    for sx in (-hs, hs):
        sign = 1.0 if sx > 0 else -1.0
        add_beveled_box(bm_dark, (sx, 0, 0.28), (0.78, 0.80, 0.56), bevel=0.045)
        add_beveled_box(bm_dark, (sx, 0, H * 0.48), (0.44, 0.48, H * 0.96), bevel=0.03)
        add_beveled_box(bm_steel, (sx, 0, H * 0.48), (0.52, 0.28, H - 0.6), bevel=0.02)
        add_beveled_box(bm_cyan, (sx, 0.26, H * 0.46), (0.055, 0.038, H - 1.1), bevel=0.008)
        add_beveled_box(bm_cyan, (sx, -0.26, H * 0.46), (0.055, 0.038, H - 1.1), bevel=0.008)
        add_beveled_box(bm_brass, (sx, 0, H * 0.22), (0.58, 0.56, 0.11), bevel=0.015)
        add_beveled_box(bm_brass, (sx, 0, H - 0.16), (0.58, 0.56, 0.12), bevel=0.015)
        # Diagonal knee arch brace
        add_beveled_box(bm_steel, (sx - sign * 0.52, 0, H - 0.55), (0.95, 0.22, 0.15), bevel=0.02, rot_xyz=(0, sign * 0.68, 0))
        # Street-facing (+/-Y!) hanging vertical neon banners suspended from brass outrigger arms!
        bx = sx - sign * 0.58
        add_beveled_box(bm_brass, (sx - sign * 0.42, 0, 3.24), (0.76, 0.09, 0.08), bevel=0.012)
        add_beveled_box(bm_brass, (bx, 0, 1.56), (0.58, 0.09, 0.07), bevel=0.012)
        add_beveled_box(bm_dark, (bx, 0, 2.40), (0.54, 0.08, 1.62), bevel=0.012)
        tgt = bm_ban_a if sx < 0 else bm_ban_b
        add_quad_panel(tgt, (bx, 0.055, 2.40), 0.48, 1.52, rot_xyz=(0, 0, math.pi))
        add_quad_panel(tgt, (bx, -0.055, 2.40), 0.48, 1.52, rot_xyz=(0, 0, 0))

    # Open curved truss arch (double chords + diagonal truss struts!) + marquee header
    segs = 8
    for i in range(segs):
        t0, t1 = i / segs, (i + 1) / segs
        x0, x1 = -hs + span * t0, -hs + span * t1
        z0 = H + 0.58 * math.sin(t0 * math.pi)
        z1 = H + 0.58 * math.sin(t1 * math.pi)
        dx, dz = x1 - x0, z1 - z0
        length = math.hypot(dx, dz) + 0.06
        ang = -math.atan2(dz, dx)
        mx, mz = 0.5 * (x0 + x1), 0.5 * (z0 + z1)
        add_beveled_box(bm_dark, (mx, 0, mz), (length, 0.38, 0.15), bevel=0.02, rot_xyz=(0, ang, 0))
        add_beveled_box(bm_brass, (mx, 0, mz + 0.28), (length, 0.22, 0.09), bevel=0.012, rot_xyz=(0, ang, 0))
        # Diagonal truss web struts
        add_tube_between(bm_steel, (x0, 0.12, z0), (x1, 0.12, z1 + 0.26), 0.028, segs=6)
        add_tube_between(bm_steel, (x0, -0.12, z0), (x1, -0.12, z1 + 0.26), 0.028, segs=6)

    add_beveled_box(bm_dark, (0, 0, H + 1.00), (3.30, 0.22, 0.66), bevel=0.025)
    add_beveled_box(bm_brass, (0, 0, H + 1.35), (3.38, 0.26, 0.06), bevel=0.012)
    add_quad_panel(bm_sign, (0, 0.12, H + 1.00), 3.10, 0.54, rot_xyz=(0, 0, math.pi))
    add_quad_panel(bm_sign, (0, -0.12, H + 1.00), 3.10, 0.54, rot_xyz=(0, 0, 0))

    # 5 Festooned Warm Amber Market Lanterns connected by drooping catenary cable!
    lantern_xs = [-1.8, -0.9, 0.0, 0.9, 1.8]
    cable_pts = []
    for lx in lantern_xs:
        z_arch = H + 0.52 * math.cos((lx / hs) * math.pi * 0.5)
        drop = 0.30 + 0.26 * math.cos((lx / 1.9) * math.pi * 0.5)
        add_lantern(bm_brass, bm_glow, (lx, 0.0, z_arch), chain_len=drop)
        cable_pts.append((lx, 0.0, z_arch - drop))
    all_cable = [(-hs + 0.22, 0.0, H - 0.12)] + cable_pts + [(hs - 0.22, 0.0, H - 0.12)]
    for p0, p1 in zip(all_cable, all_cable[1:]):
        add_tube_between(bm_dark, p0, p1, 0.018, segs=6)

    return [o for o in [
        make_mesh_obj("arch_dark", bm_dark, mats["dark_alloy"]),
        make_mesh_obj("arch_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("arch_brass", bm_brass, mats["brass"], smooth=True),
        make_mesh_obj("arch_glow", bm_glow, mats["lantern_amber"], smooth=True),
        make_mesh_obj("arch_sign", bm_sign, mats["sign_arch"]),
        make_mesh_obj("arch_ban_a", bm_ban_a, mats["banner_amber"]),
        make_mesh_obj("arch_ban_b", bm_ban_b, mats["banner_cyan"]),
        make_mesh_obj("arch_cyan", bm_cyan, mats["neon_cyan"]),
    ] if o is not None]


def build_bazaar_crates(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_rug, bm_steel, bm_dark = bmesh.new(), bmesh.new(), bmesh.new()
    bm_brass, bm_fab_c, bm_fab_t = bmesh.new(), bmesh.new(), bmesh.new()
    bm_glow, bm_cyan, bm_ruby = bmesh.new(), bmesh.new(), bmesh.new()

    add_quad_panel(bm_rug, (0.0, 0.0, 0.022), 2.70, 1.98, rot_xyz=(-math.pi * 0.5, 0, 0.16))

    # Main armored cargo trunk + lid + brass corner bumpers + status strip
    add_beveled_box(bm_steel, (-0.54, -0.22, 0.38), (0.92, 0.72, 0.76), bevel=0.045, rot_xyz=(0, 0, 0.15))
    add_beveled_box(bm_dark, (-0.54, -0.22, 0.78), (0.84, 0.64, 0.07), bevel=0.015, rot_xyz=(0, 0, 0.15))
    add_beveled_box(bm_cyan, (-0.50, 0.15, 0.44), (0.28, 0.04, 0.065), bevel=0.008, rot_xyz=(0, 0, 0.15))

    # Upper strapped trade chest
    add_beveled_box(bm_dark, (-0.44, -0.18, 1.04), (0.58, 0.48, 0.46), bevel=0.035, rot_xyz=(0, 0, -0.22))
    add_beveled_box(bm_brass, (-0.44, -0.18, 1.04), (0.62, 0.10, 0.48), bevel=0.012, rot_xyz=(0, 0, -0.22))

    # Ribbed brass spice barrel + ceramic spice amphora + rolled textiles
    add_cylinder(bm_brass, (0.62, -0.28, 0.44), 0.26, 0.23, 0.88, segs=16)
    add_cylinder(bm_dark, (0.62, -0.28, 0.44), 0.278, 0.278, 0.11, segs=16)
    add_amphora(bm_ruby, bm_brass, (0.14, -0.46, 0.025), scale=1.35)
    add_cylinder(bm_fab_c, (0.46, 0.40, 0.15), 0.14, 0.14, 0.96, segs=12, rot_xyz=(0, math.pi * 0.5, 0.42))
    add_cylinder(bm_fab_t, (0.66, 0.20, 0.14), 0.13, 0.13, 0.92, segs=12, rot_xyz=(0, math.pi * 0.5, 0.28))

    # Portable warm brass lantern resting on crate stack
    add_cylinder(bm_brass, (-0.54, -0.22, 1.30), 0.125, 0.115, 0.055, segs=12)
    add_cylinder(bm_glow, (-0.54, -0.22, 1.44), 0.098, 0.108, 0.24, segs=12)
    add_cylinder(bm_brass, (-0.54, -0.22, 1.58), 0.125, 0.045, 0.065, segs=12)

    return [o for o in [
        make_mesh_obj("crates_rug", bm_rug, mats["bazaar_rug"]),
        make_mesh_obj("crates_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("crates_dark", bm_dark, mats["dark_alloy"]),
        make_mesh_obj("crates_brass", bm_brass, mats["brass"], smooth=True),
        make_mesh_obj("crates_fab_c", bm_fab_c, mats["fabric_crimson"], smooth=True),
        make_mesh_obj("crates_fab_t", bm_fab_t, mats["fabric_teal"], smooth=True),
        make_mesh_obj("crates_glow", bm_glow, mats["lantern_amber"], smooth=True),
        make_mesh_obj("crates_cyan", bm_cyan, mats["neon_cyan"]),
        make_mesh_obj("crates_ruby", bm_ruby, mats["spice_ruby"], smooth=True),
    ] if o is not None]


def build_pit_ring_pylon(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_dark, bm_steel, bm_brass = bmesh.new(), bmesh.new(), bmesh.new()
    bm_arena, bm_holo, bm_lamp = bmesh.new(), bmesh.new(), bmesh.new()

    # Flared armored anchor base + 4 diagonal stabilizing buttress fins
    add_cylinder(bm_dark, (0, 0, 0.12), 0.52, 0.42, 0.24, segs=8)
    add_cylinder(bm_brass, (0, 0, 0.27), 0.40, 0.36, 0.08, segs=8)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        cx, cy = math.cos(ang) * 0.31, math.sin(ang) * 0.31
        add_beveled_box(bm_steel, (cx, cy, 0.42), (0.36, 0.11, 0.64), bevel=0.015, rot_xyz=(0, 0.35, ang))

    add_cylinder(bm_dark, (0, 0, 1.14), 0.24, 0.19, 1.68, segs=8)
    add_cylinder(bm_steel, (0, 0, 1.14), 0.26, 0.22, 0.38, segs=8)

    # 3 Illuminated Arena Plasma-Rope Emitter Collars
    for rz in (0.60, 1.12, 1.62):
        add_cylinder(bm_brass, (0, 0, rz), 0.28, 0.28, 0.12, segs=12)
        add_cylinder(bm_arena, (0, 0, rz), 0.296, 0.296, 0.052, segs=16)

    # Twin angled arena stadium floodlight pods!
    for sx in (-0.30, 0.30):
        add_beveled_box(bm_dark, (sx, 0.10, 2.02), (0.20, 0.24, 0.16), bevel=0.02, rot_xyz=(-0.42, 0, -0.22 if sx > 0 else 0.22))
        add_beveled_box(bm_lamp, (sx, 0.20, 1.98), (0.14, 0.04, 0.10), bevel=0.008, rot_xyz=(-0.42, 0, -0.22 if sx > 0 else 0.22))

    # Crown emitter dish + blazing crossed Championship Holo-Crest!
    add_cylinder(bm_dark, (0, 0, 2.04), 0.28, 0.22, 0.22, segs=8)
    add_cylinder(bm_brass, (0, 0, 2.18), 0.24, 0.20, 0.07, segs=12)
    add_cylinder(bm_arena, (0, 0, 2.22), 0.17, 0.16, 0.035, segs=16)
    add_torus_ring(bm_arena, (0, 0, 2.78), 0.56, 0.018, rot_xyz=(math.pi * 0.5, 0, 0))
    add_quad_panel(bm_holo, (0, 0, 2.78), 1.02, 1.02, rot_xyz=(0, 0, 0.0))
    add_quad_panel(bm_holo, (0, 0, 2.78), 1.02, 1.02, rot_xyz=(0, 0, math.pi * 0.5))

    return [o for o in [
        make_mesh_obj("pylon_dark", bm_dark, mats["dark_alloy"]),
        make_mesh_obj("pylon_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("pylon_brass", bm_brass, mats["brass"], smooth=True),
        make_mesh_obj("pylon_arena", bm_arena, mats["neon_arena"], smooth=True),
        make_mesh_obj("pylon_lamp", bm_lamp, mats["lantern_amber"]),
        make_mesh_obj("pylon_holo", bm_holo, mats["holo_ufc_crest"]),
    ] if o is not None]


# ---------------------------------------------------------------------------
# Export & Studio QA Contact Sheet Renderer
# ---------------------------------------------------------------------------

def export_glb(objs: list[bpy.types.Object], out_path: Path) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objs:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.export_scene.gltf(
        filepath=str(out_path),
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
    )


def render_studio_lineup(out_png: Path, tmp_dir: Path, builders: list[tuple[str, float, callable]]) -> None:
    clear_scene()
    mats = create_material_library(tmp_dir)
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE_NEXT"
    scene.render.resolution_x = 1920
    scene.render.resolution_y = 900
    scene.render.film_transparent = False
    scene.view_settings.view_transform = "AgX"

    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = (0.035, 0.040, 0.068, 1.0)
        bg.inputs[1].default_value = 0.85

    bm_floor = bmesh.new()
    add_beveled_box(bm_floor, (1.5, 0, -0.05), (34.0, 18.0, 0.10), bevel=0.0)
    make_mesh_obj("studio_floor", bm_floor, mats["dark_alloy"])

    for _, xpos, fn in builders:
        objs = fn(mats)
        for o in objs:
            o.location.x += xpos

    def add_light(lname: str, loc: tuple[float, float, float], energy: float, color: tuple[float, float, float], size: float) -> None:
        ld = bpy.data.lights.new(name=lname, type="AREA")
        ld.energy = energy
        ld.color = color
        ld.size = size
        lo = bpy.data.objects.new(name=lname, object_data=ld)
        lo.visible_camera = False
        scene.collection.objects.link(lo)
        lo.location = Vector(loc)
        lo.rotation_euler = (Vector((1.5, 0.0, 1.9)) - lo.location).to_track_quat("-Z", "Y").to_euler()

    add_light("KeyAmber", (-8.0, 14.0, 11.0), 3400.0, (1.0, 0.88, 0.72), 8.0)
    add_light("RimCyan", (12.0, -10.0, 9.0), 2400.0, (0.45, 0.85, 1.0), 8.0)
    add_light("FillFront", (2.0, 16.0, 6.0), 1500.0, (0.85, 0.88, 1.0), 12.0)

    cam_data = bpy.data.cameras.new("StudioCam")
    cam_data.lens = 33.0
    cam_obj = bpy.data.objects.new("StudioCam", cam_data)
    scene.collection.objects.link(cam_obj)
    cam_obj.location = Vector((1.7, 21.5, 5.2))
    cam_obj.rotation_euler = (Vector((1.7, 0.0, 2.05)) - cam_obj.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam_obj

    out_png.parent.mkdir(parents=True, exist_ok=True)
    scene.render.filepath = str(out_png)
    bpy.ops.render.render(write_still=True)


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out-dir", type=Path, required=True)
    ap.add_argument("--studio-shot", type=Path, default=None)
    args = ap.parse_args(argv)

    assets: list[tuple[str, float, callable]] = [
        ("pr_holonet_kiosk", -9.0, build_holonet_kiosk),
        ("pr_nar_stall_sp", -5.2, lambda m: build_bazaar_stall(m, "spice")),
        ("pr_nar_bz_arch", 0.4, build_bazaar_arch),
        ("pr_nar_stall_arm", 6.0, lambda m: build_bazaar_stall(m, "arms")),
        ("pr_nar_bz_crates", 9.8, build_bazaar_crates),
        ("pr_pit_pylon", 12.3, build_pit_ring_pylon),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_phase_a_tex_") as td:
        tmp_dir = Path(td)
        for stem, _, fn in assets:
            clear_scene()
            mats = create_material_library(tmp_dir)
            objs = fn(mats)
            out_path = args.out_dir / f"{stem}.glb"
            export_glb(objs, out_path)
            kb = out_path.stat().st_size / 1024.0
            print(f"build_phase_a_glb: wrote {out_path} ({kb:.1f} KB, {len(objs)} meshes)")

        if args.studio_shot:
            render_studio_lineup(args.studio_shot, tmp_dir, assets)
            print(f"build_phase_a_glb: studio contact sheet -> {args.studio_shot}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
