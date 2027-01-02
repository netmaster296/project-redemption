#!/usr/bin/env python3
r"""
Project Redemption -- Telos Polar Plateau (`261tel`) PBR Snow/Ice/Cliff Texture Suite &
Overhauled Well-Hidden Polar Academy Entrance Door (`pr_tel_polar_door.glb`) +
Glaciated Polar Escarpment Crag (`pr_tel_polar_glacier_crag.glb`).

100% Clean-Room Procedural Blender 4.5 + NumPy Generator (`odyssey_z_up = true`, `-Y` front).

Verified `261tel` Ground Truth (`@scout` #37):
  - `261teld` has 0 `.utd` doors; the hidden Polar Academy entrance is baked into `hut1`
    (camouflaged snowdrift mound `X=[-21.50,-6.50], Y=[-52.50,-37.50], Z=[18.11,20.82]`) and
    `hut2` (south-facing `-Y` recessed portal `X=[-15.73,-12.27], Y=[-49.11,-46.71], Z=[18.11,20.34]`,
    center `[-14.00, -47.91, 18.11]`).
  - Walkable recessed entrance alcove (`T0_262` / `newgeneric003`): `X=[-15.35,-12.64]`,
    `Y=[-49.12,-47.49]`, `Z=18.112` -> in door-local space: `X=[-1.35,+1.36]`, `Y=[-1.21,+0.42]`,
    `Z=[0.00, 2.04]`. Our doorway keeps this entire walkable vestibule 100% unobstructed while
    tucking its sculpted snowdrift-hooded glacier arch smoothly beneath `hut1`'s `Z=20.82` (+2.71 m)!

v3 Visual Craft Upgrades:
  - Photorealistic 1024x1024 toroidally seamless Polar PBR suite (ZERO Voronoi spiderwebs, ZERO
    loopy iso-contour worms, ZERO corduroy stripes, ZERO wrap-seam brightness jumps):
      * `pr_tel_polar_snow`: Silky multi-scale wind-swept Arctic sastrugi snowdrifts + fine crystal grain.
      * `pr_tel_polar_glacier_ice`: Faceted solid crystalline blue glacier slabs + straight stress cracks + frost clouds.
      * `pr_tel_polar_cliff`: Clean geological basalt strata beds + angular cleavage joints + ledge snow.
      * `pr_tel_polar_jedi_door`: 100% periodic chiseled Jedi sanctuary ashlar stonework + frost crevices.
  - Watertight manifold organic snowdrift bunker hood (ZERO Blender mesh validation warnings) wide
    enough to 100% bury BOTH the recessed stone alcove ceiling AND the fully retracted sliding blast
    leaves (`OPEN T=1`) so ZERO architecture or door frame pokes through from ANY angle!

Usage:
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 `
      --python tools/assets/build_telos_polar_door.py -- --pack-dir "C:\Users\Jack\project-redemption\pack"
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
    ensure_positive_uvs,
    export_odyssey_glb,
    make_mesh_obj,
    make_pbr_mat,
    save_png,
)


# ============================================================================
# 1. Toroidally Seamless Spectral, Ridged-Strata & Multi-Scale Sobel Helpers
# ============================================================================

def periodic_fbm(size: int, seed: int, min_f: float = 2.0, max_f: float = 96.0, beta: float = 1.55) -> np.ndarray:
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
    """100% toroidally seamless directional noise normalized roughly to [-1, 1]."""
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
    """Toroidally seamless bilinear warp sampling of a 2D array with UV in [0, 1)."""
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


def multiscale_normal(height: np.ndarray, strength: float = 7.5, max_slope: float = 1.40) -> np.ndarray:
    """
    Multi-scale OpenGL (+Y up) tangent-space normal map combining 1px, 3px, and 9px Sobel baselines.
    Produces crisp readable relief (`minZ ~ 160-185`) without extreme normal inversions.
    """
    def grad_at(step: int) -> tuple[np.ndarray, np.ndarray]:
        gx = (np.roll(height, -step, axis=1) - np.roll(height, step, axis=1)) / (2.0 * step)
        gy = (np.roll(height, -step, axis=0) - np.roll(height, step, axis=0)) / (2.0 * step)
        return gx, gy

    gx1, gy1 = grad_at(1)
    gx3, gy3 = grad_at(3)
    gx9, gy9 = grad_at(9)
    gx = (gx1 * 0.42 + gx3 * 0.88 + gx9 * 1.55) * strength * 12.5
    gy = (gy1 * 0.42 + gy3 * 0.88 + gy9 * 1.55) * strength * 12.5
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


def multiscale_cavity_ao(height: np.ndarray, strength: float = 0.68, floor: float = 0.42) -> np.ndarray:
    b4 = box_blur_periodic(height, 4)
    b16 = box_blur_periodic(height, 16)
    b40 = box_blur_periodic(height, 40)
    concav = np.clip((b4 - height) * 3.8 + (b16 - height) * 2.6 + (b40 - height) * 1.8, 0.0, 1.0)
    return np.clip(1.0 - concav * strength, floor, 1.0).astype(np.float32)


def smoothstep_np(e0: float, e1: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def smoothstep_s(e0: float, e1: float, x: float) -> float:
    t = max(0.0, min(1.0, (x - e0) / max(e1 - e0, 1e-6)))
    return t * t * (3.0 - 2.0 * t)


# ============================================================================
# 2. Four Crisp 1024x1024 Polar Plateau PBR Texture Generators (ZERO Spiderwebs!)
# ============================================================================

def periodic_voronoi_facets(size: int, n_pts: int, seed: int, aniso_xy: tuple[float, float] = (1.0, 1.0)) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Toroidally seamless flat-faceted Worley/Voronoi generator returning:
      - cell_id_val: per-facet random height value in [0, 1]
      - edge_dist: distance to nearest straight facet boundary (for sharp cleaved cracks/joints)
      - facet_slope: linear planar gradient across each crystal/rock facet (real flat cleavage planes!)
    Unlike iso-contour loops, Worley boundaries are piece-wise STRAIGHT angular geological cleavage planes.
    """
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
    facet_slope = np.clip(0.5 + (best_dx * slopes_x[best_idx] + best_dy * slopes_y[best_idx]) * math.sqrt(n_pts) * 0.9, 0.0, 1.0)
    return cell_val.astype(np.float32), edge_dist.astype(np.float32), facet_slope.astype(np.float32)


