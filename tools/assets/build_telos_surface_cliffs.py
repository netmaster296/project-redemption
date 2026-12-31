#!/usr/bin/env python3
"""
Project Redemption -- Telos IV Surface (`231tel`) Blasted Basalt Cliffs PBR Textures & Hero Outcrops (V4)
(Blender 4.5 CPU + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`,
 0 inverted UVs, 0 red backfaces, 1024px embedded PBR maps, verified normal/AO/seam metrics)

Generates:
  1. Four 1024x1024 strictly seamless PBR texture sets under `C:/Users/Jack/project-redemption/pack/textures/`
     using the unique `pr_tel_surf_` prefix:
       - `pr_tel_surf_cliff_basalt_{albedo,normal,orm}.png` : Razor-sharp orbital-bombardment blasted basalt
       - `pr_tel_surf_cliff_strata_{albedo,normal,orm}.png` : Harmonized fault-shifted granite/basalt strata
       - `pr_tel_surf_cliff_oasis_{albedo,normal,orm}.png`  : 100% seamless basalt + sheltered crevice emerald moss
       - `pr_tel_surf_sand_{albedo,normal,orm}.png`         : Sunlit directional rippled coastal sand w/ quartz grain
  2. Three monumental sculpted blasted-basalt cliff `.glb` models under `pack/models/` (1024px PBR!):
       - `pr_tel_surf_cliff_crag_01.glb`     (~11.5m tall sheer stepped basalt escarpment palisade)
       - `pr_tel_surf_cliff_spire_02.glb`    (~16.0m tall towering blasted canyon-rim volcanic bastion)
       - `pr_tel_surf_cliff_buttress_03.glb` (~9.0m tall wave-undercut coastal sea-stack w/ glossy wet reef)
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
import time
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    auto_box_uv,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    make_pbr_mat,
    save_png,
)


# ============================================================================
# 1. Seamless Multi-Scale Geological Height, Crisp Normal & Deep Cavity AO
# ============================================================================

def periodic_spectral_noise(
    size: int,
    seed: int,
    min_freq: float = 2.0,
    max_freq: float = 96.0,
    beta: float = 1.50,
    aniso_x: float = 1.0,
    aniso_y: float = 1.0,
) -> np.ndarray:
    """100% seamlessly tileable 2D spectral fBm noise in [0, 1] via 2D rFFT."""
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size * aniso_y
    fx = np.fft.rfftfreq(size)[None, :] * size * aniso_x
    freq = np.sqrt(fx * fx + fy * fy)
    amp = np.where((freq >= min_freq) & (freq <= max_freq), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    amp *= np.exp(-0.5 * (np.maximum(0.0, freq - max_freq * 0.72) / max(1.0, max_freq * 0.28)) ** 2)
    phase = rng.uniform(0.0, math.tau, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    lo, hi = float(field.min()), float(field.max())
    if hi - lo < 1e-6:
        return np.full((size, size), 0.5, dtype=np.float32)
    return (field - lo) / (hi - lo)


def box_blur_wrap(arr: np.ndarray, radius: int) -> np.ndarray:
    """Fast 2-pass exact toroidal box blur."""
    if radius <= 0:
        return arr.copy()
    k = 2 * radius + 1
    p = np.pad(arr, ((0, 0), (radius, radius)), mode="wrap")
    cs = np.cumsum(np.pad(p, ((0, 0), (1, 0))), axis=1, dtype=np.float64)
    h = ((cs[:, k:] - cs[:, :-k]) / k).astype(np.float32)
    p2 = np.pad(h, ((radius, radius), (0, 0)), mode="wrap")
    cs2 = np.cumsum(np.pad(p2, ((1, 0), (0, 0))), axis=0, dtype=np.float64)
    return ((cs2[k:, :] - cs2[:-k, :]) / k).astype(np.float32)


def multi_scale_normal(
    height: np.ndarray,
    s_fine: float = 18.0,
    s_mid: float = 28.0,
    s_broad: float = 20.0,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """
    Computes decisive, razor-crisp OpenGL `+Y` tangent-space normals by summing Sobel/central
    gradients across 1px, 3px, and 8px baselines (zero flat-lavender normal maps!).
    Returns `(normal_01_rgb, nx, ny, nz)`.
    """
    h = height.astype(np.float32)
    # 1px fine rock micro-fractures & crystalline grit
    gx1 = (np.roll(h, -1, axis=1) - np.roll(h, 1, axis=1)) * 0.5
    gy1 = (np.roll(h, -1, axis=0) - np.roll(h, 1, axis=0)) * 0.5
    # 3px medium beveled cleavage edges & strata steps
    h3 = box_blur_wrap(h, 1)
    gx3 = (np.roll(h3, -3, axis=1) - np.roll(h3, 3, axis=1)) * (0.5 / 3.0)
    gy3 = (np.roll(h3, -3, axis=0) - np.roll(h3, 3, axis=0)) * (0.5 / 3.0)
    # 8px broad geological rock plane tilts & overhangs
    h8 = box_blur_wrap(h, 3)
    gx8 = (np.roll(h8, -8, axis=1) - np.roll(h8, 8, axis=1)) * (0.5 / 8.0)
    gy8 = (np.roll(h8, -8, axis=0) - np.roll(h8, 8, axis=0)) * (0.5 / 8.0)

    gx = gx1 * s_fine + gx3 * s_mid + gx8 * s_broad
    gy = gy1 * s_fine + gy3 * s_mid + gy8 * s_broad
    # Clamp maximum tangent gradient gently so normals reach dramatic 50-65 deg slopes without clipping Z < 0.42
    g_mag = np.sqrt(gx * gx + gy * gy + 1e-8)
    max_g = 2.05
    scale = np.where(g_mag > max_g, max_g / g_mag, 1.0)
    gx *= scale
    gy *= scale

    inv = 1.0 / np.sqrt(gx * gx + gy * gy + 1.0)
    nx = -gx * inv
    ny = -gy * inv
    nz = inv
    nrm_01 = np.clip(np.stack([nx * 0.5 + 0.5, ny * 0.5 + 0.5, nz * 0.5 + 0.5], axis=-1), 0.0, 1.0).astype(np.float32)
    return nrm_01, nx, ny, nz


def ridged_multifractal(
    size: int,
    seed: int,
    octaves: int = 6,
    base_freq: float = 3.0,
    aniso_x: float = 1.0,
    aniso_y: float = 1.0,
    warp_amp: float = 0.032,
) -> np.ndarray:
    """Seamless domain-warped sharp angular ridged multifractal relief in [0, 1]."""
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    wx = (periodic_spectral_noise(size, seed + 51, 2.0, 14.0, 1.70) - 0.5) * size * warp_amp
    wy = (periodic_spectral_noise(size, seed + 73, 2.0, 14.0, 1.70) - 0.5) * size * warp_amp
    sx = np.floor(xx + wx).astype(np.int32) % size
    sy = np.floor(yy + wy).astype(np.int32) % size

    acc = np.zeros((size, size), dtype=np.float32)
    weight = 1.0
    amp = 0.56
    norm = 0.0
    for i in range(octaves):
        f_lo = base_freq * (2.0 ** i)
        f_hi = min(size * 0.45, f_lo * 2.5)
        n = periodic_spectral_noise(size, seed + i * 19, f_lo, f_hi, 1.28, aniso_x, aniso_y)
        n = n[sy, sx]
        ridge = 1.0 - np.abs(n * 2.0 - 1.0)
        ridge = (ridge ** 2.4) * weight
        weight = np.clip(ridge * 1.75, 0.22, 1.0)
        acc += ridge * amp
        norm += amp
        amp *= 0.56
    lo, hi = float(acc.min()), float(acc.max())
    return np.clip((acc - lo) / max(hi - lo, 1e-5), 0.0, 1.0)


def cleaved_rock_planes(
    size: int,
    seed: int,
    cells_x: int,
    cells_y: int,
    warp_amp: float = 0.12,
    tilt_amp: float = 0.95,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    True angular cleaved rock fracture planes (ZERO cartoon dark outlines!):
    Each fracture domain is a sharply tilted flat basalt slab at distinct stepped elevation so
    real normal discontinuities + overhang AO carve dramatic 3D facets naturally!
    Returns `(height_01, deep_cleft_mask, slab_tone)`.
    """
    rng = np.random.default_rng(seed)
    px = rng.uniform(0.12, 0.88, size=(cells_y, cells_x)).astype(np.float32)
    py = rng.uniform(0.12, 0.88, size=(cells_y, cells_x)).astype(np.float32)
    bz = rng.uniform(0.15, 0.95, size=(cells_y, cells_x)).astype(np.float32)
    tx = rng.uniform(-tilt_amp, tilt_amp, size=(cells_y, cells_x)).astype(np.float32)
    ty = rng.uniform(-tilt_amp, tilt_amp, size=(cells_y, cells_x)).astype(np.float32)
    btone = rng.uniform(0.0, 1.0, size=(cells_y, cells_x)).astype(np.float32)

    # Multi-frequency angular geological warp breaks up polygonal Voronoi feel completely!
    wx = (periodic_spectral_noise(size, seed + 13, 2.0, 16.0, 1.55) - 0.5) * warp_amp * cells_x
    wy = (periodic_spectral_noise(size, seed + 29, 2.0, 16.0, 1.55) - 0.5) * warp_amp * cells_y
    wx += (periodic_spectral_noise(size, seed + 37, 16.0, 64.0, 1.30) - 0.5) * (warp_amp * 0.25) * cells_x
    wy += (periodic_spectral_noise(size, seed + 43, 16.0, 64.0, 1.30) - 0.5) * (warp_amp * 0.25) * cells_y

    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    gx = ((xx / size) * cells_x + wx) % cells_x
    gy = ((yy / size) * cells_y + wy) % cells_y
    ix = np.floor(gx).astype(np.int32)
    iy = np.floor(gy).astype(np.int32)
    fx = gx - ix
    fy = gy - iy

    f1 = np.full((size, size), 1e6, dtype=np.float32)
    f2 = np.full((size, size), 1e6, dtype=np.float32)
    best_dx = np.zeros((size, size), dtype=np.float32)
    best_dy = np.zeros((size, size), dtype=np.float32)
    best_z = np.zeros((size, size), dtype=np.float32)
    second_z = np.zeros((size, size), dtype=np.float32)
    best_tx = np.zeros((size, size), dtype=np.float32)
    best_ty = np.zeros((size, size), dtype=np.float32)
    best_tone = np.zeros((size, size), dtype=np.float32)

    for dy in (-1, 0, 1):
        ny = (iy + dy) % cells_y
        for dx in (-1, 0, 1):
            nx = (ix + dx) % cells_x
            ddx = (dx + px[ny, nx]) - fx
            ddy = (dy + py[ny, nx]) - fy
            d = np.sqrt(ddx * ddx + ddy * ddy + 1e-8)
            b1 = d < f1
            b2 = (~b1) & (d < f2)
            second_z = np.where(b1, best_z, np.where(b2, bz[ny, nx], second_z))
            f2 = np.where(b1, f1, np.where(b2, d, f2))
            f1 = np.where(b1, d, f1)
            best_dx = np.where(b1, ddx, best_dx)
            best_dy = np.where(b1, ddy, best_dy)
            best_z = np.where(b1, bz[ny, nx], best_z)
            best_tx = np.where(b1, tx[ny, nx], best_tx)
            best_ty = np.where(b1, ty[ny, nx], best_ty)
            best_tone = np.where(b1, btone[ny, nx], best_tone)

    # Smooth micro-bevel ONLY where adjacent slab elevations actually step sharply (`|z1 - z2|`)!
    step_delta = np.abs(best_z - second_z)
    edge = np.clip(f2 - f1, 0.0, 1.5)
    # Real deep shadow cleft ONLY at tall rock step-drops (NEVER uniform outlines around flat cells!)
    cleft = np.clip((0.08 - edge) / 0.08, 0.0, 1.0) ** 1.5 * np.clip((step_delta - 0.20) * 2.4, 0.0, 1.0)
    # Slightly soften 3px across slab step so normal maps read as crisp physical 50-deg rock bevels!
    plane_raw = np.clip(best_z + best_dx * best_tx + best_dy * best_ty, 0.04, 1.0)
    height = np.clip(box_blur_wrap(plane_raw, 2) - cleft * 0.28, 0.0, 1.0)
    return height, cleft, best_tone


