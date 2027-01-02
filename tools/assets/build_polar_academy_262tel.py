#!/usr/bin/env python3
r"""
Project Redemption - Wave 4A: Atris's Polar Academy (262tel) 3D PBR Overhaul
Clean-Room 3951 BBY Old Republic Procedural Blender 4.5 + NumPy Generator
(`odyssey_z_up = true`, `-Y` front, `min_z = 0.0`, bloom-safe emissives <= 0.78).

Outputs strictly inside the active worktree pack directory (NEVER root pack/):
  - pack/models/pr_tel_acad_ice_column.glb      (1.68 x 1.68 x 4.70 m)
  - pack/models/pr_tel_acad_court_rib.glb       (1.90 x 2.38 x 4.00 m)
  - pack/models/pr_tel_acad_marble_rib.glb      (1.90 x 2.48 x 7.20 m)
  - pack/models/pr_tel_acad_holocron_jedi.glb   (2.19 x 2.19 x 7.56 m)
  - pack/models/pr_tel_acad_holocron_sith.glb   (2.19 x 2.19 x 7.56 m)

Art Direction (Rule 7 + Rule 8):
  - 3951 BBY Old Republic austere Jedi asceticism: honed frost-veined cold marble,
    tarnished temple bronze inlay, sheared desaturated pale Antarctic glacial ice
    (never toy swimming-pool blue), honest sub-zero thermal hairline wear and frost rime.
  - Atris's Secret Holocron Meditation Chamber (262telu): austere Jedi cyan holocron
    reliquary shrines contrasted against corrupted obsidian-stained Sith crimson holocron
    shrines where dark-side fissures blacken the cold temple stone (emissives <= 0.76).

Usage:
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 `
      --python-exit-code 1 --python tools/assets/build_polar_academy_262tel.py -- `
      --pack-dir "<worktree>/pack" --qa-dir "<qa_dir>"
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

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    _merge_sub,
    add_beveled_box,
    add_octa_prism,
    add_tapered_box,
    auto_box_uv,
    clear_scene,
    export_odyssey_glb,
    make_mesh_obj,
    make_pbr_mat,
    save_png,
)


# ============================================================================
# 1. Toroidally Seamless Spectral, Facet & Multi-Scale Sobel PBR Helpers
# ============================================================================

def periodic_fbm(
    size: int,
    seed: int,
    min_f: float = 2.0,
    max_f: float = 96.0,
    beta: float = 1.55,
) -> np.ndarray:
    """100% toroidally seamless 2D spectral fBm normalized to [0, 1]."""
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size
    fx = np.fft.rfftfreq(size)[None, :] * size
    freq = np.sqrt(fx * fx + fy * fy)
    amp = np.where((freq >= min_f) & (freq <= max_f), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    amp *= np.exp(-0.5 * (np.maximum(0.0, freq - max_f * 0.74) / max(1.0, max_f * 0.26)) ** 2)
    phase = rng.uniform(0.0, math.tau, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    lo, hi = float(field.min()), float(field.max())
    if hi - lo < 1e-6:
        return np.full((size, size), 0.5, dtype=np.float32)
    return (field - lo) / (hi - lo)


def periodic_aniso(
    size: int,
    seed: int,
    fx_scale: float,
    fy_scale: float,
    beta: float = 1.35,
    min_f: float = 1.5,
    max_f: float = 160.0,
) -> np.ndarray:
    """100% toroidally seamless directional noise normalized to [-1, 1]."""
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size * fy_scale
    fx = np.fft.rfftfreq(size)[None, :] * size * fx_scale
    freq = np.sqrt(fx * fx + fy * fy)
    amp = np.where((freq >= min_f) & (freq <= max_f), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    phase = rng.uniform(0.0, math.tau, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    std = float(field.std())
    if std < 1e-6:
        return np.zeros((size, size), dtype=np.float32)
    return np.clip(field / (std * 2.8), -1.0, 1.0)


def sample_periodic_bilinear(field: np.ndarray, u: np.ndarray, v: np.ndarray) -> np.ndarray:
    h, w = field.shape
    fx = (u % 1.0) * w
    fy = (v % 1.0) * h
    x0 = np.floor(fx).astype(np.int32) % w
    y0 = np.floor(fy).astype(np.int32) % h
    x1 = (x0 + 1) % w
    y1 = (y0 + 1) % h
    tx = fx - np.floor(fx)
    ty = fy - np.floor(fy)
    v00 = field[y0, x0]
    v10 = field[y0, x1]
    v01 = field[y1, x0]
    v11 = field[y1, x1]
    return ((v00 * (1.0 - tx) + v10 * tx) * (1.0 - ty) + (v01 * (1.0 - tx) + v11 * tx) * ty).astype(np.float32)


def box_blur_periodic(arr: np.ndarray, radius: int) -> np.ndarray:
    if radius <= 0:
        return arr.copy()
    k = 2 * radius + 1
    p = np.pad(arr, ((0, 0), (radius, radius)), mode="wrap")
    cs = np.cumsum(np.pad(p, ((0, 0), (1, 0))), axis=1, dtype=np.float64)
    h = ((cs[:, k:] - cs[:, :-k]) / k).astype(np.float32)
    p2 = np.pad(h, ((radius, radius), (0, 0)), mode="wrap")
    cs2 = np.cumsum(np.pad(p2, ((1, 0), (0, 0))), axis=0, dtype=np.float64)
    return ((cs2[k:, :] - cs2[:-k, :]) / k).astype(np.float32)


def smoothstep_np(e0: float, e1: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def multiscale_normal(height: np.ndarray, strength: float = 7.2, max_slope: float = 1.25) -> np.ndarray:
    def grad_at(step: int) -> tuple[np.ndarray, np.ndarray]:
        gx = (np.roll(height, -step, axis=1) - np.roll(height, step, axis=1)) / (2.0 * step)
        gy = (np.roll(height, -step, axis=0) - np.roll(height, step, axis=0)) / (2.0 * step)
        return gx, gy

    gx1, gy1 = grad_at(1)
    gx3, gy3 = grad_at(3)
    gx9, gy9 = grad_at(9)
    gx = (gx1 * 0.42 + gx3 * 0.88 + gx9 * 1.55) * strength * 12.0
    gy = (gy1 * 0.42 + gy3 * 0.88 + gy9 * 1.55) * strength * 12.0
    gx = max_slope * np.tanh(gx / max_slope)
    gy = max_slope * np.tanh(gy / max_slope)
    nx = -gx
    ny = gy
    nz = np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(
        np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1),
        0.0,
        1.0,
    ).astype(np.float32)


def multiscale_cavity_ao(height: np.ndarray, strength: float = 0.64, floor: float = 0.42) -> np.ndarray:
    b2 = box_blur_periodic(height, 2)
    b8 = box_blur_periodic(height, 8)
    b24 = box_blur_periodic(height, 24)
    concav = np.clip((b2 - height) * 4.0 + (b8 - height) * 2.7 + (b24 - height) * 1.6, 0.0, 1.0)
    return np.clip(1.0 - concav * strength, floor, 1.0).astype(np.float32)


def periodic_voronoi_facets(
    size: int,
    n_pts: int,
    seed: int,
    aniso_xy: tuple[float, float] = (1.0, 1.0),
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    rng = np.random.default_rng(seed)
    px = rng.random(n_pts, dtype=np.float32)
    py = rng.random(n_pts, dtype=np.float32)
    vals = rng.random(n_pts, dtype=np.float32)
    slopes_x = rng.uniform(-1.0, 1.0, n_pts).astype(np.float32)
    slopes_y = rng.uniform(-1.0, 1.0, n_pts).astype(np.float32)

    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    d1 = np.full((size, size), 1e9, dtype=np.float32)
    d2 = np.full((size, size), 1e9, dtype=np.float32)
    best_idx = np.zeros((size, size), dtype=np.int32)
    best_dx = np.zeros((size, size), dtype=np.float32)
    best_dy = np.zeros((size, size), dtype=np.float32)

    ax, ay = aniso_xy
    for i in range(n_pts):
        dx = xx - px[i]
        dx -= np.round(dx)
        dy = yy - py[i]
        dy -= np.round(dy)
        dist = np.sqrt((dx * ax) ** 2 + (dy * ay) ** 2)
        closer1 = dist < d1
        closer2 = (~closer1) & (dist < d2)
        d2 = np.where(closer1, d1, np.where(closer2, dist, d2))
        d1 = np.where(closer1, dist, d1)
        best_idx = np.where(closer1, i, best_idx)
        best_dx = np.where(closer1, dx, best_dx)
        best_dy = np.where(closer1, dy, best_dy)

    edge_dist = np.clip((d2 - d1) * math.sqrt(n_pts) * 1.4, 0.0, 1.0)
    cell_val = vals[best_idx]
    facet_slope = np.clip(
        0.5 + (best_dx * slopes_x[best_idx] + best_dy * slopes_y[best_idx]) * math.sqrt(n_pts) * 0.9,
        0.0,
        1.0,
    )
    return cell_val.astype(np.float32), edge_dist.astype(np.float32), facet_slope.astype(np.float32)


# ============================================================================
# 2. 3951 BBY Polar Academy PBR Material Suite (Bloom-Safe Emissives <= 0.78)
# ============================================================================

def build_cold_marble_pbr(size: int = 1024, corrupted: bool = False) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Honed 3951 BBY Old Republic frost-veined cold temple marble with beveled monumental ashlar
    courses, mineral veining, sub-zero hairline wear, and frost rime.
    When `corrupted=True`, dark-side obsidian veining and scorched ash stains creep along fissures.
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    seed_off = 300 if corrupted else 0
    wu = (periodic_fbm(size, 26501 + seed_off, 2.0, 12.0, 1.78) - 0.5) * 0.14
    wv = (periodic_fbm(size, 26502 + seed_off, 2.0, 12.0, 1.78) - 0.5) * 0.12

    # Sweeping natural marble mineral veins (domain-warped, zero zebra stripes)
    vein_field = periodic_aniso(size, 26503 + seed_off, fx_scale=1.1, fy_scale=3.2, beta=1.55, max_f=42.0)
    vein_w = sample_periodic_bilinear(vein_field, xx + wu, yy + wv)
    vein_sharp = np.exp(-np.abs(vein_w) * 9.5)
    macro = periodic_fbm(size, 26504 + seed_off, 2.0, 20.0, 1.62)
    fine = periodic_fbm(size, 26505 + seed_off, 28.0, 220.0, 0.96) - 0.5
    frost_n = periodic_fbm(size, 26506 + seed_off, 5.0, 36.0, 1.48)

    # Monumental varied-course temple marble slabs (3 courses, shifted off wrap seam!)
    vs = (yy + 0.06) % 1.0
    us = (xx + 0.08) % 1.0
    dist_h = np.full((size, size), 1.0, dtype=np.float32)
    for hj in (0.00, 0.30, 0.78):
        d = np.abs(vs - hj)
        d = np.minimum(d, 1.0 - d)
        dist_h = np.minimum(dist_h, d)
    c0 = vs < 0.30
    c1 = (vs >= 0.30) & (vs < 0.78)

    def v_dist(u_arr: np.ndarray, joints: tuple[float, ...]) -> np.ndarray:
        out = np.full_like(u_arr, 1.0)
        for uj in joints:
            d = np.abs(u_arr - uj)
            d = np.minimum(d, 1.0 - d)
            out = np.minimum(out, d)
        return out

    dist_v = np.where(c0, v_dist(us, (0.42,)), np.where(c1, v_dist(us, (0.16, 0.68)), v_dist(us, (0.48, 0.90))))
    seam_h = 1.0 - smoothstep_np(0.004, 0.010, dist_h)
    seam_v = 1.0 - smoothstep_np(0.004, 0.009, dist_v)
    seams = np.maximum(seam_h, seam_v)
    bevel = (1.0 - smoothstep_np(0.008, 0.024, np.minimum(dist_h, dist_v))) * (1.0 - seams)

    # Fine honest brittle thermal hairline fractures via domain-warped Voronoi crystal edges
    # (crisp branching stone stress fractures - zero closed fBm squiggle loops!)
    _, v_edge_r, _ = periodic_voronoi_facets(size, n_pts=28, seed=26507 + seed_off, aniso_xy=(1.35, 0.75))
    v_edge = sample_periodic_bilinear(v_edge_r, xx + wu * 0.55, yy + wv * 0.55)
    crack_gate = smoothstep_np(0.48, 0.84, macro * 0.72 + frost_n * 0.28)
    hairline = (1.0 - smoothstep_np(0.0, 0.018, v_edge)) * crack_gate

    height = np.clip(
        0.64
        + (macro - 0.5) * 0.14
        + fine * 0.055
        - bevel * 0.14
        - seams * 0.44
        - hairline * (0.22 if corrupted else 0.11),
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=7.0 if corrupted else 6.2, max_slope=1.22)
    ao = multiscale_cavity_ao(height, strength=0.66, floor=0.40)

    if not corrupted:
        # Austere Old Republic honed ice-white / cool slate-grey marble + pale glacial veins
        r = (142.0 + 30.0 * macro - 28.0 * vein_sharp + 10.0 * fine - 18.0 * hairline) * (0.62 + 0.38 * ao)
        g = (152.0 + 28.0 * macro - 20.0 * vein_sharp + 10.0 * fine - 16.0 * hairline) * (0.64 + 0.36 * ao)
        b = (166.0 + 24.0 * macro - 10.0 * vein_sharp + 10.0 * fine - 12.0 * hairline) * (0.68 + 0.32 * ao)
        frost = np.clip((seam_h * 0.48 + bevel * 0.44) * smoothstep_np(0.36, 0.78, frost_n), 0.0, 0.50)
        r = r * (1.0 - frost) + 186.0 * frost
        g = g * (1.0 - frost) + 194.0 * frost
        b = b * (1.0 - frost) + 202.0 * frost
        albedo = np.stack([
            np.clip(r, 44.0, 200.0) / 255.0,
            np.clip(g, 50.0, 204.0) / 255.0,
            np.clip(b, 58.0, 208.0) / 255.0,
        ], axis=-1).astype(np.float32)
        rough = np.clip(0.30 + 0.16 * (1.0 - macro) + 0.28 * seams + 0.30 * frost, 0.22, 0.88).astype(np.float32)
        metal = np.full((size, size), 0.04, dtype=np.float32)
    else:
        # Corrupted Sith-stained cold marble: slate-obsidian blocks, worn pale bevel highlights & crimson-ash seams
        stain = smoothstep_np(0.28, 0.76, macro * 0.65 + vein_sharp * 0.55)
        crimson_taint = np.clip(hairline * 0.85 + seams * stain * 0.52, 0.0, 0.90)
        edge_wear = bevel * (0.65 + 0.35 * frost_n)
        r = (86.0 + 34.0 * (1.0 - stain) - 18.0 * vein_sharp + 48.0 * crimson_taint + 22.0 * edge_wear + 10.0 * fine) * (0.54 + 0.46 * ao)
        g = (82.0 + 30.0 * (1.0 - stain) - 20.0 * vein_sharp - 16.0 * crimson_taint + 18.0 * edge_wear + 9.0 * fine) * (0.52 + 0.48 * ao)
        b = (94.0 + 32.0 * (1.0 - stain) - 18.0 * vein_sharp - 14.0 * crimson_taint + 22.0 * edge_wear + 9.0 * fine) * (0.56 + 0.44 * ao)
        albedo = np.stack([
            np.clip(r, 26.0, 178.0) / 255.0,
            np.clip(g, 24.0, 158.0) / 255.0,
            np.clip(b, 28.0, 168.0) / 255.0,
        ], axis=-1).astype(np.float32)
        rough = np.clip(0.32 + 0.24 * stain + 0.26 * seams + 0.22 * hairline - 0.08 * edge_wear, 0.22, 0.90).astype(np.float32)
        metal = np.clip(0.06 + 0.14 * crimson_taint, 0.04, 0.24).astype(np.float32)

    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_glacial_ice_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Desaturated pale frosted Antarctic glacial ice with cleaved crystalline planes (zero pool blue!)."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    wu = (periodic_fbm(size, 26511, 2.0, 10.0, 1.80) - 0.5) * 0.045
    wv = (periodic_fbm(size, 26512, 2.0, 10.0, 1.80) - 0.5) * 0.045

    _, edge1_r, slope1_r = periodic_voronoi_facets(size, n_pts=20, seed=26513, aniso_xy=(0.85, 1.40))
    _, edge2_r, slope2_r = periodic_voronoi_facets(size, n_pts=42, seed=26514, aniso_xy=(1.25, 0.80))
    slope1 = sample_periodic_bilinear(slope1_r, xx + wu, yy + wv)
    slope2 = sample_periodic_bilinear(slope2_r, xx - wv * 0.6, yy + wu * 0.6)
    edge1 = sample_periodic_bilinear(edge1_r, xx + wu, yy + wv)
    edge2 = sample_periodic_bilinear(edge2_r, xx - wv * 0.6, yy + wu * 0.6)

    layers = periodic_aniso(size, 26515, fx_scale=1.1, fy_scale=4.0, beta=1.60, max_f=36.0) * 0.5 + 0.5
    depth_f = periodic_fbm(size, 26516, 2.0, 18.0, 1.72)
    micro = periodic_fbm(size, 26517, 36.0, 220.0, 0.96) - 0.5
    ice_flow = periodic_fbm(size, 26518, 2.5, 24.0, 1.62)

    crack_zone = smoothstep_np(0.42, 0.82, depth_f * 0.68 + layers * 0.32)
    fracture = np.clip(
        (1.0 - smoothstep_np(0.0, 0.040, edge1)) * crack_zone * 0.64
        + (1.0 - smoothstep_np(0.0, 0.026, edge2)) * smoothstep_np(0.55, 0.88, depth_f) * 0.38,
        0.0,
        1.0,
    )
    height = np.clip(
        0.24 + 0.24 * slope1 + 0.12 * slope2 + 0.22 * ice_flow + 0.18 * layers + 0.06 * micro - 0.16 * fracture,
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=7.0, max_slope=1.20)
    ao = multiscale_cavity_ao(height, strength=0.52, floor=0.50)

    nx = normal[:, :, 0] * 2.0 - 1.0
    ny = normal[:, :, 1] * 2.0 - 1.0
    nz = normal[:, :, 2] * 2.0 - 1.0
    facet_glint = smoothstep_np(0.38, 0.94, np.clip(nx * 0.42 + ny * 0.56 + nz * 0.71, 0.0, 1.0))
    air_frost = smoothstep_np(0.38, 0.82, layers * 0.55 + ice_flow * 0.45) * 0.68
    frost = np.clip(fracture * 0.64 + air_frost, 0.0, 0.90)

    r = (96.0 + 28.0 * depth_f + 26.0 * facet_glint + 62.0 * frost + 8.0 * micro) * (0.72 + 0.28 * ao)
    g = (126.0 + 26.0 * depth_f + 24.0 * facet_glint + 48.0 * frost + 8.0 * micro) * (0.76 + 0.24 * ao)
    b = (146.0 + 22.0 * depth_f + 20.0 * facet_glint + 36.0 * frost + 7.0 * micro) * (0.80 + 0.20 * ao)

    albedo = np.stack([
        np.clip(r, 60.0, 198.0) / 255.0,
        np.clip(g, 84.0, 202.0) / 255.0,
        np.clip(b, 102.0, 206.0) / 255.0,
    ], axis=-1).astype(np.float32)

    rough = np.clip(0.20 + 0.14 * (1.0 - facet_glint) + 0.54 * frost, 0.18, 0.86).astype(np.float32)
    metal = np.full((size, size), 0.03, dtype=np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_obsidian_ice_pbr(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Cleaved volcanic obsidian & rime-frosted dark crystal hearth for Atris's Sith holocrons."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    wu = (periodic_fbm(size, 26531, 2.0, 10.0, 1.80) - 0.5) * 0.04
    wv = (periodic_fbm(size, 26532, 2.0, 10.0, 1.80) - 0.5) * 0.04
    _, edge1_r, slope1_r = periodic_voronoi_facets(size, n_pts=22, seed=26539, aniso_xy=(0.95, 1.15))
    slope1 = sample_periodic_bilinear(slope1_r, xx + wu, yy + wv)
    edge1 = sample_periodic_bilinear(edge1_r, xx + wu, yy + wv)
    depth_f = periodic_fbm(size, 26534, 2.0, 18.0, 1.70)
    micro = periodic_fbm(size, 26535, 30.0, 180.0, 0.98) - 0.5
    fracture = 1.0 - smoothstep_np(0.0, 0.044, edge1)
    height = np.clip(0.30 + 0.36 * slope1 + 0.20 * depth_f + 0.05 * micro - 0.22 * fracture, 0.0, 1.0).astype(np.float32)
    normal = multiscale_normal(height, strength=7.4, max_slope=1.22)
    ao = multiscale_cavity_ao(height, strength=0.58, floor=0.44)
    rime = np.clip(fracture * smoothstep_np(0.45, 0.85, depth_f) * 0.72, 0.0, 0.72)
    crimson_vein = np.clip(fracture * (1.0 - smoothstep_np(0.35, 0.70, depth_f)) * 0.68, 0.0, 0.68)
    r = (34.0 + 22.0 * slope1 + 110.0 * rime + 64.0 * crimson_vein) * (0.62 + 0.38 * ao)
    g = (32.0 + 20.0 * slope1 + 118.0 * rime + 8.0 * crimson_vein) * (0.62 + 0.38 * ao)
    b = (42.0 + 24.0 * slope1 + 128.0 * rime + 10.0 * crimson_vein) * (0.64 + 0.36 * ao)
    albedo = np.stack([
        np.clip(r, 18.0, 175.0) / 255.0,
        np.clip(g, 18.0, 180.0) / 255.0,
        np.clip(b, 22.0, 190.0) / 255.0,
    ], axis=-1).astype(np.float32)
    rough = np.clip(0.18 + 0.16 * (1.0 - slope1) + 0.56 * rime, 0.16, 0.84).astype(np.float32)
    metal = np.clip(0.14 - 0.10 * rime, 0.04, 0.22).astype(np.float32)
    return albedo, normal, np.stack([ao, rough, metal], axis=-1).astype(np.float32)


def build_temple_metal_pbr(size: int = 512, dark_sith: bool = False) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Honed 3951 BBY Old Republic satin-burnished temple bronze (or dark forged iron-bronze for Sith shrines)
    with crisp machined panel bevels, recessed geometric border channels, corner rivets, and subtle frost patina.
    (Zero coarse wood-bark streaks!)
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    seed_off = 50 if dark_sith else 0
    # Fine high-frequency satin directional sheen (subtle amplitude so metal stays sleek and honed!)
    fine_brush = periodic_aniso(size, 26521 + seed_off, fx_scale=1.0, fy_scale=16.0, beta=1.05, min_f=24.0, max_f=210.0)
    patina = periodic_fbm(size, 26522 + seed_off, 3.0, 28.0, 1.56)
    micro = periodic_fbm(size, 26523 + seed_off, 36.0, 180.0, 0.95) - 0.5

    # Clean 2x2 architectural bronze panel grid with crisp machined bevels & inner inset framing groove
    pu = (xx * 2.0) % 1.0
    pv = (yy * 2.0) % 1.0
    du = np.minimum(pu, 1.0 - pu)
    dv = np.minimum(pv, 1.0 - pv)
    d_edge = np.minimum(du, dv)
    seam = 1.0 - smoothstep_np(0.012, 0.022, d_edge)
    bevel = (1.0 - smoothstep_np(0.020, 0.052, d_edge)) * (1.0 - seam)
    # Recessed Jedi/Sith geometric border inset channel at 0.115 from panel seam
    d_chan = np.abs(d_edge - 0.115)
    channel = (1.0 - smoothstep_np(0.006, 0.016, d_chan)) * (d_edge > 0.095).astype(np.float32)
    # Subtle corner rivets at (0.072, 0.072) inside each panel quadrant
    rivet = np.zeros((size, size), dtype=np.float32)
    for rx in (0.072, 0.928):
        for ry in (0.072, 0.928):
            rd = np.sqrt((pu - rx) ** 2 + (pv - ry) ** 2)
            rivet = np.maximum(rivet, 1.0 - smoothstep_np(0.014, 0.028, rd))

    height = np.clip(
        0.58
        + fine_brush * 0.022
        + micro * 0.018
        + (patina - 0.5) * 0.055
        + rivet * 0.18
        - bevel * 0.12
        - channel * 0.24
        - seam * 0.42,
        0.0,
        1.0,
    ).astype(np.float32)
    normal = multiscale_normal(height, strength=6.6, max_slope=1.22)
    ao = multiscale_cavity_ao(height, strength=0.62, floor=0.42)

    if not dark_sith:
        # Refined antique Jedi temple bronze (muted warm brass-bronze with cold frost-verdigris in seams)
        seam_patina = np.clip((seam * 0.65 + channel * 0.55 + bevel * 0.30) * smoothstep_np(0.32, 0.78, patina), 0.0, 0.68)
        broad_patina = smoothstep_np(0.68, 0.92, patina) * 0.28
        verd = np.clip(seam_patina + broad_patina, 0.0, 0.75)
        r = (152.0 + 12.0 * fine_brush + 14.0 * rivet - 52.0 * verd + 8.0 * bevel) * (0.64 + 0.36 * ao)
        g = (128.0 + 10.0 * fine_brush + 12.0 * rivet + 14.0 * verd + 7.0 * bevel) * (0.66 + 0.34 * ao)
        b = (92.0 + 8.0 * fine_brush + 9.0 * rivet + 42.0 * verd + 6.0 * bevel) * (0.68 + 0.32 * ao)
        rough = np.clip(0.24 + 0.36 * verd + 0.22 * seam + 0.08 * (1.0 - patina), 0.18, 0.80)
        metal = np.clip(0.90 - 0.54 * verd - 0.24 * seam, 0.22, 0.94)
    else:
        # Forged Sith blackened gunmetal-iron with dark bronze-ox highlights along bevels & rivets
        ox = np.clip((seam * 0.55 + channel * 0.50 + smoothstep_np(0.64, 0.92, patina) * 0.38), 0.0, 0.72)
        edge_hi = np.clip(bevel * 0.55 + rivet * 0.65, 0.0, 0.80)
        r = (58.0 + 10.0 * fine_brush + 28.0 * edge_hi + 32.0 * ox) * (0.58 + 0.42 * ao)
        g = (52.0 + 9.0 * fine_brush + 22.0 * edge_hi - 6.0 * ox) * (0.58 + 0.42 * ao)
        b = (58.0 + 9.0 * fine_brush + 24.0 * edge_hi - 4.0 * ox) * (0.60 + 0.40 * ao)
        rough = np.clip(0.26 + 0.36 * ox + 0.22 * seam - 0.06 * edge_hi, 0.20, 0.84)
        metal = np.clip(0.88 - 0.48 * ox - 0.22 * seam, 0.22, 0.93)

    albedo = np.stack([
        np.clip(r, 24.0, 198.0) / 255.0,
        np.clip(g, 22.0, 196.0) / 255.0,
        np.clip(b, 26.0, 196.0) / 255.0,
    ], axis=-1).astype(np.float32)
    orm = np.stack([ao, rough.astype(np.float32), metal.astype(np.float32)], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_holocron_core_pbr(size: int = 256, sith: bool = False) -> tuple[np.ndarray, np.ndarray]:
    """
    Faceted luminous kyber lattice texture for Jedi cyan cube or secret Sith crimson pyramid cores.
    Strictly bloom-safe (`max emissive <= 0.76`) with authentic 3951 BBY geometric runic lattice!
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    pulse = periodic_fbm(size, 26541 + (20 if sith else 0), 4.0, 32.0, 1.45)

    if not sith:
        # Exact square-face Old Republic Jedi Holocron: concentric frame + diamond + central eye + corner arcs
        u = np.abs(xx - 0.5) * 2.0
        v = np.abs(yy - 0.5) * 2.0
        rad = np.sqrt(u * u + v * v)
        outer_sq = np.abs(np.maximum(u, v) - 0.84)
        inner_sq = np.abs(np.maximum(u, v) - 0.52)
        diamond = np.abs((u + v) - 0.78)
        circle = np.abs(rad - 0.28)
        axes = np.minimum(u, v) * (np.maximum(u, v) > 0.26).astype(np.float32) + (np.maximum(u, v) <= 0.26).astype(np.float32)
        lattice = np.clip(
            np.exp(-outer_sq * 34.0) * 0.95
            + np.exp(-inner_sq * 34.0) * 0.80
            + np.exp(-diamond * 28.0) * 0.90
            + np.exp(-circle * 30.0) * 0.85
            + np.exp(-axes * 38.0) * 0.55,
            0.0,
            1.0,
        )
        core_glow = np.clip((1.0 - 0.48 * rad) * (0.64 + 0.36 * pulse) + 0.40 * lattice, 0.0, 1.0)
        # Austere pale glacial-cyan Jedi holocron (bloom-safe max <= 0.72)
        alb = np.stack([
            0.18 + 0.38 * core_glow,
            0.48 + 0.26 * core_glow,
            0.58 + 0.18 * core_glow,
        ], axis=-1).astype(np.float32)
        em = np.stack([
            0.16 * core_glow + 0.16 * lattice,
            0.48 * core_glow + 0.16 * lattice,
            0.62 * core_glow + 0.10 * lattice,
        ], axis=-1).astype(np.float32)
        em = np.clip(em, 0.0, 0.72)
    else:
        # Exact triangular-face Old Republic Sith Holocron: nested triangles + dark-side apex eye
        # Triangle UV coords: base v=0.06..0.94, apex (u=0.5, v=0.94)
        v = 1.0 - yy  # v=0 bottom, v=1 apex
        u = xx - 0.5
        # Signed distance inside outer triangle (apex at (0, 0.92), base v=0.08, half-width 0.44*(0.92-v)/0.84)
        t_h = np.clip((0.92 - v) / 0.84, 0.0, 1.2)
        d_left = np.abs(u + 0.44 * t_h)
        d_right = np.abs(u - 0.44 * t_h)
        d_base = np.abs(v - 0.08)
        d_outer = np.minimum(np.minimum(d_left, d_right), d_base)
        # Inner nested triangle
        t_h2 = np.clip((0.72 - v) / 0.52, 0.0, 1.2)
        d_in = np.minimum(np.minimum(np.abs(u + 0.26 * t_h2), np.abs(u - 0.26 * t_h2)), np.abs(v - 0.20))
        # Central Sith eye medallion at (u=0, v=0.38)
        r_eye = np.sqrt(u * u + (v - 0.38) ** 2)
        eye_ring = np.abs(r_eye - 0.11)
        spine = np.abs(u) * ((v > 0.48) & (v < 0.88)).astype(np.float32) + ((v <= 0.48) | (v >= 0.88)).astype(np.float32)
        lattice = np.clip(
            np.exp(-d_outer * 34.0) * 0.95
            + np.exp(-d_in * 34.0) * 0.88
            + np.exp(-eye_ring * 36.0) * 0.92
            + np.exp(-spine * 40.0) * 0.70,
            0.0,
            1.0,
        )
        core_glow = np.clip((1.0 - 1.15 * r_eye) * (0.62 + 0.38 * pulse) + 0.42 * lattice, 0.0, 1.0)
        # Brooding deep crimson-garnet Sith holocron (bloom-safe max <= 0.76, zero neon pink!)
        alb = np.stack([
            0.38 + 0.38 * core_glow,
            0.05 + 0.11 * core_glow,
            0.05 + 0.08 * core_glow,
        ], axis=-1).astype(np.float32)
        em = np.stack([
            0.54 * core_glow + 0.22 * lattice,
            0.07 * core_glow + 0.06 * lattice,
            0.04 * core_glow + 0.04 * lattice,
        ], axis=-1).astype(np.float32)
        em = np.clip(em, 0.0, 0.76)

    return np.clip(alb, 0.0, 0.80), em