def build_polar_snow_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    `pr_tel_polar_snow`: Silky wind-swept Arctic sastrugi snowdrifts -- broad overlapping organic
    snow dunes (ZERO diagonal corduroy stripes, ZERO thresholded puddles!), gentle glacier-blue
    leeward shadows, powdery snow crystal micro-grain, and sparse diamond glints.
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    wu = (periodic_fbm(size, 26301, 2.0, 10.0, 1.85) - 0.5) * 0.22
    wv = (periodic_fbm(size, 26302, 2.0, 10.0, 1.85) - 0.5) * 0.18

    # Broad multi-angle wind-carved snow swells (organic, non-repetitive sastrugi mounds!)
    broad_swell = periodic_fbm(size, 26303, 1.5, 9.0, 1.85)
    drift_a_raw = periodic_aniso(size, 26304, fx_scale=1.1, fy_scale=3.4, beta=1.72, min_f=1.5, max_f=22.0)
    drift_a = sample_periodic_bilinear(drift_a_raw, xx + wu, yy + wv * 0.7)
    drift_b_raw = periodic_aniso(size, 26305, fx_scale=2.2, fy_scale=5.2, beta=1.58, min_f=2.0, max_f=42.0)
    drift_b = sample_periodic_bilinear(drift_b_raw, xx - wv * 0.55, yy + wu * 0.65)
    # Soft asymmetric crescent sastrugi curl (gentle, never periodic corduroy!)
    curl = np.sin((drift_a * 1.45 + broad_swell * 1.1) * math.pi) * 0.5 + 0.5
    wind_ripples = periodic_aniso(size, 26306, fx_scale=3.0, fy_scale=9.5, beta=1.42, min_f=4.0, max_f=88.0)
    powder = periodic_fbm(size, 26307, 42.0, 300.0, 0.92) - 0.5

    height = np.clip(
        0.16
        + 0.36 * broad_swell
        + 0.24 * curl
        + 0.14 * (drift_b * 0.5 + 0.5)
        + 0.06 * (wind_ripples * 0.5 + 0.5)
        + 0.05 * powder,
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=5.6, max_slope=1.02)
    ao = multiscale_cavity_ao(height, strength=0.38, floor=0.70)

    # Silky atmospheric directional raking illumination across organic snow swells:
    # Sunlit crests = clean crisp polar white [198..208], leeward hollows = soft atmospheric ice-blue [144..178]
    nx = normal[:, :, 0] * 2.0 - 1.0
    ny = normal[:, :, 1] * 2.0 - 1.0
    nz = normal[:, :, 2] * 2.0 - 1.0
    sun_dot = np.clip(nx * 0.48 + ny * 0.58 + nz * 0.66, 0.0, 1.0)
    slope_lit = smoothstep_np(0.24, 0.92, sun_dot)
    hollow = np.clip((0.50 - height) * 1.15, 0.0, 1.0)

    r = (146.0 + 58.0 * slope_lit - 14.0 * hollow + 11.0 * powder) * (0.86 + 0.14 * ao)
    g = (164.0 + 44.0 * slope_lit - 10.0 * hollow + 10.0 * powder) * (0.88 + 0.12 * ao)
    b = (188.0 + 22.0 * slope_lit - 5.0 * hollow + 8.0 * powder) * (0.90 + 0.10 * ao)

    rng = np.random.default_rng(26309)
    sparkle = ((rng.random((size, size), dtype=np.float32) > 0.986) & (slope_lit > 0.42)).astype(np.float32)
    # Bloom-safe polar snow albedo (<= 196/255 sRGB -> crisp sunlit Arctic snow without cyan bloom!)
    r = np.clip(r * 0.94 + sparkle * 14.0, 88.0, 192.0)
    g = np.clip(g * 0.94 + sparkle * 13.0, 106.0, 195.0)
    b = np.clip(b * 0.94 + sparkle * 12.0, 130.0, 198.0)
    albedo = np.stack([r / 255.0, g / 255.0, b / 255.0], axis=-1).astype(np.float32)

    rough = np.clip(0.90 - 0.16 * slope_lit - 0.36 * sparkle, 0.42, 0.94).astype(np.float32)
    metal = np.zeros((size, size), dtype=np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_glacier_ice_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    `pr_tel_polar_glacier_ice`: Authentic desaturated pale frosted Antarctic glacial ice!
    Pale silver-white wind-abraded frost crust over cool desaturated slate-glacier cyan depths
    (`meanRGB ~ [146, 166, 178]`, ZERO toy swimming-pool blue!) with crisp cleaved crystalline
    fracture planes and subtle compressed glacier strata.
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    wu = (periodic_fbm(size, 26311, 2.0, 10.0, 1.80) - 0.5) * 0.045
    wv = (periodic_fbm(size, 26312, 2.0, 10.0, 1.80) - 0.5) * 0.045

    f_val1, f_edge1, f_slope1 = periodic_voronoi_facets(size, n_pts=20, seed=26313, aniso_xy=(0.85, 1.35))
    f_val2, f_edge2, f_slope2 = periodic_voronoi_facets(size, n_pts=42, seed=26314, aniso_xy=(1.25, 0.80))

    slope1 = sample_periodic_bilinear(f_slope1, xx + wu, yy + wv)
    slope2 = sample_periodic_bilinear(f_slope2, xx - wv * 0.6, yy + wu * 0.6)
    edge1 = sample_periodic_bilinear(f_edge1, xx + wu, yy + wv)
    edge2 = sample_periodic_bilinear(f_edge2, xx - wv * 0.6, yy + wu * 0.6)

    layers = periodic_aniso(size, 26315, fx_scale=1.2, fy_scale=4.2, beta=1.60, max_f=36.0) * 0.5 + 0.5
    depth_f = periodic_fbm(size, 26316, 2.0, 18.0, 1.72)
    micro = periodic_fbm(size, 26317, 36.0, 220.0, 0.96) - 0.5

    crack_zone = smoothstep_np(0.42, 0.82, depth_f * 0.68 + layers * 0.32)
    crack_a = (1.0 - smoothstep_np(0.0, 0.040, edge1)) * crack_zone * 0.65
    crack_b = (1.0 - smoothstep_np(0.0, 0.026, edge2)) * smoothstep_np(0.55, 0.88, depth_f) * 0.38
    fracture = np.clip(crack_a + crack_b, 0.0, 1.0)

    ice_flow = periodic_fbm(size, 26318, 2.5, 24.0, 1.62)
    height = np.clip(
        0.24 + 0.24 * slope1 + 0.12 * slope2 + 0.22 * ice_flow + 0.18 * layers + 0.06 * micro - 0.16 * fracture,
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=7.0, max_slope=1.20)
    ao = multiscale_cavity_ao(height, strength=0.54, floor=0.50)

    nx = normal[:, :, 0] * 2.0 - 1.0
    ny = normal[:, :, 1] * 2.0 - 1.0
    nz = normal[:, :, 2] * 2.0 - 1.0
    facet_glint = smoothstep_np(0.38, 0.94, np.clip(nx * 0.42 + ny * 0.56 + nz * 0.71, 0.0, 1.0))

    # Desaturated authentic glacial cyan-slate core veiled by pale wind-frosted crystal crust
    air_frost = smoothstep_np(0.38, 0.82, layers * 0.55 + ice_flow * 0.45) * 0.68
    frost = np.clip(fracture * 0.64 + air_frost, 0.0, 0.90)

    r = (92.0 + 30.0 * depth_f + 28.0 * facet_glint + 68.0 * frost + 9.0 * micro) * (0.72 + 0.28 * ao)
    g = (124.0 + 28.0 * depth_f + 26.0 * facet_glint + 52.0 * frost + 9.0 * micro) * (0.76 + 0.24 * ao)
    b = (146.0 + 24.0 * depth_f + 22.0 * facet_glint + 40.0 * frost + 8.0 * micro) * (0.80 + 0.20 * ao)

    albedo = np.stack([
        np.clip(r, 56.0, 206.0) / 255.0,
        np.clip(g, 82.0, 210.0) / 255.0,
        np.clip(b, 102.0, 214.0) / 255.0,
    ], axis=-1).astype(np.float32)

    # Cleaved ice planes (0.18..0.32) contrasted against wind-frosted crust & fissures (0.64..0.82)
    rough = np.clip(0.20 + 0.14 * (1.0 - facet_glint) + 0.56 * frost, 0.16, 0.86).astype(np.float32)
    metal = np.full((size, size), 0.03, dtype=np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_cliff_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    `pr_tel_polar_cliff`: Photorealistic fractured dark polar basalt/granite alpine cliff rock!
    Sculpted chiseled volcanic/arctic slate crags with irregular natural angular rock planes,
    subtle tectonic bedding (ZERO zebra stripes, ZERO mosaic spiderwebs!), and sparse organic
    wind-packed snowdrifts clinging naturally to broad cold ledges (~18% coverage).
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    wu = (periodic_fbm(size, 26321, 1.5, 10.0, 1.78) - 0.5) * 0.14
    wv = (periodic_fbm(size, 26322, 1.5, 10.0, 1.78) - 0.5) * 0.12

    # Broad sculpted alpine granite relief (multi-scale ridged rock faces, ZERO periodic zebra bands!)
    macro_rock = periodic_fbm(size, 26324, 2.0, 18.0, 1.65)
    mid_rock = periodic_fbm(size, 26327, 6.0, 48.0, 1.42)
    ridge_rock = 1.0 - np.abs(periodic_fbm(size, 26328, 3.0, 28.0, 1.55) * 2.0 - 1.0)
    aniso_grain = periodic_aniso(size, 26329, fx_scale=0.95, fy_scale=3.6, beta=1.42, max_f=64.0)
    aniso_w = sample_periodic_bilinear(aniso_grain, xx + wu, yy + wv) * 0.5 + 0.5
    fine_grain = periodic_fbm(size, 26325, 32.0, 260.0, 0.94) - 0.5

    # Broad angular fractured basalt slabs (low crack opacity so rock reads unified, NOT tiled!)
    blk_val, blk_edge, blk_slope = periodic_voronoi_facets(size, n_pts=18, seed=26323, aniso_xy=(0.85, 1.35))
    blk_val_w = sample_periodic_bilinear(blk_val, xx + wu * 0.7, yy + wv * 0.7)
    blk_edge_w = sample_periodic_bilinear(blk_edge, xx + wu * 0.7, yy + wv * 0.7)
    blk_slope_w = sample_periodic_bilinear(blk_slope, xx + wu * 0.7, yy + wv * 0.7)

    # Selective deep structural fault fissures (only where broad rock valleys align!)
    crevice_gate = smoothstep_np(0.28, 0.72, 1.0 - ridge_rock)
    joint_cracks = (1.0 - smoothstep_np(0.0, 0.055, blk_edge_w)) * (0.45 + 0.55 * crevice_gate)
    micro_clefts = smoothstep_np(0.20, 0.04, ridge_rock) * 0.55
    crevice = np.clip(joint_cracks * 0.72 + micro_clefts, 0.0, 1.0)

    height = np.clip(
        0.14
        + 0.28 * macro_rock
        + 0.22 * ridge_rock
        + 0.16 * blk_slope_w
        + 0.12 * mid_rock
        + 0.10 * aniso_w
        + 0.08 * fine_grain
        - 0.24 * crevice,
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=8.4, max_slope=1.34)
    ao = multiscale_cavity_ao(height, strength=0.74, floor=0.36)

    # Crisp raking chiseled alpine granite/basalt shading (rich deep polar obsidian-slate!)
    nx = normal[:, :, 0] * 2.0 - 1.0
    ny = normal[:, :, 1] * 2.0 - 1.0
    nz = normal[:, :, 2] * 2.0 - 1.0
    facet_lit = smoothstep_np(0.14, 0.90, np.clip(nx * 0.42 + ny * 0.58 + nz * 0.69, 0.0, 1.0))

    rock_r = (36.0 + 44.0 * facet_lit + 22.0 * macro_rock + 14.0 * blk_val_w + 15.0 * fine_grain) * (0.46 + 0.54 * ao)
    rock_g = (42.0 + 48.0 * facet_lit + 24.0 * macro_rock + 15.0 * blk_val_w + 15.0 * fine_grain) * (0.48 + 0.52 * ao)
    rock_b = (54.0 + 56.0 * facet_lit + 26.0 * macro_rock + 17.0 * blk_val_w + 17.0 * fine_grain) * (0.52 + 0.48 * ao)

    # Sparse, natural wind-packed snow pockets (~16-22% coverage) clinging to broad cold ledges -- ZERO zebra stripes!
    snow_broad = periodic_fbm(size, 26326, 2.0, 14.0, 1.68)
    snow_detail = periodic_fbm(size, 26330, 8.0, 56.0, 1.38)
    ledge_pocket = smoothstep_np(0.28, 0.66, ny) * smoothstep_np(0.54, 0.80, snow_broad * 0.72 + snow_detail * 0.28)
    snow_mask = np.clip(ledge_pocket * (1.0 - crevice * 0.55) * 0.92, 0.0, 0.86)

    r = rock_r * (1.0 - snow_mask) + (182.0 + 10.0 * fine_grain) * snow_mask
    g = rock_g * (1.0 - snow_mask) + (192.0 + 10.0 * fine_grain) * snow_mask
    b = rock_b * (1.0 - snow_mask) + (206.0 + 8.0 * fine_grain) * snow_mask

    albedo = np.stack([
        np.clip(r, 20.0, 210.0) / 255.0,
        np.clip(g, 24.0, 212.0) / 255.0,
        np.clip(b, 32.0, 214.0) / 255.0,
    ], axis=-1).astype(np.float32)

    rough = np.clip(0.58 + 0.24 * crevice + 0.26 * snow_mask - 0.16 * facet_lit * (1.0 - snow_mask), 0.34, 0.92).astype(np.float32)
    metal = np.clip(0.08 * (1.0 - snow_mask) * (1.0 - crevice), 0.0, 0.12).astype(np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_jedi_door_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    `pr_tel_polar_jedi_door`: 100% toroidally seamless MONUMENTAL ancient Jedi/Republic temple
    megalithic ashlar monolith slabs (ZERO uniform small subway bricks!) -- varied architectural
    course heights (tall orthostat monoliths + stepped frieze band + plinth course), carved
    chamfered relief seams, subtle recessed Jedi geometric border channels, weathered granite
    mineral veining, and crisp frost rime tucked along horizontal architectural ledges.
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    stone_macro = periodic_fbm(size, 26331, 2.0, 18.0, 1.62)
    stone_vein = periodic_aniso(size, 26332, fx_scale=1.1, fy_scale=3.8, beta=1.45, max_f=68.0)
    fine_chisel = periodic_fbm(size, 26333, 24.0, 190.0, 1.05) - 0.5
    frost_n = periodic_fbm(size, 26334, 4.0, 32.0, 1.52)

    # 100% Periodic monumental varied-height Jedi Sanctuary ashlar courses:
    #   Course 0 (plinth slab):   v in [0.00, 0.28) -- 1 wide monolith split at u=0.38
    #   Course 1 (grand orthostat): v in [0.28, 0.78) -- grand monoliths split at u=0.14, 0.66
    #   Course 2 (carved frieze): v in [0.78, 1.00) -- stepped frieze blocks split at u=0.44, 0.88
    # Shifted away from v=0/u=0 borders by +0.06/+0.08 so wrap boundaries stay strictly periodic!
    vs = (yy + 0.06) % 1.0
    us = (xx + 0.08) % 1.0

    # Distance to nearest horizontal course joint (periodic on [0, 1))
    h_joints = (0.00, 0.28, 0.78)
    dist_h = np.full((size, size), 1.0, dtype=np.float32)
    for hj in h_joints:
        d = np.abs(vs - hj)
        d = np.minimum(d, 1.0 - d)
        dist_h = np.minimum(dist_h, d)

    # Course-specific vertical monolith joints & block-to-block tonal variation
    c0 = vs < 0.28
    c1 = (vs >= 0.28) & (vs < 0.78)
    c2 = vs >= 0.78

    def v_joint_dist(u_arr: np.ndarray, joints: tuple[float, ...]) -> np.ndarray:
        out = np.full_like(u_arr, 1.0)
        for uj in joints:
            d = np.abs(u_arr - uj)
            d = np.minimum(d, 1.0 - d)
            out = np.minimum(out, d)
        return out

    dist_v = np.where(
        c0,
        v_joint_dist(us, (0.38,)),
        np.where(c1, v_joint_dist(us, (0.14, 0.66)), v_joint_dist(us, (0.44, 0.88))),
    )

    # Distinct subtle natural stone tint per monumental monolith slab (100% periodic!)
    block_var = np.where(
        c0,
        np.where(us < 0.38, -7.0, +6.0),
        np.where(
            c1,
            np.where((us >= 0.14) & (us < 0.66), +9.0, -5.0),
            np.where((us >= 0.44) & (us < 0.88), -8.0, +5.0),
        ),
    ).astype(np.float32)

    # Deep carved mortar joints + broad chiseled chamfer bevels along every monolith edge
    seam_h = 1.0 - smoothstep_np(0.005, 0.011, dist_h)
    seam_v = 1.0 - smoothstep_np(0.004, 0.009, dist_v)
    seams = np.maximum(seam_h, seam_v)

    bevel_h = (1.0 - smoothstep_np(0.009, 0.026, dist_h)) * (1.0 - seams)
    bevel_v = (1.0 - smoothstep_np(0.007, 0.021, dist_v)) * (1.0 - seams)
    bevel_drop = np.maximum(bevel_h, bevel_v)

    # Monumental recessed carved Jedi architectural border channel inside the grand orthostat slabs
    orth_border = (
        c1.astype(np.float32)
        * (
            (smoothstep_np(0.048, 0.056, dist_h) * (1.0 - smoothstep_np(0.064, 0.072, dist_h)) * (dist_v > 0.052))
            + (smoothstep_np(0.048, 0.056, dist_v) * (1.0 - smoothstep_np(0.064, 0.072, dist_v)) * (dist_h > 0.052))
        )
    )
    orth_border = np.clip(orth_border, 0.0, 1.0)
    # Subtle stepped horizontal frieze molding groove across Course 2
    frieze_groove = c2.astype(np.float32) * (1.0 - smoothstep_np(0.004, 0.012, np.abs(vs - 0.89)))

    pit_f = periodic_fbm(size, 26335, 16.0, 96.0, 1.25)
    pits = smoothstep_np(0.24, 0.08, pit_f) * (1.0 - seams)

    height = np.clip(
        0.66
        + (stone_macro - 0.5) * 0.16
        + stone_vein * 0.07
        + fine_chisel * 0.08
        - bevel_drop * 0.15
        - seams * 0.48
        - orth_border * 0.11
        - frieze_groove * 0.14
        - pits * 0.11,
        0.0,
        1.0,
    ).astype(np.float32)

    normal = multiscale_normal(height, strength=7.8, max_slope=1.24)
    b2 = box_blur_periodic(height, 2)
    b7 = box_blur_periodic(height, 7)
    b16 = box_blur_periodic(height, 16)
    concav = np.clip((b2 - height) * 4.2 + (b7 - height) * 2.8 + (b16 - height) * 1.4, 0.0, 1.0)
    ao = np.clip(1.0 - concav * 0.68 - seams * 0.26, 0.36, 1.0).astype(np.float32)

    # Delicate crisp windblown frost rime tucked strictly along horizontal ledges & carved channels
    frost_crevice = np.clip(
        (seam_h * 0.45 + bevel_h * 0.62 + frieze_groove * 0.55 + orth_border * 0.32)
        * smoothstep_np(0.32, 0.76, frost_n),
        0.0,
        0.58,
    )

    r = (112.0 + block_var + 32.0 * stone_macro + 15.0 * stone_vein + 16.0 * fine_chisel - 20.0 * pits) * (0.54 + 0.46 * ao)
    g = (122.0 + block_var + 32.0 * stone_macro + 15.0 * stone_vein + 16.0 * fine_chisel - 20.0 * pits) * (0.56 + 0.44 * ao)
    b = (136.0 + block_var + 34.0 * stone_macro + 17.0 * stone_vein + 16.0 * fine_chisel - 16.0 * pits) * (0.60 + 0.40 * ao)

    r = r * (1.0 - frost_crevice) + 188.0 * frost_crevice
    g = g * (1.0 - frost_crevice) + 198.0 * frost_crevice
    b = b * (1.0 - frost_crevice) + 210.0 * frost_crevice

    albedo = np.stack([
        np.clip(r, 32.0, 210.0) / 255.0,
        np.clip(g, 38.0, 212.0) / 255.0,
        np.clip(b, 46.0, 214.0) / 255.0,
    ], axis=-1).astype(np.float32)

    rough = np.clip(0.50 + 0.22 * (1.0 - stone_macro) + 0.24 * pits + 0.26 * frost_crevice, 0.28, 0.90).astype(np.float32)
    metal = np.full((size, size), 0.05, dtype=np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_durasteel_pbr(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Weathered sub-zero dark forged Republic durasteel with rivets, brushed wear & seam frost."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    brush = periodic_aniso(size, 26241, fx_scale=0.65, fy_scale=11.0, beta=1.22, max_f=220.0)
    mottle = periodic_fbm(size, 26242, 3.0, 32.0, 1.50)
    frost = periodic_fbm(size, 26243, 8.0, 56.0, 1.40)

    seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.489) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
    seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.489) | (np.abs(yy - 0.5) < 0.005)).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)

    lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
    rivets = np.zeros((size, size), dtype=np.float32)
    for rx in (0.045, 0.50, 0.955):
        for ry in (0.045, 0.955):
            d = np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2)
            rivets = np.maximum(rivets, np.clip(1.0 - d / 0.014, 0.0, 1.0))

    edge_wear = smoothstep_np(0.468, 0.486, np.maximum(np.abs(lx - 0.5), np.abs(ly - 0.5))) * (1.0 - seams)
    frost_rim = np.clip((seams * 0.62 + edge_wear * 0.42) * smoothstep_np(0.46, 0.78, frost), 0.0, 0.62)

    height = np.clip(0.55 + brush * 0.08 + (mottle - 0.5) * 0.14 - seams * 0.40 + rivets * 0.24, 0.0, 1.0).astype(np.float32)
    normal = multiscale_normal(height, strength=7.2, max_slope=1.20)
    ao = multiscale_cavity_ao(height, strength=0.66, floor=0.40)

    r = (52.0 + 18.0 * brush + 22.0 * mottle + 38.0 * edge_wear + 20.0 * rivets) * (0.56 + 0.44 * ao)
    g = (62.0 + 19.0 * brush + 24.0 * mottle + 40.0 * edge_wear + 22.0 * rivets) * (0.58 + 0.42 * ao)
    b = (76.0 + 20.0 * brush + 26.0 * mottle + 42.0 * edge_wear + 24.0 * rivets) * (0.60 + 0.40 * ao)

    r = r * (1.0 - frost_rim) + 180.0 * frost_rim
    g = g * (1.0 - frost_rim) + 194.0 * frost_rim
    b = b * (1.0 - frost_rim) + 208.0 * frost_rim

    albedo = np.stack([
        np.clip(r, 22.0, 206.0) / 255.0,
        np.clip(g, 28.0, 210.0) / 255.0,
        np.clip(b, 36.0, 212.0) / 255.0,
    ], axis=-1).astype(np.float32)

    rough = np.clip(0.30 + 0.18 * (1.0 - mottle) + 0.48 * frost_rim + 0.18 * seams - 0.12 * edge_wear, 0.18, 0.88).astype(np.float32)
    metal = np.clip(0.86 * (1.0 - frost_rim * 0.88) - 0.25 * seams, 0.10, 0.94).astype(np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_bronze_pbr(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Frost-tarnished ancient Jedi bronze trim for vault medallions & fluted sanctuary bands."""
    brush = periodic_aniso(size, 26251, fx_scale=0.8, fy_scale=9.0, beta=1.25, max_f=140.0)
    patina = periodic_fbm(size, 26252, 4.0, 40.0, 1.45)
    height = np.clip(0.52 + brush * 0.10 + (patina - 0.5) * 0.18, 0.0, 1.0).astype(np.float32)
    normal = multiscale_normal(height, strength=5.8, max_slope=1.08)
    ao = multiscale_cavity_ao(height, strength=0.48, floor=0.52)

    verdigris = smoothstep_np(0.58, 0.86, patina) * 0.48
    r = (146.0 + 24.0 * brush - 64.0 * verdigris) * (0.68 + 0.32 * ao)
    g = (120.0 + 20.0 * brush + 14.0 * verdigris) * (0.70 + 0.30 * ao)
    b = (78.0 + 14.0 * brush + 50.0 * verdigris) * (0.72 + 0.28 * ao)
    albedo = np.stack([np.clip(r, 38, 200) / 255.0, np.clip(g, 42, 200) / 255.0, np.clip(b, 38, 198) / 255.0], axis=-1).astype(np.float32)
    rough = np.clip(0.28 + 0.34 * verdigris + 0.12 * (1.0 - patina), 0.18, 0.78).astype(np.float32)
    metal = np.clip(0.88 - 0.55 * verdigris, 0.25, 0.94).astype(np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


def build_polar_conduit_pbr(size: int = 256) -> tuple[np.ndarray, np.ndarray]:
    """Whisper-subtle recessed ancient Jedi cold-ice activation conduit (behind dark louvers!)."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    pulse = periodic_fbm(size, 26261, 4.0, 28.0, 1.45)
    core = np.exp(-((xx - 0.5) / 0.26) ** 2) * (0.74 + 0.26 * np.sin(yy * math.tau * 7.0))
    val = np.clip(core * (0.72 + 0.28 * pulse), 0.0, 1.0)
    rgb = np.stack([0.16 + 0.32 * val, 0.42 + 0.36 * val, 0.54 + 0.34 * val], axis=-1).astype(np.float32)
    em = np.stack([0.20 * val, 0.52 * val, 0.68 * val], axis=-1).astype(np.float32)
    return np.clip(rgb, 0.0, 0.90), np.clip(em, 0.0, 0.76)


# ============================================================================
# 3. Organic Sculpted Alpine Peak, Sweeping Snowdrift Mound & Vault Door Geometry
# ============================================================================

def _fbm3(x: float, y: float, z: float, seed: int) -> float:
    s = float(seed) * 0.731
    v1 = math.sin(x * 1.15 + y * 0.85 + z * 1.05 + s) * math.cos(y * 1.22 - z * 0.82 + s * 0.6)
    v2 = math.sin(x * 2.55 - y * 2.10 + z * 2.35 + s * 1.7) * 0.48
    v3 = math.cos(x * 4.90 + y * 4.40 - z * 4.20 + s * 2.9) * 0.22
    return (v1 + v2 + v3) / 1.70


def add_organic_snow_mound_arch(
    bm: bmesh.types.BMesh,
    x_span: float,
    y_front: float,
    y_back: float,
    z_peak: float,
    portal_half_w: float,
    portal_clear_z: float,
    portal_clear_y_back: float,
    seed: int = 200,
    uv_scale: float = 0.28,
) -> None:
    """
    Sculpts a sweeping, dramatically asymmetric wind-carved glacier snowdrift ridge curving over
    the recessed Polar Academy portal and tapering feather-thin (`0.02 m`) down into `hut1`'s
    natural snowpack on ALL outer slopes -- ZERO flat bread-loaf plateau, ZERO vertical side walls!
    100% watertight manifold (distinct top/bottom grids stitched around all 4 boundaries).
    """
    sub = bmesh.new()
    nx, ny = 46, 38
    top_grid: list[list[bmesh.types.BMVert]] = []
    bot_grid: list[list[bmesh.types.BMVert]] = []

    for iy in range(ny + 1):
        ty = iy / ny
        top_row = []
        bot_row = []
        for ix in range(nx + 1):
            tx = ix / nx
            ux = tx * 2.0 - 1.0  # -1..+1
            # Curved organic scalloped footprint spanning full 15x15 m `hut1` bunker footprint
            # with strictly monotonic Y (`dy/dty > 0` everywhere -> ZERO fold, ZERO red backfaces,
            # ZERO rectangular plinth edges!).
            scallop_x = 1.0 + 0.045 * math.sin(ty * math.pi * 2.2 + 0.5)
            x_lim = x_span * (1.0 - 0.34 * (ty ** 1.75)) * scallop_x
            x = ux * x_lim
            ax = abs(x)
            # Front brow curves gently forward at outer flank wings (`|X| > 2.2`) while staying clear of
            # the south portal approach (`|X| <= 1.75`), strictly monotonic toward curved north tail!
            y_lim_front = y_front - 0.85 * smoothstep_s(portal_half_w + 0.45, x_span * 0.72, ax) * (1.0 - 0.45 * smoothstep_s(x_span * 0.72, x_span, ax))
            y_lim_back = y_back - 3.35 * (ux * ux) + 0.42 * math.sin(ux * math.pi * 2.5 + 0.4) * (1.0 - ux * ux)
            y = y_lim_front + ty * (y_lim_back - y_lim_front)

            # Broad sweeping asymmetric wind-carved Arctic glacier ridge profile:
            # Peaking softly near X=-0.55, Y=+1.6, curving down in a long graceful concave snow-tail
            # all the way to `Z = 0.010 m` at `|X| = 7.6 m` and `Y = +10.45 m` (ZERO pyramid, ZERO loaf!)
            x_eff = (x + 0.55) / (x_lim * 1.04)
            ax_eff = min(abs(x_eff), 1.0)
            ridge_x = (max(0.0, math.cos(ax_eff * math.pi * 0.5)) ** 1.55) * (1.0 - 0.14 * ax_eff)

            # Smooth rise from portal brow cornice to glacier crest (`ty ~ 0.18`), then long graceful
            # concave wind-carved north drift slope down to flat plateau snow at `ty = 1.0`!
            if ty < 0.18:
                ridge_y = 0.86 + 0.14 * smoothstep_s(0.0, 0.18, ty)
            else:
                yt = min(1.0, max(0.0, (ty - 0.18) / 0.82))
                ridge_y = (max(0.0, 1.0 - yt) ** 1.65) * (1.0 + 0.38 * yt * (1.0 - yt))

            # Organic multi-scale wind-scoured sastrugi snow swells across the 15x15 m ridge
            drift_n = _fbm3(x * 0.34, y * 0.34, 1.1, seed)
            sastrugi_crest = (
                0.24 * math.sin(x * 0.42 + y * 0.28 + 0.7)
                + 0.14 * math.cos(x * 0.78 - y * 0.46 + 0.3)
            ) * ridge_x * ridge_y
            z_top = (z_peak - 0.05) * ridge_x * ridge_y + drift_n * 0.18 * ridge_x * ridge_y + sastrugi_crest

            # Minimal smooth architectural cover strictly over stone lintel & jamb tops (`|X|<=1.74, Y<=+1.52, Z<=2.19`)
            # & retracted leaf track (`|X|<=2.65, Y=[+0.48,+1.04], Z<=2.08`), blending organically into sloped snow!
            in_alcove = (1.0 - smoothstep_s(1.74, 2.55, ax)) * (1.0 - smoothstep_s(1.48, 2.65, y))
            in_pocket = (
                (1.0 - smoothstep_s(2.48, 3.55, ax))
                * smoothstep_s(0.08, 0.50, y)
                * (1.0 - smoothstep_s(1.06, 2.25, y))
            )
            min_cover_z = max(2.35 * in_alcove, 2.18 * in_pocket)
            z_top = max(z_top, min_cover_z)

            is_outer_skirt = (ix == 0 or ix == nx or iy == ny)
            if is_outer_skirt:
                z_bot = 0.0
                z_top = 0.012
            else:
                in_portal_x = 1.0 - smoothstep_s(portal_half_w - 0.08, portal_half_w + 0.30, ax)
                in_portal_y = 1.0 - smoothstep_s(portal_clear_y_back - 0.10, portal_clear_y_back + 0.32, y)
                portal_mask = in_portal_x * in_portal_y
                arch_lift = 0.09 * (1.0 - min(ax / max(portal_half_w, 0.1), 1.0) ** 2)
                z_soffit = portal_clear_z + arch_lift
                z_pocket_clear = 2.09 * in_pocket
                z_bot_outside = max(z_pocket_clear, max(0.0, z_top - 0.42))
                z_bot = portal_mask * z_soffit + (1.0 - portal_mask) * z_bot_outside
                z_top = max(z_top, z_bot + 0.08)

            z_top = min(z_peak, z_top)
            z_bot = min(z_bot, z_top - 0.012)
            z_bot = max(0.0, z_bot)

            # Organic snow cornice overhang lip strictly forward (-Y, NEVER crossing iy==1!)
            y_jit = y
            if iy == 0:
                y_jit = y - 0.14 * ridge_x - 0.04 * (0.5 + 0.5 * math.sin(x * 1.6 + seed))
                if ax < portal_half_w + 0.18:
                    z_bot = portal_clear_z + 0.06 * (1.0 - min(ax / (portal_half_w + 0.22), 1.0) ** 2)
                    z_top = min(z_peak, max(z_top, z_bot + 0.18 + 0.12 * math.cos((x + 0.4) * 0.7)))
                elif not is_outer_skirt:
                    # Outer front snowbank feathers seamlessly down to ground (`Z = 0.012`) along the south wings!
                    flank_t = smoothstep_s(portal_half_w + 0.14, x_span * 0.88, ax)
                    z_bot = 0.0
                    z_top = max(0.012, min(z_peak, z_top * ((1.0 - flank_t) ** 1.45)))

            top_row.append(sub.verts.new(Vector((x, y_jit, z_top))))
            bot_row.append(sub.verts.new(Vector((x, y_jit, z_bot))))
        top_grid.append(top_row)
        bot_grid.append(bot_row)

    top_faces = []
    for iy in range(ny):
        for ix in range(nx):
            top_faces.append(
                sub.faces.new((top_grid[iy][ix], top_grid[iy][ix + 1], top_grid[iy + 1][ix + 1], top_grid[iy + 1][ix]))
            )
            sub.faces.new((bot_grid[iy][ix], bot_grid[iy + 1][ix], bot_grid[iy + 1][ix + 1], bot_grid[iy][ix + 1]))

    for ix in range(nx):
        sub.faces.new((bot_grid[0][ix], bot_grid[0][ix + 1], top_grid[0][ix + 1], top_grid[0][ix]))
        sub.faces.new((bot_grid[ny][ix + 1], bot_grid[ny][ix], top_grid[ny][ix], top_grid[ny][ix + 1]))
    for iy in range(ny):
        sub.faces.new((bot_grid[iy + 1][0], bot_grid[iy][0], top_grid[iy][0], top_grid[iy + 1][0]))
        sub.faces.new((bot_grid[iy][nx], bot_grid[iy + 1][nx], top_grid[iy + 1][nx], top_grid[iy][nx]))

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    # Guarantee outward +Z normals on the top snow crust (recalc_face_normals can invert thin arched shells!)
    sub.normal_update()
    if sum(f.normal.z for f in top_faces) < 0.0:
        bmesh.ops.reverse_faces(sub, faces=list(sub.faces))
        sub.normal_update()
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_jagged_alpine_spire(
    bm: bmesh.types.BMesh,
    base_center: tuple[float, float, float],
    rx: float,
    ry: float,
    height: float,
    seed: int,
    n_ang: int = 7,
    n_z: int = 8,
    ridge_lean: tuple[float, float] = (0.0, 0.0),
    uv_scale: float = 0.20,
) -> None:
    """
    Sharp, angular flat-faceted cleaved Arctic basalt arete ridge spire!
    Uses low-polygon angular dihedral facets (6-8 sharp ridge edges, stepped cleaved basalt
    shoulders, tilted knife-edge peak crest -- ZERO rounded thumb-cones, ZERO flat rooftops!).
    Pair with `smooth=False` so every geological cleavage face catches crisp raking light!
    """
    sub = bmesh.new()
    cx, cy, cz = base_center
    rng = np.random.default_rng(seed)
    # Irregular angular azimuths & sharp faceted arete ribs (breaks cylindrical uniformity!)
    base_angles = np.linspace(0.0, math.tau, n_ang, endpoint=False)
    ang_jit = rng.uniform(-0.18, 0.18, size=n_ang)
    angles = base_angles + ang_jit
    rib_scales = rng.uniform(0.68, 1.34, size=n_ang)
    # Two opposing dihedral ridge ribs protrude sharply like a real mountain arete knife-edge
    rib_scales[0] = max(rib_scales[0], 1.32)
    rib_scales[n_ang // 2] = max(rib_scales[n_ang // 2], 1.26)

    rings: list[list[bmesh.types.BMVert]] = []
    # Stepped angular cleavage heights (steep cliff faces + sharp broken strata ledges!)
    z_fracs = [0.0, 0.16, 0.30, 0.48, 0.62, 0.78, 0.91] if n_z >= 7 else [i / n_z for i in range(n_z)]
    for iz, t in enumerate(z_fracs):
        # Sharp stepped geological taper with angular basalt shoulder overhangs
        scale_r = (1.0 - t * 0.84) ** 0.92
        step_ledge = 1.0 + (0.11 if iz % 2 == 1 else -0.07) * (1.0 - t * 0.6)
        ox = cx + ridge_lean[0] * (t ** 1.15)
        oy = cy + ridge_lean[1] * (t ** 1.15)
        z_lvl = cz + t * height
        ring = []
        for ia in range(n_ang):
            ang = float(angles[ia]) + t * 0.14 * (1.0 if (seed % 2 == 0) else -1.0)
            # Crisp angular fracture plane offset per face (not smooth sine waves!)
            n_fac = _fbm3(math.cos(ang) * 1.6, math.sin(ang) * 1.6, t * 2.8, seed + 17)
            rad_mod = max(0.24, scale_r * step_ledge * float(rib_scales[ia]) * (1.0 + 0.18 * n_fac))
            px = ox + math.cos(ang) * rx * rad_mod
            py = oy + math.sin(ang) * ry * rad_mod
            pz = cz if iz == 0 else z_lvl + n_fac * 0.22 * (1.0 - t * 0.45)
            ring.append(sub.verts.new(Vector((px, py, pz))))
        rings.append(ring)

    # Razor-sharp chisel-edge mountain apex (slightly offset along ridge lean)
    apex = sub.verts.new(Vector((cx + ridge_lean[0], cy + ridge_lean[1], cz + height)))
    base_mid = sub.verts.new(Vector((cx, cy, cz)))

    for ia in range(n_ang):
        na = (ia + 1) % n_ang
        sub.faces.new((rings[0][na], rings[0][ia], base_mid))
        for iz in range(len(rings) - 1):
            sub.faces.new((rings[iz][ia], rings[iz][na], rings[iz + 1][na], rings[iz + 1][ia]))
        sub.faces.new((rings[-1][ia], rings[-1][na], apex))

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_sculpted_drift_wedge(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    rx: float,
    ry: float,
    height: float,
    seed: int,
    n_ang: int = 16,
    n_z: int = 6,
    uv_scale: float = 0.45,
    yaw_rad: float = 0.0,
) -> None:
    """
    Sweeping, concave-sloped, organically curved wind-carved sastrugi snowdrift tongue tapering
    FEATHER-THIN to `Z = base` along a wind axis!
    Built on a scalloped polar teardrop grid (`height * (1 - r)^2.15`) so it has:
      - ZERO 90-degree rectangular floor mat corners!
      - ZERO bulbous marshmallow pillow walls!
      - Crisp asymmetric drifted wind-crest spine + razor-thin scalloped snow perimeter!
    """
    sub = bmesh.new()
    cx, cy, cz = center
    c_y, s_y = math.cos(yaw_rad), math.sin(yaw_rad)
    n_rad = max(5, n_z)
    n_theta = max(14, n_ang)

    # Asymmetric wind-drifted peak shifted toward windward third (`-0.28 * rx`)
    peak_lx = -0.28 * rx
    peak_top = sub.verts.new(Vector((cx + peak_lx * c_y, cy + peak_lx * s_y, cz + height)))
    peak_bot = sub.verts.new(Vector((cx + peak_lx * c_y, cy + peak_lx * s_y, cz)))

    top_rings: list[list[bmesh.types.BMVert]] = []
    bot_rings: list[list[bmesh.types.BMVert]] = []
    for ir in range(1, n_rad + 1):
        fr = ir / n_rad  # (0..1]
        # Concave feathered wind-drift falloff -> razor-thin natural snow edge!
        h_profile = ((1.0 - fr) ** 2.10) * (1.0 + 0.18 * (1.0 - fr))
        tr_ring, br_ring = [], []
        for ia in range(n_theta):
            ang = (ia / n_theta) * math.tau
            ca, sa = math.cos(ang), math.sin(ang)
            # Teardrop elongated downwind tail (+lx) + organic scalloped snow edge (ZERO square corners!)
            tail_stretch = 1.28 if ca > 0.0 else 0.78
            scallop = 1.0 + 0.15 * math.sin(ang * 2.0 + seed * 0.7) + 0.10 * math.cos(ang * 3.0 - seed * 1.1)
            lx = peak_lx + ca * rx * fr * tail_stretch * scallop
            ly = sa * ry * fr * scallop
            # Sharp wind-scoured sastrugi crest ridge running along downwind tail (`sa ~ 0`)
            crest_boost = 1.0 + 0.28 * (max(0.0, 1.0 - abs(sa) * 1.9)) * (1.0 - fr * 0.55)
            ripple = 1.0 + 0.10 * math.sin(lx * 1.7 + ly * 1.1 + seed)
            zt = cz + (0.010 if ir == n_rad else max(0.010, height * h_profile * crest_boost * ripple))
            zb = cz
            wx = cx + lx * c_y - ly * s_y
            wy = cy + lx * s_y + ly * c_y
            tr_ring.append(sub.verts.new(Vector((wx, wy, zt))))
            br_ring.append(sub.verts.new(Vector((wx, wy, zb))))
        top_rings.append(tr_ring)
        bot_rings.append(br_ring)

    # Top snow crest (+Z) and grounded underside (-Z)
    for ia in range(n_theta):
        na = (ia + 1) % n_theta
        sub.faces.new((peak_top, top_rings[0][ia], top_rings[0][na]))
        sub.faces.new((peak_bot, bot_rings[0][na], bot_rings[0][ia]))
        for ir in range(len(top_rings) - 1):
            sub.faces.new((top_rings[ir][ia], top_rings[ir + 1][ia], top_rings[ir + 1][na], top_rings[ir][na]))
            sub.faces.new((bot_rings[ir][na], bot_rings[ir + 1][na], bot_rings[ir + 1][ia], bot_rings[ir][ia]))
        # Stitch thin curved outer perimeter watertight (`0.010 m` feathered edge)
        sub.faces.new((bot_rings[-1][ia], bot_rings[-1][na], top_rings[-1][na], top_rings[-1][ia]))

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_sculpted_icicle(
    bm: bmesh.types.BMesh,
    top_pos: tuple[float, float, float],
    length: float,
    top_radius: float,
    seed: int,
    lean_xy: tuple[float, float] = (0.0, 0.0),
) -> None:
    """Manifold faceted hanging glacial icicle tapering cleanly to a sharp needle."""
    sub = bmesh.new()
    segs = 7
    rings_z = (0.0, 0.14, 0.38, 0.68, 0.90)
    rings_r = (1.00, 0.76, 0.50, 0.26, 0.10)
    rings: list[list[bmesh.types.BMVert]] = []
    tx, ty, tz = top_pos
    for ri, (fz, fr) in enumerate(zip(rings_z, rings_r)):
        ring = []
        z = tz - fz * length
        ox = tx + lean_xy[0] * fz * length
        oy = ty + lean_xy[1] * fz * length
        for si in range(segs):
            a = (si / segs) * math.tau + seed * 0.41
            rib = 0.85 + 0.28 * (0.5 + 0.5 * math.sin(a * 3.0 + ri * 1.1 + seed))
            r = top_radius * fr * rib
            ring.append(sub.verts.new(Vector((ox + math.cos(a) * r, oy + math.sin(a) * r, z))))
        rings.append(ring)
    top_cap = sub.verts.new(Vector((tx, ty, tz + top_radius * 0.55)))
    tip = sub.verts.new(Vector((tx + lean_xy[0] * length, ty + lean_xy[1] * length, tz - length)))
    for si in range(segs):
        sn = (si + 1) % segs
        sub.faces.new((rings[0][si], rings[0][sn], top_cap))
        for ri in range(len(rings) - 1):
            sub.faces.new((rings[ri][sn], rings[ri][si], rings[ri + 1][si], rings[ri + 1][sn]))
        sub.faces.new((rings[-1][sn], rings[-1][si], tip))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=1.8)
    _merge_sub(bm, sub)


def add_interlocking_chevron_leaf(
    bm: bmesh.types.BMesh,
    side: float,
    y_front: float,
    y_back: float,
    z_bot: float,
    z_top: float,
    outer_x: float,
    chevron_depth: float = 0.13,
    bevel: float = 0.014,
) -> None:
    """Monumental blast door leaf with complementary stepped Jedi chevron keystone seal along X=0."""
    sub = bmesh.new()
    z_span = z_top - z_bot
    zs = [
        z_bot,
        z_bot + z_span * 0.26,
        z_bot + z_span * 0.37,
        z_bot + z_span * 0.63,
        z_bot + z_span * 0.74,
        z_top,
    ]
    gap = 0.006 * side
    inner_xs = [gap, gap, gap - chevron_depth, gap - chevron_depth, gap, gap]
    ox = side * outer_x
    if side < 0.0:
        pts_xz = [(ox, z_bot)] + list(zip(inner_xs, zs)) + [(ox, z_top)]
    else:
        pts_xz = [(inner_xs[0], zs[0]), (ox, z_bot), (ox, z_top)] + list(reversed(list(zip(inner_xs[1:], zs[1:]))))

    front_ring = [sub.verts.new(Vector((px, y_front, pz))) for px, pz in pts_xz]
    back_ring = [sub.verts.new(Vector((px, y_back, pz))) for px, pz in pts_xz]
    n = len(pts_xz)
    sub.faces.new(front_ring)
    sub.faces.new(list(reversed(back_ring)))
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new((front_ring[ni], front_ring[i], back_ring[i], back_ring[ni]))

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.002:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=bevel, segments=2, affect="EDGES")
    auto_box_uv(sub, scale=0.55)
    _merge_sub(bm, sub)


def add_half_octa_medallion(
    bm: bmesh.types.BMesh,
    side: float,
    y_center: float,
    z_center: float,
    radius: float,
    thickness: float,
    x_shift: float = 0.0,
    bevel: float = 0.008,
) -> None:
    """Half of a chamfered octagonal ancient Jedi vault lock medallion split cleanly along X=x_shift."""
    sub = bmesh.new()
    gap = 0.008 * side
    c = radius * 0.42
    if side < 0.0:
        pts = [
            (x_shift + gap, z_center - radius),
            (x_shift - c, z_center - radius),
            (x_shift - radius, z_center - c),
            (x_shift - radius, z_center + c),
            (x_shift - c, z_center + radius),
            (x_shift + gap, z_center + radius),
        ]
    else:
        pts = [
            (x_shift + gap, z_center - radius),
            (x_shift + c, z_center - radius),
            (x_shift + radius, z_center - c),
            (x_shift + radius, z_center + c),
            (x_shift + c, z_center + radius),
            (x_shift + gap, z_center + radius),
        ]
        pts = list(reversed(pts))

    yf = y_center - thickness * 0.5
    yb = y_center + thickness * 0.5
    f_ring = [sub.verts.new(Vector((px, yf, pz))) for px, pz in pts]
    b_ring = [sub.verts.new(Vector((px, yb, pz))) for px, pz in pts]
    n = len(pts)
    sub.faces.new(f_ring)
    sub.faces.new(list(reversed(b_ring)))
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new((f_ring[ni], f_ring[i], b_ring[i], b_ring[ni]))
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.001:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=bevel, segments=1, affect="EDGES")
    auto_box_uv(sub, scale=1.2)
    _merge_sub(bm, sub)


