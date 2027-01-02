#!/usr/bin/env python3
"""
Project Redemption — Phase B Ultra-Quality Procedural PBR `.glb` Asset Builder (Blender 4.5)

Generates 4 clean-room, multi-material Cook-Torrance PBR `.glb` assets with real
MikkTSpace tangents and embedded procedural Albedo, Tangent-Space Normal, ORM
(AO/Roughness/Metallic), and Emissive PNG textures calibrated for `redeemed_glb.rs`:
  1. `pr_bm_stall.glb`     — Nar Shaddaa Shadowy Black Market Contraband Stall (303nar)
  2. `pr_gh_clone_pod.glb` — GenoHaradan Bio-Stasis Clone Pod with suspended clone silhouette (303nar)
  3. `pr_ond_stage.glb`    — Onderon Iziz Cantina Bandstand & Illuminated Holo-Synth Stage (503ond)
  4. `pr_pir_beacon.glb`   — InterGalactic Banking Clan (IGBC) Encrypted Piracy Strongbox & Relay (502ond)

All `.glb` stems are strictly <= 16 ASCII bytes for Odyssey `Placeable.template` parity.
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
    return np.clip(
        np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1),
        0.0,
        1.0,
    ).astype(np.float32)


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


def _draw_segment(
    canvas: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    half_w: float,
) -> None:
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((xx - p0[0]) * vx + (yy - p0[1]) * vy) / l2, 0.0, 1.0)
    dx = xx - (p0[0] + t * vx)
    dy = yy - (p0[1] + t * vy)
    d = np.sqrt(dx * dx + dy * dy)
    val = np.clip((half_w - d) / (half_w * 0.35 + 1e-4), 0.0, 1.0)
    np.maximum(canvas, val, out=canvas)


# 12 authentic non-Latin Star Wars Aurebesh-inspired angular glyphs (zero Latin-gibberish shapes!)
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


def _render_galactic_word(
    H: int,
    W: int,
    glyph_indices: list[int],
    x0: float,
    x1: float,
    y0: float,
    y1: float,
    stroke: float = 0.011,
) -> np.ndarray:
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    yy = 1.0 - (yy / H)
    xx /= W
    canvas = np.zeros((H, W), dtype=np.float32)
    n = len(glyph_indices)
    for i, gi in enumerate(glyph_indices):
        segs = _GALACTIC_GLYPHS[gi % len(_GALACTIC_GLYPHS)]
        cw = (x1 - x0) / n
        bx0, bx1 = x0 + i * cw + cw * 0.10, x0 + (i + 1) * cw - cw * 0.10
        for (ax, ay), (bx, by) in segs:
            p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
            p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
            _draw_segment(canvas, xx, yy, p0, p1, stroke)
    return canvas


def create_material_library(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    yy_up = 1.0 - yy

    # 1. Forged Obsidian Gunmetal (Shadowy Black Market & GenoHaradan)
    n1 = _fbm(S, S, 101, 5)
    brush = _fbm(S, S, 113, 3)
    brush = np.mean(np.stack([np.roll(brush, k, axis=1) for k in (-6, -3, 0, 3, 6)]), axis=0)
    seam_x = (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
    seam_y = (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    h_obs = np.clip(0.5 + 0.12 * brush + 0.10 * n1 - 0.42 * seams, 0.0, 1.0)
    b_obs = np.stack([
        0.10 + 0.07 * brush + 0.05 * n1 - 0.06 * seams,
        0.10 + 0.07 * brush + 0.05 * n1 - 0.06 * seams,
        0.14 + 0.09 * brush + 0.06 * n1 - 0.07 * seams,
    ], axis=-1)
    orm_obs = np.stack([
        np.clip(0.92 - 0.45 * seams, 0.35, 1.0),
        np.clip(0.28 + 0.24 * (1.0 - brush) + 0.25 * seams, 0.16, 0.82),
        np.clip(0.84 - 0.30 * seams, 0.35, 0.96),
    ], axis=-1)
    mats["obsidian"] = build_pbr_material("pr_b_obsidian", tmp_dir, b_obs, height_to_normal(h_obs, 2.8), orm_obs)

    # 2. Weathered Brushed Durasteel (IGBC Strongbox & Structural Plating)
    lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
    rivets = np.zeros((S, S), dtype=np.float32)
    for rx in (0.06, 0.94):
        for ry in (0.06, 0.94):
            rivets = np.maximum(rivets, np.clip(1.0 - np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2) / 0.022, 0.0, 1.0))
    h_st = np.clip(0.54 + 0.14 * brush + 0.08 * n1 - 0.40 * seams + 0.26 * rivets, 0.0, 1.0)
    b_st = np.stack([
        0.28 + 0.16 * brush + 0.08 * n1 - 0.14 * seams,
        0.31 + 0.16 * brush + 0.09 * n1 - 0.14 * seams,
        0.37 + 0.18 * brush + 0.10 * n1 - 0.14 * seams,
    ], axis=-1)
    orm_st = np.stack([
        np.clip(0.96 - 0.48 * seams, 0.32, 1.0),
        np.clip(0.26 + 0.22 * (1.0 - brush) + 0.25 * seams, 0.15, 0.85),
        np.clip(0.88 - 0.32 * seams, 0.35, 0.96),
    ], axis=-1)
    mats["durasteel"] = build_pbr_material("pr_b_durasteel", tmp_dir, b_st, height_to_normal(h_st, 3.0), orm_st)

    # 3. Burnished Bullion Gold / Cantina Brass
    nb = _fbm(S, S, 137, 5)
    hb = np.clip(0.5 + 0.16 * nb + 0.14 * rivets, 0.0, 1.0)
    bb = np.stack([
        0.86 + 0.12 * nb,
        0.64 + 0.14 * nb,
        0.21 + 0.09 * nb,
    ], axis=-1)
    orm_b = np.stack([
        np.clip(0.88 + 0.12 * nb, 0.50, 1.0),
        np.clip(0.16 + 0.18 * (1.0 - nb), 0.10, 0.44),
        np.full((S, S), 0.96, dtype=np.float32),
    ], axis=-1)
    mats["gold_brass"] = build_pbr_material("pr_b_gold_brass", tmp_dir, bb, height_to_normal(hb, 2.2), orm_b)

    # 4. Rich Polished Iziz Cantina Mahogany Wood (with grain planks!)
    nw = _fbm(S, S, 151, 5)
    grain = np.sin((xx * 18.0 + nw * 4.5) * math.tau) * 0.5 + 0.5
    plank = (np.abs((xx * 6.0) % 1.0 - 0.5) > 0.485).astype(np.float32)
    hw = np.clip(0.5 + 0.14 * grain - 0.38 * plank, 0.0, 1.0)
    bw = np.stack([
        0.34 + 0.16 * grain - 0.14 * plank,
        0.13 + 0.08 * grain - 0.06 * plank,
        0.07 + 0.04 * grain - 0.03 * plank,
    ], axis=-1)
    orm_w = np.stack([
        np.clip(0.92 - 0.45 * plank, 0.35, 1.0),
        np.clip(0.24 + 0.18 * (1.0 - grain) + 0.35 * plank, 0.16, 0.78),
        np.zeros((S, S), dtype=np.float32),
    ], axis=-1)
    mats["mahogany"] = build_pbr_material("pr_b_mahogany", tmp_dir, bw, height_to_normal(hw, 2.4), orm_w)

    # 5. Grease-Stained Nar Shaddaa Oilcloth Tarp (Dark Soot-Charcoal & Faded Rust-Oxide Trim)
    nf = _fbm(S, S, 163, 4)
    grime = _fbm(S, S, 179, 3)
    grime = np.mean(np.stack([np.roll(grime, k, axis=0) for k in (-8, -4, 0, 4, 8)]), axis=0)
    weave = (np.sin(xx * math.tau * 90.0) * np.sin(yy * math.tau * 90.0)) * 0.5 + 0.5
    trim = ((np.abs(xx - 0.10) < 0.028) | (np.abs(xx - 0.90) < 0.028) | (np.abs(yy - 0.12) < 0.026)).astype(np.float32)
    bf = np.stack([
        (0.11 + 0.05 * nf) * (1 - trim) + 0.34 * trim,
        (0.09 + 0.04 * nf) * (1 - trim) + 0.11 * trim,
        (0.12 + 0.05 * nf) * (1 - trim) + 0.11 * trim,
    ], axis=-1) * (0.76 + 0.24 * grime[:, :, None])
    orm_f = np.stack([
        np.clip(0.88 + 0.12 * nf, 0.45, 1.0),
        np.clip(0.84 + 0.12 * (1 - weave), 0.72, 0.98),
        np.zeros((S, S), dtype=np.float32),
    ], axis=-1)
    mats["oilcloth"] = build_pbr_material("pr_b_oilcloth", tmp_dir, bf, height_to_normal(0.5 + 0.2 * weave + 0.1 * nf, 2.6), orm_f, double_sided=True)

    # 6. Emissive Accents: Grounded 2004 KOTOR II Moody Industrial Glows with Fresnel lens PBR
    S_em = 128
    ye, xe = np.mgrid[0:S_em, 0:S_em].astype(np.float32) / float(S_em)
    for idx_e, (key, rgb, strength) in enumerate([
        ("neon_crimson", (0.86, 0.18, 0.16), 0.70),
        ("neon_violet", (0.64, 0.18, 0.22), 0.68),
        ("neon_emerald", (0.14, 0.88, 0.48), 0.72),
        ("stage_amber", (0.94, 0.62, 0.20), 0.72),
        ("neon_cyan", (0.16, 0.74, 0.82), 0.70),
    ]):
        ne = _fbm(S_em, S_em, 601 + idx_e * 23, 4)
        rib = 0.5 + 0.5 * np.sin(ye * math.tau * 12.0)
        h_em = np.clip(0.35 + 0.40 * rib + 0.25 * ne, 0.0, 1.0)
        arr = np.clip(np.array(rgb, dtype=np.float32)[None, None, :] * (0.76 + 0.28 * h_em[:, :, None]), 0.0, 1.0)
        orm_em = np.stack([
            np.clip(0.84 + 0.16 * h_em, 0.55, 1.0),
            np.clip(0.14 + 0.22 * (1.0 - rib) + 0.10 * ne, 0.10, 0.52),
            np.clip(0.06 + 0.12 * rib, 0.04, 0.22),
        ], axis=-1)
        mats[key] = build_pbr_material(
            f"pr_b_{key}", tmp_dir, arr, normal=height_to_normal(h_em, 2.8), orm=orm_em,
            emissive=arr, emissive_strength=strength
        )

    # 7. Smuggler Caged Amber-Crimson Lantern Glass
    lat_u = (np.abs((xx * 6.0) % 1.0 - 0.5) > 0.43).astype(np.float32)
    lat_v = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.42).astype(np.float32)
    cage = np.maximum(lat_u, lat_v)
    glow_g = np.clip(1.0 - 0.34 * np.abs(yy - 0.5) * 2.0, 0.55, 1.0)
    bl = np.stack([
        0.88 * glow_g * (1 - cage) + 0.14 * cage,
        0.24 * glow_g * (1 - cage) + 0.08 * cage,
        0.18 * glow_g * (1 - cage) + 0.08 * cage,
    ], axis=-1)
    em_l = np.stack([
        0.90 * glow_g * (1 - cage),
        0.22 * glow_g * (1 - cage),
        0.16 * glow_g * (1 - cage),
    ], axis=-1)
    h_lan = np.clip(0.38 + 0.44 * cage + 0.16 * nf, 0.0, 1.0)
    orm_lan = np.stack([
        np.clip(0.88 - 0.22 * cage + 0.10 * nf, 0.45, 1.0),
        np.clip(0.18 + 0.26 * cage + 0.12 * (1.0 - nf), 0.12, 0.64),
        np.clip(0.08 + 0.72 * cage, 0.05, 0.86),
    ], axis=-1)
    mats["lantern_crimson"] = build_pbr_material(
        "pr_b_lan_crim", tmp_dir, bl, normal=height_to_normal(h_lan, 2.8), orm=orm_lan,
        emissive=em_l, emissive_strength=0.72
    )

    # 8. Black Market Illicit Contraband Signboard (Double-sided crimson/violet skull sigil + galactic script!)
    scan = 0.86 + 0.14 * np.sin(yy * math.tau * 110.0)
    bdr = ((xx < 0.03) | (xx > 0.97) | (yy < 0.06) | (yy > 0.94)).astype(np.float32)
    inner = (((np.abs(xx - 0.05) < 0.010) | (np.abs(xx - 0.95) < 0.010) | (np.abs(yy - 0.10) < 0.016) | (np.abs(yy - 0.90) < 0.016)) & (bdr < 0.5)).astype(np.float32)
    # Stylized crimson diamond/blade emblem on left side + galactic text on right
    dx_e, dy_e = np.abs(xx - 0.17), np.abs(yy_up - 0.50)
    emblem = (((dx_e * 1.4 + dy_e * 0.65) < 0.14) & ((dx_e * 1.4 + dy_e * 0.65) > 0.095)).astype(np.float32)
    eye_l = (np.sqrt((xx - 0.145) ** 2 + (yy_up - 0.54) ** 2) < 0.017).astype(np.float32)
    eye_r = (np.sqrt((xx - 0.195) ** 2 + (yy_up - 0.54) ** 2) < 0.017).astype(np.float32)
    word_bm = _render_galactic_word(S, S, [3, 7, 0, 11, 2, 8, 5], 0.30, 0.91, 0.28, 0.78, stroke=0.016)
    sub_bm = ((yy_up > 0.16) & (yy_up < 0.21) & (xx > 0.30) & (xx < 0.89) & (np.sin(xx * math.tau * 14.0) > -0.1)).astype(np.float32)
    bm_rgb = np.stack([
        0.04 + inner * 0.85 + emblem * 1.00 + (eye_l + eye_r) * 1.00 + word_bm * 1.00 + sub_bm * 0.72,
        0.03 + inner * 0.14 + emblem * 0.14 + (eye_l + eye_r) * 0.78 + word_bm * 0.16 + sub_bm * 0.18,
        0.07 + inner * 0.92 + emblem * 0.32 + (eye_l + eye_r) * 0.20 + word_bm * 0.36 + sub_bm * 1.00,
    ], axis=-1) * scan[:, :, None]
    bm_em = np.stack([
        inner * 0.80 + emblem * 1.00 + (eye_l + eye_r) * 1.00 + word_bm * 1.00 + sub_bm * 0.72,
        inner * 0.12 + emblem * 0.14 + (eye_l + eye_r) * 0.75 + word_bm * 0.15 + sub_bm * 0.16,
        inner * 0.92 + emblem * 0.30 + (eye_l + eye_r) * 0.20 + word_bm * 0.34 + sub_bm * 1.00,
    ], axis=-1) * scan[:, :, None]
    mats["sign_blackmkt"] = build_pbr_material(
        "pr_b_sign_bm", tmp_dir, np.clip(bm_rgb, 0, 1), emissive=np.clip(bm_em, 0, 1),
        emissive_strength=0.72, metallic=0.18, roughness=0.26, double_sided=True
    )

    # 9. GenoHaradan Translucent Bioluminescent Stasis Glass (Crystal-Clear Fluid + Fine Rising Micro-Bubbles!)
    bub_fine = (_fbm(S, S, 211, 5) > 0.76).astype(np.float32) * ((np.sin(xx * math.tau * 34.0) * np.sin(yy * math.tau * 34.0)) > 0.35).astype(np.float32)
    grad_ring = (np.abs((yy * 10.0) % 1.0 - 0.5) > 0.475).astype(np.float32)
    v_rib = (np.abs((xx * 8.0) % 1.0 - 0.5) > 0.482).astype(np.float32)
    alpha_st = np.clip(0.13 + 0.24 * grad_ring + 0.16 * v_rib + 0.55 * bub_fine, 0.11, 0.62)
    st_rgb = np.stack([
        0.08 + 0.42 * bub_fine + 0.14 * grad_ring,
        0.78 + 0.22 * bub_fine + 0.20 * grad_ring,
        0.54 + 0.36 * bub_fine + 0.16 * v_rib,
    ], axis=-1)
    st_rgba = np.concatenate([np.clip(st_rgb, 0, 1), alpha_st[:, :, None]], axis=-1)
    h_st_gl = np.clip(0.45 + 0.26 * grad_ring + 0.22 * v_rib + 0.22 * bub_fine + 0.08 * nf, 0.0, 1.0)
    orm_st_gl = np.stack([
        np.clip(0.90 + 0.10 * nf, 0.68, 1.0),
        np.clip(0.08 + 0.24 * np.maximum(grad_ring, v_rib) + 0.10 * nf, 0.06, 0.48),
        np.clip(0.05 + 0.28 * np.maximum(grad_ring, v_rib), 0.04, 0.38),
    ], axis=-1)
    mats["stasis_glass"] = build_pbr_material(
        "pr_b_stasis_gl", tmp_dir, st_rgba, normal=height_to_normal(h_st_gl, 2.6), orm=orm_st_gl,
        emissive=np.clip(st_rgb * (0.35 + 0.65 * bub_fine[:, :, None]), 0, 1),
        emissive_strength=0.70, alpha_mode="BLEND", double_sided=True
    )

    # 10. Suspended Shadow Clone Silhouette Skin/Bio-Tissue (Readable Sculpted Organic Form + Bio-Luminescent Ribs)
    ns = _fbm(S, S, 227, 4)
    vein = (np.abs(np.sin((xx * 9.0 + ns * 2.4) * math.tau)) < 0.09).astype(np.float32)
    b_cl = np.stack([
        0.16 + 0.08 * ns,
        0.34 + 0.14 * ns + 0.32 * vein,
        0.30 + 0.12 * ns + 0.24 * vein,
    ], axis=-1)
    em_cl = np.stack([
        0.04 + 0.06 * vein,
        0.24 + 0.62 * vein,
        0.18 + 0.44 * vein,
    ], axis=-1)
    orm_cl = np.stack([
        np.clip(0.84 + 0.16 * ns, 0.50, 1.0),
        np.clip(0.24 + 0.24 * (1.0 - ns) - 0.08 * vein, 0.14, 0.62),
        np.clip(0.04 + 0.10 * vein, 0.02, 0.18),
    ], axis=-1)
    mats["clone_body"] = build_pbr_material(
        "pr_b_clone_body", tmp_dir, b_cl, height_to_normal(0.5 + 0.24 * ns + 0.24 * vein, 2.8),
        orm=orm_cl, emissive=em_cl, emissive_strength=0.70
    )

    # 11. GenoHaradan Biometric Monitor Screen (DNA Double Helix + Emerald Vitals ECG)
    fr_m = ((xx < 0.05) | (xx > 0.95) | (yy < 0.06) | (yy > 0.94)).astype(np.float32)
    ecg_y = 0.68 + 0.10 * np.exp(-((xx - 0.38) / 0.025) ** 2) - 0.08 * np.exp(-((xx - 0.42) / 0.018) ** 2) + 0.04 * np.sin(xx * 26.0)
    ecg = (np.abs(yy_up - ecg_y) < 0.015).astype(np.float32) * ((xx > 0.08) & (xx < 0.92)).astype(np.float32)
    dna_a = (np.abs(yy_up - (0.32 + 0.11 * np.sin(xx * math.tau * 3.0))) < 0.016).astype(np.float32)
    dna_b = (np.abs(yy_up - (0.32 - 0.11 * np.sin(xx * math.tau * 3.0))) < 0.016).astype(np.float32)
    rungs = ((np.abs((xx * 18.0) % 1.0 - 0.5) < 0.10) & (np.abs(yy_up - 0.32) < 0.10)).astype(np.float32)
    bio_w = _render_galactic_word(S, S, [6, 1, 9, 4, 11], 0.10, 0.72, 0.80, 0.90, stroke=0.010)
    bio_rgb = np.stack([
        0.03 + fr_m * 0.08 + ecg * 0.28 + dna_b * 0.18 + bio_w * 0.85,
        0.10 + fr_m * 0.65 + ecg * 1.00 + (dna_a + dna_b + rungs * 0.5) * 0.95 + bio_w * 0.95,
        0.08 + fr_m * 0.45 + ecg * 0.60 + dna_a * 0.80 + bio_w * 0.40,
    ], axis=-1) * scan[:, :, None]
    h_bio = np.clip(0.45 + 0.34 * fr_m + 0.08 * scan + 0.10 * nf, 0.0, 1.0)
    orm_bio = np.stack([
        np.clip(0.90 - 0.18 * fr_m, 0.60, 1.0),
        np.clip(0.14 + 0.28 * fr_m + 0.10 * (1.0 - nf), 0.10, 0.58),
        np.clip(0.08 + 0.62 * fr_m, 0.06, 0.78),
    ], axis=-1)
    mats["bio_monitor"] = build_pbr_material(
        "pr_b_bio_mon", tmp_dir, np.clip(bio_rgb, 0, 1), normal=height_to_normal(h_bio, 2.6), orm=orm_bio,
        emissive=np.clip(bio_rgb, 0, 1), emissive_strength=0.72, double_sided=True
    )

    # 12. Cantina Ommni-Box Synth Keyboard & Audio Equalizer Display + Stage Amp Grille
    bars = np.floor(xx * 16.0)
    bar_h = 0.25 + 0.48 * (0.5 + 0.5 * np.sin(bars * 1.7 + 0.8))
    eq_lit = ((yy_up > 0.14) & (yy_up < bar_h) & (np.abs((xx * 16.0) % 1.0 - 0.5) < 0.36) & (np.abs((yy_up * 20.0) % 1.0 - 0.5) < 0.36)).astype(np.float32)
    eq_hi = eq_lit * (yy_up > 0.52).astype(np.float32)
    eq_rgb = np.stack([
        0.06 + eq_lit * 0.95 + eq_hi * 0.05,
        0.05 + eq_lit * 0.68 - eq_hi * 0.38,
        0.08 + eq_lit * 0.18 + (1.0 - eq_lit) * fr_m * 0.55,
    ], axis=-1) * scan[:, :, None]
    h_syn = np.clip(0.42 + 0.30 * fr_m + 0.20 * eq_lit + 0.08 * nf, 0.0, 1.0)
    orm_syn = np.stack([
        np.clip(0.88 - 0.16 * fr_m, 0.60, 1.0),
        np.clip(0.16 + 0.26 * fr_m + 0.14 * (1.0 - eq_lit), 0.12, 0.62),
        np.clip(0.08 + 0.58 * fr_m, 0.06, 0.72),
    ], axis=-1)
    mats["synth_panel"] = build_pbr_material(
        "pr_b_synth_pnl", tmp_dir, np.clip(eq_rgb, 0, 1), normal=height_to_normal(h_syn, 2.8), orm=orm_syn,
        emissive=np.clip(eq_rgb, 0, 1), emissive_strength=0.72, double_sided=True
    )

    # Warm vintage brass speaker mesh (smooth woven relief + varied ORM, zero flat-normal warn!)
    mesh_w = np.sin(xx * math.tau * 22.0) * np.sin(yy * math.tau * 22.0)
    mesh_h = np.clip(0.5 + 0.38 * mesh_w + 0.12 * np.sin(yy * math.tau * 6.0) + 0.10 * nb, 0.0, 1.0)
    sp_rgb = np.stack([
        0.30 + 0.54 * mesh_h,
        0.22 + 0.40 * mesh_h,
        0.10 + 0.17 * mesh_h,
    ], axis=-1)
    orm_amp = np.stack([
        np.clip(0.62 + 0.38 * mesh_h, 0.42, 1.0),
        np.clip(0.22 + 0.30 * (1.0 - mesh_h) + 0.10 * (1.0 - nb), 0.16, 0.68),
        np.clip(0.66 + 0.24 * mesh_h, 0.48, 0.94),
    ], axis=-1)
    mats["amp_grille"] = build_pbr_material(
        "pr_b_amp_gr", tmp_dir, sp_rgb, height_to_normal(mesh_h, 3.6),
        orm=orm_amp, double_sided=True
    )

    # Translucent Gold-Cyan Music Waveform Hologram
    w1 = (np.abs(yy_up - (0.50 + 0.24 * np.sin(xx * math.tau * 3.0))) < 0.025).astype(np.float32)
    w2 = (np.abs(yy_up - (0.50 + 0.16 * np.cos(xx * math.tau * 5.0))) < 0.020).astype(np.float32)
    ring_m = (np.abs(np.sqrt((xx - 0.5) ** 2 + (yy_up - 0.5) ** 2) - 0.38) < 0.020).astype(np.float32)
    al_m = np.clip(w1 * 0.92 + w2 * 0.85 + ring_m * 0.80 + 0.10, 0.0, 0.95) * scan
    mw_rgb = np.stack([
        1.00 * (w1 + ring_m) + 0.18 * w2,
        0.72 * (w1 + ring_m) + 0.92 * w2,
        0.18 * (w1 + ring_m) + 1.00 * w2,
    ], axis=-1)
    mats["holo_music"] = build_pbr_material(
        "pr_b_holo_mus", tmp_dir, np.concatenate([np.clip(mw_rgb, 0, 1), al_m[:, :, None]], axis=-1),
        emissive=np.clip(mw_rgb * al_m[:, :, None], 0, 1), emissive_strength=0.72,
        metallic=0.0, roughness=0.16, alpha_mode="BLEND", double_sided=True
    )

    # 13. IGBC Vault Seal Plaque (Double-sided Gold & Obsidian Banking Clan Insignia)
    r_ig = np.sqrt((xx - 0.5) ** 2 + (yy_up - 0.5) ** 2)
    ring_o = (np.abs(r_ig - 0.38) < 0.032).astype(np.float32)
    ring_i = (np.abs(r_ig - 0.24) < 0.022).astype(np.float32)
    spokes = (((np.abs(xx - 0.5) < 0.022) | (np.abs(yy_up - 0.5) < 0.022)) & (r_ig < 0.38) & (r_ig > 0.10)).astype(np.float32)
    ig_txt = _render_galactic_word(S, S, [4, 6, 1, 8], 0.22, 0.78, 0.04, 0.16, stroke=0.012)
    gold_m = np.clip(ring_o + ring_i + spokes + ig_txt, 0.0, 1.0)
    ig_rgb = np.stack([
        0.09 + 0.85 * gold_m,
        0.10 + 0.64 * gold_m,
        0.13 + 0.18 * gold_m,
    ], axis=-1)
    ig_em = np.stack([0.85 * gold_m, 0.58 * gold_m, 0.14 * gold_m], axis=-1) * 0.55
    h_ig = np.clip(0.42 + 0.44 * gold_m + 0.12 * nb, 0.0, 1.0)
    orm_ig = np.stack([
        np.clip(0.76 + 0.24 * gold_m, 0.48, 1.0),
        np.clip(0.18 + 0.28 * (1.0 - gold_m) + 0.12 * (1.0 - nb), 0.12, 0.62),
        np.clip(0.58 + 0.36 * gold_m, 0.42, 0.96),
    ], axis=-1)
    mats["igbc_seal"] = build_pbr_material(
        "pr_b_igbc_seal", tmp_dir, np.clip(ig_rgb, 0, 1), normal=height_to_normal(h_ig, 3.2), orm=orm_ig,
        emissive=ig_em, emissive_strength=0.70, double_sided=True
    )

    # 14. IGBC Holographic Hyperspace-Lane Piracy Intercept Chart (Gold + Crimson Threat Vectors!)
    r_h = np.sqrt((xx - 0.5) ** 2 + (yy_up - 0.5) ** 2)
    c1 = (np.abs(r_h - 0.42) < 0.016).astype(np.float32)
    c2 = (np.abs(r_h - 0.25) < 0.012).astype(np.float32)
    lanes = np.zeros((S, S), dtype=np.float32)
    nodes = [(0.20, 0.28), (0.48, 0.68), (0.78, 0.56), (0.64, 0.24), (0.30, 0.74)]
    for p0, p1 in zip(nodes, nodes[1:] + [nodes[0]]):
        _draw_segment(lanes, xx, yy_up, p0, p1, 0.012)
    star_n = np.zeros((S, S), dtype=np.float32)
    for nx, ny in nodes:
        star_n = np.maximum(star_n, (np.sqrt((xx - nx) ** 2 + (yy_up - ny) ** 2) < 0.036).astype(np.float32))
    al_p = np.clip(0.14 * (r_h < 0.44).astype(np.float32) + 0.85 * (c1 + c2) + 0.95 * lanes + star_n, 0.0, 0.96) * scan
    p_rgb = np.stack([
        1.00 * (c1 + lanes + star_n) + 0.92 * c2,
        0.66 * (c1 + c2) + 0.18 * lanes + 0.85 * star_n,
        0.16 * (c1 + c2) + 0.24 * lanes + 0.20 * star_n,
    ], axis=-1)
    mats["holo_piracy"] = build_pbr_material(
        "pr_b_holo_pir", tmp_dir, np.concatenate([np.clip(p_rgb, 0, 1), al_p[:, :, None]], axis=-1),
        emissive=np.clip(p_rgb * al_p[:, :, None], 0, 1), emissive_strength=0.72,
        metallic=0.0, roughness=0.16, alpha_mode="BLEND", double_sided=True
    )

    return mats


# ---------------------------------------------------------------------------
# Clean Triangulated BMesh Primitives (Zero Tangent Warnings!)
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
    bevel: float = 0.022,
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
    segs: int = 18,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    cyl_uv: bool = False,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r1, radius2=r2, depth=depth)
    if cyl_uv:
        uv_layer = sub.loops.layers.uv.verify()
        for f in sub.faces:
            for lp in f.loops:
                co = lp.vert.co
                u = 0.5 + math.atan2(co.y, co.x) / math.tau
                v = (co.z / max(depth, 1e-4)) + 0.5
                lp[uv_layer].uv = (u, v)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    if not cyl_uv:
        auto_box_uv(sub)
    _merge_sub(bm, sub)


def add_tube_between(
    bm: bmesh.types.BMesh,
    p0: tuple[float, float, float],
    p1: tuple[float, float, float],
    radius: float,
    segs: int = 10,
) -> None:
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
            for loop, uv in zip(
                f.loops,
                [
                    (i / major_segs, j / minor_segs),
                    ((i + 1) / major_segs, j / minor_segs),
                    ((i + 1) / major_segs, (j + 1) / minor_segs),
                    (i / major_segs, (j + 1) / minor_segs),
                ],
            ):
                loop[uv_layer].uv = uv
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    _merge_sub(bm, sub)


def add_uv_sphere(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    radius: float,
    scale_xyz: tuple[float, float, float] = (1.0, 1.0, 1.0),
    u_segs: int = 20,
    v_segs: int = 14,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_uvsphere(sub, u_segments=u_segs, v_segments=v_segs, radius=radius)
    uv_layer = sub.loops.layers.uv.verify()
    for face in sub.faces:
        for loop in face.loops:
            p = loop.vert.co.normalized()
            loop[uv_layer].uv = (
                0.5 + math.atan2(p.y, p.x) / math.tau,
                0.5 + math.asin(max(-1.0, min(1.0, p.z))) / math.pi,
            )
    bmesh.ops.scale(sub, vec=Vector(scale_xyz), verts=sub.verts)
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


def add_caged_lantern(
    bm_metal: bmesh.types.BMesh,
    bm_glow: bmesh.types.BMesh,
    top_pos: tuple[float, float, float],
    chain_len: float = 0.24,
) -> None:
    x, y, z = top_pos
    add_cylinder(bm_metal, (x, y, z - chain_len * 0.5), 0.014, 0.014, chain_len, segs=8)
    lz = z - chain_len
    add_cylinder(bm_metal, (x, y, lz - 0.032), 0.14, 0.04, 0.068, segs=12)
    add_cylinder(bm_glow, (x, y, lz - 0.175), 0.105, 0.128, 0.24, segs=12, cyl_uv=True)
    add_cylinder(bm_metal, (x, y, lz - 0.315), 0.045, 0.112, 0.064, segs=12)


# ---------------------------------------------------------------------------
# Asset 1: `pr_bm_stall.glb` — Shadowy Black Market Contraband Stall (303nar)
# ---------------------------------------------------------------------------

def build_black_market_stall(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_obs, bm_steel, bm_gold = bmesh.new(), bmesh.new(), bmesh.new()
    bm_cloth, bm_sign, bm_lan = bmesh.new(), bmesh.new(), bmesh.new()
    bm_crim, bm_viol, bm_emer = bmesh.new(), bmesh.new(), bmesh.new()

    W, D = 3.6, 2.3
    hw, hd = W * 0.5, D * 0.5

    # Heavy armored deck + corner I-beam posts + angled blast-shutter roof
    add_beveled_box(bm_obs, (0, 0, 0.06), (W + 0.18, D + 0.18, 0.12), bevel=0.025)
    for sx in (-hw + 0.14, hw - 0.14):
        add_beveled_box(bm_obs, (sx, -hd + 0.14, 1.50), (0.16, 0.16, 2.88), bevel=0.02)
        add_beveled_box(bm_obs, (sx, hd - 0.14, 1.36), (0.15, 0.15, 2.60), bevel=0.02)
        add_beveled_box(bm_gold, (sx, hd - 0.14, 0.24), (0.21, 0.21, 0.30), bevel=0.015)
        add_beveled_box(bm_crim, (sx, hd - 0.04, 1.52), (0.040, 0.030, 1.32), bevel=0.006)
        add_beveled_box(bm_obs, (sx, 0.0, 2.80), (0.12, D + 0.36, 0.12), bevel=0.015, rot_xyz=(-0.12, 0, 0))
    add_beveled_box(bm_obs, (0, -hd + 0.14, 2.92), (W, 0.14, 0.14), bevel=0.02)
    add_beveled_box(bm_obs, (0, hd - 0.14, 2.64), (W, 0.14, 0.14), bevel=0.02)

    # Armored serrated roof louver panels + dark oilcloth side drapes
    for iy in range(6):
        y = -hd + 0.20 + iy * ((D + 0.10) / 5.5)
        z = 2.96 - iy * 0.058
        add_beveled_box(bm_steel, (0, y, z), (W + 0.16, 0.40, 0.055), bevel=0.01, rot_xyz=(-0.22, 0, 0))
    for sx in (-hw + 0.18, hw - 0.18):
        add_quad_panel(bm_cloth, (sx, -0.10, 1.48), D - 0.42, 2.28, rot_xyz=(0, 0, math.pi * 0.5))

    # Front security counter with PROUD glowing crimson/violet security cage bay!
    add_beveled_box(bm_steel, (0, hd - 0.44, 0.52), (W - 0.36, 0.74, 0.92), bevel=0.03)
    add_beveled_box(bm_obs, (0, hd - 0.44, 1.00), (W - 0.24, 0.86, 0.09), bevel=0.02)
    add_beveled_box(bm_obs, (0, hd - 0.04, 0.48), (W - 0.66, 0.09, 0.50), bevel=0.015)
    add_beveled_box(bm_viol, (0, hd - 0.005, 0.48), (W - 0.84, 0.035, 0.34), bevel=0.004)
    for bx in (-1.05, -0.70, -0.35, 0.0, 0.35, 0.70, 1.05):
        add_beveled_box(bm_obs, (bx, hd + 0.022, 0.48), (0.044, 0.040, 0.46), bevel=0.006, rot_xyz=(0, 0.24, 0))
    add_beveled_box(bm_gold, (0, hd - 0.01, 0.80), (W - 0.44, 0.055, 0.055), bevel=0.01)

    # Rear armored security cage & weapon-display shelves
    add_beveled_box(bm_obs, (0, -hd + 0.26, 1.30), (W - 0.36, 0.10, 2.34), bevel=0.02)
    for sz in (0.76, 1.42, 2.04):
        add_beveled_box(bm_steel, (0, -hd + 0.46, sz), (W - 0.48, 0.38, 0.06), bevel=0.012)
    for gx in (-1.20, -0.60, 0.0, 0.60, 1.20):
        add_cylinder(bm_steel, (gx, -hd + 0.34, 1.65), 0.015, 0.015, 1.90, segs=8)

    # Overhead double-sided illicit Black Market signboard!
    add_beveled_box(bm_obs, (0, hd + 0.08, 3.00), (2.96, 0.18, 0.62), bevel=0.025)
    add_beveled_box(bm_crim, (0, hd + 0.08, 3.33), (3.00, 0.20, 0.045), bevel=0.008)
    add_quad_panel(bm_sign, (0, hd + 0.18, 3.00), 2.78, 0.50, rot_xyz=(0, 0, math.pi))
    add_quad_panel(bm_sign, (0, hd - 0.02, 3.00), 2.78, 0.50, rot_xyz=(0, 0, 0))

    # 3 Eerie Crimson-Violet Caged Smuggler Lanterns
    for lx in (-1.28, 0.0, 1.28):
        add_caged_lantern(bm_obs, bm_lan, (lx, hd + 0.24, 2.62), chain_len=0.22)

    # 3D Illicit Contraband Merchandise:
    # 1) Counter left: Bio-toxin & poison ampoules in brass racks
    for i, px in enumerate((-1.26, -1.04, -0.82)):
        add_cylinder(bm_gold, (px, hd - 0.46, 1.07), 0.065, 0.065, 0.04, segs=12)
        add_cylinder(bm_emer if i % 2 == 0 else bm_viol, (px, hd - 0.46, 1.20), 0.048, 0.048, 0.22, segs=12)
        add_cylinder(bm_obs, (px, hd - 0.46, 1.33), 0.056, 0.036, 0.05, segs=12)
    # 2) Counter center: Stealth Field Generator Belt + forged-ID holo-cylinders
    add_beveled_box(bm_obs, (0.0, hd - 0.46, 1.09), (0.58, 0.34, 0.09), bevel=0.015)
    add_torus_ring(bm_steel, (0.0, hd - 0.46, 1.18), 0.16, 0.032, major_segs=20, minor_segs=8)
    add_beveled_box(bm_viol, (0.0, hd - 0.30, 1.19), (0.14, 0.045, 0.065), bevel=0.008)
    # 3) Counter right: GenoHaradan Disruptor Pistol & Assassin Vibrodagger
    add_beveled_box(bm_obs, (0.98, hd - 0.46, 1.14), (0.48, 0.065, 0.11), bevel=0.012)
    add_cylinder(bm_steel, (1.30, hd - 0.46, 1.16), 0.024, 0.020, 0.36, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
    add_beveled_box(bm_crim, (1.04, hd - 0.42, 1.15), (0.14, 0.016, 0.028), bevel=0.003)
    # 4) Rear shelf: Twin Hero Disruptor Rifles with gold scopes & crimson energy rails!
    for rx in (-0.76, 0.76):
        add_beveled_box(bm_obs, (rx, -hd + 0.46, 1.72), (0.98, 0.08, 0.14), bevel=0.014)
        add_cylinder(bm_steel, (rx + 0.56, -hd + 0.46, 1.74), 0.030, 0.026, 0.54, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
        add_cylinder(bm_gold, (rx + 0.05, -hd + 0.46, 1.84), 0.028, 0.028, 0.36, segs=10, rot_xyz=(0, math.pi * 0.5, 0))
        add_beveled_box(bm_crim, (rx + 0.12, -hd + 0.52, 1.73), (0.58, 0.022, 0.032), bevel=0.004)
        add_beveled_box(bm_obs, (rx, -hd + 0.46, 0.94), (0.66, 0.34, 0.34), bevel=0.02)
        add_beveled_box(bm_emer, (rx, -hd + 0.64, 0.96), (0.24, 0.022, 0.048), bevel=0.004)
    for cx in (-1.10, -0.38, 0.38, 1.10):
        add_cylinder(bm_steel, (cx, -hd + 0.46, 2.22), 0.10, 0.10, 0.30, segs=12)
        add_cylinder(bm_viol if cx < 0 else bm_emer, (cx, -hd + 0.46, 2.22), 0.108, 0.108, 0.07, segs=12)

    return [o for o in [
        make_mesh_obj("bm_stall_obs", bm_obs, mats["obsidian"]),
        make_mesh_obj("bm_stall_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("bm_stall_gold", bm_gold, mats["gold_brass"], smooth=True),
        make_mesh_obj("bm_stall_cloth", bm_cloth, mats["oilcloth"]),
        make_mesh_obj("bm_stall_sign", bm_sign, mats["sign_blackmkt"]),
        make_mesh_obj("bm_stall_lan", bm_lan, mats["lantern_crimson"], smooth=True),
        make_mesh_obj("bm_stall_crim", bm_crim, mats["neon_crimson"]),
        make_mesh_obj("bm_stall_viol", bm_viol, mats["neon_violet"], smooth=True),
        make_mesh_obj("bm_stall_emer", bm_emer, mats["neon_emerald"], smooth=True),
    ] if o is not None]


# ---------------------------------------------------------------------------
# Asset 2: `pr_gh_clone_pod.glb` — GenoHaradan Bio-Stasis Clone Pod (303nar)
# ---------------------------------------------------------------------------

def build_clone_pod(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_obs, bm_steel, bm_gold = bmesh.new(), bmesh.new(), bmesh.new()
    bm_glass, bm_clone, bm_emer = bmesh.new(), bmesh.new(), bmesh.new()
    bm_mon, bm_crim = bmesh.new(), bmesh.new()

    # Stepped octagonal bio-containment base + glowing emerald collar + 4 floor stabilizer clamps
    add_cylinder(bm_obs, (0, 0, 0.10), 0.96, 0.88, 0.20, segs=8)
    add_cylinder(bm_steel, (0, 0, 0.28), 0.80, 0.72, 0.18, segs=8)
    add_cylinder(bm_gold, (0, 0, 0.40), 0.68, 0.64, 0.08, segs=16)
    add_torus_ring(bm_emer, (0, 0, 0.45), 0.63, 0.022, major_segs=32, minor_segs=8)
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        add_beveled_box(bm_obs, (math.cos(ang) * 0.82, math.sin(ang) * 0.82, 0.20), (0.34, 0.16, 0.28), bevel=0.02, rot_xyz=(0, 0, ang))
        # Curved structural exoskeleton ribs framing the glass stasis tube!
        rx, ry = math.cos(ang) * 0.68, math.sin(ang) * 0.68
        add_beveled_box(bm_obs, (rx, ry, 1.56), (0.11, 0.11, 2.24), bevel=0.015, rot_xyz=(0, 0, ang))
        add_beveled_box(bm_gold, (rx * 1.03, ry * 1.03, 1.56), (0.04, 0.13, 0.48), bevel=0.008, rot_xyz=(0, 0, ang))
        add_beveled_box(bm_emer, (rx * 0.92, ry * 0.92, 1.56), (0.032, 0.032, 1.80), bevel=0.005, rot_xyz=(0, 0, ang))

    # Central glowing bio-emitter floor disk + translucent emerald stasis cylinder (BLEND)
    add_cylinder(bm_emer, (0, 0, 0.46), 0.52, 0.52, 0.04, segs=24)
    add_cylinder(bm_glass, (0, 0, 1.56), 0.58, 0.58, 2.16, segs=28, cyl_uv=True)

    # Suspended Shadowy Humanoid Clone Silhouette inside stasis fluid!
    # Head + neck + torso + pelvis + arms + legs (subtle zero-G suspension posture!)
    add_uv_sphere(bm_clone, (0.0, 0.02, 2.18), 0.125, scale_xyz=(0.88, 1.0, 1.16))
    add_cylinder(bm_clone, (0.0, 0.0, 2.02), 0.055, 0.062, 0.12, segs=12)
    add_cylinder(bm_clone, (0.0, 0.0, 1.72), 0.16, 0.21, 0.48, segs=14)
    add_cylinder(bm_clone, (0.0, 0.0, 1.40), 0.15, 0.16, 0.20, segs=14)
    for sx in (-1.0, 1.0):
        # Shoulders + slightly drifting arms
        add_uv_sphere(bm_clone, (sx * 0.22, 0.0, 1.90), 0.075)
        add_tube_between(bm_clone, (sx * 0.23, 0.0, 1.88), (sx * 0.29, 0.06, 1.56), 0.052, segs=10)
        add_tube_between(bm_clone, (sx * 0.29, 0.06, 1.56), (sx * 0.24, 0.15, 1.28), 0.042, segs=10)
        # Slightly bent zero-G suspended legs
        add_tube_between(bm_clone, (sx * 0.10, 0.0, 1.34), (sx * 0.12, 0.08, 0.96), 0.068, segs=10)
        add_tube_between(bm_clone, (sx * 0.12, 0.08, 0.96), (sx * 0.10, -0.02, 0.60), 0.048, segs=10)
    # Bioluminescent neural-feed spine nodes & crown umbilical tubes attached to clone!
    for nz in (1.50, 1.66, 1.82, 1.96):
        add_uv_sphere(bm_emer, (0.0, -0.15, nz), 0.028, u_segs=10, v_segs=8)
    add_tube_between(bm_obs, (0.0, 0.0, 2.30), (0.0, 0.0, 2.66), 0.036, segs=10)
    add_tube_between(bm_emer, (0.08, -0.04, 2.26), (0.14, -0.06, 2.64), 0.016, segs=8)
    add_tube_between(bm_emer, (-0.08, -0.04, 2.26), (-0.14, -0.06, 2.64), 0.016, segs=8)

    # Heavy Armored Pressure Crown Dome + Rear Bio-Coolant Tanks & Feed Conduits
    add_torus_ring(bm_emer, (0, 0, 2.64), 0.62, 0.020, major_segs=32, minor_segs=8)
    add_cylinder(bm_gold, (0, 0, 2.70), 0.66, 0.70, 0.10, segs=16)
    add_cylinder(bm_steel, (0, 0, 2.86), 0.74, 0.62, 0.22, segs=8)
    add_cylinder(bm_obs, (0, 0, 3.06), 0.58, 0.34, 0.22, segs=8)
    add_cylinder(bm_crim, (0, 0, 3.20), 0.12, 0.08, 0.08, segs=12)

    for sx in (-0.42, 0.42):
        # Twin rear pressurized coolant tanks
        add_cylinder(bm_steel, (sx, -0.78, 1.48), 0.15, 0.15, 1.38, segs=14)
        add_cylinder(bm_gold, (sx, -0.78, 2.20), 0.14, 0.09, 0.12, segs=14)
        add_cylinder(bm_emer, (sx, -0.78, 1.48), 0.158, 0.158, 0.12, segs=14)
        add_tube_between(bm_obs, (sx, -0.78, 2.26), (sx * 0.75, -0.58, 2.80), 0.040, segs=10)
        add_tube_between(bm_obs, (sx, -0.78, 0.78), (sx * 0.75, -0.58, 0.34), 0.040, segs=10)

    # Twin Front Angled Biometric Diagnostic Monitors (Cleanly Proud of Bezel!)
    for sx in (-0.44, 0.44):
        yaw = -0.34 if sx > 0 else 0.34
        add_beveled_box(bm_obs, (sx, 0.78, 0.64), (0.09, 0.09, 0.58), bevel=0.012)
        add_beveled_box(bm_steel, (sx, 0.84, 0.96), (0.50, 0.07, 0.36), bevel=0.014, rot_xyz=(-0.36, 0, yaw))
        # Offset strictly along the screen's +normal so ECG & DNA readout never clip the frame!
        nx = -math.sin(yaw) * math.cos(0.36) * 0.048
        ny = math.cos(yaw) * math.cos(0.36) * 0.048
        nz = math.sin(0.36) * 0.048
        add_quad_panel(bm_mon, (sx + nx, 0.84 + ny, 0.96 + nz), 0.44, 0.30, rot_xyz=(-0.36, 0, math.pi + yaw))

    return [o for o in [
        make_mesh_obj("pod_obs", bm_obs, mats["obsidian"]),
        make_mesh_obj("pod_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("pod_gold", bm_gold, mats["gold_brass"], smooth=True),
        make_mesh_obj("pod_clone", bm_clone, mats["clone_body"], smooth=True),
        make_mesh_obj("pod_emer", bm_emer, mats["neon_emerald"], smooth=True),
        make_mesh_obj("pod_crim", bm_crim, mats["neon_crimson"], smooth=True),
        make_mesh_obj("pod_mon", bm_mon, mats["bio_monitor"]),
        make_mesh_obj("pod_glass", bm_glass, mats["stasis_glass"], smooth=True),
    ] if o is not None]


# ---------------------------------------------------------------------------
# Asset 3: `pr_ond_stage.glb` — Onderon Iziz Cantina Holo-Synth Stage (503ond)
# ---------------------------------------------------------------------------

def build_cantina_stage(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_wood, bm_obs, bm_gold = bmesh.new(), bmesh.new(), bmesh.new()
    bm_amp, bm_synth, bm_amber = bmesh.new(), bmesh.new(), bmesh.new()
    bm_cyan, bm_emer, bm_viol, bm_holo = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Two-tier curved mahogany cantina riser with brass trim & glowing amber cove halo
    add_cylinder(bm_obs, (0, 0, 0.07), 1.98, 1.92, 0.14, segs=12)
    add_cylinder(bm_wood, (0, 0, 0.18), 1.84, 1.82, 0.10, segs=12)
    add_torus_ring(bm_amber, (0, 0, 0.15), 1.88, 0.020, major_segs=36, minor_segs=8)
    add_cylinder(bm_wood, (0, -0.18, 0.28), 1.38, 1.34, 0.12, segs=12)
    add_torus_ring(bm_gold, (0, -0.18, 0.34), 1.35, 0.018, major_segs=32, minor_segs=8)

    # Centerpiece Ommni-Box / Kloo-Synth Holographic Music Console (Cleanly Proud Glowing EQ Deck!)
    add_cylinder(bm_obs, (0, 0.24, 0.66), 0.30, 0.22, 0.84, segs=10)
    add_beveled_box(bm_wood, (0, 0.26, 1.12), (1.18, 0.56, 0.14), bevel=0.025, rot_xyz=(-0.48, 0, 0))
    add_beveled_box(bm_gold, (0, 0.26, 1.07), (1.22, 0.60, 0.055), bevel=0.012, rot_xyz=(-0.48, 0, 0))
    # Tilted normal of top face (rot_x = -0.48) is (0, +sin(0.48), +cos(0.48))
    add_quad_panel(bm_synth, (0, 0.26 + 0.045, 1.12 + 0.082), 1.04, 0.40, rot_xyz=(-math.pi * 0.5 - 0.48, 0, math.pi))
    # Glowing synth keys proud along front console lip + curved brass resonator horns
    for ki in range(7):
        kx = -0.42 + ki * 0.14
        add_beveled_box(bm_cyan if ki % 2 == 0 else bm_amber, (kx, 0.49, 1.05), (0.098, 0.065, 0.036), bevel=0.005, rot_xyz=(-0.48, 0, 0))
    for sx in (-0.66, 0.66):
        add_tube_between(bm_gold, (sx * 0.85, 0.16, 1.16), (sx * 1.06, 0.08, 1.56), 0.034, segs=10)
        add_cylinder(bm_gold, (sx * 1.10, 0.16, 1.62), 0.04, 0.16, 0.22, segs=14, rot_xyz=(-0.55, 0, 0.22 if sx < 0 else -0.22))

    # Floating Gold-Cyan Holographic Music Waveform Emitter above Console
    add_torus_ring(bm_amber, (0, 0.18, 1.68), 0.42, 0.012, rot_xyz=(0.24, 0.18, 0))
    add_torus_ring(bm_cyan, (0, 0.18, 1.68), 0.32, 0.010, rot_xyz=(-0.32, 0.28, 0))
    add_quad_panel(bm_holo, (0, 0.18, 1.68), 0.92, 0.52, rot_xyz=(0, 0, math.pi))

    # Twin Flanking Theatrical Cantina Acoustic Speaker / Spotlight Towers + Brass Woofer Rings!
    for sx in (-1.38, 1.38):
        add_beveled_box(bm_obs, (sx, -0.32, 0.92), (0.64, 0.52, 1.36), bevel=0.03)
        add_beveled_box(bm_gold, (sx, -0.32, 1.62), (0.68, 0.56, 0.06), bevel=0.012)
        add_quad_panel(bm_amp, (sx, -0.045, 0.92), 0.52, 1.18, rot_xyz=(0, 0, math.pi))
        # Twin golden speaker woofer trim rings + glowing amber tube indicator!
        add_torus_ring(bm_gold, (sx, -0.035, 0.66), 0.18, 0.016, major_segs=24, minor_segs=8, rot_xyz=(math.pi * 0.5, 0, 0))
        add_torus_ring(bm_gold, (sx, -0.035, 1.18), 0.14, 0.014, major_segs=24, minor_segs=8, rot_xyz=(math.pi * 0.5, 0, 0))
        add_beveled_box(bm_amber, (sx, -0.030, 1.54), (0.48, 0.035, 0.048), bevel=0.005)
        # Vertical brass lighting mast rising to overhead spotlight truss
        add_cylinder(bm_gold, (sx, -0.46, 2.26), 0.048, 0.042, 1.32, segs=12)
    add_cylinder(bm_obs, (0.0, -0.46, 2.90), 0.048, 0.048, 3.04, segs=12, rot_xyz=(0, math.pi * 0.5, 0))
    for lx in (-0.95, 0.0, 0.95):
        add_cylinder(bm_obs, (lx, -0.36, 2.80), 0.11, 0.06, 0.24, segs=12, rot_xyz=(0.62, 0, 0))
        add_cylinder(bm_amber if lx != 0.0 else bm_cyan, (lx, -0.26, 2.72), 0.088, 0.088, 0.03, segs=12, rot_xyz=(0.62, 0, 0))

    # Storytelling Clutter on Stage: Scattered Juma Juice Bottles, Tipped Glass, Spice Vials & Tip Jar!
    for bx, by in [(-0.78, 0.72), (-0.64, 0.84), (0.86, 0.62)]:
        add_cylinder(bm_emer, (bx, by, 0.34), 0.046, 0.044, 0.20, segs=10)
        add_cylinder(bm_emer, (bx, by, 0.48), 0.022, 0.018, 0.10, segs=10)
    # Tipped-over Juma bottle on riser edge
    add_cylinder(bm_emer, (-0.44, 0.92, 0.28), 0.042, 0.042, 0.22, segs=10, rot_xyz=(0, math.pi * 0.5, 0.55))
    # Glowing violet spice vials + tarnished brass tip jar
    for vx, vy in [(0.62, 0.84), (0.74, 0.92)]:
        add_cylinder(bm_viol, (vx, vy, 0.31), 0.028, 0.028, 0.14, segs=10)
    add_cylinder(bm_gold, (0.28, 0.98, 0.33), 0.095, 0.11, 0.18, segs=14)
    add_cylinder(bm_amber, (0.28, 0.98, 0.42), 0.082, 0.082, 0.025, segs=14)

    return [o for o in [
        make_mesh_obj("stage_wood", bm_wood, mats["mahogany"]),
        make_mesh_obj("stage_obs", bm_obs, mats["obsidian"]),
        make_mesh_obj("stage_gold", bm_gold, mats["gold_brass"], smooth=True),
        make_mesh_obj("stage_amp", bm_amp, mats["amp_grille"]),
        make_mesh_obj("stage_synth", bm_synth, mats["synth_panel"]),
        make_mesh_obj("stage_amber", bm_amber, mats["stage_amber"], smooth=True),
        make_mesh_obj("stage_cyan", bm_cyan, mats["neon_cyan"], smooth=True),
        make_mesh_obj("stage_emer", bm_emer, mats["neon_emerald"], smooth=True),
        make_mesh_obj("stage_viol", bm_viol, mats["neon_violet"], smooth=True),
        make_mesh_obj("stage_holo", bm_holo, mats["holo_music"]),
    ] if o is not None]


# ---------------------------------------------------------------------------
# Asset 4: `pr_pir_beacon.glb` — IGBC Encrypted Piracy Strongbox & Relay (502ond)
# ---------------------------------------------------------------------------

def build_piracy_beacon(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_steel, bm_obs, bm_gold = bmesh.new(), bmesh.new(), bmesh.new()
    bm_seal, bm_crim, bm_holo = bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy IGBC Armored Bullion Strongbox + Corner Bumpers + Gold Vault Straps
    add_beveled_box(bm_obs, (0, 0, 0.07), (1.56, 1.12, 0.14), bevel=0.025)
    add_beveled_box(bm_steel, (0, 0, 0.56), (1.42, 0.98, 0.86), bevel=0.04)
    add_beveled_box(bm_obs, (0, 0, 1.02), (1.48, 1.04, 0.10), bevel=0.025)
    for gx in (-0.48, 0.48):
        add_beveled_box(bm_gold, (gx, 0, 0.58), (0.14, 1.04, 0.96), bevel=0.015)
    # Front & Back Double-Sided Gold IGBC Vault Seal Plaques + Encrypted Cipher Pad
    add_quad_panel(bm_seal, (0, 0.51, 0.60), 0.58, 0.58, rot_xyz=(0, 0, math.pi))
    add_quad_panel(bm_seal, (0, -0.51, 0.60), 0.58, 0.58, rot_xyz=(0, 0, 0))
    add_beveled_box(bm_obs, (0.48, 0.53, 0.62), (0.24, 0.06, 0.30), bevel=0.012)
    add_beveled_box(bm_crim, (0.48, 0.57, 0.68), (0.14, 0.02, 0.055), bevel=0.004)
    add_beveled_box(bm_gold, (0.48, 0.57, 0.56), (0.14, 0.02, 0.085), bevel=0.004)

    # Telescopic Hyperspace Transponder Mast & Gold-Rimmed Dish on Left Side
    add_cylinder(bm_obs, (-0.44, -0.18, 1.56), 0.075, 0.055, 1.02, segs=12)
    add_cylinder(bm_gold, (-0.44, -0.18, 1.24), 0.12, 0.10, 0.14, segs=12)
    add_cylinder(bm_gold, (-0.44, -0.18, 1.98), 0.10, 0.10, 0.10, segs=12)
    # Angled parabolic relay dish
    add_cylinder(bm_steel, (-0.44, -0.02, 2.22), 0.08, 0.42, 0.20, segs=20, rot_xyz=(-0.72, 0, 0))
    add_torus_ring(bm_gold, (-0.44, 0.05, 2.30), 0.42, 0.022, major_segs=28, minor_segs=8, rot_xyz=(-0.72, 0, 0))
    add_cylinder(bm_crim, (-0.44, 0.12, 2.38), 0.042, 0.024, 0.24, segs=12, rot_xyz=(-0.72, 0, 0))
    # Secondary whip antenna + conduit hose
    add_cylinder(bm_gold, (-0.64, -0.34, 1.72), 0.020, 0.010, 1.32, segs=10)
    add_uv_sphere(bm_crim, (-0.64, -0.34, 2.40), 0.036, u_segs=10, v_segs=8)
    add_tube_between(bm_obs, (-0.36, -0.18, 1.44), (0.20, 0.04, 1.12), 0.032, segs=10)

    # Right-Center Holographic Hyperspace-Lane Intercept Chart Emitter!
    add_cylinder(bm_obs, (0.24, 0.06, 1.14), 0.28, 0.24, 0.14, segs=14)
    add_cylinder(bm_gold, (0.24, 0.06, 1.23), 0.22, 0.18, 0.06, segs=16)
    add_cylinder(bm_crim, (0.24, 0.06, 1.27), 0.15, 0.14, 0.025, segs=16)
    add_torus_ring(bm_gold, (0.24, 0.06, 1.76), 0.46, 0.014, rot_xyz=(0.35, -0.25, 0))
    add_torus_ring(bm_crim, (0.24, 0.06, 1.76), 0.36, 0.011, rot_xyz=(-0.28, 0.42, 0))
    add_quad_panel(bm_holo, (0.24, 0.06, 1.76), 0.94, 0.94, rot_xyz=(0, 0, 0.0))
    add_quad_panel(bm_holo, (0.24, 0.06, 1.76), 0.94, 0.94, rot_xyz=(0, 0, math.pi * 0.5))

    return [o for o in [
        make_mesh_obj("pir_steel", bm_steel, mats["durasteel"]),
        make_mesh_obj("pir_obs", bm_obs, mats["obsidian"]),
        make_mesh_obj("pir_gold", bm_gold, mats["gold_brass"], smooth=True),
        make_mesh_obj("pir_seal", bm_seal, mats["igbc_seal"]),
        make_mesh_obj("pir_crim", bm_crim, mats["neon_crimson"], smooth=True),
        make_mesh_obj("pir_holo", bm_holo, mats["holo_piracy"]),
    ] if o is not None]


# ---------------------------------------------------------------------------
# Export & Studio Contact Sheet Renderer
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
        bg.inputs[0].default_value = (0.032, 0.036, 0.058, 1.0)
        bg.inputs[1].default_value = 0.85

    bm_floor = bmesh.new()
    add_beveled_box(bm_floor, (0.0, 0, -0.05), (28.0, 16.0, 0.10), bevel=0.0)
    make_mesh_obj("studio_floor", bm_floor, mats["obsidian"])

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
        lo.rotation_euler = (Vector((0.0, 0.0, 1.6)) - lo.location).to_track_quat("-Z", "Y").to_euler()

    add_light("KeyAmber", (-7.0, 12.0, 9.5), 3000.0, (1.0, 0.90, 0.78), 7.5)
    add_light("RimCyan", (9.0, -9.0, 8.0), 2200.0, (0.45, 0.88, 1.0), 7.5)
    add_light("FillFront", (0.0, 14.0, 5.2), 1400.0, (0.86, 0.88, 1.0), 10.0)

    cam_data = bpy.data.cameras.new("StudioCam")
    cam_data.lens = 36.0
    cam_obj = bpy.data.objects.new("StudioCam", cam_data)
    scene.collection.objects.link(cam_obj)
    cam_obj.location = Vector((0.1, 16.8, 4.3))
    cam_obj.rotation_euler = (Vector((0.1, 0.0, 1.65)) - cam_obj.location).to_track_quat("-Z", "Y").to_euler()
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
        ("pr_bm_stall", -5.2, build_black_market_stall),
        ("pr_gh_clone_pod", -1.4, build_clone_pod),
        ("pr_ond_stage", 2.1, build_cantina_stage),
        ("pr_pir_beacon", 5.8, build_piracy_beacon),
    ]

    for stem, _, _ in assets:
        assert len(stem) <= 16, f"Odyssey template stem exceeds 16 bytes: {stem!r}"

    with tempfile.TemporaryDirectory(prefix="pr_phase_b_tex_") as td:
        tmp_dir = Path(td)
        for stem, _, fn in assets:
            clear_scene()
            mats = create_material_library(tmp_dir)
            objs = fn(mats)
            out_path = args.out_dir / f"{stem}.glb"
            export_glb(objs, out_path)
            kb = out_path.stat().st_size / 1024.0
            print(f"build_phase_b_glb: wrote {out_path} ({kb:.1f} KB, {len(objs)} meshes)")

        if args.studio_shot:
            render_studio_lineup(args.studio_shot, tmp_dir, assets)
            print(f"build_phase_b_glb: studio contact sheet -> {args.studio_shot}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