def compose_rock_pbr(
    base_rgb: np.ndarray,
    height: np.ndarray,
    cleft_mask: np.ndarray,
    vitrified_mask: np.ndarray,
    rough_base: np.ndarray,
    n_scales: tuple[float, float, float] = (20.0, 32.0, 22.0),
    dir_relief: float = 0.62,
    max_val: float = 0.84,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Synthesizes high-contrast, razor-sharp PBR `(albedo, normal, orm)` with real geological
    cavity AO (`ORM.R` spanning ~0.46..1.0 / `118..255`), decisive normal relief (`minZ ~ 125..165`),
    crisp mineral edge catchlights, and vitrified vs. matte ash roughness separation.
    """
    # Normalize heightfield cleanly across full [0..1] range for maximum normal & AO punch
    h_lo, h_hi = float(np.percentile(height, 1.5)), float(np.percentile(height, 98.5))
    h = np.clip((height - h_lo) / max(h_hi - h_lo, 1e-4), 0.0, 1.0).astype(np.float32)

    normal, nx, ny, nz = multi_scale_normal(h, s_fine=n_scales[0], s_mid=n_scales[1], s_broad=n_scales[2])

    # True multi-radius geological cavity AO (`ORM.R` spans ~115..255!)
    b4 = box_blur_wrap(h, 4)
    b16 = box_blur_wrap(h, 16)
    b42 = box_blur_wrap(h, 42)
    b84 = box_blur_wrap(h, 84)
    concav_raw = (
        np.maximum(b4 - h, 0.0) * 5.2
        + np.maximum(b16 - h, 0.0) * 3.8
        + np.maximum(b42 - h, 0.0) * 2.4
        + np.maximum(b84 - h, 0.0) * 1.4
    )
    concav = np.clip(concav_raw, 0.0, 1.0)
    # Steep downward overhang faces (`ny > 0` in top-down image) trap extra ambient shadow
    overhang_ao = np.clip(ny * 0.65, 0.0, 1.0) * 0.35
    ao = np.clip(1.0 - concav * 0.56 - cleft_mask * 0.34 - overhang_ao * 0.25, 0.44, 1.0).astype(np.float32)

    # Sharp convex rock cleavage ridges (wind-scoured pale quartz/granite edge highlight!)
    convex = np.clip(np.maximum(h - b4, 0.0) * 8.5 + np.maximum(h - b16, 0.0) * 3.2, 0.0, 1.0)

    # High-contrast directional cleavage plane shading so flat facets pop dramatically
    lx, ly, lz = -0.44, -0.58, 0.68
    ndl = np.clip(nx * lx + ny * ly + nz * lz, 0.0, 1.0)
    sky_up = np.clip(-ny * 0.60 + nz * 0.40, 0.0, 1.0)
    shade = (1.0 - dir_relief) + dir_relief * (0.28 + 1.15 * ndl + 0.24 * sky_up)
    albedo = base_rgb * (shade * (0.42 + 0.58 * ao))[:, :, None]

    # Pale scoured crystalline granite catch on sharp fractured ridges (prevents dark crushing!)
    ridge_col = np.array([0.74, 0.72, 0.69], dtype=np.float32)
    ridge_amt = np.clip(convex * (0.35 + 0.65 * ndl) * 0.48, 0.0, 0.52)
    albedo = albedo * (1.0 - ridge_amt[:, :, None]) + ridge_col[None, None, :] * ridge_amt[:, :, None]
    albedo = np.clip(albedo, 0.045, max_val).astype(np.float32)

    # Vitrified orbital-burn volcanic glass pockets (`roughness 0.36..0.54`) vs dusty crevices (`0.88..0.96`)
    rough = np.clip(
        rough_base - vitrified_mask * 0.42 - convex * 0.14 + concav * 0.16 + cleft_mask * 0.14,
        0.34,
        0.96,
    ).astype(np.float32)
    metal = np.clip(vitrified_mask * 0.14 + convex * 0.04, 0.0, 0.16).astype(np.float32)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


# ============================================================================
# 2. Four Hero 1024x1024 Telos IV Surface PBR Texture Sets (V4)
# ============================================================================

def build_blasted_basalt_cliff(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Set A: Sheer Orbital-Bombardment Blasted Basalt (`pr_tel_surf_cliff_basalt_*`).
    Razor-sharp angular cleaved rock facets, stepped tectonic overhangs, scorched obsidian glass
    scars, pale wind-scoured quartz-granite edges, and subtle ferric iron veins. Zero blurry noise!
    """
    hp1, cl1, t1 = cleaved_rock_planes(size, 1401, cells_x=6, cells_y=4, warp_amp=0.14, tilt_amp=1.05)
    hp2, cl2, t2 = cleaved_rock_planes(size, 1402, cells_x=13, cells_y=9, warp_amp=0.16, tilt_amp=0.82)
    r_vert = ridged_multifractal(size, 1403, octaves=6, base_freq=2.5, aniso_x=0.46, aniso_y=2.4, warp_amp=0.040)
    r_diag = ridged_multifractal(size, 1404, octaves=5, base_freq=4.0, aniso_x=1.8, aniso_y=0.65, warp_amp=0.032)

    # Stepped oblique orbital-upheaval cliff ledges (creates bold physical overhang normals!)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    warp_s = (periodic_spectral_noise(size, 1405, 2.0, 14.0, 1.65) - 0.5) * 0.16
    s_raw = (yy * 5.0 + xx * 1.0 + warp_s * 5.0) % 1.0
    s_ledge = np.clip((s_raw - 0.12) / 0.14, 0.0, 1.0)
    s_ledge = s_ledge * s_ledge * (3.0 - 2.0 * s_ledge)

    scorch_n = periodic_spectral_noise(size, 1406, 2.0, 26.0, 1.48, aniso_x=0.42, aniso_y=2.6)
    rust_n = periodic_spectral_noise(size, 1407, 3.0, 24.0, 1.45)
    grit_n = periodic_spectral_noise(size, 1408, 64.0, 420.0, 0.85)
    macro_n = periodic_spectral_noise(size, 1409, 2.0, 10.0, 1.75)

    clefts = np.clip(cl1 * 0.90 + cl2 * 0.45 + np.clip((0.18 - r_vert) / 0.18, 0.0, 1.0) ** 1.6 * 0.45, 0.0, 1.0)
    height = (
        hp1 * 0.34
        + r_vert * 0.28
        + hp2 * 0.16
        + s_ledge * 0.14
        + r_diag * 0.10
        + (grit_n - 0.5) * 0.08
        - clefts * 0.20
    )

    # Stark scorched obsidian-basalt -> crisp cool slate-granite -> bright mineral cleavage edges -> burnt iron
    obsidian = np.array([0.115, 0.122, 0.135], dtype=np.float32)
    basalt_slate = np.array([0.365, 0.378, 0.398], dtype=np.float32)
    scoured_quartz = np.array([0.625, 0.615, 0.590], dtype=np.float32)
    burnt_iron = np.array([0.510, 0.310, 0.195], dtype=np.float32)
    char_scorch = np.array([0.070, 0.074, 0.084], dtype=np.float32)

    tone = np.clip(r_vert * 0.42 + t1 * 0.30 + t2 * 0.18 + (macro_n - 0.5) * 0.26, 0.0, 1.0)
    rgb = obsidian[None, None, :] * (1.0 - tone[:, :, None]) + basalt_slate[None, None, :] * tone[:, :, None]

    pale_m = np.clip((height - 0.52) * 2.5, 0.0, 1.0) * np.clip((r_vert - 0.32) * 2.2, 0.0, 1.0)
    rgb = rgb * (1.0 - pale_m[:, :, None] * 0.68) + scoured_quartz[None, None, :] * (pale_m[:, :, None] * 0.68)

    iron_m = np.clip((rust_n - 0.55) * 3.4, 0.0, 1.0) * (0.35 + 0.65 * r_diag) * 0.52
    rgb = rgb * (1.0 - iron_m[:, :, None]) + burnt_iron[None, None, :] * iron_m[:, :, None]

    # Vitrified orbital-bombardment scorch streaks (darker obsidian + glassy lower roughness 0.38..0.52!)
    scorch_m = np.clip((0.38 - scorch_n) * 3.2, 0.0, 1.0)
    vitrified_m = np.clip((0.33 - scorch_n) * 4.4, 0.0, 1.0) * (1.0 - clefts)
    rgb = rgb * (1.0 - scorch_m[:, :, None] * 0.58) + char_scorch[None, None, :] * (scorch_m[:, :, None] * 0.58)

    rgb *= (0.85 + 0.30 * grit_n)[:, :, None]
    rough_base = np.clip(0.84 + (1.0 - grit_n) * 0.10 - pale_m * 0.08, 0.58, 0.94)
    return compose_rock_pbr(rgb, height, clefts, vitrified_m, rough_base, n_scales=(22.0, 34.0, 24.0), dir_relief=0.64)


def build_scorched_strata_rock(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Set B: Harmonized Fault-Shifted Volcanic Basalt/Granite Strata (`pr_tel_surf_cliff_strata_*`).
    Shares the exact same dark obsidian-slate volcanic rock family as `basalt` (zero jarring brown
    paste-on skirt seam!) while emphasizing dramatic stepped horizontal bedding slabs & warm mineral veins.
    """
    hp1, cl1, t1 = cleaved_rock_planes(size, 2401, cells_x=5, cells_y=6, warp_amp=0.14, tilt_amp=0.92)
    r_horiz = ridged_multifractal(size, 2402, octaves=6, base_freq=2.5, aniso_x=2.6, aniso_y=0.52, warp_amp=0.038)
    r_cross = ridged_multifractal(size, 2403, octaves=4, base_freq=5.0, aniso_x=0.72, aniso_y=1.75, warp_amp=0.028)

    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    warp_y = (periodic_spectral_noise(size, 2404, 2.0, 14.0, 1.70) - 0.5) * 0.16
    fault_shift = (t1 - 0.5) * 0.18
    y_bed = (yy + warp_y + fault_shift) % 1.0
    bed_wave = (
        0.48 * np.sin(y_bed * math.tau * 3.0 + 0.4)
        + 0.32 * np.sin(y_bed * math.tau * 7.0 + 1.9)
        + 0.20 * np.sin(y_bed * math.tau * 11.0 + 3.1)
    )
    bed_n = np.clip(bed_wave * 0.5 + 0.5, 0.0, 1.0)
    # Sharp stepped geological terrace ledges (creates bold real normal overhangs!)
    q = bed_n * 6.0
    bed_step = np.floor(q) / 6.0 + np.clip((q % 1.0) / 0.22, 0.0, 1.0) / 6.0

    grit_n = periodic_spectral_noise(size, 2405, 60.0, 400.0, 0.85)
    ochre_n = periodic_spectral_noise(size, 2406, 2.0, 22.0, 1.50)
    clefts = np.clip(cl1 * 0.85 + np.clip((0.18 - r_horiz) / 0.18, 0.0, 1.0) ** 1.6 * 0.48, 0.0, 1.0)

    height = (
        bed_step * 0.34
        + r_horiz * 0.28
        + hp1 * 0.24
        + r_cross * 0.12
        + (grit_n - 0.5) * 0.08
        - clefts * 0.20
    )

    # Harmonized cool charcoal-basalt + weathered granite-slate + restrained burnt iron bands
    dark_slab = np.array([0.125, 0.132, 0.144], dtype=np.float32)
    granite_slab = np.array([0.395, 0.400, 0.408], dtype=np.float32)
    iron_vein = np.array([0.485, 0.325, 0.225], dtype=np.float32)
    ash_ledge = np.array([0.635, 0.625, 0.600], dtype=np.float32)

    mix_t = np.clip(bed_step * 0.44 + r_horiz * 0.34 + t1 * 0.24, 0.0, 1.0)
    rgb = dark_slab[None, None, :] * (1.0 - mix_t[:, :, None]) + granite_slab[None, None, :] * mix_t[:, :, None]

    # Restrained oxidized iron-mineral pockets (cohesive with basalt, never muddy brown!)
    iron_m = np.clip((ochre_n - 0.52) * 3.0, 0.0, 1.0) * (0.35 + 0.65 * bed_n) * 0.42
    rgb = rgb * (1.0 - iron_m[:, :, None]) + iron_vein[None, None, :] * iron_m[:, :, None]

    cap_m = np.clip((height - 0.54) * 2.6, 0.0, 1.0) * 0.52
    rgb = rgb * (1.0 - cap_m[:, :, None]) + ash_ledge[None, None, :] * cap_m[:, :, None]

    vitrified_m = np.clip((0.32 - bed_step) * 3.4, 0.0, 1.0) * (1.0 - clefts)
    rgb *= (0.85 + 0.30 * grit_n)[:, :, None]
    rough_base = np.clip(0.84 + (1.0 - grit_n) * 0.10 - cap_m * 0.08, 0.56, 0.94)
    return compose_rock_pbr(rgb, height, clefts, vitrified_m, rough_base, n_scales=(20.0, 34.0, 24.0), dir_relief=0.62)


def build_cliff_oasis_seamless(
    basalt_albedo: np.ndarray,
    basalt_normal: np.ndarray,
    basalt_orm: np.ndarray,
    size: int = 1024,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Set C: 100% Seamlessly Tileable Blasted Basalt + Sheltered Crevice Emerald Moss (`pr_tel_surf_cliff_oasis_*`).
    ZERO horizontal green grass carpet strips! Organic Ithorian emerald moss & jade lichen cling
    exclusively inside upward-facing weathered ledges & damp crevices so tall 30-82m cliffs tile
    seamlessly in both U and V (`h_seam <= 5, v_seam <= 5`) without repeating green stripes!
    """
    albedo = basalt_albedo.copy()
    normal = basalt_normal.copy()
    orm = basalt_orm.copy()

    # Detect natural upward-facing rock ledges (`ny < 0` in top-down normal) & sheltered crevices (`ao < 0.85`)
    ny = basalt_normal[:, :, 1] * 2.0 - 1.0
    ao = basalt_orm[:, :, 0]
    up_shelf = np.clip((-ny - 0.06) * 2.6, 0.0, 1.0)
    damp_cleft = np.clip((0.88 - ao) * 2.8, 0.0, 1.0)

    # Organic seamless moss colony patches (clumped, never uniform or striped!)
    moss_macro = periodic_spectral_noise(size, 3401, 2.0, 14.0, 1.72)
    moss_detail = periodic_spectral_noise(size, 3402, 16.0, 140.0, 1.15)
    moss_micro = periodic_spectral_noise(size, 3403, 72.0, 380.0, 0.88)

    colony = np.clip((moss_macro - 0.44) * 3.0, 0.0, 1.0) * (0.45 + 0.55 * moss_detail)
    moss_mask = np.clip(colony * (0.28 + 0.88 * up_shelf + 0.55 * damp_cleft), 0.0, 0.88)
    moss_mask = np.where(moss_mask > 0.16, np.clip((moss_mask - 0.16) / 0.52, 0.0, 0.90), 0.0).astype(np.float32)

    # Vivid natural Ithorian emerald-moss & sunlit sage-lichen colors
    moss_dark = np.array([0.085, 0.210, 0.075], dtype=np.float32)
    moss_lit = np.array([0.215, 0.430, 0.145], dtype=np.float32)
    mt = np.clip(moss_detail * 0.65 + up_shelf * 0.35 + (moss_micro - 0.5) * 0.25, 0.0, 1.0)
    moss_rgb = moss_dark[None, None, :] * (1.0 - mt[:, :, None]) + moss_lit[None, None, :] * mt[:, :, None]

    # Crisp mossy velvet micro-normal blended cleanly over rock normal
    moss_h = np.clip(moss_detail * 0.60 + moss_micro * 0.40, 0.0, 1.0)
    moss_nrm, _, _, _ = multi_scale_normal(moss_h, s_fine=16.0, s_mid=14.0, s_broad=6.0)

    albedo = albedo * (1.0 - moss_mask[:, :, None]) + moss_rgb * moss_mask[:, :, None]
    normal = normal * (1.0 - moss_mask[:, :, None] * 0.62) + moss_nrm * (moss_mask[:, :, None] * 0.62)
    # Re-normalize blended normal cleanly
    nn = normal * 2.0 - 1.0
    inv = 1.0 / np.sqrt(np.sum(nn * nn, axis=-1, keepdims=True) + 1e-8)
    normal = np.clip(nn * inv * 0.5 + 0.5, 0.0, 1.0).astype(np.float32)

    orm[:, :, 1] = orm[:, :, 1] * (1.0 - moss_mask) + np.clip(0.78 - moss_micro * 0.14, 0.60, 0.90) * moss_mask
    orm[:, :, 2] = orm[:, :, 2] * (1.0 - moss_mask)
    return np.clip(albedo, 0.04, 0.84), normal, np.clip(orm, 0.0, 1.0)


def build_coastal_sand_seabed(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Set D: Sunlit Directional Rippled Coastal Beach & Seabed Sand (`pr_tel_surf_sand_*`).
    Crisp asymmetric wind/wave sand ripples (real normal relief `minZ ~ 188..212`!), granular
    quartz sand micro-sparkle, crushed shell flecks, and warm sunlit tropical-coastal clarity.
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    warp1 = (periodic_spectral_noise(size, 4401, 2.0, 12.0, 1.72) - 0.5) * 0.11
    warp2 = (periodic_spectral_noise(size, 4402, 8.0, 32.0, 1.45) - 0.5) * 0.03
    # Asymmetric wind/current wave ripples: gentle windward slope + sharp crisp leeward slip-face!
    phase = (yy * 16.0 + xx * 2.0 + (warp1 + warp2) * 16.0) * math.tau
    asym_ripple = 0.5 + 0.34 * np.sin(phase) + 0.16 * np.sin(phase * 2.0 - 0.75) + 0.06 * np.sin(phase * 3.0 - 1.4)
    ripple_env = 0.52 + 0.48 * periodic_spectral_noise(size, 4403, 2.0, 10.0, 1.75)
    ripples = np.clip(asym_ripple, 0.0, 1.0) * ripple_env + 0.5 * (1.0 - ripple_env)

    n_dune = periodic_spectral_noise(size, 4404, 2.0, 10.0, 1.80)
    n_mid = periodic_spectral_noise(size, 4405, 16.0, 72.0, 1.30)
    n_grain = periodic_spectral_noise(size, 4406, 84.0, 440.0, 0.80)
    n_peb = periodic_spectral_noise(size, 4407, 42.0, 220.0, 1.00)
    shell_flecks = np.clip((n_peb - 0.79) * 5.2, 0.0, 1.0)
    basalt_grains = np.clip((0.18 - n_peb) * 5.5, 0.0, 1.0)

    height = np.clip(
        ripples * 0.56
        + n_dune * 0.22
        + n_mid * 0.10
        + (n_grain - 0.5) * 0.16
        + shell_flecks * 0.10,
        0.0,
        1.0,
    )
    # Crisp directional ripple normal relief (`minZ ~ 188..212`, NEVER flat 254!)
    normal, nx, ny, nz = multi_scale_normal(height, s_fine=10.5, s_mid=16.5, s_broad=14.0)

    # Real sand trough AO (`ORM.R` ~ 185..255)
    b6 = box_blur_wrap(height, 6)
    b22 = box_blur_wrap(height, 22)
    trough = np.clip(np.maximum(b6 - height, 0.0) * 4.5 + np.maximum(b22 - height, 0.0) * 2.5, 0.0, 1.0)
    ao = np.clip(1.0 - trough * 0.32, 0.68, 1.0).astype(np.float32)

    # Crisp sunlit leeward/windward ripple shading + granular quartz/shell contrast
    ndl = np.clip(nx * -0.35 + ny * -0.60 + nz * 0.72, 0.0, 1.0)
    sand_trough = np.array([0.52, 0.45, 0.34], dtype=np.float32)
    sand_crest = np.array([0.79, 0.73, 0.59], dtype=np.float32)
    shell_col = np.array([0.84, 0.81, 0.74], dtype=np.float32)
    dark_grain = np.array([0.24, 0.22, 0.20], dtype=np.float32)

    t = np.clip(ripples * 0.48 + ndl * 0.30 + n_dune * 0.20 + (n_grain - 0.5) * 0.28, 0.0, 1.0)
    rgb = sand_trough[None, None, :] * (1.0 - t[:, :, None]) + sand_crest[None, None, :] * t[:, :, None]
    rgb = rgb * (1.0 - shell_flecks[:, :, None] * 0.48) + shell_col[None, None, :] * (shell_flecks[:, :, None] * 0.48)
    rgb = rgb * (1.0 - basalt_grains[:, :, None] * 0.38) + dark_grain[None, None, :] * (basalt_grains[:, :, None] * 0.38)
    rgb *= (0.86 + 0.24 * n_grain + 0.10 * ndl)[:, :, None] * (0.78 + 0.22 * ao)[:, :, None]

    rough = np.clip(0.84 - shell_flecks * 0.30 - (n_grain - 0.5) * 0.22 + trough * 0.10, 0.42, 0.94).astype(np.float32)
    orm = np.stack([ao, rough, np.zeros_like(ao)], axis=-1)
    return np.clip(rgb, 0.08, 0.84).astype(np.float32), normal, orm


def print_texture_qa_metrics(name: str, alb: np.ndarray, nrm: np.ndarray, orm: np.ndarray) -> None:
    """Prints deterministic QA metrics matching @qa-critic's exact audit checks."""
    a8 = np.clip(np.rint(alb * 255.0), 0, 255)
    n8 = np.clip(np.rint(nrm * 255.0), 0, 255)
    o8 = np.clip(np.rint(orm * 255.0), 0, 255)
    h_seam = float(np.mean(np.abs(a8[:, 0, :] - a8[:, -1, :])))
    v_seam = float(np.mean(np.abs(a8[0, :, :] - a8[-1, :, :])))
    nh_seam = float(np.mean(np.abs(n8[:, 0, :] - n8[:, -1, :])))
    nv_seam = float(np.mean(np.abs(n8[0, :, :] - n8[-1, :, :])))
    print(
        f"  [QA] {name:24s} | alb std={float(a8.std()):5.1f} mean={float(a8.mean()):5.1f} "
        f"seam(H={h_seam:4.2f},V={v_seam:4.2f}) | nrm minZ={int(n8[:,:,2].min()):3d} "
        f"stdXY={float(n8[:,:,:2].std()):4.1f} seam(H={nh_seam:4.2f},V={nv_seam:4.2f}) | "
        f"AO=[{int(o8[:,:,0].min()):3d}..{int(o8[:,:,0].max()):3d}] "
        f"R=[{int(o8[:,:,1].min()):3d}..{int(o8[:,:,1].max()):3d}]"
    )


def save_texture_contact_sheet(
    sheet_path: Path,
    tiles: list[tuple[str, np.ndarray]],
    tile_px: int = 512,
) -> None:
    cols = 2
    rows = (len(tiles) + 1) // 2
    out = np.zeros((rows * tile_px, cols * tile_px, 3), dtype=np.uint8)
    for idx, (_label, arr) in enumerate(tiles):
        r = idx // cols
        c = idx % cols
        h, w, _ = arr.shape
        step_y = max(1, h // tile_px)
        step_x = max(1, w // tile_px)
        small = arr[::step_y, ::step_x, :3][:tile_px, :tile_px]
        u8 = np.clip(np.rint(small * 255.0), 0, 255).astype(np.uint8)
        out[r * tile_px : r * tile_px + u8.shape[0], c * tile_px : c * tile_px + u8.shape[1]] = u8
        out[r * tile_px : r * tile_px + 2, c * tile_px : (c + 1) * tile_px] = 22
        out[r * tile_px : (r + 1) * tile_px, c * tile_px : c * tile_px + 2] = 22
    save_png(sheet_path, out)


# ============================================================================
# 3. Monumental Sculpted Cleaved-Cliff BMesh Builder (360-Deg Sculpted Relief)
# ============================================================================

def _enforce_outward_volume(bm: bmesh.types.BMesh) -> None:
    """Mathematically guarantees 100% outward normals (0 red backfaces) via signed volume."""
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    vol6 = 0.0
    for f in bm.faces:
        vs = [v.co for v in f.verts]
        if len(vs) < 3:
            continue
        v0 = vs[0]
        for i in range(1, len(vs) - 1):
            vol6 += v0.dot(vs[i].cross(vs[i + 1]))
    if vol6 < 0.0:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)


def _merge_bm(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_cliff_merge")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def _cliff_cleavage_field(x: float, y: float, z: float, seed: float) -> float:
    a = abs(math.sin(x * 0.85 + z * 0.42 + seed) * math.cos(y * 0.92 - z * 0.31 + seed * 1.6))
    b = abs(math.sin((x - y) * 1.65 + z * 0.95 + seed * 2.1))
    return (1.0 - a) * 0.58 + (1.0 - b) * 0.42


def add_sheer_cliff_buttress(
    bm: bmesh.types.BMesh,
    base_xy: tuple[float, float],
    rx: float,
    ry: float,
    height: float,
    sides: int = 12,
    rings: int = 14,
    yaw: float = 0.0,
    lean_xy: tuple[float, float] = (0.0, 0.0),
    top_taper: float = 0.68,
    crown_tilt_xy: tuple[float, float] = (0.45, -0.28),
    crown_ridge_amp: float = 0.55,
    strata_steps: float = 4.0,
    strata_amp: float = 0.22,
    overhang_amp: float = 0.0,
    undercut_z: float = 0.0,
    seed: int = 101,
    uv_scale: float = 0.24,
) -> None:
    rng = np.random.default_rng(seed)
    ang_jitter = rng.uniform(-0.14, 0.14, size=sides)
    rib_scale = rng.uniform(0.74, 1.26, size=sides)
    cleft_ids = rng.choice(sides, size=max(2, sides // 4), replace=False)
    for ci in cleft_ids:
        rib_scale[ci] *= float(rng.uniform(0.58, 0.72))

    angles = [(i / sides) * math.tau + float(ang_jitter[i]) * (math.tau / sides) for i in range(sides)]
    angles.sort()

    sub = bmesh.new()
    bx, by = base_xy
    rot_m = Matrix.Rotation(yaw, 3, "Z")
    ring_verts: list[list[bmesh.types.BMVert]] = []

    for ri in range(rings + 1):
        t = ri / rings
        base_flare = 1.0 + 0.24 * ((1.0 - min(t / 0.24, 1.0)) ** 2)
        taper = (1.0 - (t ** 1.35) * (1.0 - top_taper)) * base_flare
        if overhang_amp != 0.0:
            taper *= (1.0 + overhang_amp * math.exp(-((t - 0.74) / 0.18) ** 2))
        if undercut_z > 0.0:
            taper *= (1.0 - undercut_z * math.exp(-((t - 0.18) / 0.11) ** 2))

        st_p = (t * strata_steps + seed * 0.17) % 1.0
        st_shelf = (1.0 - st_p) ** 1.6 if st_p > 0.18 else (st_p / 0.18) * 0.80
        ledge_mult = 1.0 + (st_shelf - 0.45) * strata_amp * math.sin(t * math.pi * 0.90 + 0.10)

        ring: list[bmesh.types.BMVert] = []
        for si in range(sides):
            ang = angles[si]
            ca, sa = math.cos(ang), math.sin(ang)
            sq_boost = 1.0 / ((abs(ca) ** 2.6 + abs(sa) ** 2.6) ** (1.0 / 2.6))
            sq_factor = 0.65 + 0.35 * sq_boost

            r_x = rx * rib_scale[si] * sq_factor * taper * ledge_mult
            r_y = ry * rib_scale[si] * sq_factor * taper * ledge_mult

            crown_dz = (ca * crown_tilt_xy[0] + sa * crown_tilt_xy[1]) * min(rx, ry) * 0.95
            crown_jag = crown_ridge_amp * (0.5 * math.cos(ang * 2.0 + seed) + 0.35 * math.sin(ang * 3.0 - seed))
            z_local = 0.0 if ri == 0 else max(0.05, t * height + (crown_dz + crown_jag) * (t ** 1.6))

            lx0 = ca * r_x + lean_xy[0] * (t ** 1.2)
            ly0 = sa * r_y + lean_xy[1] * (t ** 1.2)
            fn = _cliff_cleavage_field(lx0 * 0.60, ly0 * 0.60, z_local * 0.45, float(seed) * 0.31)
            rad_disp = 1.0 + (fn - 0.46) * 0.24 * (0.30 + 0.70 * math.sin(t * math.pi))
            lx = ca * r_x * rad_disp + lean_xy[0] * (t ** 1.2)
            ly = sa * r_y * rad_disp + lean_xy[1] * (t ** 1.2)

            p = rot_m @ Vector((lx, ly, z_local))
            ring.append(sub.verts.new((bx + p.x, by + p.y, p.z)))
        ring_verts.append(ring)

    for ri in range(rings):
        r0 = ring_verts[ri]
        r1 = ring_verts[ri + 1]
        for si in range(sides):
            sn = (si + 1) % sides
            sub.faces.new((r0[si], r0[sn], r1[sn], r1[si]))

    top_ring = ring_verts[-1]
    avg_top = sum((v.co for v in top_ring), Vector((0.0, 0.0, 0.0))) / len(top_ring)
    inner_ring: list[bmesh.types.BMVert] = []
    for si, tv in enumerate(top_ring):
        d_in = tv.co - avg_top
        shelf_dz = 0.24 + 0.22 * math.sin(angles[si] * 2.0 + seed * 0.7)
        iv = sub.verts.new((avg_top.x + d_in.x * 0.48, avg_top.y + d_in.y * 0.48, tv.co.z + shelf_dz))
        inner_ring.append(iv)
    for si in range(sides):
        sn = (si + 1) % sides
        sub.faces.new((top_ring[si], top_ring[sn], inner_ring[sn], inner_ring[si]))
    avg_in = sum((v.co for v in inner_ring), Vector((0.0, 0.0, 0.0))) / len(inner_ring)
    v_cap = sub.verts.new((avg_in.x, avg_in.y, avg_in.z + 0.16))
    for si in range(sides):
        sn = (si + 1) % sides
        sub.faces.new((inner_ring[si], inner_ring[sn], v_cap))

    bot_ring = ring_verts[0]
    v_bot = sub.verts.new((bx, by, 0.0))
    for si in range(sides):
        sn = (si + 1) % sides
        sub.faces.new((bot_ring[sn], bot_ring[si], v_bot))

    _enforce_outward_volume(sub)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def add_angular_scree_block(
    bm: bmesh.types.BMesh,
    center_xyz: tuple[float, float, float],
    radii: tuple[float, float, float],
    yaw: float,
    seed: int,
    uv_scale: float = 0.42,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_icosphere(sub, subdivisions=1, radius=1.0)
    rng = np.random.default_rng(seed)
    planes = []
    for _ in range(8):
        n = Vector(rng.normal(0.0, 1.0, size=3))
        if n.length < 1e-4:
            n = Vector((0.0, 0.0, 1.0))
        n.normalize()
        planes.append((n, float(rng.uniform(0.46, 0.78))))

    rx, ry, rz = radii
    for v in sub.verts:
        p = v.co.copy()
        for n, d in planes:
            proj = p.dot(n)
            if proj > d:
                p -= n * (proj - d) * 0.96
        if p.z < -0.35:
            p.z = -0.35
        v.co = Vector((p.x * rx, p.y * ry, (p.z + 0.35) * rz))

    m = Matrix.Translation(center_xyz) @ Matrix.Rotation(yaw, 4, "Z")
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    _enforce_outward_volume(sub)
    auto_box_uv(sub, scale=uv_scale)
    _merge_bm(bm, sub)


def finalize_cliff_mesh_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    sharp_angle_deg: float = 26.0,
) -> bpy.types.Object:
    bmesh.ops.triangulate(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    mod = obj.modifiers.new(name="CleavageFacets", type="EDGE_SPLIT")
    mod.use_edge_angle = True
    mod.split_angle = math.radians(sharp_angle_deg)
    mod.use_edge_sharp = False
    return obj


# ============================================================================
# 4. Three Monumental Hero Blasted-Basalt Outcrop `.glb` Builders (V4, 1024px!)
# ============================================================================

def build_cliff_crag_01(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    """Sheer stepped orbital-bombardment basalt escarpment palisade w/ 360-deg sculpted rear shelves."""
    bm_basalt = bmesh.new()
    bm_strata = bmesh.new()

    add_sheer_cliff_buttress(
        bm_basalt, (-0.35, 0.35), rx=2.85, ry=2.15, height=9.8,
        sides=12, rings=15, yaw=0.14, lean_xy=(-0.25, -0.55),
        top_taper=0.72, crown_tilt_xy=(0.55, -0.32), crown_ridge_amp=0.65,
        strata_steps=4.5, strata_amp=0.22, overhang_amp=0.12, seed=1501,
    )
    add_sheer_cliff_buttress(
        bm_basalt, (-3.40, 0.15), rx=2.35, ry=1.85, height=7.4,
        sides=11, rings=13, yaw=-0.34, lean_xy=(-0.45, -0.35),
        top_taper=0.68, crown_tilt_xy=(-0.48, -0.28), crown_ridge_amp=0.50,
        strata_steps=4.0, strata_amp=0.24, overhang_amp=0.10, seed=1502,
    )
    add_sheer_cliff_buttress(
        bm_basalt, (3.15, 0.05), rx=2.30, ry=1.75, height=8.2,
        sides=11, rings=14, yaw=0.42, lean_xy=(0.35, -0.40),
        top_taper=0.64, crown_tilt_xy=(0.42, 0.25), crown_ridge_amp=0.55,
        strata_steps=5.0, strata_amp=0.20, overhang_amp=0.08, seed=1503,
    )
    # Sculpted rear terraced buttress + stepped rear strata shelves (eliminates dark flat rear slab!)
    add_sheer_cliff_buttress(
        bm_strata, (0.20, 2.35), rx=3.35, ry=2.10, height=8.6,
        sides=12, rings=14, yaw=-0.18, lean_xy=(0.15, 0.35),
        top_taper=0.68, crown_tilt_xy=(-0.38, 0.55), crown_ridge_amp=0.58,
        strata_steps=5.5, strata_amp=0.28, overhang_amp=0.10, seed=1506,
    )
    add_sheer_cliff_buttress(
        bm_strata, (-2.30, 2.15), rx=2.10, ry=1.55, height=5.2,
        sides=10, rings=11, yaw=0.35, lean_xy=(-0.25, 0.30),
        top_taper=0.76, crown_tilt_xy=(-0.35, 0.45), crown_ridge_amp=0.38,
        strata_steps=4.5, strata_amp=0.28, seed=1507,
    )
    add_sheer_cliff_buttress(
        bm_strata, (2.45, 2.05), rx=1.95, ry=1.45, height=4.5,
        sides=10, rings=10, yaw=-0.42, lean_xy=(0.25, 0.28),
        top_taper=0.78, crown_tilt_xy=(0.35, 0.42), crown_ridge_amp=0.34,
        strata_steps=4.5, strata_amp=0.28, seed=1508,
    )
    # Harmonized front stepped strata shoulders interlocked tightly into the cliff body
    add_sheer_cliff_buttress(
        bm_strata, (-1.65, -1.55), rx=2.15, ry=1.35, height=4.8,
        sides=10, rings=10, yaw=0.22, lean_xy=(-0.15, -0.30),
        top_taper=0.74, crown_tilt_xy=(0.35, -0.45), crown_ridge_amp=0.34,
        strata_steps=5.0, strata_amp=0.28, seed=1504,
    )
    add_sheer_cliff_buttress(
        bm_strata, (1.85, -1.45), rx=2.00, ry=1.30, height=4.2,
        sides=10, rings=9, yaw=-0.38, lean_xy=(0.20, -0.25),
        top_taper=0.76, crown_tilt_xy=(-0.32, -0.40), crown_ridge_amp=0.30,
        strata_steps=4.5, strata_amp=0.28, seed=1505,
    )

    for pos, rad, yaw, sd in [
        ((-4.55, -1.45, 0.0), (1.35, 0.95, 1.05), 0.35, 1511),
        ((-0.20, -2.55, 0.0), (1.50, 1.05, 0.88), -0.62, 1512),
        ((3.65, -1.75, 0.0), (1.28, 0.92, 0.98), 1.05, 1513),
        ((4.70, 0.45, 0.0), (1.15, 1.25, 1.15), -1.30, 1514),
        ((-4.85, 1.20, 0.0), (1.25, 1.05, 1.20), 1.95, 1515),
        ((0.40, 4.10, 0.0), (1.55, 1.10, 1.15), -0.45, 1516),
    ]:
        add_angular_scree_block(bm_strata, pos, rad, yaw, sd)

    return [
        finalize_cliff_mesh_obj("cliff_crag_basalt", bm_basalt, mats["basalt"], sharp_angle_deg=26.0),
        finalize_cliff_mesh_obj("cliff_crag_strata", bm_strata, mats["strata"], sharp_angle_deg=25.0),
    ]


def build_cliff_spire_02(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    """Monumental 16m blasted canyon-rim volcanic bastion w/ stepped sculpted rear buttresses."""
    bm_basalt = bmesh.new()
    bm_strata = bmesh.new()

    add_sheer_cliff_buttress(
        bm_basalt, (0.0, 0.20), rx=2.75, ry=2.25, height=13.8,
        sides=12, rings=18, yaw=0.26, lean_xy=(0.45, -0.50),
        top_taper=0.50, crown_tilt_xy=(0.75, -0.40), crown_ridge_amp=0.85,
        strata_steps=6.0, strata_amp=0.22, overhang_amp=0.10, seed=1601,
    )
    add_sheer_cliff_buttress(
        bm_basalt, (-2.85, 0.45), rx=2.15, ry=1.80, height=10.2,
        sides=11, rings=14, yaw=-0.38, lean_xy=(-0.35, -0.25),
        top_taper=0.58, crown_tilt_xy=(-0.60, -0.30), crown_ridge_amp=0.65,
        strata_steps=5.0, strata_amp=0.24, seed=1602,
    )
    add_sheer_cliff_buttress(
        bm_basalt, (2.75, 0.35), rx=2.05, ry=1.70, height=9.0,
        sides=11, rings=14, yaw=0.62, lean_xy=(0.40, 0.15),
        top_taper=0.56, crown_tilt_xy=(0.50, 0.35), crown_ridge_amp=0.55,
        strata_steps=4.5, strata_amp=0.22, seed=1603,
    )
    # Sculpted rear terraced ridge & flanking stepped shoulders (rich sunlit bevels on REAR view!)
    add_sheer_cliff_buttress(
        bm_strata, (-0.15, 2.45), rx=2.95, ry=2.15, height=11.0,
        sides=12, rings=15, yaw=0.15, lean_xy=(-0.10, 0.38),
        top_taper=0.60, crown_tilt_xy=(-0.40, 0.55), crown_ridge_amp=0.60,
        strata_steps=6.0, strata_amp=0.28, overhang_amp=0.10, seed=1606,
    )
    add_sheer_cliff_buttress(
        bm_strata, (2.25, 2.15), rx=1.85, ry=1.55, height=6.4,
        sides=10, rings=11, yaw=-0.50, lean_xy=(0.25, 0.30),
        top_taper=0.72, crown_tilt_xy=(0.38, 0.44), crown_ridge_amp=0.40,
        strata_steps=5.0, strata_amp=0.28, seed=1607,
    )
    add_sheer_cliff_buttress(
        bm_strata, (0.25, -1.65), rx=2.45, ry=1.45, height=5.8,
        sides=10, rings=11, yaw=0.10, lean_xy=(0.10, -0.35),
        top_taper=0.72, crown_tilt_xy=(0.30, -0.48), crown_ridge_amp=0.38,
        strata_steps=5.5, strata_amp=0.28, seed=1604,
    )
    add_sheer_cliff_buttress(
        bm_strata, (-2.65, -1.25), rx=1.80, ry=1.35, height=4.6,
        sides=10, rings=9, yaw=-0.65, lean_xy=(-0.30, -0.25),
        top_taper=0.74, crown_tilt_xy=(-0.42, -0.32), crown_ridge_amp=0.32,
        strata_steps=4.5, strata_amp=0.26, seed=1605,
    )

    for pos, rad, yaw, sd in [
        ((-3.55, -1.95, 0.0), (1.35, 1.05, 1.15), 0.55, 1611),
        ((2.50, -2.05, 0.0), (1.45, 1.08, 1.02), -0.82, 1612),
        ((3.85, -0.40, 0.0), (1.20, 1.15, 1.25), 1.55, 1613),
        ((-0.65, 4.15, 0.0), (1.60, 1.18, 1.35), 2.30, 1614),
    ]:
        add_angular_scree_block(bm_strata, pos, rad, yaw, sd)

    return [
        finalize_cliff_mesh_obj("cliff_spire_basalt", bm_basalt, mats["basalt"], sharp_angle_deg=26.0),
        finalize_cliff_mesh_obj("cliff_spire_strata", bm_strata, mats["strata"], sharp_angle_deg=25.0),
    ]


def build_cliff_buttress_03(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    """Wave-undercut coastal basalt sea-stack headland w/ glossy wet tidal reef & sculpted rear."""
    bm_basalt = bmesh.new()
    bm_wet_base = bmesh.new()
    bm_strata = bmesh.new()

    add_sheer_cliff_buttress(
        bm_basalt, (0.0, 0.25), rx=3.65, ry=2.45, height=7.6,
        sides=13, rings=16, yaw=0.08, lean_xy=(-0.25, -0.55),
        top_taper=0.76, crown_tilt_xy=(0.42, -0.35), crown_ridge_amp=0.52,
        strata_steps=5.0, strata_amp=0.26, overhang_amp=0.14, undercut_z=0.26, seed=1701,
    )
    add_sheer_cliff_buttress(
        bm_basalt, (-3.85, -0.10), rx=2.55, ry=1.85, height=5.8,
        sides=11, rings=13, yaw=-0.30, lean_xy=(-0.50, -0.35),
        top_taper=0.72, crown_tilt_xy=(-0.45, -0.25), crown_ridge_amp=0.45,
        strata_steps=4.5, strata_amp=0.26, overhang_amp=0.12, undercut_z=0.22, seed=1702,
    )
    add_sheer_cliff_buttress(
        bm_strata, (3.75, 0.15), rx=2.65, ry=1.90, height=6.4,
        sides=11, rings=14, yaw=0.38, lean_xy=(0.40, -0.25),
        top_taper=0.74, crown_tilt_xy=(0.44, -0.22), crown_ridge_amp=0.45,
        strata_steps=5.5, strata_amp=0.28, overhang_amp=0.10, undercut_z=0.18, seed=1703,
    )
    # Sculpted rear terraced coastal strata bluff so REAR view reads sharply stratified & sunlit
    add_sheer_cliff_buttress(
        bm_strata, (-0.25, 2.35), rx=3.40, ry=1.95, height=5.9,
        sides=12, rings=13, yaw=-0.15, lean_xy=(0.15, 0.35),
        top_taper=0.72, crown_tilt_xy=(-0.35, 0.45), crown_ridge_amp=0.42,
        strata_steps=5.0, strata_amp=0.28, overhang_amp=0.10, seed=1706,
    )

    # Wave-slicked glossy coastal reef shelves (wet specular sheen + pale sea-salt tide crust!)
    add_sheer_cliff_buttress(
        bm_wet_base, (-1.75, -1.95), rx=2.45, ry=1.55, height=2.2,
        sides=10, rings=8, yaw=0.20, lean_xy=(-0.15, -0.20),
        top_taper=0.84, crown_tilt_xy=(0.20, -0.26), crown_ridge_amp=0.22,
        strata_steps=3.0, strata_amp=0.24, seed=1704,
    )
    add_sheer_cliff_buttress(
        bm_wet_base, (2.15, -1.85), rx=2.35, ry=1.50, height=1.95,
        sides=10, rings=8, yaw=-0.28, lean_xy=(0.18, -0.18),
        top_taper=0.86, crown_tilt_xy=(-0.20, -0.22), crown_ridge_amp=0.20,
        strata_steps=3.0, strata_amp=0.22, seed=1705,
    )
    for pos, rad, yaw, sd in [
        ((-5.15, -1.20, 0.0), (1.50, 1.10, 1.05), 0.45, 1711),
        ((0.25, -2.85, 0.0), (1.65, 1.15, 0.92), -0.38, 1712),
        ((5.10, -1.25, 0.0), (1.42, 1.08, 1.08), 1.25, 1713),
        ((-2.65, 3.25, 0.0), (1.60, 1.20, 1.35), -1.70, 1714),
        ((2.40, 3.15, 0.0), (1.45, 1.15, 1.15), 0.85, 1715),
    ]:
        add_angular_scree_block(bm_wet_base, pos, rad, yaw, sd)

    return [
        finalize_cliff_mesh_obj("cliff_buttress_basalt", bm_basalt, mats["basalt"], sharp_angle_deg=26.0),
        finalize_cliff_mesh_obj("cliff_buttress_strata", bm_strata, mats["strata"], sharp_angle_deg=25.0),
        finalize_cliff_mesh_obj("cliff_buttress_wet_reef", bm_wet_base, mats["wet_basalt"], sharp_angle_deg=26.0),
    ]


# ============================================================================
# 5. CLI Entrypoint
# ============================================================================

def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Telos IV Surface blasted cliff PBR maps & hero GLBs (V4).")
    ap.add_argument("--pack-dir", type=Path, default=Path("C:/Users/Jack/project-redemption/pack"))
    ap.add_argument("--tex-size", type=int, default=1024)
    ap.add_argument("--contact-sheet", type=Path, default=None)
    ap.add_argument("--textures-only", action="store_true")
    args = ap.parse_args(argv)

    t0 = time.perf_counter()
    pack_dir: Path = args.pack_dir
    tex_dir = pack_dir / "textures"
    models_dir = pack_dir / "models"
    tex_dir.mkdir(parents=True, exist_ok=True)
    models_dir.mkdir(parents=True, exist_ok=True)

    print(f"[telos-cliffs-v4] Synthesizing {args.tex_size}x{args.tex_size} procedural blasted basalt & coastal sand PBR sets...")
    basalt_alb, basalt_nrm, basalt_orm = build_blasted_basalt_cliff(args.tex_size)
    strata_alb, strata_nrm, strata_orm = build_scorched_strata_rock(args.tex_size)
    oasis_alb, oasis_nrm, oasis_orm = build_cliff_oasis_seamless(basalt_alb, basalt_nrm, basalt_orm, args.tex_size)
    sand_alb, sand_nrm, sand_orm = build_coastal_sand_seabed(args.tex_size)

    tex_sets = [
        ("pr_tel_surf_cliff_basalt", basalt_alb, basalt_nrm, basalt_orm),
        ("pr_tel_surf_cliff_strata", strata_alb, strata_nrm, strata_orm),
        ("pr_tel_surf_cliff_oasis", oasis_alb, oasis_nrm, oasis_orm),
        ("pr_tel_surf_sand", sand_alb, sand_nrm, sand_orm),
    ]
    for stem, alb, nrm, orm in tex_sets:
        save_png(tex_dir / f"{stem}_albedo.png", alb)
        save_png(tex_dir / f"{stem}_normal.png", nrm)
        save_png(tex_dir / f"{stem}_orm.png", orm)
        print_texture_qa_metrics(stem, alb, nrm, orm)

    if args.contact_sheet is not None:
        save_texture_contact_sheet(
            args.contact_sheet,
            [
                ("basalt_albedo", basalt_alb),
                ("strata_albedo", strata_alb),
                ("oasis_albedo", oasis_alb),
                ("sand_albedo", sand_alb),
            ],
            tile_px=512,
        )
        nrm_sheet = args.contact_sheet.with_name(args.contact_sheet.stem + "_normals.png")
        save_texture_contact_sheet(
            nrm_sheet,
            [
                ("basalt_normal", basalt_nrm),
                ("strata_normal", strata_nrm),
                ("oasis_normal", oasis_nrm),
                ("sand_normal", sand_nrm),
            ],
            tile_px=512,
        )
        ao_sheet = args.contact_sheet.with_name(args.contact_sheet.stem + "_ao.png")
        save_texture_contact_sheet(
            ao_sheet,
            [
                ("basalt_ao", np.repeat(basalt_orm[:, :, 0:1], 3, axis=-1)),
                ("strata_ao", np.repeat(strata_orm[:, :, 0:1], 3, axis=-1)),
                ("oasis_ao", np.repeat(oasis_orm[:, :, 0:1], 3, axis=-1)),
                ("sand_ao", np.repeat(sand_orm[:, :, 0:1], 3, axis=-1)),
            ],
            tile_px=512,
        )
        print(f"  wrote contact sheets: {args.contact_sheet}, {nrm_sheet}, {ao_sheet}")

    if args.textures_only:
        print(f"[telos-cliffs-v4] Textures done in {time.perf_counter() - t0:.2f}s")
        return

    # True glossy wave-slicked wet coastal basalt w/ subtle pale sea-salt mineral tide-line crust
    # on protruding ridges (readable wet dark slate-teal, roughness 0.16..0.28, NEVER matte black!)
    salt_crust = np.clip((basalt_orm[:, :, 0] - 0.86) * 5.0, 0.0, 1.0) * periodic_spectral_noise(args.tex_size, 4901, 4.0, 36.0, 1.45)
    wet_alb = basalt_alb * np.array([0.66, 0.74, 0.80], dtype=np.float32)[None, None, :]
    wet_alb = wet_alb * (1.0 - salt_crust[:, :, None] * 0.38) + np.array([0.68, 0.72, 0.70], dtype=np.float32)[None, None, :] * (salt_crust[:, :, None] * 0.38)
    wet_alb = np.clip(wet_alb, 0.055, 0.76).astype(np.float32)
    wet_orm = basalt_orm.copy()
    wet_orm[:, :, 1] = np.clip(0.16 + (1.0 - basalt_orm[:, :, 0]) * 0.16 + salt_crust * 0.28, 0.15, 0.48)
    wet_orm[:, :, 2] = np.clip(basalt_orm[:, :, 2] * 0.6 + 0.04, 0.0, 0.14)

    # Full crisp 1024x1024 embedded PBR maps on all 3 hero cliff GLBs!
    glb_maps = {
        "basalt": (basalt_alb, basalt_nrm, basalt_orm),
        "strata": (strata_alb, strata_nrm, strata_orm),
        "wet_basalt": (wet_alb, basalt_nrm, wet_orm),
    }

    with tempfile.TemporaryDirectory(prefix="pr_tel_cliffs_v4_") as tmp_str:
        tmp_dir = Path(tmp_str)
        builders = [
            ("pr_tel_surf_cliff_crag_01", build_cliff_crag_01),
            ("pr_tel_surf_cliff_spire_02", build_cliff_spire_02),
            ("pr_tel_surf_cliff_buttress_03", build_cliff_buttress_03),
        ]
        for stem, fn in builders:
            clear_scene()
            mats = {
                k: make_pbr_mat(f"pr_tel_surf_{k}", tmp_dir, albedo=v[0], normal=v[1], orm=v[2])
                for k, v in glb_maps.items()
            }
            objs = fn(mats)
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=0.0)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:34s} ({kb:6.1f} KB) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"min=({bmin[0]:+6.2f},{bmin[1]:+6.2f},{bmin[2]:+6.2f}) "
                f"max=({bmax[0]:+6.2f},{bmax[1]:+6.2f},{bmax[2]:+6.2f})"
            )

    print(f"[telos-cliffs-v4] Complete in {time.perf_counter() - t0:.2f}s")


if __name__ == "__main__":
    main()