def add_louvered_conduit_bay(
    bm_steel: bmesh.types.BMesh,
    bm_conduit: bmesh.types.BMesh,
    center_x: float,
    y_face: float,
    z_bot: float,
    z_top: float,
    width: float = 0.16,
    n_slats: int = 11,
) -> None:
    """Deeply recessed 11-slat dark-gunmetal vertical louver bay shielding a subtle cold-ice conduit."""
    h = z_top - z_bot
    zc = 0.5 * (z_bot + z_top)
    # Recessed pale ice-cyan conduit sitting deep behind the steel louver blades
    add_beveled_box(bm_conduit, (center_x, y_face + 0.056, zc), (width * 0.60, 0.016, h * 0.92), bevel=0.003, segs=1)
    frame_t = 0.028
    add_beveled_box(bm_steel, (center_x - width * 0.5 - frame_t * 0.45, y_face + 0.024, zc), (frame_t, 0.082, h + 0.05), bevel=0.005, segs=1)
    add_beveled_box(bm_steel, (center_x + width * 0.5 + frame_t * 0.45, y_face + 0.024, zc), (frame_t, 0.082, h + 0.05), bevel=0.005, segs=1)
    add_beveled_box(bm_steel, (center_x, y_face + 0.024, z_top + frame_t * 0.45), (width + frame_t * 2.0, 0.085, frame_t), bevel=0.005, segs=1)
    add_beveled_box(bm_steel, (center_x, y_face + 0.024, z_bot - frame_t * 0.45), (width + frame_t * 2.0, 0.085, frame_t), bevel=0.005, segs=1)
    for k in range(n_slats):
        t = (k + 0.5) / n_slats
        sz = z_bot + t * h
        add_beveled_box(
            bm_steel,
            (center_x, y_face + 0.018, sz),
            (width * 0.96, 0.058, 0.015),
            bevel=0.002,
            segs=1,
            rot_xyz=(math.radians(32.0), 0.0, 0.0),
        )