def build_louver_glow_pbr(size: int = 128) -> tuple[np.ndarray, np.ndarray]:
    """Subtle pale glacial cyan sanctuary conduit strip recessed behind dark louvers (<= 0.62)."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    core = np.exp(-((xx - 0.5) / 0.28) ** 2) * (0.76 + 0.24 * np.sin(yy * math.tau * 5.0))
    alb = np.stack([0.24 + 0.24 * core, 0.44 + 0.20 * core, 0.54 + 0.18 * core], axis=-1).astype(np.float32)
    em = np.stack([0.18 * core, 0.44 * core, 0.58 * core], axis=-1).astype(np.float32)
    return np.clip(alb, 0.0, 0.74), np.clip(em, 0.0, 0.62)


# ============================================================================
# 3. Sculpted Geometry Primitives (0% Inverted UVs, 0 Red Backfaces)
# ============================================================================

def add_faceted_crystal_column_core(
    bm: bmesh.types.BMesh,
    center_xy: tuple[float, float],
    z_bot: float,
    z_top: float,
    radius_bot: float,
    radius_top: float,
    n_sides: int = 8,
    n_rings: int = 7,
    seed: int = 11,
    uv_scale: float = 0.42,
) -> None:
    """Manifold cleaved crystalline glacial ice shaft with stepped prismatic facets."""
    sub = bmesh.new()
    cx, cy = center_xy
    rng = np.random.default_rng(seed)
    rib_j = rng.uniform(0.88, 1.12, size=n_sides)
    rings: list[list[bmesh.types.BMVert]] = []
    for iz in range(n_rings + 1):
        t = iz / n_rings
        z = z_bot + t * (z_top - z_bot)
        r_base = radius_bot * (1.0 - t) + radius_top * t
        step = 1.0 + 0.055 * math.sin(t * math.pi * 4.0 + seed) * (1.0 - 0.5 * abs(t - 0.5))
        ring = []
        for ia in range(n_sides):
            ang = (ia / n_sides) * math.tau + 0.20 + t * 0.08
            r = r_base * step * float(rib_j[ia])
            ring.append(sub.verts.new(Vector((cx + math.cos(ang) * r, cy + math.sin(ang) * r, z))))
        rings.append(ring)

    bot_c = sub.verts.new(Vector((cx, cy, z_bot)))
    top_c = sub.verts.new(Vector((cx, cy, z_top)))
    for ia in range(n_sides):
        na = (ia + 1) % n_sides
        sub.faces.new((rings[0][na], rings[0][ia], bot_c))
        for iz in range(n_rings):
            sub.faces.new((rings[iz][ia], rings[iz][na], rings[iz + 1][na], rings[iz + 1][ia]))
        sub.faces.new((rings[-1][ia], rings[-1][na], top_c))

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_uv_mapped_holocron_cube(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    side: float,
    bevel: float = 0.024,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    """Manifold Jedi cubic holocron with exact local [0, 1]^2 face UVs aligned BEFORE rotation."""
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=side)
    if bevel > 0.002:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bevel, side * 0.12), segments=2, affect="EDGES")
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    uv_layer = sub.loops.layers.uv.verify()
    half = side * 0.5
    for f in sub.faces:
        n = f.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in f.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                u = (co.x / half) * 0.5 + 0.5
                v = (co.y / half) * 0.5 + 0.5
            elif ax >= ay:
                u = (co.y / half) * 0.5 + 0.5
                v = (co.z / half) * 0.5 + 0.5
            else:
                u = (co.x / half) * 0.5 + 0.5
                v = (co.z / half) * 0.5 + 0.5
            loop[uv_layer].uv = (max(0.0, min(1.0, u)), max(0.0, min(1.0, v)))
    # Ensure positive UV winding on every face before transform
    for f in sub.faces:
        loops = list(f.loops)
        area2 = sum(
            loops[i][uv_layer].uv.x * loops[(i + 1) % len(loops)][uv_layer].uv.y
            - loops[(i + 1) % len(loops)][uv_layer].uv.x * loops[i][uv_layer].uv.y
            for i in range(len(loops))
        )
        if area2 < -1e-9:
            for lp in loops:
                u, v = lp[uv_layer].uv
                lp[uv_layer].uv = (1.0 - u, v)
    mat = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=mat, verts=list(sub.verts))
    _merge_sub(bm, sub)


def add_faceted_pyramid(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    base_half: float,
    height: float,
    yaw_rad: float = 0.0,
    bevel: float = 0.014,
    uv_scale: float = 1.6,
) -> None:
    """Manifold 4-sided ancient Sith Holocron tetra-pyramid with exact per-face triangular UVs."""
    sub = bmesh.new()
    z0 = -height * 0.38
    z1 = +height * 0.62
    corners = [(-base_half, -base_half), (base_half, -base_half), (base_half, base_half), (-base_half, base_half)]
    base_v = [sub.verts.new(Vector((x, y, z0))) for x, y in corners]
    apex = sub.verts.new(Vector((0.0, 0.0, z1)))
    f_base = sub.faces.new((base_v[3], base_v[2], base_v[1], base_v[0]))
    side_faces = []
    for i in range(4):
        ni = (i + 1) % 4
        side_faces.append(sub.faces.new((base_v[i], base_v[ni], apex)))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.002:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=bevel, segments=2, affect="EDGES")
    uv_layer = sub.loops.layers.uv.verify()
    # Assign continuous non-degenerate UVs AFTER bevel so 0 degenerate UV tris exist!
    # Main sloped pyramid faces map cleanly to the centered Sith triangle sigil [0.06..0.94]^2.
    span_z = max(z1 - z0, 1e-4)
    for f in sub.faces:
        n = f.normal
        if abs(n.z) > 0.85:
            # Base or tiny beveled apex cap: clean planar XY projection
            for lp in f.loops:
                co = lp.vert.co
                u = 0.5 + (co.x / max(base_half * 2.0, 1e-4)) * 0.84
                v = 0.5 + (co.y / max(base_half * 2.0, 1e-4)) * 0.84
                lp[uv_layer].uv = (max(0.02, min(0.98, u)), max(0.02, min(0.98, v)))
        else:
            # Sloped side face or bevel strip: project horizontally along face tangent + vertically along Z
            t_vec = n.cross(Vector((0.0, 0.0, 1.0)))
            if t_vec.length < 1e-5:
                t_vec = Vector((1.0, 0.0, 0.0))
            else:
                t_vec.normalize()
            for lp in f.loops:
                co = lp.vert.co
                tz = max(0.0, min(1.0, (co.z - z0) / span_z))
                u = 0.5 + (co.dot(t_vec) / max(base_half, 1e-4)) * 0.44
                v = 0.06 + tz * 0.88
                lp[uv_layer].uv = (max(0.02, min(0.98, u)), max(0.02, min(0.98, v)))
    # Ensure positive UV area on every face
    for f in sub.faces:
        loops = list(f.loops)
        area2 = sum(
            loops[i][uv_layer].uv.x * loops[(i + 1) % len(loops)][uv_layer].uv.y
            - loops[(i + 1) % len(loops)][uv_layer].uv.x * loops[i][uv_layer].uv.y
            for i in range(len(loops))
        )
        if area2 < -1e-9:
            for lp in loops:
                u, v = lp[uv_layer].uv
                lp[uv_layer].uv = (1.0 - u, v)
    mat = Matrix.Translation(Vector(center)) @ Euler((0.0, 0.0, yaw_rad), "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=mat, verts=list(sub.verts))
    _merge_sub(bm, sub)


def add_octa_ring(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    r_outer: float,
    r_inner: float,
    thickness: float,
    n_seg: int = 16,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 1.5,
) -> None:
    """Manifold beveled metallic halo/containment ring around floating holocrons."""
    sub = bmesh.new()
    hz = thickness * 0.5
    top_o, top_i, bot_o, bot_i = [], [], [], []
    for k in range(n_seg):
        a = (k / n_seg) * math.tau
        ca, sa = math.cos(a), math.sin(a)
        top_o.append(sub.verts.new(Vector((ca * r_outer, sa * r_outer, +hz))))
        top_i.append(sub.verts.new(Vector((ca * r_inner, sa * r_inner, +hz))))
        bot_o.append(sub.verts.new(Vector((ca * r_outer, sa * r_outer, -hz))))
        bot_i.append(sub.verts.new(Vector((ca * r_inner, sa * r_inner, -hz))))
    for k in range(n_seg):
        nk = (k + 1) % n_seg
        sub.faces.new((top_i[k], top_o[k], top_o[nk], top_i[nk]))
        sub.faces.new((bot_o[k], bot_i[k], bot_i[nk], bot_o[nk]))
        sub.faces.new((bot_o[k], bot_o[nk], top_o[nk], top_o[k]))
        sub.faces.new((top_i[k], top_i[nk], bot_i[nk], bot_i[k]))
    mat = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=mat, verts=list(sub.verts))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_tapered_octa(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    r_bot: float,
    r_top: float,
    height: float,
    bevel: float = 0.014,
    chamfer: float = 0.58,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.65,
) -> None:
    """Regular chamfered octagonal frustum from half-width `r_bot` to `r_top`."""
    add_octa_prism(
        bm,
        center,
        (r_bot * 2.0, r_bot * 2.0),
        height,
        chamfer=chamfer,
        bevel=bevel,
        top_scale=r_top / max(r_bot, 1e-4),
        rot_xyz=rot_xyz,
        uv_scale=uv_scale,
    )


def add_crystal_shard(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    radius: float,
    half_len: float,
    rot_xyz: tuple[float, float, float],
    uv_scale: float = 2.0,
) -> None:
    """Manifold 6-sided bipyramidal hovering glacial/obsidian crystal splinter."""
    sub = bmesh.new()
    segs = 6
    ring = [
        sub.verts.new(Vector((math.cos(i / segs * math.tau) * radius, math.sin(i / segs * math.tau) * radius, 0.0)))
        for i in range(segs)
    ]
    top = sub.verts.new(Vector((0.0, 0.0, +half_len)))
    bot = sub.verts.new(Vector((0.0, 0.0, -half_len * 0.78)))
    for i in range(segs):
        ni = (i + 1) % segs
        sub.faces.new((ring[i], ring[ni], top))
        sub.faces.new((ring[ni], ring[i], bot))
    mat = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=mat, verts=list(sub.verts))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


# ============================================================================
# 4. Hero Asset #1: Crystalline Glacial Ice & Cold-Marble Column (`pr_tel_acad_ice_column.glb`)
# ============================================================================

def build_ice_column_scene(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_marble = bmesh.new()
    bm_ice = bmesh.new()
    bm_bronze = bmesh.new()
    bm_dark = bmesh.new()
    bm_glow = bmesh.new()

    # 1. Stepped octagonal cold-marble sanctuary plinth (0.00 -> 0.78 m) + bronze inlay collars
    add_tapered_octa(bm_marble, (0.0, 0.0, 0.14), 0.84, 0.80, 0.28, bevel=0.018)
    add_tapered_octa(bm_bronze, (0.0, 0.0, 0.30), 0.76, 0.74, 0.06, bevel=0.008)
    add_tapered_octa(bm_marble, (0.0, 0.0, 0.54), 0.72, 0.64, 0.44, bevel=0.016)
    add_tapered_octa(bm_bronze, (0.0, 0.0, 0.79), 0.66, 0.64, 0.07, bevel=0.008)

    # 2. Central cleaved pale glacial-ice core rising cleanly from plinth to capital (0.72 -> 3.98 m)
    add_faceted_crystal_column_core(bm_ice, (0.0, 0.0), 0.72, 3.98, 0.46, 0.38, n_sides=8, n_rings=8, seed=21)

    # 3. Four fluted frost-veined cold-marble structural sanctuary ribs cradling the ice core
    for k in range(4):
        ang = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        add_tapered_box(
            bm_marble,
            (ca * 0.44, sa * 0.44, 2.35),
            (0.26, 0.34),
            (0.20, 0.28),
            3.22,
            bevel=0.014,
            rot_xyz=(0.0, 0.0, ang),
        )
        # Tarnished bronze vertical spine flute strip inlaid along each marble rib
        add_beveled_box(
            bm_bronze,
            (ca * 0.57, sa * 0.57, 2.35),
            (0.055, 0.085, 3.00),
            bevel=0.006,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )

    # 4. Riveted mid-shaft tension collars + recessed louvered subtle glacial-cyan sanctuary vents
    for z_col in (1.50, 2.36, 3.22):
        add_tapered_octa(bm_dark, (0.0, 0.0, z_col), 0.56, 0.56, 0.13, bevel=0.010)
        add_tapered_octa(bm_bronze, (0.0, 0.0, z_col + 0.075), 0.58, 0.57, 0.030, bevel=0.005)
        add_tapered_octa(bm_bronze, (0.0, 0.0, z_col - 0.075), 0.58, 0.57, 0.030, bevel=0.005)

    for k in range(4):
        ang = math.radians(k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        # Recessed subtle pale-cyan sanctuary light slit shielded by 7 dark steel louver blades!
        add_beveled_box(
            bm_glow,
            (ca * 0.43, sa * 0.43, 2.36),
            (0.04, 0.13, 1.38),
            bevel=0.004,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )
        for s_idx in range(7):
            sz = 1.76 + s_idx * 0.20
            add_beveled_box(
                bm_dark,
                (ca * 0.47, sa * 0.47, sz),
                (0.06, 0.18, 0.024),
                bevel=0.003,
                segs=1,
                rot_xyz=(0.0, 0.0, ang),
            )

    # 5. Flared carved Old Republic Jedi sanctuary capital with frieze necking crowning flush at Z=4.70 m
    add_tapered_octa(bm_bronze, (0.0, 0.0, 3.96), 0.62, 0.66, 0.07, bevel=0.008)
    add_tapered_octa(bm_dark, (0.0, 0.0, 4.06), 0.58, 0.60, 0.13, bevel=0.008)
    add_tapered_octa(bm_marble, (0.0, 0.0, 4.30), 0.62, 0.80, 0.38, bevel=0.018)
    add_tapered_octa(bm_bronze, (0.0, 0.0, 4.53), 0.82, 0.82, 0.06, bevel=0.008)
    add_tapered_octa(bm_marble, (0.0, 0.0, 4.63), 0.84, 0.84, 0.14, bevel=0.014)

    objs = [
        make_mesh_obj("acad_col_marble", bm_marble, mats["cold_marble"], smooth=False),
        make_mesh_obj("acad_col_ice", bm_ice, mats["glacial_ice"], smooth=False),
        make_mesh_obj("acad_col_bronze", bm_bronze, mats["jedi_bronze"], smooth=True),
        make_mesh_obj("acad_col_collar", bm_dark, mats["sith_metal"], smooth=False),
        make_mesh_obj("acad_col_louver_glow", bm_glow, mats["louver_glow"], smooth=False),
    ]
    for o in objs:
        o.data.validate(verbose=True)
    return objs


# ============================================================================
# 5. Hero Asset #2: Frost-Veined Cold-Marble Arch Rib (`pr_tel_acad_marble_rib.glb`)
# ============================================================================

def build_marble_rib_scene(mats: dict[str, bpy.types.Material], total_height: float = 7.20) -> list[bpy.types.Object]:
    """
    Monumental cantilevered Jedi ascetic arch buttress rib framing the Council Rotunda (262telt,
    7.20 m) and Handmaiden Sparring Court outer walls (262telg, 4.00 m). Front = `-Y` (faces inward).
    """
    bm_marble = bmesh.new()
    bm_ice = bmesh.new()
    bm_bronze = bmesh.new()
    bm_dark = bmesh.new()
    bm_glow = bmesh.new()

    is_court = total_height < 5.0
    base_h = 0.78 if is_court else 1.18
    crown_h = 0.96 if is_court else 1.40
    shaft_z0 = base_h
    shaft_z1 = total_height - crown_h
    shaft_h = shaft_z1 - shaft_z0
    shaft_zc = 0.5 * (shaft_z0 + shaft_z1)

    # 1. Stepped monumental cold-marble pedestal base
    b0_h = 0.30 if is_court else 0.44
    b1_h = base_h - b0_h - 0.10
    add_beveled_box(bm_marble, (0.0, +0.18, b0_h * 0.5), (1.90, 1.56, b0_h), bevel=0.022, segs=2)
    add_beveled_box(bm_bronze, (0.0, +0.18, b0_h + 0.03), (1.78, 1.46, 0.06), bevel=0.008, segs=1)
    add_tapered_box(bm_marble, (0.0, +0.22, b0_h + 0.05 + b1_h * 0.5), (1.68, 1.36), (1.42, 1.16), b1_h, bevel=0.018)
    add_beveled_box(bm_bronze, (0.0, +0.24, shaft_z0 - 0.02), (1.48, 1.22, 0.06), bevel=0.008, segs=1)

    # 2. Towering twin beveled cold-marble pilaster flanks
    n_bands = 2 if is_court else 3
    for sx in (-1.0, 1.0):
        add_tapered_box(bm_marble, (sx * 0.48, +0.28, shaft_zc), (0.48, 1.06), (0.40, 0.92), shaft_h + 0.04, bevel=0.018)
        # Fluted bronze vertical accent channel along each pilaster face
        add_beveled_box(bm_bronze, (sx * 0.48, -0.22, shaft_zc), (0.08, 0.07, max(shaft_h - 0.32, 0.80)), bevel=0.006, segs=1)
        # Stepped horizontal temple cornice bands breaking vertical scale
        for bi in range(n_bands):
            bz = shaft_z0 + shaft_h * (bi + 1) / (n_bands + 1)
            add_beveled_box(bm_bronze, (sx * 0.48, +0.22, bz), (0.52, 1.08, 0.070), bevel=0.008, segs=1)

    # 3. Recessed sheared pale glacial-ice core inlaid up the inner spine + dark louvers
    add_faceted_crystal_column_core(bm_ice, (0.0, +0.10), shaft_z0, shaft_z1, 0.34, 0.28, n_sides=6, n_rings=6 if is_court else 8, seed=37)
    add_beveled_box(bm_dark, (0.0, +0.56, shaft_zc), (0.64, 0.48, shaft_h + 0.02), bevel=0.014, segs=1)
    glow_h = max(shaft_h - 0.65, 0.90)
    add_beveled_box(bm_glow, (0.0, -0.16, shaft_zc), (0.14, 0.04, glow_h), bevel=0.004, segs=1)
    n_louvers = 6 if is_court else 11
    for k in range(n_louvers):
        sz = (shaft_zc - glow_h * 0.44) + (k / max(n_louvers - 1, 1)) * (glow_h * 0.88)
        add_beveled_box(
            bm_dark,
            (0.0, -0.20, sz),
            (0.24, 0.08, 0.026),
            bevel=0.003,
            segs=1,
            rot_xyz=(math.radians(28.0), 0.0, 0.0),
        )

    # 4. Sculpted angled stone-and-bronze arch knee-brace brackets sweeping UP & OUTWARD (-Y)
    #    from pilaster face into the cantilevered corbel overhang (true structural buttress!)
    brace_len = 0.72 if is_court else 0.98
    brace_zc = shaft_z1 - (0.20 if is_court else 0.28)
    for sx in (-1.0, 1.0):
        add_beveled_box(
            bm_marble,
            (sx * 0.48, -0.34, brace_zc),
            (0.32, 0.26, brace_len),
            bevel=0.014,
            segs=2,
            rot_xyz=(math.radians(+38.0), 0.0, 0.0),
        )
        add_beveled_box(
            bm_bronze,
            (sx * 0.48, -0.44, brace_zc - 0.05),
            (0.10, 0.07, brace_len - 0.08),
            bevel=0.006,
            segs=1,
            rot_xyz=(math.radians(+38.0), 0.0, 0.0),
        )

    # 5. Sweeping cantilevered Jedi temple arch-springing corbel crown stepping forward along `-Y`
    c1_h = crown_h * 0.28
    c2_h = crown_h * 0.48
    c3_h = crown_h - c1_h - c2_h - 0.14
    add_beveled_box(bm_marble, (0.0, +0.02, shaft_z1 + c1_h * 0.5), (1.56, 1.48, c1_h), bevel=0.018, segs=2)
    add_beveled_box(bm_bronze, (0.0, -0.12, shaft_z1 + c1_h + 0.035), (1.64, 1.66, 0.07), bevel=0.008, segs=1)
    add_tapered_box(bm_marble, (0.0, -0.24, shaft_z1 + c1_h + 0.07 + c2_h * 0.5), (1.58, 1.72), (1.76, 2.24), c2_h, bevel=0.020)
    add_beveled_box(bm_bronze, (0.0, -0.34, total_height - c3_h - 0.035), (1.84, 2.30, 0.07), bevel=0.008, segs=1)
    add_beveled_box(bm_marble, (0.0, -0.34, total_height - c3_h * 0.5), (1.88, 2.34, c3_h), bevel=0.016, segs=2)

    objs = [
        make_mesh_obj("acad_rib_marble", bm_marble, mats["cold_marble"], smooth=False),
        make_mesh_obj("acad_rib_ice", bm_ice, mats["glacial_ice"], smooth=False),
        make_mesh_obj("acad_rib_bronze", bm_bronze, mats["jedi_bronze"], smooth=True),
        make_mesh_obj("acad_rib_frame", bm_dark, mats["sith_metal"], smooth=False),
        make_mesh_obj("acad_rib_glow", bm_glow, mats["louver_glow"], smooth=False),
    ]
    for o in objs:
        o.data.validate(verbose=True)
    return objs


# ============================================================================
# 6. Hero Assets #3 & #4: Atris's Jedi Cyan & Secret Sith Crimson Holocron Shrines
#    Seated cleanly in 262telu's chasm at Z=25.60 -> rising to Z=33.40 (height 7.80 m!)
# ============================================================================

def build_holocron_shrine_scene(mats: dict[str, bpy.types.Material], sith: bool) -> list[bpy.types.Object]:
    bm_stone = bmesh.new()
    bm_ice = bmesh.new()
    bm_metal = bmesh.new()
    bm_accent = bmesh.new()
    bm_holo = bmesh.new()

    # 1. Monumental chasm pier rising from Z=0.00 (world 25.60) up to gallery rim Z=3.10 (world 28.70)
    add_tapered_octa(bm_stone, (0.0, 0.0, 0.30), 1.10, 1.02, 0.60, bevel=0.020)
    add_tapered_octa(bm_stone, (0.0, 0.0, 1.85), 0.92, 0.78, 2.52, bevel=0.018)
    add_tapered_octa(bm_metal, (0.0, 0.0, 3.16), 0.88, 0.86, 0.12, bevel=0.010)

    # 2. Ornate Old Republic Reliquary Pedestal Chalice rising above floor level (3.20 -> 5.20 m)
    #    Visible eye-level focal altar across the chasm from Exile at Z=28.61 (local Z=3.01)!
    add_tapered_octa(bm_stone, (0.0, 0.0, 3.85), 0.80, 0.64, 1.28, bevel=0.018)
    for k in range(4):
        ang = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        add_tapered_box(
            bm_stone,
            (ca * 0.62, sa * 0.62, 4.10),
            (0.24, 0.36),
            (0.18, 0.28),
            1.78,
            bevel=0.012,
            rot_xyz=(0.0, 0.0, ang),
        )
        add_beveled_box(
            bm_metal,
            (ca * 0.74, sa * 0.74, 4.10),
            (0.06, 0.08, 1.62),
            bevel=0.005,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )

    # Flared reliquary altar basin & recessed frost-ice (Jedi) or dark-obsidian (Sith) hearth
    add_tapered_octa(bm_metal, (0.0, 0.0, 4.56), 0.72, 0.82, 0.14, bevel=0.010)
    add_tapered_octa(bm_stone, (0.0, 0.0, 4.90), 0.82, 0.96, 0.56, bevel=0.018)
    add_tapered_octa(bm_metal, (0.0, 0.0, 5.22), 1.00, 0.98, 0.09, bevel=0.008)
    if sith:
        # Tarnished antique bronze inlay collar contrasting the blackened Sith altar basin!
        add_tapered_octa(bm_accent, (0.0, 0.0, 5.15), 1.01, 1.00, 0.036, bevel=0.005)
        add_tapered_octa(bm_accent, (0.0, 0.0, 3.24), 0.90, 0.88, 0.042, bevel=0.006)
    # Recessed cleaved crystal hearth beneath the levitating holocron
    add_faceted_crystal_column_core(bm_ice, (0.0, 0.0), 5.10, 5.46, 0.48, 0.34, n_sides=8, n_rings=4, seed=81 if sith else 71)

    # 3. Four sculpted Old Republic containment prongs on the 4 DIAGONALS (45/135/225/315 deg)
    #    Placed cleanly at r=0.88 m so FRONT/SIDE/REAR views have a 100% unobstructed sightline
    #    to the levitating holocron, AND zero intersection with inner/outer orbital rings!
    for k in range(4):
        ang = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        # Splayed base bracket anchored cleanly on the octagonal altar rim
        add_beveled_box(
            bm_metal,
            (ca * 0.86, sa * 0.86, 5.34),
            (0.18, 0.20, 0.16),
            bevel=0.008,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )
        # Lower upright stanchion at r=0.88 m (5.38 -> 6.38 m)
        add_beveled_box(
            bm_metal,
            (ca * 0.88, sa * 0.88, 5.88),
            (0.095, 0.12, 1.04),
            bevel=0.008,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )
        # Upper inward-angled reliquary spire claw (6.36 -> 7.16 m, tipping inward to r=0.64 m)
        inward_tilt = math.radians(-24.0 if sith else -18.0)
        add_tapered_box(
            bm_metal,
            (ca * 0.77, sa * 0.77, 6.76),
            (0.090, 0.115),
            (0.032, 0.050),
            0.84,
            bevel=0.006,
            rot_xyz=(0.0, inward_tilt, ang),
        )
        add_beveled_box(
            bm_accent,
            (ca * 0.935, sa * 0.935, 5.86),
            (0.036, 0.055, 0.86),
            bevel=0.004,
            segs=1,
            rot_xyz=(0.0, 0.0, ang),
        )

    # 4. Floating Faceted Holocron Focal Artifact at Z=6.32 m (world 31.92 m!) + Zero-Clip Rings
    holo_z = 6.32
    if not sith:
        # Ancient 3951 BBY Jedi Cubic Holocron: canted luminous cyan kyber cube with EXACT local
        # face UVs enclosed in tarnished bronze geometric filigree rails + corner clasps!
        rot_h = (math.radians(16.0), math.radians(20.0), math.radians(32.0))
        add_uv_mapped_holocron_cube(bm_holo, (0.0, 0.0, holo_z), side=0.62, bevel=0.024, rot_xyz=rot_h)
        r_m = Matrix.Translation(Vector((0.0, 0.0, holo_z))) @ Euler(rot_h, "XYZ").to_matrix().to_4x4()
        for sx in (-1.0, 1.0):
            for sy in (-1.0, 1.0):
                for axis in range(3):
                    if axis == 0:
                        loc = Vector((0.0, sx * 0.325, sy * 0.325))
                        sz = (0.69, 0.042, 0.042)
                    elif axis == 1:
                        loc = Vector((sx * 0.325, 0.0, sy * 0.325))
                        sz = (0.042, 0.69, 0.042)
                    else:
                        loc = Vector((sx * 0.325, sy * 0.325, 0.0))
                        sz = (0.042, 0.042, 0.69)
                    p_w = r_m @ loc
                    add_beveled_box(bm_metal, (p_w.x, p_w.y, p_w.z), sz, bevel=0.005, segs=1, rot_xyz=rot_h)
                # Sculpted Old Republic filigree corner clasps at all 8 cube vertices!
                for sz_c in (-1.0, 1.0):
                    p_c = r_m @ Vector((sx * 0.33, sy * 0.33, sz_c * 0.33))
                    add_beveled_box(bm_accent, (p_c.x, p_c.y, p_c.z), (0.088, 0.088, 0.088), bevel=0.008, segs=1, rot_xyz=rot_h)
        # Inner orbital containment ring strictly INSIDE the r=0.88 stanchions (r_outer=0.68 -> 15cm air gap!)
        add_octa_ring(bm_metal, (0.0, 0.0, holo_z), 0.68, 0.62, 0.036, n_seg=20, rot_xyz=(math.radians(14.0), math.radians(-8.0), 0.0))
        # Outer stately containment ring strictly OUTSIDE the r=0.88 stanchions (r_inner=1.00 -> 7cm air gap!)
        add_octa_ring(bm_accent, (0.0, 0.0, holo_z - 0.06), 1.06, 1.00, 0.032, n_seg=24, rot_xyz=(math.radians(-12.0), math.radians(10.0), 0.0))
        # Four hovering glacial crystal resonance splinters floating cleanly on cardinal axes above the holocron
        for k in range(4):
            a = math.radians(k * 90.0)
            add_crystal_shard(bm_ice, (math.cos(a) * 0.44, math.sin(a) * 0.44, holo_z + 0.72), 0.055, 0.20, (0.10, -0.08, a))
    else:
        # Corrupted Secret Sith Pyramidal Holocron: razor-faceted brooding deep-crimson kyber
        # tetra-pyramid with exact triangular face UVs, exact ridge ribs, & zero-clip orbital rings!
        add_faceted_pyramid(bm_holo, (0.0, 0.0, holo_z), base_half=0.44, height=0.88, yaw_rad=math.radians(45.0), bevel=0.016)
        # Forged Sith pyramid base collar + bronze accent rim + apex spire capstone
        add_octa_ring(bm_metal, (0.0, 0.0, holo_z - 0.34), 0.56, 0.42, 0.060, n_seg=8, rot_xyz=(0.0, 0.0, math.radians(22.5)))
        add_octa_ring(bm_accent, (0.0, 0.0, holo_z - 0.31), 0.58, 0.52, 0.028, n_seg=8, rot_xyz=(0.0, 0.0, math.radians(22.5)))
        add_faceted_pyramid(bm_metal, (0.0, 0.0, holo_z + 0.54), base_half=0.12, height=0.20, yaw_rad=math.radians(45.0), bevel=0.008)
        # Four diagonal Sith filigree ribs hugging exact pyramid ridges (at 0, 90, 180, 270 deg; slope=35.2 deg)
        for k in range(4):
            a = math.radians(k * 90.0)
            ca, sa = math.cos(a), math.sin(a)
            add_beveled_box(
                bm_metal,
                (ca * 0.325, sa * 0.325, holo_z + 0.11),
                (0.048, 0.048, 1.06),
                bevel=0.005,
                segs=1,
                rot_xyz=(0.0, math.radians(-35.2), a),
            )
            add_beveled_box(
                bm_accent,
                (ca * 0.345, sa * 0.345, holo_z + 0.11),
                (0.020, 0.020, 0.96),
                bevel=0.003,
                segs=1,
                rot_xyz=(0.0, math.radians(-35.2), a),
            )
        # Inner orbital containment ring strictly INSIDE r=0.88 stanchions (r_outer=0.72 -> 11cm air gap!)
        add_octa_ring(bm_metal, (0.0, 0.0, holo_z + 0.04), 0.72, 0.65, 0.042, n_seg=16, rot_xyz=(math.radians(16.0), math.radians(-12.0), 0.0))
        # Outer canted antique-bronze containment ring strictly OUTSIDE r=0.88 stanchions (r_inner=1.00 -> 7cm air gap!)
        add_octa_ring(bm_accent, (0.0, 0.0, holo_z - 0.10), 1.07, 1.00, 0.036, n_seg=16, rot_xyz=(math.radians(-14.0), math.radians(14.0), 0.0))
        # Four hovering jagged dark obsidian splinters strictly on cardinal axes clear of prongs & rings
        for k in range(4):
            a = math.radians(k * 90.0)
            add_crystal_shard(
                bm_ice,
                (math.cos(a) * 0.44, math.sin(a) * 0.44, holo_z + 0.72),
                0.058,
                0.24,
                (math.radians(14.0), math.radians(-12.0), a),
            )

    # 5. Subtle floating upper capstone halo ring at Z=7.50 m (cleanly above spire tips at Z=7.16 m!)
    add_octa_ring(bm_metal, (0.0, 0.0, 7.50), 0.50, 0.42, 0.056, n_seg=16, rot_xyz=(0.0, 0.0, 0.0))

    prefix = "acad_sith" if sith else "acad_jedi"
    objs = [
        make_mesh_obj(f"{prefix}_pedestal", bm_stone, mats["corrupted_marble" if sith else "cold_marble"], smooth=False),
        make_mesh_obj(f"{prefix}_hearth_ice", bm_ice, mats["obsidian_ice" if sith else "glacial_ice"], smooth=False),
        make_mesh_obj(f"{prefix}_frame", bm_metal, mats["sith_metal" if sith else "jedi_bronze"], smooth=True),
        make_mesh_obj(f"{prefix}_trim", bm_accent, mats["jedi_bronze" if sith else "sith_metal"], smooth=False),
        make_mesh_obj(f"{prefix}_holocron_core", bm_holo, mats["sith_holo" if sith else "jedi_holo"], smooth=False),
    ]
    for o in objs:
        o.data.validate(verbose=True)
    return objs


# ============================================================================
# 7. QA Contact Sheets, Seamlessness Audit & Main Export
# ============================================================================

def _tile_seam_stats(arr: np.ndarray) -> tuple[float, float, float]:
    u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.float32)
    h_seam = float(np.mean(np.abs(u8[:, 0] - u8[:, -1])))
    v_seam = float(np.mean(np.abs(u8[0, :] - u8[-1, :])))
    internal = float(0.5 * (np.mean(np.abs(u8[:, 1:] - u8[:, :-1])) + np.mean(np.abs(u8[1:, :] - u8[:-1, :]))))
    return h_seam, v_seam, internal


def _write_contact_sheet(path: Path, tiles: list[np.ndarray], thumb: int = 512) -> None:
    rows = []
    for r in range(2):
        row_imgs = []
        for c in range(2):
            img = tiles[r * 2 + c]
            h, w, _ = img.shape
            step_y = max(1, h // thumb)
            step_x = max(1, w // thumb)
            sub = img[::step_y, ::step_x, :3][:thumb, :thumb, :]
            if sub.shape[0] < thumb or sub.shape[1] < thumb:
                # Upsample cleanly via nearest repeat for smaller 512px/256px tiles
                ry = max(1, thumb // sub.shape[0])
                rx = max(1, thumb // sub.shape[1])
                sub = np.repeat(np.repeat(sub, ry, axis=0), rx, axis=1)[:thumb, :thumb, :]
            row_imgs.append(sub)
        rows.append(np.concatenate(row_imgs, axis=1))
    save_png(path, np.concatenate(rows, axis=0))


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Wave 4A 262tel Polar Academy PBR GLBs inside worktree pack/.")
    ap.add_argument("--pack-dir", type=Path, required=True, help="Worktree pack directory (NEVER root pack/).")
    ap.add_argument("--qa-dir", type=Path, default=None, help="Optional QA contact sheet directory.")
    args = ap.parse_args(argv)

    pack_dir = args.pack_dir.resolve()
    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    print("[polar-academy 262tel] Generating 3951 BBY Old Republic PBR texture suite...")
    marble_alb, marble_nrm, marble_orm = build_cold_marble_pbr(1024, corrupted=False)
    corrupt_alb, corrupt_nrm, corrupt_orm = build_cold_marble_pbr(1024, corrupted=True)
    ice_alb, ice_nrm, ice_orm = build_glacial_ice_pbr(1024)
    obs_alb, obs_nrm, obs_orm = build_obsidian_ice_pbr(512)
    bronze_alb, bronze_nrm, bronze_orm = build_temple_metal_pbr(512, dark_sith=False)
    sith_m_alb, sith_m_nrm, sith_m_orm = build_temple_metal_pbr(512, dark_sith=True)
    jedi_h_alb, jedi_h_em = build_holocron_core_pbr(256, sith=False)
    sith_h_alb, sith_h_em = build_holocron_core_pbr(256, sith=True)
    louver_alb, louver_em = build_louver_glow_pbr(128)

    for stem, alb, nrm, orm in [
        ("cold_marble", marble_alb, marble_nrm, marble_orm),
        ("corrupted_marble", corrupt_alb, corrupt_nrm, corrupt_orm),
        ("glacial_ice", ice_alb, ice_nrm, ice_orm),
        ("obsidian_ice", obs_alb, obs_nrm, obs_orm),
        ("jedi_bronze", bronze_alb, bronze_nrm, bronze_orm),
        ("sith_metal", sith_m_alb, sith_m_nrm, sith_m_orm),
    ]:
        hs, vs, intr = _tile_seam_stats(alb)
        alb_std = float(np.std(alb * 255.0))
        nrm_min_z = int(np.min(np.rint(nrm[:, :, 2] * 255.0)))
        ao_min, ao_max = int(np.min(np.rint(orm[:, :, 0] * 255.0))), int(np.max(np.rint(orm[:, :, 0] * 255.0)))
        print(
            f"  {stem:18s} | alb_std={alb_std:4.1f} seam(H={hs:4.2f},V={vs:4.2f},int={intr:4.2f}) | "
            f"nrm minZ={nrm_min_z:3d} | AO=[{ao_min:3d}..{ao_max:3d}]"
        )
    print(
        f"  emissive_max       | jedi_holo={float(jedi_h_em.max()):.3f} "
        f"sith_holo={float(sith_h_em.max()):.3f} louver={float(louver_em.max()):.3f} (all <= 0.78)"
    )

    if args.qa_dir is not None:
        args.qa_dir.mkdir(parents=True, exist_ok=True)
        _write_contact_sheet(args.qa_dir / "acad_pbr_albedo_sheet.png", [marble_alb, corrupt_alb, ice_alb, bronze_alb])
        _write_contact_sheet(args.qa_dir / "acad_pbr_normal_sheet.png", [marble_nrm, corrupt_nrm, ice_nrm, bronze_nrm])

    with tempfile.TemporaryDirectory(prefix="pr_tel_acad_") as td:
        tmp = Path(td)

        def create_mats() -> dict[str, bpy.types.Material]:
            return {
                "cold_marble": make_pbr_mat("pr_acad_cold_marble", tmp, marble_alb, normal=marble_nrm, orm=marble_orm),
                "corrupted_marble": make_pbr_mat("pr_acad_corrupt_marble", tmp, corrupt_alb, normal=corrupt_nrm, orm=corrupt_orm),
                "glacial_ice": make_pbr_mat("pr_acad_glacial_ice", tmp, ice_alb, normal=ice_nrm, orm=ice_orm),
                "obsidian_ice": make_pbr_mat("pr_acad_obsidian_ice", tmp, obs_alb, normal=obs_nrm, orm=obs_orm),
                "jedi_bronze": make_pbr_mat("pr_acad_jedi_bronze", tmp, bronze_alb, normal=bronze_nrm, orm=bronze_orm),
                "sith_metal": make_pbr_mat("pr_acad_sith_metal", tmp, sith_m_alb, normal=sith_m_nrm, orm=sith_m_orm),
                "jedi_holo": make_pbr_mat(
                    "pr_acad_jedi_holo",
                    tmp,
                    jedi_h_alb,
                    emissive=jedi_h_em,
                    emissive_strength=0.72,
                    metallic=0.12,
                    roughness=0.18,
                    extras={"pulse_hz": 0.30, "emissive_boost": 0.72},
                ),
                "sith_holo": make_pbr_mat(
                    "pr_acad_sith_holo",
                    tmp,
                    sith_h_alb,
                    emissive=np.clip(sith_h_em, 0.0, 0.72),
                    emissive_strength=0.72,
                    metallic=0.14,
                    roughness=0.20,
                    extras={"pulse_hz": 0.24, "emissive_boost": 0.72},
                ),
                "louver_glow": make_pbr_mat(
                    "pr_acad_louver_glow",
                    tmp,
                    louver_alb,
                    emissive=louver_em,
                    emissive_strength=0.62,
                    metallic=0.08,
                    roughness=0.26,
                    extras={"pulse_hz": 0.20, "emissive_boost": 0.62},
                ),
            }

        exports = [
            ("pr_tel_acad_ice_column.glb", build_ice_column_scene),
            ("pr_tel_acad_court_rib.glb", lambda m: build_marble_rib_scene(m, total_height=4.00)),
            ("pr_tel_acad_marble_rib.glb", lambda m: build_marble_rib_scene(m, total_height=7.20)),
            ("pr_tel_acad_holocron_jedi.glb", lambda m: build_holocron_shrine_scene(m, sith=False)),
            ("pr_tel_acad_holocron_sith.glb", lambda m: build_holocron_shrine_scene(m, sith=True)),
        ]
        for fname, builder in exports:
            clear_scene()
            objs = builder(create_mats())
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            mb = out_path.stat().st_size / (1024.0 * 1024.0)
            print(
                f"[polar-academy 262tel] wrote {fname:32s} ({mb:5.2f} MB) | "
                f"size=({sx:.2f}, {sy:.2f}, {sz:.2f}) | "
                f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
                f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
            )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