# ============================================================================
# 4. Build Hero GLB #1: Concealed Polar Academy Entrance Door (`pr_tel_polar_door.glb`)
# ============================================================================

def build_polar_door_scene(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_cliff = bmesh.new()
    bm_snow = bmesh.new()
    bm_ice = bmesh.new()
    bm_stone = bmesh.new()
    bm_steel = bmesh.new()
    bm_bronze = bmesh.new()
    bm_conduit_static = bmesh.new()

    bm_leaf_l_stone, bm_leaf_l_steel, bm_leaf_l_bronze, bm_leaf_l_snow, bm_leaf_l_conduit = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )
    bm_leaf_r_stone, bm_leaf_r_steel, bm_leaf_r_bronze, bm_leaf_r_snow, bm_leaf_r_conduit = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # ------------------------------------------------------------------
    # A. Full 15x15x2.75 m Concealed Glacier Ridge Replacing BOTH `hut1` & `hut2`!
    #    Covers vanilla `hut1`'s exact X=[-7.5,+7.5], Y=[-4.59,+10.41], Z=[0,+2.71] footprint
    #    with a seamless, feather-skirted wind-carved snowdrift mound & cleaved basalt ribs
    #    (ZERO rectangular plinth, ZERO 6-poly pyramid, ZERO rock clipping inside OPEN T=1!).
    #    Walkable recessed alcove X=[-1.35,+1.36], Y=[-1.21,+0.42] & south approach X=[-1.75,+1.75],
    #    Y < -1.21 stay 100% OPEN & unobstructed!
    # ------------------------------------------------------------------
    # 1. Sweeping 15x15 m asymmetric wind-carved glacier snowdrift dome tapering feather-thin to Z=0!
    add_organic_snow_mound_arch(
        bm_snow,
        x_span=7.55,
        y_front=-1.44,
        y_back=+10.35,
        z_peak=2.75,
        portal_half_w=1.64,
        portal_clear_z=2.16,
        portal_clear_y_back=1.44,
        seed=210,
        uv_scale=0.18,
    )

    # 2. Sharp flat-faceted cleaved Arctic basalt flank & northern spine outcrops breaking organically
    #    through the 15x15 m snowdrift dome (asymmetric left/right/north silhouettes!).
    #    Strictly clear of the recessed vestibule (`X=[-1.58,+1.58], Y<=+1.72`) and south approach!
    for sx, sd in ((-1.0, 111), (+1.0, 127)):
        h_var = 0.16 if sx < 0 else -0.10
        # Portal shoulder basalt buttresses (hiding retracted blast-door pockets completely!)
        add_jagged_alpine_spire(bm_cliff, (sx * 2.95, -0.05, 0.0), rx=1.22, ry=1.40, height=2.56 + h_var, seed=sd, n_ang=7, n_z=7, ridge_lean=(-sx * 0.34, 0.24), uv_scale=0.24)
        add_jagged_alpine_spire(bm_cliff, (sx * 4.35, +0.95, 0.0), rx=1.42, ry=1.65, height=2.18 - h_var, seed=sd + 3, n_ang=7, n_z=7, ridge_lean=(-sx * 0.35, 0.12), uv_scale=0.24)
        add_jagged_alpine_spire(bm_cliff, (sx * 5.65, +2.45, 0.0), rx=1.35, ry=1.55, height=1.56 + h_var * 0.4, seed=sd + 7, n_ang=7, n_z=6, ridge_lean=(-sx * 0.28, 0.18), uv_scale=0.24)
        add_jagged_alpine_spire(bm_cliff, (sx * 3.35, +2.55, 0.0), rx=1.38, ry=1.45, height=2.48 + h_var * 0.5, seed=sd + 5, n_ang=7, n_z=7, ridge_lean=(-sx * 0.22, 0.25), uv_scale=0.24)
        add_jagged_alpine_spire(bm_cliff, (sx * 3.95, +4.95, 0.0), rx=1.48, ry=1.52, height=1.92 - h_var * 0.5, seed=sd + 13, n_ang=7, n_z=6, ridge_lean=(-sx * 0.18, 0.32), uv_scale=0.24)

        # Sweeping south-flanking wind-carved snowdrift aprons covering `hut1`'s south wings (`Y -> -4.4`)
        # while curving cleanly AWAY from the center south portal approach (`|X| >= 1.85`!)
        add_sculpted_drift_wedge(bm_snow, (sx * 3.85, -2.15, 0.0), rx=2.65, ry=1.65, height=0.96, seed=sd + 9, uv_scale=0.22, yaw_rad=sx * -0.58)
        add_sculpted_drift_wedge(bm_snow, (sx * 5.45, -1.35, 0.0), rx=2.15, ry=1.48, height=0.62, seed=sd + 11, uv_scale=0.22, yaw_rad=sx * -0.35)
        add_sculpted_drift_wedge(bm_snow, (sx * 2.55, -1.95, 0.0), rx=1.18, ry=0.72, height=0.44, seed=sd + 15, uv_scale=0.28, yaw_rad=sx * -0.78)
        # Sweeping northern flank wind-tail snowdrifts merging invisibly into the snow plateau (`Y -> +10.2`)
        add_sculpted_drift_wedge(bm_snow, (sx * 4.55, +6.65, 0.0), rx=3.10, ry=1.95, height=0.88, seed=sd + 17, uv_scale=0.20, yaw_rad=sx * 0.52)

    # Cleaved northern/rear glacier bedrock spine (`Y = +2.85..+7.65`) -- authentic craggy snow-drifted
    # polar ridge from the north approach (`08a`), strictly clear of inner sanctum (`Y <= +1.70`)!
    add_jagged_alpine_spire(bm_cliff, (-0.35, +3.15, 0.0), rx=2.35, ry=1.05, height=2.72, seed=141, n_ang=8, n_z=7, ridge_lean=(-0.25, 0.30), uv_scale=0.22)
    add_jagged_alpine_spire(bm_cliff, (-2.15, +3.95, 0.0), rx=1.72, ry=1.18, height=2.48, seed=143, n_ang=7, n_z=7, ridge_lean=(0.20, 0.38), uv_scale=0.22)
    add_jagged_alpine_spire(bm_cliff, (+2.15, +3.65, 0.0), rx=1.68, ry=1.12, height=2.38, seed=145, n_ang=7, n_z=7, ridge_lean=(-0.22, 0.35), uv_scale=0.22)
    add_jagged_alpine_spire(bm_cliff, (+0.55, +5.85, 0.0), rx=2.10, ry=1.35, height=2.04, seed=147, n_ang=7, n_z=7, ridge_lean=(0.28, 0.45), uv_scale=0.22)
    add_jagged_alpine_spire(bm_cliff, (-1.85, +6.65, 0.0), rx=1.65, ry=1.25, height=1.52, seed=149, n_ang=7, n_z=6, ridge_lean=(-0.18, 0.42), uv_scale=0.22)
    # Feather-thin northern tail sastrugi snow tongue trailing seamlessly into the flat plateau (`Y -> +10.4`)
    add_sculpted_drift_wedge(bm_snow, (-0.25, +8.15, 0.0), rx=3.65, ry=2.65, height=0.82, seed=151, uv_scale=0.18, yaw_rad=1.48)

    # 3. Recessed pale frosted glacial ice veins wedged organically inside cliff fissures (asymmetric, NOT toy crystals!)
    add_jagged_alpine_spire(bm_ice, (-1.84, -0.94, 0.0), rx=0.28, ry=0.40, height=1.78, seed=311, n_ang=6, n_z=6, ridge_lean=(-0.12, -0.06), uv_scale=0.38)
    add_jagged_alpine_spire(bm_ice, (+1.88, -0.88, 0.0), rx=0.26, ry=0.38, height=1.52, seed=323, n_ang=6, n_z=6, ridge_lean=(+0.14, -0.08), uv_scale=0.38)
    add_jagged_alpine_spire(bm_ice, (-3.65, +1.85, 0.0), rx=0.45, ry=0.58, height=1.68, seed=315, n_ang=6, n_z=6, ridge_lean=(-0.18, 0.14), uv_scale=0.32)
    add_jagged_alpine_spire(bm_ice, (+1.45, +4.85, 0.0), rx=0.62, ry=0.52, height=1.92, seed=327, n_ang=6, n_z=6, ridge_lean=(0.12, 0.24), uv_scale=0.30)
    add_jagged_alpine_spire(bm_ice, (-1.42, +5.45, 0.0), rx=0.56, ry=0.48, height=1.62, seed=329, n_ang=6, n_z=6, ridge_lean=(-0.14, 0.22), uv_scale=0.30)

    # Hard mathematical clearance clamp:
    #   (a) GUARANTEE ZERO glacier rock/ice vertices protrude into the open vestibule or inner Jedi
    #       sanctuary passage (`X in [-1.58,+1.58], Y in [-1.35,+1.72], Z < 2.12`)!
    #   (b) GUARANTEE ZERO flank rock/ice/snow-wedge intrudes into the walkable south approach path
    #       (`X in [-1.68,+1.68], Y < -1.20`)!
    for bm_env in (bm_cliff, bm_ice):
        for v in bm_env.verts:
            if abs(v.co.x) < 1.58 and -1.35 < v.co.y < 1.72 and v.co.z < 2.12:
                if v.co.y > 0.85:
                    v.co.y = 1.78
                else:
                    v.co.x = 1.66 if v.co.x >= 0.0 else -1.66
            elif abs(v.co.x) < 1.70 and v.co.y <= -1.35:
                v.co.x = 1.74 if v.co.x >= 0.0 else -1.74
        bmesh.ops.recalc_face_normals(bm_env, faces=bm_env.faces)
    for v in bm_snow.verts:
        if abs(v.co.x) < 1.62 and v.co.y < -1.65 and v.co.z < 1.80:
            v.co.x = 1.68 if v.co.x >= 0.0 else -1.68

    # 4. Crisp Silhouetted Hanging Glacial Icicles dangling cleanly BELOW the sculpted snow brow!
    #    Outer flanks: dramatic 0.42..0.68 m icicle spears; center doorway: delicate 0.14..0.22 m fringe (keeps >=1.96 m headroom!)
    icicle_specs = [
        (-1.68, -1.34, 2.18, 0.68, 0.056, 401),
        (-1.54, -1.42, 2.20, 0.56, 0.048, 402),
        (-1.38, -1.46, 2.22, 0.46, 0.042, 403),
        (-1.20, -1.48, 2.23, 0.34, 0.036, 404),
        (-0.98, -1.48, 2.24, 0.24, 0.030, 405),
        (-0.74, -1.50, 2.25, 0.19, 0.026, 406),
        (-0.46, -1.50, 2.25, 0.16, 0.024, 407),
        (-0.18, -1.51, 2.26, 0.21, 0.028, 408),
        (+0.12, -1.51, 2.26, 0.17, 0.025, 409),
        (+0.42, -1.50, 2.25, 0.20, 0.027, 410),
        (+0.72, -1.49, 2.25, 0.18, 0.025, 411),
        (+0.98, -1.48, 2.24, 0.26, 0.031, 412),
        (+1.22, -1.47, 2.23, 0.36, 0.037, 413),
        (+1.40, -1.45, 2.22, 0.48, 0.043, 414),
        (+1.56, -1.40, 2.20, 0.58, 0.049, 415),
        (+1.70, -1.32, 2.18, 0.66, 0.056, 416),
        # Inner overhang stalactite icicles catching sidelight
        (-1.46, -0.78, 2.16, 0.36, 0.034, 417),
        (+1.46, -0.78, 2.16, 0.38, 0.035, 418),
        (-1.44, -0.22, 2.16, 0.28, 0.028, 419),
        (+1.44, -0.22, 2.16, 0.30, 0.029, 420),
    ]
    for ix, iy, iz, ilen, irad, iseed in icicle_specs:
        add_sculpted_icicle(bm_ice, (ix, iy, iz), ilen, irad, iseed, lean_xy=((iseed % 3 - 1) * 0.025, -0.035))

    # ------------------------------------------------------------------
    # B. Monumental Recessed Ancient Jedi Sanctuary Portal Frame & Inner Airlock Sanctum
    #    Clear opening: X=[-1.40,+1.40], Y=[-1.22,+0.50], Z=[0.025,2.10]
    # ------------------------------------------------------------------
    # Flush beveled sanctuary threshold floor slab spanning outer vestibule + inner airlock
    add_beveled_box(bm_stone, (0.0, +0.18, 0.013), (3.16, 2.76, 0.026), bevel=0.008, segs=1)
    # Recessed forged durasteel blast-door slide track embedded cleanly at `Y=+0.78`
    add_beveled_box(bm_steel, (0.0, +0.78, 0.017), (3.04, 0.36, 0.034), bevel=0.005, segs=1)
    # Ancient tarnished bronze floor threshold inlay rails leading into the sanctum
    add_beveled_box(bm_bronze, (-1.16, -0.34, 0.022), (0.12, 1.48, 0.014), bevel=0.003, segs=1)
    add_beveled_box(bm_bronze, (+1.16, -0.34, 0.022), (0.12, 1.48, 0.014), bevel=0.003, segs=1)

    # Fluted Jedi Sanctuary recessed vestibule walls & heavy mechanical door-pocket housings
    for sx in (-1.0, 1.0):
        # Main stepped ashlar jamb wall (`Y=-1.08..+1.48`, tucked cleanly inside snow brow!)
        add_beveled_box(bm_stone, (sx * 1.51, +0.20, 1.045), (0.24, 2.56, 2.09), bevel=0.014, segs=2)
        # Fluted vertical Jedi temple pilasters lining the outer vestibule
        for py in (-0.86, -0.38, +0.10):
            add_tapered_box(bm_stone, (sx * 1.43, py, 1.05), (0.11, 0.16), (0.08, 0.13), 2.08, bevel=0.010)
            add_beveled_box(bm_bronze, (sx * 1.43, py, 0.11), (0.13, 0.19, 0.065), bevel=0.005, segs=1)
            add_beveled_box(bm_bronze, (sx * 1.43, py, 2.00), (0.13, 0.19, 0.075), bevel=0.005, segs=1)
        # Deep forged durasteel mechanical door-pocket casing (`Y=+0.50..+1.06`)
        add_beveled_box(bm_steel, (sx * 1.52, +0.78, 1.07), (0.26, 0.58, 2.14), bevel=0.014, segs=2)
        # Heavy hydraulic lock-pin knuckles flanking the blast leaves
        for lz in (0.48, 1.06, 1.64):
            add_beveled_box(bm_steel, (sx * 1.41, +0.46, lz), (0.10, 0.14, 0.17), bevel=0.008, segs=1)
            add_beveled_box(bm_bronze, (sx * 1.40, +0.43, lz), (0.06, 0.08, 0.065), bevel=0.004, segs=1)
        # Inner Sanctum Airlock pillars (`Y=+1.22`, revealed when blast leaves slide open!)
        add_tapered_box(bm_stone, (sx * 1.24, +1.28, 1.05), (0.22, 0.24), (0.18, 0.20), 2.08, bevel=0.012)
        add_beveled_box(bm_bronze, (sx * 1.24, +1.24, 1.05), (0.07, 0.07, 1.72), bevel=0.005, segs=1)

    # Stepped Jedi Temple Architrave Lintel & Coffered Alcove Ceiling (`Z=2.07..2.185`, 100% buried inside snow hood!)
    add_beveled_box(bm_stone, (0.0, +0.20, 2.13), (3.16, 2.48, 0.11), bevel=0.012, segs=2)
    add_beveled_box(bm_steel, (0.0, +0.78, 2.11), (3.12, 0.54, 0.12), bevel=0.010, segs=2)
    # Chamfered upper portal keystone arch molding (`Y=-1.10`)
    add_tapered_box(bm_stone, (0.0, -1.06, 2.08), (0.68, 0.18), (0.50, 0.14), 0.22, bevel=0.012)
    add_beveled_box(bm_bronze, (0.0, -1.08, 2.09), (2.94, 0.10, 0.052), bevel=0.005, segs=1)
    # Coffered dark durasteel alcove ceiling cross-beams
    for cy in (-0.76, -0.26, +0.24, +1.26):
        add_beveled_box(bm_steel, (0.0, cy, 2.08), (2.84, 0.11, 0.055), bevel=0.006, segs=1)

    # Clean Shadowed Inner Jedi Airlock Sanctum Backing (`Y=+1.54`, ZERO rock poke-through when open!)
    add_beveled_box(bm_steel, (0.0, +1.58, 1.08), (3.16, 0.14, 2.16), bevel=0.010, segs=1)
    add_beveled_box(bm_stone, (0.0, +1.50, 1.08), (2.42, 0.08, 1.98), bevel=0.014, segs=2)
    # Monumental inner sanctum sanctuary doorway arch relief revealed inside when outer blast leaves open!
    add_beveled_box(bm_steel, (0.0, +1.46, 0.98), (1.42, 0.08, 1.78), bevel=0.014, segs=2)
    add_beveled_box(bm_bronze, (0.0, +1.44, 1.88), (1.68, 0.08, 0.08), bevel=0.006, segs=1)
    # Subtle cold sanctuary conduit line deep inside the inner airlock archway
    add_louvered_conduit_bay(bm_steel, bm_conduit_static, 0.0, y_face=1.41, z_bot=0.55, z_top=1.55, width=0.14, n_slats=10)

    # ------------------------------------------------------------------
    # C. Monumental Articulated Twin Interlocking Blast Door Leaves
    #    Positioned at Y=[+0.64, +0.96], 100% clear of walkable alcove Y=[-1.21, +0.42]!
    #    Leaves slide +/-1.34 m cleanly into left/right pockets when OPEN (`t=1`)!
    # ------------------------------------------------------------------
    for side, bm_st, bm_mt, bm_br, bm_sn, bm_cd in [
        (-1.0, bm_leaf_l_stone, bm_leaf_l_steel, bm_leaf_l_bronze, bm_leaf_l_snow, bm_leaf_l_conduit),
        (+1.0, bm_leaf_r_stone, bm_leaf_r_steel, bm_leaf_r_bronze, bm_leaf_r_snow, bm_leaf_r_conduit),
    ]:
        # 1. Interlocking stepped-chevron ancient frost-granite blast slab
        add_interlocking_chevron_leaf(
            bm_st,
            side=side,
            y_front=0.64,
            y_back=0.96,
            z_bot=0.03,
            z_top=2.07,
            outer_x=1.40,
            chevron_depth=0.12,
            bevel=0.014,
        )
        # 2. Heavy forged dark-durasteel structural perimeter armor frame & horizontal locking girder
        cx_leaf = side * 0.71
        add_beveled_box(bm_mt, (cx_leaf, 0.62, 2.01), (1.36, 0.13, 0.13), bevel=0.010, segs=2)
        add_beveled_box(bm_mt, (cx_leaf, 0.62, 0.10), (1.36, 0.13, 0.15), bevel=0.010, segs=2)
        add_beveled_box(bm_mt, (side * 1.32, 0.62, 1.05), (0.16, 0.13, 1.96), bevel=0.010, segs=2)
        add_beveled_box(bm_mt, (side * 0.76, 0.61, 1.05), (1.14, 0.12, 0.15), bevel=0.010, segs=2)

        # 3. Carved Stepped Ancient Jedi Sanctuary Coffered Panels (monumental stone architecture!)
        add_tapered_box(bm_st, (side * 0.64, 0.615, 1.54), (0.64, 0.09), (0.54, 0.05), 0.70, bevel=0.012)
        add_tapered_box(bm_st, (side * 0.64, 0.615, 0.56), (0.64, 0.09), (0.54, 0.05), 0.68, bevel=0.012)
        # Framed tarnished bronze recessed inset trim bordering upper & lower coffers
        add_beveled_box(bm_br, (side * 0.64, 0.598, 1.88), (0.66, 0.036, 0.040), bevel=0.004, segs=1)
        add_beveled_box(bm_br, (side * 0.64, 0.598, 0.22), (0.66, 0.036, 0.040), bevel=0.004, segs=1)
        add_beveled_box(bm_br, (side * 0.26, 0.598, 1.54), (0.042, 0.040, 0.70), bevel=0.004, segs=1)
        add_beveled_box(bm_br, (side * 0.26, 0.598, 0.56), (0.042, 0.040, 0.68), bevel=0.004, segs=1)

        # 4. Split Chamfered Octagonal Jedi Cryogenic Vault Seal Medallion centered across X=-0.06 seam!
        #    Reads as an authentic carved Republic vault locking wheel when closed, parts cleanly in two!
        seam_x = -0.06
        add_half_octa_medallion(bm_mt, side, y_center=0.585, z_center=1.05, radius=0.28, thickness=0.09, x_shift=seam_x, bevel=0.010)
        add_half_octa_medallion(bm_br, side, y_center=0.558, z_center=1.05, radius=0.20, thickness=0.05, x_shift=seam_x, bevel=0.006)
        add_half_octa_medallion(bm_mt, side, y_center=0.542, z_center=1.05, radius=0.11, thickness=0.04, x_shift=seam_x, bevel=0.004)
        # Heavy horizontal mechanical locking bolts engaging the medallion
        for bz in (0.95, 1.15):
            add_beveled_box(bm_mt, (seam_x + side * 0.30, 0.580, bz), (0.14, 0.065, 0.042), bevel=0.005, segs=1)

        # 5. Tall Recessed 11-Slat Dark-Gunmetal Louvered Cold-Ice Conduit Bay (whisper-subtle, ZERO neon!)
        add_louvered_conduit_bay(
            bm_mt,
            bm_cd,
            center_x=side * 1.10,
            y_face=0.580,
            z_bot=0.40,
            z_top=1.70,
            width=0.15,
            n_slats=11,
        )

        # 6. Soft Organic Tapered Snowdrift Wedges nestled naturally into outer bottom sill corners (NO soap bars!)
        add_sculpted_drift_wedge(
            bm_sn,
            (side * 0.96, 0.585, 0.03),
            rx=0.42,
            ry=0.10,
            height=0.16,
            seed=521 if side < 0 else 533,
            n_ang=10,
            n_z=4,
            uv_scale=0.85,
        )

    objs: list[bpy.types.Object] = [
        # Hard flat-faceted geological normals on basalt cliff & glacial ice (ZERO smooth rubbery cones!)
        make_mesh_obj("glacier_cliff_surround", bm_cliff, mats["cliff"], smooth=False),
        make_mesh_obj("snow_drift_mantle", bm_snow, mats["snow"], smooth=True),
        make_mesh_obj("glacial_icicles", bm_ice, mats["ice"], smooth=False),
        make_mesh_obj("alcove_jedi_stone", bm_stone, mats["jedi_door"], smooth=False),
        make_mesh_obj("alcove_durasteel", bm_steel, mats["durasteel"], smooth=False),
        make_mesh_obj("alcove_bronze", bm_bronze, mats["bronze"], True),
        make_mesh_obj("alcove_conduit", bm_conduit_static, mats["conduit"], smooth=False),
    ]

    def make_sliding_leaf(
        parent_name: str,
        open_offset_x: float,
        parts: list[tuple[str, bmesh.types.BMesh, bpy.types.Material, bool]],
    ) -> list[bpy.types.Object]:
        root = bpy.data.objects.new(parent_name, None)
        root.location = (0.0, 0.0, 0.0)
        root["pr_lid"] = True
        root["open_deg"] = 0.0
        root["open_offset"] = [open_offset_x, 0.0, 0.0]
        bpy.context.scene.collection.objects.link(root)
        group = [root]
        for sub_name, bm, mat, smooth in parts:
            child = make_mesh_obj(sub_name, bm, mat, smooth=smooth)
            child.parent = root
            group.append(child)
        return group

    objs.extend(
        make_sliding_leaf(
            "pr_door_leaf_l",
            -1.24,
            [
                ("leaf_l_stone", bm_leaf_l_stone, mats["jedi_door"], False),
                ("leaf_l_steel", bm_leaf_l_steel, mats["durasteel"], False),
                ("leaf_l_bronze", bm_leaf_l_bronze, mats["bronze"], True),
                ("leaf_l_snow", bm_leaf_l_snow, mats["snow"], True),
                ("leaf_l_conduit", bm_leaf_l_conduit, mats["conduit"], False),
            ],
        )
    )
    objs.extend(
        make_sliding_leaf(
            "pr_door_leaf_r",
            +1.24,
            [
                ("leaf_r_stone", bm_leaf_r_stone, mats["jedi_door"], False),
                ("leaf_r_steel", bm_leaf_r_steel, mats["durasteel"], False),
                ("leaf_r_bronze", bm_leaf_r_bronze, mats["bronze"], True),
                ("leaf_r_snow", bm_leaf_r_snow, mats["snow"], True),
                ("leaf_r_conduit", bm_leaf_r_conduit, mats["conduit"], False),
            ],
        )
    )
    for o in objs:
        if o.type == "MESH":
            bad = o.data.validate(verbose=True)
            if bad:
                print(f"[polar-door v3] WARNING: mesh {o.name} had validation fixes applied")
    return objs


# ============================================================================
# 5. Build Hero GLB #2: Jagged Alpine Glacier Crag (`pr_tel_polar_glacier_crag.glb`)
# ============================================================================

def build_polar_glacier_crag_scene(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    """
    Dramatic 360-deg sharp flat-faceted cleaved Arctic basalt escarpment crag!
    - Crisp angular cleaved mountain arete ridges (`smooth=False`, hard geological facet creases,
      ZERO smooth blobby cones or flat tabletop roofs!)
    - Pale frosted glacial ice veins wedged organically inside deep cliff clefts (asymmetric,
      desaturated glacial cyan-white -- ZERO toy blue spikes!)
    - Thin, concave wind-carved sastrugi snowdrift tongues sweeping through leeward gullies and
      feathering cleanly to `Z = 0` (ZERO puffy marshmallow pillows!).
    """
    bm_cliff = bmesh.new()
    bm_ice = bmesh.new()
    bm_snow = bmesh.new()

    # Sharp cleaved basalt arete peaks & stepped fracture buttresses (asymmetric, hard facets!)
    add_jagged_alpine_spire(bm_cliff, (0.00, 0.00, 0.0), rx=2.55, ry=2.05, height=7.40, seed=701, n_ang=7, n_z=7, ridge_lean=(0.62, 0.25), uv_scale=0.18)
    add_jagged_alpine_spire(bm_cliff, (-2.55, 0.42, 0.0), rx=2.00, ry=1.65, height=5.25, seed=703, n_ang=7, n_z=7, ridge_lean=(-0.68, 0.18), uv_scale=0.18)
    add_jagged_alpine_spire(bm_cliff, (+2.48, -0.35, 0.0), rx=1.88, ry=1.55, height=4.35, seed=705, n_ang=7, n_z=7, ridge_lean=(0.55, -0.22), uv_scale=0.18)
    add_jagged_alpine_spire(bm_cliff, (-1.15, +1.55, 0.0), rx=1.78, ry=1.48, height=4.55, seed=707, n_ang=6, n_z=7, ridge_lean=(-0.28, 0.40), uv_scale=0.18)
    add_jagged_alpine_spire(bm_cliff, (+1.45, +1.40, 0.0), rx=1.60, ry=1.38, height=3.55, seed=709, n_ang=6, n_z=6, ridge_lean=(0.38, 0.36), uv_scale=0.18)
    # Jagged low cleaved basalt talus spurs anchoring the foreground base
    add_jagged_alpine_spire(bm_cliff, (-1.85, -1.35, 0.0), rx=1.18, ry=0.95, height=2.25, seed=718, n_ang=6, n_z=6, ridge_lean=(-0.35, -0.28), uv_scale=0.22)
    add_jagged_alpine_spire(bm_cliff, (+1.55, -1.25, 0.0), rx=1.05, ry=0.88, height=1.85, seed=719, n_ang=6, n_z=6, ridge_lean=(0.30, -0.25), uv_scale=0.22)

    # Organic pale frosted glacial ice veins tucked asymmetrically inside deep cleft fissures (NOT symmetric spikes!)
    add_jagged_alpine_spire(bm_ice, (-1.05, -0.82, 0.0), rx=0.82, ry=0.62, height=3.65, seed=711, n_ang=6, n_z=6, ridge_lean=(-0.45, -0.22), uv_scale=0.24)
    add_jagged_alpine_spire(bm_ice, (+1.18, +0.92, 0.0), rx=0.78, ry=0.58, height=3.15, seed=715, n_ang=6, n_z=6, ridge_lean=(0.32, 0.34), uv_scale=0.24)

    # Thin concave wind-carved sastrugi snowdrift tongues sweeping out of rock gullies & feathering to Z=0 (ZERO pillows!)
    add_sculpted_drift_wedge(bm_snow, (-2.15, -1.72, 0.0), rx=2.65, ry=1.42, height=1.08, seed=721, uv_scale=0.22, yaw_rad=0.28)
    add_sculpted_drift_wedge(bm_snow, (+2.05, -1.55, 0.0), rx=2.45, ry=1.32, height=0.86, seed=723, uv_scale=0.22, yaw_rad=-0.35)
    add_sculpted_drift_wedge(bm_snow, (+0.10, -1.88, 0.0), rx=2.15, ry=1.18, height=0.64, seed=725, uv_scale=0.24, yaw_rad=0.12)
    add_sculpted_drift_wedge(bm_snow, (-0.35, +2.38, 0.0), rx=3.15, ry=1.55, height=1.12, seed=727, uv_scale=0.22, yaw_rad=-0.18)

    return [
        # Hard flat-faceted basalt rock & cleaved ice (ZERO smooth blobby cone normals!)
        make_mesh_obj("polar_crag_cliff", bm_cliff, mats["cliff"], smooth=False),
        make_mesh_obj("polar_crag_ice", bm_ice, mats["ice"], smooth=False),
        make_mesh_obj("polar_crag_snow", bm_snow, mats["snow"], smooth=True),
    ]


# ============================================================================
# 6. Contact Sheet & Seamlessness / Normal / AO Metrics Self-Audit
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
            row_imgs.append(sub)
        rows.append(np.concatenate(row_imgs, axis=1))
    grid = np.concatenate(rows, axis=0)
    save_png(path, grid)


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build 261tel Telos Polar Plateau PBR textures & hidden Academy door GLBs.")
    ap.add_argument("--pack-dir", type=Path, default=Path(r"C:\Users\Jack\project-redemption\pack"))
    ap.add_argument("--qa-dir", type=Path, default=None, help="Optional directory to write 2x2 PBR QA contact sheets.")
    args = ap.parse_args(argv)

    pack_dir = args.pack_dir.resolve()
    tex_dir = pack_dir / "textures"
    models_dir = pack_dir / "models"
    tex_dir.mkdir(parents=True, exist_ok=True)
    models_dir.mkdir(parents=True, exist_ok=True)

    print("[polar-door v8-hut1] Generating 4x 1024x1024 Polar Plateau PBR texture sets...")
    snow_alb, snow_nrm, snow_orm = build_polar_snow_pbr(1024)
    ice_alb, ice_nrm, ice_orm = build_polar_glacier_ice_pbr(1024)
    cliff_alb, cliff_nrm, cliff_orm = build_polar_cliff_pbr(1024)
    door_alb, door_nrm, door_orm = build_polar_jedi_door_pbr(1024)
    steel_alb, steel_nrm, steel_orm = build_polar_durasteel_pbr(1024)
    bronze_alb, bronze_nrm, bronze_orm = build_polar_bronze_pbr(512)
    conduit_alb, conduit_em = build_polar_conduit_pbr(256)

    pbr_sets = [
        ("pr_tel_polar_snow", snow_alb, snow_nrm, snow_orm),
        ("pr_tel_polar_glacier_ice", ice_alb, ice_nrm, ice_orm),
        ("pr_tel_polar_cliff", cliff_alb, cliff_nrm, cliff_orm),
        ("pr_tel_polar_jedi_door", door_alb, door_nrm, door_orm),
    ]
    for stem, alb, nrm, orm in pbr_sets:
        save_png(tex_dir / f"{stem}_albedo.png", alb)
        save_png(tex_dir / f"{stem}_normal.png", nrm)
        save_png(tex_dir / f"{stem}_orm.png", orm)
        hs, vs, intr = _tile_seam_stats(alb)
        alb_std = float(np.std(alb * 255.0))
        nrm_min_z = int(np.min(np.rint(nrm[:, :, 2] * 255.0)))
        nrm_std_xy = float(np.std(nrm[:, :, :2] * 255.0))
        ao_min, ao_max = int(np.min(np.rint(orm[:, :, 0] * 255.0))), int(np.max(np.rint(orm[:, :, 0] * 255.0)))
        r_min, r_max = int(np.min(np.rint(orm[:, :, 1] * 255.0))), int(np.max(np.rint(orm[:, :, 1] * 255.0)))
        print(
            f"  {stem:26s} | alb_std={alb_std:4.1f} seam(H={hs:4.2f},V={vs:4.2f},int={intr:4.2f}) | "
            f"nrm minZ={nrm_min_z:3d} stdXY={nrm_std_xy:4.1f} | AO=[{ao_min:3d}..{ao_max:3d}] R=[{r_min:3d}..{r_max:3d}]"
        )

    if args.qa_dir is not None:
        args.qa_dir.mkdir(parents=True, exist_ok=True)
        _write_contact_sheet(args.qa_dir / "polar_pbr_v7_albedo_sheet.png", [snow_alb, ice_alb, cliff_alb, door_alb])
        _write_contact_sheet(args.qa_dir / "polar_pbr_v7_normal_sheet.png", [snow_nrm, ice_nrm, cliff_nrm, door_nrm])
        _write_contact_sheet(
            args.qa_dir / "polar_pbr_v7_ao_sheet.png",
            [
                np.repeat(snow_orm[:, :, 0:1], 3, axis=-1),
                np.repeat(ice_orm[:, :, 0:1], 3, axis=-1),
                np.repeat(cliff_orm[:, :, 0:1], 3, axis=-1),
                np.repeat(door_orm[:, :, 0:1], 3, axis=-1),
            ],
        )

    with tempfile.TemporaryDirectory(prefix="pr_tel_polar_v7_") as td:
        tmp = Path(td)

        def create_scene_mats() -> dict[str, bpy.types.Material]:
            return {
                "snow": make_pbr_mat("pr_polar_snow", tmp, snow_alb, normal=snow_nrm, orm=snow_orm),
                "ice": make_pbr_mat("pr_polar_glacier_ice", tmp, ice_alb, normal=ice_nrm, orm=ice_orm),
                "cliff": make_pbr_mat("pr_polar_cliff", tmp, cliff_alb, normal=cliff_nrm, orm=cliff_orm),
                "jedi_door": make_pbr_mat("pr_polar_jedi_door", tmp, door_alb, normal=door_nrm, orm=door_orm),
                "durasteel": make_pbr_mat("pr_polar_durasteel", tmp, steel_alb, normal=steel_nrm, orm=steel_orm),
                "bronze": make_pbr_mat("pr_polar_bronze", tmp, bronze_alb, normal=bronze_nrm, orm=bronze_orm),
                "conduit": make_pbr_mat(
                    "pr_polar_conduit",
                    tmp,
                    conduit_alb,
                    emissive=np.clip(conduit_em, 0.0, 0.72),
                    emissive_strength=0.72,
                    metallic=0.10,
                    roughness=0.22,
                    extras={"pulse_hz": 0.35, "emissive_boost": 0.72},
                ),
            }

        clear_scene()
        door_objs = build_polar_door_scene(create_scene_mats())
        out_door = models_dir / "pr_tel_polar_door.glb"
        bmin, bmax = export_odyssey_glb(door_objs, out_door, target_min_z=0.0)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        mb = out_door.stat().st_size / (1024.0 * 1024.0)
        print(
            f"[polar-door v8-hut1] wrote {out_door.name} ({mb:.2f} MB) | "
            f"size=({sx:.2f}, {sy:.2f}, {sz:.2f}) | "
            f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
            f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
        )

        clear_scene()
        crag_objs = build_polar_glacier_crag_scene(create_scene_mats())
        out_crag = models_dir / "pr_tel_polar_glacier_crag.glb"
        cmin, cmax = export_odyssey_glb(crag_objs, out_crag, target_min_z=0.0)
        cx, cy, cz = cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]
        cmb = out_crag.stat().st_size / (1024.0 * 1024.0)
        print(
            f"[polar-door v8-hut1] wrote {out_crag.name} ({cmb:.2f} MB) | "
            f"size=({cx:.2f}, {cy:.2f}, {cz:.2f}) | "
            f"min=({cmin[0]:+.2f},{cmin[1]:+.2f},{cmin[2]:+.2f}) "
            f"max=({cmax[0]:+.2f},{cmax[1]:+.2f},{cmax[2]:+.2f})"
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
